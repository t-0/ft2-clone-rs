//! Fasttracker II (or compatible) XM loader (port of `modloaders/ft2_load_xm.c`).
//!
//! Data sanitation is done in the last stage of module loading (the driver),
//! so it isn't done here.

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ptr::addr_of_mut;

use super::common::*;
use crate::ft2_replayer::{
    delta2Samp, Note, Sample, MAX_CHANNELS, MAX_INST, MAX_ORDERS, MAX_PATTERNS, MAX_PATT_LEN, MAX_SMP_PER_INST,
    SAMPLE_16BIT, SAMPLE_STEREO,
};

const XM_HDR_SIZE: usize = 336; // xmHdr_t
const XM_SMP_HDR_SIZE: usize = 40; // xmSmpHdr_t
const XM_INS_HDR_SIZE: usize = INSTR_HEADER_SIZE + MAX_SMP_PER_INST * XM_SMP_HDR_SIZE; // xmInsHdr_t

/// ModPlug Tracker & OpenMPT support up to 32 samples per instrument for XMs;
/// we don't. For such modules, the extra sample data lengths are kept here
/// so the data can be skipped (the extra samples are lost).
static mut extraSampleLengths: [u32; 32 - MAX_SMP_PER_INST] = [0; 32 - MAX_SMP_PER_INST];

#[no_mangle]
pub unsafe extern "C" fn loadXM(f: *mut File, filesize: u32) -> bool {
    let mut h = [0u8; XM_HDR_SIZE];

    if (filesize as usize) < XM_HDR_SIZE || !read_exact(f, &mut h) {
        msg_box("Error: This file is either not a module, or is not supported.");
        return false;
    }

    let version = le16(&h, 58);
    let header_size = le32(&h, 60) as i32;
    let num_orders = le16(&h, 64);
    let song_loop_start = le16(&h, 66);
    let num_channels = le16(&h, 68);
    let num_patterns = le16(&h, 70);
    let num_instr = le16(&h, 72);
    let flags = le16(&h, 74);
    let speed = le16(&h, 76);
    let bpm = le16(&h, 78);
    let orders = &h[80..80 + 256];

    if !(0x0102..=0x0104).contains(&version) {
        msg_box(&format!(
            "Error loading XM: Unsupported file version (v{:01X}.{:02X}).",
            (version >> 8) & 15,
            version & 0xFF
        ));
        return false;
    }

    if num_orders as usize > MAX_ORDERS {
        msg_box("Error loading XM: The song has more than 256 orders!");
        return false;
    }

    if num_patterns as usize > MAX_PATTERNS {
        msg_box("Error loading XM: The song has more than 256 patterns!");
        return false;
    }

    // (if >128 instruments, we fake-load up to 128 extra instruments and discard them)
    if num_channels == 0 || num_instr > 256 {
        msg_box("Error loading XM: This file is corrupt.");
        return false;
    }

    seek(f, 60 + header_size as i64, SEEK_SET);
    if filesize != 336 && eof(f) {
        // 336 in length at this point = empty XM
        msg_box("Error loading XM: The module is empty!");
        return false;
    }

    let song = addr_of_mut!(songTmp);
    copy_name(&mut (*song).name, &h[17..], 20);
    (*song).name[20] = 0;

    (*song).songLength = num_orders;
    (*song).songLoopStart = song_loop_start;
    (*song).numChannels = num_channels as u8 as i32;
    (*song).BPM = bpm;
    (*song).speed = speed;
    tmpLinearPeriodsFlag = flags & 1 != 0;

    if (*song).songLength == 0 {
        (*song).songLength = 1; // (songTmp.orders is already zeroed, this is safe)
    } else {
        let n = (*song).songLength as usize;
        (&mut (*song).orders)[..n].copy_from_slice(&orders[..n]);
    }

    // some strange XMs have the order list padded with 0xFF, remove them!
    for i in (0..=255usize).rev() {
        if (*song).orders[i] != 0xFF {
            break;
        }
        if (*song).songLength as usize > i {
            (*song).songLength = i as u16;
        }
    }

    // even though XM supports 256 orders, FT2 supports only 255...
    if (*song).songLength > 255 {
        (*song).songLength = 255;
    }

    let num_instr = num_instr as i32;
    if version < 0x0104 {
        // XM v1.02 and XM v1.03
        for i in 0..num_instr {
            if !load_instr_header(f, i) {
                return false;
            }
        }

        if !load_patterns(f, num_patterns as i32, version) {
            return false;
        }

        for i in 0..num_instr {
            if !load_instr_sample(f, i) {
                return false;
            }
        }
    } else {
        // XM v1.04 (latest version)
        if !load_patterns(f, num_patterns as i32, version) {
            return false;
        }

        for i in 0..num_instr {
            if !load_instr_header(f, i) || !load_instr_sample(f, i) {
                return false;
            }
        }
    }

    // if we temporarily loaded more than 128 instruments, clear the extra allocated memory
    if num_instr > MAX_INST as i32 {
        for i in MAX_INST..num_instr as usize {
            if !instrTmp[1 + i].is_null() {
                free(instrTmp[1 + i] as *mut _);
                instrTmp[1 + i] = std::ptr::null_mut();
            }
        }
    }

    // We support loading XMs with up to 32 samples per instrument (ModPlug/OpenMPT),
    // but only the first 16 are loaded. Set the number of samples back to max 16.
    let mut instr_has_more_than_16_samples = false;
    for i in 0..num_instr as usize {
        let ins = instrTmp[1 + i];
        if !ins.is_null() && (*ins).numSamples as usize > MAX_SMP_PER_INST {
            (*ins).numSamples = MAX_SMP_PER_INST as i16;
            instr_has_more_than_16_samples = true;
        }
    }

    if (*song).numChannels > MAX_CHANNELS as i32 {
        (*song).numChannels = MAX_CHANNELS as i32;
        msg_box("Warning: Module contains >32 channels. The extra channels will be discarded!");
    }

    if num_instr > MAX_INST as i32 {
        msg_box("Warning: Module contains >128 instruments. The extra instruments will be discarded!");
    }

    if instr_has_more_than_16_samples {
        msg_box("Warning: Module contains instrument(s) with >16 samples. The extra samples will be discarded!");
    }

    true
}

