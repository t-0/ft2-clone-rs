//! RAW, IFF and WAV sample saving (port of `ft2_sample_saver.c`).
//!
//! Saves the current sample (`editor.curInstr`/`curSmp`), or the marked
//! range in the sample editor. Sample data in memory has modified
//! interpolation taps after the loop end (see `fixSample()`); after writing,
//! the original samples are patched back into the file.

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ffi::{c_char, c_void};
use std::ptr::addr_of_mut;

use super::common::*;
use crate::ft2_replayer::{getSampleC4Hz, get_loop_type, instr, Instr, Sample, LOOP_DISABLED, SAMPLE_16BIT};
use crate::ft2_structs::{editor, Unichar};
use crate::mixer::ft2_mix::MAX_RIGHT_TAPS;
use crate::ft2_sample_ed::{getSampleRangeEnd, getSampleRangeLength, getSampleRangeStart};

const PROG_NAME_STR: &[u8] = b"Fasttracker II clone";
const RANGED_DATA_STR: &[u8] = b"Ranged data from FT2";

// editor.sampleSaveMode (ft2_diskop.h)
const SMP_SAVE_MODE_RAW: u8 = 0;
const SMP_SAVE_MODE_IFF: u8 = 1;
const SMP_SAVE_MODE_WAV: u8 = 2;

/// thread data
static mut saveRangeFlag: bool = false;

extern "C" {
    fn getDiskOpCurPath() -> *const Unichar;
    fn getDiskOpSmpPath() -> *const Unichar;
    fn setMouseBusy(busy: bool);
    fn mouseAnimOn();
}

/// Restores the original (un-fixed) interpolation tap samples after the
/// loop end in the saved file.
unsafe fn file_restore_fixed_sample_data(filenameU: *const Unichar, sample_data_offset: u32, s: &Sample) {
    if !s.isFixed {
        return; // nothing to restore
    }

    let mut sample_fix_pos = s.fixedPos;
    let mut sample_fix_offset: i32 = 0;
    let mut samples_to_write = MAX_RIGHT_TAPS as i32;

    if saveRangeFlag {
        let mark_start = getSampleRangeStart();
        let mark_end = getSampleRangeEnd();

        if mark_start > sample_fix_pos + MAX_RIGHT_TAPS as i32 || mark_end < sample_fix_pos {
            return; // nothing to do here
        }

        if mark_start > sample_fix_pos {
            sample_fix_offset += mark_start - sample_fix_pos;
            samples_to_write -= mark_start - sample_fix_pos;
        }

        sample_fix_pos -= mark_start;

        if sample_fix_pos + samples_to_write > mark_end {
            samples_to_write = mark_end - sample_fix_pos;
        }

        if samples_to_write < 0
            || samples_to_write > MAX_RIGHT_TAPS as i32
            || sample_fix_pos < 0
            || sample_fix_offset < 0
            || sample_fix_offset >= MAX_RIGHT_TAPS as i32
        {
            return;
        }
    }

    let f = ufopen(filenameU, "r+b"); // open in read+update mode (binary: the C used "r+", text mode on Windows, see C_BUGS.md)
    if f.is_null() {
        return;
    }

    let sample_16bit = s.flags & SAMPLE_16BIT != 0;
    let pos = if sample_16bit {
        sample_data_offset.wrapping_add((sample_fix_pos as u32).wrapping_mul(2))
    } else {
        sample_data_offset.wrapping_add(sample_fix_pos as u32)
    };
    fseek(f, pos as i64 as _, SEEK_SET);

    let off = sample_fix_offset as usize;
    if sample_16bit {
        fwrite(s.fixedSmp.as_ptr().add(off) as *const c_void, 2, samples_to_write as usize, f);
    } else {
        for i in 0..samples_to_write as usize {
            let mut fixed = s.fixedSmp[off + i] as i8 as u8;
            if editor.sampleSaveMode == SMP_SAVE_MODE_WAV {
                fixed ^= 0x80; // on 8-bit WAVs the sample data is unsigned
            }
            put_u8(f, fixed);
        }
    }

    fclose(f);
}

/// The current sample, or None (after a message) if it's empty.
unsafe fn current_sample() -> Option<(*mut Instr, *mut Sample)> {
    let ins = instr[editor.curInstr as usize];
    if ins.is_null() || (*ins).smp[editor.curSmp as usize].dataPtr.is_null() || (*ins).smp[editor.curSmp as usize].length == 0 {
        system_message("The sample is empty!");
        return None;
    }
    Some((ins, addr_of_mut!((*ins).smp[editor.curSmp as usize])))
}

