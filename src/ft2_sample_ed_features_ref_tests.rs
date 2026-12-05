//! Differential test: the sample editor's Resample, Echo, Mix and Volume
//! dialogs (`ft2_sample_ed_features.rs`) against the original
//! `ft2_sample_ed_features.c` (the "features" reference group, own
//! statics). Each dialog runs in its own input loop on both sides, driven by
//! the same script through the readInput() hook: arrow buttons (held for
//! several frames), scroll bar moves, the check box, Apply/Get maximum
//! scale/Exit, Enter and Esc. The dialogs' threads run inline through the
//! thread hook. Runs are in lockstep (state saved, C run, state restored,
//! Rust run) on random instruments: 8/16-bit samples with loops, marks
//! inside/outside the sample, sources that are missing or empty. Every
//! frame drawn, the statics, the instruments and sample data, editor/ui
//! state and the widgets must match.
//!
//! After Echo, Mix and Volume, sample points may be one step apart: the C
//! build uses -ffast-math, and clang vectorized/fused their float math (the
//! volume ramp, for one, is computed as start + i * delta in vector lanes).
//! Everything else about such a run must still match.
//!
//! Known differences, checked on their own: Enter is taken once (the C
//! leaves `ui.sysReqEnterPressed` set, so it's ignored in the comparison;
//! `enter_starts_the_action_once`), and Mix into a missing instrument with a
//! source sample (the C crashes; skipped here, `mix_into_missing_instrument`).

#![allow(static_mut_refs, non_snake_case)]

use std::collections::VecDeque;
use std::ffi::{c_char, c_int, CStr};

use crate::ft2_bmp::loadBMPs;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_hpc::Hpc;
use crate::ft2_mouse::{mouse, OBJECT_ID_NONE, OBJECT_NONE};
use crate::ft2_pattern_draw::updatePattFontPtrs;
use crate::ft2_replayer::*;
use crate::ft2_sample_ed_features::*;
use crate::ft2_structs::{cursor, editor, ui};
use crate::ft2_video::{setupSprites, video, FLIP_HOOK, PAL_NUM};
use crate::widgets::checkboxes::checkBoxes;
use crate::widgets::pushbuttons::pushButtons;
use crate::widgets::radiobuttons::radioButtons;
use crate::widgets::scrollbars::{initializeScrollBars, scrollBars, setScrollBarPos};
use crate::widgets::textboxes::{textBoxes, updateTextBoxPointers};

const FB_LEN: usize = SCREEN_W * SCREEN_H;
const SAMPLE_PAD_LENGTH: usize = (crate::mixer::ft2_mix::MAX_LEFT_TAPS * 2 + 1) + crate::mixer::ft2_mix::MAX_RIGHT_TAPS * 2;

