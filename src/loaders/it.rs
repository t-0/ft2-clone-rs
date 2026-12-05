//! (Lossy) Impulse Tracker module loader (port of `modloaders/ft2_load_it.c`).
//!
//! It makes little sense to convert this format to XM, as it results
//! in severe conversion losses. The reason I wrote this loader anyway,
//! is so that you can import IT files to extract samples, pattern data
//! and so on.
//!
//! Note: Data sanitation is done in the last stage
//! of module loading, so you don't need to do that here.

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ffi::c_void;
use std::ptr::{addr_of, addr_of_mut};

use super::common::*;
use crate::ft2_replayer::{
    get_loop_type, setSampleC4Hz, Instr, Note, Sample, ENV_ENABLED, ENV_LOOP, ENV_SUSTAIN, LOOP_DISABLED,
    LOOP_FORWARD, LOOP_PINGPONG, MAX_CHANNELS, MAX_INST, MAX_ORDERS, MAX_PATT_LEN, MAX_SMP_PER_INST, NOTE_OFF,
    SAMPLE_16BIT,
};

const IT_HDR_SIZE: usize = 192; // itHdr_t
const IT_INS_HDR_SIZE: usize = 550; // itInsHdr_t
const IT_OLD_INS_HDR_SIZE: usize = 554; // itOldInsHdr_t
const IT_SMP_HDR_SIZE: usize = 80; // itSmpHdr_t
const ENV_SIZE: usize = 82; // env_t

// field offsets shared by itInsHdr_t and itOldInsHdr_t
const INS_NAME: usize = 32; // instrumentName[26]
const INS_SMP_NOTE_TABLE: usize = 64; // smpNoteTable[120] (uint16_t)

const TMP_BUFFER_SIZE: usize = 65536;

static volPortaConv: [u8; 9] = [1, 4, 8, 16, 32, 64, 96, 128, 255];

// (static in the C: kept across loads, so short reads leave old values in place)
static mut insOffs: [u32; 256] = [0; 256];
static mut smpOffs: [u32; 256] = [0; 256];
static mut patOffs: [u32; 256] = [0; 256];
static mut smpHdrs: [[u8; IT_SMP_HDR_SIZE]; 256] = [[0; IT_SMP_HDR_SIZE]; 256];

/// Hooks for the differential test: flags the inputs where the C reads
/// uninitialized/out-of-bounds memory (so its result can't be compared).
#[cfg(test)]
pub(crate) mod test_hooks {
    /// the C would read uninitialized locals or past the end of tmpBuffer
    pub static mut C_UB: bool = false;
    /// an uncompressed sample read came up short (rest of the malloc'd sample data is uninitialized)
    pub static mut SHORT_SAMPLE_READ: bool = false;
    /// if > 0: samples longer than this are treated as an allocation failure (keeps fuzzing light)
    pub static mut MAX_TEST_SAMPLE_LEN: i32 = 0;
}

#[inline]
fn c_ub() {
    #[cfg(test)]
    unsafe {
        test_hooks::C_UB = true;
    }
}

/// Test only: pretend allocating very long samples fails (and have the test skip the C).
#[inline]
fn test_sample_too_long(_length: i32) -> bool {
    #[cfg(test)]
    unsafe {
        if test_hooks::MAX_TEST_SAMPLE_LEN > 0 && _length > test_hooks::MAX_TEST_SAMPLE_LEN {
            c_ub();
            return true;
        }
    }
    false
}

#[inline]
fn note_short_sample_read() {
    #[cfg(test)]
    unsafe {
        test_hooks::SHORT_SAMPLE_READ = true;
    }
}

/// `itSmpHdr_t` fields
#[derive(Clone, Copy)]
struct ItSmpHdr {
    sampleName: [u8; 22], // (first 22 of 26 chars: all that's used)
    flags: u8,
    vol: u8,
    cvt: u8,
    defPan: u8,
    length: u32,
    loopBegin: u32,
    loopEnd: u32,
    c5Speed: u32,
    offsetInFile: u32,
    autoVibratoSpeed: u8,
    autoVibratoDepth: u8,
    autoVibratoRate: u8,
    autoVibratoWaveform: u8,
}

const SMP_NAME: usize = 20; // sampleName[26]

unsafe fn smp_hdr(i: usize) -> ItSmpHdr {
    let b = &smpHdrs[i];
    let mut sampleName = [0u8; 22];
    sampleName.copy_from_slice(&b[SMP_NAME..SMP_NAME + 22]);
    ItSmpHdr {
        sampleName,
        flags: b[18],
        vol: b[19],
        cvt: b[46],
        defPan: b[47],
        length: le32(b, 48),
        loopBegin: le32(b, 52),
        loopEnd: le32(b, 56),
        c5Speed: le32(b, 60),
        offsetInFile: le32(b, 72),
        autoVibratoSpeed: b[76],
        autoVibratoDepth: b[77],
        autoVibratoRate: b[78],
        autoVibratoWaveform: b[79],
    }
}

/// `memcpy(songTmp.instrName[1+i], src, 22); songTmp.instrName[1+i][22] = '\0';`
unsafe fn set_instr_name(i: usize, src: &[u8]) {
    copy_name(&mut songTmp.instrName[1 + i], src, 22);
    songTmp.instrName[1 + i][22] = 0;
}