/// (data pointer, length in samples) of the sample or the marked range.
unsafe fn sample_span(smp: &Sample, ranged: bool) -> (*const i8, u32) {
    let shift = (smp.flags & SAMPLE_16BIT != 0) as u32;
    if ranged {
        (smp.dataPtr.offset((getSampleRangeStart() << shift) as isize), getSampleRangeLength() as u32)
    } else {
        (smp.dataPtr, smp.length as u32)
    }
}

unsafe fn restore_taps_if_looped(filenameU: *const Unichar, sample_data_offset: u32, smp: &Sample) {
    let loop_enabled = get_loop_type(smp.flags) != LOOP_DISABLED;
    if loop_enabled && smp.length > smp.loopStart.wrapping_add(smp.loopLength) {
        file_restore_fixed_sample_data(filenameU, sample_data_offset, smp);
    }
}

unsafe fn finish() -> bool {
    std::ptr::write_volatile(addr_of_mut!(editor.diskOpReadDir), true); // force diskop re-read
    setMouseBusy(false);
    true
}

unsafe fn save_raw_sample(filenameU: *const Unichar, ranged: bool) -> bool {
    let Some((_, smp)) = current_sample() else { return false };
    let smp = &*smp;

    let (sample_ptr, sample_len) = sample_span(smp, ranged);

    let f = ufopen(filenameU, "wb");
    if f.is_null() {
        system_message("General I/O error during saving! Is the file in use?");
        return false;
    }

    // (The C wrote `sampleLen` bytes, i.e. only the first half of a 16-bit
    // sample; fixed here: the length is in samples.)
    let shift = (smp.flags & SAMPLE_16BIT != 0) as u32;
    let byte_len = (sample_len as usize) << shift;
    if fwrite(sample_ptr as *const c_void, byte_len, 1, f) != 1 {
        fclose(f);
        system_message("Error saving sample: General I/O error!");
        return false;
    }

    fclose(f);

    restore_taps_if_looped(filenameU, 0, smp);
    finish()
}

unsafe fn iff_write_chunk_header(f: *mut File, name: &[u8; 4], len: u32) {
    write_bytes(f, name);
    write_bytes(f, &len.to_be_bytes());
}

unsafe fn iff_write_u32(f: *mut File, v: u32) {
    write_bytes(f, &v.to_be_bytes());
}

unsafe fn iff_write_u16(f: *mut File, v: u16) {
    write_bytes(f, &v.to_be_bytes());
}

unsafe fn iff_write_chunk_data(f: *mut File, data: *const c_void, len: usize) {
    fwrite(data, 1, len, f);
    if len & 1 != 0 {
        put_u8(f, 0); // pad byte if chunk size is uneven
    }
}

/// Sample name: "Ranged data from FT2" for ranges, else up to 22 chars of the name.
unsafe fn sample_name(smp: &Sample, ranged: bool) -> (*const c_char, usize) {
    if ranged {
        (RANGED_DATA_STR.as_ptr() as *const c_char, RANGED_DATA_STR.len())
    } else {
        (smp.name.as_ptr(), c_strlen(&smp.name, 22))
    }
}

unsafe fn save_iff_sample(filenameU: *const Unichar, ranged: bool) -> bool {
    let Some((_, smp)) = current_sample() else { return false };
    let smp = &*smp;

    let f = ufopen(filenameU, "wb");
    if f.is_null() {
        system_message("General I/O error during saving! Is the file in use?");
        return false;
    }

    let shift = (smp.flags & SAMPLE_16BIT != 0) as u32;
    let (sample_ptr, sample_len) = sample_span(smp, ranged);

    // "FORM" chunk (size is filled in later)
    iff_write_chunk_header(f, b"FORM", 0);
    iff_write_u32(f, if shift != 0 { 0x31365356 } else { 0x38535658 }); // "16SV" (16-bit) or "8SVX" (8-bit)

    // "VHDR" chunk
    iff_write_chunk_header(f, b"VHDR", 20);

    if !ranged && get_loop_type(smp.flags) != LOOP_DISABLED {
        iff_write_u32(f, (smp.loopStart as u32) << shift); // oneShotHiSamples
        iff_write_u32(f, (smp.loopLength as u32) << shift); // repeatHiSamples
    } else {
        iff_write_u32(f, 0);
        iff_write_u32(f, 0);
    }

    iff_write_u32(f, 0); // samplesPerHiCycle

    // samplesPerSec
    let mut rate = getSampleC4Hz(smp as *const Sample as *mut Sample) as u32;
    if rate == 0 || rate > 65535 {
        rate = 16726;
    }
    iff_write_u16(f, rate as u16);

    put_u8(f, 1); // ctOctave (number of samples)
    put_u8(f, 0); // sCompression
    iff_write_u32(f, (smp.volume as u32).wrapping_mul(1024)); // volume (max: 65536/0x10000)

    // "NAME" chunk
    let (name_ptr, name_len) = sample_name(smp, ranged);
    if name_len > 0 {
        iff_write_chunk_header(f, b"NAME", name_len as u32);
        iff_write_chunk_data(f, name_ptr as *const c_void, name_len);
    }

    // "ANNO" chunk (we put the program name here)
    iff_write_chunk_header(f, b"ANNO", PROG_NAME_STR.len() as u32);
    iff_write_chunk_data(f, PROG_NAME_STR.as_ptr() as *const c_void, PROG_NAME_STR.len());

    // "BODY" chunk
    let body_len = sample_len << shift;
    iff_write_chunk_header(f, b"BODY", body_len);
    let sample_data_pos = ftell(f) as u32;
    iff_write_chunk_data(f, sample_ptr as *const c_void, body_len as usize);

    // go back and fill in "FORM" chunk size
    let form_len = (ftell(f) as u32).wrapping_sub(8);
    fseek(f, 4, SEEK_SET);
    iff_write_u32(f, form_len);

    fclose(f);

    restore_taps_if_looped(filenameU, sample_data_pos, smp);
    finish()
}