extern "C" {
    fn ref_featuresDump() -> *const c_char;
    fn ref_pbSampleResample();
    fn ref_pbSampleEcho();
    fn ref_pbSampleMix();
    fn ref_pbSampleVolume();

    fn SDL_Init(flags: u32) -> c_int;
    fn allocateSmpData(s: *mut Sample, length: i32, sample16Bit: bool) -> bool;
    fn fixSample(s: *mut Sample);
    fn updateSampleEditorSample();
    static mut smpEd_Rx1: i32;
    static mut smpEd_Rx2: i32;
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

/* --------------------------- input and threads ------------------------- */

/// One frame's input.
#[derive(Clone, Copy, Debug)]
enum Act {
    Nothing,
    Enter,
    Esc,
    /// push button `i` released (or held, for the arrows)
    Button(u16),
    /// scroll bar `i` dragged to `pos`
    Scroll(u16, u32),
    Check,
}

static mut SCRIPT: VecDeque<Act> = VecDeque::new();
static mut FRAMES: usize = 0;
static mut FRAME_HASHES: Vec<u64> = Vec::new();
/// (FT2_TEST_FEATURES_FRAMES: the first frames themselves, to find a difference)
static mut FRAME_COPIES: Vec<Vec<u32>> = Vec::new();

/// The dialogs' readInput(): the next scripted action; Esc when done.
unsafe fn read_input() {
    FRAMES += 1;
    setSyncedReplayerVars();
    let act = if FRAMES > 2000 { Act::Esc } else { SCRIPT.pop_front().unwrap_or(Act::Esc) };
    match act {
        Act::Nothing => {}
        // (as the keyboard handler does while a dialog is shown)
        Act::Enter => ui.sysReqEnterPressed = true,
        Act::Esc => ui.sysReqShown = false,
        Act::Button(i) => {
            let p = &pushButtons[i as usize];
            if p.visible {
                if let Some(f) = p.callbackFuncOnDown {
                    f();
                } else if let Some(f) = p.callbackFuncOnUp {
                    f();
                }
            }
        }
        Act::Scroll(i, pos) => {
            if scrollBars[i as usize].visible {
                setScrollBarPos(i, pos, true);
            }
        }
        Act::Check => {
            let c = &mut checkBoxes[0];
            if c.visible {
                c.checked ^= true;
                if let Some(f) = c.callbackFunc {
                    f();
                }
            }
        }
    }
}

/// Threads run inline.
unsafe fn run_inline(f: unsafe fn()) {
    f();
}

static mut DEFERRED: usize = 0;

/// Threads are counted, not run.
unsafe fn defer(_f: unsafe fn()) {
    DEFERRED += 1;
}

unsafe fn frame_hook() {
    let mut h: u64 = 0xcbf29ce484222325;
    for &px in std::slice::from_raw_parts(video.frameBuffer, FB_LEN) {
        h = (h ^ px as u64).wrapping_mul(0x100000001b3);
    }
    FRAME_HASHES.push(h);
    if FRAME_COPIES.len() < 4 && std::env::var_os("FT2_TEST_FEATURES_FRAMES").is_some() {
        FRAME_COPIES.push(std::slice::from_raw_parts(video.frameBuffer, FB_LEN).to_vec());
    }
}

/* ---------------------------- instruments ------------------------------ */

unsafe fn random_sample(r: &mut Rng, s: &mut Sample) {
    let is16 = r.chance(2);
    let len = match r.below(8) {
        0 => 1 + r.below(4) as i32,
        1 => 3000 + r.below(6000) as i32,
        _ => 16 + r.below(1500) as i32,
    };
    assert!(allocateSmpData(s, len, is16));
    let amp = [1.0, 0.5, 0.02, 0.0][r.below(4) as usize];
    let period = 4.0 + r.below(200) as f64;
    let noise = r.chance(2);
    for j in 0..len as usize {
        let v = if noise { (r.next() as i16) as f64 / 32768.0 } else { (j as f64 * std::f64::consts::TAU / period).sin() } * amp;
        if is16 {
            *(s.dataPtr as *mut i16).add(j) = (v * 32767.0) as i16;
        } else {
            *s.dataPtr.add(j) = (v * 127.0) as i8;
        }
    }
    s.length = len;
    s.volume = 64;
    s.relativeNote = r.below(120) as i8 - 48;
    s.finetune = r.next() as i8;
    s.flags = if is16 { SAMPLE_16BIT } else { 0 };
    if r.chance(2) {
        s.flags |= 1 + r.below(2) as u8;
        s.loopStart = r.below(len as u64) as i32;
        s.loopLength = 1 + r.below((len - s.loopStart) as u64) as i32;
    }
    fixSample(s);
}

unsafe fn install_instruments(r: &mut Rng) {
    freeAllInstr();
    for i in 1..=6usize {
        if r.chance(5) {
            continue;
        }
        assert!(allocateInstr(i as i16));
        for j in 0..4 {
            if !r.chance(4) {
                random_sample(r, &mut (*instr[i]).smp[j]);
            }
        }
    }
}

/* ------------------------------ snapshots ------------------------------ */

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
    instrs: Vec<Option<(Vec<u8>, Vec<(Vec<u8>, Option<Vec<u8>>)>)>>,
    mark: (i32, i32),
    editor: Vec<u8>,
    ui: Vec<u8>,
    widgets: Vec<u8>,
    frames: Vec<u64>,
    fb: Vec<u32>,
}

