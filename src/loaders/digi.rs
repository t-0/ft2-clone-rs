//! DIGI Booster (non-Pro) module loader (port of `modloaders/ft2_load_digi.c`).
//!
//! Data sanitation is done in the last stage of module loading (the driver),
//! so it isn't done here.

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ptr::addr_of_mut;

use super::common::*;
use crate::ft2_replayer::{setNoEnvelope, Note, Sample, LOOP_FORWARD, MAX_CHANNELS};
use crate::ft2_tables::ptPeriods;

pub(crate) const DIGI_HDR_SIZE: usize = 1572; // digiHdr_t

// digiHdr_t field offsets
pub(crate) const HDR_NUM_CHANNELS: usize = 25;
pub(crate) const HDR_PACKED_PATTERNS_FLAG: usize = 26;
pub(crate) const HDR_NUM_PATTERNS: usize = 46;
pub(crate) const HDR_NUM_ORDERS: usize = 47;
pub(crate) const HDR_ORDERS: usize = 48;
pub(crate) const HDR_SMP_LENGTH: usize = 176;
pub(crate) const HDR_SMP_LOOP_START: usize = 300;
pub(crate) const HDR_SMP_LOOP_LENGTH: usize = 424;
pub(crate) const HDR_SMP_VOLUME: usize = 548;
pub(crate) const HDR_SMP_FINETUNE: usize = 579;
pub(crate) const HDR_NAME: usize = 610;
pub(crate) const HDR_SMP_NAME: usize = 642;

/// Set when the C loader would have read uninitialized memory or overflowed
/// a buffer on the current file (tests only; the results can't be compared then).
#[cfg(test)]
pub(crate) static mut c_ub_hit: bool = false;

#[inline]
fn c_ub() {
    #[cfg(test)]
    unsafe {
        c_ub_hit = true;
    }
}

fn convert_pattern_effect(p: &mut Note) {
    if p.efx == 0x8 {
        // Robot effect (not supported)
        p.efx = 0;
        p.efxData = 0;
    } else if p.efx == 0xE {
        match p.efxData >> 4 {
            0x3 => {
                // backwards play (not supported)
                p.efx = 0;
                p.efxData = 0;
            }
            0x4 => p.efxData = 0xC0, // stop sample (convert to EC0)
            0x8 => {
                // high sample offset (not supported)
                p.efx = 0;
                p.efxData = 0;
            }
            0x9 => {
                // retrace (not supported)
                p.efx = 0;
                p.efxData = 0;
            }
            _ => {}
        }
    }
}

/// Decodes one 4-byte pattern cell into `p`.
fn decode_cell(p: &mut Note, b: &[u8]) {
    // period to note
    let period = (((b[0] & 0x0F) as u16) << 8) | b[1] as u16;
    for note in 0..3 * 12 {
        if period >= ptPeriods[note] {
            p.note = 1 + (3 * 12) + note as u8;
            break;
        }
    }

    p.instr = (b[0] & 0xF0) | (b[2] >> 4);
    p.efx = b[2] & 0x0F;
    p.efxData = b[3];
    convert_pattern_effect(p);
}

