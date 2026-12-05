//! Super Nintendo BRR sample loader (port of `smploaders/ft2_load_brr.c`;
//! based on work by _astriid_, but heavily modified).
//!
//! Note: Vol/loop sanitation is done in the last stage of sample loading,
//! so you don't need to do that here. Do NOT close the file handle!

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ptr::addr_of_mut;

use super::common::*;
use super::smp_common::has_extension;
use crate::ft2_replayer::{LOOP_FORWARD, SAMPLE_16BIT};
use crate::ft2_structs::Unichar;

#[inline]
fn brr_ratio(x: u32) -> u32 {
    x.wrapping_mul(16) / 9
}

// last two decoded samples (15-bit)
static mut s1: i16 = 0;
static mut s2: i16 = 0;

#[no_mangle]
pub unsafe extern "C" fn detectBRR(f: *mut File, filenameU: *mut Unichar, filenameLen: u32) -> bool {
    if f.is_null() {
        return false;
    }

    // test for .brr file extension (format detection is otherwise quite poor)
    if !has_extension(filenameU, filenameLen, ".brr") {
        return false;
    }

    let oldPos = tell(f) as u32;
    seek(f, 0, SEEK_END);
    let filesize = tell(f) as u32;

    let filesizeMod9 = filesize % 9;

    if filesize < 11 || filesize > 65536 || (filesizeMod9 != 0 && filesizeMod9 != 2) {
        // definitely not a BRR file
        seek(f, oldPos as i64, SEEK_SET);
        return false;
    }

    rewind(f);

    let mut blockBytes = filesize;
    if filesizeMod9 == 2 {
        // skip loop block word
        seek(f, 2, SEEK_CUR);
        blockBytes -= 2;
    }

    let numBlocks = blockBytes / 9;

    // if the first block is the last, this is very unlikely to be a real BRR sample
    let mut header = getc_u8(f);
    if header & 1 != 0 {
        seek(f, oldPos as i64, SEEK_SET);
        return false;
    }

    /* Test the shift range of a few blocks.
    ** While it's possible to have a shift value above 12 (illegal),
    ** it's rare in dumped BRR samples. I have personally seen 13,
    ** but never above, so let's test for >13 then.
    */
    let blocksToTest = numBlocks.min(8);
    for _ in 0..blocksToTest {
        let shift = header >> 4;
        if shift > 13 {
            seek(f, oldPos as i64, SEEK_SET);
            return false;
        }

        seek(f, 8, SEEK_CUR);
        header = getc_u8(f);
    }

    seek(f, oldPos as i64, SEEK_SET);
    true
}

unsafe fn decode_sample(nybble: i8, shift: i32, filter: i32) -> i16 {
    let mut smp: i32 = (nybble as i32).wrapping_shl(shift as u32) >> 1;
    if shift >= 13 {
        smp &= !2047; // invalid shift clamping
    }

    let (p1, p2) = (s1 as i32, s2 as i32);
    match filter {
        1 => {
            smp += (p1 * 15) >> 4;
        }

        2 => {
            smp += (p1 * 61) >> 5;
            smp -= (p2 * 15) >> 4;
        }

        3 => {
            smp += (p1 * 115) >> 6;
            smp -= (p2 * 13) >> 4;
        }

        _ => {}
    }

    // clamp as 16-bit, even if we decode into a 15-bit sample
    smp = smp.clamp(-32768, 32767);

    // 15-bit clip
    if smp & 16384 != 0 {
        smp |= !16383;
    } else {
        smp &= 16383;
    }

    // shuffle last samples (store as 15-bit sample)
    s2 = s1;
    s1 = smp as i16;

    (smp << 1) as i16 // multiply by two to get 16-bit scale
}

#[no_mangle]
pub unsafe extern "C" fn loadBRR(f: *mut File, filesize: u32) -> bool {
    let s = addr_of_mut!(tmpSmp);

    let mut blockBytes = filesize;
    let mut loopStart: u32 = 0;
    if filesize % 9 == 2 {
        // loop header present
        let mut loopStartBlock: u16 = 0; // (uninitialized in the C if the read fails)
        read_u16(f, &mut loopStartBlock);
        loopStart = brr_ratio(loopStartBlock as u32);
        blockBytes = blockBytes.wrapping_sub(2);
    }

    let mut sampleLength = brr_ratio(blockBytes);
    if !allocateSmpData(s, sampleLength as i32, true) {
        msg_box("Not enough memory!");
        return false;
    }

    let mut shift: u32 = 0;
    let mut filter: u32 = 0;
    let mut loopFlag = false;
    let mut endFlag = false;

    s1 = 0; // clear last BRR samples (for decoding)
    s2 = 0;

    // (the buffer holds blockBytes*16/9 samples, at least the 16 per 9 bytes written here)
    let mut ptr16 = (*s).dataPtr as *mut i16;
    for i in 0..blockBytes {
        let blockOffset = i % 9;
        let byte = getc_u8(f);

        if blockOffset == 0 {
            // this byte is the BRR header
            shift = (byte >> 4) as u32;
            filter = ((byte & 0x0C) >> 2) as u32;
            loopFlag = byte & 0x02 != 0;
            endFlag = byte & 0x01 != 0;
            continue;
        }

        // decode samples
        ptr16.write_unaligned(decode_sample((byte as i8) >> 4, shift as i32, filter as i32));
        ptr16 = ptr16.add(1);
        ptr16.write_unaligned(decode_sample(((byte << 4) as i8) >> 4, shift as i32, filter as i32));
        ptr16 = ptr16.add(1);

        if endFlag && blockOffset == 8 {
            sampleLength = brr_ratio(i + 1);
            break;
        }
    }

    // A last, partial block decodes fewer samples than blockBytes*16/9 counts
    // (e.g. 3 bytes: 4 samples for a length of 5); the C left the rest
    // uninitialized. Zero them.
    let written = ptr16.offset_from((*s).dataPtr as *mut i16) as u32;
    for k in written..sampleLength {
        ((*s).dataPtr as *mut i16).add(k as usize).write_unaligned(0);
    }
    #[cfg(test)]
    if written < sampleLength {
        // (the differential tests don't compare the data: the C's is undefined there)
        super::smp_common::SMP_DATA_UNINIT = true;
    }

    (*s).volume = 64;
    (*s).panning = 128;
    (*s).flags |= SAMPLE_16BIT;
    (*s).length = sampleLength as i32;

    if loopFlag {
        // XXX: Maybe this is not how to do it..?
        (*s).flags |= LOOP_FORWARD;
        (*s).loopStart = loopStart as i32;
        (*s).loopLength = sampleLength.wrapping_sub(loopStart) as i32;
    }

    true
}
