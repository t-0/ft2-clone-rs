//! Shared by the differential tests of the input handlers (keyboard,
//! events), which dispatch into nearly every module: each step forks, the
//! child runs the C and sends back a hashed snapshot of the program state,
//! the parent runs the Rust on the identical memory and compares
//! (`fork_compare()`), so nothing has to be saved and restored. Also random
//! songs, instruments, screens and modifiers, and the scripted event queue.

#![allow(static_mut_refs, non_snake_case, clippy::needless_range_loop, dead_code)]

use std::collections::VecDeque;
use std::ffi::{c_char, c_int, c_void, CStr};

use crate::ft2_bmp::loadBMPs;
use crate::ft2_config::config;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_keyboard::*;
use crate::ft2_mouse::mouse;
use crate::ft2_pattern_draw::updatePattFontPtrs;
use crate::ft2_pattern_ed::pattMark;
use crate::ft2_replayer::*;
use crate::ft2_sample_ed::{allocateSmpData, fixSample};
use crate::ft2_structs::{cursor, editor, ui};
use crate::ft2_video::{setupSprites, video, PAL_NUM};
use crate::widgets::checkboxes::checkBoxes;
use crate::widgets::pushbuttons::pushButtons;
use crate::widgets::radiobuttons::radioButtons;
use crate::widgets::scrollbars::{initializeScrollBars, scrollBars};
use crate::widgets::sysreqs::{SDL_EVENT_KEY_SYM_OFFSET, SDL_KEYDOWN, TEST_POLL_EVENT, TEST_THREADSAFE_LOG};
use crate::widgets::textboxes::textBoxes;

pub(crate) const FB_LEN: usize = SCREEN_W * SCREEN_H;
pub(crate) const SDL_EVENT_SIZE: usize = 56;
const PATT_BYTES: usize = MAX_PATT_LEN * TRACK_WIDTH;

extern "C" {
    fn SDL_Init(flags: u32) -> c_int;
    fn malloc(size: usize) -> *mut c_void;
    fn setupDiskOp() -> bool;

    fn fork() -> c_int;
    fn pipe(fds: *mut c_int) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, n: usize) -> isize;
    fn write(fd: c_int, buf: *const c_void, n: usize) -> isize;
    fn close(fd: c_int) -> c_int;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn _exit(code: c_int) -> !;
}

const MASK: i32 = 1 << 30; // SDLK_SCANCODE_MASK

/* -------------------------------- keys --------------------------------- */

/// (scancode, keycode) of every key the handlers look at.
pub(crate) fn keys() -> Vec<(i32, i32)> {
    let mut k = Vec::new();
    for i in 0..26 {
        k.push((4 + i, b'a' as i32 + i)); // letters
    }
    for i in 0..9 {
        k.push((30 + i, b'1' as i32 + i)); // digits
    }
    k.push((39, b'0' as i32));
    for (s, c) in [
        (40, 13), (41, 27), (42, 8), (43, 9), (44, 32), (45, b'-' as i32), (46, b'=' as i32), (47, b'[' as i32),
        (48, b']' as i32), (49, b'\\' as i32), (51, b';' as i32), (52, b'\'' as i32), (53, b'`' as i32), (54, b',' as i32),
        (55, b'.' as i32), (56, b'/' as i32), (100, b'<' as i32), (76, 127),
    ] {
        k.push((s, c));
    }
    // the keys whose keycode is the scancode with the mask: CapsLock, F1..F12,
    // Insert/Home/PageUp/End/PageDown, the arrows, the numpad
    for s in [57].into_iter().chain(58..=69).chain([73, 74, 75, 77, 78, 79, 80, 81, 82]).chain(83..=99) {
        k.push((s, MASK | s));
    }
    k.push((0, 0)); // SDLK_UNKNOWN
    k
}

/// Whether the key press can't be tried here (see the module comment).
pub(crate) unsafe fn excluded(scan: i32, key: i32) -> bool {
    let (ctrl, alt, shift) = (keyb.leftCtrlPressed, keyb.leftAltPressed, keyb.leftShiftPressed);
    let modified = keyb.keyModifierDown;
    // (the dispatch only reaches these when no earlier handler takes the key)
    let toPlay = [SDLK_RSHIFT, SDLK_RCTRL, SDLK_RGUI, SDLK_RALT, SDLK_MODE].contains(&key);
    let fullscreen = modified && (key == SDLK_RETURN || key == SDLK_KP_ENTER) && alt && !ctrl
        || cfg!(target_os = "macos") && modified && key == SDLK_f && keyb.leftCommandPressed && ctrl;
    let playFromRow = modified && ctrl && (SDLK_F9..=SDLK_F12).contains(&key);
    let diskOp = modified && ctrl && key == SDLK_d && !alt || key == SDLK_BACKSPACE && ui.diskOpShown;
    let _ = (scan, shift);
    toPlay || fullscreen || playFromRow || diskOp
}

