//! NoiseTracker/ProTracker (or compatible) MOD loader (port of
//! `modloaders/ft2_load_mod.c`).
//!
//! Data sanitation is done in the last stage of module loading (the driver),
//! so it isn't done here.

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ptr::addr_of_mut;

use super::common::*;
use crate::ft2_replayer::{setNoEnvelope, Note, Sample, LOOP_DISABLED, LOOP_FORWARD, LOOP_PINGPONG, MAX_CHANNELS};
use crate::ft2_tables::modPeriods;

const MOD_SMP_HDR_SIZE: usize = 30; // modSmpHdr_t
const MOD_HDR_SIZE: usize = 1084; // modHdr_t

// modHdr_t field offsets
const HDR_NAME: usize = 0;
const HDR_SMP: usize = 20;
const HDR_NUM_ORDERS: usize = 950;
const HDR_SONG_LOOP_START: usize = 951;
const HDR_ORDERS: usize = 952;
const HDR_ID: usize = 1080;

// supported 31-sample .MOD types
const FORMAT_MK: u8 = 0; // ProTracker or compatible
const FORMAT_FLT4: u8 = 1; // StarTrekker (4ch modules)
const FORMAT_FLT8: u8 = 2; // StarTrekker (8ch modules)
const FORMAT_FT2: u8 = 3; // FT2 or compatible (multi-channel)
const FORMAT_NT: u8 = 4; // NoiseTracker
const FORMAT_HMNT: u8 = 5; // His Master's NoiseTracker (special one)
const FORMAT_UNKNOWN: u8 = 6;

fn convert_pattern_effect(p: &mut Note, mod_format: u8) {
    if p.efx == 0xC {
        if p.efxData > 64 {
            p.efxData = 64;
        }
    } else if p.efx == 0x1 {
        if p.efxData == 0 {
            p.efx = 0;
        }
    } else if p.efx == 0x2 {
        if p.efxData == 0 {
            p.efx = 0;
        }
    } else if p.efx == 0x5 {
        if p.efxData == 0 {
            p.efx = 0x3;
        }
    } else if p.efx == 0x6 {
        if p.efxData == 0 {
            p.efx = 0x4;
        }
    } else if p.efx == 0xA {
        if p.efxData == 0 {
            p.efx = 0;
        }
    } else if p.efx == 0xE {
        // check if certain E commands are empty
        if p.efxData == 0x10 || p.efxData == 0x20 || p.efxData == 0xA0 || p.efxData == 0xB0 {
            p.efx = 0;
            p.efxData = 0;
        }
    }

    if mod_format == FORMAT_NT || mod_format == FORMAT_HMNT {
        // any Dxx == D00 in NT/HMNT
        if p.efx == 0xD {
            p.efxData = 0;
        }

        // effect F with param 0x00 does nothing in NT/HMNT
        if p.efx == 0xF && p.efxData == 0 {
            p.efx = 0;
        }
    } else if mod_format == FORMAT_FLT4 || mod_format == FORMAT_FLT8 {
        // Startrekker
        if p.efx == 0xE {
            // remove unsupported "assembly macros" command
            p.efx = 0;
            p.efxData = 0;
        }

        // Startrekker is always in vblank mode, and limits speed to 0x1F
        if p.efx == 0xF && p.efxData > 0x1F {
            p.efxData = 0x1F;
        }
    }
}

/// Decodes one 4-byte pattern cell into `p`.
fn decode_cell(p: &mut Note, b: &[u8], mod_format: u8) {
    // period to note
    let period = (((b[0] & 0x0F) as u16) << 8) | b[1] as u16;
    for note in 0..8 * 12 {
        if period >= modPeriods[note] {
            p.note = note as u8 + 1;
            break;
        }
    }

    p.instr = (b[0] & 0xF0) | (b[2] >> 4);
    p.efx = b[2] & 0x0F;
    p.efxData = b[3];
    convert_pattern_effect(p, mod_format);
}

