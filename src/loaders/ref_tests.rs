//! Differential tests: Rust loaders against the original C loaders.
//!
//! Only built when FT2_REF_DIR holds the pre-port loader sources (see
//! `build_c_reference` in build.rs and PORTING.md). Point
//! FT2_TEST_MODULE_DIR / FT2_TEST_SAMPLE_DIR at directories of files to
//! load; every file is loaded by both the C and the Rust loader, and the
//! complete results (return value, messages shown, song, patterns,
//! instruments, sample data) must be identical.

#![allow(static_mut_refs, non_upper_case_globals)]

use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};

use super::common::*;
use super::detect::*;
use crate::ft2_replayer::{Instr, Note, Sample, Song, MAX_PATTERNS, MAX_PATT_LEN, SAMPLE_16BIT, TRACK_WIDTH};
use crate::ft2_structs::Unichar;

pub(crate) type LoadFn = unsafe extern "C" fn(*mut File, u32) -> bool;

extern "C" {
    fn fopen(path: *const c_char, mode: *const c_char) -> *mut File;
    fn fclose(f: *mut File) -> i32;

    fn ft2_testLoaderMsgText(text: *const c_char);
    fn ft2_testInstallRefLoaderMsgBox();
    fn ft2_testLoaderSysReq(t: i16, h: *const c_char, x: *const c_char, cb: Option<extern "C" fn()>) -> i16;
    fn ft2_testTakeMsgLog() -> *const c_char;
    static mut ft2_testSysReqAnswer: i16;

    // the original C loaders and their globals
    static mut ref_tmpLinearPeriodsFlag: bool;
    static mut ref_patternNumRowsTmp: [i16; MAX_PATTERNS];
    static mut ref_patternTmp: [*mut Note; MAX_PATTERNS];
    static mut ref_instrTmp: [*mut Instr; 1 + 256];
    static mut ref_songTmp: Song;
    static mut ref_tmpSmp: Sample;
    static mut ref_smpFilenameSet: bool;

    fn ref_loadXM(f: *mut File, filesize: u32) -> bool;
    fn ref_loadS3M(f: *mut File, filesize: u32) -> bool;
    fn ref_loadMOD(f: *mut File, filesize: u32) -> bool;
    fn ref_loadSTK(f: *mut File, filesize: u32) -> bool;
    fn ref_loadSTM(f: *mut File, filesize: u32) -> bool;
    fn ref_loadDIGI(f: *mut File, filesize: u32) -> bool;
    fn ref_loadBEM(f: *mut File, filesize: u32) -> bool;
    fn ref_loadIT(f: *mut File, filesize: u32) -> bool;

    fn ref_loadWAV(f: *mut File, filesize: u32) -> bool;
    fn ref_loadAIFF(f: *mut File, filesize: u32) -> bool;
    fn ref_loadIFF(f: *mut File, filesize: u32) -> bool;
    fn ref_loadBRR(f: *mut File, filesize: u32) -> bool;
    fn ref_loadRAW(f: *mut File, filesize: u32) -> bool;
    fn ref_loadFLAC(f: *mut File, filesize: u32) -> bool;
    fn ref_loadOGG(f: *mut File, filesize: u32) -> bool;
    fn ref_loadMP3(f: *mut File, filesize: u32) -> bool;

    // current (ported or not) loaders
    fn loadXM(f: *mut File, filesize: u32) -> bool;
    fn loadS3M(f: *mut File, filesize: u32) -> bool;
    fn loadMOD(f: *mut File, filesize: u32) -> bool;
    fn loadSTK(f: *mut File, filesize: u32) -> bool;
    fn loadSTM(f: *mut File, filesize: u32) -> bool;
    fn loadDIGI(f: *mut File, filesize: u32) -> bool;
    fn loadBEM(f: *mut File, filesize: u32) -> bool;
    fn loadIT(f: *mut File, filesize: u32) -> bool;

    fn loadWAV(f: *mut File, filesize: u32) -> bool;
    fn loadAIFF(f: *mut File, filesize: u32) -> bool;
    fn loadIFF(f: *mut File, filesize: u32) -> bool;
    fn loadBRR(f: *mut File, filesize: u32) -> bool;
    fn loadRAW(f: *mut File, filesize: u32) -> bool;
    fn loadFLAC(f: *mut File, filesize: u32) -> bool;
    fn loadOGG(f: *mut File, filesize: u32) -> bool;
    fn loadMP3(f: *mut File, filesize: u32) -> bool;
}

fn files_in(env: &str) -> Option<Vec<PathBuf>> {
    let dir = std::env::var(env).ok()?;
    let mut files = Vec::new();
    let mut dirs = vec![PathBuf::from(dir)];
    while let Some(d) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else {
                files.push(p);
            }
        }
    }
    files.sort();
    Some(files)
}

