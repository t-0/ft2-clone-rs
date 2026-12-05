//! Scream Tracker 2 STM loader (port of `modloaders/ft2_load_stm.c`).
//!
//! Data sanitation is done in the last stage of module loading (the driver),
//! so it isn't done here.

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ptr::addr_of_mut;

use super::common::*;
use crate::ft2_replayer::{setNoEnvelope, setSampleC4Hz, Sample, LOOP_FORWARD, MAX_CHANNELS, NOTE_OFF};

const STM_SMP_HDR_SIZE: usize = 32; // stmSmpHdr_t
const STM_HDR_SIZE: usize = 48 + 31 * STM_SMP_HDR_SIZE; // stmHdr_t

const stmEfx: [u8; 16] = [0, 0, 11, 0, 10, 2, 1, 3, 4, 7, 0, 5, 6, 0, 0, 0];

#[no_mangle]
pub unsafe extern "C" fn loadSTM(f: *mut File, filesize: u32) -> bool {
    tmpLinearPeriodsFlag = false; // use Amiga periods

    if (filesize as usize) < STM_HDR_SIZE {
        msg_box("Error: This file is either not a module, or is not supported.");
        return false;
    }

    let mut h = [0u8; STM_HDR_SIZE];
    if read_bytes(f, &mut h) != STM_HDR_SIZE {
        msg_box("Error: This file is either not a module, or is not supported.");
        return false;
    }

    let type_ = h[29];
    let ver_minor = h[31];
    let header_tempo = h[32];
    let num_patterns = h[33];

    if type_ != 2 {
        msg_box("Error loading STM: Incompatible module!");
        return false;
    }

    let song = addr_of_mut!(songTmp);
    (*song).numChannels = 4;

    let max_orders: usize = if ver_minor == 0 { 64 } else { 128 };
    read_bytes(f, &mut (&mut (*song).orders)[..max_orders]);

    // count number of orders (song length)
    (*song).songLength = 0;
    for i in 0..max_orders {
        if (*song).orders[i] >= 99 {
            break;
        }

        (*song).songLength += 1;
    }

    if (*song).songLength == 0 {
        (*song).songLength = 1;
    }

    // clear unused orders
    (&mut (*song).orders)[(*song).songLength as usize..].fill(0);

    copy_name(&mut (*song).name, &h[0..], 20);

    let mut tempo = header_tempo;
    if ver_minor < 21 {
        tempo = (((tempo / 10) as u32) << 4).wrapping_add((tempo % 10) as u32) as u8;
    }

    if tempo == 0 {
        tempo = 96;
    }

    (*song).BPM = stm_tempo_to_bpm(tempo);
    (*song).speed = (header_tempo >> 4) as u16;

    // patterns

    for i in 0..num_patterns as usize {
        if !allocateTmpPatt(i as i32, 64) {
            msg_box("Not enough memory!");
            return false;
        }

        let buf = &mut *addr_of_mut!(tmpBuffer);
        fread(buf.as_mut_ptr() as *mut _, 1, 64 * 4 * 4, f);

        let mut patt_ptr = 0usize;
        for row in 0..64usize {
            for ch in 0..4usize {
                let d = &buf[patt_ptr..patt_ptr + 4];
                patt_ptr += 4;

                let p = &mut *patternTmp[i].add(row * MAX_CHANNELS + ch);

                if d[0] == 254 {
                    p.note = NOTE_OFF;
                } else if d[0] < 96 {
                    p.note = (12 * (d[0] >> 4)) + (25 + (d[0] & 0x0F));
                    if p.note > 96 {
                        p.note = 0;
                    }
                } else {
                    p.note = 0;
                }

                p.instr = d[1] >> 3;

                let vol = (d[1] & 7) + ((d[2] & 0xF0) >> 1);
                if vol <= 64 {
                    p.vol = 0x10 + vol;
                }

                p.efxData = d[3];

                let efx = d[2] & 0x0F;
                if efx == 1 {
                    // set speed
                    p.efx = 15;

                    if ver_minor < 21 {
                        p.efxData = (((p.efxData / 10) as u32) << 4).wrapping_add((p.efxData % 10) as u32) as u8;
                    }

                    p.efxData >>= 4;
                    if p.efxData == 0 {
                        p.efx = 0;
                    }
                } else if efx == 3 {
                    // pattern break
                    p.efx = 13;
                    p.efxData = 0;
                } else if efx == 2 || (4..=12).contains(&efx) {
                    p.efx = stmEfx[efx as usize]; // convert to XM effect

                    if p.efx == 0xA {
                        // volume slide
                        if p.efxData & 0x0F != 0 {
                            p.efxData &= 0x0F;
                        } else {
                            p.efxData &= 0xF0;
                        }
                    }
                } else {
                    p.efxData = 0;
                }
            }
        }
    }

    // samples

    for i in 0..31usize {
        let sh = &h[48 + i * STM_SMP_HDR_SIZE..48 + (i + 1) * STM_SMP_HDR_SIZE];
        let name = &sh[0..12];
        let mut length = le16(sh, 16);
        let loop_start = le16(sh, 18);
        let loop_end = le16(sh, 20);
        let volume = sh[22];
        let mid_c_freq = le16(sh, 24);

        copy_name(&mut (*song).instrName[1 + i], name, 12);

        if length > 0 {
            if !allocateTmpInstr(1 + i as i32) {
                msg_box("Not enough memory!");
                return false;
            }
            setNoEnvelope(instrTmp[i]); // (sic: the C uses the wrong index here)
            let s: *mut Sample = addr_of_mut!((*instrTmp[1 + i]).smp[0]);

            copy_name(&mut (*s).name, name, 12);

            // non-FT2: fixes "acidlamb.stm" and other broken STMs
            let offset_in_file = tell(f) as u32;
            if offset_in_file.wrapping_add(length as u32) > filesize {
                length = filesize.wrapping_sub(offset_in_file) as u16;
            }

            if !allocateSmpData(s, length as i32, false) {
                msg_box("Not enough memory!");
                return false;
            }

            (*s).length = length as i32;
            (*s).volume = volume;
            (*s).loopStart = loop_start as i32;
            (*s).loopLength = loop_end as i32 - loop_start as i32;
            setSampleC4Hz(s, mid_c_freq as f64);

            if (*s).loopStart < (*s).length && loop_end as i32 > (*s).loopStart && loop_end != 0xFFFF {
                if (*s).loopStart + (*s).loopLength > (*s).length {
                    (*s).loopLength = (*s).length - (*s).loopStart;
                }

                (*s).flags |= LOOP_FORWARD;
            } else {
                (*s).loopStart = 0;
                (*s).loopLength = 0;
            }

            if offset_in_file < filesize {
                let ok = (*s).length > 0 && fread((*s).dataPtr as *mut _, (*s).length as usize, 1, f) == 1;
                if !ok {
                    msg_box("General I/O error during loading! Possibly corrupt module?");
                    return false;
                }
            }
        }
    }

    true
}

/// Ported from original ST2.3 replayer code.
fn stm_tempo_to_bpm(tempo: u8) -> u16 {
    const SLOWDOWNS: [u8; 16] = [140, 50, 25, 15, 10, 7, 6, 4, 3, 3, 2, 2, 2, 2, 1, 1];
    let mut hz: u16 = 50;

    hz = hz.wrapping_sub(((SLOWDOWNS[(tempo >> 4) as usize] as u32 * (tempo & 15) as u32) >> 4) as u16); // can and will underflow

    let bpm = (hz << 1).wrapping_add(hz >> 1); // BPM = hz * 2.5
    bpm // result can be slightly off, but close enough...
}