#[no_mangle]
pub unsafe extern "C" fn loadIT(f: *mut File, filesize: u32) -> bool {
    let mut h = [0u8; IT_HDR_SIZE];

    if (filesize as usize) < IT_HDR_SIZE {
        msg_box("This IT module is not supported or is corrupt!");
        return false;
    }

    // (can't come up short: the file is at least this big and the driver rewinds it)
    read_exact(f, &mut h);

    let ord_num = le16(&h, 32);
    let ins_num = le16(&h, 34);
    let smp_num = le16(&h, 36);
    let pat_num = le16(&h, 38);
    let cmwt = le16(&h, 42);
    let flags = le16(&h, 44);
    let speed = h[50];
    let bpm = h[51];

    if ord_num > 257 || ins_num > 256 || smp_num > 256 || pat_num > 256 {
        msg_box("This IT module is not supported or is corrupt!");
        return false;
    }

    tmpLinearPeriodsFlag = flags & 8 != 0;

    let song = addr_of_mut!(songTmp);
    (*song).pattNum = pat_num as i16;
    (*song).speed = speed as u16;
    (*song).BPM = bpm as u16;

    copy_name(&mut (*song).name, &h[4..], 20);
    (*song).name[20] = 0;

    let old_format = cmwt < 0x200;
    let song_uses_instruments = flags & 4 != 0;
    let old_effects = flags & 16 != 0;
    let compat_gxx = flags & 32 != 0;

    // read order list
    for _ in 0..MAX_ORDERS {
        let patt = getc_u8(f);
        if patt == 254 {
            // separator ("+++"), skip it
            continue;
        }

        if patt == 255 {
            // end of pattern list
            break;
        }

        // (songLength starts at 0 (cleared by the driver) and stops at 255, so this is always in range)
        if let Some(o) = (*song).orders.get_mut((*song).songLength as usize) {
            *o = patt;
        }

        (*song).songLength = (*song).songLength.wrapping_add(1);
        if (*song).songLength as usize == MAX_ORDERS - 1 {
            break;
        }
    }

    // read file pointers
    seek(f, IT_HDR_SIZE as i64 + ord_num as i64, SEEK_SET);
    fread(addr_of_mut!(insOffs) as *mut c_void, 4, ins_num as usize, f);
    fread(addr_of_mut!(smpOffs) as *mut c_void, 4, smp_num as usize, f);
    fread(addr_of_mut!(patOffs) as *mut c_void, 4, pat_num as usize, f);

    for i in 0..smp_num as usize {
        seek(f, smpOffs[i] as i64, SEEK_SET);
        fread(addr_of_mut!(smpHdrs[i]) as *mut c_void, IT_SMP_HDR_SIZE, 1, f);
    }

    if !song_uses_instruments {
        // read samples (as instruments)
        let num_ins = (smp_num as usize).min(MAX_INST);
        for i in 0..num_ins {
            if !allocateTmpInstr(1 + i as i32) {
                msg_box("Not enough memory!");
                return false;
            }

            let ins = instrTmp[1 + i];
            let src_smp = smp_hdr(i);

            set_instr_name(i, &src_smp.sampleName);

            (*ins).numSamples = if src_smp.length > 0 { 1 } else { 0 };
            if (*ins).numSamples > 0 {
                set_auto_vibrato(ins, &src_smp);

                if !load_sample(f, addr_of_mut!((*ins).smp[0]), &src_smp) {
                    msg_box("Not enough memory!");
                    return false;
                }
            }
        }
    } else if old_format {
        // read instruments (old format version)

        // (a local in the C, uninitialized if the read comes up short)
        let mut it_ins = [0u8; IT_OLD_INS_HDR_SIZE];

        let num_ins = (ins_num as usize).min(MAX_INST);
        for i in 0..num_ins {
            seek(f, insOffs[i] as i64, SEEK_SET);
            if !read_exact(f, &mut it_ins) {
                c_ub();
            }

            if !allocateTmpInstr(1 + i as i32) {
                msg_box("Not enough memory!");
                return false;
            }

            let ins = instrTmp[1 + i];

            set_instr_name(i, &it_ins[INS_NAME..]);

            // 0..64 -> 0..4096
            (*ins).fadeout = (le16(&it_ins, 24) as u32).wrapping_mul(64) as u16;
            if (*ins).fadeout > 4095 {
                (*ins).fadeout = 4095;
            }

            let (num_samples, sample_list) = setup_instr_samples(ins, &it_ins);

            // load volume envelope
            let vol_env_flags = it_ins[17];
            if vol_env_flags & 1 != 0 {
                let vol_env_loop_begin = it_ins[18];
                let vol_env_loop_end = it_ins[19];
                let vol_env_sus_loop_begin = it_ins[20];
                let vol_env_sus_loop_end = it_ins[21];

                let vol_env_loop_on = vol_env_flags & 2 != 0;
                let vol_env_sus_on = vol_env_flags & 4 != 0;

                (*ins).volEnvFlags |= ENV_ENABLED;
                if vol_env_loop_on {
                    (*ins).volEnvFlags |= ENV_LOOP;
                }
                if vol_env_sus_on {
                    (*ins).volEnvFlags |= ENV_SUSTAIN;
                }

                (*ins).volEnvLoopStart = vol_env_loop_begin.min(11);
                (*ins).volEnvLoopEnd = vol_env_loop_end.min(11);
                (*ins).volEnvSustain = vol_env_sus_loop_end.min(11);

                // hack: if sus loop only, set as normal loop + set sustain point
                if !vol_env_loop_on && vol_env_sus_on {
                    (*ins).volEnvLoopStart = vol_env_sus_loop_begin.min(11);
                    (*ins).volEnvLoopEnd = vol_env_sus_loop_end.min(11);
                    (*ins).volEnvSustain = vol_env_sus_loop_end.min(11);
                    (*ins).volEnvFlags |= ENV_LOOP + ENV_SUSTAIN;
                }

                let mut j = 0;
                while j < 12 {
                    let point = le16(&it_ins, 504 + j * 2); // volEnvPoints[j]
                    if point >> 8 == 0xFF {
                        break; // end of volume envelope
                    }

                    (*ins).volEnvPoints[j][0] = (point & 0xFF) as i16;
                    (*ins).volEnvPoints[j][1] = (point >> 8) as i16;
                    j += 1;
                }
                (*ins).volEnvLength = j as u8;

                // increase loop end point tick by one to better match IT style env looping
                if (*ins).volEnvFlags & ENV_LOOP != 0 {
                    let pt = &mut (*ins).volEnvPoints[(*ins).volEnvLoopEnd as usize][0];
                    *pt = pt.wrapping_add(1);
                }
            }

            if !load_instr_samples(f, ins, num_samples, &sample_list) {
                return false;
            }
        }
    } else {
        // read instruments (later format version)

        // (a local in the C, uninitialized if the read comes up short)
        let mut it_ins = [0u8; IT_INS_HDR_SIZE];

        let num_ins = (ins_num as usize).min(MAX_INST);
        for i in 0..num_ins {
            seek(f, insOffs[i] as i64, SEEK_SET);
            if !read_exact(f, &mut it_ins) {
                c_ub();
            }

            if !allocateTmpInstr(1 + i as i32) {
                msg_box("Not enough memory!");
                return false;
            }

            let ins = instrTmp[1 + i];

            set_instr_name(i, &it_ins[INS_NAME..]);

            // 0..128 -> 0..4096
            (*ins).fadeout = (le16(&it_ins, 20) as u32).wrapping_mul(32) as u16;
            if (*ins).fadeout > 4095 {
                (*ins).fadeout = 4095;
            }

            let (num_samples, sample_list) = setup_instr_samples(ins, &it_ins);

            // load volume envelope
            let vol_env = &it_ins[304..304 + ENV_SIZE];
            let vol_env_enabled = vol_env[0] & 1 != 0;
            if vol_env_enabled && vol_env[1] > 0 {
                let vol_env_loop_on = vol_env[0] & 2 != 0;
                let vol_env_sus_on = vol_env[0] & 4 != 0;

                (*ins).volEnvFlags |= ENV_ENABLED;
                if vol_env_loop_on {
                    (*ins).volEnvFlags |= ENV_LOOP;
                }
                if vol_env_sus_on {
                    (*ins).volEnvFlags |= ENV_SUSTAIN;
                }

                (*ins).volEnvLength = vol_env[1].min(12);
                (*ins).volEnvLoopStart = vol_env[2].min(11);
                (*ins).volEnvLoopEnd = vol_env[3].min(11);
                (*ins).volEnvSustain = vol_env[5].min(11);

                // hack: if sus loop only, set as normal loop + set sustain point
                if !vol_env_loop_on && vol_env_sus_on {
                    (*ins).volEnvLoopStart = vol_env[4].min(11);
                    (*ins).volEnvLoopEnd = vol_env[5].min(11);
                    (*ins).volEnvSustain = vol_env[5].min(11);
                    (*ins).volEnvFlags |= ENV_LOOP + ENV_SUSTAIN;
                }

                for j in 0..(*ins).volEnvLength as usize {
                    (*ins).volEnvPoints[j][0] = env_node_tick(vol_env, j) as i16;
                    (*ins).volEnvPoints[j][1] = env_node_magnitude(vol_env, j) as i16;
                }

                // increase loop end point tick by one to better match IT style env looping
                if (*ins).volEnvFlags & ENV_LOOP != 0 {
                    let pt = &mut (*ins).volEnvPoints[(*ins).volEnvLoopEnd as usize][0];
                    *pt = pt.wrapping_add(1);
                }
            }

            // load pan envelope
            let pan_env = &it_ins[386..386 + ENV_SIZE];
            let pan_env_enabled = pan_env[0] & 1 != 0;
            if pan_env_enabled && pan_env[1] > 0 {
                let pan_env_loop_on = pan_env[0] & 2 != 0;
                let pan_env_sus_on = pan_env[0] & 4 != 0;

                (*ins).panEnvFlags |= ENV_ENABLED;
                if pan_env_loop_on {
                    (*ins).panEnvFlags |= ENV_LOOP;
                }
                if pan_env_sus_on {
                    (*ins).panEnvFlags |= ENV_SUSTAIN;
                }

                (*ins).panEnvLength = pan_env[1].min(12);
                (*ins).panEnvLoopStart = pan_env[2].min(11);
                (*ins).panEnvLoopEnd = pan_env[3].min(11);
                (*ins).panEnvSustain = pan_env[5].min(11);

                // hack: if sus loop only, set as normal loop + set sustain point
                if !pan_env_loop_on && pan_env_sus_on {
                    (*ins).panEnvLoopStart = pan_env[4].min(11);
                    (*ins).panEnvLoopEnd = pan_env[5].min(11);
                    (*ins).panEnvSustain = pan_env[5].min(11);
                    (*ins).panEnvFlags |= ENV_LOOP + ENV_SUSTAIN;
                }

                for j in 0..(*ins).panEnvLength as usize {
                    (*ins).panEnvPoints[j][0] = env_node_tick(pan_env, j) as i16;
                    (*ins).panEnvPoints[j][1] = env_node_magnitude(pan_env, j) as i16 + 32;
                }

                // increase loop end point tick by one to better match IT style env looping
                if (*ins).panEnvFlags & ENV_LOOP != 0 {
                    let loop_end = (*ins).panEnvLoopEnd as usize;
                    (*ins).panEnvPoints[loop_end][0] = (env_node_tick(pan_env, loop_end) as i32 + 1) as i16;
                }
            }

            if !load_instr_samples(f, ins, num_samples, &sample_list) {
                return false;
            }
        }
    }

    // patterns

    let mut num_channels: u32 = 0;
    for i in 0..(*song).pattNum.max(0) as usize {
        if patOffs[i] == 0 {
            continue;
        }

        seek(f, patOffs[i] as i64, SEEK_SET);

        // (uninitialized locals in the C if these reads come up short; 0 here = skip the pattern)
        let mut length: u16 = 0;
        let mut num_rows: u16 = 0;
        let ok1 = read_u16(f, &mut length);
        let ok2 = read_u16(f, &mut num_rows);
        if !ok1 || !ok2 {
            c_ub();
            if !ok1 {
                length = 0;
            }
            num_rows = 0;
        }
        seek(f, 4, SEEK_CUR);

        num_rows = num_rows.min(MAX_PATT_LEN as u16);
        if num_rows == 0 {
            continue;
        }

        if !allocateTmpPatt(i as i32, num_rows) {
            msg_box("Not enough memory!");
            return false;
        }
        let patt = patternTmp[i];

        let mut last_mask = [0u8; 64];
        let mut last_note = [Note { note: 0, instr: 0, vol: 0, efx: 0, efxData: 0 }; 64];

        fread(addr_of_mut!(tmpBuffer) as *mut c_void, 1, length as usize, f);
        let buf = &*addr_of!(tmpBuffer);
        let mut patt_pos: usize = 0;
        // (no bounds check in the C: corrupt data can read up to 4 bytes past tmpBuffer)
        let mut next = || {
            let b = match buf.get(patt_pos) {
                Some(&b) => b,
                None => {
                    c_ub();
                    0
                }
            };
            patt_pos += 1;
            b
        };

        let mut bytes_read: i32 = 0;
        let mut row: i32 = 0;
        while bytes_read < length as i32 && row < num_rows as i32 {
            let byte = next();
            bytes_read += 1;

            if byte == 0 {
                row += 1;
                continue;
            }

            let ch = (byte.wrapping_sub(1) & 63) as usize;
            if ch as u32 > num_channels {
                num_channels = ch as u32;
            }

            let mut empty_note = Note { note: 0, instr: 0, vol: 0, efx: 0, efxData: 0 };
            let p: &mut Note = if ch >= MAX_CHANNELS {
                &mut empty_note
            } else {
                &mut *patt.add(row as usize * MAX_CHANNELS + ch)
            };

            if byte & 128 != 0 {
                last_mask[ch] = next();
                bytes_read += 1;
            }

            if last_mask[ch] & 16 != 0 {
                p.note = last_note[ch].note;
            }

            if last_mask[ch] & 32 != 0 {
                p.instr = last_note[ch].instr;
            }

            if last_mask[ch] & 64 != 0 {
                p.vol = last_note[ch].vol;
            }

            if last_mask[ch] & 128 != 0 {
                p.efx = last_note[ch].efx;
                p.efxData = last_note[ch].efxData;
            }

            if last_mask[ch] & 1 != 0 {
                let mut note = next();
                bytes_read += 1;

                if note < 120 {
                    note += 1;
                    if note < 12 || note >= 96 + 12 {
                        note = 0;
                    } else {
                        note -= 12;
                    }
                } else if note != 254 {
                    note = NOTE_OFF;
                }

                if note > NOTE_OFF && note != 254 {
                    note = 0; // remove note
                }

                // 254 (note cut) is handled later!

                last_note[ch].note = note;
                p.note = note;
            }

            if last_mask[ch] & 2 != 0 {
                let mut ins = next();
                bytes_read += 1;

                if ins as usize > MAX_INST {
                    ins = 0;
                }

                last_note[ch].instr = ins;
                p.instr = ins;
            }

            if last_mask[ch] & 4 != 0 {
                let vol = next().wrapping_add(1);
                last_note[ch].vol = vol;
                p.vol = vol;
                bytes_read += 1;
            }

            if last_mask[ch] & 8 != 0 {
                let efx = next();
                last_note[ch].efx = efx;
                p.efx = efx;
                bytes_read += 1;

                let efx_data = next();
                last_note[ch].efxData = efx_data;
                p.efxData = efx_data;
                bytes_read += 1;
            }
        }
    }
    num_channels = num_channels.wrapping_add(1);

    (*song).numChannels = (num_channels.wrapping_add(1) & !1).min(MAX_CHANNELS as u32) as i32;

    // convert pattern data

    let mut st = ConvState {
        last_instr: [0; MAX_CHANNELS],
        last_g_instr: [0; MAX_CHANNELS],
        last_dxy: [0; MAX_CHANNELS],
        last_exy: [0; MAX_CHANNELS],
        last_fxy: [0; MAX_CHANNELS],
        last_jxy: [0; MAX_CHANNELS],
        last_kxy: [0; MAX_CHANNELS],
        last_lxy: [0; MAX_CHANNELS],
        last_oxx: [0; MAX_CHANNELS],
        old_effects,
        compat_gxx,
    };

    let song_channels = (*song).numChannels; // 1..32
    for i in 0..(*song).pattNum.max(0) as usize {
        let mut p = patternTmp[i];
        if p.is_null() {
            continue;
        }

        for _ in 0..patternNumRowsTmp[i] as i32 {
            for ch in 0..song_channels as usize {
                convert_note(&mut *p, ch, &mut st);
                p = p.add(1);
            }

            p = p.add(MAX_CHANNELS - song_channels as usize);
        }
    }

    // removing this message is considered a criminal act!!!
    msg_box("This format is very incompatible with FT2. Please don't use this program as a .IT player!");

    true
}

