//! XM and MOD saving (port of `ft2_module_saver.c`).

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ffi::c_void;
use std::ptr::addr_of_mut;

use super::common::*;
use crate::ft2_audio::{audio, pauseAudio, resumeAudio};
use crate::ft2_replayer::{
    delta2Samp, getRealUsedSamples, getUsedSamples, get_loop_type, instr, pattern, patternEmpty, patternNumRows,
    removeSongModifiedFlag, samp2Delta, song, Sample, LOOP_DISABLED, LOOP_PINGPONG, MAX_CHANNELS, MAX_PATTERNS, NOTE_OFF,
    SAMPLE_16BIT,
};
use crate::ft2_structs::{editor, Unichar};
use crate::ft2_tables::modPeriods;
use crate::ft2_sample_ed::{fixSample, unfixSample};

const PROG_NAME_STR: &[u8] = b"Fasttracker II clone";
const INSTR_HEADER_SIZE: usize = 263;
const XM_SMP_HDR_SIZE: usize = 40;
const XM_PAT_HDR_SIZE: usize = 9;
const MOD_HDR_SIZE: usize = 1084;

static mut smpChunkBuf: [i8; 1024] = [0; 1024];
static mut packedPattData: [u8; 65536] = [0; 65536];
static mut modPattData: [u8; 64 * 32 * 4] = [0; 64 * 32 * 4];

const MOD_IDS: [&[u8; 4]; 32] = [
    b"1CHN", b"2CHN", b"3CHN", b"4CHN", b"5CHN", b"6CHN", b"7CHN", b"8CHN", b"9CHN", b"10CH", b"11CH", b"12CH", b"13CH",
    b"14CH", b"15CH", b"16CH", b"17CH", b"18CH", b"19CH", b"20CH", b"21CH", b"22CH", b"23CH", b"24CH", b"25CH", b"26CH",
    b"27CH", b"28CH", b"29CH", b"30CH", b"31CH", b"32CH",
];

extern "C" {
    fn setMouseBusy(busy: bool);
    fn mouseAnimOn();
}

fn sample_length_bytes(s: &Sample) -> i32 {
    if s.flags & SAMPLE_16BIT != 0 {
        s.length.wrapping_mul(2)
    } else {
        s.length
    }
}

unsafe fn io_error() -> bool {
    system_message("Error saving module: general I/O error!");
    false
}

