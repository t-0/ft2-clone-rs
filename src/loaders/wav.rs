//! WAV sample loader (port of `smploaders/ft2_load_wav.c`).
//!
//! Note: Vol/loop sanitation is done in the last stage of sample loading,
//! so you don't need to do that here. Do NOT close the file handle!

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ffi::c_void;
use std::ptr::addr_of_mut;

use super::common::*;
use super::smp_common::*;
use crate::ft2_replayer::{setSampleC4Hz, LOOP_FORWARD, LOOP_PINGPONG, SAMPLE_16BIT};

const WAV_FORMAT_PCM: u16 = 1;
const WAV_FORMAT_IEEE_FLOAT: u16 = 3;
const WAV_FORMAT_EXTENSIBLE: u16 = 65534;

const UNSUPPORTED_OR_INVALID: &str = "Error loading sample: The sample is not supported or is invalid!";
const IO_ERROR: &str = "General I/O error during loading! Is the file in use?";

#[no_mangle]
pub unsafe extern "C" fn loadWAV(f: *mut File, filesize: u32) -> bool {
    let s = addr_of_mut!(tmpSmp);

    if filesize < 12 {
        msg_box(UNSUPPORTED_OR_INVALID);
        return false;
    }

    let (mut fmtPtr, mut fmtLen) = (0u32, 0u32);
    let (mut dataPtr, mut dataLen) = (0u32, 0u32);
    let (mut inamPtr, mut inamLen) = (0u32, 0u32);
    let (mut xtraPtr, mut xtraLen) = (0u32, 0u32);
    let (mut smplPtr, mut smplLen) = (0u32, 0u32);

    // look for wanted chunks and set up pointers + lengths
    seek(f, 12, SEEK_SET);

    let mut bytesRead: u32 = 0;
    while !eof(f) && bytesRead < filesize - 12 {
        let mut chunkID: u32 = 0;
        let mut chunkSize: u32 = 0;
        read_u32(f, &mut chunkID);
        if eof(f) {
            break;
        }
        read_u32(f, &mut chunkSize);
        if eof(f) {
            break;
        }

        let endOfChunk = (tell(f) + chunkSize as i64 + (chunkSize & 1) as i64) as u32;
        match chunkID {
            0x20746D66 => {
                // "fmt "
                fmtPtr = tell(f) as u32;
                fmtLen = chunkSize;
            }

            0x61746164 => {
                // "data"
                dataPtr = tell(f) as u32;
                dataLen = chunkSize;
            }

            0x5453494C => {
                // "LIST"
                if chunkSize >= 4 {
                    read_u32(f, &mut chunkID);
                    if chunkID == 0x4F464E49 {
                        // "INFO"
                        bytesRead = 0;
                        while !eof(f) && bytesRead < chunkSize {
                            read_u32(f, &mut chunkID);
                            read_u32(f, &mut chunkSize);

                            if chunkID == 0x4D414E49 {
                                // "INAM"
                                inamPtr = tell(f) as u32;
                                inamLen = chunkSize;
                            }

                            bytesRead = bytesRead.wrapping_add(chunkSize.wrapping_add(chunkSize & 1));
                        }
                    }
                }
            }

            0x61727478 => {
                // "xtra"
                xtraPtr = tell(f) as u32;
                xtraLen = chunkSize;
            }

            0x6C706D73 => {
                // "smpl"
                smplPtr = tell(f) as u32;
                smplLen = chunkSize;
            }

            _ => {}
        }

        bytesRead = bytesRead.wrapping_add(chunkSize.wrapping_add(chunkSize & 1));
        seek(f, endOfChunk as i64, SEEK_SET);
    }

    // we need at least "fmt " and "data" - check if we found them sanely
    if fmtPtr == 0 || fmtLen < 16 || dataPtr == 0 || dataLen == 0 {
        msg_box(UNSUPPORTED_OR_INVALID);
        return false;
    }

    // ---- READ "fmt " CHUNK ----
    // (uninitialized in the C if the chunk is truncated; 0 here)
    let mut audioFormat: u16 = 0;
    let mut numChannels: u16 = 0;
    let mut sampleRate: u32 = 0;
    let mut bitsPerSample: u16 = 0;

    seek(f, fmtPtr as i64, SEEK_SET);
    read_u16(f, &mut audioFormat);
    read_u16(f, &mut numChannels);
    read_u32(f, &mut sampleRate);
    seek(f, 6, SEEK_CUR); // unneeded
    read_u16(f, &mut bitsPerSample);

    let mut sampleLength = dataLen;

    if audioFormat == WAV_FORMAT_EXTENSIBLE {
        seek(f, 8, SEEK_CUR);
        read_u16(f, &mut audioFormat);
    }
    // ---------------------------

    // test if the WAV is compatible with our loader

    if sampleRate == 0 || sampleLength == 0 || sampleLength >= filesize {
        msg_box(UNSUPPORTED_OR_INVALID);
        return false;
    }

    if audioFormat != WAV_FORMAT_PCM && audioFormat != WAV_FORMAT_IEEE_FLOAT {
        msg_box("Error loading sample: The sample is not supported!");
        return false;
    }

    if numChannels == 0 || numChannels > 2 {
        msg_box("Error loading sample: Unsupported number of channels!");
        return false;
    }

    if audioFormat == WAV_FORMAT_IEEE_FLOAT && bitsPerSample != 32 && bitsPerSample != 64 {
        msg_box("Error loading sample: Unsupported bitdepth!");
        return false;
    }

    if bitsPerSample != 8 && bitsPerSample != 16 && bitsPerSample != 24 && bitsPerSample != 32 && bitsPerSample != 64 {
        msg_box("Error loading sample: Unsupported bitdepth!");
        return false;
    }

    // ---- READ SAMPLE DATA ----
    seek(f, dataPtr as i64, SEEK_SET);

    let mut stereoAction: i16 = -1;
    if wav_is_stereo(f) {
        stereoAction = ask_stereo_action();
    }

    if bitsPerSample == 8 {
        // 8-BIT INTEGER SAMPLE
        if !allocateSmpData(s, sampleLength as i32, false) {
            msg_box("Not enough memory!");
            return false;
        }

        if fread_smp((*s).dataPtr, sampleLength as usize, 1, f, alloc_bytes(sampleLength as i32, false)) != 1 {
            msg_box(IO_ERROR);
            return false;
        }

        let audioDataU8 = (*s).dataPtr as *mut u8;

        // stereo conversion
        if numChannels == 2 {
            sampleLength /= 2;
            stereo_to_mono(audioDataU8, sampleLength, stereoAction, 128, |a, b| ((a as i32 + b as i32) >> 1) as u8);
        }

        // convert from unsigned to signed
        for i in 0..sampleLength as usize {
            wr(audioDataU8, i, rd(audioDataU8, i) ^ 0x80);
        }
    } else if bitsPerSample == 16 {
        // 16-BIT INTEGER SAMPLE
        sampleLength /= 2;
        if !allocateSmpData(s, sampleLength as i32, true) {
            msg_box("Not enough memory!");
            return false;
        }

        if fread_smp((*s).dataPtr, sampleLength as usize, 2, f, alloc_bytes(sampleLength as i32, true)) != 2 {
            msg_box(IO_ERROR);
            return false;
        }

        let audioDataS16 = (*s).dataPtr as *mut i16;

        // stereo conversion
        if numChannels == 2 {
            sampleLength /= 2;
            stereo_to_mono(audioDataS16, sampleLength, stereoAction, 0, |a, b| {
                let smp32 = a as i32 + b as i32;
                (smp32 >> 1) as i16
            });
        }

        (*s).flags |= SAMPLE_16BIT;
    } else if bitsPerSample == 24 {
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
        unpack_24bit((*s).dataPtr, sampleLength, false);

        // stereo conversion
        if numChannels == 2 {
            sampleLength /= 2;
            stereo_to_mono_s32((*s).dataPtr as *mut i32, sampleLength, stereoAction);
        }

        s32_to_s16((*s).dataPtr, sampleLength);

        (*s).flags |= SAMPLE_16BIT;
    } else if audioFormat == WAV_FORMAT_PCM && bitsPerSample == 32 {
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

        // stereo conversion
        if numChannels == 2 {
            sampleLength /= 2;
            stereo_to_mono_s32((*s).dataPtr as *mut i32, sampleLength, stereoAction);
        }

        s32_to_s16((*s).dataPtr, sampleLength);

        (*s).flags |= SAMPLE_16BIT;
    } else if audioFormat == WAV_FORMAT_IEEE_FLOAT && bitsPerSample == 32 {
        // 32-BIT FLOATING POINT SAMPLE
        sampleLength /= 4;
        if !allocateSmpData(s, sampleLength.wrapping_mul(4) as i32, false) {
            msg_box("Not enough memory!");
            return false;
        }

        if fread_smp((*s).dataPtr, sampleLength as usize, 4, f, alloc_bytes(sampleLength.wrapping_mul(4) as i32, false)) != 4 {
            msg_box(IO_ERROR);
            return false;
        }

        // stereo conversion
        if numChannels == 2 {
            sampleLength /= 2;
            stereo_to_mono((*s).dataPtr as *mut f32, sampleLength, stereoAction, 0.0f32, |a, b| (a + b) * 0.5f32);
        }

        f32_to_s16((*s).dataPtr, sampleLength);

        (*s).flags |= SAMPLE_16BIT;
    } else if audioFormat == WAV_FORMAT_IEEE_FLOAT && bitsPerSample == 64 {
        // 64-BIT FLOATING POINT SAMPLE
        sampleLength /= 8;
        if !allocateSmpData(s, sampleLength.wrapping_mul(8) as i32, false) {
            msg_box("Not enough memory!");
            return false;
        }

        if fread_smp((*s).dataPtr, sampleLength as usize, 8, f, alloc_bytes(sampleLength.wrapping_mul(8) as i32, false)) != 8 {
            msg_box(IO_ERROR);
            return false;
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
    // (64-bit integer PCM passes the checks above but isn't handled: like the C, the
    // sample data is then allocated by reallocateSmpData() below and left uninitialized)

    if sampleLength > MAX_SAMPLE_LEN as u32 {
        sampleLength = MAX_SAMPLE_LEN as u32;
    }

    let sample16Bit = (*s).flags & SAMPLE_16BIT != 0;
    reallocateSmpData(s, sampleLength as i32, sample16Bit); // readjust memory needed

    setSampleC4Hz(s, sampleRate as f64);

    (*s).volume = 64;
    (*s).panning = 128;
    (*s).length = sampleLength as i32;

    // ---- READ "smpl" chunk ----
    if smplPtr != 0 && smplLen > 52 {
        // (uninitialized in the C if the chunk is truncated; 0 here)
        let mut numLoops: u32 = 0;
        let mut loopType: u32 = 0;
        let mut loopStart: u32 = 0;
        let mut loopEnd: u32 = 0;

        seek(f, smplPtr.wrapping_add(28) as i64, SEEK_SET); // seek to first wanted byte

        read_u32(f, &mut numLoops);
        if numLoops == 1 {
            seek(f, 4 + 4, SEEK_CUR); // skip "samplerData" and "identifier"

            read_u32(f, &mut loopType);
            read_u32(f, &mut loopStart);
            read_u32(f, &mut loopEnd);

            loopEnd = loopEnd.wrapping_add(1);
            if loopEnd <= sampleLength {
                (*s).loopStart = loopStart as i32;
                (*s).loopLength = loopEnd.wrapping_sub(loopStart) as i32;
                (*s).flags |= if loopType == 0 { LOOP_FORWARD } else { LOOP_PINGPONG };
            }
        }
    }
    // ---------------------------

    // ---- READ "xtra" chunk ----
    if xtraPtr != 0 && xtraLen >= 8 {
        // (uninitialized in the C if the chunk is truncated; 0 here)
        let mut tmpPan: u16 = 0;
        let mut tmpVol: u16 = 0;
        let mut xtraFlags: u32 = 0;

        seek(f, xtraPtr as i64, SEEK_SET);
        read_u32(f, &mut xtraFlags); // flags

        // panning (0..256)
        if xtraFlags & 0x20 != 0 {
            // set panning flag
            read_u16(f, &mut tmpPan);
            if tmpPan > 255 {
                tmpPan = 255;
            }

            (*s).panning = tmpPan as u8;
        } else {
            // don't read panning, skip it
            seek(f, 2, SEEK_CUR);
        }

        // volume (0..256)
        read_u16(f, &mut tmpVol);
        if tmpVol > 256 {
            tmpVol = 256;
        }

        (*s).volume = ((tmpVol + 2) / 4) as u8; // 0..256 -> 0..64 (rounded)
    }
    // ---------------------------

    // ---- READ "INAM" chunk ----
    if inamPtr != 0 && inamLen > 0 {
        seek(f, inamPtr as i64, SEEK_SET);
        if inamLen > 22 {
            inamLen = 22;
        }

        fread((*s).name.as_mut_ptr() as *mut c_void, 1, inamLen as usize, f);
        (*s).name[22] = 0;

        smpFilenameSet = true;
    }

    true
}

unsafe fn wav_is_stereo(f: *mut File) -> bool {
    let oldPos = tell(f) as u32;

    seek(f, 0, SEEK_END);
    let filesize = tell(f) as i32;

    if filesize < 12 {
        seek(f, oldPos as i64, SEEK_SET);
        return false;
    }

    seek(f, 12, SEEK_SET);

    let mut fmtPtr: u32 = 0;
    let mut fmtLen: u32 = 0;

    // (uninitialized in the C before the first read; a failed read breaks out)
    let mut chunkID: u32 = 0;
    let mut chunkSize: u32 = 0;

    let mut bytesRead: i32 = 0;
    while !eof(f) && bytesRead < filesize - 12 {
        read_u32(f, &mut chunkID);
        if eof(f) {
            break;
        }
        read_u32(f, &mut chunkSize);
        if eof(f) {
            break;
        }

        let endOfChunk = (tell(f) + chunkSize as i64 + (chunkSize & 1) as i64) as i32;
        if chunkID == 0x20746D66 {
            // "fmt "
            fmtPtr = tell(f) as u32;
            fmtLen = chunkSize;
        }

        bytesRead = (bytesRead as u32).wrapping_add(chunkSize.wrapping_add(chunkSize & 1)) as i32;
        seek(f, endOfChunk as i64, SEEK_SET);
    }

    if fmtPtr == 0 || fmtLen < 4 {
        seek(f, oldPos as i64, SEEK_SET);
        return false;
    }

    // (uninitialized in the C if the read fails; 0 here)
    let mut numChannels: u16 = 0;
    seek(f, fmtPtr.wrapping_add(2) as i64, SEEK_SET);
    read_u16(f, &mut numChannels);

    seek(f, oldPos as i64, SEEK_SET);
    numChannels == 2
}