/* --------------------------- the event queue --------------------------- */

/// The scripted SDL events (SDL_PollEvent() and the dialogs' input).
pub(crate) static mut QUEUE: VecDeque<[u8; SDL_EVENT_SIZE]> = VecDeque::new();

/// A key press event.
pub(crate) fn key_event(sym: i32) -> [u8; SDL_EVENT_SIZE] {
    let mut e = [0u8; SDL_EVENT_SIZE];
    e[..4].copy_from_slice(&SDL_KEYDOWN.to_ne_bytes());
    e[SDL_EVENT_KEY_SYM_OFFSET..SDL_EVENT_KEY_SYM_OFFSET + 4].copy_from_slice(&sym.to_ne_bytes());
    e
}

/// The synthetic Esc presses given this step (see poll()).
pub(crate) static mut ESCAPES: u32 = 0;

/// The next scripted event; when there's none, Esc while a dialog is open
/// (so it closes), else no event.
pub(crate) unsafe fn poll(ev: *mut u8) -> c_int {
    let e = match QUEUE.pop_front() {
        Some(e) => e,
        // (at most 100 per step: the event loop drops input while busy)
        None if ui.sysReqShown && ESCAPES < 100 => {
            ESCAPES += 1;
            key_event(SDLK_ESCAPE)
        }
        None => return 0,
    };
    std::ptr::copy_nonoverlapping(e.as_ptr(), ev, SDL_EVENT_SIZE);
    1
}

/// Threads run inline.
unsafe fn run_inline(f: unsafe fn()) {
    f();
}

/// xorshift64*, deterministic
pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    pub(crate) fn chance(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
    pub(crate) fn of<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as u64) as usize]
    }
}

pub(crate) fn bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}


/* ----------------------------- the state ------------------------------- */

pub(crate) unsafe fn install_song(r: &mut Rng) {
    freeAllPatterns();
    patternNumRows = [64; MAX_PATTERNS];
    song.numChannels = 2 * (1 + r.below(16) as i32);
    for p in 0..10usize {
        patternNumRows[p] = r.of(&[1, 16, 64, 64, 64, 200, 256]);
        if r.chance(3) {
            continue;
        }
        pattern[p] = malloc(PATT_BYTES + 16) as *mut Note;
        std::ptr::write_bytes(pattern[p] as *mut u8, 0, PATT_BYTES + 16);
        for i in 0..PATT_BYTES / 5 {
            if r.chance(4) {
                *pattern[p].add(i) = Note {
                    note: r.below(98) as u8,
                    instr: r.below(12) as u8,
                    vol: r.below(256) as u8,
                    efx: r.below(36) as u8,
                    efxData: r.below(256) as u8,
                };
            }
        }
    }
    song.songLength = 1 + r.below(12) as u16;
    for o in song.orders.iter_mut() {
        *o = r.below(10) as u8;
    }
    song.songPos = r.below(song.songLength as u64) as i16;
    song.pattNum = song.orders[song.songPos as usize] as i16;
    song.currNumRows = patternNumRows[song.pattNum as usize];
    song.row = r.below(song.currNumRows as u64) as i16;

    freeAllInstr();
    for i in 1..8usize {
        if r.chance(4) {
            continue;
        }
        assert!(allocateInstr(i as i16));
        for k in 0..r.below(23) as usize {
            song.instrName[i][k] = (b'A' + ((i + k) % 26) as u8) as c_char;
        }
        for j in 0..3 {
            if r.chance(2) {
                let s = &mut (*instr[i]).smp[j];
                let len = 1 + r.below(800) as i32;
                let b16 = r.chance(2);
                assert!(allocateSmpData(s, len, b16));
                for k in 0..(len << b16 as i32) as usize {
                    *s.dataPtr.add(k) = r.next() as i8;
                }
                s.length = len;
                s.volume = 64;
                s.flags = if b16 { SAMPLE_16BIT } else { 0 };
                if r.chance(2) {
                    s.flags |= LOOP_FORWARD;
                    s.loopStart = r.below(len as u64) as i32;
                    s.loopLength = 1 + r.below((len - s.loopStart) as u64) as i32;
                }
                fixSample(s);
            }
        }
    }
}

