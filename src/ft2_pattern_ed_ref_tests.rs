//! Differential test: the pattern editor's surroundings (`ft2_pattern_ed.rs`)
//! against the original `ft2_pattern_ed.c` (the "pattern_ed" reference group,
//! own statics; its pattMark is the Rust one through a pointer). Random steps
//! run in lockstep (state saved, C run, state restored, Rust run) on random
//! songs and screens: every exported function (cursor movement, the Advanced
//! Edit and Transpose screens, the extended pattern editor, mouse and
//! keyboard block marking, row movement, channel scrolling, the position
//! editor and song/pattern buttons, the drawing functions, the instrument
//! switcher and banks, Zap with each answer, shrink/expand, track/pattern
//! files saved and loaded back, plus broken ones). The patterns, song,
//! instruments, editor/ui/cursor/mouse state, block mark, widgets, statics
//! and the screen must match.

#![allow(static_mut_refs, non_snake_case)]

use std::collections::VecDeque;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;

use crate::ft2_bmp::loadBMPs;
use crate::ft2_config::config;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_keyboard::{keyb, SDLK_ESCAPE, SDLK_RETURN};
use crate::ft2_mouse::mouse;
use crate::ft2_pattern_draw::{updatePattFontPtrs, PattMark};
use crate::ft2_pattern_ed::*;
use crate::ft2_replayer::*;
use crate::ft2_structs::{cursor, editor, ui, Unichar};
use crate::ft2_video::{setupSprites, video, PAL_NUM};
use crate::widgets::checkboxes::checkBoxes;
use crate::widgets::pushbuttons::pushButtons;
use crate::widgets::radiobuttons::radioButtons;
use crate::widgets::scrollbars::{initializeScrollBars, scrollBars};
use crate::widgets::sysreqs::{SDL_EVENT_KEY_SYM_OFFSET, SDL_KEYDOWN, TEST_POLL_EVENT};
use crate::widgets::textboxes::{textBoxes, updateTextBoxPointers};

const FB_LEN: usize = SCREEN_W * SCREEN_H;
const SDL_EVENT_SIZE: usize = 56;
const PATT_BYTES: usize = MAX_PATT_LEN * TRACK_WIDTH;

extern "C" {
    static mut ft2_pattMarkPtr: *mut PattMark;
    fn ref_patternEdDump() -> *const c_char;
    fn ref_patternEdGetStatics(v: *mut i32);
    fn ref_patternEdBindTime(h: *mut i32, m: *mut i32, s: *mut i32);
    fn ref_patternEdSetStatics(v: *const i32);
    fn ref_allocatePattern(pattNum: u16) -> bool;
    fn ref_killPatternIfUnused(pattNum: u16);
    fn ref_getMaxVisibleChannels() -> u8;
    fn ref_handlePatternDataMouseDown(held: bool);
    fn ref_rowUp(amount: u16);
    fn ref_rowDown(amount: u16);
    fn ref_loadTrack(f: *mut Unichar) -> bool;
    fn ref_saveTrack(f: *mut Unichar) -> bool;
    fn ref_loadPattern(f: *mut Unichar) -> bool;
    fn ref_savePattern(f: *mut Unichar) -> bool;
    fn ref_setChannelScrollPos(pos: u32);
    fn ref_jumpToChannel(ch: u8);
    fn ref_sbPosEdPos(pos: u32);
    fn ref_drawPosEdNums(songPos: i16);
    fn ref_drawSongBPM(v: u16);
    fn ref_drawSongSpeed(v: u16);
    fn ref_drawEditPattern(p: u16);
    fn ref_drawPatternLength(p: u16);
    fn ref_drawGlobalVol(v: u16);
    fn ref_changeLogoType(t: u8);
    fn ref_changeBadgeType(t: u8);
    fn ref_setNewInstr(ins: i16);
    fn ref_sbSmpBankPos(pos: u32);

    fn ref_updatePatternWidth();
    fn ref_updateAdvEdit();
    fn ref_setAdvEditCheckBoxes();
    fn ref_drawAdvEdit();
    fn ref_hideAdvEdit();
    fn ref_showAdvEdit();
    fn ref_toggleAdvEdit();
    fn ref_drawTranspose();
    fn ref_showTranspose();
    fn ref_hideTranspose();
    fn ref_toggleTranspose();
    fn ref_cursorChannelLeft();
    fn ref_cursorChannelRight();
    fn ref_cursorTabLeft();
    fn ref_cursorTabRight();
    fn ref_chanLeft();
    fn ref_chanRight();
    fn ref_cursorLeft();
    fn ref_cursorRight();
    fn ref_showPatternEditor();
    fn ref_hidePatternEditor();
    fn ref_patternEditorExtended();
    fn ref_exitPatternEditorExtended();
    fn ref_togglePatternEditorExtended();
    fn ref_clearPattMark();
    fn ref_checkMarkLimits();
    fn ref_rowOneUpWrap();
    fn ref_rowOneDownWrap();
    fn ref_keybPattMarkUp();
    fn ref_keybPattMarkDown();
    fn ref_keybPattMarkLeft();
    fn ref_keybPattMarkRight();
    fn ref_scrollChannelLeft();
    fn ref_scrollChannelRight();
    fn ref_pbPosEdPosUp();
    fn ref_pbPosEdPosDown();
    fn ref_pbPosEdIns();
    fn ref_pbPosEdDel();
    fn ref_pbPosEdPattUp();
    fn ref_pbPosEdPattDown();
    fn ref_pbPosEdLenUp();
    fn ref_pbPosEdLenDown();
    fn ref_pbPosEdRepSUp();
    fn ref_pbPosEdRepSDown();
    fn ref_pbBPMUp();
    fn ref_pbBPMDown();
    fn ref_pbSpeedUp();
    fn ref_pbSpeedDown();
    fn ref_pbIncAdd();
    fn ref_pbDecAdd();
    fn ref_pbAddChan();
    fn ref_pbSubChan();
    fn ref_pbEditPattUp();
    fn ref_pbEditPattDown();
    fn ref_pbPattLenUp();
    fn ref_pbPattLenDown();
    fn ref_drawSongLength();
    fn ref_drawSongLoopStart();
    fn ref_drawIDAdd();
    fn ref_resetPlaybackTime();
    fn ref_drawPlaybackTime();
    fn ref_drawSongName();
    fn ref_updateInstrumentSwitcher();
    fn ref_showInstrumentSwitcher();
    fn ref_hideInstrumentSwitcher();
    fn ref_pbSwapInstrBank();
    fn ref_pbSetInstrBank1();
    fn ref_pbSetInstrBank7();
    fn ref_pbSetInstrBank16();
    fn ref_sampleListScrollUp();
    fn ref_sampleListScrollDown();
    fn ref_pbZap();
    fn ref_pbToggleLogo();
    fn ref_pbToggleBadge();
    fn ref_resetChannelOffset();
    fn ref_shrinkPattern();
    fn ref_expandPattern();

    fn SDL_Init(flags: u32) -> c_int;
    fn malloc(size: usize) -> *mut c_void;
    fn free(p: *mut c_void);
    fn updateSampleEditorSample();
    fn setupDiskOp() -> bool;
}

