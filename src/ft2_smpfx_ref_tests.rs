//! Differential test: the sample editor's effects panel (`ft2_smpfx.rs`)
//! against the original `ft2_smpfx.c` (the "smpfx" reference group, own
//! statics). Each session builds random instruments (8/16-bit samples with
//! loops, empty ones, odd lengths and C-4 rates), picks the current
//! instrument/sample (sometimes an empty or missing one) and a mark
//! (sometimes past the sample end), then runs random steps in lockstep: each
//! step runs on the C, the state is put back, and it runs on the Rust. The
//! steps: show/hide the panel, normalization, cycles, resonance, the four
//! waveforms, low/high-pass, bass/treble, amplitude and undo. The dialogs
//! get typed values (valid, out of range, odd, empty, non-numeric) or Esc;
//! error boxes are closed with Esc. After every step the statics (with a
//! hash of the undo data), the instruments and sample data, the mark,
//! editor/ui state, the screen and the widgets must match.
//!
//! The one allowance: after a filter or the saw waveform, sample points may
//! be one step apart. The C build uses -ffast-math, and clang reassociated
//! the filter expression (differently per loop) and vectorized the saw's
//! running sum; the Rust computes them as written. Everything else about
//! such a step must still match.
//!
//! The filter preview (it plays the sound for a second through the mixer)
//! isn't run. With instrument 0 selected the waveform buttons are only run
//! on their own (the C writes into the placeholder instrument; see
//! C_BUGS.md and `waveforms_leave_instrument_0_alone`).

#![allow(static_mut_refs, non_snake_case)]

use std::collections::VecDeque;
use std::ffi::{c_char, c_int, CStr};

use crate::ft2_bmp::loadBMPs;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_keyboard::{SDLK_BACKSPACE, SDLK_ESCAPE, SDLK_RETURN};
use crate::ft2_mouse::{mouse, OBJECT_ID_NONE, OBJECT_NONE};
use crate::ft2_pattern_draw::updatePattFontPtrs;
use crate::ft2_replayer::*;
use crate::ft2_smpfx::*;
use crate::ft2_structs::{cursor, editor, ui};
use crate::ft2_video::{setupSprites, video, PAL_NUM};
use crate::widgets::checkboxes::checkBoxes;
use crate::widgets::pushbuttons::pushButtons;
use crate::widgets::radiobuttons::radioButtons;
use crate::widgets::scrollbars::{initializeScrollBars, scrollBars};
use crate::widgets::sysreqs::{SDL_EVENT_KEY_SYM_OFFSET, SDL_EVENT_TEXT_OFFSET, SDL_KEYDOWN, SDL_TEXTINPUT, TEST_POLL_EVENT};
use crate::widgets::textboxes::{textBoxes, updateTextBoxPointers};

const FB_LEN: usize = SCREEN_W * SCREEN_H;
const SDL_EVENT_SIZE: usize = 56;