unsafe fn load_instr_header(f: *mut File, ins_num: i32) -> bool {
    extraSampleLengths = [0; 32 - MAX_SMP_PER_INST];
    let mut ih = [0u8; XM_INS_HDR_SIZE];

    // (uninitialized in the C if this read fails; 0 here, which means 263 below)
    let mut read_size: u32 = 0;
    read_u32(f, &mut read_size);
    seek(f, -4, SEEK_CUR);

    // yes, some XMs can have a header size of 0, and it usually means 263 bytes (INSTR_HEADER_SIZE)
    if read_size == 0 || read_size as usize > INSTR_HEADER_SIZE {
        read_size = INSTR_HEADER_SIZE as u32;
    }

    read_exact(f, &mut ih[..read_size as usize]); // read instrument header

    // FT2 bugfix: skip instrument header data if instrSize is above INSTR_HEADER_SIZE
    let instr_size = le32(&ih, 0);
    if instr_size as usize > INSTR_HEADER_SIZE {
        seek(f, instr_size as i64 - INSTR_HEADER_SIZE as i64, SEEK_CUR);
    }

    let num_samples = le16(&ih, 27) as i16;
    if !(0..=32).contains(&num_samples) {
        msg_box("Error loading XM: This file is corrupt (or not supported)!");
        return false;
    }

    if (ins_num as usize) < MAX_INST {
        // copy over instrument name
        copy_name(&mut songTmp.instrName[1 + ins_num as usize], &ih[4..], 22);
    }

    if num_samples > 0 {
        if !allocateTmpInstr(1 + ins_num) {
            msg_box("Not enough memory!");
            return false;
        }
        let ins = instrTmp[1 + ins_num as usize];

        // copy instrument header elements to our instrument struct
        (*ins).note2SampleLUT.copy_from_slice(&ih[33..33 + 96]);
        for p in 0..12 {
            for k in 0..2 {
                (*ins).volEnvPoints[p][k] = le16(&ih, 129 + (p * 2 + k) * 2) as i16;
                (*ins).panEnvPoints[p][k] = le16(&ih, 177 + (p * 2 + k) * 2) as i16;
            }
        }
        (*ins).volEnvLength = ih[225];
        (*ins).panEnvLength = ih[226];
        (*ins).volEnvSustain = ih[227];
        (*ins).volEnvLoopStart = ih[228];
        (*ins).volEnvLoopEnd = ih[229];
        (*ins).panEnvSustain = ih[230];
        (*ins).panEnvLoopStart = ih[231];
        (*ins).panEnvLoopEnd = ih[232];
        (*ins).volEnvFlags = ih[233];
        (*ins).panEnvFlags = ih[234];
        (*ins).autoVibType = ih[235];
        (*ins).autoVibSweep = ih[236];
        (*ins).autoVibDepth = ih[237];
        (*ins).autoVibRate = ih[238];
        (*ins).fadeout = le16(&ih, 239);
        (*ins).midiOn = ih[241] == 1;
        (*ins).midiChannel = ih[242];
        (*ins).midiProgram = le16(&ih, 243) as i16;
        (*ins).midiBend = le16(&ih, 245) as i16;
        (*ins).mute = ih[247] as i8 == 1; // correct logic, don't change this!
        (*ins).numSamples = num_samples; // used in load_instr_sample()

        let sample_headers_to_read = (num_samples as usize).min(MAX_SMP_PER_INST);

        let smp_hdrs = &mut ih[INSTR_HEADER_SIZE..INSTR_HEADER_SIZE + sample_headers_to_read * XM_SMP_HDR_SIZE];
        if !read_exact(f, smp_hdrs) {
            msg_box("General I/O error during loading!");
            return false;
        }

        // if instrument contains more than 16 sample headers (unsupported), skip them
        if num_samples as usize > MAX_SMP_PER_INST {
            for j in 0..(num_samples as usize - MAX_SMP_PER_INST) {
                read_u32(f, &mut extraSampleLengths[j]); // used for skipping data in load_instr_sample()
                seek(f, XM_SMP_HDR_SIZE as i64 - 4, SEEK_CUR);
            }
        }

        for j in 0..sample_headers_to_read {
            let src = &ih[INSTR_HEADER_SIZE + j * XM_SMP_HDR_SIZE..];
            let s = &mut (*ins).smp[j];

            // copy sample header elements to our sample struct
            s.length = le32(src, 0) as i32;
            s.loopStart = le32(src, 4) as i32;
            s.loopLength = le32(src, 8) as i32;
            s.volume = src[12];
            s.finetune = src[13] as i8;
            s.flags = src[14];
            s.panning = src[15];
            s.relativeNote = src[16] as i8;

            // If the sample is 8-bit mono and nameLength (reserved) is 0xAD,
            // then this is a 4-bit ADPCM compressed sample (ModPlug Tracker).
            if src[17] == 0xAD && src[14] & (SAMPLE_16BIT | SAMPLE_STEREO) == 0 {
                s.flags |= SAMPLE_ADPCM;
            }

            copy_name(&mut s.name, &src[18..], 22);

            // s.dataPtr is set up later
        }
    }

    true
}