/// The no-argument functions: (name, Rust, C).
const PLAIN: &[(&str, unsafe extern "C" fn(), unsafe extern "C" fn())] = &[
    ("updatePatternWidth", updatePatternWidth, ref_updatePatternWidth),
    ("updateAdvEdit", updateAdvEdit, ref_updateAdvEdit),
    ("setAdvEditCheckBoxes", setAdvEditCheckBoxes, ref_setAdvEditCheckBoxes),
    ("drawAdvEdit", drawAdvEdit, ref_drawAdvEdit),
    ("hideAdvEdit", hideAdvEdit, ref_hideAdvEdit),
    ("showAdvEdit", showAdvEdit, ref_showAdvEdit),
    ("toggleAdvEdit", toggleAdvEdit, ref_toggleAdvEdit),
    ("drawTranspose", drawTranspose, ref_drawTranspose),
    ("showTranspose", showTranspose, ref_showTranspose),
    ("hideTranspose", hideTranspose, ref_hideTranspose),
    ("toggleTranspose", toggleTranspose, ref_toggleTranspose),
    ("cursorChannelLeft", cursorChannelLeft, ref_cursorChannelLeft),
    ("cursorChannelRight", cursorChannelRight, ref_cursorChannelRight),
    ("cursorTabLeft", cursorTabLeft, ref_cursorTabLeft),
    ("cursorTabRight", cursorTabRight, ref_cursorTabRight),
    ("chanLeft", chanLeft, ref_chanLeft),
    ("chanRight", chanRight, ref_chanRight),
    ("cursorLeft", cursorLeft, ref_cursorLeft),
    ("cursorRight", cursorRight, ref_cursorRight),
    ("showPatternEditor", showPatternEditor, ref_showPatternEditor),
    ("hidePatternEditor", hidePatternEditor, ref_hidePatternEditor),
    ("patternEditorExtended", patternEditorExtended, ref_patternEditorExtended),
    ("exitPatternEditorExtended", exitPatternEditorExtended, ref_exitPatternEditorExtended),
    ("togglePatternEditorExtended", togglePatternEditorExtended, ref_togglePatternEditorExtended),
    ("clearPattMark", clearPattMark, ref_clearPattMark),
    ("checkMarkLimits", checkMarkLimits, ref_checkMarkLimits),
    ("rowOneUpWrap", rowOneUpWrap, ref_rowOneUpWrap),
    ("rowOneDownWrap", rowOneDownWrap, ref_rowOneDownWrap),
    ("keybPattMarkUp", keybPattMarkUp, ref_keybPattMarkUp),
    ("keybPattMarkDown", keybPattMarkDown, ref_keybPattMarkDown),
    ("keybPattMarkLeft", keybPattMarkLeft, ref_keybPattMarkLeft),
    ("keybPattMarkRight", keybPattMarkRight, ref_keybPattMarkRight),
    ("scrollChannelLeft", scrollChannelLeft, ref_scrollChannelLeft),
    ("scrollChannelRight", scrollChannelRight, ref_scrollChannelRight),
    ("pbPosEdPosUp", pbPosEdPosUp, ref_pbPosEdPosUp),
    ("pbPosEdPosDown", pbPosEdPosDown, ref_pbPosEdPosDown),
    ("pbPosEdIns", pbPosEdIns, ref_pbPosEdIns),
    ("pbPosEdDel", pbPosEdDel, ref_pbPosEdDel),
    ("pbPosEdPattUp", pbPosEdPattUp, ref_pbPosEdPattUp),
    ("pbPosEdPattDown", pbPosEdPattDown, ref_pbPosEdPattDown),
    ("pbPosEdLenUp", pbPosEdLenUp, ref_pbPosEdLenUp),
    ("pbPosEdLenDown", pbPosEdLenDown, ref_pbPosEdLenDown),
    ("pbPosEdRepSUp", pbPosEdRepSUp, ref_pbPosEdRepSUp),
    ("pbPosEdRepSDown", pbPosEdRepSDown, ref_pbPosEdRepSDown),
    ("pbBPMUp", pbBPMUp, ref_pbBPMUp),
    ("pbBPMDown", pbBPMDown, ref_pbBPMDown),
    ("pbSpeedUp", pbSpeedUp, ref_pbSpeedUp),
    ("pbSpeedDown", pbSpeedDown, ref_pbSpeedDown),
    ("pbIncAdd", pbIncAdd, ref_pbIncAdd),
    ("pbDecAdd", pbDecAdd, ref_pbDecAdd),
    ("pbAddChan", pbAddChan, ref_pbAddChan),
    ("pbSubChan", pbSubChan, ref_pbSubChan),
    ("pbEditPattUp", pbEditPattUp, ref_pbEditPattUp),
    ("pbEditPattDown", pbEditPattDown, ref_pbEditPattDown),
    ("pbPattLenUp", pbPattLenUp, ref_pbPattLenUp),
    ("pbPattLenDown", pbPattLenDown, ref_pbPattLenDown),
    ("drawSongLength", drawSongLength, ref_drawSongLength),
    ("drawSongLoopStart", drawSongLoopStart, ref_drawSongLoopStart),
    ("drawIDAdd", drawIDAdd, ref_drawIDAdd),
    ("resetPlaybackTime", resetPlaybackTime, ref_resetPlaybackTime),
    ("drawPlaybackTime", drawPlaybackTime, ref_drawPlaybackTime),
    ("drawSongName", drawSongName, ref_drawSongName),
    ("updateInstrumentSwitcher", updateInstrumentSwitcher, ref_updateInstrumentSwitcher),
    ("showInstrumentSwitcher", showInstrumentSwitcher, ref_showInstrumentSwitcher),
    ("hideInstrumentSwitcher", hideInstrumentSwitcher, ref_hideInstrumentSwitcher),
    ("pbSwapInstrBank", pbSwapInstrBank, ref_pbSwapInstrBank),
    ("pbSetInstrBank1", pbSetInstrBank1, ref_pbSetInstrBank1),
    ("pbSetInstrBank7", pbSetInstrBank7, ref_pbSetInstrBank7),
    ("pbSetInstrBank16", pbSetInstrBank16, ref_pbSetInstrBank16),
    ("sampleListScrollUp", sampleListScrollUp, ref_sampleListScrollUp),
    ("sampleListScrollDown", sampleListScrollDown, ref_sampleListScrollDown),
    ("pbZap", pbZap, ref_pbZap),
    ("pbToggleLogo", pbToggleLogo, ref_pbToggleLogo),
    ("pbToggleBadge", pbToggleBadge, ref_pbToggleBadge),
    ("resetChannelOffset", resetChannelOffset, ref_resetChannelOffset),
    ("shrinkPattern", shrinkPattern, ref_shrinkPattern),
    ("expandPattern", expandPattern, ref_expandPattern),
];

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
    /// below(big) one time in `one_in`, else below(small)
    fn pick(&mut self, one_in: u64, big: u64, small: u64) -> u64 {
        let n = if self.chance(one_in) { big } else { small };
        self.below(n)
    }
}