/// `env_t.nodePoints[j].tick`
#[inline]
fn env_node_tick(env: &[u8], j: usize) -> u16 {
    le16(env, 6 + j * 3 + 1)
}

/// `env_t.nodePoints[j].magnitude`
#[inline]
fn env_node_magnitude(env: &[u8], j: usize) -> i8 {
    env[6 + j * 3] as i8
}

/// Finds out what samples to load into this XM instrument header, sets up
/// auto-vibrato and the note-to-sample table (same for both instrument formats).
unsafe fn setup_instr_samples(ins: *mut Instr, it_ins: &[u8]) -> (i16, [u8; MAX_SMP_PER_INST]) {
    let note_table = |j: usize| le16(it_ins, INS_SMP_NOTE_TABLE + j * 2);

    // find out what samples to load into this XM instrument header

    let mut num_samples: i16 = 0;
    let mut sample_list = [0u8; MAX_SMP_PER_INST];
    let mut sample_added = [false; 256];

    for j in 0..96 {
        let sample = (note_table(12 + j) >> 8) as u8;
        if sample > 0 && !sample_added[sample as usize - 1] && (num_samples as usize) < MAX_SMP_PER_INST {
            sample_added[sample as usize - 1] = true;
            sample_list[num_samples as usize] = sample - 1;
            num_samples += 1;
        }
    }

    /* If instrument only has one sample, copy over the sample's
    ** auto-vibrato parameters to this instrument.
    */
    let mut single_sample = true;
    if num_samples > 1 {
        let first_sample = sample_list[0];
        for j in 1..num_samples as usize {
            if sample_list[j] != first_sample {
                single_sample = false;
                break;
            }
        }
    }

    if single_sample {
        set_auto_vibrato(ins, &smp_hdr(sample_list[0] as usize));
    }

    // create new note-to-sample table
    for j in 0..8 * 12 {
        let mut in_smp = (note_table(12 + j) >> 8) as u8;

        let mut out_smp: u8 = 0;
        if in_smp > 0 {
            in_smp -= 1;
            while (out_smp as i16) < num_samples {
                if in_smp == sample_list[out_smp as usize] {
                    break;
                }
                out_smp += 1;
            }

            if out_smp as i16 >= num_samples {
                out_smp = 0;
            }
        }

        (*ins).note2SampleLUT[j] = out_smp;
    }

    (num_samples, sample_list)
}

