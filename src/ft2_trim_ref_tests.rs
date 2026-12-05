//! Differential test: the Trim screen (`ft2_trim.rs`) against the original
//! `ft2_trim.c` (the "trim" reference group, own statics). Each session
//! builds the same random song for both sides (patterns with gaps, empty and
//! unallocated ones, odd lengths, data in hidden channels; instruments with
//! gaps, name-only ones, up to 16 samples of 8/16-bit data with loops and
//! random note->sample tables; an order list that also points at missing
//! patterns), then runs the same random steps on each: the option check
//! boxes, initial flags, show/hide/toggle, reset, Calculate, and Trim
//! (confirmed or not; run on its thread, then trimThreadDone() as the main
//! loop does). After every step the statics, the whole song (patterns,
//! instruments, sample data, names, order list), editor/ui/cursor state,
//! the screen and the widgets must match. Plus formatBytes() for sizes
//! around every unit boundary and every rounding tie.
//!
//! The C maps order list entries that point at an empty pattern above the
//! last non-empty one through stale table entries when it removes unused
//! patterns (see C_BUGS.md); the sessions point such entries at a lower
//! pattern before running, and `trim_keeps_orders_of_empty_patterns` checks
//! the fixed behaviour on the Rust side.

#![allow(static_mut_refs, non_snake_case)]

use std::ffi::{c_char, c_int, CStr};
use std::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use std::time::{Duration, Instant};

use crate::ft2_bmp::loadBMPs;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_keyboard::{SDLK_ESCAPE, SDLK_RETURN};
use crate::ft2_mouse::{mouse, mouseAnimOff, OBJECT_ID_NONE, OBJECT_NONE};
use crate::ft2_pattern_draw::updatePattFontPtrs;
use crate::ft2_replayer::*;
use crate::ft2_structs::{cursor, editor, ui};
use crate::ft2_trim::*;
use crate::ft2_video::{setupSprites, video, PAL_NUM};
use crate::widgets::checkboxes::checkBoxes;
use crate::widgets::pushbuttons::pushButtons;
use crate::widgets::radiobuttons::radioButtons;
use crate::widgets::scrollbars::{initializeScrollBars, scrollBars};
use crate::widgets::sysreqs::{SDL_EVENT_KEY_SYM_OFFSET, SDL_KEYDOWN, TEST_POLL_EVENT};
use crate::widgets::textboxes::{textBoxes, updateTextBoxPointers};

const FB_LEN: usize = SCREEN_W * SCREEN_H;
const SDL_EVENT_SIZE: usize = 56;