fn bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

unsafe fn copy_into<T>(dst: &mut T, src: &[u8]) {
    std::ptr::copy_nonoverlapping(src.as_ptr(), dst as *mut T as *mut u8, std::mem::size_of::<T>());
}

/* ------------------------------ dialogs -------------------------------- */

static mut QUEUE: VecDeque<i32> = VecDeque::new();

/// Scripted keys; Esc when empty.
unsafe fn poll(ev: *mut u8) -> c_int {
    let sym = QUEUE.pop_front().unwrap_or(SDLK_ESCAPE);
    let mut e = [0u8; SDL_EVENT_SIZE];
    e[..4].copy_from_slice(&SDL_KEYDOWN.to_ne_bytes());
    e[SDL_EVENT_KEY_SYM_OFFSET..SDL_EVENT_KEY_SYM_OFFSET + 4].copy_from_slice(&sym.to_ne_bytes());
    std::ptr::copy_nonoverlapping(e.as_ptr(), ev, SDL_EVENT_SIZE);
    1
}

/* ------------------------------- the song ------------------------------ */

unsafe fn install_song(r: &mut Rng) {
    freeAllPatterns();
    patternNumRows = [64; MAX_PATTERNS];
    song.numChannels = 2 * (1 + r.below(16) as i32);
    for p in 0..12usize {
        patternNumRows[p] = match r.below(5) {
            0 => 1 + r.below(256) as i16,
            1 => 1 + r.below(4) as i16,
            2 => 128 + r.below(2) as i16,
            _ => 64,
        };
        if r.chance(3) {
            continue;
        }
        pattern[p] = malloc(PATT_BYTES + 16) as *mut Note;
        std::ptr::write_bytes(pattern[p] as *mut u8, 0, PATT_BYTES + 16);
        for i in 0..PATT_BYTES / 5 {
            if r.chance(4) {
                *pattern[p].add(i) = Note {
                    note: r.below(99) as u8,
                    instr: r.below(130) as u8,
                    vol: r.below(256) as u8,
                    efx: r.below(37) as u8,
                    efxData: r.below(256) as u8,
                };
            }
        }
    }
    song.songLength = 1 + r.pick(5, 255, 12) as u16;
    for (i, o) in song.orders.iter_mut().enumerate() {
        *o = if r.chance(20) { [0, 255][r.below(2) as usize] } else { r.below(14) as u8 };
        if i >= song.songLength as usize && r.chance(2) {
            *o = 0;
        }
    }
    song.songLoopStart = r.below(song.songLength as u64) as u16;
    song.songPos = r.below(song.songLength as u64) as i16;
    song.pattNum = song.orders[song.songPos as usize] as i16;
    song.currNumRows = patternNumRows[song.pattNum as usize];
    song.row = r.below(song.currNumRows as u64) as i16;
    song.BPM = [32, 33, 125, 254, 255][r.below(5) as usize];
    song.speed = [0, 1, 6, 30, 31][r.below(5) as usize];
    song.globalVolume = r.below(65) as u16;
    // (100 hours or more: the C reads past dec2StrTab[], see playback_time_past_99_hours)
    song.playbackSeconds = [0, 59, 3599, 3600 * 99 + 59 * 61][r.below(4) as usize];
    for (i, n) in song.name.iter_mut().enumerate() {
        *n = if i < 20 { b'a' as c_char + r.below(26) as c_char } else { 0 };
    }

    freeAllInstr();
    for i in 1..=12 {
        if !r.chance(3) {
            assert!(allocateInstr(i));
        }
        song.instrName[i as usize] = [0; 23];
        song.instrName[i as usize][0] = b'A' as c_char + i as c_char;
    }
}