unsafe fn c_text(p: *const c_char) -> Vec<u8> {
    if p.is_null() {
        Vec::new()
    } else {
        CStr::from_ptr(p).to_bytes().to_vec()
    }
}

unsafe fn snap(rust: bool, fb: &[u32]) -> Snap {
    let dump = if rust { test_dump() } else { CStr::from_ptr(ref_featuresDump()).to_string_lossy().into_owned() };
    let mut u = std::ptr::read(&ui);
    u.sysReqEnterPressed = false; // (the C leaves it set after Enter)
    Snap {
        dump,
        instrs: instr[..8]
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
        mark: (smpEd_Rx1, smpEd_Rx2),
        editor: bytes(&editor).to_vec(),
        ui: bytes(&u).to_vec(),
        widgets: {
            // (the dialogs' own captions and callbacks: by text, and the
            // callbacks are each side's own functions)
            let mut out = Vec::new();
            let mut p = std::ptr::read(&pushButtons);
            for b in p.iter_mut() {
                out.extend(c_text(b.caption));
                out.extend(c_text(b.caption2));
                b.caption = std::ptr::null_mut();
                b.caption2 = std::ptr::null_mut();
                b.callbackFuncOnDown = None;
                b.callbackFuncOnUp = None;
            }
            let mut s = std::ptr::read(&scrollBars);
            for b in s.iter_mut() {
                b.callbackFunc = None;
            }
            let mut c = std::ptr::read(&checkBoxes);
            for b in c.iter_mut() {
                b.callbackFunc = None;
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
            [&out[..], bytes(&p), bytes(&radioButtons), bytes(&c), bytes(&s), bytes(&t)].concat()
        },
        frames: std::mem::take(&mut FRAME_HASHES),
        fb: fb.to_vec(),
    }
}

fn describe(c: &Snap, r: &Snap) -> String {
    let mut d = Vec::new();
    if c.dump != r.dump {
        d.push(format!("statics: C {} / Rust {}", c.dump, r.dump));
    }
    for i in 0..c.instrs.len() {
        if c.instrs[i] != r.instrs[i] {
            let what = match (&c.instrs[i], &r.instrs[i]) {
                (Some(a), Some(b)) if a.0 != b.0 => "header".to_string(),
                (Some(a), Some(b)) => {
                    let j = (0..16).find(|&j| a.1[j] != b.1[j]).unwrap();
                    if a.1[j].0 != b.1[j].0 {
                        format!("sample {j} header")
                    } else {
                        let h = unsafe { std::ptr::read_unaligned(a.1[j].0.as_ptr() as *const Sample) };
                        let (x, y) = (a.1[j].1.as_ref().unwrap(), b.1[j].1.as_ref().unwrap());
                        let get = |d: &[u8], k: usize| if h.flags & SAMPLE_16BIT != 0 { i16::from_ne_bytes([d[2 * k], d[2 * k + 1]]) as i32 } else { d[k] as i8 as i32 };
                        let n = x.len() / if h.flags & SAMPLE_16BIT != 0 { 2 } else { 1 };
                        let diffs: Vec<usize> = if x.len() == y.len() { (0..n).filter(|&k| get(x, k) != get(y, k)).collect() } else { vec![] };
                        let max = diffs.iter().map(|&k| (get(x, k) - get(y, k)).abs()).max().unwrap_or(-1);
                        format!("sample {j} data ({} of {n} points differ, max {max}; lengths {} / {})", diffs.len(), x.len(), y.len())
                    }
                }
                (a, b) => format!("C {} / Rust {}", a.is_some(), b.is_some()),
            };
            d.push(format!("instrument {i} ({what})"));
        }
    }
    if c.mark != r.mark {
        d.push(format!("mark: C {:?} / Rust {:?}", c.mark, r.mark));
    }
    if c.editor != r.editor {
        d.push("editor".into());
    }
    if c.ui != r.ui {
        let i = (0..c.ui.len()).find(|&i| c.ui[i] != r.ui[i]).unwrap();
        d.push(format!("ui (byte {i})"));
    }
    if c.widgets != r.widgets {
        d.push("widgets".into());
    }
    if c.frames != r.frames {
        let n = (0..c.frames.len().min(r.frames.len())).find(|&i| c.frames[i] != r.frames[i]);
        d.push(format!("frames ({} vs {}, first different: {n:?})", c.frames.len(), r.frames.len()));
    }
    if c.fb != r.fb {
        let i = (0..FB_LEN).find(|&i| c.fb[i] != r.fb[i]).unwrap();
        d.push(format!("framebuffer at ({}, {})", i % SCREEN_W, i / SCREEN_W));
    }
    d.join(", ")
}

/// Instruments that differ only by points one step apart (and the loop
/// fix copies of them): the number of such samples.
fn one_step_apart(c: &Snap, r: &Snap) -> Option<usize> {
    let mut n = 0;
    for (a, b) in c.instrs.iter().zip(r.instrs.iter()) {
        match (a, b) {
            (Some(a), Some(b)) => {
                if a.0 != b.0 {
                    return None;
                }
                for (x, y) in a.1.iter().zip(b.1.iter()) {
                    let (hx, hy) =
                        unsafe { (std::ptr::read_unaligned(x.0.as_ptr() as *const Sample), std::ptr::read_unaligned(y.0.as_ptr() as *const Sample)) };
                    let mut sx = hx;
                    let mut sy = hy;
                    for s in [&mut sx, &mut sy] {
                        s.leftEdgeTapSamples8 = [0; _];
                        s.leftEdgeTapSamples16 = [0; _];
                        s.fixedSmp = [0; _];
                    }
                    if bytes(&sx) != bytes(&sy) {
                        return None;
                    }
                    let close16 = |p: &[i16], q: &[i16]| p.iter().zip(q).all(|(&u, &v)| (u as i32 - v as i32).abs() <= 1);
                    let close8 = hx.leftEdgeTapSamples8.iter().zip(hy.leftEdgeTapSamples8.iter()).all(|(&u, &v)| (u as i32 - v as i32).abs() <= 1);
                    if !close16(&hx.fixedSmp, &hy.fixedSmp) || !close16(&hx.leftEdgeTapSamples16, &hy.leftEdgeTapSamples16) || !close8 {
                        return None;
                    }
                    let is16 = hx.flags & SAMPLE_16BIT != 0;
                    match (&x.1, &y.1) {
                        (Some(dx), Some(dy)) if dx.len() == dy.len() => {
                            let get = |d: &[u8], k: usize| if is16 { i16::from_ne_bytes([d[2 * k], d[2 * k + 1]]) as i32 } else { d[k] as i8 as i32 };
                            let cnt = dx.len() / if is16 { 2 } else { 1 };
                            if (0..cnt).any(|k| (get(dx, k) - get(dy, k)).abs() > 1) {
                                return None;
                            }
                        }
                        (dx, dy) if dx != dy => return None,
                        _ => {}
                    }
                    if x != y {
                        n += 1;
                    }
                }
            }
            (a, b) if a.is_some() != b.is_some() => return None,
            _ => {}
        }
    }
    Some(n)
}

/* ------------------------------- state --------------------------------- */

/// Everything a dialog can change, to run both sides from the same state.
struct State {
    fb: Vec<u32>,
    ui: Vec<u8>,
    editor: Vec<u8>,
    cursor: Vec<u8>,
    keyb: Vec<u8>,
    widgets: [Vec<u8>; 5],
    mark: (i32, i32),
    instrs: Vec<Option<(Instr, Vec<Option<Vec<u8>>>)>>,
    textIntoInstr: Vec<(usize, usize, usize)>,
}

unsafe fn allocation(s: &Sample) -> Option<Vec<u8>> {
    (!s.origDataPtr.is_null()).then(|| {
        let n = s.length.max(0) as usize * if s.flags & SAMPLE_16BIT != 0 { 2 } else { 1 } + SAMPLE_PAD_LENGTH;
        std::slice::from_raw_parts(s.origDataPtr as *const u8, n).to_vec()
    })
}

unsafe fn save_state(fb: &[u32]) -> State {
    State {
        fb: fb.to_vec(),
        ui: bytes(&ui).to_vec(),
        editor: bytes(&editor).to_vec(),
        cursor: bytes(&cursor).to_vec(),
        keyb: bytes(&crate::ft2_keyboard::keyb).to_vec(),
        widgets: [
            bytes(&pushButtons).to_vec(),
            bytes(&radioButtons).to_vec(),
            bytes(&checkBoxes).to_vec(),
            bytes(&scrollBars).to_vec(),
            bytes(&textBoxes).to_vec(),
        ],
        mark: (smpEd_Rx1, smpEd_Rx2),
        instrs: (1..=7)
            .map(|i| (!instr[i].is_null()).then(|| (*instr[i], (*instr[i]).smp.iter().map(|s| allocation(s)).collect())))
            .collect(),
        textIntoInstr: textBoxes
            .iter()
            .enumerate()
            .filter_map(|(t, tb)| {
                let p = tb.textPtr as usize;
                (1..=7usize).find_map(|i| {
                    let base = instr[i] as usize;
                    (!instr[i].is_null() && p >= base && p < base + std::mem::size_of::<Instr>()).then_some((t, i, p - base))
                })
            })
            .collect(),
    }
}

unsafe fn restore_state(st: &State, fb: &mut [u32]) {
    fb.copy_from_slice(&st.fb);
    copy_into(&mut ui, &st.ui);
    copy_into(&mut editor, &st.editor);
    copy_into(&mut cursor, &st.cursor);
    copy_into(&mut crate::ft2_keyboard::keyb, &st.keyb);
    copy_into(&mut pushButtons, &st.widgets[0]);
    copy_into(&mut radioButtons, &st.widgets[1]);
    copy_into(&mut checkBoxes, &st.widgets[2]);
    copy_into(&mut scrollBars, &st.widgets[3]);
    copy_into(&mut textBoxes, &st.widgets[4]);
    mouse.lastUsedObjectID = OBJECT_ID_NONE;
    mouse.lastUsedObjectType = OBJECT_NONE;
    smpEd_Rx1 = st.mark.0;
    smpEd_Rx2 = st.mark.1;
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
}

/* ------------------------------ the runs ------------------------------- */

#[derive(Clone, Copy, Debug, PartialEq)]
enum Dialog {
    Resample,
    Echo,
    Mix,
    Volume,
}

unsafe fn open(d: Dialog, rust: bool) {
    match (d, rust) {
        (Dialog::Resample, true) => pbSampleResample(),
        (Dialog::Resample, false) => ref_pbSampleResample(),
        (Dialog::Echo, true) => pbSampleEcho(),
        (Dialog::Echo, false) => ref_pbSampleEcho(),
        (Dialog::Mix, true) => pbSampleMix(),
        (Dialog::Mix, false) => ref_pbSampleMix(),
        (Dialog::Volume, true) => pbSampleVolume(),
        (Dialog::Volume, false) => ref_pbSampleVolume(),
    }
}

/// A random script for dialog `d` (buttons by index as each dialog sets them up).
fn random_script(r: &mut Rng, d: Dialog) -> Vec<Act> {
    // (number of arrow buttons, first arrow, apply, exit, extra button, scroll bars with their ends)
    let (arrows, first_arrow, apply, exit, extra, bars): (u16, u16, u16, u16, Option<u16>, &[u32]) = match d {
        Dialog::Resample => (2, 2, 0, 1, None, &[72]),
        Dialog::Echo => (6, 2, 0, 1, None, &[64, 16384, 100]),
        Dialog::Mix => (2, 2, 0, 1, None, &[100]),
        Dialog::Volume => (4, 3, 0, 2, Some(1), &[400, 400]),
    };
    let mut s = Vec::new();
    for _ in 0..r.below(12) {
        match r.below(10) {
            0..=3 => {
                let b = first_arrow + r.below(arrows as u64) as u16;
                let held = if r.chance(6) { 60 } else { 5 };
                for _ in 0..1 + r.below(held) {
                    s.push(Act::Button(b));
                }
            }
            4..=6 => {
                let i = r.below(bars.len() as u64) as usize;
                let end = bars[i] as u64;
                let pos = if r.chance(8) { r.below(end * 2 + 10) } else { r.below(end + 1) };
                s.push(Act::Scroll(i as u16, pos as u32));
            }
            7 => s.push(Act::Check),
            8 => {
                if let Some(b) = extra {
                    s.push(Act::Button(b));
                }
            }
            _ => s.push(Act::Nothing),
        }
    }
    s.push(match r.below(6) {
        0 => Act::Esc,
        1 => Act::Button(exit),
        2 | 3 => Act::Enter,
        _ => Act::Button(apply),
    });
    s
}

unsafe fn setup(fb: &mut [u32]) {
    assert_eq!(SDL_Init(0x4000), 0);
    assert!(loadBMPs());
    assert!(setupSprites());
    updatePattFontPtrs();
    video.frameBuffer = fb.as_mut_ptr();
    video.vsync60HzPresent = false;
    video.vblankHpc = Hpc::default();
    for i in 0..PAL_NUM {
        video.palette[i] = ((i as u32) << 24) | (0x10101 * i as u32);
    }
    if instr[0].is_null() {
        assert!(setupReplayer());
    }
    resetChannels();
    initializeScrollBars();
    TEST_READ_INPUT = Some(read_input);
    TEST_SPAWN = Some(run_inline);
    FLIP_HOOK = Some(frame_hook);
}

unsafe fn teardown() {
    TEST_READ_INPUT = None;
    TEST_SPAWN = None;
    FLIP_HOOK = None;
    SCRIPT.clear();
    FRAME_HASHES.clear();
}

/// The sample editor showing instrument `i`, sample `s`.
unsafe fn select(i: u8, s: u8) {
    crate::test_support::zero_ui();
    ui.sampleEditorShown = true;
    editor.curInstr = i;
    editor.curSmp = s;
    updateTextBoxPointers();
    updateSampleEditorSample();
}

fn random_mark(r: &mut Rng) -> (i32, i32) {
    match r.below(4) {
        0 | 1 => (0, 0),
        2 => {
            let a = r.below(2000) as i32;
            (a, a + 1 + r.below(2000) as i32)
        }
        _ => (r.below(10000) as i32, r.below(10000) as i32),
    }
}

/// Would the C crash (Mix into a missing instrument from a sample with data)?
unsafe fn mix_crashes_c() -> bool {
    let (d, s) = (editor.curInstr as usize, editor.srcInstr as usize);
    instr[d].is_null()
        && !instr[s].is_null()
        && !(*instr[s]).smp[editor.srcSmp as usize].dataPtr.is_null()
        && (*instr[s]).smp[editor.srcSmp as usize].length > 0
}

#[test]
fn features_match_c() {
    let _g = crate::test_support::lock_globals();
    let sessions: usize = std::env::var("FT2_TEST_FEATURES_SESSIONS").ok().and_then(|v| v.parse().ok()).unwrap_or(500);
    let verbose = std::env::var_os("FT2_TEST_VERBOSE").is_some();
    let mut r = Rng(0xFEA7_0123);

    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_ui = std::ptr::read(&ui);
        let saved_editor = std::ptr::read(&editor);
        setup(&mut fb);

        // runs, runs that changed the instruments, frames, skipped (C crash), one step apart
        let mut counts = [0usize; 5];
        let mut per_dialog = [0usize; 4];
        for session in 0..sessions {
            install_instruments(&mut r);
            select(1 + r.below(7) as u8, r.below(5) as u8);
            fb.iter_mut().enumerate().for_each(|(i, px)| *px = ((i % 16) as u32) << 24);

            for run in 0..1 + r.below(6) {
                let d = [Dialog::Resample, Dialog::Echo, Dialog::Mix, Dialog::Volume][r.below(4) as usize];
                let script = random_script(&mut r, d);
                // the setting between runs: selection, source, mark
                if r.chance(3) {
                    select(1 + r.below(7) as u8, r.below(5) as u8);
                }
                editor.srcInstr = r.below(8) as u8;
                editor.srcSmp = r.below(5) as u8;
                // (the C sample editor's view is in its statics: from the current sample on both sides)
                updateSampleEditorSample();
                (smpEd_Rx1, smpEd_Rx2) = random_mark(&mut r);

                if d == Dialog::Mix && mix_crashes_c() {
                    counts[3] += 1;
                    continue;
                }
                if verbose {
                    eprintln!("session {session} run {run}: {d:?} {}/{} src {}/{} {script:?}",
                        editor.curInstr, editor.curSmp, editor.srcInstr, editor.srcSmp);
                }

                // (pending redraws, e.g. the C sample editor's own writeSampleFlag, are
                // done first: the state saved below can't include them)
                crate::ft2_video::handleRedrawing();
                let pre = save_state(&fb);
                let pre_instrs = snap(true, &fb).instrs;
                let mut results = Vec::new();
                let mut copies = Vec::new();
                for rust in [false, true] {
                    if rust {
                        // (the C sample editor's view and drawn mark are in its statics:
                        // the same steps as before the C run, then the saved state)
                        restore_state(&pre, &mut fb);
                        updateSampleEditorSample();
                        (smpEd_Rx1, smpEd_Rx2) = pre.mark;
                        crate::ft2_video::handleRedrawing();
                        restore_state(&pre, &mut fb);
                    }
                    SCRIPT = script.iter().copied().collect();
                    FRAMES = 0;
                    FRAME_HASHES.clear();
                    FRAME_COPIES.clear();
                    open(d, rust);
                    results.push(snap(rust, &fb));
                    copies.push(std::mem::take(&mut FRAME_COPIES));
                }
                if results[0].frames != results[1].frames && !copies[0].is_empty() {
                    for (f, (a, b)) in copies[0].iter().zip(copies[1].iter()).enumerate() {
                        let diffs: Vec<_> = (0..FB_LEN).filter(|&i| a[i] != b[i]).collect();
                        if let (Some(&first), Some(&last)) = (diffs.first(), diffs.last()) {
                            eprintln!("frame {f}: {} pixels differ, from ({}, {}) to ({}, {}); C {:08x} Rust {:08x}", diffs.len(),
                                first % SCREEN_W, first / SCREEN_W, last % SCREEN_W, last / SCREEN_W, a[first], b[first]);
                        }
                    }
                }

                if results[0] != results[1] {
                    let (c, rs) = (&results[0], &results[1]);
                    let rest_same = c.dump == rs.dump && c.mark == rs.mark && c.editor == rs.editor && c.ui == rs.ui && c.widgets == rs.widgets;
                    match (d != Dialog::Resample).then(|| one_step_apart(c, rs)).flatten() {
                        // (-ffast-math in the C; the screen shows the sample, so it can differ too)
                        Some(n) if n > 0 && rest_same => counts[4] += 1,
                        _ => panic!("session {session} run {run} ({d:?}, script {script:?}): {}", describe(c, rs)),
                    }
                }
                counts[0] += 1;
                counts[2] += results[1].frames.len();
                per_dialog[d as usize] += 1;
                if results[1].instrs != pre_instrs {
                    counts[1] += 1;
                }
            }
        }
        eprintln!(
            "features: {sessions} sessions, {} dialog runs (resample {}, echo {}, mix {}, volume {}; {} changed the instruments; {} frames) identical, except {} echo/mix/volume runs with points one step apart (-ffast-math in the C); {} Mix runs into a missing instrument left to the Rust-only test",
            counts[0], per_dialog[0], per_dialog[1], per_dialog[2], per_dialog[3], counts[1], counts[2], counts[4], counts[3]
        );

        freeAllInstr();
        teardown();
        std::ptr::write(&mut ui, saved_ui);
        std::ptr::write(&mut editor, saved_editor);
        video.frameBuffer = saved_fb;
    }
}