#[no_mangle]
pub unsafe extern "C" fn saveXM(filenameU: *mut Unichar) -> bool {
    let f = ufopen(filenameU, "wb");
    if f.is_null() {
        system_message("Error opening file for saving, is it in use?");
        return false;
    }

    // xmHdr_t
    let mut h = [0u8; 336];
    h[0..17].copy_from_slice(b"Extended Module: ");

    // song name (yes, FT2 pads the name with spaces)
    h[17..37].fill(b' ');
    let name_len = c_strlen(&song.name, 20);
    for i in 0..name_len {
        h[17 + i] = song.name[i] as u8;
    }

    h[37] = 0x1A;

    // program/tracker name (also padded with spaces)
    h[38..58].fill(b' ');
    let n = PROG_NAME_STR.len().min(20);
    h[38..38 + n].copy_from_slice(&PROG_NAME_STR[..n]);

    put_le16(&mut h, 58, 0x0104); // version
    put_le32(&mut h, 60, 20 + 256); // headerSize
    put_le16(&mut h, 64, song.songLength);
    put_le16(&mut h, 66, song.songLoopStart);
    put_le16(&mut h, 68, song.numChannels as u16);

    // count number of patterns
    let mut num_patterns = MAX_PATTERNS as i16;
    loop {
        if patternEmpty((num_patterns - 1) as u16) {
            num_patterns -= 1;
        } else {
            break;
        }
        if num_patterns <= 0 {
            break;
        }
    }
    put_le16(&mut h, 70, num_patterns as u16);

    // count number of instruments
    let mut num_instr: i16 = 128;
    while num_instr > 0 && getUsedSamples(num_instr) == 0 && song.instrName[num_instr as usize][0] == 0 {
        num_instr -= 1;
    }
    put_le16(&mut h, 72, num_instr as u16);

    put_le16(&mut h, 74, audio.linearPeriodsFlag as u16); // flags
    put_le16(&mut h, 76, song.speed);
    put_le16(&mut h, 78, song.BPM);
    h[80..336].copy_from_slice(&song.orders);

    if !write_all(f, &h) {
        fclose(f);
        return io_error();
    }

    for i in 0..num_patterns as usize {
        if patternEmpty(i as u16) {
            if !pattern[i].is_null() {
                free(pattern[i] as *mut c_void);
                pattern[i] = std::ptr::null_mut();
            }
            patternNumRows[i] = 64;
        }

        // xmPatHdr_t: headerSize, type, numRows, dataSize
        let mut ph = [0u8; XM_PAT_HDR_SIZE];
        put_le32(&mut ph, 0, XM_PAT_HDR_SIZE as u32);
        ph[4] = 0;
        put_le16(&mut ph, 5, patternNumRows[i] as u16);

        if pattern[i].is_null() {
            put_le16(&mut ph, 7, 0);
            if !write_all(f, &ph) {
                fclose(f);
                return io_error();
            }
        } else {
            let data_size = pack_patt(addr_of_mut!(packedPattData) as *mut u8, pattern[i] as *const u8, patternNumRows[i] as u16);
            put_le16(&mut ph, 7, data_size);

            let mut result = write_all(f, &ph) as usize;
            result += write_all(f, &packedPattData[..data_size as usize]) as usize;
            if result != 2 {
                fclose(f);
                return io_error();
            }
        }
    }

    // xmInsHdr_t + 16 xmSmpHdr_t (cleared once: reserved bytes stay zero)
    let mut ih = [0u8; INSTR_HEADER_SIZE + 16 * XM_SMP_HDR_SIZE];

    for i in 1..=num_instr {
        let j = if instr[i as usize].is_null() { 0 } else { i as usize };
        let a = getUsedSamples(i);

        // instrument name (padded with zeroes)
        ih[4..26].fill(0);
        let name = &song.instrName[i as usize];
        for k in 0..c_strlen(name, 22) {
            ih[4 + k] = name[k] as u8;
        }

        ih[26] = 0; // type
        put_le16(&mut ih, 27, a as u16); // numSamples
        put_le32(&mut ih, 29, XM_SMP_HDR_SIZE as u32); // sampleSize

        let instr_size: u32;
        if a > 0 {
            let ins = &*instr[j];

            ih[33..33 + 96].copy_from_slice(&ins.note2SampleLUT);
            for p in 0..12 {
                for k in 0..2 {
                    put_le16(&mut ih, 129 + (p * 2 + k) * 2, ins.volEnvPoints[p][k] as u16);
                    put_le16(&mut ih, 177 + (p * 2 + k) * 2, ins.panEnvPoints[p][k] as u16);
                }
            }
            ih[225] = ins.volEnvLength;
            ih[226] = ins.panEnvLength;
            ih[227] = ins.volEnvSustain;
            ih[228] = ins.volEnvLoopStart;
            ih[229] = ins.volEnvLoopEnd;
            ih[230] = ins.panEnvSustain;
            ih[231] = ins.panEnvLoopStart;
            ih[232] = ins.panEnvLoopEnd;
            ih[233] = ins.volEnvFlags;
            ih[234] = ins.panEnvFlags;
            ih[235] = ins.autoVibType;
            ih[236] = ins.autoVibSweep;
            ih[237] = ins.autoVibDepth;
            ih[238] = ins.autoVibRate;
            put_le16(&mut ih, 239, ins.fadeout);
            ih[241] = ins.midiOn as u8;
            ih[242] = ins.midiChannel;
            put_le16(&mut ih, 243, ins.midiProgram as u16);
            put_le16(&mut ih, 245, ins.midiBend as u16);
            ih[247] = ins.mute as u8;
            instr_size = INSTR_HEADER_SIZE as u32;

            for k in 0..a as usize {
                let s = &ins.smp[k];
                let o = INSTR_HEADER_SIZE + k * XM_SMP_HDR_SIZE;

                let shift = (s.flags & SAMPLE_16BIT != 0) as u32;
                let mut length = (s.length as u32) << shift;
                if s.dataPtr.is_null() {
                    length = 0;
                }
                put_le32(&mut ih, o, length);
                put_le32(&mut ih, o + 4, (s.loopStart as u32) << shift);
                put_le32(&mut ih, o + 8, (s.loopLength as u32) << shift);
                ih[o + 12] = s.volume;
                ih[o + 13] = s.finetune as u8;
                ih[o + 14] = s.flags;
                ih[o + 15] = s.panning;
                ih[o + 16] = s.relativeNote as u8;

                let name_len = c_strlen(&s.name, 22);
                ih[o + 17] = name_len as u8; // nameLength

                // yes, FT2 pads the name with spaces
                ih[o + 18..o + 40].fill(b' ');
                for c in 0..name_len {
                    ih[o + 18 + c] = s.name[c] as u8;
                }
            }
        } else {
            instr_size = 22 + 11;
        }
        put_le32(&mut ih, 0, instr_size);

        let hdr_len = instr_size as usize + a.max(0) as usize * XM_SMP_HDR_SIZE;
        if !write_all(f, &ih[..hdr_len]) {
            fclose(f);
            return io_error();
        }

        for k in 0..a.max(0) as usize {
            let s: *mut Sample = addr_of_mut!((*instr[j]).smp[k]);
            if (*s).dataPtr.is_null() {
                continue;
            }

            unfixSample(s);
            samp2Delta((*s).dataPtr, (*s).length, (*s).flags);

            let bytes = sample_length_bytes(&*s);
            let result = fwrite((*s).dataPtr as *const c_void, 1, bytes as usize, f);

            delta2Samp((*s).dataPtr, (*s).length, (*s).flags);
            fixSample(s);

            if result != bytes as usize {
                fclose(f);
                return io_error();
            }
        }
    }

    removeSongModifiedFlag();

    fclose(f);

    std::ptr::write_volatile(addr_of_mut!(editor.diskOpReadDir), true); // force diskop re-read

    setMouseBusy(false);
    true
}