extern "C" {
    fn ref_trimDump() -> *const c_char;
    fn ref_formatBytes(bytes: u64, roundUp: bool) -> *const c_char;
    fn ref_drawTrimScreen();
    fn ref_hideTrimScreen();
    fn ref_showTrimScreen();
    fn ref_toggleTrimScreen();
    fn ref_setInitialTrimFlags();
    fn ref_trimThreadDone();
    fn ref_resetTrimSizes();
    fn ref_cbTrimUnusedPatt();
    fn ref_cbTrimUnusedInst();
    fn ref_cbTrimUnusedSamp();
    fn ref_cbTrimUnusedChans();
    fn ref_cbTrimUnusedSmpData();
    fn ref_cbTrimSmpsTo8Bit();
    fn ref_pbTrimCalc();
    fn ref_pbTrimDoTrim();

    fn SDL_Init(flags: u32) -> c_int;
    fn allocateSmpData(s: *mut Sample, length: i32, sample16Bit: bool) -> bool;
    fn fixSample(s: *mut Sample);
    fn allocatePattern(pattNum: u16) -> bool;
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
    fn chance(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
}

fn bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

unsafe fn copy_into<T>(dst: &mut T, src: &[u8]) {
    std::ptr::copy_nonoverlapping(src.as_ptr(), dst as *mut T as *mut u8, std::mem::size_of::<T>());
}

/// The answer to the next dialog (Return = Yes, else Esc = No).
static mut ANSWER: i32 = 0;

unsafe fn poll(ev: *mut u8) -> c_int {
    let mut e = [0u8; SDL_EVENT_SIZE];
    e[..4].copy_from_slice(&SDL_KEYDOWN.to_ne_bytes());
    let sym = if ANSWER != 0 { std::mem::replace(&mut ANSWER, 0) } else { SDLK_ESCAPE };
    e[SDL_EVENT_KEY_SYM_OFFSET..SDL_EVENT_KEY_SYM_OFFSET + 4].copy_from_slice(&sym.to_ne_bytes());
    std::ptr::copy_nonoverlapping(e.as_ptr(), ev, SDL_EVENT_SIZE);
    1
}

/* ------------------------------ the song ------------------------------- */

unsafe fn random_sample(r: &mut Rng, s: &mut Sample) {
    let is16 = r.chance(2);
    let len = match r.below(6) {
        0 => 1 + r.below(4) as i32,
        1 => 3000 + r.below(3000) as i32,
        _ => 10 + r.below(500) as i32,
    };
    assert!(allocateSmpData(s, len, is16));
    for j in 0..len as usize {
        let v = r.next() as i16;
        if is16 {
            *(s.dataPtr as *mut i16).add(j) = v;
        } else {
            *s.dataPtr.add(j) = (v >> 8) as i8;
        }
    }
    s.length = len;
    s.volume = r.below(65) as u8;
    s.panning = r.below(256) as u8;
    s.relativeNote = r.below(48) as i8 - 24;
    s.finetune = r.next() as i8;
    s.flags = if is16 { SAMPLE_16BIT } else { 0 };
    if !r.chance(3) {
        s.flags |= 1 + r.below(2) as u8; // forward or ping-pong loop
        s.loopStart = r.below(len as u64) as i32;
        s.loopLength = 1 + r.below((len - s.loopStart) as u64) as i32;
        if r.chance(5) {
            s.loopLength = len - s.loopStart; // (nothing after the loop)
        }
    }
    fixSample(s);
}

fn set_name(name: &mut [c_char; 23], r: &mut Rng, prefix: &str) {
    *name = [0; 23];
    let text = format!("{prefix}{}", r.below(100000));
    for (d, b) in name.iter_mut().zip(text.bytes().take(22)) {
        *d = b as c_char;
    }
}

/// A random song (everything a trim looks at).
unsafe fn install_song(seed: u64) {
    let mut r = Rng(seed);

    freeAllInstr();
    freeAllPatterns();
    patternNumRows = [64; MAX_PATTERNS];
    for n in song.instrName.iter_mut() {
        *n = [0; 23];
    }

    // instruments
    let maxInstr = 1 + { let m = if r.chance(4) { 128 } else { 24 }; r.below(m) } as usize;
    for i in 1..=maxInstr {
        match r.below(6) {
            0 => continue,
            1 => {
                set_name(&mut song.instrName[i], &mut r, "name only "); // (no instrument)
                continue;
            }
            _ => {}
        }
        assert!(allocateInstr(i as i16));
        let ins = &mut *instr[i];
        if !r.chance(3) {
            set_name(&mut song.instrName[i], &mut r, "ins ");
        }
        let numSmps = r.below(17) as usize;
        for j in 0..numSmps {
            let s = &mut ins.smp[j];
            match r.below(8) {
                0 => {} // empty slot
                1 => set_name(&mut s.name, &mut r, "no data "),
                _ => {
                    random_sample(&mut r, s);
                    if r.chance(2) {
                        set_name(&mut s.name, &mut r, "smp ");
                    }
                }
            }
        }
        // note->sample table: a random subset of the samples (sometimes
        // empty slots too)
        let pick = 1 + r.below(numSmps.max(1) as u64 + 2) as u8;
        for n in ins.note2SampleLUT.iter_mut() {
            *n = r.below(pick as u64).min(15) as u8;
        }
    }

    // patterns
    song.numChannels = 2 * (1 + r.below(16) as i32);
    let maxPatt = 1 + { let m = if r.chance(5) { 256 } else { 30 }; r.below(m) } as usize;
    for p in 0..maxPatt {
        if r.chance(4) {
            if r.chance(2) {
                patternNumRows[p] = 1 + r.below(256) as i16; // (unallocated, odd length)
            }
            continue;
        }
        assert!(allocatePattern(p as u16));
        patternNumRows[p] = match r.below(4) {
            0 => 1 + r.below(256) as i16,
            1 => 256,
            _ => 64,
        };
        if r.chance(6) {
            continue; // allocated but empty
        }
        let used = 1 + r.below(song.numChannels as u64) as usize;
        let density = 1 + r.below(8);
        for row in 0..patternNumRows[p] as usize {
            for ch in 0..MAX_CHANNELS {
                let hidden = ch >= song.numChannels as usize;
                if (ch >= used && !(hidden && r.chance(200))) || r.below(10) >= density {
                    continue;
                }
                let n = &mut *pattern[p].add(row * MAX_CHANNELS + ch);
                // each field on its own (any combination, all five too)
                if r.chance(2) {
                    n.note = 1 + r.below(97) as u8;
                }
                if r.chance(2) {
                    n.instr = if r.chance(8) { r.below(256) as u8 } else { r.below(maxInstr as u64 + 2) as u8 };
                }
                if r.chance(3) {
                    n.vol = 0x10 + r.below(0xF0) as u8;
                }
                if r.chance(3) {
                    n.efx = 1 + r.below(35) as u8;
                }
                if r.chance(3) {
                    n.efxData = 1 + r.below(255) as u8;
                }
            }
        }
    }

    // order list (sometimes past the patterns: those are empty)
    song.songLength = 1 + { let m = if r.chance(4) { 256 } else { 40 }; r.below(m) } as u16;
    for o in song.orders.iter_mut() {
        *o = if r.chance(20) { r.below(256) as u8 } else { r.below(maxPatt as u64 + 3) as u8 };
    }
    song.songPos = r.below(song.songLength as u64) as i16;
    song.row = 0;
    song.isModified = false;
    editor.curInstr = r.below(maxInstr as u64 + 1) as u8;
    editor.curSmp = r.below(16) as u8;
    playMode = PLAYMODE_IDLE;
    songPlaying = false;
    setSongPos(song.songPos, 0, RESET_SONG_TICK);
}

/// The number of patterns a trim looks at (up to the last non-empty one).
unsafe fn last_used_pattern() -> usize {
    (0..MAX_PATTERNS).rev().find(|&p| !patternEmpty(p as u16)).map_or(0, |p| p + 1)
}

/// Points order list entries at empty patterns above the last non-empty one
/// at a lower pattern instead (where the C maps them through stale entries).
unsafe fn avoid_stale_orders() -> usize {
    let ap = last_used_pattern();
    let mut n = 0;
    for i in 0..song.songLength as usize {
        if song.orders[i] as usize >= ap {
            song.orders[i] = (i % ap.max(1)) as u8;
            n += 1;
        }
    }
    n
}

/* ------------------------------ snapshots ------------------------------ */

/// A sample without its data pointers (and without the backed-up samples
/// past the sample end, which are uninitialized padding), plus its data.
unsafe fn sample_view(s: &Sample) -> (Vec<u8>, Option<Vec<u8>>) {
    let mut c = *s;
    c.dataPtr = std::ptr::null_mut();
    c.origDataPtr = std::ptr::null_mut();
    for (i, f) in c.fixedSmp.iter_mut().enumerate() {
        if c.fixedPos as i64 + i as i64 >= c.length as i64 {
            *f = 0;
        }
    }
    let data = (!s.dataPtr.is_null()).then(|| {
        let n = if s.flags & SAMPLE_16BIT != 0 { s.length.max(0) as usize * 2 } else { s.length.max(0) as usize };
        std::slice::from_raw_parts(s.dataPtr as *const u8, n).to_vec()
    });
    (bytes(&c).to_vec(), data)
}

#[derive(PartialEq)]
struct Snap {
    dump: String,
    song: Vec<u8>,
    rows: Vec<u8>,
    patterns: Vec<Option<Vec<u8>>>,
    instrs: Vec<Option<(Vec<u8>, Vec<(Vec<u8>, Option<Vec<u8>>)>)>>,
    editor: Vec<u8>,
    ui: Vec<u8>,
    cursor: Vec<u8>,
    widgets: Vec<u8>,
    fb: Vec<u32>,
}

unsafe fn snap(rust: bool, fb: &[u32]) -> Snap {
    let dump = if rust { test_dump() } else { CStr::from_ptr(ref_trimDump()).to_string_lossy().into_owned() };
    Snap {
        dump,
        song: bytes(&song).to_vec(),
        rows: bytes(&patternNumRows).to_vec(),
        patterns: pattern
            .iter()
            .map(|&p| (!p.is_null()).then(|| std::slice::from_raw_parts(p as *const u8, MAX_PATT_LEN * TRACK_WIDTH).to_vec()))
            .collect(),
        instrs: instr
            .iter()
            .map(|&ins| {
                (!ins.is_null()).then(|| {
                    let mut c = *ins;
                    for s in c.smp.iter_mut() {
                        *s = std::mem::zeroed();
                    }
                    (bytes(&c).to_vec(), (*ins).smp.iter().map(|s| sample_view(s)).collect())
                })
            })
            .collect(),
        editor: bytes(&editor).to_vec(),
        ui: bytes(&ui).to_vec(),
        cursor: bytes(&cursor).to_vec(),
        widgets: {
            // (text pointers into instruments: as instrument number + offset)
            let mut t = std::ptr::read(&textBoxes);
            for tb in t.iter_mut() {
                let p = tb.textPtr as usize;
                for (i, &ins) in instr.iter().enumerate() {
                    let base = ins as usize;
                    if !ins.is_null() && p >= base && p < base + std::mem::size_of::<Instr>() {
                        tb.textPtr = ((1usize << 40) | (i << 20) | (p - base)) as *mut c_char;
                    }
                }
            }
            [bytes(&pushButtons), bytes(&radioButtons), bytes(&checkBoxes), bytes(&scrollBars), bytes(&t)].concat()
        },
        fb: fb.to_vec(),
    }
}

fn describe(c: &Snap, r: &Snap) -> String {
    let mut d = Vec::new();
    if c.dump != r.dump {
        d.push(format!("statics: C {} / Rust {}", c.dump, r.dump));
    }
    if c.song != r.song {
        let i = (0..c.song.len()).find(|&i| c.song[i] != r.song[i]).unwrap();
        d.push(format!("song (byte {i})"));
    }
    if c.rows != r.rows {
        d.push("pattern lengths".into());
    }
    if let Some(p) = (0..MAX_PATTERNS).find(|&p| c.patterns[p] != r.patterns[p]) {
        d.push(format!("pattern {p}"));
    }
    if let Some(i) = (0..c.instrs.len()).find(|&i| c.instrs[i] != r.instrs[i]) {
        let what = match (&c.instrs[i], &r.instrs[i]) {
            (Some(a), Some(b)) if a.0 != b.0 => "header".to_string(),
            (Some(a), Some(b)) => {
                let j = (0..16).find(|&j| a.1[j] != b.1[j]).unwrap();
                if a.1[j].0 != b.1[j].0 { format!("sample {j} header") } else { format!("sample {j} data") }
            }
            (a, b) => format!("C {} / Rust {}", a.is_some(), b.is_some()),
        };
        d.push(format!("instrument {i} ({what})"));
    }
    if c.editor != r.editor {
        d.push("editor".into());
    }
    if c.ui != r.ui {
        d.push("ui".into());
    }
    if c.cursor != r.cursor {
        d.push("cursor".into());
    }
    if c.widgets != r.widgets {
        d.push("widgets".into());
    }
    if c.fb != r.fb {
        let i = (0..FB_LEN).find(|&i| c.fb[i] != r.fb[i]).unwrap();
        d.push(format!("framebuffer at ({}, {})", i % SCREEN_W, i / SCREEN_W));
    }
    d.join(", ")
}

/* ------------------------------ the steps ------------------------------ */

#[derive(Clone, Copy, Debug)]
enum Op {
    Flag(u8),
    Initial,
    Show,
    Hide,
    Toggle,
    Draw,
    Reset,
    Calc,
    Trim { yes: bool },
}

/// Waits for the trim thread, then finishes like the main loop does.
unsafe fn finish_trim(rust: bool) -> bool {
    if !read_volatile(addr_of!(editor.busy)) {
        return false; // (not started)
    }
    let start = Instant::now();
    while !read_volatile(addr_of!(editor.trimThreadWasDone)) {
        assert!(start.elapsed() < Duration::from_secs(60), "trim thread didn't finish");
        std::thread::sleep(Duration::from_millis(1));
    }
    write_volatile(addr_of_mut!(editor.trimThreadWasDone), false);
    if rust {
        trimThreadDone();
    } else {
        ref_trimThreadDone();
    }
    // (the main loop's mouse handling)
    if read_volatile(addr_of!(ui.setMouseIdle)) {
        mouseAnimOff();
    }
    true
}

unsafe fn run_op(op: Op, rust: bool) -> bool {
    macro_rules! both {
        ($f:ident, $rf:ident) => {
            if rust { $f() } else { $rf() }
        };
    }
    match op {
        Op::Flag(f) => match f {
            0 => both!(cbTrimUnusedPatt, ref_cbTrimUnusedPatt),
            1 => both!(cbTrimUnusedInst, ref_cbTrimUnusedInst),
            2 => both!(cbTrimUnusedSamp, ref_cbTrimUnusedSamp),
            3 => both!(cbTrimUnusedChans, ref_cbTrimUnusedChans),
            4 => both!(cbTrimUnusedSmpData, ref_cbTrimUnusedSmpData),
            _ => both!(cbTrimSmpsTo8Bit, ref_cbTrimSmpsTo8Bit),
        },
        Op::Initial => both!(setInitialTrimFlags, ref_setInitialTrimFlags),
        Op::Show => both!(showTrimScreen, ref_showTrimScreen),
        Op::Hide => both!(hideTrimScreen, ref_hideTrimScreen),
        Op::Toggle => both!(toggleTrimScreen, ref_toggleTrimScreen),
        Op::Draw => both!(drawTrimScreen, ref_drawTrimScreen),
        Op::Reset => both!(resetTrimSizes, ref_resetTrimSizes),
        Op::Calc => both!(pbTrimCalc, ref_pbTrimCalc),
        Op::Trim { yes } => {
            ANSWER = if yes { SDLK_RETURN } else { SDLK_ESCAPE };
            both!(pbTrimDoTrim, ref_pbTrimDoTrim);
            ANSWER = 0;
            return finish_trim(rust);
        }
    }
    false
}

fn random_op(r: &mut Rng) -> Op {
    match r.below(20) {
        0..=4 => Op::Flag(r.below(6) as u8),
        5 => Op::Initial,
        6 | 7 => Op::Show,
        8 => Op::Hide,
        9 => Op::Toggle,
        10 => Op::Draw,
        11 => Op::Reset,
        12..=15 => Op::Calc,
        _ => Op::Trim { yes: !r.chance(5) },
    }
}

/// The screen/editor state each session starts from.
struct Baseline {
    fb: Vec<u32>,
    ui: Vec<u8>,
    editor: Vec<u8>,
    cursor: Vec<u8>,
    widgets: [Vec<u8>; 5],
}

unsafe fn save_baseline(fb: &[u32]) -> Baseline {
    Baseline {
        fb: fb.to_vec(),
        ui: bytes(&ui).to_vec(),
        editor: bytes(&editor).to_vec(),
        cursor: bytes(&cursor).to_vec(),
        widgets: [
            bytes(&pushButtons).to_vec(),
            bytes(&radioButtons).to_vec(),
            bytes(&checkBoxes).to_vec(),
            bytes(&scrollBars).to_vec(),
            bytes(&textBoxes).to_vec(),
        ],
    }
}

unsafe fn restore_baseline(b: &Baseline, fb: &mut [u32]) {
    fb.copy_from_slice(&b.fb);
    copy_into(&mut ui, &b.ui);
    copy_into(&mut editor, &b.editor);
    copy_into(&mut cursor, &b.cursor);
    copy_into(&mut pushButtons, &b.widgets[0]);
    copy_into(&mut radioButtons, &b.widgets[1]);
    copy_into(&mut checkBoxes, &b.widgets[2]);
    copy_into(&mut scrollBars, &b.widgets[3]);
    copy_into(&mut textBoxes, &b.widgets[4]);
    mouse.lastUsedObjectID = OBJECT_ID_NONE;
    mouse.lastUsedObjectType = OBJECT_NONE;
}

/// Random screen state for a session.
unsafe fn random_screen(r: &mut Rng) {
    crate::test_support::zero_ui();
    ui.patternEditorShown = !r.chance(4);
    ui.scopesShown = true;
    ui.instrSwitcherShown = r.chance(2);
    ui.extendedPatternEditor = r.chance(8);
    ui.maxVisibleChannels = [4, 6, 8, 12][r.below(4) as usize];
    ui.numChannelsShown = (song.numChannels as u8).min(ui.maxVisibleChannels);
    ui.channelOffset = r.below((song.numChannels as u64 + 1).saturating_sub(ui.numChannelsShown as u64).max(1)) as u8;
    cursor.ch = ui.channelOffset + r.below(ui.numChannelsShown as u64) as u8;
    cursor.object = 0;
}

unsafe fn setup(fb: &mut [u32]) {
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
    TEST_POLL_EVENT = Some(poll);
}

#[test]
fn trim_matches_c() {
    let _g = crate::test_support::lock_globals();
    let sessions: usize = std::env::var("FT2_TEST_TRIM_SESSIONS").ok().and_then(|v| v.parse().ok()).unwrap_or(2000);
    let verbose = std::env::var_os("FT2_TEST_VERBOSE").is_some();
    let mut r = Rng(0x7217_A5E5);

    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_ui = std::ptr::read(&ui);
        let saved_editor = std::ptr::read(&editor);
        setup(&mut fb);

        // the same flags on both sides
        setInitialTrimFlags();
        ref_setInitialTrimFlags();
        ui.trimScreenShown = false;
        resetTrimSizes();
        ref_resetTrimSizes();

        let mut counts = [0usize; 5]; // steps, calcs, trims, stale orders fixed, sessions with a trim
        for session in 0..sessions {
            let seed = r.next();
            let ops: Vec<Op> = (0..1 + r.below(8)).map(|_| random_op(&mut r)).collect();
            let mut screen_rng = Rng(r.next() | 1);

            let mut results: [Vec<(Snap, bool)>; 2] = [Vec::new(), Vec::new()];
            let mut base = None;
            for (side, rust) in [(0, false), (1, true)] {
                install_song(seed);
                let fixed = avoid_stale_orders();
                if side == 0 {
                    counts[3] += fixed;
                    random_screen(&mut screen_rng);
                    fb.iter_mut().enumerate().for_each(|(i, px)| *px = ((i % 16) as u32) << 24);
                    base = Some(save_baseline(&fb));
                } else {
                    restore_baseline(base.as_ref().unwrap(), &mut fb);
                }
                updateTextBoxPointers(); // (into this side's instruments)
                for &op in &ops {
                    if matches!(op, Op::Trim { .. }) {
                        // (a trim can leave patterns empty for the next one)
                        let fixed = avoid_stale_orders();
                        if side == 0 {
                            counts[3] += fixed;
                        }
                    }
                    let trimmed = run_op(op, rust);
                    results[side].push((snap(rust, &fb), trimmed));
                }
            }

            let mut any_trim = false;
            for (i, (c, rs)) in results[0].iter().zip(results[1].iter()).enumerate() {
                if verbose {
                    eprintln!("session {session} step {i}: {:?} (trimmed: {})", ops[i], c.1);
                }
                assert_eq!(c.1, rs.1, "session {session} step {i} ({:?}): trim ran on one side only", ops[i]);
                if c.0 != rs.0 {
                    panic!("session {session} (seed {seed:#x}) step {i} ({:?}): {}", ops[i], describe(&c.0, &rs.0));
                }
                counts[0] += 1;
                if matches!(ops[i], Op::Calc) {
                    counts[1] += 1;
                }
                if c.1 {
                    counts[2] += 1;
                    any_trim = true;
                }
            }
            counts[4] += any_trim as usize;
        }
        eprintln!(
            "trim: {sessions} sessions, {} steps identical ({} calculations, {} trims in {} sessions; {} order entries kept off the C's stale mapping)",
            counts[0], counts[1], counts[2], counts[4], counts[3]
        );

        freeAllInstr();
        freeAllPatterns();
        TEST_POLL_EVENT = None;
        std::ptr::write(&mut ui, saved_ui);
        std::ptr::write(&mut editor, saved_editor);
        video.frameBuffer = saved_fb;
    }
}