unsafe fn random_state(r: &mut Rng) {
    editor.editPattern = r.below(14) as u16;
    editor.row = r.below(patternNumRows[editor.editPattern as usize] as u64) as i16;
    editor.songPos = song.songPos;
    editor.curInstr = r.below(14) as u8;
    editor.srcInstr = r.below(14) as u8;
    editor.curSmp = r.below(16) as u8;
    editor.srcSmp = r.below(16) as u8;
    editor.editRowSkip = r.below(17) as u8;
    editor.instrBankSwapped = r.chance(2);
    editor.instrBankOffset = r.below(16) as u8 * 8;
    editor.sampleBankOffset = r.below(12) as u8;
    songPlaying = r.chance(4);

    config.ptnShowVolColumn = r.below(2) as u8;
    config.ptnMaxChannels = r.below(4) as _;
    config.ptnStretch = r.below(2) as u8;
    config.id_FastLogo = r.below(2) as u8;
    config.id_TritonProd = r.below(2) as u8;

    crate::test_support::zero_ui();
    ui.maxVisibleChannels = getMaxVisibleChannels();
    ui.numChannelsShown = (song.numChannels as u8).min(ui.maxVisibleChannels);
    ui.pattChanScrollShown = song.numChannels > ui.maxVisibleChannels as i32;
    ui.channelOffset = r.below((song.numChannels - ui.numChannelsShown as i32 + 1) as u64) as u8;
    ui.patternEditorShown = !r.chance(4);
    ui.extendedPatternEditor = r.chance(6);
    ui.instrSwitcherShown = !r.chance(4);
    ui.scopesShown = true;
    match r.below(8) {
        0 => ui.advEditShown = true,
        1 => ui.transposeShown = true,
        2 => ui.trimScreenShown = true,
        _ => {}
    }
    updatePatternWidth();

    cursor.ch = r.below(song.numChannels as u64) as u8;
    cursor.object = r.below(8) as i8;

    let rows = patternNumRows[editor.editPattern as usize] as u64;
    let mut x = [r.below(song.numChannels as u64 + 2) as i16, r.below(song.numChannels as u64 + 2) as i16];
    x.sort();
    let mut y = [r.below(rows + 3) as i16, r.below(rows + 3) as i16];
    y.sort();
    *ft2_pattMarkPtr = if r.chance(4) { PattMark::default() } else { PattMark { markX1: x[0], markX2: x[1], markY1: y[0], markY2: y[1] } };

    mouse.x = r.below(640) as i32;
    mouse.y = r.below(400) as i32;
    mouse.rightButtonPressed = r.chance(8);

    updateTextBoxPointers();
}

