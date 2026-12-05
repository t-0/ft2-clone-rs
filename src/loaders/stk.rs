//! Ultimate SoundTracker (or compatible) STK loader (port of
//! `modloaders/ft2_load_stk.c`).
//!
//! Data sanitation is done in the last stage of module loading (the driver),
//! so it isn't done here.

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ptr::addr_of_mut;

use super::common::*;
use crate::ft2_replayer::{setNoEnvelope, Sample, LOOP_FORWARD, MAX_CHANNELS};
use crate::ft2_tables::ptPeriods;

const MOD_SMP_HDR_SIZE: usize = 30; // modSmpHdr_t
const STK_HDR_SIZE: usize = 600; // stkHdr_t

// stkHdr_t field offsets
const HDR_NAME: usize = 0;
const HDR_SMP: usize = 20;
const HDR_NUM_ORDERS: usize = 470;
const HDR_CIA_VAL: usize = 471;
const HDR_ORDERS: usize = 472;

#[no_mangle]
pub unsafe extern "C" fn loadSTK(f: *mut File, filesize: u32) -> bool {
    tmpLinearPeriodsFlag = false; // use Amiga periods

    let mut very_late_stk_ver_flag = false; // "DFJ SoundTracker III" nad later
    let mut late_stk_ver_flag = false; // "TJC SoundTracker II" and later

    let mut h = [0u8; STK_HDR_SIZE];
    if (filesize as usize) < STK_HDR_SIZE || read_bytes(f, &mut h) != STK_HDR_SIZE {
        msg_box("Error: This file is either not a module, or is not supported.");
        return false;
    }

    let mut cia_val = h[HDR_CIA_VAL];
    if cia_val == 0 {
        // a CIA value of 0 results in 120
        cia_val = 120;
    }

    let num_orders = h[HDR_NUM_ORDERS];
    if !(1..=128).contains(&num_orders) || cia_val > 220 {
        msg_box("Error: This file is either not a module, or is not supported.");
        return false;
    }

    let song = addr_of_mut!(songTmp);
    (&mut (*song).orders)[..128].copy_from_slice(&h[HDR_ORDERS..HDR_ORDERS + 128]);

    (*song).numChannels = 4;
    (*song).songLength = num_orders as u16;
    (*song).BPM = 125;
    (*song).speed = 6;

    for i in 0..15 {
        let src = &h[HDR_SMP + i * MOD_SMP_HDR_SIZE..];
        copy_name(&mut (*song).instrName[1 + i], src, 22);

        /* Only late versions of Ultimate SoundTracker supports samples larger than 9999 bytes.
        ** If found, we know for sure that this is a late STK module.
        */
        let sample_len = 2 * be16(src, 22) as i32;
        if sample_len > 9999 {
            late_stk_ver_flag = true;
        }
    }

    // jjk55.mod by Jesper Kyd has a bogus STK tempo value that should be ignored (hackish!)
    // (C: strcmp("jjk55", header.name))
    if &h[HDR_NAME..HDR_NAME + 6] == b"jjk55\0" {
        cia_val = 120;
    }

    if cia_val != 120 {
        // 120 is a special case and means 50Hz (125BPM)
        if cia_val > 220 {
            cia_val = 220;
        }

        // convert UST tempo to BPM
        let cia_period: u16 = (240 - cia_val as u16) * 122;

        let d_hz = 709379.0 / (cia_period as i32 + 1) as f64; // +1, CIA triggers on underflow

        (*song).BPM = ((d_hz * (125.0 / 50.0)) + 0.5) as u16;
    }

    copy_name(&mut (*song).name, &h[HDR_NAME..], 20);

    // count number of patterns
    let mut num_patterns: i32 = 0;
    for i in 0..128 {
        if (*song).orders[i] as i32 > num_patterns {
            num_patterns = (*song).orders[i] as i32;
        }
    }
    num_patterns += 1;

    // patterns

    let buf = &mut *addr_of_mut!(tmpBuffer);
    for i in 0..num_patterns as usize {
        if !allocateTmpPatt(i as i32, 64) {
            msg_box("Not enough memory!");
            return false;
        }

        read_bytes(f, &mut buf[..64 * 4 * 4]);
        let patt = std::slice::from_raw_parts_mut(patternTmp[i], 64 * MAX_CHANNELS);

        let mut pos = 0usize;
        for row in 0..64 {
            for ch in 0..4 {
                let b = &buf[pos..pos + 4];
                pos += 4;
                let p = &mut patt[row * MAX_CHANNELS + ch];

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

                if p.efx == 0xC || p.efx == 0xD || p.efx == 0xE {
                    // "TJC SoundTracker II" and later
                    late_stk_ver_flag = true;
                }

                if p.efx == 0xF {
                    // "DFJ SoundTracker III" and later
                    late_stk_ver_flag = true;
                    very_late_stk_ver_flag = true;
                }

                // (the 1/2/5/6/A cases set efxData, not efx, like the C)
                if p.efx == 0xC {
                    if p.efxData > 64 {
                        p.efxData = 64;
                    }
                } else if p.efx == 0x1 {
                    if p.efxData == 0 {
                        p.efxData = 0;
                    }
                } else if p.efx == 0x2 {
                    if p.efxData == 0 {
                        p.efxData = 0;
                    }
                } else if p.efx == 0x5 {
                    if p.efxData == 0 {
                        p.efxData = 0x3;
                    }
                } else if p.efx == 0x6 {
                    if p.efxData == 0 {
                        p.efxData = 0x4;
                    }
                } else if p.efx == 0xA {
                    if p.efxData == 0 {
                        p.efxData = 0;
                    }
                } else if p.efx == 0xE {
                    // check if certain E commands are empty
                    if p.efxData == 0x10 || p.efxData == 0x20 || p.efxData == 0xA0 || p.efxData == 0xB0 {
                        p.efx = 0;
                        p.efxData = 0;
                    }
                }
            }
        }
    }

    // pattern command conversion
    for i in 0..num_patterns as usize {
        if patternTmp[i].is_null() {
            continue;
        }
        let patt = std::slice::from_raw_parts_mut(patternTmp[i], 64 * MAX_CHANNELS);

        for row in 0..64 {
            for ch in 0..(*song).numChannels as usize {
                let p = &mut patt[row * MAX_CHANNELS + ch];

                // convert STK effects to PT effects

                if !late_stk_ver_flag {
                    // old SoundTracker 1.x commands

                    if p.efx == 1 {
                        // arpeggio
                        p.efx = 0;
                    } else if p.efx == 2 {
                        // pitch slide
                        if p.efxData & 0xF0 != 0 {
                            // pitch slide down
                            p.efx = 2;
                            p.efxData >>= 4;
                        } else if p.efxData & 0x0F != 0 {
                            // pitch slide up
                            p.efx = 1;
                        }
                    }
                } else {
                    // "DFJ SoundTracker II" or later

                    if p.efx == 0xD {
                        if very_late_stk_ver_flag {
                            // "DFJ SoundTracker III" or later
                            // pattern break w/ no param (param must be cleared to fix some songs)
                            p.efxData = 0;
                        } else {
                            // volume slide
                            p.efx = 0xA;
                        }
                    }
                }

                // effect F with param 0x00 does nothing in UST/STK (I think)
                if p.efx == 0xF && p.efxData == 0 {
                    p.efx = 0;
                }
            }
        }
    }

    // samples

    for i in 0..15usize {
        let src = &h[HDR_SMP + i * MOD_SMP_HDR_SIZE..HDR_SMP + (i + 1) * MOD_SMP_HDR_SIZE];
        if be16(src, 22) == 0 {
            continue;
        }

        if !allocateTmpInstr(1 + i as i32) {
            msg_box("Not enough memory!");
            return false;
        }
        setNoEnvelope(instrTmp[1 + i]);
        let s: *mut Sample = addr_of_mut!((*instrTmp[1 + i]).smp[0]);

        copy_name(&mut (*s).name, src, 22);

        (*s).volume = src[25];
        (*s).length = 2 * be16(src, 22) as i32;
        (*s).loopStart = be16(src, 26) as i32; // in STK, loopStart = bytes, not words
        (*s).loopLength = 2 * be16(src, 28) as i32;

        if (*s).loopLength < 2 {
            (*s).loopLength = 2;
        }

        // fix overflown loop
        if (*s).loopStart + (*s).loopLength > (*s).length {
            if (*s).loopStart >= (*s).length {
                (*s).loopStart = 0;
                (*s).loopLength = 0;
            } else {
                (*s).loopLength = (*s).length - (*s).loopStart;
            }
        }

        if (*s).loopStart + (*s).loopLength > 2 {
            (*s).flags |= LOOP_FORWARD; // enable loop
        } else {
            (*s).loopLength = 0;
            (*s).loopStart = 0;
        }

        /* In STK, only the loop area of a looped sample is played.
        ** Skip loading of eventual data present before loop start.
        */
        if (*s).loopStart > 0 && (*s).loopLength < (*s).length {
            (*s).length -= (*s).loopStart;
            seek(f, (*s).loopStart as i64, SEEK_CUR);
            (*s).loopStart = 0;
        }

        if !allocateSmpData(s, (*s).length, false) {
            msg_box("Not enough memory!");
            return false;
        }

        let len = (*s).length as usize;
        let bytes_read = fread((*s).dataPtr as *mut _, 1, len, f);
        if bytes_read < len {
            std::ptr::write_bytes((*s).dataPtr.add(bytes_read), 0, len - bytes_read);
        }
    }

    true
}