#[test]
fn format_bytes_matches_c() {
    let _g = crate::test_support::lock_globals();
    let mut r = Rng(0xF0_4A77);
    let mut values: Vec<u64> = vec![0, 1, u64::MAX, 1000 * 1024 * 1024 * 999, 1000 * 1024 * 1024 * 999 - 1];
    for unit in [1u64, 1024, 1024 * 1024, 1024 * 1024 * 1024] {
        for n in 0..200u64 {
            // around each boundary, and the exact .25/.75 ties
            for b in [9 * unit, 100 * unit, n * unit, n * unit + unit / 4, n * unit + 3 * unit / 4, n * unit + unit / 20] {
                for d in [0u64, 1, 2] {
                    values.push(b + d);
                    values.push(b.saturating_sub(d));
                }
            }
        }
    }
    for _ in 0..200_000 {
        values.push(r.next() >> r.below(64));
    }
    unsafe {
        for &v in &values {
            for roundUp in [false, true] {
                let c = CStr::from_ptr(ref_formatBytes(v, roundUp)).to_string_lossy().into_owned();
                assert_eq!(c, formatBytes(v, roundUp), "formatBytes({v}, {roundUp})");
            }
        }
    }
    eprintln!("formatBytes: {} sizes identical", values.len());
}

/// Removing unused patterns keeps order list entries that point
/// at empty patterns above the last non-empty one (the C remaps them through
/// stale table entries, usually to pattern 0).
#[test]
fn trim_keeps_orders_of_empty_patterns() {
    let _g = crate::test_support::lock_globals();
    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_ui = std::ptr::read(&ui);
        let saved_editor = std::ptr::read(&editor);
        setup(&mut fb);
        crate::test_support::zero_ui();
        ui.patternEditorShown = true;
        ui.scopesShown = true;

        // patterns 0..2 have data, 1 is unused; 5 is empty (past the last one)
        let install = || {
            freeAllInstr();
            freeAllPatterns();
            patternNumRows = [64; MAX_PATTERNS];
            song.numChannels = 8;
            for p in 0..3u16 {
                assert!(allocatePattern(p));
                (*pattern[p as usize]).note = 1 + p as u8;
            }
            song.songLength = 4;
            song.orders = [0; 256];
            song.orders[..4].copy_from_slice(&[0, 2, 5, 0]);
            setSongPos(0, 0, RESET_SONG_TICK);
        };
        let trim = |rust: bool| {
            if rust { setInitialTrimFlags() } else { ref_setInitialTrimFlags() }
            ANSWER = SDLK_RETURN;
            if rust { pbTrimDoTrim() } else { ref_pbTrimDoTrim() }
            ANSWER = 0;
            assert!(finish_trim(rust));
        };

        // the C: entry 2 gets a stale pattOrder[5], not 5
        {
            install();
            trim(false);
            assert_eq!(&song.orders[..2], &[0, 1]);
            assert_ne!(song.orders[2], 5, "the C kept the entry");
            eprintln!("C: order list after the trim {:?}", &song.orders[..4]);
        }

        install();
        trim(true);

        // pattern 2 moved to 1; the empty pattern 5 stays
        assert_eq!(&song.orders[..4], &[0, 1, 5, 0]);
        assert_eq!((*pattern[1]).note, 3);
        assert!(patternEmpty(5));

        freeAllPatterns();
        TEST_POLL_EVENT = None;
        std::ptr::write(&mut ui, saved_ui);
        std::ptr::write(&mut editor, saved_editor);
        video.frameBuffer = saved_fb;
    }
}