unsafe fn load_instr_sample(f: *mut File, ins_num: i32) -> bool {
    let ins = instrTmp[1 + ins_num as usize];
    if ins.is_null() {
        return true; // empty instrument, let's just pretend it got loaded successfully
    }

    let num_samples = ((*ins).numSamples as i32).min(MAX_SMP_PER_INST as i32);

    if ins_num as usize >= MAX_INST {
        // insNum >= 128, just skip sample data
        for i in 0..num_samples.max(0) as usize {
            let s = &(*ins).smp[i];
            if s.length > 0 {
                seek(f, s.length as i64, SEEK_CUR);
            }
        }
    } else {
        for i in 0..num_samples.max(0) as usize {
            let s: *mut Sample = addr_of_mut!((*ins).smp[i]);

            if (*s).length <= 0 {
                (*s).length = 0;
                (*s).loopStart = 0;
                (*s).loopLength = 0;
                (*s).flags = 0;
            } else {
                let length_in_file = (*s).length;

                let sample_16bit = (*s).flags & SAMPLE_16BIT != 0;
                let stereo_sample = (*s).flags & SAMPLE_STEREO != 0;
                let adpcm_sample = (*s).flags & SAMPLE_ADPCM != 0; // ModPlug Tracker

                if sample_16bit {
                    // we use units of samples (not bytes like in FT2)
                    (*s).length >>= 1;
                    (*s).loopStart >>= 1;
                    (*s).loopLength >>= 1;
                }

                if (*s).length > MAX_SAMPLE_LEN {
                    (*s).length = MAX_SAMPLE_LEN;
                }

                if !allocateSmpData(s, (*s).length, sample_16bit) {
                    msg_box("Not enough memory!");
                    return false;
                }

                if adpcm_sample {
                    load_adpcm_sample(f, s);
                } else {
                    let elem = if sample_16bit { 2 } else { 1 };
                    fread((*s).dataPtr as *mut _, elem, (*s).length as usize, f);

                    let sample_length_in_bytes = sample_length_bytes(&*s);
                    if sample_length_in_bytes < length_in_file {
                        seek(f, (length_in_file - sample_length_in_bytes) as i64, SEEK_CUR);
                    }

                    delta2Samp((*s).dataPtr, (*s).length, (*s).flags);

                    if stereo_sample {
                        // stereo sample - already downmixed to mono in delta2Samp()
                        (*s).length >>= 1;
                        (*s).loopStart >>= 1;
                        (*s).loopLength >>= 1;

                        reallocateSmpData(s, (*s).length, sample_16bit); // dealloc unused memory
                    }
                }
            }

            // remove stereo flag if present (already handled)
            (*s).flags &= !SAMPLE_STEREO;
        }
    }

    // skip sample headers if we have more than 16 samples in instrument
    if (*ins).numSamples as usize > MAX_SMP_PER_INST {
        for i in 0..((*ins).numSamples as usize - MAX_SMP_PER_INST) {
            if extraSampleLengths[i] > 0 {
                seek(f, extraSampleLengths[i] as i64, SEEK_CUR);
            }
        }
    }

    true
}