pub(crate) unsafe fn open(path: &Path) -> Option<(*mut File, u32)> {
    let c = CString::new(path.to_str()?).ok()?;
    let f = fopen(c.as_ptr(), c"rb".as_ptr());
    if f.is_null() {
        return None;
    }
    seek(f, 0, SEEK_END);
    let size = tell(f) as u32;
    rewind(f);
    Some((f, size))
}

pub(crate) unsafe fn take_log() -> String {
    CStr::from_ptr(ft2_testTakeMsgLog()).to_string_lossy().into_owned()
}

fn bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

/// Sample struct without its data pointers + its data bytes.
pub(crate) unsafe fn sample_view(s: &Sample) -> (Vec<u8>, Option<Vec<u8>>) {
    let mut c = *s;
    c.dataPtr = std::ptr::null_mut();
    c.origDataPtr = std::ptr::null_mut();
    let data = (!s.dataPtr.is_null()).then(|| {
        let n = if s.flags & SAMPLE_16BIT != 0 { s.length.max(0) as usize * 2 } else { s.length.max(0) as usize };
        std::slice::from_raw_parts(s.dataPtr as *const u8, n).to_vec()
    });
    (bytes(&c).to_vec(), data)
}

pub(crate) fn first_diff(a: &[u8], b: &[u8]) -> Option<usize> {
    if a.len() != b.len() {
        return Some(a.len().min(b.len()));
    }
    (0..a.len()).find(|&i| a[i] != b[i])
}

pub(crate) unsafe fn compare_module_state(name: &str) -> Result<(), String> {
    if tmpLinearPeriodsFlag != ref_tmpLinearPeriodsFlag {
        return Err(format!("{name}: tmpLinearPeriodsFlag {} vs C {}", tmpLinearPeriodsFlag, ref_tmpLinearPeriodsFlag));
    }
    if let Some(o) = first_diff(bytes(&songTmp), bytes(&ref_songTmp)) {
        return Err(format!("{name}: songTmp differs at byte {o}"));
    }
    if patternNumRowsTmp != ref_patternNumRowsTmp {
        let i = (0..MAX_PATTERNS).find(|&i| patternNumRowsTmp[i] != ref_patternNumRowsTmp[i]).unwrap();
        return Err(format!("{name}: patternNumRowsTmp[{i}] {} vs C {}", patternNumRowsTmp[i], ref_patternNumRowsTmp[i]));
    }
    for i in 0..MAX_PATTERNS {
        let (a, b) = (patternTmp[i], ref_patternTmp[i]);
        if a.is_null() != b.is_null() {
            return Err(format!("{name}: pattern {i} allocated: {} vs C {}", !a.is_null(), !b.is_null()));
        }
        if !a.is_null() {
            let n = MAX_PATT_LEN * TRACK_WIDTH;
            let (sa, sb) = (std::slice::from_raw_parts(a as *const u8, n), std::slice::from_raw_parts(b as *const u8, n));
            if let Some(o) = first_diff(sa, sb) {
                return Err(format!("{name}: pattern {i} differs at row {} channel {} byte {}", o / TRACK_WIDTH, (o % TRACK_WIDTH) / 5, o % 5));
            }
        }
    }
    for i in 0..=256 {
        let (a, b) = (instrTmp[i], ref_instrTmp[i]);
        if a.is_null() != b.is_null() {
            return Err(format!("{name}: instrument {i} allocated: {} vs C {}", !a.is_null(), !b.is_null()));
        }
        if a.is_null() {
            continue;
        }
        let (mut ca, mut cb) = (*a, *b);
        for s in ca.smp.iter_mut().chain(cb.smp.iter_mut()) {
            s.dataPtr = std::ptr::null_mut();
            s.origDataPtr = std::ptr::null_mut();
        }
        if let Some(o) = first_diff(bytes(&ca), bytes(&cb)) {
            return Err(format!("{name}: instrument {i} differs at byte {o}"));
        }
        for j in 0..16 {
            let (va, vb) = (sample_view(&(*a).smp[j]), sample_view(&(*b).smp[j]));
            if va.1.is_some() != vb.1.is_some() {
                return Err(format!("{name}: instrument {i} sample {j} data allocated differs"));
            }
            if let (Some(da), Some(db)) = (&va.1, &vb.1) {
                if let Some(o) = first_diff(da, db) {
                    return Err(format!("{name}: instrument {i} sample {j} data differs at byte {o}"));
                }
            }
        }
    }
    Ok(())
}

pub(crate) unsafe fn free_module_state() {
    for (instrs, patts) in [(&mut instrTmp, &mut patternTmp), (&mut ref_instrTmp, &mut ref_patternTmp)] {
        for ins in instrs.iter_mut() {
            if !ins.is_null() {
                for s in (**ins).smp.iter_mut() {
                    freeSmpData(s);
                }
                free(*ins as *mut c_void);
                *ins = std::ptr::null_mut();
            }
        }
        for p in patts.iter_mut() {
            if !p.is_null() {
                free(*p as *mut c_void);
                *p = std::ptr::null_mut();
            }
        }
    }
}