unsafe fn load_instr_samples(f: *mut File, ins: *mut Instr, num_samples: i16, sample_list: &[u8; MAX_SMP_PER_INST]) -> bool {
    (*ins).numSamples = num_samples;
    for j in 0..(num_samples.max(0) as usize).min(MAX_SMP_PER_INST) {
        if !load_sample(f, addr_of_mut!((*ins).smp[j]), &smp_hdr(sample_list[j] as usize)) {
            msg_box("Not enough memory!");
            return false;
        }
    }
    true
}

struct ConvState {
    last_instr: [u8; MAX_CHANNELS],
    last_g_instr: [u8; MAX_CHANNELS],
    last_dxy: [u8; MAX_CHANNELS],
    last_exy: [u8; MAX_CHANNELS],
    last_fxy: [u8; MAX_CHANNELS],
    last_jxy: [u8; MAX_CHANNELS],
    last_kxy: [u8; MAX_CHANNELS],
    last_lxy: [u8; MAX_CHANNELS],
    last_oxx: [u8; MAX_CHANNELS],
    old_effects: bool,
    compat_gxx: bool,
}

#[inline]
fn is_fine_slide(x: u8) -> bool {
    (x & 0x0F) == 0x0F || (x >> 4) == 0x0F
}

#[inline]
fn is_extra_fine_slide(x: u8) -> bool {
    (x & 0x0F) == 0x0E || (x >> 4) == 0x0E
}