/// Enter in a dialog: the C starts the action again on every frame until
/// its thread closes the dialog (here the threads don't run, so it keeps
/// going); the Rust starts it once.
#[test]
fn enter_starts_the_action_once() {
    let _g = crate::test_support::lock_globals();
    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_ui = std::ptr::read(&ui);
        let saved_editor = std::ptr::read(&editor);
        setup(&mut fb);
        TEST_SPAWN = Some(defer);

        let mut r = Rng(77);
        freeAllInstr();
        assert!(allocateInstr(1));
        random_sample(&mut r, &mut (*instr[1]).smp[0]);
        select(1, 0);

        for d in [Dialog::Resample, Dialog::Echo, Dialog::Volume] {
            let mut started = [0usize; 2];
            for (k, rust) in [(0, false), (1, true)] {
                // (Volume: lower the start volume first, so there's something to apply)
                SCRIPT = [Act::Button(3), Act::Enter].into_iter().chain(std::iter::repeat_n(Act::Nothing, 10)).collect();
                FRAMES = 0;
                DEFERRED = 0;
                open(d, rust);
                started[k] = DEFERRED;
            }
            eprintln!("{d:?}: threads started after one Enter: C {}, Rust {}", started[0], started[1]);
            assert!(started[0] >= 10, "the C started its thread every frame");
            assert_eq!(started[1], 1);
        }

        freeAllInstr();
        teardown();
        std::ptr::write(&mut ui, saved_ui);
        std::ptr::write(&mut editor, saved_editor);
        video.frameBuffer = saved_fb;
    }
}

