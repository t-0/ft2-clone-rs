//! Differential test: the sample editor (`ft2_sample_ed.rs`) against the
//! original `ft2_sample_ed.c` (the "sample_ed" reference group; its statics,
//! smpEd_Rx1/2 included, are the Rust ones through pointers, and its threads
//! run inline). Random steps run in lockstep (state saved, C run, state
//! restored, Rust run) on random instruments (8- and 16-bit samples, loops,
//! odd lengths) and views (zoom, scroll, range): every exported function
//! (view and range buttons, cut/copy/paste/crop with and without cut-to-
//! buffer, X-Fade, loop type and bit depth with both answers, minimize, clear,
//! the loop buttons, the screens and the extension, backwards, sign and byte
//! swap, DC fix, copy/exchange, save range up to its dialogs), the mouse on
//! the sample data (marking, dragging the loop pins, drawing with Shift), the
//! playback position line, writeSample(), sampleLine(), the fix-ups and the
//! allocation functions. The instruments and their sample data, the statics
//! (copy buffer contents), editor/ui/mouse state, sprites, widgets, messages
//! and the screen must match.
//!
//! The two fixed C bugs are kept out of these steps (see
//! paste_moves_the_loop_by_the_size_change and
//! partial_copy_after_whole_copy).

#![allow(static_mut_refs, non_snake_case, clippy::needless_range_loop, clippy::type_complexity)]

use std::collections::VecDeque;
use std::ffi::{c_char, c_int, c_void, CStr};

use crate::ft2_bmp::loadBMPs;
use crate::ft2_config::config;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_inst_ed::{updateNewInstrument, updateNewSample};
use crate::ft2_keyboard::{keyb, SDLK_ESCAPE, SDLK_RETURN};
use crate::ft2_mouse::{mouse, setMouseBusy};
use crate::ft2_pattern_draw::updatePattFontPtrs;
use crate::ft2_replayer::*;
use crate::ft2_sample_ed::*;
use crate::ft2_structs::{editor, ui};
use crate::mixer::ft2_mix::{MAX_LEFT_TAPS, MAX_RIGHT_TAPS};
use crate::ft2_video::{setupSprites, sprites, test_set_sprite_x, video, PAL_NUM};
use crate::scopes::ft2_scopes::{lastChInstr, test_scope_state, test_set_scope_state, Scope};
use crate::widgets::checkboxes::checkBoxes;
use crate::widgets::pushbuttons::pushButtons;
use crate::widgets::radiobuttons::radioButtons;
use crate::widgets::scrollbars::{initializeScrollBars, scrollBars};
use crate::widgets::sysreqs::{SDL_EVENT_KEY_SYM_OFFSET, SDL_KEYDOWN, TEST_POLL_EVENT, TEST_THREADSAFE_LOG};
use crate::widgets::textboxes::textBoxes;

const FB_LEN: usize = SCREEN_W * SCREEN_H;
const SDL_EVENT_SIZE: usize = 56;
/// the instruments the test uses (the source/destination can be any)
const NUM_TEST_INSTR: usize = 8;

extern "C" {
    fn ref_sampleEdBind(p: *const *mut c_void);

    fn ref_writeSample(force: bool);
    fn ref_scrollSampleData(pos: u32);
    fn ref_sampleLine(x1: i32, x2: i32, y1: i32, y2: i32);
    fn ref_handleSampleDataMouseDown(held: bool);
    fn ref_sanitizeSample(s: *mut Sample);
    fn ref_fixSample(s: *mut Sample);
    fn ref_unfixSample(s: *mut Sample);
    fn ref_cloneSample(src: *mut Sample, dst: *mut Sample) -> bool;
    fn ref_getCurSample() -> *mut Sample;
    fn ref_getSampleValue(p: *mut i8, pos: i32, b16: bool) -> f64;
    fn ref_putSampleValue(p: *mut i8, pos: i32, v: f64, b16: bool);
    fn ref_getSampleRangeStart() -> i32;
    fn ref_getSampleRangeEnd() -> i32;
    fn ref_getSampleRangeLength() -> i32;

    fn ref_clearCopyBuffer();
    fn ref_copySmp();
    fn ref_xchgSmp();
    fn ref_updateSampleEditorSample();
    fn ref_updateSampleEditor();
    fn ref_sampPlayNoteUp();
    fn ref_sampPlayNoteDown();
    fn ref_scrollSampleDataLeft();
    fn ref_scrollSampleDataRight();
    fn ref_showRange();
    fn ref_rangeAll();
    fn ref_mouseZoomSampleDataIn();
    fn ref_mouseZoomSampleDataOut();
    fn ref_zoomOut();
    fn ref_showAll();
    fn ref_saveRange();
    fn ref_sampCut();
    fn ref_sampCopy();
    fn ref_sampPaste();
    fn ref_sampCrop();
    fn ref_sampXFade();
    fn ref_rbSampleNoLoop();
    fn ref_rbSampleForwardLoop();
    fn ref_rbSamplePingpongLoop();
    fn ref_rbSample8bit();
    fn ref_rbSample16bit();
    fn ref_clearSample();
    fn ref_sampMinimize();
    fn ref_sampRepeatUp();
    fn ref_sampRepeatDown();
    fn ref_sampReplenUp();
    fn ref_sampReplenDown();
    fn ref_hideSampleEditor();
    fn ref_exitSampleEditor();
    fn ref_showSampleEditor();
    fn ref_toggleSampleEditor();
    fn ref_handleSamplerRedrawing();
    fn ref_handleSampleEditorExtRedrawing();
    fn ref_drawSampleEditorExt();
    fn ref_showSampleEditorExt();
    fn ref_hideSampleEditorExt();
    fn ref_toggleSampleEditorExt();
    fn ref_sampleBackwards();
    fn ref_sampleChangeSign();
    fn ref_sampleByteSwap();
    fn ref_fixDC();
    fn ref_smpEdStop();
    fn ref_testSmpEdMouseUp();

    fn SDL_Init(flags: u32) -> c_int;
    fn malloc(size: usize) -> *mut c_void;
    fn free(p: *mut c_void);
    fn setupDiskOp() -> bool;
}