const fn letter(c: u8) -> u8 {
    c - b'G'
}

/// Converts one IT pattern note (effect, volume column, note cut) to XM.
unsafe fn convert_note(p: &mut Note, ch: usize, st: &mut ConvState) {
    if p.instr > 0 {
        st.last_instr[ch] = p.instr;
    }

    // effect
    if p.efx != 0 {
        let it_efx = b'A'.wrapping_add(p.efx.wrapping_sub(1));
        match it_efx {
            b'A' => {
                // set speed
                if p.efxData == 0 {
                    // A00 is ignored in IT
                    p.efx = 0;
                    p.efxData = 0;
                } else {
                    p.efx = 0xF;
                    if p.efxData > 31 {
                        p.efxData = 31;
                    }
                }
            }

            b'B' => p.efx = 0xB, // position jump
            b'C' => p.efx = 0xD, // pattern break

            b'D' => {
                // volume slide
                if p.efxData == 0 {
                    if is_fine_slide(st.last_dxy[ch]) {
                        p.efxData = st.last_dxy[ch];
                    }
                } else {
                    st.last_dxy[ch] = p.efxData;
                }

                if (p.efxData & 0x0F) == 0x0F && (p.efxData >> 4) > 0 {
                    p.efx = 0xE;
                    p.efxData = 0xA0 + (p.efxData >> 4);
                } else if (p.efxData >> 4) == 0x0F && (p.efxData & 0x0F) > 0 {
                    p.efx = 0xE;
                    p.efxData = 0xB0 + (p.efxData & 0x0F);
                } else {
                    p.efx = 0xA;
                }
            }

            b'E' => {
                // portamento down
                if p.efxData == 0 {
                    if is_fine_slide(st.last_exy[ch]) || is_extra_fine_slide(st.last_exy[ch]) {
                        p.efxData = st.last_exy[ch];
                    }
                } else {
                    st.last_exy[ch] = p.efxData;
                }

                if p.efxData < 224 {
                    p.efx = 0x2;
                } else if (p.efxData >> 4) == 0x0E {
                    p.efx = 16 + letter(b'X');
                    p.efxData = 0x20 + (p.efxData & 0x0F);
                } else if (p.efxData >> 4) == 0x0F {
                    p.efx = 0xE;
                    p.efxData = 0x20 + (p.efxData & 0x0F);
                }
            }

            b'F' => {
                // portamento up
                if p.efxData == 0 {
                    if is_fine_slide(st.last_fxy[ch]) || is_extra_fine_slide(st.last_fxy[ch]) {
                        p.efxData = st.last_fxy[ch];
                    }
                } else {
                    st.last_fxy[ch] = p.efxData;
                }

                if p.efxData < 224 {
                    p.efx = 0x1;
                } else if (p.efxData >> 4) == 0x0E {
                    p.efx = 16 + letter(b'X');
                    p.efxData = 0x10 + (p.efxData & 0x0F);
                } else if (p.efxData >> 4) == 0x0F {
                    p.efx = 0xE;
                    p.efxData = 0x10 + (p.efxData & 0x0F);
                }
            }

            b'G' => {
                // tone portamento
                p.efx = 3;

                // remove illegal slides (this is not quite right, but good enough)
                if !st.compat_gxx && p.instr != 0 && p.instr != st.last_g_instr[ch] {
                    p.efx = 0;
                    p.efxData = 0;
                }
            }

            b'H' => {
                // vibrato
                p.efx = 4;
                if !st.old_effects && p.efxData > 0 {
                    p.efxData = (p.efxData & 0xF0) | ((p.efxData & 0x0F) >> 1);
                }
            }

            b'I' => {
                // tremor
                p.efx = 16 + letter(b'T');

                let mut on_time = (p.efxData >> 4) as i8;
                if on_time > 0 {
                    // closer to IT2 (but still off)
                    on_time -= 1;
                }

                let mut off_time = (p.efxData & 0x0F) as i8;
                if off_time > 0 {
                    // ---
                    off_time -= 1;
                }

                p.efxData = ((on_time as u8) << 4) | off_time as u8;
            }

            b'J' => {
                // arpeggio
                p.efx = 0;

                if p.efxData != 0 {
                    // swap order (FT2 = reversed)
                    st.last_jxy[ch] = p.efxData.rotate_left(4);
                    p.efxData = st.last_jxy[ch];
                } else {
                    p.efxData = st.last_jxy[ch];
                }
            }

            b'K' => {
                // volume slide + vibrato
                if p.efxData == 0 {
                    if is_fine_slide(st.last_kxy[ch]) {
                        p.efxData = st.last_kxy[ch];
                    }
                } else {
                    st.last_kxy[ch] = p.efxData;
                }

                if (p.efxData & 0x0F) == 0x0F && (p.efxData >> 4) > 0 {
                    if p.vol == 0 {
                        p.vol = 1 + 203; // IT2 vibrato of param 0 (to be converted)
                    }

                    p.efx = 0xE;
                    p.efxData = 0xA0 + (p.efxData >> 4);
                } else if (p.efxData >> 4) == 0x0F && (p.efxData & 0x0F) > 0 {
                    if p.vol == 0 {
                        p.vol = 1 + 203; // IT2 vibrato of param 0 (to be converted)
                    }

                    p.efx = 0xE;
                    p.efxData = 0xB0 + (p.efxData & 0x0F);
                } else {
                    p.efx = 0x6;
                }
            }

            b'L' => {
                // volume slide + tone portamento
                if p.efxData == 0 {
                    if is_fine_slide(st.last_lxy[ch]) {
                        p.efxData = st.last_lxy[ch];
                    }
                } else {
                    st.last_lxy[ch] = p.efxData;
                }

                if (p.efxData & 0x0F) == 0x0F && (p.efxData >> 4) > 0 {
                    if p.vol == 0 {
                        p.vol = 1 + 193; // IT2 tone portamento of param 0 (to be converted)
                    }

                    p.efx = 0xE;
                    p.efxData = 0xA0 + (p.efxData >> 4);
                } else if (p.efxData >> 4) == 0x0F && (p.efxData & 0x0F) > 0 {
                    if p.vol == 0 {
                        p.vol = 1 + 193; // IT2 tone portamento of param 0 (to be converted)
                    }

                    p.efx = 0xE;
                    p.efxData = 0xB0 + (p.efxData & 0x0F);
                } else {
                    p.efx = 0x5;
                }
            }

            b'O' => {
                // set sample offset
                p.efx = 0x9;

                if p.efxData > 0 {
                    st.last_oxx[ch] = p.efxData;
                }

                // handle cases where the sample offset is after the end of the sample
                if st.last_instr[ch] > 0 && st.last_oxx[ch] > 0 && p.note > 0 && p.note <= 96 {
                    let ins = instrTmp[st.last_instr[ch] as usize];
                    if !ins.is_null() {
                        let sample = (*ins).note2SampleLUT[p.note as usize - 1];
                        if (sample as usize) < MAX_SMP_PER_INST {
                            let s = &(*ins).smp[sample as usize];
                            if s.length > 0 {
                                let loop_enabled = get_loop_type(s.flags) != LOOP_DISABLED;
                                let sample_end = if loop_enabled {
                                    s.loopStart.wrapping_add(s.loopLength) as u32
                                } else {
                                    s.length as u32
                                };

                                if st.last_oxx[ch] as u64 * 256 >= sample_end as u64 {
                                    if st.old_effects {
                                        if loop_enabled {
                                            p.efxData = (sample_end >> 8) as u8;
                                        }
                                    } else {
                                        p.efx = 0;
                                        p.efxData = 0;
                                    }
                                }
                            }
                        }
                    }
                }
            }

            b'P' => {
                // panning slide
                p.efx = 16 + letter(b'P');

                if (p.efxData >> 4) == 0 {
                    let mut param = ((((p.efxData & 0x0F) as i32 * 255) + 32) / 64) as u8;
                    if param > 15 {
                        param = 15;
                    }

                    p.efxData = param << 4;
                } else if (p.efxData & 0x0F) == 0 {
                    let mut param = ((((p.efxData >> 4) as i32 * 255) + 32) / 64) as u8;
                    if param > 15 {
                        param = 15;
                    }

                    p.efxData = param;
                }
            }

            b'Q' => {
                // note retrigger
                p.efx = 16 + letter(b'R');

                if (p.efxData & 0xF0) == 0x00 {
                    p.efxData |= 0x80;
                }
            }

            b'R' => {
                // tremolo
                p.efx = 7;
                p.efxData = (p.efxData & 0xF0) | ((p.efxData & 0x0F) >> 1);
            }

            b'S' => {
                // special effects
                match p.efxData >> 4 {
                    0x1 => p.efx = 0xE3, // set glissando control

                    0x3 => {
                        // set vibrato waveform
                        if (p.efxData & 0x0F) > 2 {
                            p.efx = 0;
                            p.efxData = 0;
                        } else {
                            p.efx = 0xE4;
                        }
                    }

                    0x4 => {
                        // set tremolo waveform
                        if (p.efxData & 0x0F) > 2 {
                            p.efx = 0;
                            p.efxData = 0;
                        } else {
                            p.efx = 0xE7;
                        }
                    }

                    0x8 => {
                        p.efx = 0x08;
                        p.efxData = (p.efxData << 4) | (p.efxData & 0x0F);
                    }

                    0xB => p.efx = 0xE6, // pattern loop
                    0xC => p.efx = 0xEC, // note cut
                    0xD => p.efx = 0xED, // note delay
                    0xE => p.efx = 0xEE, // pattern delay

                    _ => {
                        p.efx = 0;
                        p.efxData = 0;
                    }
                }
            }

            b'T' => {
                // set tempo (BPM)
                p.efx = 0xF;
                if p.efxData < 32 {
                    p.efx = 0; // tempo slide is not supported
                    p.efxData = 0;
                }
            }

            b'V' => {
                // set global volume
                p.efx = 16 + letter(b'G');
                p.efxData >>= 1; // IT2 g.vol. ranges 0..128, FT2 g.vol. ranges 0..64

                if p.efxData > 64 {
                    p.efxData = 64;
                }
            }

            b'W' => {
                // global volume slide
                p.efx = 16 + letter(b'H');

                // IT2 g.vol. ranges 0..128, FT2 g.vol. ranges 0..64
                if p.efxData >> 4 == 0 {
                    let param = p.efxData & 0x0F;
                    if param > 1 {
                        p.efxData = param >> 1;
                    }
                } else if (p.efxData & 0x0F) == 0 {
                    let param = p.efxData >> 4;
                    if param > 1 {
                        p.efxData = (param >> 1) << 4;
                    }
                }
            }

            b'X' => p.efx = 8, // set 8-bit panning

            _ => {
                p.efx = 0;
                p.efxData = 0;
            }
        }
    } else {
        p.efxData = 0;
    }

    if p.instr != 0 && p.efx != 0x3 {
        st.last_g_instr[ch] = p.instr;
    }

    // volume column
    if p.vol > 0 {
        p.vol -= 1;
        if p.vol <= 64 {
            // set volume
            p.vol += 0x10;
        } else if p.vol <= 74 {
            // fine volume slide up
            p.vol = 0x90 + (p.vol - 65);
        } else if p.vol <= 84 {
            // fine volume slide down
            p.vol = 0x80 + (p.vol - 75);
        } else if p.vol <= 94 {
            // volume slide up
            p.vol = 0x70 + (p.vol - 85);
        } else if p.vol <= 104 {
            // volume slide down
            p.vol = 0x60 + (p.vol - 95);
        } else if p.vol <= 114 {
            // pitch slide down
            let param = p.vol - 105;
            p.vol = 0;

            if p.efx == 0 && p.efxData == 0 {
                p.efx = 2;
                p.efxData = param * 4;
            }
        } else if p.vol <= 124 {
            // pitch slide up
            let param = p.vol - 115;
            p.vol = 0;

            if p.efx == 0 && p.efxData == 0 {
                p.efx = 1;
                p.efxData = param * 4;
            }
        } else if p.vol <= 192 {
            // set panning
            p.vol = (0xC0 + (((p.vol as i32 - 128) * 15) / 64)) as u8;
        } else if p.vol >= 193 && p.vol <= 202 {
            // portamento
            let param = p.vol - 193;

            if p.efx == 0 && p.efxData == 0 {
                p.vol = 0;

                p.efx = 3;
                p.efxData = if param == 0 { 0 } else { volPortaConv[param as usize - 1] };
            } else {
                p.vol = 0xF0 + param;
            }
        } else if p.vol <= 212 {
            // vibrato
            p.vol = 0xB0 + (p.vol - 203);
        }
    }

    // note
    if p.note == 254 {
        // note cut
        p.note = 0;
        if p.efx == 0 && p.efxData == 0 {
            // EC0 (instant note cut)
            p.efx = 0xE;
            p.efxData = 0xC0;
        } else if p.vol == 0 {
            // volume command vol 0
            p.vol = 0x10;
        }
    }
}

