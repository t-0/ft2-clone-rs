//! Differential test: the Rust savers against the original C savers.
//! Only built when FT2_REF_DIR holds the pre-port saver sources (see
//! `build_c_reference` in build.rs and PORTING.md).
//!
//! Modules from FT2_TEST_MODULE_DIR are loaded like the app does (including
//! the sample fix-up for interpolation, which the savers must undo), then
//! saved by both the C and the Rust savers: XM, MOD, and RAW/IFF/WAV for
//! every sample (whole and as random ranges). The files, the messages shown
//! and the sample data left in memory must be identical.

#![allow(static_mut_refs, non_upper_case_globals)]

use std::ffi::{c_char, CStr, CString};
use std::path::{Path, PathBuf};

use super::common::OK_BOX;
use crate::ft2_audio::audio;
use crate::ft2_replayer::*;
use crate::ft2_structs::{editor, Unichar};
use crate::loaders::common::{
    freeSmpData, instrTmp, loaderMsgBox, loaderSysReq, patternNumRowsTmp, patternTmp, songTmp,
    tmpLinearPeriodsFlag, File, SEEK_END,
};
use crate::loaders::detect::*;
use crate::savers::module::saveXM;

extern "C" {
    fn fopen(path: *const c_char, mode: *const c_char) -> *mut File;
    fn fclose(f: *mut File) -> i32;
    fn fseek(f: *mut File, off: std::ffi::c_long, whence: i32) -> i32;
    fn ftell(f: *mut File) -> std::ffi::c_long;
    fn rewind(f: *mut File);
    fn free(p: *mut std::ffi::c_void);

    fn ft2_testLoaderMsgText(text: *const c_char);
    fn ft2_testLoaderSysReq(t: i16, h: *const c_char, x: *const c_char, cb: Option<extern "C" fn()>) -> i16;
    fn ft2_testTakeMsgLog() -> *const c_char;

    fn loadXM(f: *mut File, filesize: u32) -> bool;
    fn loadS3M(f: *mut File, filesize: u32) -> bool;
    fn loadMOD(f: *mut File, filesize: u32) -> bool;
    fn loadSTM(f: *mut File, filesize: u32) -> bool;
    fn sanitizeInstrument(ins: *mut Instr);
    fn sanitizeSample(s: *mut Sample);
    fn fixSample(s: *mut Sample);

    static mut smpEd_Rx1: i32;
    static mut smpEd_Rx2: i32;

    fn ref_saveXM(filenameU: *mut Unichar) -> bool;
    fn ref_saveMODHook(filenameU: *mut Unichar) -> bool;
    fn ref_saveSampleNowHook(filenameU: *mut Unichar, ranged: bool) -> bool;
}

/// xorshift64*, deterministic
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

unsafe fn take_log() -> String {
    CStr::from_ptr(ft2_testTakeMsgLog()).to_string_lossy().into_owned()
}

