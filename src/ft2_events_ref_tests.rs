//! Differential test: the event handling (`ft2_events.rs`) against the
//! original `ft2_events.c` (the "events" reference group; both poll the same
//! scripted events). The event loop and the main loop's work dispatch into
//! the keyboard, mouse, loaders and screens, so like the keyboard test each
//! step forks (see fork_test_support.rs): the C in the child, the Rust in the
//! parent, from identical memory, comparing hashed snapshots.
//!
//! Steps: readInput() with random event lists (key presses and releases,
//! text input, the wheel, mouse buttons and motion, window events, a dropped
//! file (an empty path), quitting with and without unsaved changes and both answers, unknown
//! events) while idle or busy, with MIDI vibrato; handleEvents() with the
//! main loop's flags set (redraws after loading a sample or instrument, Trim
//! done, Disk Op listing done, the busy pointer, the window title);
//! handleThreadEvents() with a pending message box of each type; and
//! handleWaitVblQuirk() on window events.
//!
//! crash_handler_leaves_sigterm_alone checks the fixed SIGTERM bug.

#![allow(static_mut_refs, non_snake_case)]

use std::ffi::{c_int, c_void};

use crate::fork_test_support::*;
use crate::ft2_config::config;
use crate::ft2_events::*;
use crate::ft2_keyboard::*;
use crate::ft2_mouse::mouse;
use crate::ft2_replayer::*;
use crate::ft2_structs::{cursor, editor, ui};
use crate::ft2_video::video;
use crate::widgets::sysreqs::{okBoxData, SdlEvent, TEST_POLL_EVENT, TEST_THREADSAFE_LOG};
use crate::widgets::textboxes::textBoxes;

extern "C" {
    fn ref_readInput();
    fn ref_handleThreadEvents();
    fn ref_handleEvents();
    fn ref_setupCrashHandler();
    fn ref_handleWaitVblQuirk(event: *mut SdlEvent);

    fn malloc(size: usize) -> *mut c_void;
    fn fork() -> c_int;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn raise(sig: c_int) -> c_int;
    fn _exit(code: c_int) -> !;
}

/// The reference C's SDL_PollEvent() (renamed to this): the scripted events.
#[no_mangle]
pub unsafe extern "C" fn ft2_testPollEvent(ev: *mut u8) -> c_int {
    poll(ev)
}

// SDL2 event types and SDL_Event field offsets (see ft2_events.rs)
const SDL_QUIT: u32 = 0x100;
const SDL_WINDOWEVENT: u32 = 0x200;
const SDL_KEYDOWN: u32 = 0x300;
const SDL_KEYUP: u32 = 0x301;
const SDL_TEXTINPUT: u32 = 0x303;
const SDL_MOUSEMOTION: u32 = 0x400;
const SDL_MOUSEBUTTONDOWN: u32 = 0x401;
const SDL_MOUSEBUTTONUP: u32 = 0x402;
const SDL_MOUSEWHEEL: u32 = 0x403;
const SDL_DROPFILE: u32 = 0x1000;

fn event(kind: u32) -> [u8; SDL_EVENT_SIZE] {
    let mut e = [0u8; SDL_EVENT_SIZE];
    e[..4].copy_from_slice(&kind.to_ne_bytes());
    e
}

fn put_i32(e: &mut [u8; SDL_EVENT_SIZE], o: usize, v: i32) {
    e[o..o + 4].copy_from_slice(&v.to_ne_bytes());
}

