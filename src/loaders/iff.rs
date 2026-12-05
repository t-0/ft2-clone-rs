//! IFF (Amiga/FT2) sample loader (port of `smploaders/ft2_load_iff.c`).
//!
//! Intentionally avoids reading the sample volume from the IFF header, as
//! the IFF vol range can differ depending on the software used.
//!
//! Note: Vol/loop sanitation is done in the last stage of sample loading,
//! so you don't need to do that here. Do NOT close the file handle!

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ffi::c_void;
use std::ptr::addr_of_mut;

use super::common::*;
use super::smp_common::{alloc_bytes, fread_smp};
use crate::ft2_replayer::{setSampleC4Hz, LOOP_FORWARD, SAMPLE_16BIT};

#[no_mangle]
pub unsafe extern "C" fn loadIFF(f: *mut File, filesize: u32) -> bool {
    let s = addr_of_mut!(tmpSmp);

    if filesize < 12 {
        msg_box("Error loading sample: The sample is not supported or is invalid!");
        return false;
    }

    let mut hdr = [0u8; 4]; // (uninitialized in the C; zeroed here)
    seek(f, 8, SEEK_SET);
    read_bytes(f, &mut hdr);
    let sample16Bit = &hdr == b"16SV";

    let (mut vhdrPtr, mut vhdrLen) = (0u32, 0u32);
    let (mut bodyPtr, mut bodyLen) = (0u32, 0u32);
    let (mut namePtr, mut nameLen) = (0u32, 0u32);

    seek(f, 12, SEEK_SET);
    while !eof(f) && (tell(f) as u32) < filesize - 12 {
        // (a failed read breaks out, so the values are always read)
        let mut blockName: u32 = 0;
        let mut blockSize: u32 = 0;
        read_u32(f, &mut blockName);
        if eof(f) {
            break;
        }
        read_u32(f, &mut blockSize);
        if eof(f) {
            break;
        }

        let blockName = blockName.swap_bytes();
        let blockSize = blockSize.swap_bytes();

        match blockName {
            0x56484452 => {
                // VHDR
                vhdrPtr = tell(f) as u32;
                vhdrLen = blockSize;
            }

            0x4E414D45 => {
                // NAME
                namePtr = tell(f) as u32;
                nameLen = blockSize;
            }

            0x424F4459 => {
                // BODY
                bodyPtr = tell(f) as u32;
                bodyLen = blockSize;
            }

            _ => {}
        }

        seek(f, blockSize.wrapping_add(blockSize & 1) as i64, SEEK_CUR);
    }

    if vhdrPtr == 0 || vhdrLen < 20 || bodyPtr == 0 {
        msg_box("Error loading sample: The sample is not supported or is invalid!");
        return false;
    }

    // kludge for some really strange IFFs
    if bodyLen == 0 {
        bodyLen = filesize.wrapping_sub(bodyPtr);
    }

    if bodyPtr.wrapping_add(bodyLen) > filesize {
        bodyLen = filesize.wrapping_sub(bodyPtr);
    }

    // (uninitialized in the C if the VHDR chunk is truncated; 0 here)
    let mut loopStart: u32 = 0;
    let mut loopLength: u32 = 0;
    let mut sampleRate: u16 = 0; // (the C reads 2 bytes into a uint32_t and only uses those)

    seek(f, vhdrPtr as i64, SEEK_SET);
    read_u32(f, &mut loopStart);
    loopStart = loopStart.swap_bytes();
    read_u32(f, &mut loopLength);
    loopLength = loopLength.swap_bytes();
    seek(f, 4, SEEK_CUR);
    read_u16(f, &mut sampleRate);
    let sampleRate = sampleRate.swap_bytes();
    seek(f, 1, SEEK_CUR);

    if fgetc(f) != 0 {
        // sample type
        msg_box("Error loading sample: The sample is not supported!");
        return false;
    }

    let mut length = bodyLen;
    if sample16Bit {
        length >>= 1;
        loopStart >>= 1;
        loopLength >>= 1;
    }

    (*s).length = length as i32;
    if (*s).length > MAX_SAMPLE_LEN {
        (*s).length = MAX_SAMPLE_LEN;
    }

    if !allocateSmpData(s, length as i32, sample16Bit) {
        msg_box("Not enough memory!");
        return false;
    }

    seek(f, bodyPtr as i64, SEEK_SET);
    if fread_smp((*s).dataPtr, (length << sample16Bit as u32) as usize, 1, f, alloc_bytes(length as i32, sample16Bit)) != 1 {
        msg_box("General I/O error during loading! Is the file in use?");
        return false;
    }

    (*s).loopStart = loopStart as i32;
    (*s).loopLength = loopLength as i32;

    if (*s).loopLength > 0 {
        (*s).flags |= LOOP_FORWARD;
    }

    if sample16Bit {
        (*s).flags |= SAMPLE_16BIT;
    }

    (*s).volume = 64;
    (*s).panning = 128;

    setSampleC4Hz(s, sampleRate as f64);

    // set name
    if namePtr != 0 && nameLen > 0 {
        seek(f, namePtr as i64, SEEK_SET);

        if nameLen > 22 {
            nameLen = 22;
        }

        fread((*s).name.as_mut_ptr() as *mut c_void, 1, nameLen as usize, f);
        (*s).name[22] = 0;

        smpFilenameSet = true;
    }

    true
}