/// Load a module into the song (like loadMusicUnthreaded + setupLoadedModule, minus the GUI).
unsafe fn load_module(path: &Path) -> bool {
    let Some(cpath) = path.to_str().and_then(|p| CString::new(p).ok()) else { return false };
    let f = fopen(cpath.as_ptr(), c"rb".as_ptr());
    if f.is_null() {
        return false;
    }
    fseek(f, 0, SEEK_END);
    let size = ftell(f) as u32;
    rewind(f);

    let loader: Option<unsafe extern "C" fn(*mut File, u32) -> bool> = match ft2rs_detectModule(f) {
        FORMAT_XM => Some(loadXM),
        FORMAT_S3M => Some(loadS3M),
        FORMAT_MOD => Some(loadMOD),
        FORMAT_STM => Some(loadSTM),
        _ => None,
    };

    songTmp = std::mem::zeroed();
    instrTmp = [std::ptr::null_mut(); 257];
    patternTmp = [std::ptr::null_mut(); MAX_PATTERNS];
    patternNumRowsTmp = [64; MAX_PATTERNS];
    tmpLinearPeriodsFlag = true;

    let ok = loader.is_some_and(|l| l(f, size));
    fclose(f);
    take_log();
    if !ok {
        for p in instrTmp.iter_mut().chain(std::iter::empty()) {
            if !p.is_null() {
                for s in (**p).smp.iter_mut() {
                    freeSmpData(s);
                }
                free(*p as *mut _);
                *p = std::ptr::null_mut();
            }
        }
        for p in patternTmp.iter_mut() {
            if !p.is_null() {
                free(*p as *mut _);
                *p = std::ptr::null_mut();
            }
        }
        return false;
    }

    for i in 0..MAX_PATTERNS {
        pattern[i] = patternTmp[i];
        patternNumRows[i] = patternNumRowsTmp[i].clamp(1, MAX_PATT_LEN as i16);
    }
    song = songTmp;
    fixSongName();
    for i in 1..=MAX_INST {
        instr[i] = instrTmp[i];
        fixInstrAndSampleNames(i as i16);
        if !instr[i].is_null() {
            sanitizeInstrument(instr[i]);
            for s in (*instr[i]).smp.iter_mut() {
                sanitizeSample(s);
                if !s.dataPtr.is_null() {
                    fixSample(s); // prepare sample for branchless interpolation (the savers undo this)
                }
            }
        }
    }
    song.numChannels = (song.numChannels + (song.numChannels & 1)).clamp(2, MAX_CHANNELS as i32);
    song.songLength = song.songLength.clamp(1, MAX_ORDERS as u16);
    song.BPM = song.BPM.clamp(MIN_BPM as u16, MAX_BPM as u16);
    song.speed = song.speed.clamp(1, 31);
    audio.linearPeriodsFlag = tmpLinearPeriodsFlag;
    true
}

unsafe fn free_song() {
    for i in 1..=MAX_INST {
        if !instr[i].is_null() {
            for s in (*instr[i]).smp.iter_mut() {
                freeSmpData(s);
            }
            free(instr[i] as *mut _);
            instr[i] = std::ptr::null_mut();
        }
    }
    for p in pattern.iter_mut() {
        if !p.is_null() {
            free(*p as *mut _);
            *p = std::ptr::null_mut();
        }
    }
}

/// All sample data (with the fix-up applied), to check the savers restore it.
unsafe fn sample_snapshot() -> Vec<u8> {
    let mut out = Vec::new();
    for i in 1..=MAX_INST {
        if instr[i].is_null() {
            continue;
        }
        for s in (*instr[i]).smp.iter() {
            if !s.dataPtr.is_null() {
                let n = if s.flags & SAMPLE_16BIT != 0 { s.length as usize * 2 } else { s.length as usize };
                out.extend_from_slice(std::slice::from_raw_parts(s.dataPtr as *const u8, n));
            }
        }
    }
    out
}

fn cpath(p: &Path) -> CString {
    CString::new(p.to_str().unwrap()).unwrap()
}