pub(crate) unsafe fn save_mod(filenameU: *mut Unichar) -> bool {
    let mut song_length = song.songLength as i32;
    if song_length > 128 {
        song_length = 128;
        system_message("Warning: Song length is above 128!");
    }

    // calculate number of patterns referenced (max 128 orders)
    let mut num_patterns: i32 = 0;
    for i in 0..song_length.max(0) as usize {
        num_patterns = num_patterns.max(song.orders[i] as i32);
    }
    num_patterns += 1;

    if num_patterns > 100 {
        num_patterns = 100;
        system_message("Warning: Song has more than 100 patterns!");
    }

    // check if song has more than 31 instruments
    if (32..=128).any(|i| getRealUsedSamples(i) > 0) {
        system_message("Warning: Song has more than 31 instruments!");
    }

    // check if the first 31 samples have a length above 65534 samples
    let (mut too_long, mut long) = (false, false);
    for i in 1..=31 {
        let ins = instr[i];
        if ins.is_null() {
            continue;
        }
        let smp = &(*ins).smp[0];
        if smp.length > 131070 {
            too_long = true;
        } else if smp.length > 65534 {
            long = true;
        }
    }
    if too_long {
        system_message("Warning: Song has sample lengths that are too long for the MOD format!");
    } else if long {
        system_message("Warning: Song has sample lengths above 65534! Not all MOD players support this.");
    }

    // check if XM instrument features are being used
    let mut xm_features = false;
    for i in 1..=31i16 {
        let ins = instr[i as usize];
        if ins.is_null() {
            continue;
        }
        let ins = &*ins;
        let smp = &ins.smp[0];

        let j = getRealUsedSamples(i);
        if j > 1 {
            xm_features = true;
            break;
        }

        if j == 1
            && (ins.fadeout != 0
                || ins.volEnvFlags != 0
                || ins.panEnvFlags != 0
                || ins.autoVibRate > 0
                || get_loop_type(smp.flags) == LOOP_PINGPONG
                || smp.relativeNote != 0
                || ins.midiOn)
        {
            xm_features = true;
            break;
        }
    }
    if xm_features {
        system_message("Warning: Song is using XM instrument features!");
    }

    let (mut too_long_patterns, mut too_many_instr, mut incompat_efx, mut note_underflow) = (false, false, false, false);
    let num_channels = song.numChannels.clamp(0, MAX_CHANNELS as i32) as usize;

    for i in 0..num_patterns as usize {
        if pattern[i].is_null() {
            continue;
        }

        if patternNumRows[i] < 64 {
            system_message("Error: Pattern lengths can't be below 64! Module wasn't saved.");
            return false;
        }

        if patternNumRows[i] > 64 {
            too_long_patterns = true;
        }

        for j in 0..64 {
            for k in 0..num_channels {
                let p = &*pattern[i].add(j * MAX_CHANNELS + k);

                if p.instr > 31 {
                    too_many_instr = true;
                }
                if p.efx > 0xF || p.vol != 0 {
                    incompat_efx = true;
                }
                // added security that wasn't present in FT2
                if p.note > 0 && p.note < 10 {
                    note_underflow = true;
                }
            }
        }
    }

    if too_long_patterns {
        system_message("Warning: Song has pattern lengths above 64!");
    }
    if too_many_instr {
        system_message("Warning: Patterns have instrument numbers above 31!");
    }
    if incompat_efx {
        system_message("Warning: Patterns have incompatible effects!");
    }
    if note_underflow {
        system_message("Warning: Patterns have notes below A-0!");
    }

    // save module now: modHdr_t
    let mut hdr = [0u8; MOD_HDR_SIZE];

    // song name (padded with zeroes)
    for i in 0..c_strlen(&song.name, 20) {
        hdr[i] = song.name[i] as u8;
    }

    let num_orders = song_length as u8; // pre-clamped to 0..128
    hdr[950] = num_orders;

    let mut loop_start = song.songLoopStart as u8;
    if loop_start >= num_orders {
        loop_start = 0; // repeat-point must be lower than the song length
    }
    hdr[951] = loop_start;

    hdr[952..952 + num_orders as usize].copy_from_slice(&song.orders[..num_orders as usize]);

    let id: &[u8; 4] = if song.numChannels == 4 {
        if num_patterns > 64 {
            b"M!K!"
        } else {
            b"M.K."
        }
    } else {
        MOD_IDS[(song.numChannels - 1).clamp(0, 31) as usize]
    };
    hdr[1080..1084].copy_from_slice(id);

    // fill MOD sample headers (lengths/loops in words, big-endian)
    let mut smp_words = [0u16; 32];
    for i in 1..=31usize {
        let o = 20 + (i - 1) * 30;

        let name = &song.instrName[i];
        for c in 0..c_strlen(name, 22) {
            hdr[o + c] = name[c] as u8;
        }

        if !instr[i].is_null() && getRealUsedSamples(i as i16) != 0 {
            let smp = &(*instr[i]).smp[0];

            let mut length = smp.length >> 1;
            let mut loop_start = smp.loopStart >> 1;
            let mut loop_length = smp.loopLength >> 1;

            if length > u16::MAX as i32 {
                length = u16::MAX as i32;
            }

            if get_loop_type(smp.flags) == LOOP_DISABLED {
                loop_start = 0;
                loop_length = 1;
            } else {
                if loop_length == 0 {
                    loop_length = 1; // ProTracker hates loopLengths of zero
                }
                if loop_start.wrapping_add(loop_length) > length {
                    loop_start = 0;
                    loop_length = 1;
                }
            }

            smp_words[i] = length as u16;
            put_be16(&mut hdr, o + 22, length as u16);
            hdr[o + 24] = (smp.finetune as u8) >> 4; // FINETUNE_XM2MOD
            hdr[o + 25] = smp.volume;
            put_be16(&mut hdr, o + 26, loop_start as u16);
            put_be16(&mut hdr, o + 28, loop_length as u16);
        }
    }

    let f = ufopen(filenameU, "wb");
    if f.is_null() {
        system_message("Error opening file for saving, is it in use?");
        return false;
    }

    // write header
    if write_bytes(f, &hdr) != hdr.len() {
        system_message("Error saving module: general I/O error!");
        fclose(f);
        return false;
    }

    // write pattern data
    let pattern_bytes = num_channels * 64 * 4;
    for i in 0..num_patterns as usize {
        if pattern[i].is_null() {
            modPattData[..pattern_bytes].fill(0); // empty pattern
        } else {
            let mut offs = 0;
            for j in 0..64 {
                for k in 0..num_channels {
                    let p = &*pattern[i].add(j * MAX_CHANNELS + k);

                    let mut inst = p.instr;
                    let mut note = p.note;

                    if inst > 31 {
                        inst = 0; // FT2 bugfix: prevent overflow
                    }
                    if note == NOTE_OFF {
                        note = 0; // FT2 bugfix: convert note-off into no note for MOD saving
                    }
                    if note > 0 && note < 10 {
                        note = 10; // FT2 bugfix: clamp notes below 10 (A-0) to prevent 12-bit period overflow
                    }

                    if note == 0 {
                        modPattData[offs] = inst & 0xF0;
                        modPattData[offs + 1] = 0;
                    } else {
                        let period = modPeriods[(note - 1) as usize];
                        modPattData[offs] = (inst & 0xF0) | ((period >> 8) & 0x0F) as u8;
                        modPattData[offs + 1] = (period & 0xFF) as u8;
                    }

                    // FT2 bugfix: if effect is overflowing (0xF in .MOD), set effect and param to 0
                    if p.efx > 0x0F {
                        modPattData[offs + 2] = (inst & 0x0F) << 4;
                        modPattData[offs + 3] = 0;
                    } else {
                        modPattData[offs + 2] = ((inst & 0x0F) << 4) | (p.efx & 0x0F);
                        modPattData[offs + 3] = p.efxData;
                    }

                    offs += 4;
                }
            }
        }

        if write_bytes(f, &modPattData[..pattern_bytes]) != pattern_bytes {
            system_message("Error saving module: general I/O error!");
            fclose(f);
            return false;
        }
    }

    // write sample data
    for i in 1..=31usize {
        if instr[i].is_null() || getRealUsedSamples(i as i16) == 0 {
            continue;
        }

        let smp: *mut Sample = addr_of_mut!((*instr[i]).smp[0]);
        if (*smp).dataPtr.is_null() || (*smp).length <= 0 {
            continue;
        }

        unfixSample(smp);

        let sample_bytes = smp_words[i] as usize * 2;

        if (*smp).flags & SAMPLE_16BIT != 0 {
            // 16-bit sample: convert to 8-bit, in chunks
            let mut samples_written = 0usize;
            while samples_written < sample_bytes {
                let to_write = smpChunkBuf.len().min(sample_bytes - samples_written);

                let src16 = ((*smp).dataPtr as *const i16).add(samples_written);
                for j in 0..to_write {
                    smpChunkBuf[j] = (std::ptr::read_unaligned(src16.add(j)) >> 8) as i8;
                }

                if fwrite(addr_of_mut!(smpChunkBuf) as *const c_void, 1, to_write, f) != to_write {
                    fixSample(smp);
                    system_message("Error saving module: general I/O error!");
                    fclose(f);
                    return false;
                }

                samples_written += to_write;
            }
        } else if fwrite((*smp).dataPtr as *const c_void, 1, sample_bytes, f) != sample_bytes {
            // 8-bit sample
            fixSample(smp);
            system_message("Error saving module: general I/O error!");
            fclose(f);
            return false;
        }

        fixSample(smp);
    }

    fclose(f);
    removeSongModifiedFlag();

    std::ptr::write_volatile(addr_of_mut!(editor.diskOpReadDir), true); // force diskop re-read

    setMouseBusy(false);
    true
}

