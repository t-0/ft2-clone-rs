//! Differential test: program setup (`ft2_main.rs`) against the original
//! `ft2_main.c` (the "main" reference group; its static functions are
//! reached through hooks). The startup and shutdown sequences need a window,
//! an audio device and MIDI, so only these are compared, each side in its
//! own child process (they reset the program's global state):
//! - initializeVars(), from random garbage in every struct it touches: the
//!   shared state afterwards (and the next rand() value);
//! - macOS: the program directory set from argv[0] (absolute and relative
//!   paths, in and out of an app bundle). The C also changed directory for a
//!   plain binary started by its full path; the Rust doesn't (see C_BUGS.md),
//!   so those cases check the fix.
//!
//! The rest (the order of setup, fallbacks, the frame loop, shutdown) was
//! checked by running the program: see PORTING.md.

#![allow(static_mut_refs, non_snake_case)]

use std::ffi::{c_char, c_int, c_void, CString};

use crate::ft2_audio::{audio, chSync, pattSync};
use crate::ft2_keyboard::keyb;
use crate::ft2_midi::midi;
use crate::ft2_mouse::mouse;
use crate::ft2_pattern_ed::pattMark;
use crate::ft2_replayer::{patternNumRows, playMode, song, songPlaying};
use crate::ft2_structs::{editor, ui};
use crate::ft2_video::video;
use crate::scopes::ft2_scopes::lastChInstr;

extern "C" {
    fn ref_mainInitializeVars();
    #[cfg(target_os = "macos")]
    fn ref_mainOsxSetDir(argv: *mut *mut c_char);

    fn rand() -> c_int;
    fn fork() -> c_int;
    fn pipe(fds: *mut c_int) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, n: usize) -> isize;
    fn write(fd: c_int, buf: *const c_void, n: usize) -> isize;
    fn close(fd: c_int) -> c_int;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn _exit(code: c_int) -> !;
}

fn bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

/// Runs `f` in a child process: the bytes it returns.
unsafe fn in_child(f: impl FnOnce() -> Vec<u8>) -> Vec<u8> {
    let mut fds = [0 as c_int; 2];
    assert_eq!(pipe(fds.as_mut_ptr()), 0);
    let pid = fork();
    assert!(pid >= 0);
    if pid == 0 {
        close(fds[0]);
        let b = f();
        let mut off = 0;
        while off < b.len() {
            let n = write(fds[1], b[off..].as_ptr() as *const c_void, b.len() - off);
            if n <= 0 {
                break;
            }
            off += n as usize;
        }
        _exit(0);
    }
    close(fds[1]);
    let mut b = Vec::new();
    let mut chunk = [0u8; 65536];
    loop {
        let n = read(fds[0], chunk.as_mut_ptr() as *mut c_void, chunk.len());
        if n <= 0 {
            break;
        }
        b.extend_from_slice(&chunk[..n as usize]);
    }
    close(fds[0]);
    let mut status = 0;
    waitpid(pid, &mut status, 0);
    assert!(!b.is_empty(), "the child died (status {status:#x})");
    b
}

/// Fills `v` with garbage.
unsafe fn scribble<T>(v: &mut T, seed: u8) {
    let p = v as *mut T as *mut u8;
    for i in 0..std::mem::size_of::<T>() {
        *p.add(i) = seed.wrapping_add((i * 7) as u8);
    }
}

/// The state initializeVars() sets, as named sections.
unsafe fn state() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("midi", bytes(&midi).to_vec()),
        ("video", bytes(&video).to_vec()),
        ("keyb", bytes(&keyb).to_vec()),
        ("mouse", bytes(&mouse).to_vec()),
        ("editor", bytes(&editor).to_vec()),
        ("pattMark", bytes(&pattMark).to_vec()),
        ("pattSync", bytes(&pattSync).to_vec()),
        ("chSync", bytes(&chSync).to_vec()),
        ("song", bytes(&song).to_vec()),
        ("lastChInstr", bytes(&lastChInstr).to_vec()),
        ("audio", bytes(&audio).to_vec()),
        ("ui", bytes(&ui).to_vec()),
        ("patternNumRows", bytes(&patternNumRows).to_vec()),
        ("play", vec![playMode as u8, songPlaying as u8]),
        // (seeded with the time in seconds on both sides)
        ("rand", rand().to_ne_bytes().to_vec()),
    ]
}

