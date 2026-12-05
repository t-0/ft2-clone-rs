//! Differential test: the instrument editor (`ft2_inst_ed.rs`) against the
//! original `ft2_inst_ed.c` (the "inst_ed" reference group; its statics are
//! the Rust ones through pointers, and its threads run inline). Random steps
//! run in lockstep (state saved, C run, state restored, Rust run) on random
//! instruments and screens: every exported function (the envelope, preset,
//! sustain/loop, settings and relative note buttons, the scroll bar and
//! check box callbacks, the screens and the extension, copy/exchange, the
//! redrawing), the mouse on the envelopes, piano and instrument switcher,
//! drawPiano() playing and jamming, sanitizeInstrument() on garbage,
//! fileIsInstr(), and .xi saving plus .xi/.pat loading (saved files and
//! crafted, broken and truncated ones). The instruments and their sample
//! data, the song, editor/ui/config/mouse state, widgets, statics, messages,
//! saved files and the screen must match.
//!
//! The busy pointer and the instrument redraw flag aren't compared after a
//! load (the C left the pointer busy after a failed load: see
//! failed_load_clears_busy_pointer), and .xi files with more than 16 samples
//! only load on the Rust side (the C overflowed the heap: see
//! xi_with_more_than_16_samples).

#![allow(static_mut_refs, non_snake_case, clippy::needless_range_loop, clippy::type_complexity)]

use std::ffi::{c_char, c_int, CStr, CString};
use std::path::PathBuf;

use crate::ft2_audio::ChSyncData;
use crate::ft2_bmp::loadBMPs;
use crate::ft2_config::config;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_inst_ed::*;
use crate::ft2_mouse::mouse;
use crate::ft2_pattern_draw::updatePattFontPtrs;
use crate::ft2_replayer::*;
use crate::ft2_structs::{editor, ui, Unichar};
use crate::ft2_video::{setupSprites, video, PAL_NUM};
use crate::widgets::checkboxes::checkBoxes;
use crate::widgets::pushbuttons::pushButtons;
use crate::widgets::radiobuttons::radioButtons;
use crate::widgets::scrollbars::{initializeScrollBars, scrollBars};
use crate::widgets::sysreqs::{SDL_EVENT_KEY_SYM_OFFSET, SDL_KEYDOWN, TEST_POLL_EVENT, TEST_THREADSAFE_LOG};
use crate::widgets::textboxes::textBoxes;

const FB_LEN: usize = SCREEN_W * SCREEN_H;
const SDL_EVENT_SIZE: usize = 56;
const SDLK_ESCAPE: i32 = 27;
const SAMPLE_PAD_LENGTH: usize = (crate::mixer::ft2_mix::MAX_LEFT_TAPS * 2 + 1) + crate::mixer::ft2_mix::MAX_RIGHT_TAPS * 2;
/// the instruments the test uses (and the switcher can select)
const NUM_TEST_INSTR: usize = 12;
/// the instruments saved, restored and compared (the switcher selects any)
const NUM_SAVED_INSTR: usize = 129;

extern "C" {
    fn ref_instEdBind(updVol: *mut bool, updPan: *mut bool, keys: *mut [bool; 96], mouseXY: *const *mut i32, insNum: *mut u16);

    fn ref_sanitizeInstrument(ins: *mut Instr);
    fn ref_sbMidiChPos(pos: u32);
    fn ref_sbMidiPrgPos(pos: u32);
    fn ref_sbMidiBendPos(pos: u32);
    fn ref_setVolumeScroll(pos: u32);
    fn ref_setPanningScroll(pos: u32);
    fn ref_setFinetuneScroll(pos: u32);
    fn ref_setFadeoutScroll(pos: u32);
    fn ref_setVibSpeedScroll(pos: u32);
    fn ref_setVibDepthScroll(pos: u32);
    fn ref_setVibSweepScroll(pos: u32);
    fn ref_testPianoKeysMouseDown(down: bool) -> bool;
    fn ref_testInstrVolEnvMouseDown(down: bool) -> bool;
    fn ref_testInstrPanEnvMouseDown(down: bool) -> bool;
    fn ref_testInstrSwitcherMouseDown() -> bool;
    fn ref_drawPiano(s: *mut ChSyncData);
    fn ref_fileIsInstr(f: *mut Unichar) -> bool;
    fn ref_loadInstr(f: *mut Unichar);
    fn ref_saveInstr(f: *mut Unichar, insNum: i16);

    fn ref_copyInstr();
    fn ref_xchgInstr();
    fn ref_midiChDown();
    fn ref_midiChUp();
    fn ref_midiPrgDown();
    fn ref_midiPrgUp();
    fn ref_midiBendDown();
    fn ref_midiBendUp();
    fn ref_updateNewSample();
    fn ref_updateNewInstrument();
    fn ref_drawSampleC4Hz();
    fn ref_volPreDef1();
    fn ref_volPreDef2();
    fn ref_volPreDef3();
    fn ref_volPreDef4();
    fn ref_volPreDef5();
    fn ref_volPreDef6();
    fn ref_panPreDef1();
    fn ref_panPreDef2();
    fn ref_panPreDef3();
    fn ref_panPreDef4();
    fn ref_panPreDef5();
    fn ref_panPreDef6();
    fn ref_relativeNoteOctUp();
    fn ref_relativeNoteOctDown();
    fn ref_relativeNoteUp();
    fn ref_relativeNoteDown();
    fn ref_volEnvAdd();
    fn ref_volEnvDel();
    fn ref_volEnvSusUp();
    fn ref_volEnvSusDown();
    fn ref_volEnvRepSUp();
    fn ref_volEnvRepSDown();
    fn ref_volEnvRepEUp();
    fn ref_volEnvRepEDown();
    fn ref_panEnvAdd();
    fn ref_panEnvDel();
    fn ref_panEnvSusUp();
    fn ref_panEnvSusDown();
    fn ref_panEnvRepSUp();
    fn ref_panEnvRepSDown();
    fn ref_panEnvRepEUp();
    fn ref_panEnvRepEDown();
    fn ref_volDown();
    fn ref_volUp();
    fn ref_panDown();
    fn ref_panUp();
    fn ref_ftuneDown();
    fn ref_ftuneUp();
    fn ref_fadeoutDown();
    fn ref_fadeoutUp();
    fn ref_vibSpeedDown();
    fn ref_vibSpeedUp();
    fn ref_vibDepthDown();
    fn ref_vibDepthUp();
    fn ref_vibSweepDown();
    fn ref_vibSweepUp();
    fn ref_rbVibWaveSine();
    fn ref_rbVibWaveSquare();
    fn ref_rbVibWaveRampDown();
    fn ref_rbVibWaveRampUp();
    fn ref_cbVEnv();
    fn ref_cbVEnvSus();
    fn ref_cbVEnvLoop();
    fn ref_cbPEnv();
    fn ref_cbPEnvSus();
    fn ref_cbPEnvLoop();
    fn ref_redrawPiano();
    fn ref_handleInstEditorRedrawing();
    fn ref_hideInstEditor();
    fn ref_exitInstEditor();
    fn ref_updateInstEditor();
    fn ref_showInstEditor();
    fn ref_toggleInstEditor();
    fn ref_cbInstMidiEnable();
    fn ref_cbInstMuteComputer();
    fn ref_drawInstEditorExt();
    fn ref_showInstEditorExt();
    fn ref_hideInstEditorExt();
    fn ref_toggleInstEditorExt();

    fn SDL_Init(flags: u32) -> c_int;
    fn allocateSmpData(s: *mut Sample, length: i32, sample16Bit: bool) -> bool;
    fn fixSample(s: *mut Sample);
    fn updateSampleEditorSample();
    fn setupDiskOp() -> bool;
}