pub(crate) unsafe fn random_state(r: &mut Rng) {
    crate::test_support::zero_ui();
    editor.editPattern = r.below(10) as u16;
    editor.row = r.below(patternNumRows[editor.editPattern as usize] as u64) as i16;
    editor.songPos = song.songPos;
    editor.curInstr = r.below(9) as u8;
    editor.srcInstr = 1 + r.below(8) as u8;
    editor.curSmp = r.below(4) as u8;
    editor.curOctave = r.below(7) as u8;
    editor.editRowSkip = r.below(17) as u8;
    // (banks 9..16 are the swapped ones)
    editor.instrBankSwapped = r.chance(2);
    editor.instrBankOffset = if editor.instrBankSwapped { 64 } else { 0 } + r.below(8) as u8 * 8;
    editor.ptnJumpPos = [r.below(256) as u8, r.below(64) as u8, 0, r.below(300) as u8];
    editor.NI_Play = false;
    editor.editTextFlag = false;
    editor.currConfigScreen = r.below(4) as u8;
    editor.smpEd_NoteNr = 1 + r.below(96) as u8;
    playMode = r.of(&[PLAYMODE_IDLE, PLAYMODE_IDLE, PLAYMODE_EDIT]);
    songPlaying = false;

    config.masterVol = r.of(&[0, 10, 16, 128, 240, 250, 256]);
    config.ptnStretch = r.below(2) as u8;
    config.smpCutToBuffer = r.below(2) as u8;
    config.recRelease = r.below(2) as u8;
    config.multiRec = r.below(2) as u8;

    ui.maxVisibleChannels = crate::ft2_pattern_ed::getMaxVisibleChannels();
    ui.numChannelsShown = (song.numChannels as u8).min(ui.maxVisibleChannels);
    ui.pattChanScrollShown = song.numChannels > ui.maxVisibleChannels as i32;
    ui.instrSwitcherShown = true;
    ui.scopesShown = true;
    match r.below(10) {
        0 => ui.sampleEditorShown = true,
        1 => ui.instEditorShown = true,
        2 => ui.extendedPatternEditor = true,
        3 => ui.configScreenShown = true,
        4 => ui.aboutScreenShown = true,
        5 => ui.sampleEditorShown = r.chance(2),
        _ => ui.patternEditorShown = true,
    }
    if r.chance(6) {
        ui.transposeShown = true;
    } else if r.chance(6) {
        ui.advEditShown = true;
    }
    crate::ft2_pattern_ed::updatePatternWidth();

    cursor.ch = r.below(song.numChannels as u64) as u8;
    cursor.object = r.below(8) as i8;
    let rows = patternNumRows[editor.editPattern as usize];
    pattMark = if r.chance(3) {
        crate::ft2_pattern_draw::PattMark::default()
    } else {
        let y = r.below(rows as u64) as i16;
        crate::ft2_pattern_draw::PattMark { markX1: 0, markX2: cursor.ch as i16, markY1: y, markY2: rows.min(y + 8) }
    };
    crate::ft2_sample_ed::smpEd_Rx1 = 0;
    crate::ft2_sample_ed::smpEd_Rx2 = 0;
    crate::ft2_sample_ed::updateSampleEditorSample();

    random_keyb(r);
    keyb.keyRepeat = r.below(2) as u8;
    keyb.numPadPlusPressed = r.chance(6);
    keyb.ignoreCurrKeyUp = r.chance(5);
    keyb.ignoreNoteEnterKey = r.chance(5);
    mouse.x = r.below(640) as i32;
    mouse.y = r.below(400) as i32;
    crate::widgets::textboxes::updateTextBoxPointers();
}

/// Random modifiers (as readKeyModifiers() leaves them).
pub(crate) unsafe fn random_keyb(r: &mut Rng) {
    keyb.leftShiftPressed = r.chance(3);
    keyb.leftCtrlPressed = r.chance(3);
    keyb.leftAltPressed = r.chance(3);
    keyb.leftCommandPressed = cfg!(target_os = "macos") && r.chance(5);
    keyb.keyModifierDown = keyb.leftShiftPressed || keyb.leftCtrlPressed || keyb.leftAltPressed || keyb.leftCommandPressed;
}

