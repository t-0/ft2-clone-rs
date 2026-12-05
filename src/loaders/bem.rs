//! BEM (UN05, MikMod) loader (port of `modloaders/ft2_load_bem.c`).
//! Supports modules converted from XM only!
//!
//! Data sanitation is done in the last stage of module loading (the driver),
//! so it isn't done here.
//!
//! The C trusted the file a lot (heap/stack overflows and uninitialized reads
//! on corrupt files, and even on valid ones: decoded tracks were allocated
//! with the row count of the *pattern* with the same index). Where the C was
//! well-defined this port behaves identically; elsewhere it picks the
//! sensible/intended behavior (see the comments marked "C:"). Those spots
//! call `c_ub()`, so the differential tests know when the C can't be run.

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ptr::addr_of_mut;

use super::common::*;
use crate::ft2_replayer::{
    delta2Samp, Note, Sample, LOOP_FORWARD, LOOP_PINGPONG, MAX_CHANNELS, MAX_INST, MAX_PATT_LEN, MAX_SMP_PER_INST,
    SAMPLE_16BIT,
};

const MAX_TRACKS: usize = 256 * 32;

const FLAG_XMPERIODS: u8 = 1;
const FLAG_LINEARSLIDES: u8 = 2;

const BEM_HDR_SIZE: usize = 306; // bemHdr_t

// bemHdr_t field offsets
const HDR_NUMCHN: usize = 4;
const HDR_NUMPOS: usize = 5;
const HDR_REPPOS: usize = 7;
const HDR_NUMPAT: usize = 9;
const HDR_NUMTRK: usize = 11;
const HDR_NUMINS: usize = 13;
const HDR_INITSPEED: usize = 15;
const HDR_INITTEMPO: usize = 16;
const HDR_POSITIONS: usize = 17;
const HDR_FLAGS: usize = 305;

// UNI opcodes
const UNI_NOTE: u8 = 1;
const UNI_INSTRUMENT: u8 = 2;
const UNI_PTEFFECT0: u8 = 3;
const UNI_PTEFFECTF: u8 = 18;
const UNI_XMEFFECTA: u8 = 26;
const UNI_XMEFFECTP: u8 = 29;
const UNI_LAST: u8 = 30;

const xmEfxTab: [u8; 4] = [10, 16, 17, 25]; // A, G, H, P

/// Kept across loads like the C's static array (a short read leaves old entries).
static mut trackList: [u16; 256 * 32] = [0; 256 * 32];

/// Set when the C loader would have run into undefined behavior on the
/// current file (tests only; the results can't be compared then).
#[cfg(test)]
pub(crate) static mut c_ub_hit: bool = false;

#[inline]
fn c_ub() {
    #[cfg(test)]
    unsafe {
        c_ub_hit = true;
    }
}

const EMPTY_NOTE: Note = Note { note: 0, instr: 0, vol: 0, efx: 0, efxData: 0 };

/// Reads a string (u16 length + characters); returns its bytes up to (not
/// including) the first NUL, like the C's strlen() on the result.
unsafe fn read_string(f: *mut File) -> Vec<u8> {
    let mut length: u16 = 0; // C: uninitialized if the read fails
    if !read_u16(f, &mut length) {
        c_ub();
    }

    let mut out = vec![0u8; length as usize];
    if read_bytes(f, &mut out) != out.len() {
        c_ub(); // C: the unread part was uninitialized
    }

    if let Some(n) = out.iter().position(|&c| c == 0) {
        out.truncate(n);
    }
    out
}

#[no_mangle]
pub unsafe extern "C" fn detectBEM(f: *mut File) -> bool {
    if f.is_null() {
        return false;
    }

    let old_pos = tell(f) as u32;

    let ok = 'detect: {
        seek(f, 0, SEEK_SET);
        let mut id = [0u8; 64];
        read_bytes(f, &mut id[..4]);
        if &id[..4] != b"UN05" {
            break 'detect false;
        }

        seek(f, 0x131, SEEK_SET);
        if eof(f) {
            break 'detect false;
        }

        let flags = getc_u8(f);
        if flags & FLAG_XMPERIODS == 0 {
            break 'detect false;
        }

        seek(f, 0x132, SEEK_SET);
        if eof(f) {
            break 'detect false;
        }

        let mut str_length: u16 = 0;
        read_u16(f, &mut str_length);
        if str_length == 0 || str_length > 512 {
            break 'detect false;
        }

        seek(f, str_length as i64 + 2, SEEK_CUR);
        if eof(f) {
            break 'detect false;
        }

        read_bytes(f, &mut id);
        &id[..17] == b"FastTracker v2.00"
    };

    seek(f, old_pos as i64, SEEK_SET);
    ok
}