/// Reads `N` bytes of tmpBuffer at `pos` (the C did unaligned word reads with
/// no bounds check; corrupt data can make it run past the end of tmpBuffer).
#[inline]
fn read_buf<const N: usize>(buf: &[u8; TMP_BUFFER_SIZE], pos: usize) -> [u8; N] {
    let mut b = [0u8; N];
    if pos.checked_add(N).is_some_and(|end| end <= TMP_BUFFER_SIZE) {
        b.copy_from_slice(&buf[pos..pos + N]);
    } else {
        c_ub();
        for (k, v) in b.iter_mut().enumerate() {
            *v = buf.get(pos.wrapping_add(k)).copied().unwrap_or(0);
        }
    }
    b
}

unsafe fn decompress_16bit_data(mut dst: *mut i16, src: &[u8; TMP_BUFFER_SIZE], mut block_length: u32) {
    let mut byte8: u8;
    let mut bytes16: u16;
    let mut bytes32: u32;

    let mut src_pos: usize = 0;
    let mut last_val: u16 = 0;
    let mut bit_depth: u8 = 17;
    let mut bit_depth_inv: u8 = 0;
    let mut bits_read: u8 = 0;

    let mut out = |v: u16| {
        dst.write_unaligned(v as i16);
        dst = dst.add(1);
    };

    block_length >>= 1;
    while block_length != 0 {
        bytes32 = u32::from_le_bytes(read_buf::<4>(src, src_pos)) >> bits_read;

        bits_read = bits_read.wrapping_add(bit_depth);
        src_pos += (bits_read >> 3) as usize;
        bits_read &= 7;

        if bit_depth <= 6 {
            bytes32 <<= bit_depth_inv & 0x1F;

            bytes16 = bytes32 as u16;
            if bytes16 != 0x8000 {
                last_val = last_val.wrapping_add(((bytes16 as i16 as i32) >> (bit_depth_inv & 0x1F)) as u16); // arithmetic shift
                out(last_val);
                block_length -= 1;
            } else {
                byte8 = ((bytes32 >> 16) & 0xF) as u8 + 1;
                if byte8 >= bit_depth {
                    byte8 += 1;
                }
                bit_depth = byte8;

                bit_depth_inv = 16;
                if bit_depth_inv < bit_depth {
                    bit_depth_inv += 1;
                }
                bit_depth_inv = bit_depth_inv.wrapping_sub(bit_depth);

                bits_read += 4;
            }

            continue;
        }

        bytes16 = bytes32 as u16;

        if bit_depth <= 16 {
            let mut tmp16: u16 = (0xFFFFu32 >> (bit_depth_inv & 0x1F)) as u16;
            bytes16 &= tmp16;
            tmp16 = (tmp16 >> 1).wrapping_sub(8);

            if bytes16 as i32 > tmp16 as i32 + 16 || bytes16 <= tmp16 {
                bytes16 = ((bytes16 as u32) << (bit_depth_inv & 0x1F)) as u16;
                bytes16 = ((bytes16 as i16 as i32) >> (bit_depth_inv & 0x1F)) as u16; // arithmetic shift
                last_val = last_val.wrapping_add(bytes16);
                out(last_val);
                block_length -= 1;
                continue;
            }

            byte8 = bytes16.wrapping_sub(tmp16) as u8;
            if byte8 >= bit_depth {
                byte8 = byte8.wrapping_add(1);
            }
            bit_depth = byte8;

            bit_depth_inv = 16;
            if bit_depth_inv < bit_depth {
                bit_depth_inv += 1;
            }
            bit_depth_inv = bit_depth_inv.wrapping_sub(bit_depth);
            continue;
        }

        if bytes32 & 0x10000 != 0 {
            bit_depth = bytes16.wrapping_add(1) as u8;
            bit_depth_inv = 16u8.wrapping_sub(bit_depth);
        } else {
            last_val = last_val.wrapping_add(bytes16);
            out(last_val);
            block_length -= 1;
        }
    }
}