/// A random SDL event (`keys`: the handled keys).
unsafe fn random_event(r: &mut Rng, keys: &[(i32, i32)]) -> [u8; SDL_EVENT_SIZE] {
    match r.below(16) {
        0..=3 => {
            let (s, k) = r.of(keys);
            let mut e = event(if r.chance(3) { SDL_KEYUP } else { SDL_KEYDOWN });
            e[13] = r.chance(6) as u8; // repeat
            put_i32(&mut e, 16, s);
            put_i32(&mut e, 20, k);
            e
        }
        4 => {
            // busy-only keys: mute and volume (and Esc)
            let mut e = event(r.of(&[SDL_KEYDOWN, SDL_KEYUP]));
            put_i32(&mut e, 16, r.of(&[127, 128, 129, 262, 41]));
            e
        }
        5 => {
            let mut e = event(SDL_TEXTINPUT);
            let t = r.of(&["a", "Z", "1", "å", "日", ""]);
            e[12..12 + t.len()].copy_from_slice(t.as_bytes());
            e
        }
        6 => {
            let mut e = event(SDL_MOUSEWHEEL);
            put_i32(&mut e, 20, r.below(3) as i32 - 1);
            e
        }
        7 | 8 => {
            let mut e = event(if r.chance(2) { SDL_MOUSEBUTTONDOWN } else { SDL_MOUSEBUTTONUP });
            e[16] = r.of(&[1, 2, 3]);
            e
        }
        9 => event(SDL_MOUSEMOTION),
        10 | 11 => {
            let mut e = event(SDL_WINDOWEVENT);
            e[12] = r.of(&[1, 2, 3, 6, 7, 12, 13]);
            e
        }
        12 => {
            // (an empty path: loading a file runs the loaders on their own threads,
            // which the driver tests cover)
            let mut e = event(SDL_DROPFILE);
            let name = b"\0";
            let p = malloc(name.len()) as *mut u8;
            std::ptr::copy_nonoverlapping(name.as_ptr(), p, name.len());
            e[8..16].copy_from_slice(&(p as usize).to_ne_bytes());
            e
        }
        13 => event(SDL_QUIT),
        _ => event(0x7FFF), // (an event nothing handles)
    }
}

#[derive(Debug)]
enum Op {
    Input(usize),
    Events,
    Thread(i16),
    Vbl([u8; SDL_EVENT_SIZE]),
}

unsafe fn run_op(op: &Op, rust: bool) -> i64 {
    match op {
        Op::Input(_) => {
            if rust { readInput() } else { ref_readInput() }
        }
        Op::Events => {
            if rust { handleEvents() } else { ref_handleEvents() }
        }
        Op::Thread(_) => {
            if rust { handleThreadEvents() } else { ref_handleThreadEvents() }
        }
        Op::Vbl(e) => {
            let mut ev = SdlEvent(*e);
            if rust { handleWaitVblQuirk(&mut ev) } else { ref_handleWaitVblQuirk(&mut ev) }
        }
    }
    QUEUE.clear();
    0
}

