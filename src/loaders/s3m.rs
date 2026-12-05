//! Scream Tracker 3 (or compatible) S3M loader (port of `modloaders/ft2_load_s3m.c`).
//!
//! Data sanitation is done in the last stage of module loading (the driver),
//! so it isn't done here.

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ffi::{c_char, CString};
use crate::ft2_config::config;
use std::ptr::addr_of_mut;

use super::common::*;
use crate::ft2_replayer::{
    conv16BitSample, conv8BitSample, setNoEnvelope, setSampleC4Hz, Note, Sample, LOOP_FORWARD, MAX_CHANNELS, MAX_INST,
    MAX_ORDERS, MAX_PATTERNS, NOTE_OFF, SAMPLE_16BIT,
};

const S3M_HDR_SIZE: usize = 96; // s3mHdr_t
const S3M_SMP_HDR_SIZE: usize = 80; // s3mSmpHdr_t

extern "C" {
    fn configToggleImportWarning();
}

extern "C" fn toggle_import_warning() {
    unsafe { configToggleImportWarning() }
}

#[no_mangle]
pub unsafe extern "C" fn loadS3M(f: *mut File, filesize: u32) -> bool {
    let mut pattern_offsets = [0i32; 256];
    let mut sample_offsets = [0i32; 256];

    tmpLinearPeriodsFlag = false; // use Amiga periods

    if (filesize as usize) < S3M_HDR_SIZE {
        msg_box("Error: This file is either not a module, or is not supported.");
        return false;
    }

    let mut h = [0u8; S3M_HDR_SIZE];
    if read_bytes(f, &mut h) != S3M_HDR_SIZE {
        msg_box("Error: This file is either not a module, or is not supported.");
        return false;
    }

    let type_ = h[29];
    let num_orders = le16(&h, 32) as i16;
    let num_samples = le16(&h, 34) as i16;
    let num_patterns = le16(&h, 36) as i16;
    let ffi = le16(&h, 42);
    let speed = h[49];
    let bpm = h[50];

    if num_samples as i32 > MAX_INST as i32
        || num_orders as i32 > MAX_ORDERS as i32
        || num_patterns as i32 > MAX_PATTERNS as i32
        || type_ != 16
        || !(1..=2).contains(&ffi)
    {
        msg_box("Error loading .s3m: Incompatible module!");
        return false;
    }

    let song = addr_of_mut!(songTmp);

    (*song).orders = [255; MAX_ORDERS]; // pad by 255
    if !read_orders(f, &mut (*song).orders, num_orders) {
        msg_box("General I/O error during loading! Is the file in use?");
        return false;
    }

    (*song).songLength = num_orders as u16;

    // remove pattern separators (254)
    let mut removed_orders: i32 = 0;
    let mut offset: usize = 0;
    for i in 0..(*song).songLength as usize {
        if (*song).orders[i] != 254 {
            (*song).orders[offset] = (*song).orders[i];
            offset += 1;
        } else {
            removed_orders += 1;
        }
    }

    if removed_orders <= (*song).songLength as i32 {
        (*song).songLength = (*song).songLength.wrapping_sub(removed_orders as u16);
    } else {
        (*song).songLength = 1;
    }

    for i in 1..(*song).songLength as usize {
        if (*song).orders[i] == 255 {
            (*song).songLength = i as u16;
            break;
        }
    }

    // clear unused song table entries
    if (*song).songLength < 255 {
        (&mut (*song).orders)[(*song).songLength as usize..255].fill(0);
    }

    copy_name(&mut (*song).name, &h[0..], 20);

    (*song).BPM = bpm as u16;
    (*song).speed = speed as u16;

    let mut tmp_u16: u16 = 0;

    // load sample offsets
    for i in 0..num_samples.max(0) as usize {
        if !read_u16(f, &mut tmp_u16) {
            msg_box("General I/O error during loading! Is the file in use?");
            return false;
        }

        sample_offsets[i] = (tmp_u16 as i32) << 4;
    }

    // load pattern offsets
    for i in 0..num_patterns.max(0) as usize {
        if !read_u16(f, &mut tmp_u16) {
            msg_box("General I/O error during loading! Is the file in use?");
            return false;
        }

        pattern_offsets[i] = (tmp_u16 as i32) << 4;
    }

    // patterns

    let mut highest_channel: i32 = 0;
    for i in 0..num_patterns.max(0) as usize {
        if pattern_offsets[i] == 0 {
            continue; // empty pattern
        }

        let mut alastnfo = [0u8; 32];
        let mut alastefx = [0u8; 32];
        let mut alastvibnfo = [0u8; 32];
        let mut alastGxxInstr = [0u8; 32];

        seek(f, pattern_offsets[i] as i64, SEEK_SET);
        if eof(f) {
            continue;
        }

        let mut packed_patt_len: u16 = 0;
        if !read_u16(f, &mut packed_patt_len) {
            msg_box("General I/O error during loading! Is the file in use?");
            return false;
        }

        if packed_patt_len > 0 && packed_patt_len <= 12288 {
            if !allocateTmpPatt(i as i32, 64) {
                msg_box("Not enough memory!");
                return false;
            }
            let p = patternTmp[i];

            let buf = &mut *addr_of_mut!(tmpBuffer);
            fread(buf.as_mut_ptr() as *mut _, 1, packed_patt_len as usize, f);

            // (index can't exceed packedPattLen+4, well within tmpBuffer)
            let mut index: usize = 0;
            let mut row: u16 = 0;
            while index < packed_patt_len as usize {
                let bits = buf[index];
                index += 1;

                if bits == 0 {
                    row += 1;
                    if row >= 64 {
                        break;
                    }
                    continue;
                }

                let chn = (bits & 31) as usize;
                if chn as i32 > highest_channel {
                    highest_channel = chn as i32;
                }

                let mut n = Note { note: 0, instr: 0, vol: 0, efx: 0, efxData: 0 };

                // note and sample
                if bits & 32 != 0 {
                    n.note = buf[index];
                    n.instr = buf[index + 1];
                    index += 2;

                    if n.instr as usize > MAX_INST {
                        n.instr = 0;
                    }

                    if n.note == 254 {
                        n.note = NOTE_OFF;
                    } else if n.note == 255 {
                        n.note = 0;
                    } else {
                        n.note = (1 + (n.note & 0xF) as i32 + (n.note >> 4) as i32 * 12) as u8;
                        if n.note > 96 {
                            n.note = 0;
                        }
                    }
                }

                // volume column
                if bits & 64 != 0 {
                    n.vol = buf[index];
                    index += 1;

                    if n.vol <= 64 {
                        n.vol += 0x10;
                    } else {
                        n.vol = 0;
                    }
                }

                // effect
                if bits & 128 != 0 {
                    n.efx = buf[index];
                    n.efxData = buf[index + 1];
                    index += 2;

                    convert_effect(&mut n, chn, &mut alastnfo, &mut alastefx, &mut alastvibnfo, &alastGxxInstr);
                }

                if n.instr != 0 && n.efx != 3 {
                    alastGxxInstr[chn] = n.instr;
                }

                // (row < 64 and chn < 32 here, inside the 64-row pattern)
                *p.add(row as usize * MAX_CHANNELS + chn) = n;
            }
        }
    }

    (*song).numChannels = highest_channel + 1;

    // samples

    let mut adlib_ins_warn = false;
    for i in 0..num_samples.max(0) as usize {
        if sample_offsets[i] == 0 {
            continue;
        }

        seek(f, sample_offsets[i] as i64, SEEK_SET);

        let mut sh = [0u8; S3M_SMP_HDR_SIZE];
        if read_bytes(f, &mut sh) != S3M_SMP_HDR_SIZE {
            msg_box("Not enough memory!");
            return false;
        }

        let smp_type = sh[0];
        let offset_in_file_h = sh[13];
        let offset_in_file_l = le16(&sh, 14);
        let mut length = le32(&sh, 16) as i32;
        let loop_start = le32(&sh, 20) as i32;
        let loop_end = le32(&sh, 24) as i32;
        let volume = sh[28];
        let pack_flag = sh[30];
        let flags = sh[31];
        let mut mid_c_freq = le32(&sh, 32) as i32;
        let name = &sh[48..];

        copy_name(&mut (*song).instrName[1 + i], name, 22);

        if smp_type == 2 {
            adlib_ins_warn = true;
        } else if smp_type == 1 {
            // (the C computes this in int, which can overflow; wraps the same here)
            let offset_in_file = (((offset_in_file_h as u32) << 16) | offset_in_file_l as u32).wrapping_shl(4);
            if offset_in_file >= filesize {
                continue;
            }

            if flags & (255 - 1 - 2 - 4) != 0 || pack_flag != 0 {
                msg_box("Error loading .s3m: Incompatible module!");
                return false;
            } else if offset_in_file > 0 && length > 0 {
                if !allocateTmpInstr((1 + i) as i16 as i32) {
                    msg_box("Not enough memory!");
                    return false;
                }
                setNoEnvelope(instrTmp[1 + i]);
                let s: *mut Sample = addr_of_mut!((*instrTmp[1 + i]).smp[0]);

                copy_name(&mut (*s).name, name, 22);

                if mid_c_freq > 65535 {
                    // ST3 (and OpenMPT) does this
                    mid_c_freq = 65535;
                }

                // non-FT2: fixes "miracle man.s3m" and other broken S3Ms
                if offset_in_file.wrapping_add(length as u32) > filesize {
                    length = filesize.wrapping_sub(offset_in_file) as i32;
                }

                let mut has_loop = flags & 1 != 0;
                let stereo_sample = flags & 2 != 0;
                let sample_16bit = flags & 4 != 0;

                if stereo_sample {
                    length = (length as u32).wrapping_shl(1) as i32;
                }

                (*s).length = length;
                (*s).volume = volume;
                (*s).loopStart = loop_start;
                (*s).loopLength = loop_end.wrapping_sub(loop_start);
                setSampleC4Hz(s, mid_c_freq as f64);

                if sample_16bit {
                    (*s).flags |= SAMPLE_16BIT;
                }

                if !allocateSmpData(s, (*s).length, sample_16bit) {
                    msg_box("Not enough memory!");
                    return false;
                }

                if (*s).loopLength <= 1
                    || (*s).loopStart.wrapping_add((*s).loopLength) > (*s).length
                    || (*s).loopLength == 0
                {
                    (*s).loopStart = 0;
                    (*s).loopLength = 0;
                    has_loop = false;
                }

                if has_loop {
                    (*s).flags |= LOOP_FORWARD;
                }

                seek(f, offset_in_file as i64, SEEK_SET);

                let elem = if sample_16bit { 2 } else { 1 };
                fread((*s).dataPtr as *mut _, elem, (*s).length as usize, f);

                if ffi == 2 {
                    // unsigned samples, convert to signed
                    if sample_16bit {
                        conv16BitSample((*s).dataPtr, (*s).length, stereo_sample);
                    } else {
                        conv8BitSample((*s).dataPtr, (*s).length, stereo_sample);
                    }
                }

                // if stereo sample: reduce memory footprint after sample was downmixed to mono
                if stereo_sample {
                    (*s).length >>= 1;
                    reallocateSmpData(s, (*s).length, sample_16bit);
                }
            }
        }
    }

    if adlib_ins_warn {
        msg_box("Warning: The module contains unsupported AdLib instruments!");
    }

    if config.dontShowAgainFlags & crate::ft2_config::DONT_SHOW_IMPORT_WARNING_FLAG == 0 {
        if let Some(req) = loaderSysReq {
            let h = CString::new("System message").unwrap_or_default();
            let t = CString::new("Loading of this format is not fully supported and can have issues.").unwrap_or_default();
            req(0, h.as_ptr() as *const c_char, t.as_ptr(), Some(toggle_import_warning));
        }
    }

    true
}