unsafe fn decompress_8bit_data(mut dst: *mut i8, src: &[u8; TMP_BUFFER_SIZE], mut block_length: u32) {
    let mut byte8: u8;
    let mut bytes16: u16;

    let mut src_pos: usize = 0;
    let mut last_val: u8 = 0;
    let mut bit_depth: u8 = 9;
    let mut bit_depth_inv: u8 = 0;
    let mut bits_read: u8 = 0;

    let mut out = |v: u8| {
        *dst = v as i8;
        dst = dst.add(1);
    };

    while block_length != 0 {
        bytes16 = u16::from_le_bytes(read_buf::<2>(src, src_pos)) >> bits_read;

        bits_read = bits_read.wrapping_add(bit_depth);
        src_pos += (bits_read >> 3) as usize;
        bits_read &= 7;

        byte8 = bytes16 as u8;

        if bit_depth <= 6 {
            bytes16 = ((bytes16 as u32) << (bit_depth_inv & 0x1F)) as u16;
            byte8 = bytes16 as u8;

            if byte8 != 0x80 {
                last_val = last_val.wrapping_add(((byte8 as i8 as i32) >> (bit_depth_inv & 0x1F)) as u8); // arithmetic shift
                out(last_val);
                block_length -= 1;
                continue;
            }

            byte8 = ((bytes16 >> 8) & 7) as u8;
            bits_read += 3;
            src_pos += (bits_read >> 3) as usize;
            bits_read &= 7;
        } else if bit_depth == 8 {
            if !(0x7C..=0x83).contains(&byte8) {
                last_val = last_val.wrapping_add(byte8);
                out(last_val);
                block_length -= 1;
                continue;
            }
            byte8 -= 0x7C;
        } else if bit_depth < 8 {
            byte8 = byte8.wrapping_shl(1);
            if !(0x78..=0x86).contains(&byte8) {
                last_val = last_val.wrapping_add(((byte8 as i8 as i32) >> (bit_depth_inv & 0x1F)) as u8); // arithmetic shift
                out(last_val);
                block_length -= 1;
                continue;
            }
            byte8 = (byte8 >> 1) - 0x3C;
        } else {
            bytes16 &= 0x1FF;
            if (bytes16 & 0x100) == 0 {
                last_val = last_val.wrapping_add(byte8);
                out(last_val);
                block_length -= 1;
                continue;
            }
        }

        byte8 = byte8.wrapping_add(1);
        if byte8 >= bit_depth {
            byte8 = byte8.wrapping_add(1);
        }
        bit_depth = byte8;

        bit_depth_inv = 8;
        if bit_depth_inv < bit_depth {
            bit_depth_inv += 1;
        }
        bit_depth_inv = bit_depth_inv.wrapping_sub(bit_depth);
    }
}