/* ------------------------------ snapshots ------------------------------ */

#[derive(PartialEq)]
struct Snap {
    dump: String,
    ret: i64,
    patterns: Vec<Option<Vec<u8>>>,
    rows: Vec<u8>,
    song: Vec<u8>,
    instrs: Vec<Option<Vec<u8>>>,
    editor: Vec<u8>,
    config: Vec<u8>,
    ui: Vec<u8>,
    cursor: Vec<u8>,
    mouse: Vec<u8>,
    keyb: Vec<u8>,
    mark: PattMark,
    widgets: Vec<u8>,
    play: (i8, bool),
    fb: Vec<u32>,
}

unsafe fn c_text(p: *const c_char) -> Vec<u8> {
    if p.is_null() {
        Vec::new()
    } else {
        CStr::from_ptr(p).to_bytes().to_vec()
    }
}

unsafe fn snap(rust: bool, ret: i64, fb: &[u32]) -> Snap {
    let dump = if rust { test_dump() } else { CStr::from_ptr(ref_patternEdDump()).to_string_lossy().into_owned() };
    Snap {
        dump,
        ret,
        patterns: pattern
            .iter()
            .map(|&p| (!p.is_null()).then(|| std::slice::from_raw_parts(p as *const u8, PATT_BYTES).to_vec()))
            .collect(),
        rows: bytes(&patternNumRows).to_vec(),
        song: bytes(&song).to_vec(),
        instrs: instr[..16].iter().map(|&p| (!p.is_null()).then(|| bytes(&*p).to_vec())).collect(),
        editor: bytes(&editor).to_vec(),
        config: bytes(&config).to_vec(),
        ui: bytes(&ui).to_vec(),
        cursor: bytes(&cursor).to_vec(),
        mouse: bytes(&mouse).to_vec(),
        keyb: bytes(&keyb).to_vec(),
        mark: **addr_of_mark(),
        widgets: {
            // (captions by text: the C and Rust literals differ)
            let mut out = Vec::new();
            let mut p = std::ptr::read(&pushButtons);
            for b in p.iter_mut() {
                out.extend(c_text(b.caption));
                out.push(0);
                out.extend(c_text(b.caption2));
                out.push(0);
                b.caption = std::ptr::null_mut();
                b.caption2 = std::ptr::null_mut();
            }
            let mut t = std::ptr::read(&textBoxes);
            for tb in t.iter_mut() {
                let ptr = tb.textPtr as usize;
                for (i, &ins) in instr.iter().enumerate() {
                    let base = ins as usize;
                    if !ins.is_null() && ptr >= base && ptr < base + std::mem::size_of::<Instr>() {
                        tb.textPtr = ((1usize << 40) | (i << 20) | (ptr - base)) as *mut c_char;
                    }
                }
            }
            [&out[..], bytes(&p), bytes(&radioButtons), bytes(&checkBoxes), bytes(&scrollBars), bytes(&t)].concat()
        },
        play: (playMode, songPlaying),
        fb: fb.to_vec(),
    }
}

unsafe fn addr_of_mark() -> &'static *mut PattMark {
    &*std::ptr::addr_of!(ft2_pattMarkPtr)
}

fn describe(c: &Snap, r: &Snap) -> String {
    let mut d = Vec::new();
    if c.dump != r.dump {
        d.push(format!("statics: C {} / Rust {}", c.dump, r.dump));
    }
    if c.ret != r.ret {
        d.push(format!("return value: C {} / Rust {}", c.ret, r.ret));
    }
    if let Some(p) = (0..MAX_PATTERNS).find(|&p| c.patterns[p] != r.patterns[p]) {
        d.push(format!("pattern {p}"));
    }
    macro_rules! chk {
        ($($f:ident),*) => {
            $(
                if c.$f != r.$f {
                    d.push(stringify!($f).to_string());
                }
            )*
        };
    }
    chk!(rows, instrs, editor, config, cursor, mouse, keyb, play);
    if c.song != r.song {
        let i = (0..c.song.len()).find(|&i| c.song[i] != r.song[i]).unwrap();
        d.push(format!("song (byte {i})"));
    }
    if c.ui != r.ui {
        let i = (0..c.ui.len()).find(|&i| c.ui[i] != r.ui[i]).unwrap();
        d.push(format!("ui (byte {i})"));
    }
    if c.mark != r.mark {
        d.push(format!("mark: C {:?} / Rust {:?}", c.mark, r.mark));
    }
    if c.widgets != r.widgets {
        let i = (0..c.widgets.len().min(r.widgets.len())).find(|&i| c.widgets[i] != r.widgets[i]);
        d.push(format!("widgets (byte {i:?})"));
    }
    if c.fb != r.fb {
        let i = (0..FB_LEN).find(|&i| c.fb[i] != r.fb[i]).unwrap();
        d.push(format!("framebuffer at ({}, {})", i % SCREEN_W, i / SCREEN_W));
    }
    d.join(", ")
}

/* ------------------------------- state --------------------------------- */

