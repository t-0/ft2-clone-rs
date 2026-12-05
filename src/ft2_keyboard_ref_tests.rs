//! Differential test: the keyboard handlers (`ft2_keyboard.rs`) against the
//! original `ft2_keyboard.c` (the "keyboard" reference group; its keyb is
//! the Rust one through a pointer).
//!
//! The key handlers dispatch into nearly every other module, and those keep
//! state of their own, so instead of saving and restoring everything around
//! the C run, each step forks: the child runs the C handler and sends back a
//! hashed snapshot of the program state, the parent runs the Rust handler on
//! the identical memory and compares. Random key presses (every key the
//! handlers look at, with random modifiers, repeats, dialog answers) and
//! releases on random songs, instruments and screens; also
//! readKeyModifiers() with random SDL modifier states and
//! scancodeKeyToNote(). The patterns, song, instruments and sample data,
//! editor/ui/config/cursor/keyb/mouse state, block mark, widgets, the editing
//! and sample editor statics, messages and the screen must match.
//!
//! Not tried: the keys that start playback (they need the audio device),
//! toggle fullscreen (the window) or read/change the current directory in
//! Disk Op (Ctrl+D, Backspace there).

#![allow(static_mut_refs, non_snake_case, clippy::needless_range_loop)]

use std::ffi::c_int;

use crate::fork_test_support::*;
use crate::ft2_config::config;
use crate::ft2_keyboard::*;
use crate::ft2_mouse::mouse;
use crate::ft2_replayer::*;
use crate::ft2_structs::{cursor, editor, ui};
use crate::ft2_video::video;
use crate::widgets::sysreqs::{TEST_POLL_EVENT, TEST_THREADSAFE_LOG};


extern "C" {
    fn ref_keyboardBind(k: *mut Keyb);
    fn ref_keyDownHandler(scancode: c_int, keycode: i32, repeated: bool);
    fn ref_keyUpHandler(scancode: c_int, keycode: i32);
    fn ref_readKeyModifiers();
    fn ref_scancodeKeyToNote(scancode: c_int) -> i8;

    fn SDL_SetModState(modstate: u32);
}

/* ------------------------------ the steps ------------------------------ */

#[derive(Clone, Debug)]
enum Op {
    Down(i32, i32, bool, Vec<i32>),
    Up(i32, i32),
    Mods(u32),
    ToNote(i32),
}

unsafe fn run_op(op: &Op, rust: bool) -> i64 {
    QUEUE.clear();
    let r = match op {
        Op::Down(s, k, rep, answers) => {
            QUEUE.extend(answers.iter().map(|&k| key_event(k)));
            if rust { keyDownHandler(*s, *k, *rep) } else { ref_keyDownHandler(*s, *k, *rep) }
            0
        }
        Op::Up(s, k) => {
            if rust { keyUpHandler(*s, *k) } else { ref_keyUpHandler(*s, *k) }
            0
        }
        Op::Mods(m) => {
            SDL_SetModState(*m);
            if rust { readKeyModifiers() } else { ref_readKeyModifiers() }
            SDL_SetModState(0);
            0
        }
        Op::ToNote(s) => (if rust { scancodeKeyToNote(*s) } else { ref_scancodeKeyToNote(*s) }) as i64,
    };
    QUEUE.clear();
    r
}

unsafe fn random_op(r: &mut Rng, keys: &[(i32, i32)]) -> Op {
    match r.below(20) {
        0..=13 => {
            let (s, k) = r.of(keys);
            let answers = (0..2).map(|_| if r.chance(2) { SDLK_RETURN } else { SDLK_ESCAPE }).collect();
            Op::Down(s, k, r.chance(6), answers)
        }
        14..=16 => {
            let (s, k) = r.of(keys);
            Op::Up(s, k)
        }
        17 => {
            let bits = [KMOD_LSHIFT, KMOD_LCTRL, KMOD_LALT, KMOD_LGUI, 0x2, 0x80, 0x200, 0x800];
            Op::Mods(bits.iter().filter(|_| r.chance(3)).fold(0, |m, &b| m | b))
        }
        _ => Op::ToNote(r.below(260) as i32 - 2),
    }
}

unsafe fn setup(fb: &mut [u32]) {
    crate::fork_test_support::setup(fb);
    ref_keyboardBind(std::ptr::addr_of_mut!(keyb));
}

#[test]
fn keyboard_matches_c() {
    let _g = crate::test_support::lock_globals();
    let sessions: usize = std::env::var("FT2_TEST_KEYBOARD_SESSIONS").ok().and_then(|v| v.parse().ok()).unwrap_or(6000);
    let verbose = std::env::var_os("FT2_TEST_VERBOSE").is_some();
    let mut r = Rng(0x4B3B_0A2D);
    let keys = keys();

    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_ui = std::ptr::read(&ui);
        let saved_editor = std::ptr::read(&editor);
        let saved_config = std::ptr::read(&config);
        let saved_cursor = std::ptr::read(&cursor);
        let saved_mouse = std::ptr::read(&mouse);
        let saved_video = (video.showFPSCounter, video.fullscreen, video.renderW, video.displayW);
        setup(&mut fb);
        TEST_THREADSAFE_LOG.lock().unwrap_or_else(|e| e.into_inner()).clear();

        let mut steps = 0usize;
        let mut skipped = 0usize;
        for session in 0..sessions {
            install_song(&mut r);
            random_state(&mut r);
            fb.iter_mut().enumerate().for_each(|(i, px)| *px = ((i % 16) as u32) << 24);

            for step in 0..1 + r.below(16) {
                if r.chance(3) {
                    random_keyb(&mut r);
                }
                let op = random_op(&mut r, &keys);
                if let Op::Down(s, k, ..) = op {
                    if excluded(s, k) {
                        skipped += 1;
                        continue;
                    }
                }
                if verbose {
                    eprintln!("session {session} step {step}: {op:?}");
                }
                match fork_compare(|rust| run_op(&op, rust)) {
                    Err(e) => panic!("session {session} step {step} ({op:?}): {e}"),
                    Ok((c, rs)) => {
                        let diff: Vec<&str> = (0..SECTIONS.len()).filter(|&i| c[i] != rs[i]).map(|i| SECTIONS[i]).collect();
                        if !diff.is_empty() {
                            panic!("session {session} step {step} ({op:?}): {}", diff.join(", "));
                        }
                    }
                }
                steps += 1;
            }
        }
        eprintln!("keyboard: {sessions} sessions, {steps} steps identical ({skipped} key presses not tried)");

        QUEUE.clear();
        TEST_POLL_EVENT = None;
        crate::ft2_sample_ed_features::TEST_SPAWN = None;
        crate::ft2_sample_ed::clearCopyBuffer();
        freeAllPatterns();
        freeAllInstr();
        playMode = PLAYMODE_IDLE;
        songPlaying = false;
        keyb = std::mem::zeroed();
        std::ptr::write(&mut ui, saved_ui);
        std::ptr::write(&mut editor, saved_editor);
        std::ptr::write(&mut config, saved_config);
        std::ptr::write(&mut cursor, saved_cursor);
        std::ptr::write(&mut mouse, saved_mouse);
        (video.showFPSCounter, video.fullscreen, video.renderW, video.displayW) = saved_video;
        video.frameBuffer = saved_fb;
    }
}