/// The no-argument functions: (name, Rust, C).
const PLAIN: &[(&str, unsafe extern "C" fn(), unsafe extern "C" fn())] = &[
    ("copyInstr", copyInstr, ref_copyInstr),
    ("xchgInstr", xchgInstr, ref_xchgInstr),
    ("midiChDown", midiChDown, ref_midiChDown),
    ("midiChUp", midiChUp, ref_midiChUp),
    ("midiPrgDown", midiPrgDown, ref_midiPrgDown),
    ("midiPrgUp", midiPrgUp, ref_midiPrgUp),
    ("midiBendDown", midiBendDown, ref_midiBendDown),
    ("midiBendUp", midiBendUp, ref_midiBendUp),
    ("updateNewSample", updateNewSample, ref_updateNewSample),
    ("updateNewInstrument", updateNewInstrument, ref_updateNewInstrument),
    ("drawSampleC4Hz", drawSampleC4Hz, ref_drawSampleC4Hz),
    ("volPreDef1", volPreDef1, ref_volPreDef1),
    ("volPreDef2", volPreDef2, ref_volPreDef2),
    ("volPreDef3", volPreDef3, ref_volPreDef3),
    ("volPreDef4", volPreDef4, ref_volPreDef4),
    ("volPreDef5", volPreDef5, ref_volPreDef5),
    ("volPreDef6", volPreDef6, ref_volPreDef6),
    ("panPreDef1", panPreDef1, ref_panPreDef1),
    ("panPreDef2", panPreDef2, ref_panPreDef2),
    ("panPreDef3", panPreDef3, ref_panPreDef3),
    ("panPreDef4", panPreDef4, ref_panPreDef4),
    ("panPreDef5", panPreDef5, ref_panPreDef5),
    ("panPreDef6", panPreDef6, ref_panPreDef6),
    ("relativeNoteOctUp", relativeNoteOctUp, ref_relativeNoteOctUp),
    ("relativeNoteOctDown", relativeNoteOctDown, ref_relativeNoteOctDown),
    ("relativeNoteUp", relativeNoteUp, ref_relativeNoteUp),
    ("relativeNoteDown", relativeNoteDown, ref_relativeNoteDown),
    ("volEnvAdd", volEnvAdd, ref_volEnvAdd),
    ("volEnvDel", volEnvDel, ref_volEnvDel),
    ("volEnvSusUp", volEnvSusUp, ref_volEnvSusUp),
    ("volEnvSusDown", volEnvSusDown, ref_volEnvSusDown),
    ("volEnvRepSUp", volEnvRepSUp, ref_volEnvRepSUp),
    ("volEnvRepSDown", volEnvRepSDown, ref_volEnvRepSDown),
    ("volEnvRepEUp", volEnvRepEUp, ref_volEnvRepEUp),
    ("volEnvRepEDown", volEnvRepEDown, ref_volEnvRepEDown),
    ("panEnvAdd", panEnvAdd, ref_panEnvAdd),
    ("panEnvDel", panEnvDel, ref_panEnvDel),
    ("panEnvSusUp", panEnvSusUp, ref_panEnvSusUp),
    ("panEnvSusDown", panEnvSusDown, ref_panEnvSusDown),
    ("panEnvRepSUp", panEnvRepSUp, ref_panEnvRepSUp),
    ("panEnvRepSDown", panEnvRepSDown, ref_panEnvRepSDown),
    ("panEnvRepEUp", panEnvRepEUp, ref_panEnvRepEUp),
    ("panEnvRepEDown", panEnvRepEDown, ref_panEnvRepEDown),
    ("volDown", volDown, ref_volDown),
    ("volUp", volUp, ref_volUp),
    ("panDown", panDown, ref_panDown),
    ("panUp", panUp, ref_panUp),
    ("ftuneDown", ftuneDown, ref_ftuneDown),
    ("ftuneUp", ftuneUp, ref_ftuneUp),
    ("fadeoutDown", fadeoutDown, ref_fadeoutDown),
    ("fadeoutUp", fadeoutUp, ref_fadeoutUp),
    ("vibSpeedDown", vibSpeedDown, ref_vibSpeedDown),
    ("vibSpeedUp", vibSpeedUp, ref_vibSpeedUp),
    ("vibDepthDown", vibDepthDown, ref_vibDepthDown),
    ("vibDepthUp", vibDepthUp, ref_vibDepthUp),
    ("vibSweepDown", vibSweepDown, ref_vibSweepDown),
    ("vibSweepUp", vibSweepUp, ref_vibSweepUp),
    ("rbVibWaveSine", rbVibWaveSine, ref_rbVibWaveSine),
    ("rbVibWaveSquare", rbVibWaveSquare, ref_rbVibWaveSquare),
    ("rbVibWaveRampDown", rbVibWaveRampDown, ref_rbVibWaveRampDown),
    ("rbVibWaveRampUp", rbVibWaveRampUp, ref_rbVibWaveRampUp),
    ("cbVEnv", cbVEnv, ref_cbVEnv),
    ("cbVEnvSus", cbVEnvSus, ref_cbVEnvSus),
    ("cbVEnvLoop", cbVEnvLoop, ref_cbVEnvLoop),
    ("cbPEnv", cbPEnv, ref_cbPEnv),
    ("cbPEnvSus", cbPEnvSus, ref_cbPEnvSus),
    ("cbPEnvLoop", cbPEnvLoop, ref_cbPEnvLoop),
    ("redrawPiano", redrawPiano, ref_redrawPiano),
    ("handleInstEditorRedrawing", handleInstEditorRedrawing, ref_handleInstEditorRedrawing),
    ("hideInstEditor", hideInstEditor, ref_hideInstEditor),
    ("exitInstEditor", exitInstEditor, ref_exitInstEditor),
    ("updateInstEditor", updateInstEditor, ref_updateInstEditor),
    ("showInstEditor", showInstEditor, ref_showInstEditor),
    ("toggleInstEditor", toggleInstEditor, ref_toggleInstEditor),
    ("cbInstMidiEnable", cbInstMidiEnable, ref_cbInstMidiEnable),
    ("cbInstMuteComputer", cbInstMuteComputer, ref_cbInstMuteComputer),
    ("drawInstEditorExt", drawInstEditorExt, ref_drawInstEditorExt),
    ("showInstEditorExt", showInstEditorExt, ref_showInstEditorExt),
    ("hideInstEditorExt", hideInstEditorExt, ref_hideInstEditorExt),
    ("toggleInstEditorExt", toggleInstEditorExt, ref_toggleInstEditorExt),
];