pub(crate) unsafe fn reset_module_state() {
    // (clearTmpModule; tmpLinearPeriodsFlag isn't cleared by the driver: same start value both sides)
    songTmp = std::mem::zeroed();
    ref_songTmp = std::mem::zeroed();
    patternNumRowsTmp = [64; MAX_PATTERNS];
    ref_patternNumRowsTmp = [64; MAX_PATTERNS];
    tmpLinearPeriodsFlag = true;
    ref_tmpLinearPeriodsFlag = true;
}

fn module_loaders(format: i8) -> Option<(&'static str, LoadFn, LoadFn)> {
    Some(match format {
        FORMAT_XM => ("XM", loadXM, ref_loadXM),
        FORMAT_S3M => ("S3M", loadS3M, ref_loadS3M),
        FORMAT_MOD => ("MOD", loadMOD, ref_loadMOD),
        FORMAT_POSSIBLY_STK => ("STK", loadSTK, ref_loadSTK),
        FORMAT_STM => ("STM", loadSTM, ref_loadSTM),
        FORMAT_DIGI => ("DIGI", loadDIGI, ref_loadDIGI),
        FORMAT_BEM => ("BEM", loadBEM, ref_loadBEM),
        FORMAT_IT => ("IT", loadIT, ref_loadIT),
        _ => return None,
    })
}

pub(crate) unsafe fn install_msg_boxes() {
    loaderMsgBox = Some(ft2_testLoaderMsgText);
    ft2_testInstallRefLoaderMsgBox();
    loaderSysReq = Some(ft2_testLoaderSysReq);
    take_log();
}

#[test]
fn module_loaders_match_c() {
    let Some(files) = files_in("FT2_TEST_MODULE_DIR") else {
        println!("FT2_TEST_MODULE_DIR not set, skipping");
        return;
    };
    let _g = crate::test_support::lock_globals();

    // Only files with module extensions (or Amiga "mod.name"), unless
    // FT2_TEST_ALL_FILES is set: STK detection accepts almost any file of the
    // right size, which makes a big directory slow (but is good fuzzing).
    const EXTS: [&str; 12] = ["xm", "ft", "nst", "stk", "mod", "s3m", "stm", "fst", "digi", "bem", "it", "um"];
    let all_files = std::env::var("FT2_TEST_ALL_FILES").is_ok();
    let files: Vec<PathBuf> = files
        .into_iter()
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            all_files || EXTS.contains(&ext.as_str()) || name.starts_with("mod.")
        })
        .collect();

    let mut counts: std::collections::BTreeMap<&str, (usize, usize)> = Default::default();
    let mut failures = Vec::new();
    unsafe {
        install_msg_boxes();
        for (n, path) in files.iter().enumerate() {
            let Some((f, size)) = open(path) else { continue };
            let format = ft2rs_detectModule(f);
            let Some((fmt, rust_load, c_load)) = module_loaders(format) else {
                fclose(f);
                continue;
            };
            let Some((f2, _)) = open(path) else {
                fclose(f);
                continue;
            };
            let name = path.display().to_string();

            ft2_testSysReqAnswer = (n % 3) as i16 + 1;
            reset_module_state();

            let ok_rust = rust_load(f, size);
            let log_rust = take_log();
            let ok_c = c_load(f2, size);
            let log_c = take_log();
            let pos = (tell(f), tell(f2));
            fclose(f);
            fclose(f2);

            let result = if ok_rust != ok_c {
                Err(format!("{name}: returned {ok_rust} vs C {ok_c}"))
            } else if log_rust != log_c {
                Err(format!("{name}: messages differ:\n  rust: {log_rust:?}\n  C:    {log_c:?}"))
            } else if pos.0 != pos.1 {
                Err(format!("{name}: file position after loading {} vs C {}", pos.0, pos.1))
            } else {
                compare_module_state(&name)
            };

            let e = counts.entry(fmt).or_default();
            e.0 += 1;
            if let Err(msg) = result {
                e.1 += 1;
                failures.push(msg);
            }
            free_module_state();
        }
    }

    for (fmt, (n, bad)) in &counts {
        println!("{fmt}: {n} files, {} identical", n - bad);
    }
    for f in failures.iter().take(20) {
        println!("MISMATCH {f}");
    }
    assert!(failures.is_empty(), "{} mismatches", failures.len());
}