extern "C" {
    fn ref_smpfxDump() -> *const c_char;
    fn ref_smpfxDisplay(n: *mut bool, cycles: *mut i32, reso: *mut i32);
    fn ref_clearSampleUndo();
    fn ref_cbSfxNormalization();
    fn ref_pbSfxCyclesUp();
    fn ref_pbSfxCyclesDown();
    fn ref_pbSfxTriangle();
    fn ref_pbSfxSaw();
    fn ref_pbSfxSine();
    fn ref_pbSfxSquare();
    fn ref_drawFilterResonance();
    fn ref_pbSfxResoUp();
    fn ref_pbSfxResoDown();
    fn ref_pbSfxLowPass();
    fn ref_pbSfxHighPass();
    fn ref_pbSfxSubBass();
    fn ref_pbSfxSubTreble();
    fn ref_pbSfxAddBass();
    fn ref_pbSfxAddTreble();
    fn ref_pbSfxSetAmp();
    fn ref_pbSfxUndo();
    fn ref_hideSampleEffectsScreen();
    fn ref_pbEffects();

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

/* ------------------------------ dialogs -------------------------------- */

/// Scripted events; when empty, Esc (closes error boxes and anything else).
static mut QUEUE: VecDeque<[u8; SDL_EVENT_SIZE]> = VecDeque::new();

fn key_event(sym: i32) -> [u8; SDL_EVENT_SIZE] {
    let mut e = [0u8; SDL_EVENT_SIZE];
    e[..4].copy_from_slice(&SDL_KEYDOWN.to_ne_bytes());
    e[SDL_EVENT_KEY_SYM_OFFSET..SDL_EVENT_KEY_SYM_OFFSET + 4].copy_from_slice(&sym.to_ne_bytes());
    e
}

fn text_event(c: u8) -> [u8; SDL_EVENT_SIZE] {
    let mut e = [0u8; SDL_EVENT_SIZE];
    e[..4].copy_from_slice(&SDL_TEXTINPUT.to_ne_bytes());
    e[SDL_EVENT_TEXT_OFFSET] = c;
    e
}

unsafe fn poll(ev: *mut u8) -> c_int {
    let e = QUEUE.pop_front().unwrap_or_else(|| key_event(SDLK_ESCAPE));
    std::ptr::copy_nonoverlapping(e.as_ptr(), ev, SDL_EVENT_SIZE);
    1
}

/// What to answer the effect's input box with.
#[derive(Clone, Debug)]
enum Answer {
    /// replace the text with this and press Enter
    Type(String),
    /// keep the prefilled text, press Enter
    Keep,
    Cancel,
}

unsafe fn script(a: &Answer) {
    QUEUE.clear();
    match a {
        Answer::Type(t) => {
            for _ in 0..8 {
                QUEUE.push_back(key_event(SDLK_BACKSPACE));
            }
            for b in t.bytes() {
                QUEUE.push_back(text_event(b));
            }
            QUEUE.push_back(key_event(SDLK_RETURN));
        }
        Answer::Keep => QUEUE.push_back(key_event(SDLK_RETURN)),
        Answer::Cancel => QUEUE.push_back(key_event(SDLK_ESCAPE)),
    }
}

/* ---------------------------- instruments ------------------------------ */

unsafe fn random_sample(r: &mut Rng, s: &mut Sample) {
    let is16 = r.chance(2);
    let len = match r.below(8) {
        0 => 1 + r.below(4) as i32,
        1 => 5000 + r.below(20000) as i32,
        _ => 16 + r.below(2000) as i32,
    };
    assert!(allocateSmpData(s, len, is16));
    let kind = r.below(4);
    let amp = [1.0, 0.5, 0.02, 0.0][r.below(4) as usize];
    let period = 4.0 + r.below(200) as f64;
    for j in 0..len as usize {
        let v: f64 = match kind {
            0 => (j as f64 * std::f64::consts::TAU / period).sin(),
            1 => (r.next() as i16) as f64 / 32768.0,
            2 => if (j as f64 / period) as u64 % 2 == 0 { 1.0 } else { -1.0 },
            _ => ((j as f64 * 0.01).sin() + (r.next() as i8) as f64 / 256.0) * 0.7,
        } * amp;
        if is16 {
            *(s.dataPtr as *mut i16).add(j) = (v * 32767.0) as i16;
        } else {
            *s.dataPtr.add(j) = (v * 127.0) as i8;
        }
    }
    s.length = len;
    s.volume = 64;
    s.relativeNote = r.below(48) as i8 - 24;
    s.finetune = r.next() as i8;
    s.flags = if is16 { SAMPLE_16BIT } else { 0 };
    if r.chance(2) {
        s.flags |= 1 + r.below(2) as u8;
        s.loopStart = r.below(len as u64) as i32;
        s.loopLength = 1 + r.below((len - s.loopStart) as u64) as i32;
    }
    fixSample(s);
}

unsafe fn install_instruments(seed: u64) {
    let mut r = Rng(seed);
    freeAllInstr();
    for i in 1..=6usize {
        if r.chance(5) {
            continue;
        }
        assert!(allocateInstr(i as i16));
        for j in 0..4 {
            if !r.chance(4) {
                random_sample(&mut r, &mut (*instr[i]).smp[j]);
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
    fb: Vec<u32>,
}

unsafe fn snap(rust: bool, fb: &[u32]) -> Snap {
    let dump = if rust { test_dump() } else { CStr::from_ptr(ref_smpfxDump()).to_string_lossy().into_owned() };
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
        ui: bytes(&ui).to_vec(),
        widgets: {
            let mut t = std::ptr::read(&textBoxes);
            t[0].textPtr = std::ptr::null_mut(); // (the input box's: left pointing at the dialog's stack buffer)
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

/// The largest difference between two sample data blocks (as samples).
fn max_sample_diff(a: &[u8], b: &[u8], is16: bool) -> i32 {
    if a.len() != b.len() {
        return i32::MAX;
    }
    if is16 {
        a.chunks(2)
            .zip(b.chunks(2))
            .map(|(x, y)| (i16::from_ne_bytes([x[0], x[1]]) as i32 - i16::from_ne_bytes([y[0], y[1]]) as i32).abs())
            .max()
            .unwrap_or(0)
    } else {
        a.iter().zip(b.iter()).map(|(&x, &y)| (x as i8 as i32 - y as i8 as i32).abs()).max().unwrap_or(0)
    }
}

fn describe(c: &Snap, r: &Snap) -> String {
    let mut d = Vec::new();
    if c.dump != r.dump {
        d.push(format!("statics: C {} / Rust {}", c.dump, r.dump));
    }
    for i in 0..c.instrs.len() {
        if c.instrs[i] == r.instrs[i] {
            continue;
        }
        let what = match (&c.instrs[i], &r.instrs[i]) {
            (Some(a), Some(b)) if a.0 != b.0 => "header".to_string(),
            (Some(a), Some(b)) => {
                let j = (0..16).find(|&j| a.1[j] != b.1[j]).unwrap();
                if a.1[j].0 != b.1[j].0 {
                    let h = |x: &[u8]| unsafe {
                        let s = std::ptr::read_unaligned(x.as_ptr() as *const Sample);
                        format!("len {} loop {}+{} flags {} fixed {} pos {} copies {:?}/{:?}", s.length, s.loopStart, s.loopLength,
                            s.flags, s.isFixed, s.fixedPos, &s.fixedSmp[..4], &s.leftEdgeTapSamples16[..4])
                    };
                    format!("sample {j} header: C {} / Rust {}", h(&a.1[j].0), h(&b.1[j].0))
                } else {
                    let is16 = unsafe { (*instr[i]).smp[j].flags } & SAMPLE_16BIT != 0;
                    match (&a.1[j].1, &b.1[j].1) {
                        (Some(x), Some(y)) => format!("sample {j} data (max difference {})", max_sample_diff(x, y, is16)),
                        _ => format!("sample {j} data allocated on one side only"),
                    }
                }
            }
            (a, b) => format!("C {} / Rust {}", a.is_some(), b.is_some()),
        };
        d.push(format!("instrument {i} ({what})"));
    }
    if c.mark != r.mark {
        d.push(format!("mark: C {:?} / Rust {:?}", c.mark, r.mark));
    }
    if c.editor != r.editor {
        d.push("editor".into());
    }
    if c.ui != r.ui {
        d.push("ui".into());
    }
    if c.widgets != r.widgets {
        let sizes = unsafe {
            [
                ("push buttons", std::mem::size_of_val(&pushButtons), std::mem::size_of_val(&pushButtons[0])),
                ("radio buttons", std::mem::size_of_val(&radioButtons), std::mem::size_of_val(&radioButtons[0])),
                ("check boxes", std::mem::size_of_val(&checkBoxes), std::mem::size_of_val(&checkBoxes[0])),
                ("scroll bars", std::mem::size_of_val(&scrollBars), std::mem::size_of_val(&scrollBars[0])),
                ("text boxes", std::mem::size_of_val(&textBoxes), std::mem::size_of_val(&textBoxes[0])),
            ]
        };
        let i = (0..c.widgets.len()).find(|&i| c.widgets[i] != r.widgets[i]).unwrap();
        let mut o = 0;
        for (name, total, each) in sizes {
            if i < o + total {
                d.push(format!("widgets ({name} #{}, byte {})", (i - o) / each, (i - o) % each));
                break;
            }
            o += total;
        }
    }
    if c.fb != r.fb {
        let i = (0..FB_LEN).find(|&i| c.fb[i] != r.fb[i]).unwrap();
        d.push(format!("framebuffer at ({}, {})", i % SCREEN_W, i / SCREEN_W));
    }
    d.join(", ")
}

/* ------------------------------ the steps ------------------------------ */

#[derive(Clone, Debug)]
enum Op {
    Show,
    Hide,
    Normalization,
    CyclesUp(u16),
    CyclesDown(u16),
    ResoUp(u16),
    ResoDown(u16),
    DrawReso,
    /// triangle, saw, sine, square
    Wave(u8, Answer),
    LowPass(Answer),
    HighPass(Answer),
    SubBass,
    SubTreble,
    AddBass,
    AddTreble,
    Amp(Answer),
    Undo,
    ClearUndo,
    /// select instrument/sample (and keep or clear the mark)
    Select(u8, u8, Option<(i32, i32)>),
    Mark(i32, i32),
}

/// Runs a step; the C side with the C's panel values in the Rust statics
/// (the C sample editor draws the panel with the Rust functions).
unsafe fn run_op(op: &Op, rust: bool) {
    if rust {
        run_op_inner(op, true);
    } else {
        let own = test_display();
        let sync = || unsafe {
            let mut d = (false, 0, 0);
            ref_smpfxDisplay(&mut d.0, &mut d.1, &mut d.2);
            test_set_display(d);
        };
        sync();
        run_op_inner(op, false);
        test_set_display(own);
    }
}

unsafe fn run_op_inner(op: &Op, rust: bool) {
    macro_rules! both {
        ($f:ident, $rf:ident) => {
            if rust { $f() } else { $rf() }
        };
    }
    match op {
        Op::Show => both!(pbEffects, ref_pbEffects),
        Op::Hide => both!(hideSampleEffectsScreen, ref_hideSampleEffectsScreen),
        Op::Normalization => both!(cbSfxNormalization, ref_cbSfxNormalization),
        Op::CyclesUp(n) => (0..*n).for_each(|_| both!(pbSfxCyclesUp, ref_pbSfxCyclesUp)),
        Op::CyclesDown(n) => (0..*n).for_each(|_| both!(pbSfxCyclesDown, ref_pbSfxCyclesDown)),
        Op::ResoUp(n) => (0..*n).for_each(|_| both!(pbSfxResoUp, ref_pbSfxResoUp)),
        Op::ResoDown(n) => (0..*n).for_each(|_| both!(pbSfxResoDown, ref_pbSfxResoDown)),
        Op::DrawReso => both!(drawFilterResonance, ref_drawFilterResonance),
        Op::Wave(w, a) => {
            script(a);
            match w {
                0 => both!(pbSfxTriangle, ref_pbSfxTriangle),
                1 => both!(pbSfxSaw, ref_pbSfxSaw),
                2 => both!(pbSfxSine, ref_pbSfxSine),
                _ => both!(pbSfxSquare, ref_pbSfxSquare),
            }
        }
        Op::LowPass(a) => {
            script(a);
            both!(pbSfxLowPass, ref_pbSfxLowPass)
        }
        Op::HighPass(a) => {
            script(a);
            both!(pbSfxHighPass, ref_pbSfxHighPass)
        }
        Op::SubBass => both!(pbSfxSubBass, ref_pbSfxSubBass),
        Op::SubTreble => both!(pbSfxSubTreble, ref_pbSfxSubTreble),
        Op::AddBass => both!(pbSfxAddBass, ref_pbSfxAddBass),
        Op::AddTreble => both!(pbSfxAddTreble, ref_pbSfxAddTreble),
        Op::Amp(a) => {
            script(a);
            both!(pbSfxSetAmp, ref_pbSfxSetAmp)
        }
        Op::Undo => both!(pbSfxUndo, ref_pbSfxUndo),
        Op::ClearUndo => both!(clearSampleUndo, ref_clearSampleUndo),
        Op::Select(i, s, mark) => {
            editor.curInstr = *i;
            editor.curSmp = *s;
            updateTextBoxPointers();
            updateSampleEditorSample();
            if let Some((x1, x2)) = mark {
                smpEd_Rx1 = *x1;
                smpEd_Rx2 = *x2;
            }
        }
        Op::Mark(x1, x2) => {
            smpEd_Rx1 = *x1;
            smpEd_Rx2 = *x2;
        }
    }
    QUEUE.clear();
}

fn random_answer(r: &mut Rng, typical: &[i64]) -> Answer {
    match r.below(12) {
        0 => Answer::Cancel,
        1 => Answer::Keep,
        2 => Answer::Type(String::new()),
        3 => Answer::Type(["abc", "-5", "1x", " 7", "0", "00012"][r.below(6) as usize].into()),
        4 => Answer::Type(r.below(100000).to_string()),
        _ => Answer::Type(typical[r.below(typical.len() as u64) as usize].to_string()),
    }
}

fn random_mark(r: &mut Rng) -> (i32, i32) {
    match r.below(4) {
        0 => (0, 0),
        1 => {
            let a = r.below(3000) as i32;
            (a, a + 1 + r.below(3000) as i32)
        }
        2 => (r.below(30000) as i32, r.below(30000) as i32),
        _ => (-(r.below(50) as i32), r.below(500) as i32),
    }
}

fn random_op(r: &mut Rng) -> Op {
    match r.below(30) {
        0 | 1 => Op::Show,
        2 => Op::Hide,
        3 => Op::Normalization,
        4 => Op::CyclesUp(1 + { let m = if r.chance(10) { 300 } else { 4 }; r.below(m) } as u16),
        5 => Op::CyclesDown(1 + { let m = if r.chance(10) { 300 } else { 4 }; r.below(m) } as u16),
        6 => Op::ResoUp(1 + { let m = if r.chance(5) { 120 } else { 10 }; r.below(m) } as u16),
        7 => Op::ResoDown(1 + { let m = if r.chance(5) { 120 } else { 10 }; r.below(m) } as u16),
        8 => Op::DrawReso,
        9..=12 => Op::Wave(r.below(4) as u8, random_answer(r, &[2, 3, 4, 6, 7, 16, 33, 64, 100, 128, 255, 1000, 9999])),
        13 | 14 => Op::LowPass(random_answer(r, &[1, 50, 200, 1000, 2000, 4000, 8000, 16000, 22050, 44100, 99999])),
        15 | 16 => Op::HighPass(random_answer(r, &[1, 50, 200, 1000, 2000, 4000, 8000, 16000, 22050, 44100, 99999])),
        17 => Op::SubBass,
        18 => Op::SubTreble,
        19 => Op::AddBass,
        20 => Op::AddTreble,
        21 | 22 => Op::Amp(random_answer(r, &[0, 1, 25, 50, 75, 100, 150, 200, 500, 999])),
        23 | 24 => Op::Undo,
        25 => Op::ClearUndo,
        26 | 27 => {
            let i = if r.chance(10) { 0 } else { 1 + r.below(7) as u8 };
            Op::Select(i, r.below(5) as u8, r.chance(2).then(|| random_mark(r)))
        }
        _ => {
            let (a, b) = random_mark(r);
            Op::Mark(a, b)
        }
    }
}

/* ------------------------------ sessions ------------------------------- */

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

/// The sample editor showing instrument `i`, sample `s`.
unsafe fn select(i: u8, s: u8) {
    crate::test_support::zero_ui();
    ui.sampleEditorShown = true;
    editor.curInstr = i;
    editor.curSmp = s;
    editor.smpEd_NoteNr = 1 + 48;
    updateTextBoxPointers();
    updateSampleEditorSample();
}

/// Everything a step can change, to run both sides from the same state.
struct State {
    base: Baseline,
    mark: (i32, i32),
    /// instruments 1..=7: header and each sample's whole allocation
    instrs: Vec<Option<(Instr, Vec<Option<Vec<u8>>>)>>,
    /// text boxes pointing into an instrument: (text box, instrument, offset)
    textIntoInstr: Vec<(usize, usize, usize)>,
}

unsafe fn allocation(s: &Sample) -> Option<Vec<u8>> {
    (!s.origDataPtr.is_null()).then(|| {
        let n = s.length.max(0) as usize * if s.flags & SAMPLE_16BIT != 0 { 2 } else { 1 } + SAMPLE_PAD_LENGTH;
        std::slice::from_raw_parts(s.origDataPtr as *const u8, n).to_vec()
    })
}

const SAMPLE_PAD_LENGTH: usize = (crate::mixer::ft2_mix::MAX_LEFT_TAPS * 2 + 1) + crate::mixer::ft2_mix::MAX_RIGHT_TAPS * 2;

unsafe fn save_state(fb: &[u32]) -> State {
    State {
        base: save_baseline(fb),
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
    restore_baseline(&st.base, fb);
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
            match d {
                Some(bytes) => {
                    s.origDataPtr = std::ptr::null_mut();
                    assert!(allocateSmpData(s, s.length, s.flags & SAMPLE_16BIT != 0));
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), s.origDataPtr as *mut u8, bytes.len());
                }
                None => {
                    s.origDataPtr = std::ptr::null_mut();
                    s.dataPtr = std::ptr::null_mut();
                }
            }
        }
    }
    // (text boxes into the reallocated instruments, at the same places)
    for &(t, i, offset) in &st.textIntoInstr {
        textBoxes[t].textPtr = (instr[i] as *mut u8).add(offset) as *mut c_char;
    }
}

/// Sample data that differs by at most one step per point after a filter
/// effect (the C build's -ffast-math rounding): the number of such samples.
fn filter_rounding(c: &Snap, r: &Snap) -> Option<usize> {
    let mut n = 0;
    for (a, b) in c.instrs.iter().zip(r.instrs.iter()) {
        match (a, b) {
            (Some(a), Some(b)) => {
                if a.0 != b.0 {
                    return None;
                }
                for (x, y) in a.1.iter().zip(b.1.iter()) {
                    // (fixSample() copies points around the loop into the header)
                    let without_copies = |h: &[u8]| unsafe {
                        let mut s = std::ptr::read_unaligned(h.as_ptr() as *const Sample);
                        s.leftEdgeTapSamples8 = [0; _];
                        s.leftEdgeTapSamples16 = [0; _];
                        s.fixedSmp = [0; _];
                        bytes(&s).to_vec()
                    };
                    if without_copies(&x.0) != without_copies(&y.0) {
                        return None;
                    }
                    if x.0 != y.0 {
                        // the copies themselves: one step apart at most
                        let (hx, hy) = unsafe {
                            (std::ptr::read_unaligned(x.0.as_ptr() as *const Sample), std::ptr::read_unaligned(y.0.as_ptr() as *const Sample))
                        };
                        let close = |a: &[i16], b: &[i16]| a.iter().zip(b).all(|(&p, &q)| (p as i32 - q as i32).abs() <= 1);
                        let close8 = hx.leftEdgeTapSamples8.iter().zip(hy.leftEdgeTapSamples8.iter()).all(|(&p, &q)| (p as i32 - q as i32).abs() <= 1);
                        if !close(&hx.fixedSmp, &hy.fixedSmp) || !close(&hx.leftEdgeTapSamples16, &hy.leftEdgeTapSamples16) || !close8 {
                            return None;
                        }
                        n += 1;
                    }
                    match (&x.1, &y.1) {
                        (Some(dx), Some(dy)) if dx != dy => {
                            let hdr = unsafe { std::ptr::read_unaligned(x.0.as_ptr() as *const Sample) };
                            if max_sample_diff(dx, dy, hdr.flags & SAMPLE_16BIT != 0) > 1 {
                                return None;
                            }
                            n += 1;
                        }
                        (dx, dy) if dx != dy => return None,
                        _ => {}
                    }
                }
            }
            (a, b) if a.is_some() != b.is_some() => return None,
            _ => {}
        }
    }
    Some(n)
}

#[test]
fn smpfx_matches_c() {
    let _g = crate::test_support::lock_globals();
    let sessions: usize = std::env::var("FT2_TEST_SMPFX_SESSIONS").ok().and_then(|v| v.parse().ok()).unwrap_or(2000);
    let verbose = std::env::var_os("FT2_TEST_VERBOSE").is_some();
    let mut r = Rng(0x5F7F_C0DE);

    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_ui = std::ptr::read(&ui);
        let saved_editor = std::ptr::read(&editor);
        setup(&mut fb);
        clearSampleUndo();
        ref_clearSampleUndo();

        // steps, steps that changed the instruments, filter steps off by one step, skipped instrument-0 waveforms
        let mut counts = [0usize; 4];
        for session in 0..sessions {
            install_instruments(r.next());
            let (i, s, mark) = (1 + r.below(7) as u8, r.below(5) as u8, random_mark(&mut r));
            select(i, s);
            (smpEd_Rx1, smpEd_Rx2) = mark;
            fb.iter_mut().enumerate().for_each(|(i, px)| *px = ((i % 16) as u32) << 24);

            for step in 0..1 + r.below(10) {
                let op = random_op(&mut r);
                if matches!(op, Op::Wave(..)) && editor.curInstr == 0 {
                    counts[3] += 1; // (the C writes into the placeholder instrument; checked on its own)
                    continue;
                }
                if verbose {
                    eprintln!("session {session} step {step}: {op:?}");
                }

                let pre = save_state(&fb);
                let pre_snap = snap(true, &fb);
                run_op(&op, false);
                let c = snap(false, &fb);
                restore_state(&pre, &mut fb);
                run_op(&op, true);
                let rs = snap(true, &fb);

                counts[0] += 1;
                if rs.instrs != pre_snap.instrs {
                    counts[1] += 1;
                }
                if c == rs {
                    continue;
                }
                // (filters, and the saw's running sum, which the C build vectorized)
                let filter = matches!(
                    op,
                    Op::LowPass(_) | Op::HighPass(_) | Op::SubBass | Op::SubTreble | Op::AddBass | Op::AddTreble | Op::Wave(1, _)
                );
                let rounding = if filter { filter_rounding(&c, &rs) } else { None };
                let rest_same = c.dump == rs.dump && c.mark == rs.mark && c.editor == rs.editor && c.ui == rs.ui && c.widgets == rs.widgets;
                match rounding {
                    // (the screen shows the sample, so it can differ too)
                    Some(n) if n > 0 && rest_same => counts[2] += 1,
                    _ => panic!("session {session} step {step} ({op:?}): {}", describe(&c, &rs)),
                }
            }
        }
        eprintln!(
            "smpfx: {sessions} sessions, {} steps ({} changed the instruments) identical, except {} filter/saw steps with points one step apart (-ffast-math in the C); {} instrument-0 waveforms left to the Rust-only test",
            counts[0], counts[1], counts[2], counts[3]
        );

        freeAllInstr();
        QUEUE.clear();
        TEST_POLL_EVENT = None;
        std::ptr::write(&mut ui, saved_ui);
        std::ptr::write(&mut editor, saved_editor);
        video.frameBuffer = saved_fb;
    }
}

/// With instrument 0 (the placeholder empty instruments play from)
/// selected, the waveform buttons now do nothing; the C wrote the waveform
/// into the placeholder.
#[test]
fn waveforms_leave_instrument_0_alone() {
    let _g = crate::test_support::lock_globals();
    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_ui = std::ptr::read(&ui);
        let saved_editor = std::ptr::read(&editor);
        setup(&mut fb);

        freeAllInstr();
        select(0, 0);
        let before = sample_view(&(*instr[0]).smp[0]);
        let saved_smp = (*instr[0]).smp[0];

        // the C
        script(&Answer::Type("64".into()));
        ref_pbSfxSine();
        let c_after = sample_view(&(*instr[0]).smp[0]);
        assert_ne!(before, c_after, "the C left instrument 0 alone");
        let len = (*instr[0]).smp[0].length;
        assert!(len > 0 && len % 64 == 0, "the C made a 64-point sine (times the cycles) in instrument 0");
        eprintln!("C: instrument 0's sample 0 is now {} points long", (*instr[0]).smp[0].length);

        // put the placeholder back
        freeSmpDataRust(&mut (*instr[0]).smp[0], saved_smp);
        assert_eq!(sample_view(&(*instr[0]).smp[0]), before);

        for f in [pbSfxTriangle, pbSfxSaw, pbSfxSine, pbSfxSquare] {
            script(&Answer::Type("64".into()));
            f();
            assert_eq!(sample_view(&(*instr[0]).smp[0]), before);
        }

        QUEUE.clear();
        TEST_POLL_EVENT = None;
        std::ptr::write(&mut ui, saved_ui);
        std::ptr::write(&mut editor, saved_editor);
        video.frameBuffer = saved_fb;
    }
}

/// Frees a sample's data and puts `saved` back.
unsafe fn freeSmpDataRust(s: &mut Sample, saved: Sample) {
    extern "C" {
        fn freeSmpData(s: *mut Sample);
    }
    freeSmpData(s);
    *s = saved;
}