/// The scroll bar callbacks: (name, Rust, C).
const SCROLL: &[(&str, unsafe extern "C" fn(u32), unsafe extern "C" fn(u32))] = &[
    ("sbMidiChPos", sbMidiChPos, ref_sbMidiChPos),
    ("sbMidiPrgPos", sbMidiPrgPos, ref_sbMidiPrgPos),
    ("sbMidiBendPos", sbMidiBendPos, ref_sbMidiBendPos),
    ("setVolumeScroll", setVolumeScroll, ref_setVolumeScroll),
    ("setPanningScroll", setPanningScroll, ref_setPanningScroll),
    ("setFinetuneScroll", setFinetuneScroll, ref_setFinetuneScroll),
    ("setFadeoutScroll", setFadeoutScroll, ref_setFadeoutScroll),
    ("setVibSpeedScroll", setVibSpeedScroll, ref_setVibSpeedScroll),
    ("setVibDepthScroll", setVibDepthScroll, ref_setVibDepthScroll),
    ("setVibSweepScroll", setVibSweepScroll, ref_setVibSweepScroll),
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

/// okBox(): Esc
unsafe fn poll(ev: *mut u8) -> c_int {
    let mut e = [0u8; SDL_EVENT_SIZE];
    e[..4].copy_from_slice(&SDL_KEYDOWN.to_ne_bytes());
    e[SDL_EVENT_KEY_SYM_OFFSET..SDL_EVENT_KEY_SYM_OFFSET + 4].copy_from_slice(&SDLK_ESCAPE.to_ne_bytes());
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
    let len = if r.chance(6) { 1 + r.below(4) as i32 } else { 8 + r.below(700) as i32 };
    assert!(allocateSmpData(s, len, is16));
    for j in 0..len as usize {
        if is16 {
            *(s.dataPtr as *mut i16).add(j) = r.next() as i16 / 4;
        } else {
            *s.dataPtr.add(j) = r.next() as i8 / 4;
        }
    }
    s.length = len;
    s.volume = r.below(65) as u8;
    s.panning = r.next() as u8;
    s.relativeNote = random_relative_note(r);
    s.finetune = r.next() as i8;
    s.flags = if is16 { SAMPLE_16BIT } else { 0 };
    if r.chance(2) {
        s.flags |= 1 + r.below(2) as u8;
        s.loopStart = r.below(len as u64) as i32;
        s.loopLength = 1 + r.below((len - s.loopStart) as u64) as i32;
    }
    for (k, c) in s.name.iter_mut().enumerate().take(r.below(23) as usize) {
        *c = (b'a' + ((k as u8 * 7) % 26)) as c_char;
    }
    fixSample(s);
}

/// -48..71, often at the edges of the range and of an octave step.
fn random_relative_note(r: &mut Rng) -> i8 {
    if r.chance(2) {
        r.of(&[-48i8, -47, -37, -36, -35, 0, 58, 59, 60, 70, 71])
    } else {
        r.below(120) as i8 - 48
    }
}

unsafe fn random_envelope(r: &mut Rng, points: &mut [[i16; 2]; 12], maxY: u64) -> u8 {
    let n = r.of(&[0u8, 1, 2, 3, 6, 11, 12]);
    // (sometimes ending at the right edge: points at 322..324)
    let mut x = if r.chance(4) { 324 - r.below(4) as i16 - 2 * (n.max(1) as i16 - 1) } else { 0 };
    for (i, p) in points.iter_mut().enumerate() {
        if i > 0 {
            x += if x >= 300 { r.of(&[1i16, 2]) } else { r.of(&[1i16, 2, 3, 10, 40]) };
        }
        *p = [x.min(if r.chance(30) { 400 } else { 324 }), r.below(maxY + 1) as i16];
    }
    n
}

unsafe fn random_instr(r: &mut Rng, i: usize) {
    assert!(allocateInstr(i as i16));
    let ins = &mut *instr[i];
    ins.volEnvLength = random_envelope(r, &mut ins.volEnvPoints, 64);
    ins.panEnvLength = random_envelope(r, &mut ins.panEnvPoints, 63);
    let idx = |r: &mut Rng, n: u8| {
        let extra = if r.chance(10) { 2 } else { 0 };
        r.below(n.max(1) as u64 + extra) as u8
    };
    ins.volEnvSustain = idx(r, ins.volEnvLength);
    ins.volEnvLoopStart = idx(r, ins.volEnvLength);
    ins.volEnvLoopEnd = idx(r, ins.volEnvLength).max(ins.volEnvLoopStart);
    ins.panEnvSustain = idx(r, ins.panEnvLength);
    ins.panEnvLoopStart = idx(r, ins.panEnvLength);
    ins.panEnvLoopEnd = idx(r, ins.panEnvLength).max(ins.panEnvLoopStart);
    ins.volEnvFlags = r.below(8) as u8;
    ins.panEnvFlags = r.below(8) as u8;
    ins.autoVibType = r.below(4) as u8;
    ins.autoVibSweep = r.next() as u8;
    ins.autoVibDepth = r.below(16) as u8;
    ins.autoVibRate = r.below(64) as u8;
    ins.fadeout = r.below(0x1000) as u16;
    ins.midiOn = r.chance(2);
    ins.mute = r.chance(2);
    ins.midiChannel = r.below(16) as u8;
    ins.midiProgram = r.below(128) as i16;
    ins.midiBend = r.below(37) as i16;
    for n in ins.note2SampleLUT.iter_mut() {
        *n = r.below(16) as u8;
    }
    for j in 0..16 {
        if r.chance(3) {
            random_sample(r, &mut ins.smp[j]);
        } else if r.chance(3) {
            ins.smp[j].volume = r.below(65) as u8;
            ins.smp[j].relativeNote = random_relative_note(r);
            ins.smp[j].finetune = r.next() as i8;
        }
    }
}

unsafe fn install_instruments(r: &mut Rng) {
    freeAllInstr();
    for i in 1..NUM_TEST_INSTR {
        if !r.chance(4) {
            random_instr(r, i);
        }
        song.instrName[i] = [0; 23];
        for k in 0..r.below(23) as usize {
            song.instrName[i][k] = (b'A' + ((i + k) % 26) as u8) as c_char;
        }
    }
}

unsafe fn random_state(r: &mut Rng) {
    crate::test_support::zero_ui();
    editor.curInstr = r.below(NUM_TEST_INSTR as u64) as u8;
    editor.srcInstr = 1 + r.below(NUM_TEST_INSTR as u64 - 1) as u8; // (never 0: 1 at startup, then the switcher)
    editor.curSmp = r.below(16) as u8;
    editor.srcSmp = r.below(16) as u8;
    editor.instrBankOffset = r.below(16) as u8 * 8;
    editor.sampleBankOffset = r.below(12) as u8;
    // (0..11: the selected point is always within the envelope)
    editor.currVolEnvPoint = r.below(12) as u8;
    editor.currPanEnvPoint = r.below(12) as u8;
    ui.instEditorShown = !r.chance(4);
    ui.instEditorExtShown = r.chance(3);
    ui.scopesShown = !ui.instEditorExtShown;
    ui.instrSwitcherShown = !r.chance(4);
    ui.extendedPatternEditor = r.chance(6);
    ui.patternEditorShown = !ui.instEditorShown;
    ui.advEditShown = r.chance(8);
    config.ptnAcc = r.below(2) as i16;
    song.numChannels = 2 * (1 + r.below(16) as i32);
    // (the pattern editor is drawn when leaving the instrument editor)
    ui.maxVisibleChannels = crate::ft2_pattern_ed::getMaxVisibleChannels();
    ui.numChannelsShown = (song.numChannels as u8).min(ui.maxVisibleChannels);
    ui.pattChanScrollShown = song.numChannels > ui.maxVisibleChannels as i32;
    ui.channelOffset = 0;
    crate::ft2_pattern_ed::updatePatternWidth();
    for (i, c) in channel.iter_mut().enumerate() {
        c.instrNum = r.below(NUM_TEST_INSTR as u64) as u8;
        c.keyOff = r.chance(3);
        c.finalPeriod = r.below(10000) as u16;
        c.finetune = r.next() as i8;
        c.relativeNote = r.below(40) as i8 - 20;
        let _ = i;
    }

    mouse.x = r.below(640) as i32;
    mouse.y = r.below(400) as i32;
    mouse.leftButtonReleased = r.chance(2);
    mouse.rightButtonReleased = !mouse.leftButtonReleased && r.chance(2);
    mouse.lastUsedObjectType = r.below(3) as i16 - 1;

    let (_, _, _, xy, _) = test_static_ptrs();
    for p in xy {
        *p = r.below(500) as i32;
    }
    crate::widgets::textboxes::updateTextBoxPointers();
}

/// The mouse on (or near) an envelope point.
unsafe fn mouse_near_envelope(r: &mut Rng, vol: bool) {
    let ins = instr[editor.curInstr as usize];
    if ins.is_null() || r.chance(4) {
        mouse.x = 7 + r.below(330) as i32;
        mouse.y = if vol { 186 + r.below(74) as i32 } else { 274 + r.below(74) as i32 };
        return;
    }
    let p = if vol { (*ins).volEnvPoints[r.below(12) as usize] } else { (*ins).panEnvPoints[r.below(12) as usize] };
    mouse.x = 8 + p[0] as i32 + r.below(7) as i32 - 3;
    mouse.y = if vol { 190 + 64 - p[1] as i32 } else { 277 + 63 - p[1] as i32 } + r.below(7) as i32 - 3;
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

#[derive(PartialEq)]
struct Snap {
    ret: i64,
    statics: Vec<u8>,
    instrs: Vec<InstrView>,
    names: Vec<u8>,
    editor: Vec<u8>,
    config: Vec<u8>,
    ui: Vec<u8>,
    mouse: Vec<u8>,
    captions: Vec<u8>,
    widgets: Vec<u8>,
    text: Vec<u8>,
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

unsafe fn statics_bytes() -> Vec<u8> {
    let (v, p, keys, xy, n) = test_static_ptrs();
    let mut out = vec![*v as u8, *p as u8];
    out.extend((*keys).iter().map(|&k| k as u8));
    for q in xy {
        out.extend((*q).to_ne_bytes());
    }
    out.extend((*n).to_ne_bytes());
    out
}

/// `load`: the busy pointer and the redraw flag aren't compared.
unsafe fn snap(ret: i64, fb: &[u32], messages: Vec<String>, load: bool) -> Snap {
    let mut u = std::ptr::read(&ui);
    let mut e = std::ptr::read(&editor);
    if load {
        u.setMouseBusy = false;
        u.setMouseIdle = false;
        e.updateCurInstr = false;
    }
    let captions;
    let text;
    Snap {
        ret,
        statics: statics_bytes(),
        instrs: (0..NUM_SAVED_INSTR).map(|i| instr_view(i)).collect(),
        names: bytes(&song.instrName).to_vec(),
        editor: bytes(&e).to_vec(),
        config: bytes(&config).to_vec(),
        ui: bytes(&u).to_vec(),
        mouse: bytes(&mouse).to_vec(),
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
            captions = out;
            text = bytes(&t).to_vec();
            bytes(&p).to_vec()
        },
        captions,
        text,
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
    if c.statics != r.statics {
        d.push(format!("statics (byte {:?})", first_diff(&c.statics, &r.statics)));
    }
    for i in 0..NUM_SAVED_INSTR {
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
                        d.push(format!("instrument {i} sample {j} data"));
                    }
                }
            }
            (a, b) if a.is_some() != b.is_some() => {
                d.push(format!("instrument {i}: C {} / Rust {}", a.is_some(), b.is_some()))
            }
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
    chk!(names, editor, config, ui, mouse, captions, widgets, text, radio, check, scroll);
    if c.messages != r.messages {
        d.push(format!("messages: C {:?} / Rust {:?}", c.messages, r.messages));
    }
    if c.fb != r.fb {
        let i = (0..FB_LEN).find(|&i| c.fb[i] != r.fb[i]).unwrap();
        d.push(format!("framebuffer at ({}, {})", i % SCREEN_W, i / SCREEN_W));
    }
    d.join(", ")
}

/* ------------------------------- state --------------------------------- */

struct State {
    statics: Vec<u8>,
    channels: Vec<u8>,
    names: Vec<u8>,
    editor: Vec<u8>,
    config: Vec<u8>,
    ui: Vec<u8>,
    mouse: Vec<u8>,
    widgets: [Vec<u8>; 5],
    instrs: Vec<Option<(Instr, Vec<Option<Vec<u8>>>)>>,
    textIntoInstr: Vec<(usize, usize, usize)>,
    fb: Vec<u32>,
}

unsafe fn allocation(s: &Sample) -> Option<Vec<u8>> {
    (!s.origDataPtr.is_null()).then(|| {
        let n = s.length.max(0) as usize * if s.flags & SAMPLE_16BIT != 0 { 2 } else { 1 } + SAMPLE_PAD_LENGTH;
        std::slice::from_raw_parts(s.origDataPtr as *const u8, n).to_vec()
    })
}

unsafe fn save_state(fb: &[u32]) -> State {
    State {
        statics: statics_bytes(),
        channels: bytes(&channel).to_vec(),
        names: bytes(&song.instrName).to_vec(),
        editor: bytes(&editor).to_vec(),
        config: bytes(&config).to_vec(),
        ui: bytes(&ui).to_vec(),
        mouse: bytes(&mouse).to_vec(),
        widgets: [
            bytes(&pushButtons).to_vec(),
            bytes(&radioButtons).to_vec(),
            bytes(&checkBoxes).to_vec(),
            bytes(&scrollBars).to_vec(),
            bytes(&textBoxes).to_vec(),
        ],
        instrs: (1..NUM_SAVED_INSTR)
            .map(|i| (!instr[i].is_null()).then(|| (*instr[i], (*instr[i]).smp.iter().map(|s| allocation(s)).collect())))
            .collect(),
        textIntoInstr: textBoxes
            .iter()
            .enumerate()
            .filter_map(|(t, tb)| {
                let p = tb.textPtr as usize;
                (1..NUM_SAVED_INSTR).find_map(|i| {
                    let base = instr[i] as usize;
                    (!instr[i].is_null() && p >= base && p < base + std::mem::size_of::<Instr>()).then_some((t, i, p - base))
                })
            })
            .collect(),
        fb: fb.to_vec(),
    }
}

unsafe fn restore_state(st: &State, fb: &mut [u32]) {
    let (v, p, keys, xy, n) = test_static_ptrs();
    let s = &st.statics;
    *v = s[0] != 0;
    *p = s[1] != 0;
    for (k, b) in (*keys).iter_mut().zip(&s[2..98]) {
        *k = *b != 0;
    }
    for (i, q) in xy.iter().enumerate() {
        **q = i32::from_ne_bytes(s[98 + i * 4..102 + i * 4].try_into().unwrap());
    }
    *n = u16::from_ne_bytes(s[114..116].try_into().unwrap());

    copy_into(&mut song.instrName, &st.names);
    copy_into(&mut editor, &st.editor);
    copy_into(&mut config, &st.config);
    copy_into(&mut ui, &st.ui);
    copy_into(&mut mouse, &st.mouse);
    copy_into(&mut pushButtons, &st.widgets[0]);
    copy_into(&mut radioButtons, &st.widgets[1]);
    copy_into(&mut checkBoxes, &st.widgets[2]);
    copy_into(&mut scrollBars, &st.widgets[3]);
    copy_into(&mut textBoxes, &st.widgets[4]);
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
    fb.copy_from_slice(&st.fb);
}

/* ------------------------------- files --------------------------------- */

/// The test's scratch files.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ft2_inst_ed_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn put16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}

fn put32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

/// A crafted .xi (`maxSamples`: the most samples in it).
fn craft_xi(r: &mut Rng, maxSamples: u64) -> Vec<u8> {
    let mut h = vec![0u8; 298];
    h[..21].copy_from_slice(b"Extended Instrument: ");
    for b in h[21..296].iter_mut() {
        *b = r.next() as u8;
    }
    let old = r.chance(6);
    put16(&mut h, 64, if old { 0x0101 } else if r.chance(20) { 0x0103 } else { 0x0102 });
    for b in h[66..162].iter_mut() {
        let n = if r.chance(5) { 256 } else { 16 };
        *b = r.below(n) as u8;
    }
    let numSamples = r.below(maxSamples + 1) as u16;
    if old {
        // (the v1.01 header is 20 bytes shorter: the sample count is where midiProgram is)
        put16(&mut h, 276, numSamples);
        h.truncate(278);
    } else {
        put16(&mut h, 296, numSamples);
    }
    let mut data = Vec::new();
    for _ in 0..numSamples {
        let mut s = [0u8; 40];
        let flags = r.of(&[0u8, 1, 2, 3, 16, 17, 18, 32, 48, 49, 0xFF]);
        let len = if r.chance(8) { 0 } else if r.chance(8) { r.below(6) as u32 } else { r.below(1500) as u32 };
        put32(&mut s, 0, if r.chance(30) { 0x8000_0000 | len } else { len });
        put32(&mut s, 4, r.below(len as u64 + 10) as u32);
        put32(&mut s, 8, r.below(len as u64 + 10) as u32);
        for b in s[12..40].iter_mut() {
            *b = r.next() as u8;
        }
        s[14] = flags;
        h.extend_from_slice(&s);
        let stored = if len & 0x8000_0000 != 0 { 0 } else { len as usize };
        data.extend((0..stored).map(|_| r.next() as u8));
    }
    h.extend(data);
    // (truncated, but still an instrument: others go to the sample loader)
    if r.chance(6) {
        let n = 22 + r.below(h.len() as u64 - 21) as usize;
        h.truncate(n);
    }
    h
}

/// A crafted Gravis Ultrasound .pat.
fn craft_pat(r: &mut Rng) -> Vec<u8> {
    let mut h = vec![0u8; 239];
    h[..22].copy_from_slice(b"GF1PATCH110\0ID#000002\0");
    for b in h[22..239].iter_mut() {
        *b = r.next() as u8;
    }
    h[151] = r.of(&[0u8, 1, 1, 1, 2]);
    let numSamples = r.of(&[0u8, 1, 1, 2, 3, 16, 17]);
    h[198] = numSamples;
    for _ in 0..numSamples.clamp(1, 16) {
        let mut w = [0u8; 96];
        for b in w.iter_mut() {
            *b = r.next() as u8;
        }
        let len = if r.chance(10) { 0 } else { r.below(1200) as u32 };
        put32(&mut w, 8, len);
        let ls = r.below(len as u64 + 1) as u32;
        put32(&mut w, 12, ls);
        put32(&mut w, 16, ls + r.below((len - ls) as u64 + 1) as u32);
        put16(&mut w, 20, r.of(&[0u16, 8363, 22050, 44100, 65535]));
        // (frequencies in 1/1000 Hz; 0 would be log2(0))
        let freqs = [1000u32, 8176, 32703, 261626, 440000, 4186009, 12543854, 4_000_000_000];
        put32(&mut w, 22, r.of(&freqs));
        put32(&mut w, 26, r.of(&freqs));
        put32(&mut w, 30, r.of(&[261626u32, 440000, 1000, 2_000_000]));
        w[36] = r.below(16) as u8;
        w[55] = r.next() as u8;
        put16(&mut w, 58, r.of(&[0u16, 0, 1024]));
        h.extend_from_slice(&w);
        h.extend((0..len).map(|_| r.next() as u8));
    }
    // (truncated, but still an instrument: others go to the sample loader)
    if r.chance(6) {
        let n = 22 + r.below(h.len() as u64 - 21) as usize;
        h.truncate(n);
    }
    h
}

/* ------------------------------ the steps ------------------------------ */

#[derive(Clone, Debug)]
enum Op {
    Plain(usize),
    Scroll(usize, u32),
    Piano(bool),
    Env(bool, bool),
    Switcher,
    DrawPiano(Option<Vec<(u8, u8)>>),
    Sanitize(Vec<u8>),
    IsInstr(Vec<u8>),
    Save(i16),
    Load(Vec<u8>),
}

/// The step, with files as their size and hash.
fn short(op: &Op) -> String {
    match op {
        Op::Load(b) | Op::IsInstr(b) | Op::Sanitize(b) => {
            format!("{} ({} bytes, {:08x})", format!("{op:?}").split('(').next().unwrap(), b.len(), hash(b))
        }
        _ => format!("{op:?}"),
    }
}

fn hash(b: &[u8]) -> i64 {
    b.iter().fold(0u32, |h, &x| h.wrapping_mul(31).wrapping_add(x as u32)) as i64
}

unsafe fn run_op(op: &Op, rust: bool) -> i64 {
    match op {
        Op::Plain(i) => {
            if rust { PLAIN[*i].1() } else { PLAIN[*i].2() }
            0
        }
        Op::Scroll(i, pos) => {
            if rust { SCROLL[*i].1(*pos) } else { SCROLL[*i].2(*pos) }
            0
        }
        Op::Piano(down) => (if rust { testPianoKeysMouseDown(*down) } else { ref_testPianoKeysMouseDown(*down) }) as i64,
        Op::Env(vol, down) => (match (vol, rust) {
            (true, true) => testInstrVolEnvMouseDown(*down),
            (true, false) => ref_testInstrVolEnvMouseDown(*down),
            (false, true) => testInstrPanEnvMouseDown(*down),
            (false, false) => ref_testInstrPanEnvMouseDown(*down),
        }) as i64,
        Op::Switcher => (if rust { testInstrSwitcherMouseDown() } else { ref_testInstrSwitcherMouseDown() }) as i64,
        Op::DrawPiano(sync) => {
            let mut data: Option<Box<ChSyncData>> = sync.as_ref().map(|chans| {
                let mut d: Box<ChSyncData> = Box::new(std::mem::zeroed());
                for (c, &(ins, note)) in d.channels.iter_mut().zip(chans) {
                    c.instrNum = ins;
                    c.pianoNoteNum = note;
                }
                d
            });
            let p = data.as_mut().map_or(std::ptr::null_mut(), |d| &mut **d as *mut ChSyncData);
            if rust { drawPiano(p) } else { ref_drawPiano(p) }
            0
        }
        Op::Sanitize(b) => {
            let mut ins: Instr = std::mem::zeroed();
            let n = std::mem::size_of::<Instr>() - std::mem::size_of::<[Sample; 16]>();
            std::ptr::copy_nonoverlapping(b.as_ptr(), &mut ins as *mut Instr as *mut u8, n.min(b.len()));
            if rust { sanitizeInstrument(&mut ins) } else { ref_sanitizeInstrument(&mut ins) }
            hash(&bytes(&ins)[..n])
        }
        Op::IsInstr(b) => {
            let path = scratch("test.bin");
            std::fs::write(&path, b).unwrap();
            let c = CString::new(path.to_str().unwrap()).unwrap();
            let r = if rust { fileIsInstr(c.as_ptr() as *mut Unichar) } else { ref_fileIsInstr(c.as_ptr() as *mut Unichar) };
            std::fs::remove_file(&path).ok();
            r as i64
        }
        Op::Save(i) => {
            let path = scratch("test.xi");
            std::fs::remove_file(&path).ok();
            let c = CString::new(path.to_str().unwrap()).unwrap();
            if rust { saveInstr(c.as_ptr() as *mut Unichar, *i) } else { ref_saveInstr(c.as_ptr() as *mut Unichar, *i) }
            // (the file itself is compared, then loaded back)
            let data = std::fs::read(&path).ok();
            let h = data.as_deref().map_or(-1, hash);
            if data.is_some() && editor.curInstr != 0 {
                if rust { loadInstr(c.as_ptr() as *mut Unichar) } else { ref_loadInstr(c.as_ptr() as *mut Unichar) }
            }
            std::fs::remove_file(&path).ok();
            h
        }
        Op::Load(b) => {
            let path = scratch("test.ins");
            std::fs::write(&path, b).unwrap();
            let c = CString::new(path.to_str().unwrap()).unwrap();
            if rust { loadInstr(c.as_ptr() as *mut Unichar) } else { ref_loadInstr(c.as_ptr() as *mut Unichar) }
            std::fs::remove_file(&path).ok();
            0
        }
    }
}

fn random_op(r: &mut Rng) -> Op {
    match r.below(32) {
        0..=11 => Op::Plain(r.below(PLAIN.len() as u64) as usize),
        12..=14 => {
            // (within each bar's range, in SCROLL's order)
            const MAX: [u32; 10] = [15, 127, 36, 64, 255, 255, 0xFFF, 0x3F, 0xF, 0xFF];
            let i = r.below(SCROLL.len() as u64) as usize;
            let pos = if r.chance(3) { [0, MAX[i]][r.below(2) as usize] } else { r.below(MAX[i] as u64 + 1) as u32 };
            Op::Scroll(i, pos)
        }
        15 | 16 => Op::Piano(r.chance(2)),
        17..=20 => Op::Env(r.chance(2), r.chance(2)),
        21 | 22 => Op::Switcher,
        23 => Op::DrawPiano(r.chance(2).then(|| {
            (0..32).map(|_| (r.below(NUM_TEST_INSTR as u64) as u8, r.below(100) as u8)).collect()
        })),
        24 => Op::Sanitize((0..400).map(|_| r.next() as u8).collect()),
        25 => {
            let mut b: Vec<u8> = (0..r.below(30)).map(|_| r.next() as u8).collect();
            if r.chance(2) {
                let magic: &[u8] = if r.chance(2) { b"Extended Instrument: " } else { b"GF1PATCH110\0ID#000002\0" };
                b = [magic, &b].concat();
                let n = r.below(b.len() as u64 + 1) as usize;
                if r.chance(3) {
                    b.truncate(n);
                }
            }
            Op::IsInstr(b)
        }
        26 | 27 => Op::Save(r.below(NUM_TEST_INSTR as u64) as i16),
        28..=30 => Op::Load(craft_xi(r, 16)),
        _ => Op::Load(craft_pat(r)),
    }
}

/// Positions the mouse for a mouse step.
unsafe fn place_mouse(r: &mut Rng, op: &Op) {
    match op {
        Op::Env(vol, _) => mouse_near_envelope(r, *vol),
        Op::Piano(_) => {
            mouse.x = r.below(632) as i32;
            mouse.y = 345 + r.below(60) as i32;
        }
        Op::Switcher => {
            // (often on a column edge)
            const EDGES: [i32; 26] = [
                387, 388, 402, 403, 405, 406, 503, 504, 510, 511, 525, 526, 528, 529, 626, 627, 422, 423, 424, 438,
                439, 445, 446, 560, 561, 585,
            ];
            ui.extendedPatternEditor = r.chance(2); // (the two layouts)
            mouse.x = if r.chance(4) { 380 + r.below(250) as i32 } else { r.of(&EDGES) + r.below(3) as i32 - 1 };
            mouse.y = match r.below(4) {
                0 => r.of(&[4, 5, 47, 48, 91, 92, 98, 99, 152, 153]),
                1 => r.below(160) as i32,
                _ => 5 + r.below(43) as i32, // (the rows of both layouts)
            };
        }
        _ => {}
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
    assert!(setupDiskOp());
    // (setupGUI()'s file name buffers)
    static mut NAMES: [[Unichar; 4096]; 2] = [[0; 4096]; 2];
    editor.tmpFilenameU = NAMES[0].as_mut_ptr();
    editor.tmpInstrFilenameU = NAMES[1].as_mut_ptr();
    TEST_POLL_EVENT = Some(poll);
    crate::ft2_sample_ed_features::TEST_SPAWN = Some(run_inline);
    // the C file's statics are the Rust ones
    let (v, p, keys, xy, n) = test_static_ptrs();
    ref_instEdBind(v, p, keys, xy.as_ptr(), n);
}

unsafe fn teardown() {
    TEST_POLL_EVENT = None;
    crate::ft2_sample_ed_features::TEST_SPAWN = None;
    freeAllInstr();
    std::fs::remove_dir_all(scratch("x").parent().unwrap()).ok();
}

fn take_messages() -> Vec<String> {
    std::mem::take(&mut *TEST_THREADSAFE_LOG.lock().unwrap_or_else(|e| e.into_inner()))
}

#[test]
fn inst_ed_matches_c() {
    let _g = crate::test_support::lock_globals();
    let sessions: usize = std::env::var("FT2_TEST_INST_ED_SESSIONS").ok().and_then(|v| v.parse().ok()).unwrap_or(3000);
    let verbose = std::env::var_os("FT2_TEST_VERBOSE").is_some();
    let mut r = Rng(0x1257_ED17);

    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_ui = std::ptr::read(&ui);
        let saved_editor = std::ptr::read(&editor);
        let saved_config = std::ptr::read(&config);
        let saved_mouse = std::ptr::read(&mouse);
        setup(&mut fb);
        take_messages();

        let mut steps = 0usize;
        for session in 0..sessions {
            install_instruments(&mut r);
            random_state(&mut r);
            updateSampleEditorSample();
            fb.iter_mut().enumerate().for_each(|(i, px)| *px = ((i % 16) as u32) << 24);

            for step in 0..1 + r.below(12) {
                if r.chance(6) {
                    random_state(&mut r);
                }
                let op = random_op(&mut r);
                place_mouse(&mut r, &op);
                if verbose {
                    eprintln!("session {session} step {step}: {}", short(&op));
                }
                let load = matches!(op, Op::Load(_) | Op::Save(_));
                // (the threads replace the instrument; the main loop then points the text boxes at the new one)
                let replaces = load || matches!(op, Op::Plain(0));

                let pre = save_state(&fb);
                let cret = run_op(&op, false);
                if replaces {
                    crate::widgets::textboxes::updateTextBoxPointers();
                }
                let c = snap(cret, &fb, take_messages(), load);
                restore_state(&pre, &mut fb);
                let rret = run_op(&op, true);
                if replaces {
                    crate::widgets::textboxes::updateTextBoxPointers();
                }
                let rs = snap(rret, &fb, take_messages(), load);

                if c != rs {
                    panic!("session {session} step {step} ({}): {}", short(&op), describe(&c, &rs));
                }
                steps += 1;
            }
        }
        eprintln!("inst_ed: {sessions} sessions, {steps} steps identical");

        teardown();
        std::ptr::write(&mut ui, saved_ui);
        std::ptr::write(&mut editor, saved_editor);
        std::ptr::write(&mut config, saved_config);
        std::ptr::write(&mut mouse, saved_mouse);
        video.frameBuffer = saved_fb;
    }
}

/* ------------------------------- the fixes ----------------------------- */

/// An .xi with more than 16 samples loads the first 16 (and says so); the C
/// read all of their data into smp[0..numSamples], past the instrument.
#[test]
fn xi_with_more_than_16_samples() {
    let _g = crate::test_support::lock_globals();
    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_editor = std::ptr::read(&editor);
        setup(&mut fb);
        take_messages();

        let mut h = vec![0u8; 298];
        h[..21].copy_from_slice(b"Extended Instrument: ");
        put16(&mut h, 64, 0x0102);
        put16(&mut h, 296, 20);
        let mut data = Vec::new();
        for i in 0..20u8 {
            let mut s = [0u8; 40];
            put32(&mut s, 0, 10 + i as u32);
            s[12] = 64;
            s[17] = 1;
            s[18] = b'a' + i;
            h.extend_from_slice(&s);
            // (deltas: every point is i + 1)
            data.push(i + 1);
            data.extend(std::iter::repeat_n(0, 9 + i as usize));
        }
        h.extend(data);

        let path = scratch("big.xi");
        std::fs::write(&path, &h).unwrap();
        let c = CString::new(path.to_str().unwrap()).unwrap();
        editor.curInstr = 3;
        loadInstr(c.as_ptr() as *mut Unichar);

        let ins = &*instr[3];
        for i in 0..16 {
            let s = &ins.smp[i];
            assert_eq!(s.length, 10 + i as i32, "sample {i}");
            assert_eq!(s.name[0] as u8, b'a' + i as u8);
            assert!((0..s.length as usize).all(|j| *s.dataPtr.add(j) == i as i8 + 1), "sample {i} data");
        }
        let messages = take_messages();
        assert!(messages.iter().any(|m| m.contains(">16 samples")), "{messages:?}");

        teardown();
        std::ptr::write(&mut editor, saved_editor);
        video.frameBuffer = saved_fb;
    }
}