struct State {
    patterns: Vec<Option<Vec<u8>>>,
    rows: Vec<u8>,
    song: Vec<u8>,
    instrs: Vec<Option<Vec<u8>>>,
    editor: Vec<u8>,
    config: Vec<u8>,
    ui: Vec<u8>,
    cursor: Vec<u8>,
    mouse: Vec<u8>,
    keyb: Vec<u8>,
    mark: PattMark,
    widgets: [Vec<u8>; 5],
    play: (i8, bool),
    fb: Vec<u32>,
    textIntoInstr: Vec<(usize, usize, usize)>,
}

unsafe fn save_state(fb: &[u32]) -> State {
    State {
        patterns: pattern
            .iter()
            .map(|&p| (!p.is_null()).then(|| std::slice::from_raw_parts(p as *const u8, PATT_BYTES).to_vec()))
            .collect(),
        rows: bytes(&patternNumRows).to_vec(),
        song: bytes(&song).to_vec(),
        instrs: instr[..16].iter().map(|&p| (!p.is_null()).then(|| bytes(&*p).to_vec())).collect(),
        editor: bytes(&editor).to_vec(),
        config: bytes(&config).to_vec(),
        ui: bytes(&ui).to_vec(),
        cursor: bytes(&cursor).to_vec(),
        mouse: bytes(&mouse).to_vec(),
        keyb: bytes(&keyb).to_vec(),
        mark: **addr_of_mark(),
        widgets: [
            bytes(&pushButtons).to_vec(),
            bytes(&radioButtons).to_vec(),
            bytes(&checkBoxes).to_vec(),
            bytes(&scrollBars).to_vec(),
            bytes(&textBoxes).to_vec(),
        ],
        play: (playMode, songPlaying),
        fb: fb.to_vec(),
        textIntoInstr: textBoxes
            .iter()
            .enumerate()
            .filter_map(|(t, tb)| {
                let p = tb.textPtr as usize;
                (1..16usize).find_map(|i| {
                    let base = instr[i] as usize;
                    (!instr[i].is_null() && p >= base && p < base + std::mem::size_of::<Instr>()).then_some((t, i, p - base))
                })
            })
            .collect(),
    }
}

unsafe fn restore_state(st: &State, fb: &mut [u32]) {
    for (i, saved) in st.patterns.iter().enumerate() {
        if !pattern[i].is_null() {
            free(pattern[i] as *mut c_void);
            pattern[i] = std::ptr::null_mut();
        }
        if let Some(b) = saved {
            pattern[i] = malloc(PATT_BYTES + 16) as *mut Note;
            std::ptr::copy_nonoverlapping(b.as_ptr(), pattern[i] as *mut u8, PATT_BYTES);
        }
    }
    for (i, saved) in st.instrs.iter().enumerate().skip(1) {
        freeInstr(i as i32);
        if let Some(b) = saved {
            assert!(allocateInstr(i as i16));
            copy_into(&mut *instr[i], b); // (no sample data in this test)
        }
    }
    copy_into(&mut patternNumRows, &st.rows);
    copy_into(&mut song, &st.song);
    copy_into(&mut editor, &st.editor);
    copy_into(&mut config, &st.config);
    copy_into(&mut ui, &st.ui);
    copy_into(&mut cursor, &st.cursor);
    copy_into(&mut mouse, &st.mouse);
    copy_into(&mut keyb, &st.keyb);
    **addr_of_mark() = st.mark;
    copy_into(&mut pushButtons, &st.widgets[0]);
    copy_into(&mut radioButtons, &st.widgets[1]);
    copy_into(&mut checkBoxes, &st.widgets[2]);
    copy_into(&mut scrollBars, &st.widgets[3]);
    copy_into(&mut textBoxes, &st.widgets[4]);
    for &(t, i, offset) in &st.textIntoInstr {
        textBoxes[t].textPtr = (instr[i] as *mut u8).add(offset) as *mut c_char;
    }
    (playMode, songPlaying) = st.play;
    fb.copy_from_slice(&st.fb);
}

/* ------------------------------ the steps ------------------------------ */

#[derive(Clone, Debug)]
enum Op {
    Plain(usize, Vec<i32>),
    Alloc(u16),
    Kill(u16),
    MaxVisible,
    MouseDown(bool),
    RowUp(u16),
    RowDown(u16),
    /// save track/pattern, then load it back (or a broken file)
    File { pattern: bool, save: bool, broken: Option<Vec<u8>> },
    ChanScroll(u32),
    JumpTo(u8),
    PosEd(u32),
    Draw(u8, u32),
    NewInstr(i16),
    SmpBank(u32),
}

/// The test's scratch files (one per side and kind).
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ft2_pattern_ed_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