/* ------------------------------ snapshots ------------------------------ */

pub(crate) const SECTIONS: &[&str] = &[
    "patterns", "patternNumRows", "song", "instruments", "editor", "ui", "config", "cursor", "keyb", "mouse", "pattMark",
    "pushButtons", "radioButtons", "checkBoxes", "scrollBars", "textBoxes", "play", "video", "edit statics",
    "pattern_ed statics", "sample_ed statics", "messages", "events", "Disk Op statics", "features statics", "framebuffer",
];

fn fnv(h: &mut u64, b: &[u8]) {
    for &x in b {
        *h = (*h ^ x as u64).wrapping_mul(0x100000001b3);
    }
}

fn hash_of(b: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325;
    fnv(&mut h, b);
    h
}

unsafe fn c_text(p: *const c_char) -> Vec<u8> {
    if p.is_null() {
        Vec::new()
    } else {
        CStr::from_ptr(p).to_bytes().to_vec()
    }
}

/// The program state, one hash per SECTIONS entry.
pub(crate) unsafe fn snapshot(ret: i64) -> Vec<u64> {
    let mut out = Vec::new();

    let mut h = 0xcbf29ce484222325;
    for &p in pattern.iter() {
        if p.is_null() {
            fnv(&mut h, &[0]);
        } else {
            fnv(&mut h, std::slice::from_raw_parts(p as *const u8, PATT_BYTES));
        }
    }
    out.push(h);
    out.push(hash_of(bytes(&patternNumRows)));
    out.push(hash_of(bytes(&song)));

    let mut h = 0xcbf29ce484222325;
    for &ins in instr.iter() {
        if ins.is_null() {
            fnv(&mut h, &[0]);
            continue;
        }
        for s in (*ins).smp.iter() {
            let mut c = *s;
            c.dataPtr = std::ptr::null_mut();
            c.origDataPtr = std::ptr::null_mut();
            fnv(&mut h, bytes(&c));
            if !s.dataPtr.is_null() {
                let n = s.length.max(0) as usize * if s.flags & SAMPLE_16BIT != 0 { 2 } else { 1 };
                fnv(&mut h, std::slice::from_raw_parts(s.dataPtr as *const u8, n));
            }
        }
        let mut hdr = *ins;
        for s in hdr.smp.iter_mut() {
            *s = std::mem::zeroed();
        }
        fnv(&mut h, bytes(&hdr));
    }
    out.push(h);

    out.push(hash_of(bytes(&editor)));
    out.push(hash_of(bytes(&ui)));
    out.push(hash_of(bytes(&config)));
    out.push(hash_of(bytes(&cursor)));
    out.push(hash_of(bytes(&keyb)));
    out.push(hash_of(bytes(&mouse)));
    out.push(hash_of(bytes(&pattMark)));

    // (captions by text: the C and Rust literals differ)
    let mut h = 0xcbf29ce484222325;
    let mut p = std::ptr::read(&pushButtons);
    for b in p.iter_mut() {
        fnv(&mut h, &c_text(b.caption));
        fnv(&mut h, &c_text(b.caption2));
        b.caption = std::ptr::null_mut();
        b.caption2 = std::ptr::null_mut();
    }
    fnv(&mut h, bytes(&p));
    out.push(h);
    out.push(hash_of(bytes(&radioButtons)));
    out.push(hash_of(bytes(&checkBoxes)));
    out.push(hash_of(bytes(&scrollBars)));
    let mut t = std::ptr::read(&textBoxes);
    // (inputBox()'s text box 0 is left pointing at its own buffers)
    t[0].textPtr = std::ptr::null_mut();
    t[0].renderBuf = std::ptr::null_mut();
    for tb in t.iter_mut() {
        let ptr = tb.textPtr as usize;
        for (i, &ins) in instr.iter().enumerate() {
            let base = ins as usize;
            if !ins.is_null() && ptr >= base && ptr < base + std::mem::size_of::<Instr>() {
                tb.textPtr = ((1usize << 40) | (i << 20) | (ptr - base)) as *mut c_char;
            }
        }
    }
    out.push(hash_of(bytes(&t)));

    out.push(hash_of(&[playMode as u8, songPlaying as u8, ret as u8]));
    out.push(hash_of(&[video.showFPSCounter as u8, video.fullscreen as u8]));
    out.push(hash_of(crate::ft2_edit::test_dump().as_bytes()));
    out.push(hash_of(crate::ft2_pattern_ed::test_dump().as_bytes()));

    let sp = crate::ft2_sample_ed::test_static_ptrs();
    let mut h = 0xcbf29ce484222325;
    for k in [5usize, 6, 7, 8, 9, 10, 11, 12, 13, 19, 20, 25, 26] {
        fnv(&mut h, &(*(sp[k] as *const i32)).to_ne_bytes());
    }
    let buf = *(sp[1] as *const *mut i8);
    if !buf.is_null() {
        let n = (*(sp[8] as *const i32)).max(0) as usize * if *(sp[9] as *const i32) == 16 { 2 } else { 1 };
        fnv(&mut h, std::slice::from_raw_parts(buf as *const u8, n));
    }
    out.push(h);

    let msgs = std::mem::take(&mut *TEST_THREADSAFE_LOG.lock().unwrap_or_else(|e| e.into_inner()));
    out.push(hash_of(msgs.join("\n").as_bytes()));
    // (the frame timer by whether it was reset: its end time comes from the clock)
    let hpc = &video.vblankHpc;
    let ob = &crate::widgets::sysreqs::okBoxData;
    out.push(hash_of(&[
        video.windowHidden as u8,
        (hpc.endTimeInt != 0) as u8,
        hpc.endTimeFrac as u8,
        ob.active as u8,
        ob.returnData as u8,
        (crate::ft2_midi::midi.currMIDIVibDepth >> 9) as u8,
    ]));
    out.push(hash_of(crate::ft2_diskop::test_dump().as_bytes()));
    out.push(hash_of(crate::ft2_sample_ed_features::test_dump().as_bytes()));
    out.push(hash_of(std::slice::from_raw_parts(video.frameBuffer as *const u8, FB_LEN * 4)));
    out
}