#[no_mangle]
pub unsafe extern "C" fn loadDIGI(f: *mut File, filesize: u32) -> bool {
    tmpLinearPeriodsFlag = false; // use Amiga periods

    let mut h = [0u8; DIGI_HDR_SIZE];
    if (filesize as usize) < DIGI_HDR_SIZE || read_bytes(f, &mut h) != DIGI_HDR_SIZE {
        msg_box("Error: This file is either not a module, or is not supported.");
        return false;
    }

    let num_channels = h[HDR_NUM_CHANNELS];
    if !(1..=8).contains(&num_channels) {
        msg_box("Error: This file is either not a module, or is not supported.");
        return false;
    }

    let num_orders = h[HDR_NUM_ORDERS].wrapping_add(1);
    let num_patterns = h[HDR_NUM_PATTERNS].wrapping_add(1);

    if !(1..=128).contains(&num_orders) {
        msg_box("Error: This file is either not a module, or is not supported.");
        return false;
    }

    let song = addr_of_mut!(songTmp);
    (&mut (*song).orders)[..128].copy_from_slice(&h[HDR_ORDERS..HDR_ORDERS + 128]);
    copy_name(&mut (*song).name, &h[HDR_NAME..], 20);
    (*song).numChannels = num_channels as i32;
    (*song).songLength = num_orders as u16;
    (*song).BPM = 125;
    (*song).speed = 6;

    // patterns

    let num_ch = num_channels as usize;
    let buf = &mut *addr_of_mut!(tmpBuffer);
    for i in 0..num_patterns as usize {
        if !allocateTmpPatt(i as i32, 64) {
            msg_box("Not enough memory!");
            return false;
        }
        let patt = std::slice::from_raw_parts_mut(patternTmp[i], 64 * MAX_CHANNELS);

        if h[HDR_PACKED_PATTERNS_FLAG] != 0 {
            // compressed pattern

            // (uninitialized in the C if this read fails; 0 here, which skips the pattern)
            let mut patt_size: u16 = 0;
            let mut b = [0u8; 2];
            if read_exact(f, &mut b) {
                patt_size = u16::from_be_bytes(b);
            } else {
                c_ub();
            }

            if patt_size >= 64 {
                // (uninitialized in the C on a short read; zeroed here)
                let mut bit_masks = [0u8; 64];
                if read_bytes(f, &mut bit_masks) != 64 {
                    c_ub();
                }

                read_bytes(f, &mut buf[..patt_size as usize - 64]);

                let mut pos = 0usize;
                for row in 0..64 {
                    let mut bit: u8 = 128;
                    for ch in 0..num_ch {
                        if bit_masks[row] & bit != 0 {
                            decode_cell(&mut patt[row * MAX_CHANNELS + ch], &buf[pos..pos + 4]);
                            pos += 4;
                        }
                        bit >>= 1;
                    }
                }
            }
        } else {
            // uncompressed pattern

            read_bytes(f, &mut buf[..64 * num_ch * 4]);

            let mut pos = 0usize;
            for ch in 0..num_ch {
                for row in 0..64 {
                    decode_cell(&mut patt[row * MAX_CHANNELS + ch], &buf[pos..pos + 4]);
                    pos += 4;
                }
            }
        }
    }

    // samples

    for i in 0..31usize {
        let smp_name = &h[HDR_SMP_NAME + i * 30..];
        copy_name(&mut (*song).instrName[1 + i], smp_name, 22);
        if le32(&h, HDR_SMP_LENGTH + i * 4) == 0 {
            continue;
        }

        if !allocateTmpInstr(1 + i as i32) {
            msg_box("Not enough memory!");
            return false;
        }
        setNoEnvelope(instrTmp[1 + i]);
        let s: *mut Sample = addr_of_mut!((*instrTmp[1 + i]).smp[0]);

        copy_name(&mut (*s).name, smp_name, 22);

        (*s).length = be32(&h, HDR_SMP_LENGTH + i * 4) as i32;
        (*s).finetune = ((h[HDR_SMP_FINETUNE + i] & 0x0F) << 4) as i8; // FINETUNE_MOD2XM()
        (*s).volume = h[HDR_SMP_VOLUME + i];
        (*s).loopStart = be32(&h, HDR_SMP_LOOP_START + i * 4) as i32;
        (*s).loopLength = be32(&h, HDR_SMP_LOOP_LENGTH + i * 4) as i32;

        if (*s).loopLength < 2 {
            (*s).loopLength = 2;
        }

        // fix overflown loop (wrapping: corrupt values can overflow, UB in the C)
        if (*s).loopStart.wrapping_add((*s).loopLength) > (*s).length {
            if (*s).loopStart >= (*s).length {
                (*s).loopStart = 0;
                (*s).loopLength = 0;
            } else {
                (*s).loopLength = (*s).length.wrapping_sub((*s).loopStart);
            }
        }

        if (*s).loopStart.wrapping_add((*s).loopLength) > 2 {
            (*s).flags |= LOOP_FORWARD; // enable loop
        } else {
            (*s).loopStart = 0;
            (*s).loopLength = 0;
        }

        if !allocateSmpData(s, (*s).length, false) {
            msg_box("Not enough memory!");
            return false;
        }

        // (C: fread(s->dataPtr, 1, s->length, f). A small negative length (corrupt
        // file) gets a tiny allocation and then reads the rest of the file into
        // it, overflowing the heap; nothing is read here instead.)
        if (*s).length < 0 {
            c_ub();
        }
        let len = (*s).length.max(0) as usize;
        let bytes_read = fread((*s).dataPtr as *mut _, 1, len, f) as i32;
        if bytes_read < (*s).length {
            let bytes_to_clear = (*s).length - bytes_read;
            std::ptr::write_bytes((*s).dataPtr.add(bytes_read as usize), 0, bytes_to_clear as usize);
        }
    }

    true
}