/// The no-argument functions: (name, Rust, C). (Not the play buttons, one-line
/// calls of the replayer's playSample()/playRange(), which need the audio device.)
const PLAIN: &[(&str, unsafe extern "C" fn(), unsafe extern "C" fn())] = &[
    ("clearCopyBuffer", clearCopyBuffer, ref_clearCopyBuffer),
    ("copySmp", copySmp, ref_copySmp),
    ("xchgSmp", xchgSmp, ref_xchgSmp),
    ("updateSampleEditorSample", updateSampleEditorSample, ref_updateSampleEditorSample),
    ("updateSampleEditor", updateSampleEditor, ref_updateSampleEditor),
    ("sampPlayNoteUp", sampPlayNoteUp, ref_sampPlayNoteUp),
    ("sampPlayNoteDown", sampPlayNoteDown, ref_sampPlayNoteDown),
    ("scrollSampleDataLeft", scrollSampleDataLeft, ref_scrollSampleDataLeft),
    ("scrollSampleDataRight", scrollSampleDataRight, ref_scrollSampleDataRight),
    ("showRange", showRange, ref_showRange),
    ("rangeAll", rangeAll, ref_rangeAll),
    ("mouseZoomSampleDataIn", mouseZoomSampleDataIn, ref_mouseZoomSampleDataIn),
    ("mouseZoomSampleDataOut", mouseZoomSampleDataOut, ref_mouseZoomSampleDataOut),
    ("zoomOut", zoomOut, ref_zoomOut),
    ("showAll", showAll, ref_showAll),
    ("saveRange", saveRange, ref_saveRange),
    ("sampCut", sampCut, ref_sampCut),
    ("sampCopy", sampCopy, ref_sampCopy),
    ("sampPaste", sampPaste, ref_sampPaste),
    ("sampCrop", sampCrop, ref_sampCrop),
    ("sampXFade", sampXFade, ref_sampXFade),
    ("rbSampleNoLoop", rbSampleNoLoop, ref_rbSampleNoLoop),
    ("rbSampleForwardLoop", rbSampleForwardLoop, ref_rbSampleForwardLoop),
    ("rbSamplePingpongLoop", rbSamplePingpongLoop, ref_rbSamplePingpongLoop),
    ("rbSample8bit", rbSample8bit, ref_rbSample8bit),
    ("rbSample16bit", rbSample16bit, ref_rbSample16bit),
    ("clearSample", clearSample, ref_clearSample),
    ("sampMinimize", sampMinimize, ref_sampMinimize),
    ("sampRepeatUp", sampRepeatUp, ref_sampRepeatUp),
    ("sampRepeatDown", sampRepeatDown, ref_sampRepeatDown),
    ("sampReplenUp", sampReplenUp, ref_sampReplenUp),
    ("sampReplenDown", sampReplenDown, ref_sampReplenDown),
    ("hideSampleEditor", hideSampleEditor, ref_hideSampleEditor),
    ("exitSampleEditor", exitSampleEditor, ref_exitSampleEditor),
    ("showSampleEditor", showSampleEditor, ref_showSampleEditor),
    ("toggleSampleEditor", toggleSampleEditor, ref_toggleSampleEditor),
    ("handleSamplerRedrawing", handleSamplerRedrawing, ref_handleSamplerRedrawing),
    ("handleSampleEditorExtRedrawing", handleSampleEditorExtRedrawing, ref_handleSampleEditorExtRedrawing),
    ("drawSampleEditorExt", drawSampleEditorExt, ref_drawSampleEditorExt),
    ("showSampleEditorExt", showSampleEditorExt, ref_showSampleEditorExt),
    ("hideSampleEditorExt", hideSampleEditorExt, ref_hideSampleEditorExt),
    ("toggleSampleEditorExt", toggleSampleEditorExt, ref_toggleSampleEditorExt),
    ("sampleBackwards", sampleBackwards, ref_sampleBackwards),
    ("sampleChangeSign", sampleChangeSign, ref_sampleChangeSign),
    ("sampleByteSwap", sampleByteSwap, ref_sampleByteSwap),
    ("fixDC", fixDC, ref_fixDC),
    ("smpEdStop", smpEdStop, ref_smpEdStop),
    ("testSmpEdMouseUp", testSmpEdMouseUp, ref_testSmpEdMouseUp),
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
    fn of<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as u64) as usize]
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

/// Threads run inline.
unsafe fn run_inline(f: unsafe fn()) {
    f();
}

/* ---------------------------- instruments ------------------------------ */

unsafe fn random_sample(r: &mut Rng, s: &mut Sample) {
    let is16 = r.chance(2);
    let len = match r.below(8) {
        0 => 1 + r.below(4) as i32,
        1 => 2000 + r.below(9000) as i32,
        2 => 600 + r.below(80) as i32, // (around the screen width)
        _ => 8 + r.below(1500) as i32,
    };
    assert!(allocateSmpData(s, len, is16));
    let period = 4.0 + r.below(300) as f64;
    let amp = r.of(&[1.0, 0.6, 0.05]);
    let noise = r.chance(3);
    for j in 0..len as usize {
        let v = if noise { (r.next() as i16) as f64 / 32768.0 } else { (j as f64 * std::f64::consts::TAU / period).sin() * amp };
        if is16 {
            *(s.dataPtr as *mut i16).add(j) = (v * 32767.0) as i16;
        } else {
            *s.dataPtr.add(j) = (v * 127.0) as i8;
        }
    }
    s.length = len;
    s.volume = r.below(65) as u8;
    s.panning = r.next() as u8;
    s.relativeNote = r.below(120) as i8 - 48;
    s.finetune = r.next() as i8;
    s.flags = if is16 { SAMPLE_16BIT } else { 0 };
    for (k, c) in s.name.iter_mut().enumerate().take(r.below(23) as usize) {
        *c = (b'a' + ((k as u8 * 7) % 26)) as c_char;
    }
    if r.chance(3) {
        // (loop points left from a disabled loop)
        s.loopStart = r.below(len as u64) as i32;
        s.loopLength = r.below((len - s.loopStart) as u64 + 1) as i32;
    }
    if !r.chance(3) {
        s.flags |= r.of(&[LOOP_FORWARD, LOOP_PINGPONG]);
        s.loopStart = r.below(len as u64) as i32;
        s.loopLength = 1 + r.below((len - s.loopStart) as u64) as i32;
        if r.chance(4) {
            // (ending near the end: little data after the loop)
            s.loopLength = len - s.loopStart - r.below(3).min((len - s.loopStart - 1) as u64) as i32;
        }
    }
    fixSample(s);
}

unsafe fn install_instruments(r: &mut Rng) {
    freeAllInstr();
    for i in 1..NUM_TEST_INSTR {
        if r.chance(5) {
            continue;
        }
        assert!(allocateInstr(i as i16));
        for j in 0..6 {
            if !r.chance(4) {
                random_sample(r, &mut (*instr[i]).smp[j]);
            }
        }
    }
}

/// The current sample's length (0 if none).
unsafe fn cur_len() -> i32 {
    let s = getCurSample();
    if s.is_null() {
        0
    } else {
        (*s).length
    }
}

/// A view and range of the current sample, as the editor leaves them.
unsafe fn random_view(r: &mut Rng) {
    let p = test_static_ptrs();
    let len = cur_len();
    let view = if len == 0 || r.chance(3) { len } else { 2.max(1 + r.below(len as u64) as i32).min(len) };
    let scr = if len > view { r.below((len - view) as u64 + 1) as i32 } else { 0 };
    *(p[6] as *mut i32) = view;
    *(p[7] as *mut i32) = scr;
    let mul = if view == 0 { 1.0 } else { 632.0 / view as f64 };
    *(p[22] as *mut f64) = mul;
    *(p[23] as *mut f64) = view as f64 * (1.0 / 632.0);
    *(p[21] as *mut f64) = (scr as f64 * mul).floor();
    *(p[12] as *mut i32) = if r.chance(5) { r.below(len as u64 + 1) as i32 } else { view }; // old_ViewSize
    *(p[13] as *mut i32) = if r.chance(5) { r.below(len as u64 + 1) as i32 } else { scr }; // old_SmpScrPos
    // (often at the sample's edges)
    let edge = |r: &mut Rng| {
        let any = r.below(len as u64 + 1) as i32;
        r.of(&[0, 1, len - 1, len, any, any, any]).clamp(0, len)
    };
    let mut x = [edge(r), edge(r)];
    x.sort();
    (smpEd_Rx1, smpEd_Rx2) = match r.below(5) {
        0 => (0, 0),
        1 => (0, len),
        2 => (x[0], x[0]),
        _ => (x[0], x[1]),
    };
    *(p[10] as *mut i32) = if r.chance(3) { r.below(len as u64 + 1) as i32 } else { smpEd_Rx1 };
    *(p[11] as *mut i32) = if r.chance(3) { r.below(len as u64 + 1) as i32 } else { smpEd_Rx2 };
}

