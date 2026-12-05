//! Apple AIFF sample loader (port of `smploaders/ft2_load_aiff.c`).
//!
//! Note: Vol/loop sanitation is done in the last stage of sample loading,
//! so you don't need to do that here. Do NOT close the file handle!

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ptr::addr_of_mut;

use super::common::*;
use super::smp_common::*;
use crate::ft2_replayer::{setSampleC4Hz, SAMPLE_16BIT};

const UNSUPPORTED_OR_INVALID: &str = "Error loading sample: The sample is not supported or is invalid!";
const IO_ERROR: &str = "General I/O error during loading! Is the file in use?";

/// Reads a big-endian value into `*v` (`fread(&v, sizeof v, 1, f); v = SWAPxx(v);`).
unsafe fn read_be16(f: *mut File, v: &mut u16) {
    let mut le = v.swap_bytes();
    read_u16(f, &mut le);
    *v = le.swap_bytes();
}

unsafe fn read_be32(f: *mut File, v: &mut u32) {
    let mut le = v.swap_bytes();
    read_u32(f, &mut le);
    *v = le.swap_bytes();
}

#[no_mangle]
pub unsafe extern "C" fn loadAIFF(f: *mut File, filesize: u32) -> bool {
    let s = addr_of_mut!(tmpSmp);

    // (uninitialized in the C; zeroed here)
    let mut compType = [0u8; 4];
    let mut sampleRateBytes = [0u8; 10];
    let mut numChannels: u16 = 0;
    let mut bitDepth: u16 = 0;
    let mut offset: u32 = 0;

    seek(f, 8, SEEK_SET);
    read_bytes(f, &mut compType);
    rewind(f);

    if filesize < 12 {
        msg_box(UNSUPPORTED_OR_INVALID);
        return false;
    }

    let (mut commPtr, mut commLen) = (0u32, 0u32);
    let (mut ssndPtr, mut ssndLen) = (0u32, 0u32);

    // (uninitialized in the C before the first read; a failed read breaks out)
    let mut blockName: u32 = 0;
    let mut blockSize: u32 = 0;

    seek(f, 12, SEEK_SET);
    while !eof(f) && (tell(f) as u32) < filesize - 12 {
        read_be32(f, &mut blockName);
        if eof(f) {
            break;
        }
        read_be32(f, &mut blockSize);
        if eof(f) {
            break;
        }

        match blockName {
            0x434F4D4D => {
                // "COMM"
                commPtr = tell(f) as u32;
                commLen = blockSize;
            }

            0x53534E44 => {
                // "SSND"
                ssndPtr = tell(f) as u32;
                ssndLen = blockSize;
            }

            _ => {}
        }

        seek(f, blockSize.wrapping_add(blockSize & 1) as i64, SEEK_CUR);
    }

    if commPtr == 0 || commLen < 18 || ssndPtr == 0 {
        msg_box(UNSUPPORTED_OR_INVALID);
        return false;
    }

    // kludge for strange AIFFs
    if ssndLen == 0 {
        ssndLen = filesize.wrapping_sub(ssndPtr);
    }

    if ssndPtr.wrapping_add(ssndLen) > filesize {
        ssndLen = filesize.wrapping_sub(ssndPtr);
    }

    seek(f, commPtr as i64, SEEK_SET);
    read_be16(f, &mut numChannels);
    seek(f, 4, SEEK_CUR);
    read_be16(f, &mut bitDepth);
    read_bytes(f, &mut sampleRateBytes);

    if numChannels != 1 && numChannels != 2 {
        msg_box("Error loading sample: Unsupported amounts of channels!");
        return false;
    }

    // read compression type (if present)
    let mut signedSample = true;
    let mut floatSample = false;
    if commLen > 18 {
        read_bytes(f, &mut compType);

        if &compType == b"raw " {
            signedSample = false;
        } else if &compType == b"FL32" || &compType == b"fl32" || &compType == b"FL64" || &compType == b"fl64" {
            floatSample = true;
        } else {
            msg_box("Error loading sample: Unsupported AIFF type!");
            return false;
        }
    }

    if bitDepth != 8
        && bitDepth != 16
        && bitDepth != 24
        && bitDepth != 32
        && !(floatSample && bitDepth == 64)
        && !(floatSample && bitDepth == 32)
    {
        msg_box("Error loading sample: Unsupported AIFF type!");
        return false;
    }

    let dSampleRate = get_aiff_sample_rate(&sampleRateBytes);

    // sample data chunk

    seek(f, ssndPtr as i64, SEEK_SET);

    read_u32(f, &mut offset);
    if offset > 0 {
        msg_box(UNSUPPORTED_OR_INVALID);
        return false;
    }

    seek(f, 4, SEEK_CUR);

    ssndLen = ssndLen.wrapping_sub(8); // don't include offset and blockSize datas

    let mut sampleLength = ssndLen;

    let mut stereoAction: i16 = -1;
    if aiff_is_stereo(f) {
        stereoAction = ask_stereo_action();
    }

    // read sample data

    if !floatSample && bitDepth == 8 {
        // 8-BIT INTEGER SAMPLE
        if !allocateSmpData(s, sampleLength as i32, false) {
            msg_box("Not enough memory!");
            return false;
        }

        if fread_smp((*s).dataPtr, sampleLength as usize, 1, f, alloc_bytes(sampleLength as i32, false)) != 1 {
            msg_box(IO_ERROR);
            return false;
        }

        let audioDataS8 = (*s).dataPtr;
        if !signedSample {
            for i in 0..sampleLength as usize {
                wr(audioDataS8, i, rd(audioDataS8, i) ^ -128i8);
            }
        }

        // stereo conversion
        if numChannels == 2 {
            sampleLength /= 2;
            stereo_to_mono(audioDataS8, sampleLength, stereoAction, 0, |a, b| {
                let smp16 = ((a as i32 + b as i32) >> 1) as i16;
                smp16 as i8
            });
        }
    } else if !floatSample && bitDepth == 16 {
        // 16-BIT INTEGER SAMPLE
        sampleLength /= 2;
        if !allocateSmpData(s, sampleLength.wrapping_mul(2) as i32, false) {
            msg_box("Not enough memory!");
            return false;
        }

        if fread_smp((*s).dataPtr, sampleLength as usize, 2, f, alloc_bytes(sampleLength.wrapping_mul(2) as i32, false)) != 2 {
            msg_box(IO_ERROR);
            return false;
        }

        // change endianness
        let audioDataS16 = (*s).dataPtr as *mut i16;
        for i in 0..sampleLength as usize {
            wr(audioDataS16, i, rd(audioDataS16, i).swap_bytes());
        }

        // stereo conversion
        if numChannels == 2 {
            sampleLength /= 2;
            stereo_to_mono(audioDataS16, sampleLength, stereoAction, 0, |a, b| {
                let smp32 = (a as i32 + b as i32) >> 1;
                smp32 as i16
            });
        }

        (*s).flags |= SAMPLE_16BIT;
    } else if !floatSample && bitDepth == 24 {
        // 24-BIT INTEGER SAMPLE
        sampleLength /= 3;
        if !allocateSmpData(s, sampleLength.wrapping_mul(4) as i32, false) {
            msg_box("Not enough memory!");
            return false;
        }

        if fread_smp((*s).dataPtr.add(sampleLength as usize), sampleLength as usize, 3, f, alloc_bytes(sampleLength.wrapping_mul(4) as i32, false) - sampleLength as i64) != 3 {
            msg_box(IO_ERROR);
            return false;
        }

        // convert to 32-bit
        unpack_24bit((*s).dataPtr, sampleLength, true);

        // stereo conversion
        if numChannels == 2 {
            sampleLength /= 2;
            stereo_to_mono_s32((*s).dataPtr as *mut i32, sampleLength, stereoAction);
        }

        s32_to_s16((*s).dataPtr, sampleLength);

        (*s).flags |= SAMPLE_16BIT;
    } else if !floatSample && bitDepth == 32 {
        // 32-BIT INTEGER SAMPLE
        sampleLength /= 4;
        if !allocateSmpData(s, sampleLength.wrapping_mul(4) as i32, false) {
            msg_box("Not enough memory!");
            return false;
        }

        if fread_smp((*s).dataPtr, sampleLength as usize, 4, f, alloc_bytes(sampleLength.wrapping_mul(4) as i32, false)) != 4 {
            msg_box(IO_ERROR);
            return false;
        }

        // change endianness
        let audioDataS32 = (*s).dataPtr as *mut i32;
        for i in 0..sampleLength as usize {
            wr(audioDataS32, i, rd(audioDataS32, i).swap_bytes());
        }

        // stereo conversion
        if numChannels == 2 {
            sampleLength /= 2;
            stereo_to_mono_s32(audioDataS32, sampleLength, stereoAction);
        }

        s32_to_s16((*s).dataPtr, sampleLength);

        (*s).flags |= SAMPLE_16BIT;
    } else if floatSample && bitDepth == 32 {
        // 32-BIT FLOAT SAMPLE
        sampleLength /= 4;
        if !allocateSmpData(s, sampleLength.wrapping_mul(4) as i32, false) {
            msg_box("Not enough memory!");
            return false;
        }

        if fread_smp((*s).dataPtr, sampleLength as usize, 4, f, alloc_bytes(sampleLength.wrapping_mul(4) as i32, false)) != 4 {
            msg_box(IO_ERROR);
            return false;
        }

        // change endianness
        let audioDataS32 = (*s).dataPtr as *mut i32;
        for i in 0..sampleLength as usize {
            wr(audioDataS32, i, rd(audioDataS32, i).swap_bytes());
        }

        // stereo conversion
        if numChannels == 2 {
            sampleLength /= 2;
            stereo_to_mono((*s).dataPtr as *mut f32, sampleLength, stereoAction, 0.0f32, |a, b| (a + b) * 0.5f32);
        }

        f32_to_s16((*s).dataPtr, sampleLength);

        (*s).flags |= SAMPLE_16BIT;
    } else if floatSample && bitDepth == 64 {
        // 64-BIT FLOAT SAMPLE
        sampleLength /= 8;
        if !allocateSmpData(s, sampleLength.wrapping_mul(8) as i32, false) {
            msg_box("Not enough memory!");
            return false;
        }

        if fread_smp((*s).dataPtr, sampleLength as usize, 8, f, alloc_bytes(sampleLength.wrapping_mul(8) as i32, false)) != 8 {
            msg_box(IO_ERROR);
            return false;
        }

        // change endianness
        let audioDataS64 = (*s).dataPtr as *mut i64;
        for i in 0..sampleLength as usize {
            wr(audioDataS64, i, rd(audioDataS64, i).swap_bytes());
        }

        // stereo conversion
        if numChannels == 2 {
            sampleLength /= 2;
            stereo_to_mono((*s).dataPtr as *mut f64, sampleLength, stereoAction, 0.0f64, |a, b| (a + b) * 0.5);
        }

        f64_to_s16((*s).dataPtr, sampleLength);

        (*s).flags |= SAMPLE_16BIT;
    } else {
        #[cfg(test)]
        {
            SMP_DATA_UNINIT = true;
        }
    }
    // (float 8/16/24-bit passes the checks above but isn't handled: like the C, the
    // sample data is then allocated by reallocateSmpData() below and left uninitialized)

    if sampleLength > MAX_SAMPLE_LEN as u32 {
        sampleLength = MAX_SAMPLE_LEN as u32;
    }

    let sample16Bit = (*s).flags & SAMPLE_16BIT != 0;
    reallocateSmpData(s, sampleLength as i32, sample16Bit); // readjust memory needed

    (*s).length = sampleLength as i32;
    (*s).volume = 64;
    (*s).panning = 128;

    setSampleC4Hz(s, dSampleRate);

    true
}