/// Save with both sides; files, messages and return values must match.
unsafe fn compare_save(
    tag: &str,
    dir: &Path,
    ext: &str,
    rust: impl FnOnce(*mut Unichar) -> bool,
    c: impl FnOnce(*mut Unichar) -> bool,
    check_files: impl FnOnce(&[u8], &[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let (pa, pb) = (dir.join(format!("rust.{ext}")), dir.join(format!("c.{ext}")));
    let _ = std::fs::remove_file(&pa);
    let _ = std::fs::remove_file(&pb);
    let (ca, cb) = (cpath(&pa), cpath(&pb));

    take_log();
    let before = sample_snapshot();
    let ok_a = rust(ca.as_ptr() as *mut Unichar);
    let log_a = take_log();
    let after_a = sample_snapshot();
    let ok_b = c(cb.as_ptr() as *mut Unichar);
    let log_b = take_log();
    let after_b = sample_snapshot();

    if ok_a != ok_b {
        return Err(format!("{tag}: returned {ok_a} vs C {ok_b}"));
    }
    if log_a != log_b {
        return Err(format!("{tag}: messages differ:\n  rust: {log_a:?}\n  C:    {log_b:?}"));
    }
    if after_a != before || after_b != before {
        return Err(format!("{tag}: sample data in memory changed by saving (rust: {}, C: {})", after_a != before, after_b != before));
    }
    let (fa, fb) = (std::fs::read(&pa).ok(), std::fs::read(&pb).ok());
    match (fa, fb) {
        (Some(a), Some(b)) => check_files(&a, &b).map_err(|e| format!("{tag}: {e}")),
        (a, b) if a.is_some() != b.is_some() => Err(format!("{tag}: file written: rust {} vs C {}", a.is_some(), b.is_some())),
        _ => Ok(()),
    }
}

fn same_files(a: &[u8], b: &[u8]) -> Result<(), String> {
    if a == b {
        return Ok(());
    }
    let o = (0..a.len().min(b.len())).find(|&i| a[i] != b[i]).unwrap_or(a.len().min(b.len()));
    Err(format!("files differ at byte {o} (sizes {} vs C {})", a.len(), b.len()))
}

/// WAV: identical to the C's file except the LIST chunk size, which the C got
/// wrong (fixed in Rust); that one must match the chunk's real length.
fn wav_files(a: &[u8], b: &[u8]) -> Result<(), String> {
    if a.len() != b.len() {
        return Err(format!("sizes {} vs C {}", a.len(), b.len()));
    }
    let Some(list) = (0..a.len().saturating_sub(4)).rev().find(|&i| &a[i..i + 4] == b"LIST") else {
        return same_files(a, b);
    };
    let size = u32::from_le_bytes(a[list + 4..list + 8].try_into().unwrap()) as usize;
    if size != a.len() - (list + 8) {
        return Err(format!("LIST size {size}, but the chunk holds {} bytes", a.len() - (list + 8)));
    }
    let (mut a2, mut b2) = (a.to_vec(), b.to_vec());
    a2[list + 4..list + 8].fill(0);
    b2[list + 4..list + 8].fill(0);
    same_files(&a2, &b2)
}

/// The original (un-fixed-up) bytes of the current sample or its marked range.
unsafe fn original_sample_bytes(ranged: bool) -> Vec<u8> {
    extern "C" {
        fn unfixSample(s: *mut Sample);
    }
    let s = std::ptr::addr_of_mut!((*instr[editor.curInstr as usize]).smp[editor.curSmp as usize]);
    let bps = if (*s).flags & SAMPLE_16BIT != 0 { 2 } else { 1 };
    let (start, len) = if ranged { (smpEd_Rx1 as usize, (smpEd_Rx2 - smpEd_Rx1) as usize) } else { (0, (*s).length as usize) };
    unfixSample(s);
    let out = std::slice::from_raw_parts(((*s).dataPtr as *const u8).add(start * bps), len * bps).to_vec();
    fixSample(s);
    out
}

#[test]
fn savers_match_c() {
    let Ok(dir) = std::env::var("FT2_TEST_MODULE_DIR") else {
        println!("FT2_TEST_MODULE_DIR not set, skipping");
        return;
    };
    let _g = crate::test_support::lock_globals();
    let limit: usize = std::env::var("FT2_TEST_SAVER_LIMIT").ok().and_then(|v| v.parse().ok()).unwrap_or(150);

    let mut files: Vec<PathBuf> = Vec::new();
    let mut dirs = vec![PathBuf::from(dir)];
    while let Some(d) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if ["xm", "mod", "s3m", "stm"].contains(&p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str()) {
                files.push(p);
            }
        }
    }
    files.sort();

    let tmp = std::env::temp_dir().join(format!("ft2_saver_test_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();

    let mut rng = Rng(0x5A7E5);
    let (mut modules, mut xm, mut md, mut smp) = (0, 0, 0, 0);
    let mut failures = Vec::new();

    unsafe {
        loaderMsgBox = Some(ft2_testLoaderMsgText);
        loaderSysReq = Some(ft2_testLoaderSysReq);
        OK_BOX = ft2_testLoaderSysReq;
        calcMiscReplayerVars();
        calcReplayerVars(FT2_REF_AUDIO_RATE, 48000);

        let mut stack_name = vec![0u8; 4096];
        editor.tmpFilenameU = stack_name.as_mut_ptr() as *mut Unichar;

        for path in files.iter() {
            if modules >= limit {
                break;
            }
            if !load_module(path) {
                continue;
            }
            modules += 1;
            let name = path.file_name().unwrap().to_string_lossy().to_string();

            xm += 1;
            if let Err(e) = compare_save(&format!("{name} XM"), &tmp, "xm", |p| saveXM(p), |p| ref_saveXM(p), same_files) {
                failures.push(e);
            }

            md += 1;
            if let Err(e) = compare_save(&format!("{name} MOD"), &tmp, "mod", |p| super::module::save_mod(p), |p| ref_saveMODHook(p), same_files) {
                failures.push(e);
            }

            // samples: every sample with data (capped per module), each format, whole and ranged
            let mut per_module = 0;
            'outer: for i in 1..=MAX_INST {
                if instr[i].is_null() {
                    continue;
                }
                for j in 0..16 {
                    let s = &(*instr[i]).smp[j];
                    if s.dataPtr.is_null() || s.length == 0 {
                        continue;
                    }
                    per_module += 1;
                    if per_module > 12 {
                        break 'outer;
                    }
                    editor.curInstr = i as u8;
                    editor.curSmp = j as u8;
                    for mode in 0..3u8 {
                        for ranged in [false, true] {
                            editor.sampleSaveMode = mode;
                            let a = rng.below(s.length as u64 + 1) as i32;
                            let b = rng.below(s.length as u64 + 1) as i32;
                            smpEd_Rx1 = a.min(b);
                            smpEd_Rx2 = a.max(b);
                            smp += 1;
                            let is16 = s.flags & SAMPLE_16BIT != 0;
                            let expected_raw = original_sample_bytes(ranged);
                            let tag = format!("{name} instr {i} smp {j} mode {mode} ranged {ranged} ({}..{})", smpEd_Rx1, smpEd_Rx2);
                            if let Err(e) = compare_save(
                                &tag,
                                &tmp,
                                "smp",
                                |p| {
                                    super::sample::set_save_range_flag(ranged);
                                    super::sample::save_sample_now(p, ranged)
                                },
                                |p| ref_saveSampleNowHook(p, ranged),
                                |a: &[u8], b: &[u8]| match mode {
                                    // RAW 16-bit: the C wrote only half the data (fixed in
                                    // Rust); check against the original sample bytes
                                    0 if is16 => {
                                        if a == expected_raw.as_slice() {
                                            Ok(())
                                        } else {
                                            Err(format!("RAW file ({} bytes) isn't the original sample data ({} bytes)", a.len(), expected_raw.len()))
                                        }
                                    }
                                    2 => wav_files(a, b),
                                    _ => same_files(a, b),
                                },
                            ) {
                                failures.push(e);
                            }
                        }
                    }
                }
            }

            free_song();
        }

        editor.tmpFilenameU = std::ptr::null_mut();
        drop(stack_name);
    }
    let _ = std::fs::remove_dir_all(&tmp);

    println!("savers: {modules} modules: {xm} XM saves, {md} MOD saves, {smp} sample saves");
    for f in failures.iter().take(20) {
        println!("MISMATCH {f}");
    }
    assert!(failures.is_empty(), "{} mismatches", failures.len());
}