unsafe fn random_state(r: &mut Rng) {
    crate::test_support::zero_ui();
    editor.curInstr = r.below(NUM_TEST_INSTR as u64) as u8;
    editor.curSmp = r.below(7) as u8;
    editor.srcInstr = 1 + r.below(NUM_TEST_INSTR as u64 - 1) as u8;
    editor.srcSmp = r.below(7) as u8;
    editor.smpEd_NoteNr = 1 + r.below(96) as u8;
    editor.sampleSaveMode = r.below(3) as u8;
    editor.curSmpChannel = r.below(4) as u8;
    editor.curPlayInstr = r.below(NUM_TEST_INSTR as u64) as u8;
    editor.curPlaySmp = r.below(7) as u8;
    editor.samplingAudioFlag = r.chance(20);
    editor.editSampleFlag = false;
    ui.sampleEditorShown = !r.chance(5);
    ui.sampleEditorExtShown = r.chance(4);
    ui.scopesShown = !ui.sampleEditorExtShown;
    ui.sampleEditorEffectsShown = r.chance(8);
    ui.instrSwitcherShown = r.chance(2);
    ui.sampleDataOrLoopDrag = r.below(640) as i32 - 1;
    ui.leftLoopPinMoving = r.chance(4);
    ui.rightLoopPinMoving = !ui.leftLoopPinMoving && r.chance(4);
    config.ptnAcc = r.below(2) as i16;
    config.smpCutToBuffer = r.below(2) as u8;
    song.numChannels = 8;
    ui.maxVisibleChannels = crate::ft2_pattern_ed::getMaxVisibleChannels();
    ui.numChannelsShown = (song.numChannels as u8).min(ui.maxVisibleChannels);
    crate::ft2_pattern_ed::updatePatternWidth();
    video.fullscreen = r.chance(4);
    video.renderW = r.of(&[632, 640, 1280]);
    video.displayW = r.of(&[640, 1280, 1920]);
    keyb.leftShiftPressed = r.chance(4);

    // the views, the statics
    let p = test_static_ptrs();
    random_view(r);
    *(p[2] as *mut bool) = r.chance(3); // updateLoopsOnMouseUp
    *(p[3] as *mut bool) = r.chance(3); // writeSampleFlag
    *(p[5] as *mut i32) = if r.chance(2) { -1 } else { r.below(640) as i32 }; // smpEd_OldSmpPosLine
    for k in 14..=18 {
        *(p[k] as *mut i32) = r.below(700) as i32 - 30; // lastMouseX/Y, lastDrawX/Y, mouseXOffs
    }
    *(p[16] as *mut i32) = r.below(cur_len() as u64 + 1) as i32; // lastDrawX (a sample position)
    *(p[17] as *mut i32) = r.below(256) as i32; // lastDrawY
    let s = getCurSample();
    let len = cur_len();
    let (ls, ll) = if !s.is_null() && !r.chance(3) {
        ((*s).loopStart, (*s).loopLength)
    } else {
        let a = r.below(len as u64 + 1) as i32;
        (a, r.below((len - a) as u64 + 1) as i32)
    };
    *(p[19] as *mut i32) = ls;
    *(p[20] as *mut i32) = ll;

    // the copy buffer
    let buf = p[1] as *mut *mut i8;
    if !(*buf).is_null() {
        free(*buf as *mut c_void);
        *buf = std::ptr::null_mut();
    }
    *(p[8] as *mut i32) = 0;
    *(p[9] as *mut i32) = 8;
    *(p[4] as *mut bool) = false;
    if !r.chance(3) {
        let bits = r.of(&[8, 16]);
        let size = if r.chance(4) { 1 + r.below(3) as i32 } else { 1 + r.below(2000) as i32 };
        let n = (size << (bits == 16) as i32) as usize;
        *buf = malloc(n) as *mut i8;
        for i in 0..n {
            *(*buf).add(i) = r.next() as i8;
        }
        *(p[8] as *mut i32) = size;
        *(p[9] as *mut i32) = bits;
        if r.chance(3) {
            // a copied whole sample (the sample info for pasting into an empty sample)
            let cs = &mut *(p[24] as *mut Sample);
            *cs = std::mem::zeroed();
            cs.length = size;
            cs.flags = if bits == 16 { SAMPLE_16BIT } else { 0 };
            if r.chance(2) {
                cs.flags |= LOOP_FORWARD;
                cs.loopStart = r.below(size as u64) as i32;
                cs.loopLength = 1 + r.below((size - cs.loopStart) as u64) as i32;
            }
            cs.volume = r.below(65) as u8;
            cs.panning = r.next() as u8;
            cs.relativeNote = r.below(20) as i8 - 10;
            cs.finetune = r.next() as i8;
            cs.name[0] = b'x' as c_char;
            *(p[4] as *mut bool) = true;
        }
    }

    // the mouse
    mouse.x = r.below(660) as i32 - 10;
    mouse.y = 160 + r.below(200) as i32;
    mouse.leftButtonPressed = r.chance(2);
    mouse.rightButtonPressed = !mouse.leftButtonPressed && r.chance(2);

    // the loop pins as drawn, the playback position
    test_set_sprite_x(0, r.below(660) as i16 - 16);
    test_set_sprite_x(1, r.below(660) as i16 - 16);
    for c in lastChInstr.iter_mut().take(4) {
        let other = r.below(NUM_TEST_INSTR as u64) as u8;
        c.instrNum = r.of(&[130, editor.curInstr, other]);
        c.smpNum = if r.chance(2) { editor.curSmp } else { r.below(7) as u8 };
    }
    let mut sc = test_scope_state();
    let scopes = sc.as_mut_ptr() as *mut Scope;
    for ch in 0..4 {
        let s = &mut *scopes.add(ch);
        s.active = !r.chance(4);
        s.sampleEnd = if len > 0 { len } else { r.below(100) as i32 };
        s.position = r.below(s.sampleEnd as u64 + 3) as i32 - 1;
        s.loopStart = r.below(s.sampleEnd as u64 + 1) as i32;
        s.samplingBackwards = r.chance(4);
    }
    test_set_scope_state(&sc);
    if r.chance(2) {
        // (the playback line last drawn next to where it goes now)
        let sc = &*scopes.add(editor.curSmpChannel as usize);
        let col = (sc.position as f64 * *(p[22] as *const f64) + 0.5 - *(p[21] as *const f64)) as i32;
        *(p[5] as *mut i32) = col + r.below(3) as i32 - 1;
    }

    crate::widgets::textboxes::updateTextBoxPointers();
}

/* ------------------------------ snapshots ------------------------------ */

unsafe fn sample_view(s: &Sample) -> (Vec<u8>, Option<Vec<u8>>) {
    let mut c = *s;
    c.dataPtr = std::ptr::null_mut();
    c.origDataPtr = std::ptr::null_mut();
    // (saved points from past the sample's end: the allocation's padding)
    for (i, f) in c.fixedSmp.iter_mut().enumerate() {
        if c.fixedPos as i64 + i as i64 >= c.length as i64 {
            *f = 0;
        }
    }
    // the data with the interpolation taps fixSample() writes: before the
    // start, and after the loop or (without a loop) after the end
    let data = (!s.dataPtr.is_null()).then(|| {
        let bps = if s.flags & SAMPLE_16BIT != 0 { 2 } else { 1 };
        let len = s.length.max(0) as usize;
        let end = if len == 0 {
            0
        } else if s.isFixed {
            len.max(s.fixedPos.max(0) as usize + MAX_RIGHT_TAPS)
        } else if s.flags & 3 == 0 || s.loopLength <= 0 {
            len + MAX_RIGHT_TAPS
        } else {
            len
        };
        let before = if len == 0 { 0 } else { MAX_LEFT_TAPS };
        std::slice::from_raw_parts((s.dataPtr as *const u8).sub(before * bps), (before + end) * bps).to_vec()
    });
    (bytes(&c).to_vec(), data)
}