#[no_mangle]
pub unsafe extern "C" fn loadBEM(f: *mut File, filesize: u32) -> bool {
    let mut h = [0u8; BEM_HDR_SIZE];

    if (filesize as usize) < BEM_HDR_SIZE {
        msg_box("Error: This file is either not a module, or is not supported.");
        return false;
    }

    read_bytes(f, &mut h);

    let numchn = h[HDR_NUMCHN];
    let numpos = le16(&h, HDR_NUMPOS);
    let reppos = le16(&h, HDR_REPPOS);
    let numpat = le16(&h, HDR_NUMPAT);
    let numtrk = le16(&h, HDR_NUMTRK);
    let numins = le16(&h, HDR_NUMINS);

    // C: strcpy(songTmp.name, songName), overflowing songTmp.name[21] on names
    // longer than 20 characters (a _FORTIFY_SOURCE abort on macOS); truncated here.
    let song_name = read_string(f);
    if song_name.len() > 20 {
        c_ub();
    }
    let len = song_name.len().min(20);
    copy_name(&mut songTmp.name, &song_name, len);
    songTmp.name[len] = 0;

    let mut str_length: u16 = 0; // C: uninitialized if the first read fails
    if !read_u16(f, &mut str_length) {
        c_ub();
    }
    seek(f, str_length as i64, SEEK_CUR);
    read_u16(f, &mut str_length);
    seek(f, str_length as i64, SEEK_CUR);

    // (numins > 256: added check, the C overflowed instrTmp[])
    if numpos > 256 || numpat > 256 || numchn > 32 || numtrk as usize > MAX_TRACKS || numins > 256 {
        if numins > 256 {
            c_ub();
        }
        msg_box("Error loading BEM: The module is corrupt!");
        return false;
    }

    tmpLinearPeriodsFlag = h[HDR_FLAGS] & FLAG_LINEARSLIDES != 0;

    let song = addr_of_mut!(songTmp);
    (*song).numChannels = numchn as i32;
    (*song).songLength = numpos;
    (*song).songLoopStart = reppos;
    (*song).BPM = h[HDR_INITTEMPO] as u16;
    (*song).speed = h[HDR_INITSPEED] as u16;

    (*song).orders.copy_from_slice(&h[HDR_POSITIONS..HDR_POSITIONS + 256]);

    // Samples beyond the 16 an instrument holds (the C wrote them past the
    // end of the instrument): (length, flags), so their data can be skipped.
    let mut extra_samples: Vec<Vec<(i32, u8)>> = vec![Vec::new(); numins as usize];

    // load instruments
    for i in 0..numins as usize {
        if !allocateTmpInstr(1 + i as i32) {
            msg_box("Not enough memory!");
            return false;
        }
        let ins = instrTmp[1 + i];

        let num_samples = getc_u8(f);
        (*ins).numSamples = num_samples as i16;
        fread(addr_of_mut!((*ins).note2SampleLUT) as *mut _, 1, 96, f);

        (*ins).volEnvFlags = getc_u8(f);
        (*ins).volEnvLength = getc_u8(f);
        (*ins).volEnvSustain = getc_u8(f);
        (*ins).volEnvLoopStart = getc_u8(f);
        (*ins).volEnvLoopEnd = getc_u8(f);
        fread(addr_of_mut!((*ins).volEnvPoints) as *mut _, 2, 12 * 2, f);

        (*ins).panEnvFlags = getc_u8(f);
        (*ins).panEnvLength = getc_u8(f);
        (*ins).panEnvSustain = getc_u8(f);
        (*ins).panEnvLoopStart = getc_u8(f);
        (*ins).panEnvLoopEnd = getc_u8(f);
        fread(addr_of_mut!((*ins).panEnvPoints) as *mut _, 2, 12 * 2, f);

        (*ins).autoVibType = getc_u8(f);
        (*ins).autoVibSweep = getc_u8(f);
        (*ins).autoVibDepth = getc_u8(f);
        (*ins).autoVibRate = getc_u8(f);
        read_u16(f, &mut (*ins).fadeout);

        let ins_name = read_string(f);
        let len = ins_name.len().min(22);
        if i < MAX_INST {
            copy_name(&mut songTmp.instrName[1 + i], &ins_name, len);
        } else {
            c_ub(); // C: wrote past songTmp.instrName[] (the instrument is freed below)
        }

        for j in 0..num_samples as usize {
            let mut extra: Sample = std::mem::zeroed();
            let s: &mut Sample = if j < MAX_SMP_PER_INST {
                &mut (*ins).smp[j]
            } else {
                c_ub(); // C: wrote past the instrument's smp[16]
                &mut extra
            };

            s.finetune = (getc_u8(f) ^ 0x80) as i8;
            seek(f, 1, SEEK_CUR);
            s.relativeNote = getc_u8(f) as i8;
            s.volume = getc_u8(f);
            s.panning = getc_u8(f);
            read_i32(f, &mut s.length);
            read_i32(f, &mut s.loopStart);
            let mut loop_end: u32 = 0; // C: uninitialized if the read fails
            if !read_u32(f, &mut loop_end) {
                c_ub();
            }
            s.loopLength = loop_end.wrapping_sub(s.loopStart as u32) as i32;

            let mut flags: u16 = 0; // C: uninitialized if the read fails
            if !read_u16(f, &mut flags) {
                c_ub();
            }
            if flags & 1 != 0 {
                s.flags |= SAMPLE_16BIT;
            }
            if flags & 16 != 0 {
                s.flags |= LOOP_FORWARD;
            }
            if flags & 32 != 0 {
                s.flags |= LOOP_PINGPONG;
            }

            let smp_name = read_string(f);
            let len = smp_name.len().min(22);
            copy_name(&mut s.name, &smp_name, len);

            if j >= MAX_SMP_PER_INST {
                extra_samples[i].push((extra.length, extra.flags));
            }
        }

        // (we keep max 16 samples, the extra ones are skipped)
        if (*ins).numSamples as usize > MAX_SMP_PER_INST {
            (*ins).numSamples = MAX_SMP_PER_INST as i16;
        }
    }

    // load tracks

    let mut rows_in_pattern = [0u16; 256]; // C: uninitialized (stack)
    if fread(rows_in_pattern.as_mut_ptr() as *mut _, 2, numpat as usize, f) != numpat as usize {
        c_ub();
    }
    let list_len = numpat as usize * numchn as usize;
    if fread(addr_of_mut!(trackList) as *mut _, 2, list_len, f) != list_len {
        c_ub(); // (defined in the C, but leaves stale entries: tests can't sync them after skipping the C)
    }

    // C: each track was calloc'ed with rowsInPattern[track index] rows (the
    // wrong index, uninitialized/out of bounds for tracks >= numpat) and
    // decoding wrote rows without bounds checks. Here, every track has room
    // for the maximum pattern length (rows beyond it are dropped).
    let mut decoded_track: Vec<Vec<Note>> = Vec::with_capacity(numtrk as usize);
    let mut c_track_rows: Vec<u16> = Vec::with_capacity(numtrk as usize); // what the C allocated

    for i in 0..numtrk as usize {
        let mut track_bytes_in_file: u16 = 0; // C: uninitialized if the read fails
        if !read_u16(f, &mut track_bytes_in_file) {
            c_ub();
        }
        if track_bytes_in_file == 0 {
            msg_box("Error loading BEM: This module is corrupt!");
            return false;
        }

        if i >= numpat as usize {
            c_ub();
        }
        c_track_rows.push(if i < 256 { rows_in_pattern[i] } else { 0 });
        decoded_track.push(vec![EMPTY_NOTE; MAX_PATT_LEN]);
        let out = decoded_track.last_mut().unwrap();
        let mut row = 0usize;
        let mut dropped = EMPTY_NOTE;

        // decode track

        let track_pos_in_file = tell(f) as u32;
        while (tell(f) as u32) < track_pos_in_file.wrapping_add(track_bytes_in_file as u32) {
            let byte = getc_u8(f);
            if byte == 0 {
                break; // end of track
            }

            let repeat = byte >> 5;
            let opcode_bytes = (byte & 0x1F).wrapping_sub(1);

            let opcode_start = tell(f) as u32;
            let opcode_end = opcode_start.wrapping_add(opcode_bytes as u32);

            for _ in 0..=repeat {
                if row >= c_track_rows[i] as usize {
                    c_ub(); // C: heap overflow
                }
                let o: &mut Note = if row < MAX_PATT_LEN { &mut out[row] } else { &mut dropped };

                seek(f, opcode_start as i64, SEEK_SET);
                while (tell(f) as u32) < opcode_end {
                    let opcode = getc_u8(f);

                    if opcode == 0 {
                        break;
                    }

                    if opcode == UNI_NOTE {
                        o.note = 1u8.wrapping_add(getc_u8(f));
                    } else if opcode == UNI_INSTRUMENT {
                        o.instr = 1u8.wrapping_add(getc_u8(f));
                    } else if (UNI_PTEFFECT0..=UNI_PTEFFECTF).contains(&opcode) {
                        // PT effects
                        o.efx = opcode - UNI_PTEFFECT0;
                        o.efxData = getc_u8(f);
                    } else if (UNI_XMEFFECTA..=UNI_XMEFFECTP).contains(&opcode) {
                        // XM effects
                        o.efx = xmEfxTab[(opcode - UNI_XMEFFECTA) as usize];
                        o.efxData = getc_u8(f);
                    } else {
                        if opcode >= UNI_LAST {
                            // illegal opcode
                            msg_box("Error loading BEM: illegal pattern opcode!");
                            return false;
                        }

                        // unsupported opcode, skip it
                        seek(f, 1, SEEK_CUR);
                    }
                }

                row += 1;
            }
        }
    }

    // create patterns from tracks
    for i in 0..numpat as usize {
        let num_rows = rows_in_pattern[i];
        if num_rows == 0 || num_rows as usize > MAX_PATT_LEN {
            continue;
        }

        if !allocateTmpPatt(i as i32, num_rows) {
            msg_box("Not enough memory!");
            return false;
        }

        let dst = std::slice::from_raw_parts_mut(patternTmp[i], MAX_PATT_LEN * MAX_CHANNELS);
        for ch in 0..numchn as usize {
            let t = trackList[(i * numchn as usize) + ch] as usize;
            // C: tracks >= numtrk were stale pointers from earlier loads (or NULL / out of bounds)
            let Some(src) = decoded_track.get(t) else {
                c_ub();
                continue;
            };
            if num_rows > c_track_rows[t] {
                c_ub(); // C: read past the track's allocation
            }
            for row in 0..num_rows as usize {
                dst[(row * MAX_CHANNELS) + ch] = src[row];
            }
        }
    }

    // samples

    for i in 0..numins as usize {
        let ins = instrTmp[1 + i];
        if ins.is_null() {
            continue;
        }

        for j in 0..(*ins).numSamples.max(0) as usize {
            let s: *mut Sample = addr_of_mut!((*ins).smp[j]);
            let sample_is_16bit = (*s).flags & SAMPLE_16BIT != 0;
            if sample_is_16bit && (*s).length > 0x3FFFFFFF {
                c_ub(); // C: signed overflow in allocateSmpData()
            }
            if !allocateSmpData(s, (*s).length, sample_is_16bit) {
                msg_box("Not enough memory!");
                return false;
            }

            // C: fread(s->dataPtr, 1 or 2, s->length, f). A negative length could get
            // a tiny allocation and then read the rest of the file into it; nothing
            // is read here instead. Unread data was left uninitialized; zeroed here.
            if (*s).length < 0 {
                c_ub();
            } else {
                let bytes = (*s).length as usize * if sample_is_16bit { 2 } else { 1 };
                let got = fread((*s).dataPtr as *mut _, 1, bytes, f);
                if got < bytes {
                    c_ub();
                    std::ptr::write_bytes((*s).dataPtr.add(got), 0, bytes - got);
                }
            }

            delta2Samp((*s).dataPtr, (*s).length, (*s).flags);
        }

        // skip the data of samples we didn't keep (C: past the instrument's smp[16])
        for &(length, flags) in &extra_samples[i] {
            if length > 0 {
                seek(f, length as i64 * if flags & SAMPLE_16BIT != 0 { 2 } else { 1 }, SEEK_CUR);
            }
        }
    }

    // C: instruments above 128 were kept (and leaked by the driver); free them like the XM loader
    for i in MAX_INST..numins as usize {
        if !instrTmp[1 + i].is_null() {
            for s in (*instrTmp[1 + i]).smp.iter_mut() {
                freeSmpData(s);
            }
            free(instrTmp[1 + i] as *mut _);
            instrTmp[1 + i] = std::ptr::null_mut();
        }
    }

    true
}