/// Sets up the step's state (the same on both sides: before forking).
unsafe fn prepare(r: &mut Rng, op: &Op, keys: &[(i32, i32)]) {
    QUEUE.clear();
    video.vblankHpc.endTimeInt = 0;
    video.vblankHpc.endTimeFrac = 0x55;
    match op {
        Op::Input(n) => {
            editor.busy = r.chance(4);
            editor.samplingAudioFlag = false;
            editor.stopWavRender = false;
            song.isModified = r.chance(2);
            // (the dialogs' own loops call readInput() too)
            ui.sysReqShown = r.chance(8);
            // the mouse where the test puts it (not the OS cursor: the window is "hidden",
            // so nothing is warped)
            mouse.setPosFlag = true;
            video.windowHidden = true;
            (mouse.x, mouse.y) = if r.chance(8) { (0, 0) } else { (r.below(640) as i32, r.below(400) as i32) };
            mouse.leftButtonPressed = false;
            mouse.rightButtonPressed = false;
            keyb.ignoreTextEditKey = r.chance(3);
            if !ui.sysReqShown && r.chance(4) {
                // editing the song name
                crate::widgets::textboxes::showTextBox(crate::widgets::textboxes::TB_SONG_NAME as u16);
                let t = &textBoxes[crate::widgets::textboxes::TB_SONG_NAME as usize];
                (mouse.x, mouse.y) = (t.x as i32 + 3, t.y as i32 + 2);
                crate::widgets::textboxes::testTextBoxMouseDown();
            } else if !ui.sysReqShown && r.chance(4) {
                // a widget held down from an earlier frame
                mouse.leftButtonPressed = true;
                mouse.lastUsedObjectID = crate::ft2_mouse::OBJECT_ID_NONE;
                mouse.lastUsedObjectType = r.of(&[crate::ft2_mouse::OBJECT_INSTRSWITCH, crate::ft2_mouse::OBJECT_PATTERNMARK]);
            }
            // MIDI vibrato (recorded in record mode)
            crate::ft2_midi::midi.currMIDIVibDepth = if r.chance(4) { (r.below(16) as i16) << 9 } else { 0 };
            crate::ft2_midi::midi.enable = r.chance(2);
            if r.chance(4) {
                playMode = r.of(&[PLAYMODE_RECPATT, PLAYMODE_RECSONG]);
                config.multiRec = r.below(2) as u8;
                config.multiRecChn = [r.below(2) as u8; 32];
            }
            for _ in 0..*n {
                let e = random_event(r, keys);
                // (the keys the keyboard test doesn't try either)
                let kind = u32::from_ne_bytes(e[..4].try_into().unwrap());
                let (s, k) = (i32::from_ne_bytes(e[16..20].try_into().unwrap()), i32::from_ne_bytes(e[20..24].try_into().unwrap()));
                if kind == SDL_KEYDOWN && !editor.busy && excluded(s, k) {
                    continue;
                }
                QUEUE.push_back(e);
                // (answers for the dialogs some events open)
                if r.chance(3) {
                    QUEUE.push_back(key_event(if r.chance(2) { SDLK_RETURN } else { SDLK_ESCAPE }));
                }
            }
        }
        Op::Events => {
            // (the file names the loaders leave for Disk Op)
            for (buf, name) in [(editor.tmpFilenameU, r.of(&[&b"/tmp/a sample.wav\0"[..], b"kick.raw\0"])), (editor.tmpInstrFilenameU, r.of(&[&b"/tmp/an instr.xi\0"[..], b"pad.pat\0"]))] {
                std::ptr::copy_nonoverlapping(name.as_ptr(), buf as *mut u8, name.len());
            }
            editor.trimThreadWasDone = r.chance(4);
            editor.updateCurSmp = r.chance(3);
            editor.updateCurInstr = r.chance(3);
            editor.diskOpReadDone = r.chance(4);
            ui.diskOpShown = false; // (drawing the listing needs one read)
            ui.setMouseBusy = r.chance(4);
            ui.setMouseIdle = !ui.setMouseBusy && r.chance(3);
            editor.updateWindowTitle = r.chance(3);
            editor.samplingAudioFlag = false;
            editor.diskOpReadDir = false;
            crate::ft2_midi::midi.rescanDevicesFlag = false;
        }
        Op::Thread(t) => {
            okBoxData.active = r.chance(4) || *t >= 0;
            okBoxData.r#type = (*t).max(0);
            okBoxData.headline = c"System message".as_ptr();
            okBoxData.text = r.of(&[c"Not enough memory!", c"A longer message for the message box, with more words in it."]).as_ptr();
            okBoxData.checkBoxCallback = None;
            okBoxData.returnData = -1;
            for _ in 0..2 {
                QUEUE.push_back(key_event(r.of(&[SDLK_RETURN, SDLK_ESCAPE, b'y' as i32, b'n' as i32, b'o' as i32])));
            }
        }
        Op::Vbl(_) => {
            video.windowHidden = r.chance(2);
        }
    }
}

unsafe fn random_op(r: &mut Rng) -> Op {
    match r.below(10) {
        0..=5 => Op::Input(1 + r.below(6) as usize),
        6 | 7 => Op::Events,
        8 => Op::Thread(if r.chance(4) { -1 } else { r.below(7) as i16 }),
        _ => {
            let mut e = event(if r.chance(5) { SDL_KEYDOWN } else { SDL_WINDOWEVENT });
            e[12] = r.of(&[1, 2, 3, 6, 7, 12, 13]);
            Op::Vbl(e)
        }
    }
}