type InstrView = Option<(Vec<u8>, Vec<(Vec<u8>, Option<Vec<u8>>)>)>;

unsafe fn instr_view(i: usize) -> InstrView {
    (!instr[i].is_null()).then(|| {
        let mut h = *instr[i];
        for s in h.smp.iter_mut() {
            *s = std::mem::zeroed();
        }
        (bytes(&h).to_vec(), (*instr[i]).smp.iter().map(|s| sample_view(s)).collect())
    })
}

/// The statics (the copy buffer by its contents, smpCopySample without pointers).
unsafe fn statics_view() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let p = test_static_ptrs();
    let mut v = Vec::new();
    v.extend(std::slice::from_raw_parts(p[0] as *const u8, 64));
    for k in [2usize, 3, 4] {
        v.push(*(p[k] as *const bool) as u8);
    }
    for k in (5..=20).chain([25, 26]) {
        v.extend((*(p[k] as *const i32)).to_ne_bytes());
    }
    for k in 21..=23 {
        v.extend((*(p[k] as *const f64)).to_bits().to_ne_bytes());
    }
    let mut cs = *(p[24] as *const Sample);
    cs.dataPtr = std::ptr::null_mut();
    cs.origDataPtr = std::ptr::null_mut();
    let buf = *(p[1] as *const *mut i8);
    let n = (*(p[8] as *const i32)).max(0) as usize * if *(p[9] as *const i32) == 16 { 2 } else { 1 };
    let contents = if buf.is_null() { vec![0xEE] } else { std::slice::from_raw_parts(buf as *const u8, n).to_vec() };
    (v, bytes(&cs).to_vec(), contents)
}

#[derive(PartialEq)]
struct Snap {
    ret: i64,
    statics: (Vec<u8>, Vec<u8>, Vec<u8>),
    instrs: Vec<InstrView>,
    editor: Vec<u8>,
    ui: Vec<u8>,
    mouse: Vec<u8>,
    sprites: Vec<(i16, i16, usize)>,
    captions: Vec<u8>,
    widgets: Vec<u8>,
    radio: Vec<u8>,
    check: Vec<u8>,
    scroll: Vec<u8>,
    messages: Vec<String>,
    fb: Vec<u32>,
}

unsafe fn c_text(p: *const c_char) -> Vec<u8> {
    if p.is_null() {
        Vec::new()
    } else {
        CStr::from_ptr(p).to_bytes().to_vec()
    }
}

unsafe fn snap(ret: i64, fb: &[u32], messages: Vec<String>) -> Snap {
    let mut captions = Vec::new();
    let mut p = std::ptr::read(&pushButtons);
    for b in p.iter_mut() {
        captions.extend(c_text(b.caption));
        captions.push(0);
        captions.extend(c_text(b.caption2));
        captions.push(0);
        b.caption = std::ptr::null_mut();
        b.caption2 = std::ptr::null_mut();
    }
    Snap {
        ret,
        statics: statics_view(),
        instrs: (0..=128).map(|i| instr_view(i)).collect(),
        editor: bytes(&editor).to_vec(),
        ui: bytes(&ui).to_vec(),
        mouse: bytes(&mouse).to_vec(),
        sprites: sprites.iter().map(|s| (s.newX, s.newY, s.data as usize)).collect(),
        captions,
        widgets: bytes(&p).to_vec(),
        radio: bytes(&radioButtons).to_vec(),
        check: bytes(&checkBoxes).to_vec(),
        scroll: bytes(&scrollBars).to_vec(),
        messages,
        fb: fb.to_vec(),
    }
}

fn first_diff(a: &[u8], b: &[u8]) -> Option<usize> {
    (0..a.len().min(b.len())).find(|&i| a[i] != b[i]).or((a.len() != b.len()).then_some(a.len().min(b.len())))
}

fn describe(c: &Snap, r: &Snap) -> String {
    let mut d = Vec::new();
    if c.ret != r.ret {
        d.push(format!("return value: C {} / Rust {}", c.ret, r.ret));
    }
    if c.statics.0 != r.statics.0 {
        // (bytes 67.. are the i32 statics from smpEd_OldSmpPosLine on, in test_static_ptrs() order (5..=20, 25, 26))
        let i32s = |v: &[u8]| (0..18).map(|k| i32::from_ne_bytes(v[67 + k * 4..71 + k * 4].try_into().unwrap())).collect::<Vec<_>>();
        d.push(format!("statics (byte {:?}): C {:?} / Rust {:?}", first_diff(&c.statics.0, &r.statics.0), i32s(&c.statics.0), i32s(&r.statics.0)));
    }
    if c.statics.1 != r.statics.1 {
        d.push(format!("smpCopySample (byte {:?})", first_diff(&c.statics.1, &r.statics.1)));
    }
    if c.statics.2 != r.statics.2 {
        d.push(format!("copy buffer (byte {:?} of {}/{})", first_diff(&c.statics.2, &r.statics.2), c.statics.2.len(), r.statics.2.len()));
    }
    for i in 0..c.instrs.len() {
        match (&c.instrs[i], &r.instrs[i]) {
            (Some(a), Some(b)) if a != b => {
                if a.0 != b.0 {
                    d.push(format!("instrument {i} header (byte {:?})", first_diff(&a.0, &b.0)));
                }
                for j in 0..16 {
                    if a.1[j].0 != b.1[j].0 {
                        d.push(format!("instrument {i} sample {j} header (byte {:?})", first_diff(&a.1[j].0, &b.1[j].0)));
                    }
                    if a.1[j].1 != b.1[j].1 {
                        let (x, y) = (a.1[j].1.clone().unwrap_or_default(), b.1[j].1.clone().unwrap_or_default());
                        if let Some(k) = first_diff(&x, &y) {
                            let lo = k.saturating_sub(4);
                            d.push(format!("C {:?} / Rust {:?} (from 0: C {:?} / Rust {:?}; header C {:?} / Rust {:?})", &x[lo..(k + 4).min(x.len())], &y[lo..(k + 4).min(y.len())], &x[..20.min(x.len())], &y[..20.min(y.len())], &a.1[j].0[32..64], &b.1[j].0[32..64]));
                        }
                        d.push(format!("instrument {i} sample {j} data (byte {:?} of {}/{})", first_diff(&x, &y), x.len(), y.len()));
                    }
                }
            }
            (a, b) if a.is_some() != b.is_some() => d.push(format!("instrument {i}: C {} / Rust {}", a.is_some(), b.is_some())),
            _ => {}
        }
    }
    macro_rules! chk {
        ($($f:ident),*) => {
            $(
                if c.$f != r.$f {
                    d.push(format!("{} (byte {:?})", stringify!($f), first_diff(&c.$f, &r.$f)));
                }
            )*
        };
    }
    chk!(editor, ui, mouse, captions, widgets, radio, check, scroll);
    if c.editor != r.editor {
        let i = first_diff(&c.editor, &r.editor).unwrap();
        d.push(format!("editor bytes {}..: C {:?} / Rust {:?} (curSmp at {}, currVolEnvPoint at {})", i.saturating_sub(4), &c.editor[i.saturating_sub(4)..i + 4], &r.editor[i.saturating_sub(4)..i + 4],
            std::mem::offset_of!(crate::ft2_structs::Editor, curSmp), std::mem::offset_of!(crate::ft2_structs::Editor, currVolEnvPoint)));
    }
    if c.sprites != r.sprites {
        d.push(format!("sprites: C {:?} / Rust {:?}", c.sprites, r.sprites));
    }
    if c.messages != r.messages {
        d.push(format!("messages: C {:?} / Rust {:?}", c.messages, r.messages));
    }
    if c.fb != r.fb {
        let i = (0..FB_LEN).find(|&i| c.fb[i] != r.fb[i]).unwrap();
        let i32s = |v: &[u8]| (0..18).map(|k| i32::from_ne_bytes(v[67 + k * 4..71 + k * 4].try_into().unwrap())).collect::<Vec<_>>();
        let f64s = |v: &[u8]| (0..3).map(|k| f64::from_bits(u64::from_ne_bytes(v[139 + k * 8..147 + k * 8].try_into().unwrap()))).collect::<Vec<_>>();
        d.push(format!("statics {:?} {:?}", i32s(&c.statics.0), f64s(&c.statics.0)));
        let diffs: Vec<usize> = (0..FB_LEN).filter(|&i| c.fb[i] != r.fb[i]).collect();
        for &k in diffs.iter().take(6) {
            d.push(format!("({}, {}): C {:x} / Rust {:x}", k % SCREEN_W, k / SCREEN_W, c.fb[k], r.fb[k]));
        }
        let cols: std::collections::BTreeSet<usize> = diffs.iter().map(|i| i % SCREEN_W).collect();
        d.push(format!("framebuffer at ({}, {}): {} pixels, columns {:?}", i % SCREEN_W, i / SCREEN_W, diffs.len(), cols.iter().take(20).collect::<Vec<_>>()));
    }
    d.join(", ")
}