fn encode(s: Vec<(&'static str, Vec<u8>)>) -> Vec<u8> {
    s.into_iter().flat_map(|(_, b)| (b.len() as u32).to_ne_bytes().into_iter().chain(b)).collect()
}

fn decode(b: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let n = u32::from_ne_bytes(b[i..i + 4].try_into().unwrap()) as usize;
        out.push(b[i + 4..i + 4 + n].to_vec());
        i += 4 + n;
    }
    out
}

#[test]
fn initialize_vars_matches_c() {
    let _g = crate::test_support::lock_globals();
    unsafe {
        let names: Vec<&str> = state().iter().map(|s| s.0).collect();
        for seed in [0u8, 0x55, 0xA3, 0xFF] {
            let run = |rust: bool| {
                in_child(|| {
                    // (the structs initializeVars() clears or sets, full of garbage first)
                    scribble(&mut midi, seed);
                    scribble(&mut video, seed);
                    scribble(&mut keyb, seed);
                    scribble(&mut mouse, seed);
                    scribble(&mut editor, seed);
                    scribble(&mut pattMark, seed);
                    scribble(&mut song, seed);
                    scribble(&mut lastChInstr, seed);
                    scribble(&mut ui, seed);
                    audio.locked = false;
                    audio.rescanAudioDevicesSupported = false;
                    audio.linearPeriodsFlag = false;
                    if rust {
                        crate::ft2_main::initializeVars();
                    } else {
                        ref_mainInitializeVars();
                    }
                    encode(state())
                })
            };
            let (c, r) = (decode(&run(false)), decode(&run(true)));
            for (i, name) in names.iter().enumerate() {
                assert!(c[i] == r[i], "seed {seed:#x}: {name} differs");
            }
        }
    }
}

/// The current directory after the program-directory code ran with `arg0`.
#[cfg(target_os = "macos")]
unsafe fn dir_after(arg0: &str, start: &std::path::Path, rust: bool) -> String {
    let b = in_child(|| unsafe {
        std::env::set_current_dir(start).unwrap();
        let a = CString::new(arg0).unwrap();
        let mut argv = [a.as_ptr() as *mut c_char, std::ptr::null_mut()];
        if rust {
            crate::ft2_main::osxSetDirToProgramDirFromArgs(argv.as_mut_ptr());
        } else {
            ref_mainOsxSetDir(argv.as_mut_ptr());
        }
        std::env::current_dir().unwrap().to_string_lossy().into_owned().into_bytes()
    });
    String::from_utf8(b).unwrap()
}

#[cfg(target_os = "macos")]
#[test]
fn program_dir_matches_c_in_app_bundles() {
    unsafe {
        let base = std::env::temp_dir().join(format!("ft2_main_test_{}", std::process::id()));
        let bundle = base.join("a/b/Apps/FT2.app/Contents/MacOS");
        let plain = base.join("a/b/c/bin");
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::create_dir_all(&plain).unwrap();
        let base = base.canonicalize().unwrap();
        let start = base.join("a/b");
        let s = |p: std::path::PathBuf| p.to_string_lossy().into_owned();

        // in an app bundle: the bundle's folder, both sides
        let arg0 = s(base.join("a/b/Apps/FT2.app/Contents/MacOS/ft2-clone"));
        let (c, r) = (dir_after(&arg0, &start, false), dir_after(&arg0, &start, true));
        assert_eq!(c, s(base.join("a/b/Apps")));
        assert_eq!(r, c);

        // relative paths and $PATH: left alone, both sides
        for arg0 in ["./ft2-clone", "ft2-clone", "../x/ft2-clone"] {
            let (c, r) = (dir_after(arg0, &start, false), dir_after(arg0, &start, true));
            assert_eq!(c, s(start.clone()), "{arg0}");
            assert_eq!(r, c, "{arg0}");
        }

        // a plain binary by its full path: the C went three directories up
        // from the binary, the Rust leaves the current directory
        let arg0 = s(base.join("a/b/c/bin/ft2-clone"));
        let (c, r) = (dir_after(&arg0, &start, false), dir_after(&arg0, &start, true));
        assert_eq!(c, s(base.join("a")), "the C bug");
        assert_eq!(r, s(start.clone()));

        std::fs::remove_dir_all(&base).ok();
    }
}