/// XM pattern packing (FT2's format).
unsafe fn pack_patt(mut write_ptr: *mut u8, mut patt_ptr: *const u8, num_rows: u16) -> u16 {
    if patt_ptr.is_null() {
        return 0;
    }

    let num_channels = song.numChannels.clamp(0, MAX_CHANNELS as i32) as usize;
    let pitch = 5 * (MAX_CHANNELS - num_channels);
    let mut total_pack_len: u16 = 0;

    for _ in 0..num_rows {
        for _ in 0..num_channels {
            let bytes: [u8; 5] = std::array::from_fn(|k| *patt_ptr.add(k));
            patt_ptr = patt_ptr.add(5);

            let first_byte_ptr = write_ptr;
            write_ptr = write_ptr.add(1);

            let mut pack_bits = 0u8;
            for (bit, &b) in bytes[..4].iter().enumerate() {
                // note, instrument, volume column, effect
                if b > 0 {
                    pack_bits |= 1 << bit;
                    *write_ptr = b;
                    write_ptr = write_ptr.add(1);
                }
            }

            if pack_bits == 15 {
                // no packing needed: write the pattern data as is, over the pack byte
                write_ptr = first_byte_ptr;
                for b in bytes {
                    *write_ptr = b;
                    write_ptr = write_ptr.add(1);
                }
                total_pack_len = total_pack_len.wrapping_add(5);
                continue;
            }

            if bytes[4] > 0 {
                // effect parameter
                pack_bits |= 16;
                *write_ptr = bytes[4];
                write_ptr = write_ptr.add(1);
            }

            *first_byte_ptr = pack_bits | 128; // write pack bits byte
            total_pack_len = total_pack_len.wrapping_add(write_ptr.offset_from(first_byte_ptr) as u16);
        }

        // skip unused channels (unpacked patterns always have 32 channels)
        patt_ptr = patt_ptr.add(pitch);
    }

    total_pack_len
}

extern "C" {
    fn free(p: *mut c_void);
}

/// Saves the song (XM or MOD, per `editor.moduleSaveMode`) on a thread.
#[no_mangle]
pub unsafe extern "C" fn saveMusic(filenameU: *mut Unichar) {
    ustrcpy(editor.tmpFilenameU, filenameU);

    mouseAnimOn();
    let spawned = std::thread::Builder::new().name("mod save thread".into()).spawn(|| unsafe {
        if editor.tmpFilenameU.is_null() {
            return;
        }

        pauseAudio();
        let saved = if editor.moduleSaveMode == 1 { saveXM(editor.tmpFilenameU) } else { save_mod(editor.tmpFilenameU) };
        resumeAudio();
        if !saved {
            setMouseBusy(false); // (the C left the busy pointer on after an error; see C_BUGS.md)
        }
    });

    if spawned.is_err() {
        system_message("Couldn't create thread!");
    }
}