/* ------------------------------- state --------------------------------- */

struct State {
    statics: Vec<Vec<u8>>,
    copyBuff: Option<Vec<u8>>,
    editor: Vec<u8>,
    ui: Vec<u8>,
    mouse: Vec<u8>,
    keyb: Vec<u8>,
    widgets: [Vec<u8>; 5],
    sprites: Vec<(i16, i16, usize)>,
    channels: Vec<u8>,
    scopes: Vec<u8>,
    lastChInstr: Vec<u8>,
    instrs: Vec<Option<(Instr, Vec<Option<Vec<u8>>>)>>,
    textIntoInstr: Vec<(usize, usize, usize)>,
    fb: Vec<u32>,
}

/// The sizes of test_static_ptrs()'s statics.
const STATIC_SIZES: [usize; 27] = [64, 8, 1, 1, 1, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 8, 8, 8, std::mem::size_of::<Sample>(), 4, 4];

unsafe fn allocation(s: &Sample) -> Option<Vec<u8>> {
    (!s.origDataPtr.is_null()).then(|| {
        let n = s.length.max(0) as usize * if s.flags & SAMPLE_16BIT != 0 { 2 } else { 1 } + SAMPLE_PAD_LENGTH;
        std::slice::from_raw_parts(s.origDataPtr as *const u8, n).to_vec()
    })
}

unsafe fn save_state(fb: &[u32]) -> State {
    let p = test_static_ptrs();
    let buf = *(p[1] as *const *mut i8);
    let n = (*(p[8] as *const i32)).max(0) as usize * if *(p[9] as *const i32) == 16 { 2 } else { 1 };
    State {
        statics: (0..27).map(|k| std::slice::from_raw_parts(p[k] as *const u8, STATIC_SIZES[k]).to_vec()).collect(),
        copyBuff: (!buf.is_null()).then(|| std::slice::from_raw_parts(buf as *const u8, n).to_vec()),
        editor: bytes(&editor).to_vec(),
        ui: bytes(&ui).to_vec(),
        mouse: bytes(&mouse).to_vec(),
        keyb: bytes(&keyb).to_vec(),
        widgets: [
            bytes(&pushButtons).to_vec(),
            bytes(&radioButtons).to_vec(),
            bytes(&checkBoxes).to_vec(),
            bytes(&scrollBars).to_vec(),
            bytes(&textBoxes).to_vec(),
        ],
        sprites: sprites.iter().map(|s| (s.newX, s.newY, s.data as usize)).collect(),
        channels: bytes(&channel).to_vec(),
        scopes: test_scope_state(),
        lastChInstr: bytes(&lastChInstr).to_vec(),
        instrs: (1..=128)
            .map(|i| (!instr[i].is_null()).then(|| (*instr[i], (*instr[i]).smp.iter().map(|s| allocation(s)).collect())))
            .collect(),
        textIntoInstr: textBoxes
            .iter()
            .enumerate()
            .filter_map(|(t, tb)| {
                let p = tb.textPtr as usize;
                (1..=128usize).find_map(|i| {
                    let base = instr[i] as usize;
                    (!instr[i].is_null() && p >= base && p < base + std::mem::size_of::<Instr>()).then_some((t, i, p - base))
                })
            })
            .collect(),
        fb: fb.to_vec(),
    }
}

unsafe fn restore_state(st: &State, fb: &mut [u32]) {
    let p = test_static_ptrs();
    let buf = p[1] as *mut *mut i8;
    if !(*buf).is_null() {
        free(*buf as *mut c_void);
    }
    for k in 0..27 {
        if k != 1 {
            std::ptr::copy_nonoverlapping(st.statics[k].as_ptr(), p[k] as *mut u8, STATIC_SIZES[k]);
        }
    }
    *buf = match &st.copyBuff {
        Some(b) => {
            let m = malloc(b.len().max(1)) as *mut i8;
            std::ptr::copy_nonoverlapping(b.as_ptr(), m as *mut u8, b.len());
            m
        }
        None => std::ptr::null_mut(),
    };

    copy_into(&mut ui, &st.ui);
    copy_into(&mut mouse, &st.mouse);
    copy_into(&mut keyb, &st.keyb);
    copy_into(&mut pushButtons, &st.widgets[0]);
    copy_into(&mut radioButtons, &st.widgets[1]);
    copy_into(&mut checkBoxes, &st.widgets[2]);
    copy_into(&mut scrollBars, &st.widgets[3]);
    copy_into(&mut textBoxes, &st.widgets[4]);
    for (s, &(x, y, d)) in sprites.iter_mut().zip(&st.sprites) {
        s.newX = x;
        s.newY = y;
        s.data = d as *const u8;
    }
    for (k, saved) in st.instrs.iter().enumerate() {
        let i = k + 1;
        freeInstr(i as i32);
        let Some((header, data)) = saved else { continue };
        assert!(allocateInstr(i as i16));
        *instr[i] = *header;
        for (j, d) in data.iter().enumerate() {
            let s = &mut (*instr[i]).smp[j];
            s.origDataPtr = std::ptr::null_mut();
            s.dataPtr = std::ptr::null_mut();
            if let Some(bytes) = d {
                assert!(allocateSmpData(s, s.length, s.flags & SAMPLE_16BIT != 0));
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), s.origDataPtr as *mut u8, bytes.len());
            }
        }
    }
    for &(t, i, offset) in &st.textIntoInstr {
        textBoxes[t].textPtr = (instr[i] as *mut u8).add(offset) as *mut c_char;
    }
    // (after freeInstr(): it resets the channels playing the instrument)
    copy_into(&mut channel, &st.channels);
    // (after freeInstr() too: it stops the voices and scopes)
    copy_into(&mut editor, &st.editor);
    test_set_scope_state(&st.scopes);
    copy_into(&mut lastChInstr, &st.lastChInstr);
    fb.copy_from_slice(&st.fb);
}