unsafe fn run_op(op: &Op, rust: bool) -> i64 {
    QUEUE.clear();
    let r = match op {
        Op::Plain(i, keys) => {
            QUEUE.extend(keys.iter().copied());
            if rust { PLAIN[*i].1() } else { PLAIN[*i].2() }
            0
        }
        Op::Alloc(p) => (if rust { allocatePattern(*p) } else { ref_allocatePattern(*p) }) as i64,
        Op::Kill(p) => {
            if rust { killPatternIfUnused(*p) } else { ref_killPatternIfUnused(*p) }
            0
        }
        Op::MaxVisible => (if rust { getMaxVisibleChannels() } else { ref_getMaxVisibleChannels() }) as i64,
        Op::MouseDown(h) => {
            if rust { handlePatternDataMouseDown(*h) } else { ref_handlePatternDataMouseDown(*h) }
            0
        }
        Op::RowUp(n) => {
            if rust { rowUp(*n) } else { ref_rowUp(*n) }
            0
        }
        Op::RowDown(n) => {
            if rust { rowDown(*n) } else { ref_rowDown(*n) }
            0
        }
        Op::File { pattern: is_pattern, save, broken } => {
            let path = scratch(if *is_pattern { "test.xp" } else { "test.xt" });
            let cpath = CString::new(path.to_str().unwrap()).unwrap();
            let p = cpath.as_ptr() as *mut Unichar;
            let mut result = 0i64;
            if let Some(b) = broken {
                std::fs::write(&path, b).unwrap();
            } else if *save {
                let ok = match (is_pattern, rust) {
                    (true, true) => savePattern(p),
                    (true, false) => ref_savePattern(p),
                    (false, true) => saveTrack(p),
                    (false, false) => ref_saveTrack(p),
                };
                result = ok as i64;
                // (the file itself is compared too)
                let data = std::fs::read(&path).unwrap_or_default();
                result |= (data.iter().fold(0u32, |h, &x| h.wrapping_mul(31).wrapping_add(x as u32)) as i64) << 8;
                // and then loaded into the next pattern/track
                editor.editPattern = (editor.editPattern + 1) % 14;
                cursor.ch = (cursor.ch + 1) % song.numChannels as u8;
            }
            if !*save || broken.is_some() || std::fs::metadata(&path).is_ok() {
                let ok = match (is_pattern, rust) {
                    (true, true) => loadPattern(p),
                    (true, false) => ref_loadPattern(p),
                    (false, true) => loadTrack(p),
                    (false, false) => ref_loadTrack(p),
                };
                result = (result << 1) | ok as i64;
            }
            std::fs::remove_file(&path).ok();
            result
        }
        Op::ChanScroll(p) => {
            if rust { setChannelScrollPos(*p) } else { ref_setChannelScrollPos(*p) }
            0
        }
        Op::JumpTo(c) => {
            if rust { jumpToChannel(*c) } else { ref_jumpToChannel(*c) }
            0
        }
        Op::PosEd(p) => {
            if rust { sbPosEdPos(*p) } else { ref_sbPosEdPos(*p) }
            0
        }
        Op::Draw(k, v) => {
            let v = *v;
            match (k, rust) {
                (0, true) => drawPosEdNums(v as i16),
                (0, false) => ref_drawPosEdNums(v as i16),
                (1, true) => drawSongBPM(v as u16),
                (1, false) => ref_drawSongBPM(v as u16),
                (2, true) => drawSongSpeed(v as u16),
                (2, false) => ref_drawSongSpeed(v as u16),
                (3, true) => drawEditPattern(v as u16),
                (3, false) => ref_drawEditPattern(v as u16),
                (4, true) => drawPatternLength(v as u16),
                (4, false) => ref_drawPatternLength(v as u16),
                (5, true) => drawGlobalVol(v as u16),
                (5, false) => ref_drawGlobalVol(v as u16),
                (6, true) => changeLogoType(v as u8),
                (6, false) => ref_changeLogoType(v as u8),
                (_, true) => changeBadgeType(v as u8),
                (_, false) => ref_changeBadgeType(v as u8),
            }
            0
        }
        Op::NewInstr(i) => {
            if rust { setNewInstr(*i) } else { ref_setNewInstr(*i) }
            0
        }
        Op::SmpBank(p) => {
            if rust { sbSmpBankPos(*p) } else { ref_sbSmpBankPos(*p) }
            0
        }
    };
    QUEUE.clear();
    r
}