fn sample_loaders(format: i8) -> (&'static str, LoadFn, LoadFn) {
    match format {
        SMP_FORMAT_IFF => ("IFF", loadIFF, ref_loadIFF),
        SMP_FORMAT_WAV => ("WAV", loadWAV, ref_loadWAV),
        SMP_FORMAT_AIFF => ("AIFF", loadAIFF, ref_loadAIFF),
        SMP_FORMAT_FLAC => ("FLAC", loadFLAC, ref_loadFLAC),
        SMP_FORMAT_OGG => ("OGG", loadOGG, ref_loadOGG),
        SMP_FORMAT_MP3 => ("MP3", loadMP3, ref_loadMP3),
        SMP_FORMAT_BRR => ("BRR", loadBRR, ref_loadBRR),
        _ => ("RAW", loadRAW, ref_loadRAW),
    }
}

/// Max files per sample format (the test dirs can hold tens of thousands).
fn sample_limit() -> usize {
    std::env::var("FT2_TEST_SAMPLE_LIMIT").ok().and_then(|v| v.parse().ok()).unwrap_or(usize::MAX)
}

#[test]
fn sample_loaders_match_c() {
    let Some(files) = files_in("FT2_TEST_SAMPLE_DIR") else {
        println!("FT2_TEST_SAMPLE_DIR not set, skipping");
        return;
    };
    let _g = crate::test_support::lock_globals();
    let limit = sample_limit();

    let mut counts: std::collections::BTreeMap<&str, (usize, usize)> = Default::default();
    let mut failures = Vec::new();
    unsafe {
        install_msg_boxes();
        for (n, path) in files.iter().enumerate() {
            let Some(fname) = path.to_str() else { continue };
            let Some((f, size)) = open(path) else { continue };
            if size == 0 {
                fclose(f);
                continue;
            }
            let cname = CString::new(fname).unwrap();
            let format = ft2rs_detectSample(f, cname.as_ptr() as *mut Unichar, fname.len() as u32);
            let (fmt, rust_load, c_load) = sample_loaders(format);
            if counts.get(fmt).is_some_and(|c| c.0 >= limit) {
                fclose(f);
                continue;
            }
            let Some((f2, _)) = open(path) else {
                fclose(f);
                continue;
            };

            ft2_testSysReqAnswer = (n % 3) as i16 + 1;
            tmpSmp = std::mem::zeroed();
            ref_tmpSmp = std::mem::zeroed();
            smpFilenameSet = false;
            ref_smpFilenameSet = false;

            rewind(f);
            let ok_rust = rust_load(f, size);
            let log_rust = take_log();
            let ok_c = c_load(f2, size);
            let log_c = take_log();
            let pos = (tell(f), tell(f2));
            fclose(f);
            fclose(f2);

            let result = if ok_rust != ok_c {
                Err(format!("{fname}: returned {ok_rust} vs C {ok_c}"))
            } else if log_rust != log_c {
                Err(format!("{fname}: messages differ:\n  rust: {log_rust:?}\n  C:    {log_c:?}"))
            } else if pos.0 != pos.1 {
                Err(format!("{fname}: file position after loading {} vs C {}", pos.0, pos.1))
            } else if smpFilenameSet != ref_smpFilenameSet {
                Err(format!("{fname}: smpFilenameSet differs"))
            } else if !ok_rust {
                // failed loads: compare the header only (a corrupt file can leave
                // `length` set without matching data)
                let (mut a, mut b) = (tmpSmp, ref_tmpSmp);
                for s in [&mut a, &mut b] {
                    s.dataPtr = std::ptr::null_mut();
                    s.origDataPtr = std::ptr::null_mut();
                }
                first_diff(bytes(&a), bytes(&b)).map_or(Ok(()), |o| Err(format!("{fname}: tmpSmp differs at byte {o}")))
            } else {
                let (a, b) = (sample_view(&tmpSmp), sample_view(&ref_tmpSmp));
                if let Some(o) = first_diff(&a.0, &b.0) {
                    Err(format!("{fname}: tmpSmp differs at byte {o}"))
                } else if a.1.is_some() != b.1.is_some() {
                    Err(format!("{fname}: sample data allocated differs"))
                } else if let (Some(da), Some(db)) = (&a.1, &b.1) {
                    first_diff(da, db).map_or(Ok(()), |o| Err(format!("{fname}: sample data differs at byte {o}")))
                } else {
                    Ok(())
                }
            };

            let e = counts.entry(fmt).or_default();
            e.0 += 1;
            if let Err(msg) = result {
                e.1 += 1;
                failures.push(msg);
            }
            freeSmpData(&mut tmpSmp);
            freeSmpData(&mut ref_tmpSmp);
        }
    }

    for (fmt, (n, bad)) in &counts {
        println!("{fmt}: {n} files, {} identical", n - bad);
    }
    for f in failures.iter().take(20) {
        println!("MISMATCH {f}");
    }
    assert!(failures.is_empty(), "{} mismatches", failures.len());
}