/* ------------------------------ the steps ------------------------------ */

#[derive(Clone, Debug)]
enum Op {
    Plain(usize, Vec<i32>),
    Write(bool),
    Scroll(u32),
    Line(i32, i32, i32, i32),
    MouseDown(bool),
    Sanitize(Vec<u8>),
    Fix(bool),
    Clone(u8, u8),
    CurSample,
    Value(i32, Option<i32>),
    Range,
}

unsafe fn run_op(op: &Op, rust: bool) -> i64 {
    QUEUE.clear();
    let ret = match op {
        Op::Plain(i, keys) => {
            QUEUE.extend(keys.iter().copied());
            if rust { PLAIN[*i].1() } else { PLAIN[*i].2() }
            0
        }
        Op::Write(force) => {
            if rust { writeSample(*force) } else { ref_writeSample(*force) }
            0
        }
        Op::Scroll(pos) => {
            if rust { scrollSampleData(*pos) } else { ref_scrollSampleData(*pos) }
            0
        }
        &Op::Line(x1, x2, y1, y2) => {
            if rust { sampleLine(x1, x2, y1, y2) } else { ref_sampleLine(x1, x2, y1, y2) }
            0
        }
        Op::MouseDown(held) => {
            if rust { handleSampleDataMouseDown(*held) } else { ref_handleSampleDataMouseDown(*held) }
            0
        }
        Op::Sanitize(b) => {
            let mut s: Sample = std::mem::zeroed();
            std::ptr::copy_nonoverlapping(b.as_ptr(), &mut s as *mut Sample as *mut u8, b.len().min(std::mem::size_of::<Sample>()));
            s.dataPtr = std::ptr::null_mut();
            s.origDataPtr = std::ptr::null_mut();
            if rust { sanitizeSample(&mut s) } else { ref_sanitizeSample(&mut s) }
            bytes(&s).iter().fold(0i64, |h, &x| h.wrapping_mul(31).wrapping_add(x as i64))
        }
        Op::Fix(fix) => {
            let s = getCurSample();
            if !s.is_null() {
                match (fix, rust) {
                    (true, true) => fixSample(s),
                    (true, false) => ref_fixSample(s),
                    (false, true) => unfixSample(s),
                    (false, false) => ref_unfixSample(s),
                }
            }
            0
        }
        &Op::Clone(i, j) => {
            // instrument i's sample j (or none) into the current sample
            let src = if instr[i as usize].is_null() || j >= 16 {
                std::ptr::null_mut()
            } else {
                std::ptr::addr_of_mut!((*instr[i as usize]).smp[j as usize])
            };
            let dst = getCurSample();
            if dst.is_null() || src == dst {
                0
            } else if rust {
                cloneSample(src, dst) as i64
            } else {
                ref_cloneSample(src, dst) as i64
            }
        }
        Op::CurSample => {
            let s = if rust { getCurSample() } else { ref_getCurSample() };
            if s.is_null() {
                -1
            } else {
                (s as usize - instr[editor.curInstr as usize] as usize) as i64
            }
        }
        &Op::Value(pos, put) => {
            let s = getCurSample();
            if s.is_null() || (*s).dataPtr.is_null() {
                0
            } else {
                let b16 = (*s).flags & SAMPLE_16BIT != 0;
                let pos = pos.rem_euclid((*s).length);
                match (put, rust) {
                    (Some(v), true) => putSampleValue((*s).dataPtr, pos, v as f64 * 0.75, b16),
                    (Some(v), false) => ref_putSampleValue((*s).dataPtr, pos, v as f64 * 0.75, b16),
                    _ => {}
                }
                let v = if rust { getSampleValue((*s).dataPtr, pos, b16) } else { ref_getSampleValue((*s).dataPtr, pos, b16) };
                v as i64
            }
        }
        Op::Range => {
            if rust {
                (getSampleRangeStart() as i64) << 40 | (getSampleRangeEnd() as i64) << 20 | getSampleRangeLength() as i64
            } else {
                (ref_getSampleRangeStart() as i64) << 40 | (ref_getSampleRangeEnd() as i64) << 20 | ref_getSampleRangeLength() as i64
            }
        }
    };
    QUEUE.clear();
    ret
}

fn random_op(r: &mut Rng) -> Op {
    match r.below(40) {
        0..=21 => {
            let i = r.below(PLAIN.len() as u64) as usize;
            // the dialogs' answers (yes/OK or no/cancel)
            let keys = vec![if r.chance(2) { SDLK_RETURN } else { SDLK_ESCAPE }];
            Op::Plain(i, keys)
        }
        22 | 23 => Op::Write(r.chance(2)),
        24 => Op::Scroll(r.below(3000) as u32),
        25 => {
            let x1 = r.below(632) as i32;
            let x2 = if r.chance(3) { x1 } else { r.below(632) as i32 };
            Op::Line(x1, x2, 174 + r.below(154) as i32, 174 + r.below(154) as i32)
        }
        26..=31 => Op::MouseDown(r.chance(2)),
        32 => Op::Sanitize((0..std::mem::size_of::<Sample>()).map(|_| r.next() as u8).collect()),
        33 => Op::Fix(r.chance(2)),
        34 => Op::Clone(r.below(NUM_TEST_INSTR as u64) as u8, r.below(8) as u8),
        35 => Op::CurSample,
        36 | 37 => Op::Value(r.below(100000) as i32, r.chance(2).then(|| r.below(100000) as i32 - 50000)),
        _ => Op::Range,
    }
}

/// Positions the mouse for a mouse step: on the sample data, or on a loop pin.
unsafe fn place_mouse(r: &mut Rng, op: &Op) {
    if !matches!(op, Op::MouseDown(_) | Op::Plain(..)) {
        return;
    }
    match r.below(4) {
        0 => {
            let x = crate::ft2_video::getSpritePosX(0);
            mouse.x = x + r.below(19) as i32 - 1;
            mouse.y = 174 + r.below(10) as i32;
        }
        1 => {
            let x = crate::ft2_video::getSpritePosX(1);
            mouse.x = x + r.below(19) as i32 - 1;
            mouse.y = 318 + r.below(10) as i32;
        }
        _ => {
            if r.chance(2) {
                mouse.x = r.below(660) as i32 - 10;
            } else {
                mouse.x += r.below(41) as i32 - 20;
            }
            mouse.y = 170 + r.below(165) as i32;
        }
    }
}

/// The main loop's handling of editor.updateCurSmp (ft2_events.c).
unsafe fn main_loop_updates() {
    if editor.updateCurSmp {
        editor.updateCurSmp = false;
        updateNewInstrument();
        updateNewSample();
        setMouseBusy(false);
    }
}

/// Whether the app can't make this call: a radio button's callback only runs
/// for an unchecked button, so the bit depth buttons are only used on a
/// sample of the other depth.
unsafe fn unreachable(op: &Op) -> bool {
    let Op::Plain(i, _) = op else { return false };
    let s = getCurSample();
    let is16 = !s.is_null() && (*s).flags & SAMPLE_16BIT != 0;
    match PLAIN[*i].0 {
        "rbSample8bit" => !is16,
        "rbSample16bit" => is16,
        _ => false,
    }
}