/* ------------------------------ forking -------------------------------- */

/// Runs `run(false)` (the C) in a forked child and `run(true)` (the Rust)
/// here, from identical memory: the two snapshots, or the C side's death.
pub(crate) unsafe fn fork_compare(run: impl Fn(bool) -> i64) -> Result<(Vec<u64>, Vec<u64>), String> {
    ESCAPES = 0;
    let mut fds = [0 as c_int; 2];
    assert_eq!(pipe(fds.as_mut_ptr()), 0);
    let pid = fork();
    assert!(pid >= 0, "fork failed");
    if pid == 0 {
        // the child: the C handler
        close(fds[0]);
        let ret = run(false);
        let snap = snapshot(ret);
        let b: Vec<u8> = snap.iter().flat_map(|h| h.to_ne_bytes()).collect();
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
    let ret = run(true);
    let rust = snapshot(ret);

    let mut b = Vec::new();
    let mut chunk = [0u8; 4096];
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
    if b.len() != SECTIONS.len() * 8 {
        return Err(format!("the C side died (status {status:#x})"));
    }
    let c = b.chunks(8).map(|x| u64::from_ne_bytes(x.try_into().unwrap())).collect();
    Ok((c, rust))
}

/// The common setup (the frame buffer, bitmaps, replayer, widgets, Disk Op,
/// the file name buffers, the dialog and thread hooks).
pub(crate) unsafe fn setup(fb: &mut [u32]) {
    assert_eq!(SDL_Init(0x4000), 0);
    assert!(loadBMPs());
    assert!(setupSprites());
    updatePattFontPtrs();
    video.frameBuffer = fb.as_mut_ptr();
    for i in 0..PAL_NUM {
        video.palette[i] = ((i as u32) << 24) | (0x10101 * i as u32);
    }
    if instr[0].is_null() {
        assert!(setupReplayer());
    }
    resetChannels();
    initializeScrollBars();
    assert!(setupDiskOp());
    static mut NAMES: [[c_char; 4096]; 2] = [[0; 4096]; 2];
    editor.tmpFilenameU = NAMES[0].as_mut_ptr() as _;
    editor.tmpInstrFilenameU = NAMES[1].as_mut_ptr() as _;
    TEST_POLL_EVENT = Some(poll);
    crate::ft2_sample_ed_features::TEST_SPAWN = Some(run_inline);
}