/// A failed or empty instrument load doesn't leave the busy pointer on (the
/// C only cleared it after a successful one); an emptied instrument is
/// redrawn.
#[test]
fn failed_load_clears_busy_pointer() {
    let _g = crate::test_support::lock_globals();
    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_editor = std::ptr::read(&editor);
        let saved_ui = std::ptr::read(&ui);
        setup(&mut fb);
        crate::test_support::zero_ui();

        let mut wrong_version = vec![0u8; 298];
        wrong_version[..21].copy_from_slice(b"Extended Instrument: ");
        put16(&mut wrong_version, 64, 0x0200);
        let mut empty = wrong_version.clone();
        put16(&mut empty, 64, 0x0102);
        let mut bad_pat = vec![0u8; 239];
        bad_pat[..22].copy_from_slice(b"GF1PATCH110\0ID#000002\0");
        bad_pat[151] = 2; // layers

        let path = scratch("bad.xi");
        for (file, emptied) in [(wrong_version, false), (empty, true), (bad_pat, false)] {
            std::fs::write(&path, &file).unwrap();
            let c = CString::new(path.to_str().unwrap()).unwrap();
            editor.curInstr = 2;
            assert!(allocateInstr(2));
            editor.updateCurInstr = false;
            loadInstr(c.as_ptr() as *mut Unichar);
            assert!(editor.busy, "mouseAnimOn()");
            if emptied {
                assert!(instr[2].is_null());
                assert!(editor.updateCurInstr, "the emptied instrument is redrawn (and the pointer reset there)");
            } else {
                assert!(!instr[2].is_null());
                assert!(ui.setMouseIdle && !ui.setMouseBusy, "the busy pointer is turned off");
            }
            freeInstr(2);
        }
        take_messages();

        teardown();
        std::ptr::write(&mut editor, saved_editor);
        std::ptr::write(&mut ui, saved_ui);
        video.frameBuffer = saved_fb;
    }
}