unsafe fn save_wav_sample(filenameU: *const Unichar, ranged: bool) -> bool {
    let Some((ins, smp)) = current_sample() else { return false };
    let (ins, smp) = (&*ins, &*smp);

    let f = ufopen(filenameU, "wb");
    if f.is_null() {
        system_message("General I/O error during saving! Is the file in use?");
        return false;
    }

    let shift = (smp.flags & SAMPLE_16BIT != 0) as u32;
    let (sample_ptr, sample_len) = sample_span(smp, ranged);
    let bit_depth: u32 = if shift != 0 { 16 } else { 8 };

    // wavHeader_t
    let sample_rate = getSampleC4Hz(smp as *const Sample as *mut Sample) as u32;
    let data_size = sample_len << shift;
    let mut h = [0u8; 44];
    put_le32(&mut h, 0, 0x46464952); // "RIFF"
    put_le32(&mut h, 4, 0); // chunkSize: filled in later
    put_le32(&mut h, 8, 0x45564157); // "WAVE"
    put_le32(&mut h, 12, 0x20746D66); // "fmt "
    put_le32(&mut h, 16, 16);
    put_le16(&mut h, 20, 1); // audioFormat
    put_le16(&mut h, 22, 1); // numChannels
    put_le32(&mut h, 24, sample_rate);
    put_le32(&mut h, 28, sample_rate.wrapping_mul(bit_depth) / 8); // byteRate
    put_le16(&mut h, 32, (bit_depth / 8) as u16); // blockAlign
    put_le16(&mut h, 34, bit_depth as u16);
    put_le32(&mut h, 36, 0x61746164); // "data"
    put_le32(&mut h, 40, data_size);

    write_all(f, &h);

    // sample data
    let sample_data_pos = ftell(f) as u32;
    if bit_depth == 16 {
        fwrite(sample_ptr as *const c_void, 2, sample_len as usize, f);
    } else {
        for i in 0..sample_len as usize {
            put_u8(f, (*sample_ptr.add(i) as u8) ^ 0x80); // write as unsigned 8-bit data
        }
    }

    if data_size & 1 != 0 {
        put_u8(f, 0); // pad byte if chunk size is uneven
    }

    // "smpl" chunk if loop is enabled
    if !ranged && get_loop_type(smp.flags) != LOOP_DISABLED {
        let mut c = [0u8; 68]; // samplerChunk_t
        put_le32(&mut c, 0, 0x6C706D73); // "smpl"
        put_le32(&mut c, 4, 68 - 8);
        // (a zero rate divides by zero in the C: it crashes on x86, gives 0 on arm64)
        put_le32(&mut c, 16, 1_000_000_000u32.checked_div(sample_rate).unwrap_or(0)); // dwSamplePeriod
        put_le32(&mut c, 20, 60); // dwMIDIUnityNote (60 = MIDI middle-C)
        put_le32(&mut c, 36, 1); // cSampleLoops
        put_le32(&mut c, 48, (get_loop_type(smp.flags) as u32).wrapping_sub(1)); // loop.dwType: 0 = forward, 1 = ping-pong
        put_le32(&mut c, 52, smp.loopStart as u32); // loop.dwStart
        put_le32(&mut c, 56, (smp.loopStart.wrapping_add(smp.loopLength) as u32).wrapping_sub(1)); // loop.dwEnd

        write_all(f, &c);
        // (chunk size is even: no pad byte)
    }

    // ModPlug Tracker "xtra" chunk
    if !ranged {
        let mut c = [0u8; 24]; // mptExtraChunk_t
        put_le32(&mut c, 0, 0x61727478); // "xtra"
        put_le32(&mut c, 4, 24 - 8);
        put_le32(&mut c, 8, 0x20); // flags: set pan flag
        put_le16(&mut c, 12, smp.panning as u16); // defaultPan: 0..255
        put_le16(&mut c, 14, smp.volume as u16 * 4); // defaultVolume: 0..256
        put_le16(&mut c, 16, 64); // globalVolume: 0..64
        c[20] = ins.autoVibType; // 0 = sine, 1 = square, 2 = ramp up, 3 = ramp down
        c[21] = ins.autoVibSweep;
        c[22] = ins.autoVibDepth;
        c[23] = ins.autoVibRate;

        write_all(f, &c);
    }

    // LIST->INFO->INAM chunk
    let (name_ptr, name_len) = sample_name(smp, ranged);
    let prog_name_len = PROG_NAME_STR.len() as u32;

    // "INFO" + ISFT sub-chunk (+ INAM sub-chunk). (The C used the program
    // name's length for the INAM part too, giving a wrong LIST size whenever
    // the sample name's padded length differs; fixed here.)
    let name_len32 = name_len as u32;
    let mut list_len: u32 = 4 + (4 + 4) + (prog_name_len + 1 + ((prog_name_len + 1) & 1));
    if name_len > 0 {
        list_len += (4 + 4) + (name_len32 + 1 + ((name_len32 + 1) & 1));
    }

    write_bytes(f, b"LIST");
    write_bytes(f, &list_len.to_le_bytes());
    write_bytes(f, b"INFO");

    if name_len > 0 {
        let len = name_len as u32 + 1;
        write_bytes(f, b"INAM");
        write_bytes(f, &len.to_le_bytes());
        fwrite(name_ptr as *const c_void, 1, name_len, f);
        put_u8(f, 0); // string termination
        if len & 1 != 0 {
            put_u8(f, 0); // pad byte
        }
    }

    let len = prog_name_len + 1;
    write_bytes(f, b"ISFT");
    write_bytes(f, &len.to_le_bytes());
    write_bytes(f, PROG_NAME_STR);
    put_u8(f, 0); // string termination
    if len & 1 != 0 {
        put_u8(f, 0); // pad byte
    }

    // go back and fill in "RIFF" chunk size
    let riff_len = (ftell(f) as u32).wrapping_sub(8);
    fseek(f, 4, SEEK_SET);
    write_bytes(f, &riff_len.to_le_bytes());

    fclose(f);

    restore_taps_if_looped(filenameU, sample_data_pos, smp);
    finish()
}