unsafe fn load_compressed_16bit_sample(f: *mut File, s: *mut Sample, delta_encoded: bool) -> bool {
    let mut dst_ptr = (*s).dataPtr;

    let mut i = (*s).length.wrapping_mul(2) as u32;
    while i > 0 {
        let bytes_to_unpack = i.min(32768);

        // (uninitialized in the C on a short read; harmless: the file is at EOF then, so nothing more is read)
        let mut packed_len: u16 = 0;
        read_u16(f, &mut packed_len);
        fread(addr_of_mut!(tmpBuffer) as *mut c_void, 1, packed_len as usize, f);

        decompress_16bit_data(dst_ptr as *mut i16, &*addr_of!(tmpBuffer), bytes_to_unpack);

        if delta_encoded {
            // convert from delta values to PCM
            let ptr16 = dst_ptr as *mut i16;
            let mut last_smp16: i16 = 0; // yes, reset this every block!

            let length = bytes_to_unpack >> 1;
            for j in 0..length as usize {
                last_smp16 = last_smp16.wrapping_add(ptr16.add(j).read_unaligned());
                ptr16.add(j).write_unaligned(last_smp16);
            }
        }

        dst_ptr = dst_ptr.add(bytes_to_unpack as usize);
        i -= bytes_to_unpack;
    }

    true
}

unsafe fn load_compressed_8bit_sample(f: *mut File, s: *mut Sample, delta_encoded: bool) -> bool {
    let mut dst_ptr = (*s).dataPtr;

    let mut i = (*s).length as u32;
    while i > 0 {
        let bytes_to_unpack = i.min(32768);

        // (uninitialized in the C on a short read; harmless: the file is at EOF then, so nothing more is read)
        let mut packed_len: u16 = 0;
        read_u16(f, &mut packed_len);
        fread(addr_of_mut!(tmpBuffer) as *mut c_void, 1, packed_len as usize, f);

        decompress_8bit_data(dst_ptr, &*addr_of!(tmpBuffer), bytes_to_unpack);

        if delta_encoded {
            // convert from delta values to PCM
            let mut last_smp8: i8 = 0; // yes, reset this every block!
            for j in 0..bytes_to_unpack as usize {
                last_smp8 = last_smp8.wrapping_add(*dst_ptr.add(j));
                *dst_ptr.add(j) = last_smp8;
            }
        }

        dst_ptr = dst_ptr.add(bytes_to_unpack as usize);
        i -= bytes_to_unpack;
    }

    true
}

unsafe fn set_auto_vibrato(ins: *mut Instr, is: &ItSmpHdr) {
    (*ins).autoVibType = is.autoVibratoWaveform;
    if (*ins).autoVibType > 3 || is.autoVibratoRate == 0 {
        // turn off auto-vibrato
        (*ins).autoVibDepth = 0;
        (*ins).autoVibRate = 0;
        (*ins).autoVibSweep = 0;
        (*ins).autoVibType = 0;
        return;
    }

    (*ins).autoVibRate = is.autoVibratoSpeed;
    if (*ins).autoVibRate > 63 {
        (*ins).autoVibRate = 63;
    }

    let mut auto_vib_sweep = ((is.autoVibratoDepth as i32 * 256) + 128) / is.autoVibratoRate as i32;
    if auto_vib_sweep > 255 {
        auto_vib_sweep = 255;
    }
    (*ins).autoVibSweep = auto_vib_sweep as u8;

    (*ins).autoVibDepth = is.autoVibratoDepth;
    if (*ins).autoVibDepth > 15 {
        (*ins).autoVibDepth = 15;
    }
}

unsafe fn load_sample(f: *mut File, s: *mut Sample, is: &ItSmpHdr) -> bool {
    let sample_is_16bit = is.flags & 2 != 0;
    let compressed = is.flags & 8 != 0;
    let has_loop = is.flags & 16 != 0;
    let pingpong_loop = is.flags & 64 != 0;
    let signed_samples = is.cvt & 1 != 0;
    let delta_encoded = is.cvt & 4 != 0;

    if sample_is_16bit {
        (*s).flags |= SAMPLE_16BIT;
    }

    if has_loop {
        (*s).flags |= if pingpong_loop { LOOP_PINGPONG } else { LOOP_FORWARD };
    }

    (*s).length = is.length as i32;
    (*s).loopStart = is.loopBegin as i32;
    (*s).loopLength = is.loopEnd.wrapping_sub(is.loopBegin) as i32;
    (*s).volume = is.vol;

    (*s).panning = 128;
    if is.defPan & 128 != 0 {
        // use panning?
        let mut pan = (is.defPan & 127) as i32 * 4; // 0..64 -> 0..256
        if pan > 255 {
            pan = 255;
        }

        (*s).panning = pan as u8;
    }

    copy_name(&mut (*s).name, &is.sampleName, 22);
    (*s).name[22] = 0;

    setSampleC4Hz(s, is.c5Speed as f64);

    if (*s).length <= 0 || is.offsetInFile == 0 {
        return true; // empty sample, skip data loading
    }

    if test_sample_too_long((*s).length) {
        return false;
    }

    if !allocateSmpData(s, (*s).length, sample_is_16bit) {
        return false;
    }

    // begin sample loading

    seek(f, is.offsetInFile as i64, SEEK_SET);

    if compressed {
        if sample_is_16bit {
            load_compressed_16bit_sample(f, s, delta_encoded);
        } else {
            load_compressed_8bit_sample(f, s, delta_encoded);
        }
    } else {
        let elem = if sample_is_16bit { 2 } else { 1 };
        let read = fread((*s).dataPtr as *mut c_void, elem, (*s).length as usize, f);
        if read != (*s).length as usize {
            note_short_sample_read();
        }

        if !signed_samples {
            if sample_is_16bit {
                let ptr16 = (*s).dataPtr as *mut i16;
                for i in 0..(*s).length as usize {
                    ptr16.add(i).write_unaligned(ptr16.add(i).read_unaligned() ^ i16::MIN);
                }
            } else {
                let ptr8 = (*s).dataPtr;
                for i in 0..(*s).length as usize {
                    *ptr8.add(i) ^= i8::MIN;
                }
            }
        }
    }

    true
}

#[cfg(all(test, ft2_ref_loaders))]
#[path = "it_ref_tests.rs"]
mod ref_tests;