/// 80-bit IEEE-754 to unsigned double-precision float. Sign bit is ignored.
fn get_aiff_sample_rate(b: &[u8; 10]) -> f64 {
    const EXP_BIAS: i32 = 16383;

    let exp15 = (((b[0] & 0x7F) as u16) << 8) | b[1] as u16;
    let mantissa63 = be32(b, 2) as u64;
    let mantissa63 = ((mantissa63 << 32) | be32(b, 6) as u64) & i64::MAX as u64;

    let dExp = (exp15 as i32 - EXP_BIAS) as f64;
    let dMantissa = mantissa63 as f64 / (i64::MAX as f64 + 1.0);

    (1.0 + dMantissa) * dExp.exp2()
}

/// Only ran on files that are confirmed to be AIFFs.
unsafe fn aiff_is_stereo(f: *mut File) -> bool {
    let oldPos = tell(f) as u32;

    seek(f, 0, SEEK_END);
    let filesize = tell(f) as i32;

    if filesize < 12 {
        seek(f, oldPos as i64, SEEK_SET);
        return false;
    }

    seek(f, 12, SEEK_SET);

    let mut commPtr: u32 = 0;
    let mut commLen: u32 = 0;

    // (uninitialized in the C before the first read; a failed read breaks out)
    let mut chunkID: u32 = 0;
    let mut chunkSize: u32 = 0;

    let mut bytesRead: i32 = 0;
    while !eof(f) && bytesRead < filesize - 12 {
        read_be32(f, &mut chunkID);
        if eof(f) {
            break;
        }
        read_be32(f, &mut chunkSize);
        if eof(f) {
            break;
        }

        let endOfChunk = (tell(f) + chunkSize as i64 + (chunkSize & 1) as i64) as i32;
        if chunkID == 0x434F4D4D {
            // "COMM"
            commPtr = tell(f) as u32;
            commLen = chunkSize;
        }

        bytesRead = (bytesRead as u32).wrapping_add(chunkSize.wrapping_add(chunkSize & 1)) as i32;
        seek(f, endOfChunk as i64, SEEK_SET);
    }

    if commPtr == 0 || commLen < 2 {
        seek(f, oldPos as i64, SEEK_SET);
        return false;
    }

    // (uninitialized in the C if the read fails; 0 here)
    let mut numChannels: u16 = 0;
    seek(f, commPtr as i64, SEEK_SET);
    read_be16(f, &mut numChannels);
    seek(f, oldPos as i64, SEEK_SET);

    numChannels == 2
}