/// Save with the current `editor.sampleSaveMode` (used by the save thread).
pub(crate) unsafe fn save_sample_now(filenameU: *const Unichar, ranged: bool) -> bool {
    match editor.sampleSaveMode {
        SMP_SAVE_MODE_RAW => save_raw_sample(filenameU, ranged),
        SMP_SAVE_MODE_IFF => save_iff_sample(filenameU, ranged),
        _ => save_wav_sample(filenameU, ranged), // SMP_SAVE_MODE_WAV
    }
}

/// Saves the current sample (or the marked range) on a thread.
#[no_mangle]
pub unsafe extern "C" fn saveSample(filenameU: *mut Unichar, saveAsRange: bool) {
    saveRangeFlag = saveAsRange;
    ustrcpy(editor.tmpFilenameU, filenameU);

    mouseAnimOn();
    let spawned = std::thread::Builder::new().name("sample save thread".into()).spawn(|| unsafe {
        if editor.tmpFilenameU.is_null() {
            system_message("General I/O error during saving! Is the file in use?");
            return;
        }

        let old_path = getDiskOpCurPath();

        // in "save range mode", we must enter the sample directory
        if saveRangeFlag {
            uchdir(getDiskOpSmpPath());
        }

        if !save_sample_now(editor.tmpFilenameU, saveRangeFlag) {
            setMouseBusy(false); // (the C left the busy pointer on after an error; see C_BUGS.md)
        }

        // set back old working directory if we changed it
        if saveRangeFlag {
            uchdir(old_path);
        }
    });

    if spawned.is_err() {
        system_message("Couldn't create thread!");
    }
}

/// Test hook: set the range flag the save thread would have set.
#[cfg(all(test, ft2_ref_savers))]
pub(crate) unsafe fn set_save_range_flag(on: bool) {
    saveRangeFlag = on;
}