fn random_op(r: &mut Rng) -> Op {
    match r.below(30) {
        0..=14 => {
            let i = r.below(PLAIN.len() as u64) as usize;
            // Zap: everything/song/instruments/cancel; shrink: yes/no
            let keys = match PLAIN[i].0 {
                "pbZap" => vec![[b'e', b's', b'i', b'c'][r.below(4) as usize] as i32],
                "shrinkPattern" => vec![if r.chance(3) { SDLK_ESCAPE } else { SDLK_RETURN }],
                _ => vec![],
            };
            Op::Plain(i, keys)
        }
        15 => Op::Alloc(r.below(16) as u16),
        16 => Op::Kill(r.below(16) as u16),
        17 => Op::MaxVisible,
        18 | 19 => Op::MouseDown(r.chance(2)),
        20 => Op::RowUp(r.below(20) as u16),
        21 => Op::RowDown(r.below(20) as u16),
        22 | 23 => {
            let broken = r.chance(4).then(|| {
                let n = r.below(40) as usize;
                let mut b: Vec<u8> = (0..n).map(|_| r.next() as u8).collect();
                if n >= 4 && r.chance(2) {
                    b[0] = 1;
                    b[1] = 0; // version 1
                }
                b
            });
            Op::File { pattern: r.chance(2), save: !r.chance(4), broken }
        }
        24 => Op::ChanScroll(r.below(40) as u32),
        25 => Op::JumpTo(r.below(40) as u8),
        26 => Op::PosEd(r.below(260) as u32),
        27 => {
            let k = r.below(8) as u8;
            // (the global volume is 0..64: the C reads past its table above 99)
            let v = if k == 5 {
                [0, 1, 50, 64][r.below(4) as usize]
            } else if k == 4 {
                [0, 1, 13, 200, 255][r.below(5) as usize] // (a pattern number)
            } else { [0, 1, 50, 64, 99, 255, 300][r.below(7) as usize] };
            Op::Draw(k, v)
        }
        28 => Op::NewInstr(r.below(140) as i16),
        _ => Op::SmpBank(r.below(16) as u32),
    }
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
    assert!(setupDiskOp()); // (loading a track/pattern sets Disk Op's file name)
    TEST_POLL_EVENT = Some(poll);
    // the C file's pattMark is the Rust one
    ft2_pattMarkPtr = std::ptr::addr_of_mut!(crate::ft2_pattern_ed::pattMark);
    let (h, m, s) = test_time_ptrs();
    ref_patternEdBindTime(h, m, s);
}

#[test]
fn pattern_ed_matches_c() {
    let _g = crate::test_support::lock_globals();
    let sessions: usize = std::env::var("FT2_TEST_PATTERN_ED_SESSIONS").ok().and_then(|v| v.parse().ok()).unwrap_or(800);
    let verbose = std::env::var_os("FT2_TEST_VERBOSE").is_some();
    let mut r = Rng(0xBA77_E2ED);

    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_ui = std::ptr::read(&ui);
        let saved_editor = std::ptr::read(&editor);
        let saved_config = std::ptr::read(&config);
        setup(&mut fb);

        let mut steps = 0usize;
        for session in 0..sessions {
            install_song(&mut r);
            random_state(&mut r);
            updateSampleEditorSample();
            fb.iter_mut().enumerate().for_each(|(i, px)| *px = ((i % 16) as u32) << 24);

            for step in 0..1 + r.below(12) {
                if r.chance(5) {
                    random_state(&mut r);
                }
                let op = random_op(&mut r);
                if verbose {
                    eprintln!("session {session} step {step}: {op:?}");
                }

                // (the module statics are one set in the app: the C side's steps
                // start from the Rust values, and its result takes each value
                // from whichever side changed it; the Rust GUI code calls the
                // Rust functions on both sides)
                let pre = save_state(&fb);
                let pre_statics = test_statics();
                ref_patternEdSetStatics(pre_statics.as_ptr());
                if verbose {
                    eprintln!("  C");
                }
                let cret = run_op(&op, false);
                if verbose {
                    eprintln!("  Rust");
                }
                let mut c_statics = [0i32; 11];
                ref_patternEdGetStatics(c_statics.as_mut_ptr());
                let r_statics = test_statics();
                let merged: Vec<i32> =
                    (0..11).map(|i| if c_statics[i] != pre_statics[i] { c_statics[i] } else { r_statics[i] }).collect();
                let mut c = snap(false, cret, &fb);
                c.dump = format!("{merged:?}");
                restore_state(&pre, &mut fb);
                test_set_statics(pre_statics);
                let rret = run_op(&op, true);
                let mut rs = snap(true, rret, &fb);
                rs.dump = format!("{:?}", test_statics().to_vec());

                if c != rs {
                    panic!("session {session} step {step} ({op:?}): {}", describe(&c, &rs));
                }
                steps += 1;
            }
        }
        eprintln!("pattern_ed: {sessions} sessions, {steps} steps identical");

        freeAllPatterns();
        freeAllInstr();
        QUEUE.clear();
        TEST_POLL_EVENT = None;
        std::ptr::write(&mut ui, saved_ui);
        std::ptr::write(&mut editor, saved_editor);
        std::ptr::write(&mut config, saved_config);
        playMode = PLAYMODE_IDLE;
        songPlaying = false;
        video.frameBuffer = saved_fb;
        std::fs::remove_dir_all(scratch("x").parent().unwrap()).ok();
    }
}

/// After 100 hours of playback the time shows 99 hours (the C read past
/// dec2StrTab[] and crashed in the test).
#[test]
fn playback_time_past_99_hours() {
    let _g = crate::test_support::lock_globals();
    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_ui = std::ptr::read(&ui);
        setup(&mut fb);
        crate::test_support::zero_ui();

        songPlaying = true;
        song.playbackSeconds = 3600 * 150 + 61;
        drawPlaybackTime();
        let shown = fb.clone();

        song.playbackSeconds = 3600 * 99 + 61;
        drawPlaybackTime();
        assert!(shown == fb, "150 hours shows as 99");
        songPlaying = false;
        resetPlaybackTime();

        TEST_POLL_EVENT = None;
        std::ptr::write(&mut ui, saved_ui);
        video.frameBuffer = saved_fb;
    }
}