unsafe fn load_patterns(f: *mut File, num_patterns: i32, xm_version: u16) -> bool {
    // xmPatHdr_t (kept across patterns, like the C)
    let mut header_size: i32 = 0;
    let mut type_: u8 = 0;
    let mut num_rows: i16;
    let mut data_size: u16 = 0;

    let mut patt_len_warn = false;
    for i in 0..num_patterns.max(0) as usize {
        if !read_i32(f, &mut header_size) || !read_u8(f, &mut type_) {
            return patt_corrupt();
        }

        if xm_version == 0x0102 {
            let mut tmp_len: u8 = 0;
            if !read_u8(f, &mut tmp_len) || !read_u16(f, &mut data_size) {
                return patt_corrupt();
            }

            num_rows = tmp_len as i16 + 1; // +1 in v1.02

            if header_size > 8 {
                seek(f, header_size as i64 - 8, SEEK_CUR);
            }
        } else {
            num_rows = 0;
            if !read_i16(f, &mut num_rows) || !read_u16(f, &mut data_size) {
                return patt_corrupt();
            }

            if header_size > 9 {
                seek(f, header_size as i64 - 9, SEEK_CUR);
            }
        }

        if eof(f) {
            return patt_corrupt();
        }

        patternNumRowsTmp[i] = num_rows;
        if patternNumRowsTmp[i] as i32 > MAX_PATT_LEN as i32 {
            patternNumRowsTmp[i] = MAX_PATT_LEN as i16;
            patt_len_warn = true;
        }

        if data_size > 0 {
            if !allocateTmpPatt(i as i32, patternNumRowsTmp[i] as u16) {
                msg_box("Not enough memory!");
                return false;
            }

            if fread(addr_of_mut!(tmpBuffer) as *mut _, 1, data_size as usize, f) != data_size as usize {
                return patt_corrupt();
            }

            unpack_pattern(patternTmp[i], addr_of_mut!(tmpBuffer) as *const u8, patternNumRowsTmp[i] as i32, songTmp.numChannels);
            clearUnusedChannels(patternTmp[i], patternNumRowsTmp[i], songTmp.numChannels);
        }

        if tmpPatternEmpty(i as i32) {
            if !patternTmp[i].is_null() {
                free(patternTmp[i] as *mut _);
                patternTmp[i] = std::ptr::null_mut();
            }

            patternNumRowsTmp[i] = 64;
        }
    }

    if patt_len_warn {
        msg_box("This module contains pattern(s) with a length above 256! They will be truncated.");
    }

    true
}