#[no_mangle]
pub unsafe extern "C" fn loadMOD(f: *mut File, filesize: u32) -> bool {
    tmpLinearPeriodsFlag = false; // use Amiga periods

    let mut h = [0u8; MOD_HDR_SIZE];
    if (filesize as usize) < MOD_HDR_SIZE || read_bytes(f, &mut h) != MOD_HDR_SIZE {
        msg_box("Error: This file is either not a module, or is not supported.");
        return false;
    }

    let (mod_format, num_channels) = get_mod_type(&h[HDR_ID..HDR_ID + 4]);
    if mod_format == FORMAT_UNKNOWN {
        msg_box("Error: This file is either not a module, or is not supported.");
        return false;
    }

    if mod_format == FORMAT_MK && h[HDR_NUM_ORDERS] == 129 {
        h[HDR_NUM_ORDERS] = 127; // fixes a specific copy of beatwave.mod (FIXME: Do we want to keep this hack?)
    }

    let num_orders = h[HDR_NUM_ORDERS];
    if num_channels == 0 || !(1..=128).contains(&num_orders) {
        msg_box("Error: This file is either not a module, or is not supported.");
        return false;
    }

    let too_many_channels = num_channels as usize > MAX_CHANNELS;

    let song = addr_of_mut!(songTmp);
    (*song).numChannels = if too_many_channels { MAX_CHANNELS as i32 } else { num_channels as i32 };
    (*song).songLength = num_orders as u16;
    (*song).songLoopStart = h[HDR_SONG_LOOP_START] as u16;
    (*song).BPM = 125;
    (*song).speed = 6;

    (&mut (*song).orders)[..128].copy_from_slice(&h[HDR_ORDERS..HDR_ORDERS + 128]);

    for i in 0..31 {
        // copy over sample name if format isn't "His Master's Noisetracker" (junk sample names)
        if mod_format != FORMAT_HMNT {
            copy_name(&mut (*song).instrName[1 + i], &h[HDR_SMP + i * MOD_SMP_HDR_SIZE..], 22);
        }
    }

    copy_name(&mut (*song).name, &h[HDR_NAME..], 20);

    // count number of patterns
    let mut num_patterns: i32 = 0;
    for i in 0..128 {
        if mod_format == FORMAT_FLT8 {
            (*song).orders[i] >>= 1;
        }

        if (*song).orders[i] as i32 > num_patterns {
            num_patterns = (*song).orders[i] as i32;
        }
    }
    num_patterns += 1;

    // patterns

    let buf = &mut *addr_of_mut!(tmpBuffer);
    if mod_format != FORMAT_FLT8 {
        // normal pattern loading

        let num_ch = num_channels as usize;
        for i in 0..num_patterns as usize {
            if !allocateTmpPatt(i as i32, 64) {
                msg_box("Not enough memory!");
                return false;
            }

            read_bytes(f, &mut buf[..64 * num_ch * 4]);
            let patt = std::slice::from_raw_parts_mut(patternTmp[i], 64 * MAX_CHANNELS);

            let mut pos = 0usize;
            for row in 0..64 {
                for ch in 0..(*song).numChannels as usize {
                    decode_cell(&mut patt[row * MAX_CHANNELS + ch], &buf[pos..pos + 4], mod_format);
                    pos += 4;
                }

                if too_many_channels {
                    pos += (num_ch - MAX_CHANNELS) * 4;
                }
            }
        }
    } else {
        // FLT8 pattern loading

        for i in 0..num_patterns {
            if !allocateTmpPatt(i, 64) {
                msg_box("Not enough memory!");
                return false;
            }
        }

        for i in 0..(num_patterns * 2) as usize {
            let patt_num = i >> 1;
            let chn_offset = (i & 1) * 4;

            read_bytes(f, &mut buf[..64 * 4 * 4]);
            let patt = std::slice::from_raw_parts_mut(patternTmp[patt_num], 64 * MAX_CHANNELS);

            let mut pos = 0usize;
            for row in 0..64 {
                for ch in 0..4 {
                    decode_cell(&mut patt[row * MAX_CHANNELS + ch + chn_offset], &buf[pos..pos + 4], mod_format);
                    pos += 4;
                }
            }
        }
    }

    // samples

    for i in 0..31usize {
        let src = &mut h[HDR_SMP + i * MOD_SMP_HDR_SIZE..HDR_SMP + (i + 1) * MOD_SMP_HDR_SIZE];
        if be16(src, 22) == 0 {
            continue;
        }

        if !allocateTmpInstr(1 + i as i32) {
            msg_box("Not enough memory!");
            return false;
        }
        setNoEnvelope(instrTmp[1 + i]);
        let s: *mut Sample = addr_of_mut!((*instrTmp[1 + i]).smp[0]);

        // copy over sample name if format isn't "His Master's Noisetracker" (junk sample names)
        if mod_format != FORMAT_HMNT {
            for k in 0..22 {
                (*s).name[k] = (*song).instrName[1 + i][k];
            }
        }

        if mod_format == FORMAT_HMNT {
            // finetune in "His Master's NoiseTracker" is different
            src[24] = (src[24].wrapping_neg() & 0x1F) >> 1; // one more bit of precision, + inverted
        }

        (*s).length = 2 * be16(src, 22) as i32;
        (*s).finetune = ((src[24] & 0x0F) << 4) as i8; // FINETUNE_MOD2XM()
        (*s).volume = src[25];
        (*s).loopStart = 2 * be16(src, 26) as i32;
        (*s).loopLength = 2 * be16(src, 28) as i32;

        // fix for poorly converted STK (< v2.5) -> PT/NT modules
        if (*s).loopLength > 2 && (*s).loopStart + (*s).loopLength > (*s).length {
            if ((*s).loopStart >> 1) + (*s).loopLength <= (*s).length {
                (*s).loopStart >>= 1;
            }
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

        if (*s).flags & (LOOP_FORWARD | LOOP_PINGPONG) == LOOP_DISABLED {
            // clear loopLength and loopStart on non-looping samples...
            (*s).loopLength = 0;
            (*s).loopStart = 0;
        }
    }

    if too_many_channels {
        msg_box("Warning: Module contains >32 channels. The extra channels will be discarded!");
    }

    true
}

/// Returns (format, number of channels) for a 4-byte .MOD ID.
fn get_mod_type(id: &[u8]) -> (u8, u8) {
    let is_id = |s: &[u8; 4]| id == s;

    if is_id(b"M.K.") || is_id(b"M!K!") || is_id(b"NSMS") || is_id(b"LARD") || is_id(b"PATT") {
        (FORMAT_MK, 4) // ProTracker or compatible
    } else if is_digit(id[0]) && id[1] == b'C' && id[2] == b'H' && id[3] == b'N' {
        // xCHN
        (FORMAT_FT2, id[0] - b'0')
    } else if is_digit(id[0]) && is_digit(id[1]) && id[2] == b'C' && id[3] == b'H' {
        // xxCH
        (FORMAT_FT2, (id[0] - b'0') * 10 + (id[1] - b'0'))
    } else if is_digit(id[0]) && is_digit(id[1]) && id[2] == b'C' && id[3] == b'N' {
        // xxCN (load as xxCH)
        (FORMAT_FT2, (id[0] - b'0') * 10 + (id[1] - b'0'))
    } else if is_id(b"CD61") || is_id(b"CD81") {
        // Octalyser (Atari)
        (FORMAT_FT2, id[2] - b'0')
    } else if id[0] == b'F' && id[1] == b'A' && id[2] == b'0' && (b'4'..=b'8').contains(&id[3]) {
        // FA0x (Digital Tracker, Atari)
        (FORMAT_FT2, id[3] - b'0')
    } else if is_id(b"OKTA") || is_id(b"OCTA") {
        // Oktalyzer (as .MOD format)
        (FORMAT_FT2, 8)
    } else if is_id(b"FLT4") || is_id(b"EXO4") {
        (FORMAT_FLT4, 4) // StarTrekker 4ch
    } else if is_id(b"FLT8") || is_id(b"EXO8") {
        (FORMAT_FLT8, 8) // StarTrekker 8ch
    } else if is_id(b"N.T.") {
        (FORMAT_NT, 4) // NoiseTracker
    } else if is_id(b"M&K!") || is_id(b"FEST") {
        (FORMAT_HMNT, 4) // His Master's NoiseTracker (special one)
    } else {
        (FORMAT_UNKNOWN, 4)
    }
}