/// Mix into an instrument that doesn't exist yet (the C crashes: it writes
/// through a pointer taken from the missing instrument).
#[test]
fn mix_into_missing_instrument() {
    let _g = crate::test_support::lock_globals();
    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_ui = std::ptr::read(&ui);
        let saved_editor = std::ptr::read(&editor);
        setup(&mut fb);

        let mut r = Rng(5);
        freeAllInstr();
        assert!(allocateInstr(1));
        random_sample(&mut r, &mut (*instr[1]).smp[2]);
        let src = sample_view(&(*instr[1]).smp[2]);
        select(4, 1);
        editor.srcInstr = 1;
        editor.srcSmp = 2;

        SCRIPT = [Act::Scroll(0, 100), Act::Button(0)].into_iter().collect();
        FRAMES = 0;
        pbSampleMix();

        // instrument 4 now has the source at full balance, as 8-bit (an empty destination's flags)
        assert!(!instr[4].is_null());
        let s = &(*instr[4]).smp[1];
        let srcSmp = &(*instr[1]).smp[2];
        assert_eq!(s.length, srcSmp.length);
        assert_eq!(s.flags, 0);
        assert_eq!(sample_view(srcSmp), src, "the source is unchanged");
        for i in 0..s.length {
            let v = if srcSmp.flags & SAMPLE_16BIT != 0 {
                ((*(srcSmp.dataPtr as *const i16).add(i as usize) as f64 / 32768.0) * 128.0).round().clamp(-128.0, 127.0) as i8
            } else {
                *srcSmp.dataPtr.add(i as usize)
            };
            assert_eq!(*s.dataPtr.add(i as usize), v, "point {i}");
        }

        freeAllInstr();
        teardown();
        std::ptr::write(&mut ui, saved_ui);
        std::ptr::write(&mut editor, saved_editor);
        video.frameBuffer = saved_fb;
    }
}