#[test]
fn events_match_c() {
    let _g = crate::test_support::lock_globals();
    let sessions: usize = std::env::var("FT2_TEST_EVENTS_SESSIONS").ok().and_then(|v| v.parse().ok()).unwrap_or(6000);
    let verbose = std::env::var_os("FT2_TEST_VERBOSE").is_some();
    let mut r = Rng(0xE7E0_75A1);
    let keys = keys();

    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_ui = std::ptr::read(&ui);
        let saved_editor = std::ptr::read(&editor);
        let saved_config = std::ptr::read(&config);
        let saved_cursor = std::ptr::read(&cursor);
        let saved_mouse = std::ptr::read(&mouse);
        let saved_video = (video.showFPSCounter, video.fullscreen, video.windowHidden, video.vblankHpc);
        setup(&mut fb);
        TEST_THREADSAFE_LOG.lock().unwrap_or_else(|e| e.into_inner()).clear();

        let mut steps = 0usize;
        for session in 0..sessions {
            install_song(&mut r);
            random_state(&mut r);
            editor.programRunning = true;
            editor.throwExit = false;
            fb.iter_mut().enumerate().for_each(|(i, px)| *px = ((i % 16) as u32) << 24);

            for step in 0..1 + r.below(10) {
                if r.chance(3) {
                    random_keyb(&mut r);
                }
                let op = random_op(&mut r);
                prepare(&mut r, &op, &keys);
                if verbose {
                    eprintln!("session {session} step {step}: {op:?} ({} events)", QUEUE.len());
                    for e in QUEUE.iter() {
                        eprintln!("  event {:#x} {:?} busy={} modified={}", u32::from_ne_bytes(e[..4].try_into().unwrap()), &e[12..24], editor.busy, song.isModified);
                    }
                }
                // (each side gets its own copy of the queue: the child's is its own after fork())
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
        eprintln!("events: {sessions} sessions, {steps} steps identical");

        QUEUE.clear();
        TEST_POLL_EVENT = None;
        crate::ft2_sample_ed_features::TEST_SPAWN = None;
        crate::ft2_sample_ed::clearCopyBuffer();
        freeAllPatterns();
        freeAllInstr();
        playMode = PLAYMODE_IDLE;
        songPlaying = false;
        okBoxData.active = false;
        crate::ft2_midi::midi.currMIDIVibDepth = 0;
        crate::ft2_midi::midi.enable = false;
        mouse.setPosFlag = false;
        editor.editTextFlag = false;
        keyb = std::mem::zeroed();
        std::ptr::write(&mut ui, saved_ui);
        std::ptr::write(&mut editor, saved_editor);
        std::ptr::write(&mut config, saved_config);
        std::ptr::write(&mut cursor, saved_cursor);
        std::ptr::write(&mut mouse, saved_mouse);
        (video.showFPSCounter, video.fullscreen, video.windowHidden, video.vblankHpc) = saved_video;
        video.frameBuffer = saved_fb;
    }
}

/// The crash handler is installed for SIGILL, SIGABRT, SIGFPE and SIGSEGV
/// only; the C's `sigaction(SIGILL | SIGABRT | SIGFPE | SIGSEGV, ...)` (signal
/// 15) also caught SIGTERM, so the first SIGTERM didn't end the program.
/// (Each side runs in a child process.)
#[test]
fn crash_handler_leaves_sigterm_alone() {
    unsafe {
        let run = |rust: bool| -> c_int {
            let pid = fork();
            assert!(pid >= 0);
            if pid == 0 {
                if rust {
                    setupCrashHandler();
                } else {
                    ref_setupCrashHandler();
                }
                // the handlers as installed
                let mut handled = 0;
                for (bit, sig) in [libc::SIGILL, libc::SIGABRT, libc::SIGFPE, libc::SIGSEGV].into_iter().enumerate() {
                    let mut old: libc::sigaction = std::mem::zeroed();
                    libc::sigaction(sig, std::ptr::null(), &mut old);
                    if old.sa_sigaction != libc::SIG_DFL {
                        handled |= 1 << bit;
                    }
                }
                if handled != 0xF {
                    _exit(10 + handled);
                }
                raise(libc::SIGTERM);
                _exit(0); // (SIGTERM didn't end it)
            }
            let mut status = 0;
            waitpid(pid, &mut status, 0);
            status
        };

        let c = run(false);
        let rust = run(true);
        assert!(libc::WIFEXITED(c) && libc::WEXITSTATUS(c) == 0, "the C survived SIGTERM (status {c:#x})");
        assert!(libc::WIFSIGNALED(rust) && libc::WTERMSIG(rust) == libc::SIGTERM, "SIGTERM ends the program (status {rust:#x})");
    }
}