/// `fread(songTmp.orders, header.numOrders, 1, f) != 1` (inverted).
unsafe fn read_orders(f: *mut File, orders: &mut [u8; MAX_ORDERS], num_orders: i16) -> bool {
    if num_orders >= 0 {
        return read_exact(f, &mut orders[..num_orders as usize]); // (0 orders fails, like fread with size 0)
    }

    // A negative count becomes a huge size_t in the C, which then reads the
    // rest of the file into (and far past) the order list and fails. We read
    // the rest of the file too, but only keep what fits in the order list.
    let mut tmp = [0u8; 4096];
    let mut total = 0usize;
    loop {
        let n = read_bytes(f, &mut tmp);
        if n == 0 {
            break;
        }
        if total < MAX_ORDERS {
            let k = n.min(MAX_ORDERS - total);
            orders[total..total + k].copy_from_slice(&tmp[..k]);
        }
        total += n;
    }
    false
}

/// S3M effect -> XM effect conversion (with ST3's effect memory quirks).
fn convert_effect(
    n: &mut Note,
    chn: usize,
    alastnfo: &mut [u8; 32],
    alastefx: &mut [u8; 32],
    alastvibnfo: &mut [u8; 32],
    alastGxxInstr: &[u8; 32],
) {
    if n.efxData > 0 {
        alastnfo[chn] = n.efxData;
        if n.efx == 8 || n.efx == 21 {
            alastvibnfo[chn] = n.efxData; // H/U
        }
    }

    // in ST3, a lot of effects directly share the same memory!
    if n.efxData == 0 && n.efx != 7 {
        // G
        let efx = n.efx;
        if efx == 8 || efx == 21 {
            // H/U
            n.efxData = alastvibnfo[chn];
        } else if (4..=12).contains(&efx) || (17..=19).contains(&efx) {
            // D/E/F/I/J/K/L/Q/R/S
            n.efxData = alastnfo[chn];
        }

        /* If effect data is zero and effect type was the same as last one, clear out
        ** data if it's not J or S (those have no memory in the equivalent XM effects).
        ** Also goes for fine/extra fine pitch slides and fine volume slides,
        ** since they get converted to other effects.
        */
        if efx == alastefx[chn] && n.efx != 10 && n.efx != 19 {
            // J/S
            let nfo = n.efxData;
            let fine_pitch_slides = (efx == 5 || efx == 6) && (nfo & 0xF0) == 0xF0;
            let extra_fine_pitch_slides = (efx == 5 || efx == 6) && (nfo & 0xF0) == 0xE0;
            let fine_vol_slides =
                (efx == 4 || efx == 11) && (nfo > 0xF0 || ((nfo & 0xF) == 0xF && (nfo & 0xF0) > 0));

            if !fine_pitch_slides && !extra_fine_pitch_slides && !fine_vol_slides {
                n.efxData = 0;
            }
        }
    }

    if n.efx > 0 {
        alastefx[chn] = n.efx;
    }

    match n.efx {
        1 => {
            // A
            n.efx = 0xF;
            if n.efxData == 0 {
                // A00 does nothing in ST3
                n.efx = 0;
                n.efxData = 0;
            } else if n.efxData > 0x1F {
                n.efxData = 0x1F;
            }
        }

        2 => n.efx = 0xB, // B
        3 => n.efx = 0xD, // C
        4 => {
            // D
            if n.efxData > 0xF0 {
                // fine slide up
                n.efx = 0xE;
                n.efxData = 0xB0 | (n.efxData & 0xF);
            } else if (n.efxData & 0x0F) == 0x0F && (n.efxData & 0xF0) > 0 {
                // fine slide down
                n.efx = 0xE;
                n.efxData = 0xA0 | (n.efxData >> 4);
            } else {
                n.efx = 0xA;
                if n.efxData & 0x0F != 0 {
                    // on D/K, last nybble has first priority in ST3
                    n.efxData &= 0x0F;
                }
            }
        }

        5 | 6 => {
            // E/F
            if (n.efxData & 0xF0) >= 0xE0 {
                // convert to fine slide
                let tmp: u8 = if (n.efxData & 0xF0) == 0xE0 { 0x21 } else { 0xE };

                n.efxData &= 0x0F;

                if n.efx == 5 {
                    n.efxData |= 0x20;
                } else {
                    n.efxData |= 0x10;
                }

                n.efx = tmp;
                if n.efx == 0x21 && n.efxData == 0 {
                    n.efx = 0;
                }
            } else {
                // convert to normal 1xx/2xx slide
                n.efx = 7 - n.efx;
            }
        }

        7 => {
            // G
            n.efx = 3;

            // fix illegal slides (to new instruments)
            if n.instr != 0 && n.instr != alastGxxInstr[chn] {
                n.instr = alastGxxInstr[chn];
            }
        }

        11 => {
            // K
            if n.efxData > 0xF0 {
                // fine slide up
                n.efx = 0xE;
                n.efxData = 0xB0 | (n.efxData & 0xF);

                // if volume column is unoccupied, set to vibrato
                if n.vol == 0 {
                    n.vol = 0xB0;
                }
            } else if (n.efxData & 0x0F) == 0x0F && (n.efxData & 0xF0) > 0 {
                // fine slide down
                n.efx = 0xE;
                n.efxData = 0xA0 | (n.efxData >> 4);

                // if volume column is unoccupied, set to vibrato
                if n.vol == 0 {
                    n.vol = 0xB0;
                }
            } else {
                n.efx = 6;
                if n.efxData & 0x0F != 0 {
                    // on D/K, last nybble has first priority in ST3
                    n.efxData &= 0x0F;
                }
            }
        }

        8 => n.efx = 0x04,  // H
        9 => n.efx = 0x1D,  // I
        10 => n.efx = 0x00, // J
        12 => n.efx = 0x05, // L
        15 => n.efx = 0x09, // O
        17 => n.efx = 0x1B, // Q
        18 => n.efx = 0x07, // R

        19 => {
            // S
            n.efx = 0xE;
            let tmp = n.efxData >> 4;
            n.efxData &= 0x0F;

            match tmp {
                0x1 => n.efxData |= 0x30,
                0x2 => n.efxData |= 0x50,
                0x3 => n.efxData |= 0x40,
                0x4 => n.efxData |= 0x70,
                0x8 => {
                    n.efx = 8;
                    n.efxData = ((n.efxData & 0x0F) << 4) | (n.efxData & 0x0F);
                }
                0xB => n.efxData |= 0x60,
                0xC => {
                    // Note Cut
                    n.efxData |= 0xC0;
                    if n.efxData == 0xC0 {
                        // EC0 does nothing in ST3 but cuts voice in FT2, remove effect
                        n.efx = 0;
                        n.efxData = 0;
                    }
                }
                0xD => {
                    // Note Delay
                    n.efxData |= 0xD0;
                    if n.note == 0 || n.note == NOTE_OFF {
                        // EDx without a note does nothing in ST3 but retrigs in FT2, remove effect
                        n.efx = 0;
                        n.efxData = 0;
                    } else if n.efxData == 0xD0 {
                        // ED0 prevents note/smp/vol from updating in ST3, remove everything
                        n.note = 0;
                        n.instr = 0;
                        n.vol = 0;
                        n.efx = 0;
                        n.efxData = 0;
                    }
                }
                0xE => n.efxData |= 0xE0,
                0xF => n.efxData |= 0xF0,
                _ => {
                    n.efx = 0;
                    n.efxData = 0;
                }
            }
        }

        20 => {
            // T
            n.efx = 0xF;
            if n.efxData < 0x21 {
                // Txx with a value lower than 33 (0x21) does nothing in ST3, remove effect
                n.efx = 0;
                n.efxData = 0;
            }
        }

        22 => {
            // V
            if n.efxData > 0x40 {
                // Vxx > 0x40 does nothing in ST3
                n.efx = 0;
                n.efxData = 0;
            } else {
                n.efx = 0x10;
            }
        }

        24 => {
            // X (set 7-bit panning + surround)
            if n.efxData > 0x80 {
                n.efx = 0;
                n.efxData = 0;
            } else {
                n.efx = 8;

                let pan = (n.efxData as i32 * 2).min(255);
                n.efxData = pan as u8;
            }
        }

        _ => {
            n.efx = 0;
            n.efxData = 0;
        }
    }
}