/// A frame of the sample editor while its sample plays: nothing else to
/// redraw, the scope on the current sample, the line last drawn near where
/// it goes.
unsafe fn playing_line(r: &mut Rng) {
    let p = test_static_ptrs();
    *(p[3] as *mut bool) = false; // writeSampleFlag
    *(p[10] as *mut i32) = smpEd_Rx1;
    *(p[11] as *mut i32) = smpEd_Rx2;
    *(p[12] as *mut i32) = *(p[6] as *const i32);
    *(p[13] as *mut i32) = *(p[7] as *const i32);
    ui.sampleEditorShown = true;
    editor.samplingAudioFlag = false;
    let ch = editor.curSmpChannel as usize;
    lastChInstr[ch].instrNum = editor.curInstr;
    lastChInstr[ch].smpNum = editor.curSmp;
    let len = cur_len();
    let mut sc = test_scope_state();
    let s = &mut *(sc.as_mut_ptr() as *mut Scope).add(ch);
    s.active = true;
    s.samplingBackwards = false;
    s.sampleEnd = len.max(1);
    s.position = r.below(len.max(1) as u64) as i32;
    test_set_scope_state(&sc);
    let col = (s.position as f64 * *(p[22] as *const f64) + 0.5 - *(p[21] as *const f64)) as i32;
    *(p[5] as *mut i32) = col + r.below(3) as i32 - 1;
}

/// The range and view as a frame leaves them: the screen's redraw
/// (writeSample()) keeps them inside the current sample before anything can
/// use them.
unsafe fn frame_clamp() {
    let p = test_static_ptrs();
    let (len, view, scr) = (cur_len(), *(p[6] as *const i32), *(p[7] as *const i32));
    if smpEd_Rx1 > smpEd_Rx2 || smpEd_Rx2 > len || smpEd_Rx1 < 0 || scr < 0 || scr + view > len {
        writeSample(DONT_FORCE_SAMPLE_REDRAW);
    }
}

/// Whether the step would hit one of the fixed C bugs (see the tests below).
unsafe fn hits_fixed_bug(op: &Op) -> bool {
    let Op::Plain(i, _) = op else { return false };
    let name = PLAIN[*i].0;
    let p = test_static_ptrs();
    let copySize = *(p[8] as *const i32);
    let s = getCurSample();
    if name == "rbSample16bit" && !s.is_null() && !(*s).dataPtr.is_null() && (*s).loopStart + (*s).loopLength > (*s).length >> 1 {
        // the C kept a loop past the halved length (its "No" answer: see reinterpret_to_16_bit_keeps_the_loop_inside)
        return matches!(op, Op::Plain(_, keys) if keys.first() != Some(&SDLK_RETURN));
    }
    if name == "sampPaste" && !s.is_null() && !(*s).dataPtr.is_null() && smpEd_Rx2 != 0 && smpEd_Rx1 <= smpEd_Rx2 {
        // the C moved the loop by the wrong amount when the range length changes
        let (rx1, rx2) = (smpEd_Rx1, smpEd_Rx2);
        return rx2 - rx1 != copySize && rx2 != rx1 && ((*s).loopStart > rx2 || (*s).loopStart + (*s).loopLength > rx2);
    }
    false
}

/// What the tests change that other tests use: the scopes, lastChInstr, the
/// loop pin sprites (restored by teardown()).
static mut SAVED: Option<(Vec<u8>, Vec<u8>, Vec<(i16, i16, i16, usize)>)> = None;

unsafe fn setup(fb: &mut [u32]) {
    SAVED = Some((
        test_scope_state(),
        bytes(&lastChInstr).to_vec(),
        (0..2).map(|i| (crate::ft2_video::getSpritePosX(i) as i16, sprites[i as usize].newX, sprites[i as usize].newY, sprites[i as usize].data as usize)).collect(),
    ));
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
    // (setupGUI()'s file name buffers)
    static mut NAMES: [[c_char; 4096]; 2] = [[0; 4096]; 2];
    editor.tmpFilenameU = NAMES[0].as_mut_ptr() as _;
    editor.tmpInstrFilenameU = NAMES[1].as_mut_ptr() as _;
    TEST_POLL_EVENT = Some(poll);
    crate::ft2_sample_ed_features::TEST_SPAWN = Some(run_inline);
    // the C file's statics are the Rust ones
    let p = test_static_ptrs();
    ref_sampleEdBind(p.as_ptr());
}

unsafe fn teardown() {
    if let Some((scopes, last, pins)) = SAVED.take() {
        test_set_scope_state(&scopes);
        copy_into(&mut lastChInstr, &last);
        for (i, &(x, nx, ny, d)) in pins.iter().enumerate() {
            test_set_sprite_x(i, x);
            sprites[i].newX = nx;
            sprites[i].newY = ny;
            sprites[i].data = d as *const u8;
        }
    }
    TEST_POLL_EVENT = None;
    crate::ft2_sample_ed_features::TEST_SPAWN = None;
    QUEUE.clear();
    clearCopyBuffer();
    freeAllInstr();
    resetChannels();
}

fn take_messages() -> Vec<String> {
    std::mem::take(&mut *TEST_THREADSAFE_LOG.lock().unwrap_or_else(|e| e.into_inner()))
}