unsafe fn patt_corrupt() -> bool {
    msg_box("Error loading XM: This file is corrupt!");
    false
}

/// XM pattern unpacking. Reads `src` without bounds checks, like FT2 (the
/// source is the 64 KB tmpBuffer, so corrupt data reads stale bytes).
unsafe fn unpack_pattern(mut p: *mut Note, mut src: *const u8, num_rows: i32, num_channels: i32) {
    if p.is_null() {
        return;
    }

    let channels_to_load = num_channels.min(MAX_CHANNELS as i32);
    let unpacked_bytes = num_rows.wrapping_mul(5i32.wrapping_mul(num_channels));

    let mut next = || {
        let b = *src;
        src = src.add(1);
        b
    };

    let mut bytes_written: i32 = 0;
    for _ in 0..num_rows {
        let mut j = 0;
        while j < channels_to_load {
            if bytes_written >= unpacked_bytes {
                return; // pack error!
            }

            let byte = next();
            let n = &mut *p;
            if byte & 128 != 0 {
                n.note = if byte & 1 != 0 { next() } else { 0 };
                n.instr = if byte & 2 != 0 { next() } else { 0 };
                n.vol = if byte & 4 != 0 { next() } else { 0 };
                n.efx = if byte & 8 != 0 { next() } else { 0 };
                n.efxData = if byte & 16 != 0 { next() } else { 0 };
            } else {
                n.note = byte;
                n.instr = next();
                n.vol = next();
                n.efx = next();
                n.efxData = next();
            }

            bytes_written += 5;
            j += 1;
            p = p.add(1);
        }

        // if >32 channels, skip rest of the channels for this row
        while j < num_channels {
            if bytes_written >= unpacked_bytes {
                return; // pack error!
            }

            let byte = next();
            if byte & 128 != 0 {
                for bit in [1, 2, 4, 8, 16] {
                    if byte & bit != 0 {
                        next();
                    }
                }
            } else {
                for _ in 0..4 {
                    next();
                }
            }

            bytes_written += 5;
            j += 1;
        }

        // skip unused channels if song has <32 channels (we always allocate 32 channels)
        if num_channels < MAX_CHANNELS as i32 {
            p = p.add((MAX_CHANNELS as i32 - num_channels) as usize);
        }
    }
}

/// ModPlug Tracker 4-bit ADPCM.
unsafe fn load_adpcm_sample(f: *mut File, s: *mut Sample) {
    let mut delta_lut = [0u8; 16];
    read_bytes(f, &mut delta_lut);

    let mut data_ptr = (*s).dataPtr;
    let data_length = ((*s).length + 1) / 2;

    let mut curr: i8 = 0;
    for _ in 0..data_length.max(0) {
        let nibbles = getc_u8(f);

        curr = curr.wrapping_add(delta_lut[(nibbles & 0x0F) as usize] as i8);
        *data_ptr = curr;
        data_ptr = data_ptr.add(1);

        curr = curr.wrapping_add(delta_lut[(nibbles >> 4) as usize] as i8);
        *data_ptr = curr;
        data_ptr = data_ptr.add(1);
    }
}