#[test]
fn sample_ed_matches_c() {
    let _g = crate::test_support::lock_globals();
    let sessions: usize = std::env::var("FT2_TEST_SAMPLE_ED_SESSIONS").ok().and_then(|v| v.parse().ok()).unwrap_or(6000);
    let verbose = std::env::var_os("FT2_TEST_VERBOSE").is_some();
    let mut r = Rng(0x5A3B_1E0D);

    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_ui = std::ptr::read(&ui);
        let saved_editor = std::ptr::read(&editor);
        let saved_config = std::ptr::read(&config);
        let saved_mouse = std::ptr::read(&mouse);
        let saved_video = (video.fullscreen, video.renderW, video.displayW);
        setup(&mut fb);
        take_messages();

        let mut steps = 0usize;
        let mut skipped = 0usize;
        for session in 0..sessions {
            install_instruments(&mut r);
            random_state(&mut r);
            fb.iter_mut().enumerate().for_each(|(i, px)| *px = ((i % 16) as u32) << 24);

            for step in 0..1 + r.below(14) {
                if r.chance(8) {
                    random_state(&mut r);
                } else if r.chance(6) {
                    random_view(&mut r);
                }
                let mut op = random_op(&mut r);
                place_mouse(&mut r, &op);
                if let Op::Scroll(pos) = &mut op {
                    // (the scroll bar's range: 0..=length - view)
                    let view = *(test_static_ptrs()[6] as *const i32);
                    *pos %= (cur_len() - view).max(0) as u32 + 1;
                }
                if unreachable(&op) {
                    op = Op::Range;
                }
                if hits_fixed_bug(&op) {
                    skipped += 1;
                    op = Op::Range;
                }
                // (a copy or cut clears the "whole sample copied" flag in the Rust, not in the C:
                // see partial_copy_after_whole_copy)
                if let Op::Plain(i, _) = op {
                    if matches!(PLAIN[i].0, "sampCopy" | "sampCut") {
                        *(test_static_ptrs()[4] as *mut bool) = false;
                    }
                }
                if verbose {
                    let cs = getCurSample();
                    if !cs.is_null() {
                        let p = test_static_ptrs();
                        eprintln!("  smp len={} loop={}+{} flags={} fixed={} at {} range={}..{} view={}+{}", (*cs).length, (*cs).loopStart, (*cs).loopLength, (*cs).flags, (*cs).isFixed, (*cs).fixedPos, smpEd_Rx1, smpEd_Rx2, *(p[7] as *const i32), *(p[6] as *const i32));
                    }
                    eprintln!("session {session} step {step}: {op:?} cur={}/{} src={}/{} null={} play={}/{}", editor.curInstr, editor.curSmp, editor.srcInstr, editor.srcSmp, instr[editor.curInstr as usize].is_null(), editor.curPlayInstr, editor.curPlaySmp);
                }

                if verbose {
                    let p = test_static_ptrs();
                    let sc = test_scope_state();
                    let scopes = sc.as_ptr() as *const Scope;
                    let ch = editor.curSmpChannel as usize;
                    let pos = (*scopes.add(ch)).position;
                    let mul = *(p[22] as *const f64);
                    let scaled = *(p[21] as *const f64);
                    eprintln!("  pos={pos} mul={mul:e} scaled={scaled} plain={} fma={}", (pos as f64 * mul + 0.5) - scaled, (pos as f64).mul_add(mul, 0.5) - scaled);
                }
                frame_clamp();
                if let Op::Plain(i, _) = op {
                    if PLAIN[i].0 == "handleSamplerRedrawing" && r.chance(2) {
                        playing_line(&mut r);
                    }
                }
                let pre = save_state(&fb);
                let cret = run_op(&op, false);
                main_loop_updates();
                let c = snap(cret, &fb, take_messages());
                restore_state(&pre, &mut fb);
                let rret = run_op(&op, true);
                main_loop_updates();
                let rs = snap(rret, &fb, take_messages());

                if c != rs {
                    panic!("session {session} step {step} ({op:?}): {}", describe(&c, &rs));
                }
                steps += 1;
            }
        }
        eprintln!("sample_ed: {sessions} sessions, {steps} steps identical ({skipped} steps kept off the fixed loop bugs)");

        teardown();
        std::ptr::write(&mut ui, saved_ui);
        std::ptr::write(&mut editor, saved_editor);
        std::ptr::write(&mut config, saved_config);
        std::ptr::write(&mut mouse, saved_mouse);
        (video.fullscreen, video.renderW, video.displayW) = saved_video;
        video.frameBuffer = saved_fb;
    }
}

/* ------------------------------- the fixes ----------------------------- */

/// A sample of 100 8-bit points with a loop at 60..80, the range 10..30
/// marked and `copy` points in the copy buffer.
unsafe fn paste_setup(copy: i32) {
    freeAllInstr();
    assert!(allocateInstr(1));
    editor.curInstr = 1;
    editor.curSmp = 0;
    let s = &mut (*instr[1]).smp[0];
    assert!(allocateSmpData(s, 100, false));
    for i in 0..100 {
        *s.dataPtr.add(i) = i as i8;
    }
    s.length = 100;
    s.flags = LOOP_FORWARD;
    s.loopStart = 60;
    s.loopLength = 20;
    fixSample(s);

    clearCopyBuffer();
    let p = test_static_ptrs();
    let buf = malloc(copy as usize) as *mut i8;
    std::ptr::write_bytes(buf, 0x7F, copy as usize);
    *(p[1] as *mut *mut i8) = buf;
    *(p[8] as *mut i32) = copy;
    *(p[9] as *mut i32) = 8;
    smpEd_Rx1 = 10;
    smpEd_Rx2 = 30;
}

/// Pasting over a marked range moves the loop by the change in length (the
/// C moved it by the copied length plus the range length, here destroying
/// the loop).
#[test]
fn paste_moves_the_loop_by_the_size_change() {
    let _g = crate::test_support::lock_globals();
    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_editor = std::ptr::read(&editor);
        let saved_ui = std::ptr::read(&ui);
        setup(&mut fb);
        crate::test_support::zero_ui();

        for (copy, rust) in [(5, true), (5, false), (35, true)] {
            paste_setup(copy);
            if rust {
                sampPaste();
            } else {
                ref_sampPaste();
            }
            let s = &(*instr[1]).smp[0];
            assert_eq!(s.length, 100 - 20 + copy);
            let want = 60 - 20 + copy;
            if rust {
                // the loop moved with the data after the range
                assert_eq!((s.loopStart, s.loopLength, s.flags & 3), (want, 20, LOOP_FORWARD), "pasting {copy} points");
                assert_eq!(*s.dataPtr.add(want as usize), 60);
            } else {
                assert_ne!((s.loopStart, s.loopLength), (want, 20), "the C bug");
            }
        }
        take_messages();

        teardown();
        std::ptr::write(&mut editor, saved_editor);
        std::ptr::write(&mut ui, saved_ui);
        video.frameBuffer = saved_fb;
    }
}

/// Copying part of a sample after copying a whole one, then pasting into an
/// empty sample, gives it the copied part's length (the C kept the earlier
/// whole sample's length and loop, past the end of the new data).
#[test]
fn partial_copy_after_whole_copy() {
    let _g = crate::test_support::lock_globals();
    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_editor = std::ptr::read(&editor);
        let saved_ui = std::ptr::read(&ui);
        setup(&mut fb);
        crate::test_support::zero_ui();

        paste_setup(1);
        // copy all of it, then 10 points
        smpEd_Rx1 = 0;
        smpEd_Rx2 = 100;
        sampCopy();
        smpEd_Rx1 = 40;
        smpEd_Rx2 = 50;
        sampCopy();

        // paste into an empty sample
        editor.curSmp = 1;
        smpEd_Rx1 = 0;
        smpEd_Rx2 = 0;
        sampPaste();
        let s = &(*instr[1]).smp[1];
        assert_eq!((s.length, s.loopStart, s.loopLength, s.flags), (10, 0, 0, 0));
        assert!((0..10).all(|i| *s.dataPtr.add(i) == 40 + i as i8));
        take_messages();

        teardown();
        std::ptr::write(&mut editor, saved_editor);
        std::ptr::write(&mut ui, saved_ui);
        video.frameBuffer = saved_fb;
    }
}

/// Making a looped 8-bit sample 16-bit without converting it keeps the loop
/// inside the halved sample (the C kept the loop points, and fixSample()
/// wrote past the end of the sample data).
#[test]
fn reinterpret_to_16_bit_keeps_the_loop_inside() {
    let _g = crate::test_support::lock_globals();
    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_editor = std::ptr::read(&editor);
        let saved_ui = std::ptr::read(&ui);
        setup(&mut fb);
        crate::test_support::zero_ui();

        for (loopStart, loopLength, want) in [(60, 20, (0, 0, 0)), (40, 20, (40, 10, LOOP_FORWARD)), (10, 20, (10, 20, LOOP_FORWARD))] {
            paste_setup(1);
            let s = &mut (*instr[1]).smp[0];
            unfixSample(s);
            s.loopStart = loopStart;
            s.loopLength = loopLength;
            fixSample(s);
            QUEUE.extend([SDLK_ESCAPE]); // "Pre-convert sample data?" No
            rbSample16bit();
            let s = &(*instr[1]).smp[0];
            assert_eq!(s.length, 50);
            assert_eq!((s.loopStart, s.loopLength, s.flags & 3), want, "loop {loopStart}+{loopLength}");
            assert!(s.loopStart + s.loopLength <= s.length);
        }
        take_messages();

        teardown();
        std::ptr::write(&mut editor, saved_editor);
        std::ptr::write(&mut ui, saved_ui);
        video.frameBuffer = saved_fb;
    }
}
