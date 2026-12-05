//! The instrument editor (port of `ft2_inst_ed.c`): envelopes (drawing,
//! points with the mouse, presets, sustain/loop), sample settings (volume,
//! panning, finetune, relative note, fadeout, auto-vibrato), the piano with
//! the note->sample map, the extension screen (MIDI), the instrument
//! switcher's mouse handling, copy/exchange, and .xi saving and .xi/.pat
//! loading (on threads).
//!
//! Differences from the C (see C_BUGS.md):
//! - an .xi with more than 16 samples: the C read the sample data of all of
//!   them into `smp[0..numSamples]`, past the instrument (heap overflow);
//!   only the first 16 are loaded now, and the "extra samples were
//!   discarded" warning (dead code in the C) is shown.
//! - a failed or empty instrument load left the busy mouse pointer on (and
//!   an emptied instrument not redrawn).
//! - .pat loading resumed audio on all error paths but one (out of memory).

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_void, CStr};
use std::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};

use crate::ft2_audio::{lockMixerCallback, pauseAudio, resumeAudio, unlockMixerCallback, ChSyncData};
use crate::ft2_bmp::bmp;
use crate::ft2_config::config;
use crate::ft2_draw::{
    blit, blitFast, charOut, charOutBg, clearRect, drawFramework, fillRect, hLine, hexOutBg, textOut, textOutFixed,
    textOutShadow, textOutTinyOutline, FRAMEWORK_TYPE1, PAL_BCKGRND, PAL_DESKTOP, PAL_DSKTOP2, PAL_FORGRND, SCREEN_W,
};
use crate::ft2_mouse::{mouse, mouseAnimOn, setMouseBusy, OBJECT_INSPANENV, OBJECT_INSTRSWITCH, OBJECT_INSVOLENV, OBJECT_PIANO};
use crate::ft2_palette::{PAL_BLCKMRK, PAL_BLCKTXT, PAL_PATTEXT};
use crate::ft2_pattern_ed::{
    exitPatternEditorExtended, hidePatternEditor, showPatternEditor, updateAdvEdit, updateInstrumentSwitcher,
};
use crate::ft2_replayer::{
    allocateInstr, channel, conv16BitSample, conv8BitSample, delta2Samp, fixInstrAndSampleNames, freeInstr, getPianoKey, getSampleC4Hz, getUsedSamples, instr,
    pauseMusic, resumeMusic, samp2Delta, setSampleC4Hz, setSongModifiedFlag, song, Instr, Sample, ENV_ENABLED, LOOP_FORWARD,
    ENV_LOOP, ENV_SUSTAIN, LOOP_PINGPONG, MAX_SMP_PER_INST, NOTE_C4, SAMPLE_16BIT, SAMPLE_STEREO,
};
use crate::ft2_structs::{editor, ui, Unichar};
use crate::ft2_tables::{dec2StrTab, dec3StrTab, noteTab1, noteTab2};
use crate::ft2_video::video;
use crate::loaders::common::MAX_SAMPLE_LEN;
use crate::savers::common::{ufopen, ustrcpy};
use crate::scopes::ft2_scopes::drawScopeFramework;
use crate::widgets::checkboxes::{checkBoxes, drawCheckBox, hideCheckBox, showCheckBox};
use crate::widgets::gui::{hideTopScreen, showTopScreen, DONT_RESTORE_SCREENS, FRAMEWORK_TYPE2};
use crate::widgets::pushbuttons::{hidePushButton, showPushButton};
use crate::widgets::radiobuttons::{
    hideRadioButtonGroup, radioButtons, showRadioButtonGroup, uncheckRadioButtonGroup, RADIOBUTTON_CHECKED,
};
use crate::widgets::scrollbars::{hideScrollBar, scrollBarScrollLeft, scrollBarScrollRight, setScrollBarPos, showScrollBar};
use crate::widgets::sysreqs::{okBox, okBoxThreadSafe};
use crate::widgets::textboxes::updateTextBoxPointers;

/// Widget IDs (ft2_pushbuttons.h, ft2_checkboxes.h, ft2_scrollbars.h, ft2_radiobuttons.h)
pub mod ids {
    pub const SB_INST_VOL: u16 = 8;
    pub const SB_INST_PAN: u16 = 9;
    pub const SB_INST_FTUNE: u16 = 10;
    pub const SB_INST_FADEOUT: u16 = 11;
    pub const SB_INST_VIBSPEED: u16 = 12;
    pub const SB_INST_VIBDEPTH: u16 = 13;
    pub const SB_INST_VIBSWEEP: u16 = 14;
    pub const SB_INST_EXT_MIDI_CH: u16 = 15;
    pub const SB_INST_EXT_MIDI_PRG: u16 = 16;
    pub const SB_INST_EXT_MIDI_BEND: u16 = 17;
    pub const CB_INST_VENV: u16 = 20;
    pub const CB_INST_VENV_SUS: u16 = 21;
    pub const CB_INST_VENV_LOOP: u16 = 22;
    pub const CB_INST_PENV: u16 = 23;
    pub const CB_INST_PENV_SUS: u16 = 24;
    pub const CB_INST_PENV_LOOP: u16 = 25;
    pub const CB_INST_EXT_MIDI: u16 = 26;
    pub const CB_INST_EXT_MUTE: u16 = 27;
    /// the instrument editor's push buttons (presets, envelope buttons,
    /// settings arrows, exit, relative note) are PB_INST_VDEF1..=PB_INST_HALFTONE_DOWN
    pub const PB_INST_VDEF1: u16 = 176;
    pub const PB_INST_HALFTONE_DOWN: u16 = 222;
    /// the extension's: PB_INST_EXT_MIDI_CH_DOWN..=PB_INST_EXT_MIDI_BEND_UP
    pub const PB_INST_EXT_MIDI_CH_DOWN: u16 = 223;
    pub const PB_INST_EXT_MIDI_BEND_UP: u16 = 228;
    pub const RB_INST_WAVE_SINE: u16 = 17;
    pub const RB_INST_WAVE_SQUARE: u16 = 18;
    pub const RB_INST_WAVE_RAMP_DOWN: u16 = 19;
    pub const RB_INST_WAVE_RAMP_UP: u16 = 20;
    pub const RB_GROUP_INST_WAVEFORM: u16 = 107;
}
use ids::*;
use crate::ft2_sample_ed::{allocateSmpData, cloneSample, fixSample, hideSampleEditor, hideSampleEditorExt, reallocateSmpData, sanitizeSample, unfixSample, updateSampleEditor, updateSampleEditorSample};

const DONT_TRIGGER_CALLBACK: bool = false;

const FONT8_CHAR_W: usize = 5;
const FONT8_CHAR_H: usize = 7;
const FONT8_WIDTH: usize = 80;

const INSTR_XI_HEADER_SIZE: usize = 298;
const XM_SMP_HDR_SIZE: usize = 40;
const INSTR_HEADER_SIZE_PAT: usize = 239; // sizeof (patHdr_t)
const PAT_WAVE_HDR_SIZE: usize = 96; // sizeof (patWaveHdr_t)
const PROG_NAME_STR: &[u8] = b"Fasttracker II clone";

extern "C" {
    fn fread(ptr: *mut c_void, size: usize, n: usize, f: *mut c_void) -> usize;
    fn fwrite(ptr: *const c_void, size: usize, n: usize, f: *mut c_void) -> usize;
    fn fseek(f: *mut c_void, offset: std::ffi::c_long, whence: i32) -> i32;
    fn fclose(f: *mut c_void) -> i32;

    // not ported yet (ft2_sample_ed.c)
    // ft2_loaders (Rust, C names)
    fn loadSample(filenameU: *mut Unichar, smpNr: u8, instrFlag: bool) -> bool;
}

const SEEK_CUR: i32 = 1;

const keyIsBlackTab: [bool; 12] = [false, true, false, true, false, false, true, false, true, false, true, false];
const sharpNote1Char: [u8; 12] = *b"CCDDEFFGGAAB";
const sharpNote2Char: [u8; 12] = *b"-#-#--#-#-#-";
const flatNote1Char: [u8; 12] = *b"CDDEEFGGAABB";
const flatNote2Char: [u8; 12] = *b"-b-b--b-b-b-";
const whiteKeyIndex: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];
const whiteKeysBmpOrder: [u16; 12] = [0, 0, 506, 0, 1012, 0, 0, 506, 0, 506, 0, 1012];
const keyDigitXPos: [u8; 12] = [11, 16, 22, 27, 33, 44, 49, 55, 60, 66, 71, 77];
const keyXPos: [u8; 12] = [8, 15, 19, 26, 30, 41, 48, 52, 59, 63, 70, 74];

/// Envelope redraw flags (volatile in the C).
static mut updateVolEnv: bool = false;
static mut updatePanEnv: bool = false;
static mut pianoKeyStatus: [bool; 96] = [false; 96];
static mut lastMouseX: i32 = 0;
static mut lastMouseY: i32 = 0;
static mut saveMouseX: i32 = 0;
static mut saveMouseY: i32 = 0;

const mx2PianoKey: [u8; 77] = [
    0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 3, 3, 3, 4, 4, 4, 4, 4, 4, 4, 4, 5, 5, 5, 5, 5, 5, 5, 6, 6,
    6, 6, 6, 6, 6, 7, 7, 7, 7, 8, 8, 8, 8, 8, 8, 8, 9, 9, 9, 9, 10, 10, 10, 10, 10, 10, 10, 11, 11, 11, 11, 11, 11, 11, 11,
];

// thread data
static mut saveInstrNum: u16 = 0;

#[inline]
unsafe fn setUpdateVolEnv() {
    write_volatile(addr_of_mut!(updateVolEnv), true);
}

#[inline]
unsafe fn setUpdatePanEnv() {
    write_volatile(addr_of_mut!(updatePanEnv), true);
}

/// The current instrument, if it exists and isn't instrument 0.
#[inline]
unsafe fn curInstr() -> Option<&'static mut Instr> {
    if editor.curInstr == 0 || instr[editor.curInstr as usize].is_null() {
        None
    } else {
        Some(&mut *instr[editor.curInstr as usize])
    }
}

/// Starts `f` on its own thread (tests run it themselves).
unsafe fn spawn(name: &str, f: unsafe fn()) -> bool {
    #[cfg(test)]
    if let Some(hook) = crate::ft2_sample_ed_features::TEST_SPAWN {
        hook(f);
        return true;
    }
    std::thread::Builder::new().name(name.into()).spawn(move || unsafe { f() }).is_ok()
}

unsafe fn message(text: &CStr) {
    okBox(0, c"System message".as_ptr(), text.as_ptr(), None);
}

unsafe fn messageThreadSafe(text: &CStr) {
    okBoxThreadSafe(0, c"System message".as_ptr(), text.as_ptr(), None);
}

/// C's CLAMP() (the high limit wins).
#[inline]
fn clamp<T: PartialOrd>(x: T, low: T, high: T) -> T {
    if x > high {
        high
    } else if x < low {
        low
    } else {
        x
    }
}

#[no_mangle]
pub unsafe extern "C" fn sanitizeInstrument(ins: *mut Instr) {
    if ins.is_null() {
        return;
    }
    let ins = &mut *ins;

    ins.midiProgram = clamp(ins.midiProgram, 0, 127);
    ins.midiBend = clamp(ins.midiBend, 0, 36);

    if ins.midiChannel > 15 {
        ins.midiChannel = 15;
    }
    if ins.autoVibDepth > 0x0F {
        ins.autoVibDepth = 0x0F;
    }
    if ins.autoVibRate > 0x3F {
        ins.autoVibRate = 0x3F;
    }
    if ins.autoVibType > 3 {
        ins.autoVibType = 0;
    }

    for n in ins.note2SampleLUT.iter_mut() {
        if *n as usize >= MAX_SMP_PER_INST {
            *n = (MAX_SMP_PER_INST - 1) as u8;
        }
    }

    ins.volEnvLength = ins.volEnvLength.min(12);
    ins.volEnvLoopStart = ins.volEnvLoopStart.min(11);
    ins.volEnvLoopEnd = ins.volEnvLoopEnd.min(11);
    ins.volEnvSustain = ins.volEnvSustain.min(11);
    ins.panEnvLength = ins.panEnvLength.min(12);
    ins.panEnvLoopStart = ins.panEnvLoopStart.min(11);
    ins.panEnvLoopEnd = ins.panEnvLoopEnd.min(11);
    ins.panEnvSustain = ins.panEnvSustain.min(11);

    for i in 0..12 {
        if ins.volEnvPoints[i][0] as u16 > 32767 {
            ins.volEnvPoints[i][0] = 32767;
        }
        if ins.panEnvPoints[i][0] as u16 > 32767 {
            ins.panEnvPoints[i][0] = 32767;
        }
        if ins.volEnvPoints[i][1] as u16 > 64 {
            ins.volEnvPoints[i][1] = 64;
        }
        if ins.panEnvPoints[i][1] as u16 > 63 {
            ins.panEnvPoints[i][1] = 63;
        }
    }
}

/// The instrument to show: the current one, else the empty placeholder.
unsafe fn getCurDispInstr() -> &'static mut Instr {
    if instr[editor.curInstr as usize].is_null() {
        &mut *instr[131]
    } else {
        &mut *instr[editor.curInstr as usize]
    }
}

/* -------------------------- copy/exchange ------------------------------ */

unsafe fn copyInstrThread() {
    let dstIns = editor.curInstr as i16;
    let srcIns = editor.srcInstr as i16;

    pauseAudio();
    freeInstr(dstIns as i32);

    let mut error = false;
    if !instr[srcIns as usize].is_null() {
        error = true;
        if allocateInstr(dstIns) {
            let dst = instr[dstIns as usize];
            let src = instr[srcIns as usize];
            *dst = *src;

            // clear all copied sample structs (set up in cloneSample() later)
            for s in (*dst).smp.iter_mut() {
                *s = std::mem::zeroed();
            }

            // clone all the samples
            let mut i = 0;
            while i < MAX_SMP_PER_INST {
                if !cloneSample(&mut (*src).smp[i], &mut (*dst).smp[i]) {
                    break;
                }
                i += 1;
            }

            if i == MAX_SMP_PER_INST {
                error = false; // did we manage to successfully copy the samples? yes
            }
        }
    }

    resumeAudio();

    if error {
        messageThreadSafe(c"Not enough memory!");
    }

    // do not change instrument names!

    if !error {
        write_volatile(addr_of_mut!(editor.updateCurInstr), true);
        setSongModifiedFlag();
    }

    setMouseBusy(false);
}

/// dstInstr = srcInstr
#[no_mangle]
pub unsafe extern "C" fn copyInstr() {
    if editor.curInstr == 0 || editor.srcInstr == editor.curInstr {
        return;
    }

    mouseAnimOn();
    if !spawn("instrument copy thread", copyInstrThread) {
        message(c"Couldn't create thread!");
    }
}

/// dstInstr <-> srcInstr
#[no_mangle]
pub unsafe extern "C" fn xchgInstr() {
    if editor.curInstr == 0 || editor.srcInstr == editor.curInstr {
        return;
    }

    lockMixerCallback();

    // swap instruments (we do not swap instrument names, like FT2)
    instr.swap(editor.curInstr as usize, editor.srcInstr as usize);

    unlockMixerCallback();

    updateNewInstrument();
    setSongModifiedFlag();
}

/* --------------------------------- MIDI -------------------------------- */

unsafe fn drawMIDICh() {
    let val = getCurDispInstr().midiChannel as usize + 1;
    textOutFixed(156, 132, PAL_FORGRND, PAL_DESKTOP, dec2StrTab[val].0);
}

unsafe fn drawMIDIPrg() {
    textOutFixed(149, 146, PAL_FORGRND, PAL_DESKTOP, dec3StrTab[getCurDispInstr().midiProgram as u16 as usize].0);
}

unsafe fn drawMIDIBend() {
    textOutFixed(156, 160, PAL_FORGRND, PAL_DESKTOP, dec2StrTab[getCurDispInstr().midiBend as u16 as usize].0);
}

/// The settings' arrow buttons: scroll the bar (only for an instrument).
unsafe fn scrollIfInstr(id: u16, right: bool) {
    if curInstr().is_some() {
        if right {
            scrollBarScrollRight(id, 1);
        } else {
            scrollBarScrollLeft(id, 1);
        }
    }
}

macro_rules! arrow_fns {
    ($($name:ident: $id:expr, $right:expr;)*) => {
        $(
            #[no_mangle]
            pub unsafe extern "C" fn $name() {
                scrollIfInstr($id, $right);
            }
        )*
    };
}

arrow_fns! {
    midiChDown: SB_INST_EXT_MIDI_CH, false;
    midiChUp: SB_INST_EXT_MIDI_CH, true;
    midiPrgDown: SB_INST_EXT_MIDI_PRG, false;
    midiPrgUp: SB_INST_EXT_MIDI_PRG, true;
    midiBendDown: SB_INST_EXT_MIDI_BEND, false;
    midiBendUp: SB_INST_EXT_MIDI_BEND, true;
    volDown: SB_INST_VOL, false;
    volUp: SB_INST_VOL, true;
    panDown: SB_INST_PAN, false;
    panUp: SB_INST_PAN, true;
    ftuneDown: SB_INST_FTUNE, false;
    ftuneUp: SB_INST_FTUNE, true;
    fadeoutDown: SB_INST_FADEOUT, false;
    fadeoutUp: SB_INST_FADEOUT, true;
    vibSpeedDown: SB_INST_VIBSPEED, false;
    vibSpeedUp: SB_INST_VIBSPEED, true;
    vibDepthDown: SB_INST_VIBDEPTH, false;
    vibDepthUp: SB_INST_VIBDEPTH, true;
    vibSweepDown: SB_INST_VIBSWEEP, false;
    vibSweepUp: SB_INST_VIBSWEEP, true;
}

#[no_mangle]
pub unsafe extern "C" fn sbMidiChPos(pos: u32) {
    let Some(ins) = curInstr() else {
        setScrollBarPos(SB_INST_EXT_MIDI_CH, 0, DONT_TRIGGER_CALLBACK);
        return;
    };

    if ins.midiChannel != pos as u8 {
        ins.midiChannel = pos as u8;
        drawMIDICh();
        setSongModifiedFlag();
    }
}

#[no_mangle]
pub unsafe extern "C" fn sbMidiPrgPos(pos: u32) {
    let Some(ins) = curInstr() else {
        setScrollBarPos(SB_INST_EXT_MIDI_PRG, 0, DONT_TRIGGER_CALLBACK);
        return;
    };

    if ins.midiProgram != pos as i16 {
        ins.midiProgram = pos as i16;
        drawMIDIPrg();
        setSongModifiedFlag();
    }
}

#[no_mangle]
pub unsafe extern "C" fn sbMidiBendPos(pos: u32) {
    let Some(ins) = curInstr() else {
        setScrollBarPos(SB_INST_EXT_MIDI_BEND, 0, DONT_TRIGGER_CALLBACK);
        return;
    };

    if ins.midiBend != pos as i16 {
        ins.midiBend = pos as i16;
        drawMIDIBend();
        setSongModifiedFlag();
    }
}

/* ------------------------------ updates -------------------------------- */

#[no_mangle]
pub unsafe extern "C" fn updateNewSample() {
    if ui.instrSwitcherShown {
        updateInstrumentSwitcher();
    }

    updateSampleEditorSample();

    if ui.sampleEditorShown {
        updateSampleEditor();
    }

    if ui.instEditorShown || ui.instEditorExtShown {
        updateInstEditor();
    }
}

#[no_mangle]
pub unsafe extern "C" fn updateNewInstrument() {
    updateTextBoxPointers();

    if ui.instrSwitcherShown {
        updateInstrumentSwitcher();
    }

    editor.currVolEnvPoint = 0;
    editor.currPanEnvPoint = 0;

    updateSampleEditorSample();

    if ui.sampleEditorShown {
        updateSampleEditor();
    }

    if ui.instEditorShown || ui.instEditorExtShown {
        updateInstEditor();
    }

    if ui.advEditShown {
        updateAdvEdit();
    }
}

/* ------------------------------- drawing ------------------------------- */

unsafe fn dec2(x: u16, y: u16, val: u8) {
    textOutFixed(x, y, PAL_FORGRND, PAL_DESKTOP, dec2StrTab[val as usize].0);
}

unsafe fn drawVolEnvSus() {
    dec2(382, 206, getCurDispInstr().volEnvSustain);
}

unsafe fn drawVolEnvRepS() {
    dec2(382, 233, getCurDispInstr().volEnvLoopStart);
}

unsafe fn drawVolEnvRepE() {
    dec2(382, 247, getCurDispInstr().volEnvLoopEnd);
}

unsafe fn drawPanEnvSus() {
    dec2(382, 293, getCurDispInstr().panEnvSustain);
}

unsafe fn drawPanEnvRepS() {
    dec2(382, 320, getCurDispInstr().panEnvLoopStart);
}

unsafe fn drawPanEnvRepE() {
    dec2(382, 334, getCurDispInstr().panEnvLoopEnd);
}

/// The current sample (instrument 0's first if the instrument is missing).
unsafe fn curDispSample() -> &'static Sample {
    if instr[editor.curInstr as usize].is_null() {
        &(*instr[0]).smp[0]
    } else {
        &(*instr[editor.curInstr as usize]).smp[editor.curSmp as usize]
    }
}

unsafe fn drawVolume() {
    hexOutBg(505, 177, PAL_FORGRND, PAL_DESKTOP, curDispSample().volume as u32, 2);
}

unsafe fn drawPanning() {
    hexOutBg(505, 191, PAL_FORGRND, PAL_DESKTOP, curDispSample().panning as u32, 2);
}

#[no_mangle]
pub unsafe extern "C" fn drawSampleC4Hz() {
    fillRect(472, 299, 56, 8, PAL_DESKTOP);

    let mut C4Hz = 0;
    if editor.curInstr != 0 {
        let ins = instr[editor.curInstr as usize];
        if !ins.is_null() {
            C4Hz = getSampleC4Hz(&mut (*ins).smp[editor.curSmp as usize]).min(999999);
        }
    }

    let text = format!("{C4Hz}Hz\0");
    textOut(472, 299, PAL_FORGRND, text.as_ptr() as *const c_char);
}

unsafe fn drawFineTune() {
    let s = curDispSample();

    fillRect(491, 205, 27, 8, PAL_DESKTOP);

    let ftune = s.finetune as i16;
    if ftune == 0 {
        charOut(512, 205, PAL_FORGRND, b'0' as c_char);
        return;
    }

    let sign = if ftune < 0 { b'-' } else { b'+' } as c_char;
    let ftune = ftune.abs();
    let digit = |d: i16| (b'0' as i16 + d) as c_char;

    if ftune >= 100 {
        charOut(491, 205, PAL_FORGRND, sign);
        charOut(498, 205, PAL_FORGRND, digit((ftune / 100) % 10));
        charOut(498 + 7, 205, PAL_FORGRND, digit((ftune / 10) % 10));
        charOut(498 + 14, 205, PAL_FORGRND, digit(ftune % 10));
    } else if ftune >= 10 {
        charOut(498, 205, PAL_FORGRND, sign);
        charOut(505, 205, PAL_FORGRND, digit((ftune / 10) % 10));
        charOut(505 + 7, 205, PAL_FORGRND, digit(ftune % 10));
    } else {
        charOut(505, 205, PAL_FORGRND, sign);
        charOut(512, 205, PAL_FORGRND, digit(ftune % 10));
    }
}

unsafe fn drawFadeout() {
    hexOutBg(498, 222, PAL_FORGRND, PAL_DESKTOP, getCurDispInstr().fadeout as u32, 3);
}

unsafe fn drawVibSpeed() {
    hexOutBg(505, 236, PAL_FORGRND, PAL_DESKTOP, getCurDispInstr().autoVibRate as u32, 2);
}

unsafe fn drawVibDepth() {
    hexOutBg(512, 250, PAL_FORGRND, PAL_DESKTOP, getCurDispInstr().autoVibDepth as u32, 1);
}

unsafe fn drawVibSweep() {
    hexOutBg(505, 264, PAL_FORGRND, PAL_DESKTOP, getCurDispInstr().autoVibSweep as u32, 2);
}

unsafe fn drawRelativeNote() {
    if instr[editor.curInstr as usize].is_null() {
        fillRect(600, 299, 8 * 3, 8, PAL_BCKGRND);
        return;
    }

    let note2: i8 = if editor.curInstr == 0 {
        48
    } else {
        48i8.wrapping_add((*instr[editor.curInstr as usize]).smp[editor.curSmp as usize].relativeNote)
    };

    // (the relative note is -48..71; the C indexed with a negative note below that)
    let note = (note2 as i32).rem_euclid(12) as usize;
    let (c1, c2) = if config.ptnAcc == 0 {
        (sharpNote1Char[note], sharpNote2Char[note])
    } else {
        (flatNote1Char[note], flatNote2Char[note])
    };

    let octaChar = (b'0' as i32 + (note2 as i32 / 12)) as u8 as c_char;

    charOutBg(600, 299, PAL_FORGRND, PAL_BCKGRND, c1 as c_char);
    charOutBg(608, 299, PAL_FORGRND, PAL_BCKGRND, c2 as c_char);
    charOutBg(616, 299, PAL_FORGRND, PAL_BCKGRND, octaChar);
}

/* ------------------------------- presets ------------------------------- */

unsafe fn setStdVolEnvelope(ins: &mut Instr, num: usize) {
    if editor.curInstr == 0 {
        return;
    }

    pauseMusic();

    ins.fadeout = config.stdFadeout[num];
    ins.volEnvSustain = config.stdVolEnvSustain[num] as u8;
    ins.volEnvLoopStart = config.stdVolEnvLoopStart[num] as u8;
    ins.volEnvLoopEnd = config.stdVolEnvLoopEnd[num] as u8;
    ins.volEnvLength = config.stdVolEnvLength[num] as u8;
    ins.volEnvFlags = config.stdVolEnvFlags[num] as u8;
    ins.autoVibRate = config.stdVibRate[num] as u8;
    ins.autoVibDepth = config.stdVibDepth[num] as u8;
    ins.autoVibSweep = config.stdVibSweep[num] as u8;
    ins.autoVibType = config.stdVibType[num] as u8;

    ins.volEnvPoints = config.stdEnvPoints[num][0];

    resumeMusic();
}

unsafe fn setStdPanEnvelope(ins: &mut Instr, num: usize) {
    if editor.curInstr == 0 {
        return;
    }

    pauseMusic();

    ins.panEnvLength = config.stdPanEnvLength[num] as u8;
    ins.panEnvSustain = config.stdPanEnvSustain[num] as u8;
    ins.panEnvLoopStart = config.stdPanEnvLoopStart[num] as u8;
    ins.panEnvLoopEnd = config.stdPanEnvLoopEnd[num] as u8;
    ins.panEnvFlags = config.stdPanEnvFlags[num] as u8;

    ins.panEnvPoints = config.stdEnvPoints[num][1];

    resumeMusic();
}

/// Right click: store the volume envelope as preset `num`; left click: use it.
unsafe fn setOrStoreVolEnvPreset(num: usize) {
    let Some(ins) = curInstr() else { return };

    if mouse.rightButtonReleased {
        // store preset
        config.stdFadeout[num] = ins.fadeout;
        config.stdVolEnvSustain[num] = ins.volEnvSustain as _;
        config.stdVolEnvLoopStart[num] = ins.volEnvLoopStart as _;
        config.stdVolEnvLoopEnd[num] = ins.volEnvLoopEnd as _;
        config.stdVolEnvLength[num] = ins.volEnvLength as _;
        config.stdVolEnvFlags[num] = ins.volEnvFlags as _;
        config.stdVibRate[num] = ins.autoVibRate as _;
        config.stdVibDepth[num] = ins.autoVibDepth as _;
        config.stdVibSweep[num] = ins.autoVibSweep as _;
        config.stdVibType[num] = ins.autoVibType as _;

        config.stdEnvPoints[num][0] = ins.volEnvPoints;
    } else if mouse.leftButtonReleased {
        // read preset
        setStdVolEnvelope(ins, num);
        editor.currVolEnvPoint = 0;
        updateInstEditor();
        setSongModifiedFlag();
    }
}

/// Right click: store the panning envelope as preset `num`; left click: use it.
unsafe fn setOrStorePanEnvPreset(num: usize) {
    let Some(ins) = curInstr() else { return };

    if mouse.rightButtonReleased {
        // store preset
        config.stdFadeout[num] = ins.fadeout;
        config.stdPanEnvSustain[num] = ins.panEnvSustain as _;
        config.stdPanEnvLoopStart[num] = ins.panEnvLoopStart as _;
        config.stdPanEnvLoopEnd[num] = ins.panEnvLoopEnd as _;
        config.stdPanEnvLength[num] = ins.panEnvLength as _;
        config.stdPanEnvFlags[num] = ins.panEnvFlags as _;
        config.stdVibRate[num] = ins.autoVibRate as _;
        config.stdVibDepth[num] = ins.autoVibDepth as _;
        config.stdVibSweep[num] = ins.autoVibSweep as _;
        config.stdVibType[num] = ins.autoVibType as _;

        config.stdEnvPoints[num][1] = ins.panEnvPoints;
    } else if mouse.leftButtonReleased {
        // read preset
        setStdPanEnvelope(ins, num);
        editor.currPanEnvPoint = 0;
        updateInstEditor();
        setSongModifiedFlag();
    }
}

macro_rules! preset_fns {
    ($($name:ident: $f:ident, $num:expr;)*) => {
        $(
            #[no_mangle]
            pub unsafe extern "C" fn $name() {
                if curInstr().is_some() {
                    $f($num);
                }
            }
        )*
    };
}

preset_fns! {
    volPreDef1: setOrStoreVolEnvPreset, 0;
    volPreDef2: setOrStoreVolEnvPreset, 1;
    volPreDef3: setOrStoreVolEnvPreset, 2;
    volPreDef4: setOrStoreVolEnvPreset, 3;
    volPreDef5: setOrStoreVolEnvPreset, 4;
    volPreDef6: setOrStoreVolEnvPreset, 5;
    panPreDef1: setOrStorePanEnvPreset, 0;
    panPreDef2: setOrStorePanEnvPreset, 1;
    panPreDef3: setOrStorePanEnvPreset, 2;
    panPreDef4: setOrStorePanEnvPreset, 3;
    panPreDef5: setOrStorePanEnvPreset, 4;
    panPreDef6: setOrStorePanEnvPreset, 5;
}

/* --------------------------- relative note ----------------------------- */

/// Changes the current sample's relative note with `f` (-48..71).
unsafe fn changeRelativeNote(f: impl FnOnce(&mut Sample) -> bool) {
    let Some(ins) = curInstr() else { return };

    if f(&mut ins.smp[editor.curSmp as usize]) {
        drawRelativeNote();
        drawSampleC4Hz();
        setSongModifiedFlag();
    }
}

#[no_mangle]
pub unsafe extern "C" fn relativeNoteOctUp() {
    changeRelativeNote(|s| {
        s.relativeNote = if s.relativeNote <= 71 - 12 { s.relativeNote + 12 } else { 71 };
        true
    });
}

#[no_mangle]
pub unsafe extern "C" fn relativeNoteOctDown() {
    changeRelativeNote(|s| {
        s.relativeNote = if s.relativeNote >= -48 + 12 { s.relativeNote - 12 } else { -48 };
        true
    });
}

#[no_mangle]
pub unsafe extern "C" fn relativeNoteUp() {
    changeRelativeNote(|s| {
        let ok = s.relativeNote < 71;
        if ok {
            s.relativeNote += 1;
        }
        ok
    });
}

#[no_mangle]
pub unsafe extern "C" fn relativeNoteDown() {
    changeRelativeNote(|s| {
        let ok = s.relativeNote > -48;
        if ok {
            s.relativeNote -= 1;
        }
        ok
    });
}

/* ------------------------------ envelopes ------------------------------ */

/// One envelope of an instrument, for the code shared by both.
struct Env<'a> {
    points: &'a mut [[i16; 2]; 12],
    length: &'a mut u8,
    sustain: &'a mut u8,
    loopStart: &'a mut u8,
    loopEnd: &'a mut u8,
    /// the point after points[11] (C read past the array: for the volume
    /// envelope the panning envelope's first point, for the panning
    /// envelope midiProgram/midiBend)
    pastEnd: [i16; 2],
}

unsafe fn volEnv(ins: &mut Instr) -> Env<'_> {
    let pastEnd = ins.panEnvPoints[0];
    Env {
        points: &mut ins.volEnvPoints,
        length: &mut ins.volEnvLength,
        sustain: &mut ins.volEnvSustain,
        loopStart: &mut ins.volEnvLoopStart,
        loopEnd: &mut ins.volEnvLoopEnd,
        pastEnd,
    }
}

unsafe fn panEnv(ins: &mut Instr) -> Env<'_> {
    let pastEnd = [ins.midiProgram, ins.midiBend];
    Env {
        points: &mut ins.panEnvPoints,
        length: &mut ins.panEnvLength,
        sustain: &mut ins.panEnvSustain,
        loopStart: &mut ins.panEnvLoopStart,
        loopEnd: &mut ins.panEnvLoopEnd,
        pastEnd,
    }
}

/// Adds a point after the selected one (`draw`: sustain, loop start, loop
/// end redraws). Returns whether it did.
unsafe fn envAdd(e: Env, curPoint: u8, draw: [unsafe fn(); 3]) -> bool {
    let ant = *e.length as i16;
    if ant >= 12 {
        return false;
    }

    let mut i = curPoint as i16;
    if i < 0 || i >= ant {
        i = (ant - 1).max(0);
    }
    let iu = i as usize;

    if i < ant - 1 && e.points[iu + 1][0] as i32 - e.points[iu][0] as i32 > -1 && (e.points[iu + 1][0] as i32 - e.points[iu][0] as i32) < 2 {
        return false;
    }
    if i < ant - 1 && (e.points[iu + 1][0] as i32 - e.points[iu][0] as i32) < 2 {
        return false;
    }

    if e.points[iu][0] >= 323 {
        return false;
    }

    let mut j = ant;
    while j > i {
        e.points[j as usize] = e.points[j as usize - 1];
        j -= 1;
    }

    if *e.sustain as i16 > i {
        *e.sustain += 1;
        draw[0]();
    }
    if *e.loopStart as i16 > i {
        *e.loopStart += 1;
        draw[1]();
    }
    if *e.loopEnd as i16 > i {
        *e.loopEnd += 1;
        draw[2]();
    }

    if i < ant - 1 {
        e.points[iu + 1][0] = ((e.points[iu][0] as i32 + e.points[iu + 2][0] as i32) / 2) as i16;
        e.points[iu + 1][1] = ((e.points[iu][1] as i32 + e.points[iu + 2][1] as i32) / 2) as i16;
    } else {
        e.points[iu + 1][0] = e.points[iu][0].wrapping_add(10);
        e.points[iu + 1][1] = e.points[iu][1];
    }

    if e.points[iu + 1][0] > 324 {
        e.points[iu + 1][0] = 324;
    }

    *e.length += 1;
    true
}

/// Deletes the selected point; returns the new selected point.
unsafe fn envDel(e: Env, curPoint: u8, draw: [unsafe fn(); 3]) -> Option<u8> {
    if *e.length <= 2 {
        return None;
    }

    let i = curPoint as i16;
    if i < 0 || i >= *e.length as i16 {
        return None;
    }

    for j in i as usize..*e.length as usize {
        e.points[j] = if j + 1 < 12 { e.points[j + 1] } else { e.pastEnd };
    }

    let mut drawSust = false;
    let mut drawRepS = false;
    let mut drawRepE = false;

    if *e.sustain as i16 > i {
        *e.sustain -= 1;
        drawSust = true;
    }
    if *e.loopStart as i16 > i {
        *e.loopStart -= 1;
        drawRepS = true;
    }
    if *e.loopEnd as i16 > i {
        *e.loopEnd -= 1;
        drawRepE = true;
    }

    e.points[0][0] = 0;
    *e.length -= 1;

    if *e.sustain >= *e.length {
        *e.sustain = *e.length - 1;
        drawSust = true;
    }
    if *e.loopStart >= *e.length {
        *e.loopStart = *e.length - 1;
        drawRepS = true;
    }
    if *e.loopEnd >= *e.length {
        *e.loopEnd = *e.length - 1;
        drawRepE = true;
    }

    if drawSust {
        draw[0]();
    }
    if drawRepS {
        draw[1]();
    }
    if drawRepE {
        draw[2]();
    }

    Some(if *e.length == 0 {
        0
    } else if curPoint >= *e.length {
        *e.length - 1
    } else {
        curPoint
    })
}

const VOL_DRAW: [unsafe fn(); 3] = [drawVolEnvSus, drawVolEnvRepS, drawVolEnvRepE];
const PAN_DRAW: [unsafe fn(); 3] = [drawPanEnvSus, drawPanEnvRepS, drawPanEnvRepE];

#[no_mangle]
pub unsafe extern "C" fn volEnvAdd() {
    let Some(ins) = curInstr() else { return };
    if envAdd(volEnv(ins), editor.currVolEnvPoint, VOL_DRAW) {
        setUpdateVolEnv();
        setSongModifiedFlag();
    }
}

#[no_mangle]
pub unsafe extern "C" fn volEnvDel() {
    let Some(ins) = curInstr() else { return };
    if let Some(p) = envDel(volEnv(ins), editor.currVolEnvPoint, VOL_DRAW) {
        editor.currVolEnvPoint = p;
        setUpdateVolEnv();
        setSongModifiedFlag();
    }
}

#[no_mangle]
pub unsafe extern "C" fn panEnvAdd() {
    let Some(ins) = curInstr() else { return };
    if envAdd(panEnv(ins), editor.currPanEnvPoint, PAN_DRAW) {
        setUpdatePanEnv();
        setSongModifiedFlag();
    }
}

#[no_mangle]
pub unsafe extern "C" fn panEnvDel() {
    let Some(ins) = curInstr() else { return };
    if let Some(p) = envDel(panEnv(ins), editor.currPanEnvPoint, PAN_DRAW) {
        editor.currPanEnvPoint = p;
        setUpdatePanEnv();
        setSongModifiedFlag();
    }
}

/// The sustain/loop point buttons: `change` returns whether it changed it.
unsafe fn envButton(vol: bool, change: impl FnOnce(&mut Instr) -> bool, draw: unsafe fn()) {
    let Some(ins) = curInstr() else { return };

    if change(ins) {
        draw();
        if vol {
            setUpdateVolEnv();
        } else {
            setUpdatePanEnv();
        }
        setSongModifiedFlag();
    }
}

#[no_mangle]
pub unsafe extern "C" fn volEnvSusUp() {
    envButton(true, |i| (i.volEnvSustain as i32) < i.volEnvLength as i32 - 1 && { i.volEnvSustain += 1; true }, drawVolEnvSus);
}

#[no_mangle]
pub unsafe extern "C" fn volEnvSusDown() {
    envButton(true, |i| i.volEnvSustain > 0 && { i.volEnvSustain -= 1; true }, drawVolEnvSus);
}

#[no_mangle]
pub unsafe extern "C" fn volEnvRepSUp() {
    envButton(true, |i| i.volEnvLoopStart < i.volEnvLoopEnd && { i.volEnvLoopStart += 1; true }, drawVolEnvRepS);
}

#[no_mangle]
pub unsafe extern "C" fn volEnvRepSDown() {
    envButton(true, |i| i.volEnvLoopStart > 0 && { i.volEnvLoopStart -= 1; true }, drawVolEnvRepS);
}

#[no_mangle]
pub unsafe extern "C" fn volEnvRepEUp() {
    envButton(true, |i| (i.volEnvLoopEnd as i32) < i.volEnvLength as i32 - 1 && { i.volEnvLoopEnd += 1; true }, drawVolEnvRepE);
}

#[no_mangle]
pub unsafe extern "C" fn volEnvRepEDown() {
    envButton(true, |i| i.volEnvLoopEnd > i.volEnvLoopStart && { i.volEnvLoopEnd -= 1; true }, drawVolEnvRepE);
}

#[no_mangle]
pub unsafe extern "C" fn panEnvSusUp() {
    envButton(false, |i| (i.panEnvSustain as i32) < i.panEnvLength as i32 - 1 && { i.panEnvSustain += 1; true }, drawPanEnvSus);
}

#[no_mangle]
pub unsafe extern "C" fn panEnvSusDown() {
    envButton(false, |i| i.panEnvSustain > 0 && { i.panEnvSustain -= 1; true }, drawPanEnvSus);
}

#[no_mangle]
pub unsafe extern "C" fn panEnvRepSUp() {
    envButton(false, |i| i.panEnvLoopStart < i.panEnvLoopEnd && { i.panEnvLoopStart += 1; true }, drawPanEnvRepS);
}

#[no_mangle]
pub unsafe extern "C" fn panEnvRepSDown() {
    envButton(false, |i| i.panEnvLoopStart > 0 && { i.panEnvLoopStart -= 1; true }, drawPanEnvRepS);
}

#[no_mangle]
pub unsafe extern "C" fn panEnvRepEUp() {
    envButton(false, |i| (i.panEnvLoopEnd as i32) < i.panEnvLength as i32 - 1 && { i.panEnvLoopEnd += 1; true }, drawPanEnvRepE);
}

#[no_mangle]
pub unsafe extern "C" fn panEnvRepEDown() {
    envButton(false, |i| i.panEnvLoopEnd > i.panEnvLoopStart && { i.panEnvLoopEnd -= 1; true }, drawPanEnvRepE);
}

/* --------------------------- settings bars ----------------------------- */

#[no_mangle]
pub unsafe extern "C" fn setVolumeScroll(pos: u32) {
    let Some(ins) = curInstr() else {
        let p = if editor.curInstr == 0 && editor.curSmp != 0 { 0x40 } else { 0x00 };
        setScrollBarPos(SB_INST_VOL, p, DONT_TRIGGER_CALLBACK);
        return;
    };

    let s = &mut ins.smp[editor.curSmp as usize];
    if s.volume != pos as u8 {
        s.volume = pos as u8;
        drawVolume();
        setSongModifiedFlag();
    }
}

#[no_mangle]
pub unsafe extern "C" fn setPanningScroll(pos: u32) {
    let Some(ins) = curInstr() else {
        setScrollBarPos(SB_INST_PAN, 0x80, DONT_TRIGGER_CALLBACK);
        return;
    };

    let s = &mut ins.smp[editor.curSmp as usize];
    if s.panning != pos as u8 {
        s.panning = pos as u8;
        drawPanning();
        setSongModifiedFlag();
    }
}

#[no_mangle]
pub unsafe extern "C" fn setFinetuneScroll(pos: u32) {
    let Some(ins) = curInstr() else {
        setScrollBarPos(SB_INST_FTUNE, 128, DONT_TRIGGER_CALLBACK); // finetune 0
        return;
    };

    let s = &mut ins.smp[editor.curSmp as usize];
    let ftune = pos.wrapping_sub(128) as i8;
    if s.finetune != ftune {
        s.finetune = ftune;
        drawFineTune();
        drawSampleC4Hz();
        setSongModifiedFlag();
    }
}

#[no_mangle]
pub unsafe extern "C" fn setFadeoutScroll(pos: u32) {
    let ins = instr[editor.curInstr as usize];
    if ins.is_null() {
        setScrollBarPos(SB_INST_FADEOUT, 0x00, DONT_TRIGGER_CALLBACK);
        return;
    }

    if editor.curInstr == 0 {
        setScrollBarPos(SB_INST_FADEOUT, 0x80, DONT_TRIGGER_CALLBACK);
        return;
    }

    if (*ins).fadeout != pos as u16 {
        (*ins).fadeout = pos as u16;
        drawFadeout();
        setSongModifiedFlag();
    }
}

/// The auto-vibrato bars.
unsafe fn setVibScroll(id: u16, pos: u32, field: impl FnOnce(&mut Instr) -> &mut u8, draw: unsafe fn()) {
    let Some(ins) = curInstr() else {
        setScrollBarPos(id, 0, DONT_TRIGGER_CALLBACK);
        return;
    };

    let v = field(ins);
    if *v != pos as u8 {
        *v = pos as u8;
        draw();
        setSongModifiedFlag();
    }
}

#[no_mangle]
pub unsafe extern "C" fn setVibSpeedScroll(pos: u32) {
    setVibScroll(SB_INST_VIBSPEED, pos, |i| &mut i.autoVibRate, drawVibSpeed);
}

#[no_mangle]
pub unsafe extern "C" fn setVibDepthScroll(pos: u32) {
    setVibScroll(SB_INST_VIBDEPTH, pos, |i| &mut i.autoVibDepth, drawVibDepth);
}

#[no_mangle]
pub unsafe extern "C" fn setVibSweepScroll(pos: u32) {
    setVibScroll(SB_INST_VIBSWEEP, pos, |i| &mut i.autoVibSweep, drawVibSweep);
}

/// The auto-vibrato waveform radio buttons.
unsafe fn setVibWave(t: u8, rb: u16) {
    let Some(ins) = curInstr() else { return };

    ins.autoVibType = t;

    uncheckRadioButtonGroup(RB_GROUP_INST_WAVEFORM);
    radioButtons[rb as usize].state = RADIOBUTTON_CHECKED;
    showRadioButtonGroup(RB_GROUP_INST_WAVEFORM);
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn rbVibWaveSine() {
    setVibWave(0, RB_INST_WAVE_SINE);
}

#[no_mangle]
pub unsafe extern "C" fn rbVibWaveSquare() {
    setVibWave(1, RB_INST_WAVE_SQUARE);
}

#[no_mangle]
pub unsafe extern "C" fn rbVibWaveRampDown() {
    setVibWave(2, RB_INST_WAVE_RAMP_DOWN);
}

#[no_mangle]
pub unsafe extern "C" fn rbVibWaveRampUp() {
    setVibWave(3, RB_INST_WAVE_RAMP_UP);
}

/// The envelope check boxes: toggle `bit` of the volume/panning flags.
unsafe fn envFlag(cb: u16, vol: bool, bit: u8) {
    let Some(ins) = curInstr() else {
        checkBoxes[cb as usize].checked = false;
        drawCheckBox(cb);
        return;
    };

    if vol {
        ins.volEnvFlags ^= bit;
        setUpdateVolEnv();
    } else {
        ins.panEnvFlags ^= bit;
        setUpdatePanEnv();
    }

    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn cbVEnv() {
    envFlag(CB_INST_VENV, true, 1);
}

#[no_mangle]
pub unsafe extern "C" fn cbVEnvSus() {
    envFlag(CB_INST_VENV_SUS, true, 2);
}

#[no_mangle]
pub unsafe extern "C" fn cbVEnvLoop() {
    envFlag(CB_INST_VENV_LOOP, true, 4);
}

#[no_mangle]
pub unsafe extern "C" fn cbPEnv() {
    envFlag(CB_INST_PENV, false, 1);
}

#[no_mangle]
pub unsafe extern "C" fn cbPEnvSus() {
    envFlag(CB_INST_PENV_SUS, false, 2);
}

#[no_mangle]
pub unsafe extern "C" fn cbPEnvLoop() {
    envFlag(CB_INST_PENV_LOOP, false, 4);
}

/* -------------------------------- piano -------------------------------- */

unsafe fn pianoNumberOut(xPos: u16, yPos: u16, fgPalette: u8, bgPalette: u8, val: u8) {
    let fg = video.palette[fgPalette as usize];
    let bg = video.palette[bgPalette as usize];
    let mut dst = video.frameBuffer.add((yPos as usize * SCREEN_W) + xPos as usize);
    let mut src = bmp.font8.add(val as usize * FONT8_CHAR_W);

    for _ in 0..FONT8_CHAR_H {
        for x in 0..FONT8_CHAR_W {
            *dst.add(x) = if *src.add(x) != 0 { fg } else { bg };
        }
        dst = dst.add(SCREEN_W);
        src = src.add(FONT8_WIDTH);
    }
}

unsafe fn writePianoNumber(note: u8, key: u8, octave: u8) {
    let number = match curInstr() {
        Some(ins) => ins.note2SampleLUT[note as usize],
        None => 0,
    };

    let x = keyDigitXPos[key as usize] as u16 + (octave as u16 * 77);

    if keyIsBlackTab[key as usize] {
        pianoNumberOut(x, 361, PAL_FORGRND, PAL_BCKGRND, number);
    } else {
        pianoNumberOut(x, 385, PAL_BCKGRND, PAL_FORGRND, number);
    }
}

unsafe fn drawBlackPianoKey(key: u8, octave: u8, keyDown: bool) {
    let x = keyXPos[key as usize] as u16 + (octave as u16 * 77);
    blit(x, 351, bmp.blackPianoKeys.add(keyDown as usize * (7 * 27)), 7, 27);
}

unsafe fn drawWhitePianoKey(key: u8, octave: u8, keyDown: bool) {
    let x = keyXPos[key as usize] as u16 + (octave as u16 * 77);
    blit(x, 351, bmp.whitePianoKeys.add((keyDown as usize * (11 * 46 * 3)) + whiteKeysBmpOrder[key as usize] as usize), 11, 46);
}

unsafe fn drawPianoKey(i: usize, keyDown: bool) {
    let key = noteTab1[i];
    let octave = noteTab2[i];

    if keyIsBlackTab[key as usize] {
        drawBlackPianoKey(key, octave, keyDown);
    } else {
        drawWhitePianoKey(key, octave, keyDown);
    }
}

#[no_mangle]
pub unsafe extern "C" fn redrawPiano() {
    pianoKeyStatus = [false; 96];
    for i in 0..96 {
        drawPianoKey(i, false);
        writePianoNumber(i as u8, noteTab1[i], noteTab2[i]);
    }
}

#[no_mangle]
pub unsafe extern "C" fn testPianoKeysMouseDown(mouseButtonDown: bool) -> bool {
    if !ui.instEditorShown {
        return false; // area not clicked
    }

    let Some(ins) = curInstr() else {
        return true; // area clicked, but don't do anything
    };

    let mut mx = mouse.x;
    let mut my = mouse.y;

    if !mouseButtonDown {
        if !(351..=396).contains(&my) || !(8..=623).contains(&mx) {
            return false;
        }

        mouse.lastUsedObjectType = OBJECT_PIANO;
    } else {
        my = clamp(my, 351, 396);
        mx = clamp(mx, 8, 623);
    }

    mx -= 8;

    let quotient = mx / 77;
    let remainder = mx % 77;

    let octave = quotient as u8;
    let key = if my < 378 {
        // white keys and black keys (top)
        mx2PianoKey[remainder as usize]
    } else {
        // white keys only (bottom)
        whiteKeyIndex[(remainder / 11) as usize]
    };

    let note = octave.wrapping_mul(12).wrapping_add(key);
    if ins.note2SampleLUT[note as usize] != editor.curSmp {
        ins.note2SampleLUT[note as usize] = editor.curSmp;
        writePianoNumber(note, key, octave);
        setSongModifiedFlag();
    }

    true
}

#[no_mangle]
pub unsafe extern "C" fn drawPiano(chSyncData: *mut ChSyncData) {
    let mut newStatus = [false; 96];

    // find active notes
    if editor.curInstr > 0 {
        let numChannels = song.numChannels.max(0) as usize;
        if !chSyncData.is_null() {
            // song is playing, use replayer channel state
            for c in (*chSyncData).channels.iter().take(numChannels) {
                if c.instrNum == editor.curInstr && c.pianoNoteNum <= 95 {
                    newStatus[c.pianoNoteNum as usize] = true;
                }
            }
        } else {
            // song is not playing (jamming from keyboard/MIDI)
            for c in channel.iter().take(numChannels) {
                if c.instrNum == editor.curInstr && !c.keyOff {
                    let note = getPianoKey(c.finalPeriod as i32, c.finetune, c.relativeNote);
                    if (0..=95).contains(&note) {
                        newStatus[note as usize] = true;
                    }
                }
            }
        }
    }

    // draw keys
    for (i, &keyDown) in newStatus.iter().enumerate() {
        if pianoKeyStatus[i] ^ keyDown {
            drawPianoKey(i, keyDown);
            pianoKeyStatus[i] = keyDown;
        }
    }
}

/* ------------------------------ envelopes ------------------------------ */

#[inline]
fn envY(envNum: i32, y: i16) -> i16 {
    y + if envNum == 0 { 189 } else { 276 }
}

#[inline]
fn sgn(x: i16) -> i16 {
    if x < 0 {
        -1
    } else if x > 0 {
        1
    } else {
        0
    }
}

/// A line in envelope `envNum` (inverting the block colors).
unsafe fn envelopeLine(envNum: i32, x1: i16, y1: i16, x2: i16, y2: i16, pal: u8) {
    let y1 = envY(envNum, clamp(y1, 0, 66));
    let y2 = envY(envNum, clamp(y2, 0, 66));
    let x1 = clamp(x1, 0, 335);
    let x2 = clamp(x2, 0, 335);

    let dx = x2 - x1;
    let ax = (dx.unsigned_abs()) << 1;
    let sx = sgn(dx);
    let dy = y2 - y1;
    let ay = (dy.unsigned_abs()) << 1;
    let sy = sgn(dy);
    let mut x = x1;
    let mut y = y1;

    let pal1 = video.palette[PAL_BLCKMRK as usize];
    let pal2 = video.palette[PAL_BLCKTXT as usize];
    let pixVal = video.palette[pal as usize];
    let pitch = sy as isize * SCREEN_W as isize;

    let mut dst = video.frameBuffer.offset((y as isize * SCREEN_W as isize) + x as isize);
    let plot = |dst: *mut u32| unsafe {
        // invert certain colors
        if *dst != pal2 {
            *dst = if *dst == pal1 { pal2 } else { pixVal };
        }
    };

    // draw line
    if ax > ay {
        let mut d = ay as i16 - (ax >> 1) as i16;
        loop {
            plot(dst);
            if x == x2 {
                break;
            }
            if d >= 0 {
                d = d.wrapping_sub(ax as i16);
                dst = dst.offset(pitch);
            }
            x += sx;
            d = d.wrapping_add(ay as i16);
            dst = dst.offset(sx as isize);
        }
    } else {
        let mut d = ax as i16 - (ay >> 1) as i16;
        loop {
            plot(dst);
            if y == y2 {
                break;
            }
            if d >= 0 {
                d = d.wrapping_sub(ay as i16);
                dst = dst.offset(sx as isize);
            }
            y += sy;
            d = d.wrapping_add(ax as i16);
            dst = dst.offset(pitch);
        }
    }
}

unsafe fn envelopePixel(envNum: i32, x: i16, y: i16, pal: u8) {
    let y = envY(envNum, y);
    *video.frameBuffer.offset((y as isize * SCREEN_W as isize) + x as isize) = video.palette[pal as usize];
}

unsafe fn envelopeDot(envNum: i32, x: i16, y: i16) {
    let y = envY(envNum, y);

    let pixVal = video.palette[PAL_BLCKTXT as usize];
    let mut dst = video.frameBuffer.offset((y as isize * SCREEN_W as isize) + x as isize);
    for _ in 0..3 {
        for i in 0..3 {
            *dst.add(i) = pixVal;
        }
        dst = dst.add(SCREEN_W);
    }
}

unsafe fn envelopeVertLine(envNum: i32, x: i16, y: i16, pal: u8) {
    let y = envY(envNum, y);

    let pixVal1 = video.palette[pal as usize];
    let pixVal2 = video.palette[PAL_BLCKTXT as usize];

    let mut dst = video.frameBuffer.offset((y as isize * SCREEN_W as isize) + x as isize);
    for _ in 0..33 {
        if *dst != pixVal2 {
            *dst = pixVal1;
        }
        dst = dst.add(SCREEN_W * 2);
    }
}

unsafe fn writeEnvelope(envNum: i32) {
    let ins = instr[editor.curInstr as usize];

    // clear envelope area
    if envNum == 0 {
        clearRect(5, 189, 333, 67);
    } else {
        clearRect(5, 276, 333, 67);
    }

    // draw dotted x/y lines
    for i in 0..=32 {
        envelopePixel(envNum, 5, 1 + i * 2, PAL_PATTEXT);
    }
    for i in 0..=8 {
        envelopePixel(envNum, 4, 1 + i * 8, PAL_PATTEXT);
    }
    for i in 0..=162 {
        envelopePixel(envNum, 8 + i * 2, 65, PAL_PATTEXT);
    }
    for i in 0..=6 {
        envelopePixel(envNum, 8 + i * 50, 66, PAL_PATTEXT);
    }

    // draw center line on pan envelope
    if envNum == 1 {
        envelopeLine(envNum, 8, 33, 332, 33, PAL_BLCKMRK);
    }

    if ins.is_null() {
        return;
    }
    let ins = &*ins;

    // collect variables
    let (nd, flags, sus, loopS, loopE, points, selected) = if envNum == 0 {
        (ins.volEnvLength, ins.volEnvFlags, ins.volEnvSustain, ins.volEnvLoopStart, ins.volEnvLoopEnd, &ins.volEnvPoints, editor.currVolEnvPoint)
    } else {
        (ins.panEnvLength, ins.panEnvFlags, ins.panEnvSustain, ins.panEnvLoopStart, ins.panEnvLoopEnd, &ins.panEnvPoints, editor.currPanEnvPoint)
    };
    let sp: i16 = if flags & ENV_SUSTAIN != 0 { sus as i16 } else { -1 };
    let (ls, le): (i16, i16) = if flags & ENV_LOOP != 0 { (loopS as i16, loopE as i16) } else { (-1, -1) };
    let nd = nd.min(12) as i16;

    let mut lx: i16 = 0;
    let mut ly: i16 = 0;

    // draw envelope
    for i in 0..nd {
        let x = clamp(points[i as usize][0], 0, 324);
        let y = clamp(points[i as usize][1], 0, if envNum == 0 { 64 } else { 63 });

        if points[i as usize][0] as u16 <= 324 {
            envelopeDot(envNum, 7 + x, 64 - y);

            // draw "envelope selected" data
            if i == selected as i16 {
                envelopeLine(envNum, 5 + x, 64 - y, 5 + x, 66 - y, PAL_BLCKTXT);
                envelopeLine(envNum, 11 + x, 64 - y, 11 + x, 66 - y, PAL_BLCKTXT);
                envelopePixel(envNum, 5, 65 - y, PAL_BLCKTXT);
                envelopePixel(envNum, 8 + x, 65, PAL_BLCKTXT);
            }

            // draw loop start marker
            if i == ls {
                envelopeLine(envNum, x + 6, 1, x + 10, 1, PAL_PATTEXT);
                envelopeLine(envNum, x + 7, 2, x + 9, 2, PAL_PATTEXT);
                envelopeVertLine(envNum, x + 8, 1, PAL_PATTEXT);
            }

            // draw sustain marker
            if i == sp {
                envelopeVertLine(envNum, x + 8, 1, PAL_BLCKTXT);
            }

            // draw loop end marker
            if i == le {
                envelopeLine(envNum, x + 6, 65, x + 10, 65, PAL_PATTEXT);
                envelopeLine(envNum, x + 7, 64, x + 9, 64, PAL_PATTEXT);
                envelopeVertLine(envNum, x + 8, 1, PAL_PATTEXT);
            }
        }

        // draw envelope line
        if i > 0 && lx < x {
            envelopeLine(envNum, lx + 8, 65 - ly, x + 8, 65 - y, PAL_PATTEXT);
        }

        lx = x;
        ly = y;
    }
}

unsafe fn tinyText(x: i32, y: i32, text: String) {
    let mut t = text.into_bytes();
    t.push(0);
    textOutTinyOutline(x, y, t.as_mut_ptr() as *mut c_char);
}

unsafe fn drawVolEnvCoords(tick: i16, val: i16) {
    tinyText(326, 190, format!("{:03}", clamp(tick, 0, 324)));
    tinyText(330, 198, format!("{:02}", clamp(val, 0, 64)));
}

unsafe fn drawPanEnvCoords(tick: i16, val: i16) {
    tinyText(326, 277, format!("{:03}", clamp(tick, 0, 324)));

    let mut val = clamp(val.wrapping_sub(32), -32, 31);
    let negative = val < 0;
    if negative {
        val = -val;

        // draw minus sign (with outline)
        hLine(326, 287, 3, PAL_BCKGRND);
        hLine(326, 289, 3, PAL_BCKGRND);
        *video.frameBuffer.add((288 * SCREEN_W) + 325) = video.palette[PAL_BCKGRND as usize];
        *video.frameBuffer.add((288 * SCREEN_W) + 329) = video.palette[PAL_BCKGRND as usize];

        hLine(326, 288, 3, PAL_FORGRND);
    }

    tinyText(330, 285, format!("{val:02}"));
}

#[no_mangle]
pub unsafe extern "C" fn handleInstEditorRedrawing() {
    let ins = instr[editor.curInstr as usize];

    if read_volatile(addr_of!(updateVolEnv)) {
        write_volatile(addr_of_mut!(updateVolEnv), false);
        writeEnvelope(0);

        let (mut tick, mut val) = (0, 0);
        if !ins.is_null() && (*ins).volEnvLength > 0 {
            let p = (*ins).volEnvPoints[editor.currVolEnvPoint as usize];
            (tick, val) = (p[0], p[1]);
        }

        drawVolEnvCoords(tick, val);
    }

    if read_volatile(addr_of!(updatePanEnv)) {
        write_volatile(addr_of_mut!(updatePanEnv), false);
        writeEnvelope(1);

        let (mut tick, mut val) = (0, 32);
        if !ins.is_null() && (*ins).panEnvLength > 0 {
            let p = (*ins).panEnvPoints[editor.currPanEnvPoint as usize];
            (tick, val) = (p[0], p[1]);
        }

        drawPanEnvCoords(tick, val);
    }
}

/* ----------------------------- the screens ----------------------------- */

const INST_SCROLLBARS: [u16; 7] =
    [SB_INST_VOL, SB_INST_PAN, SB_INST_FTUNE, SB_INST_FADEOUT, SB_INST_VIBSPEED, SB_INST_VIBDEPTH, SB_INST_VIBSWEEP];

#[no_mangle]
pub unsafe extern "C" fn hideInstEditor() {
    ui.instEditorShown = false;

    for id in INST_SCROLLBARS {
        hideScrollBar(id);
    }

    for id in PB_INST_VDEF1..=PB_INST_HALFTONE_DOWN {
        hidePushButton(id);
    }

    for id in CB_INST_VENV..=CB_INST_PENV_LOOP {
        hideCheckBox(id);
    }

    hideRadioButtonGroup(RB_GROUP_INST_WAVEFORM);
}

#[no_mangle]
pub unsafe extern "C" fn exitInstEditor() {
    hideInstEditor();
    showPatternEditor();
}

#[no_mangle]
pub unsafe extern "C" fn updateInstEditor() {
    let ins = getCurDispInstr();
    let s = if instr[editor.curInstr as usize].is_null() { ins.smp[0] } else { ins.smp[editor.curSmp as usize] };

    // update instrument editor extension
    if ui.instEditorExtShown {
        checkBoxes[CB_INST_EXT_MIDI as usize].checked = ins.midiOn;
        checkBoxes[CB_INST_EXT_MUTE as usize].checked = ins.mute;

        setScrollBarPos(SB_INST_EXT_MIDI_CH, ins.midiChannel as u32, DONT_TRIGGER_CALLBACK);
        setScrollBarPos(SB_INST_EXT_MIDI_PRG, ins.midiProgram as i32 as u32, DONT_TRIGGER_CALLBACK);
        setScrollBarPos(SB_INST_EXT_MIDI_BEND, ins.midiBend as i32 as u32, DONT_TRIGGER_CALLBACK);

        drawCheckBox(CB_INST_EXT_MIDI);
        drawCheckBox(CB_INST_EXT_MUTE);

        drawMIDICh();
        drawMIDIPrg();
        drawMIDIBend();
    }

    if !ui.instEditorShown {
        return;
    }

    drawVolEnvSus();
    drawVolEnvRepS();
    drawVolEnvRepE();
    drawPanEnvSus();
    drawPanEnvRepS();
    drawPanEnvRepE();
    drawVolume();
    drawPanning();
    drawFineTune();
    drawFadeout();
    drawVibSpeed();
    drawVibDepth();
    drawVibSweep();
    drawSampleC4Hz();
    drawRelativeNote();

    // set scroll bars
    setScrollBarPos(SB_INST_VOL, s.volume as u32, DONT_TRIGGER_CALLBACK);
    setScrollBarPos(SB_INST_PAN, s.panning as u32, DONT_TRIGGER_CALLBACK);
    setScrollBarPos(SB_INST_FTUNE, (128 + s.finetune as i32) as u32, DONT_TRIGGER_CALLBACK);
    setScrollBarPos(SB_INST_FADEOUT, ins.fadeout as u32, DONT_TRIGGER_CALLBACK);
    setScrollBarPos(SB_INST_VIBSPEED, ins.autoVibRate as u32, DONT_TRIGGER_CALLBACK);
    setScrollBarPos(SB_INST_VIBDEPTH, ins.autoVibDepth as u32, DONT_TRIGGER_CALLBACK);
    setScrollBarPos(SB_INST_VIBSWEEP, ins.autoVibSweep as u32, DONT_TRIGGER_CALLBACK);

    // set radio buttons
    uncheckRadioButtonGroup(RB_GROUP_INST_WAVEFORM);
    let tmpID = match ins.autoVibType {
        1 => RB_INST_WAVE_SQUARE,
        2 => RB_INST_WAVE_RAMP_DOWN,
        3 => RB_INST_WAVE_RAMP_UP,
        _ => RB_INST_WAVE_SINE,
    };
    radioButtons[tmpID as usize].state = RADIOBUTTON_CHECKED;

    // set checkboxes
    let cb = |id: u16, on: bool| unsafe { checkBoxes[id as usize].checked = on };
    cb(CB_INST_VENV, ins.volEnvFlags & ENV_ENABLED != 0);
    cb(CB_INST_VENV_SUS, ins.volEnvFlags & ENV_SUSTAIN != 0);
    cb(CB_INST_VENV_LOOP, ins.volEnvFlags & ENV_LOOP != 0);
    cb(CB_INST_PENV, ins.panEnvFlags & ENV_ENABLED != 0);
    cb(CB_INST_PENV_SUS, ins.panEnvFlags & ENV_SUSTAIN != 0);
    cb(CB_INST_PENV_LOOP, ins.panEnvFlags & ENV_LOOP != 0);

    if editor.currVolEnvPoint >= ins.volEnvLength {
        editor.currVolEnvPoint = 0;
    }
    if editor.currPanEnvPoint >= ins.panEnvLength {
        editor.currPanEnvPoint = 0;
    }

    showRadioButtonGroup(RB_GROUP_INST_WAVEFORM);

    for id in CB_INST_VENV..=CB_INST_PENV_LOOP {
        drawCheckBox(id);
    }

    setUpdateVolEnv();
    setUpdatePanEnv();

    redrawPiano();
}

#[no_mangle]
pub unsafe extern "C" fn showInstEditor() {
    if ui.extendedPatternEditor {
        exitPatternEditorExtended();
    }
    if ui.sampleEditorShown {
        hideSampleEditor();
    }
    if ui.sampleEditorExtShown {
        hideSampleEditorExt();
    }

    hidePatternEditor();
    ui.instEditorShown = true;

    drawFramework(0, 173, 438, 87, FRAMEWORK_TYPE1);
    drawFramework(0, 260, 438, 87, FRAMEWORK_TYPE1);
    drawFramework(0, 347, 632, 53, FRAMEWORK_TYPE1);
    drawFramework(438, 173, 194, 45, FRAMEWORK_TYPE1);
    drawFramework(438, 218, 194, 76, FRAMEWORK_TYPE1);
    drawFramework(438, 294, 194, 53, FRAMEWORK_TYPE1);
    drawFramework(2, 188, 337, 70, FRAMEWORK_TYPE2);
    drawFramework(2, 275, 337, 70, FRAMEWORK_TYPE2);
    drawFramework(2, 349, 628, 49, FRAMEWORK_TYPE2);
    drawFramework(593, 296, 36, 15, FRAMEWORK_TYPE2);

    for (x, y, text) in [
        (20, 176, c"Volume envelope:"),
        (153, 176, c"Predef."),
        (358, 194, c"Sustain:"),
        (342, 206, c"Point"),
        (358, 219, c"Env.loop:"),
        (342, 233, c"Start"),
        (342, 247, c"End"),
        (20, 263, c"Panning envelope:"),
        (152, 263, c"Predef."),
        (358, 281, c"Sustain:"),
        (342, 293, c"Point"),
        (358, 306, c"Env.loop:"),
        (342, 320, c"Start"),
        (342, 334, c"End"),
        (443, 177, c"Volume"),
        (443, 191, c"Panning"),
        (443, 205, c"F.tune"),
        (442, 222, c"Fadeout"),
        (442, 236, c"Vib.speed"),
        (442, 250, c"Vib.depth"),
        (442, 264, c"Vib.sweep"),
        (442, 299, c"C-4="),
        (537, 299, c"Rel. note"),
    ] {
        textOutShadow(x, y, PAL_FORGRND, PAL_DSKTOP2, text.as_ptr());
    }

    for id in INST_SCROLLBARS {
        showScrollBar(id);
    }

    for id in PB_INST_VDEF1..=PB_INST_HALFTONE_DOWN {
        showPushButton(id);
    }

    for id in CB_INST_VENV..=CB_INST_PENV_LOOP {
        showCheckBox(id);
    }

    // draw auto-vibrato waveforms
    for i in 0..4u16 {
        blitFast(455 + i * 30, 279, bmp.vibratoWaveforms.add(i as usize * (12 * 10)), 12, 10);
    }

    showRadioButtonGroup(RB_GROUP_INST_WAVEFORM);

    updateInstEditor();
    redrawPiano();
}

#[no_mangle]
pub unsafe extern "C" fn toggleInstEditor() {
    if ui.sampleEditorShown {
        hideSampleEditor();
    }

    if ui.instEditorShown {
        exitInstEditor();
    } else {
        hidePatternEditor();
        showInstEditor();
    }
}

/// Mouse down/held on an envelope: select a point, or drag it.
unsafe fn testEnvMouseDown(vol: bool, mouseButtonDown: bool) -> bool {
    let Some(ins) = (if ui.instEditorShown { curInstr() } else { None }) else { return false };

    let (top, bottom, maxY, objType) = if vol { (189, 256, 64, OBJECT_INSVOLENV) } else { (277, 343, 63, OBJECT_INSPANENV) };
    let length = if vol { ins.volEnvLength } else { ins.panEnvLength };
    let ant = length.min(12);
    // (the point after points[11], as in volEnvDel()/panEnvDel())
    let pastEnd = if vol { ins.panEnvPoints[0][0] } else { ins.midiProgram };
    let points = if vol { &mut ins.volEnvPoints } else { &mut ins.panEnvPoints };
    let curPoint = if vol { addr_of_mut!(editor.currVolEnvPoint) } else { addr_of_mut!(editor.currPanEnvPoint) };
    let update = if vol { setUpdateVolEnv as unsafe fn() } else { setUpdatePanEnv as unsafe fn() };

    let mut mx = mouse.x;
    let mut my = mouse.y;

    if !mouseButtonDown {
        if my < top || my > bottom || !(7..=334).contains(&mx) {
            return false;
        }

        if length == 0 {
            return true;
        }

        lastMouseX = mx;
        lastMouseY = my;

        for i in 0..ant {
            let x = 8 + points[i as usize][0] as i32;
            let y = if vol { 190 + (64 - points[i as usize][1] as i32) } else { 277 + (63 - points[i as usize][1] as i32) };

            if mx >= x - 2 && mx <= x + 2 && my >= y - 2 && my <= y + 2 {
                *curPoint = i;
                mouse.lastUsedObjectType = objType;

                if vol {
                    saveMouseX = 8 + (lastMouseX - x);
                    saveMouseY = 190 + (lastMouseY - y);
                } else {
                    saveMouseX = lastMouseX - x + 8;
                    saveMouseY = lastMouseY - y + 277;
                }

                update();
                break;
            }
        }

        return true;
    }

    if length == 0 {
        return true;
    }

    let cur = *curPoint as usize;
    if cur >= 12 {
        return true; // (never: the C wrote past the envelope)
    }

    if mx != lastMouseX {
        lastMouseX = mx;

        if ant > 1 && cur > 0 {
            mx -= saveMouseX;
            mx = clamp(mx, 0, 324);

            let minX = points[cur - 1][0] as i32 + 1;
            let maxX = if cur == ant as usize - 1 {
                324
            } else {
                points.get(cur + 1).map_or(pastEnd, |p| p[0]) as i32 - 1
            };

            let minX = clamp(minX, 0, 324);
            let maxX = clamp(maxX, 0, 324);

            points[cur][0] = clamp(mx, minX, maxX) as i16;
            update();

            setSongModifiedFlag();
        }
    }

    if my != lastMouseY {
        lastMouseY = my;

        my -= saveMouseY;
        my = maxY - clamp(my, 0, maxY);

        points[cur][1] = my as i16;
        update();

        setSongModifiedFlag();
    }

    true
}

#[no_mangle]
pub unsafe extern "C" fn testInstrVolEnvMouseDown(mouseButtonDown: bool) -> bool {
    testEnvMouseDown(true, mouseButtonDown)
}

#[no_mangle]
pub unsafe extern "C" fn testInstrPanEnvMouseDown(mouseButtonDown: bool) -> bool {
    testEnvMouseDown(false, mouseButtonDown)
}

#[no_mangle]
pub unsafe extern "C" fn cbInstMidiEnable() {
    let Some(ins) = curInstr() else {
        checkBoxes[CB_INST_EXT_MIDI as usize].checked = false;
        drawCheckBox(CB_INST_EXT_MIDI);
        return;
    };

    ins.midiOn ^= true;
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn cbInstMuteComputer() {
    let Some(ins) = curInstr() else {
        checkBoxes[CB_INST_EXT_MUTE as usize].checked = false;
        drawCheckBox(CB_INST_EXT_MUTE);
        return;
    };

    ins.mute ^= true;
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn drawInstEditorExt() {
    let ins = instr[editor.curInstr as usize];

    drawFramework(0, 92, 291, 17, FRAMEWORK_TYPE1);
    drawFramework(0, 109, 291, 19, FRAMEWORK_TYPE1);
    drawFramework(0, 128, 291, 45, FRAMEWORK_TYPE1);

    for (x, y, text) in [
        (4, 96, c"Instrument Editor Extension:"),
        (20, 114, c"Instrument MIDI enable"),
        (189, 114, c"Mute computer"),
        (4, 132, c"MIDI transmit channel"),
        (4, 146, c"MIDI program"),
        (4, 160, c"Bender range (halftones)"),
    ] {
        textOutShadow(x, y, PAL_FORGRND, PAL_DSKTOP2, text.as_ptr());
    }

    if ins.is_null() {
        checkBoxes[CB_INST_EXT_MIDI as usize].checked = false;
        checkBoxes[CB_INST_EXT_MUTE as usize].checked = false;

        setScrollBarPos(SB_INST_EXT_MIDI_CH, 0, DONT_TRIGGER_CALLBACK);
        setScrollBarPos(SB_INST_EXT_MIDI_PRG, 0, DONT_TRIGGER_CALLBACK);
        setScrollBarPos(SB_INST_EXT_MIDI_BEND, 0, DONT_TRIGGER_CALLBACK);
    } else {
        let ins = &*ins;
        checkBoxes[CB_INST_EXT_MIDI as usize].checked = ins.midiOn;
        checkBoxes[CB_INST_EXT_MUTE as usize].checked = ins.mute;

        setScrollBarPos(SB_INST_EXT_MIDI_CH, ins.midiChannel as u32, DONT_TRIGGER_CALLBACK);
        setScrollBarPos(SB_INST_EXT_MIDI_PRG, ins.midiProgram as i32 as u32, DONT_TRIGGER_CALLBACK);
        setScrollBarPos(SB_INST_EXT_MIDI_BEND, ins.midiBend as i32 as u32, DONT_TRIGGER_CALLBACK);
    }

    showCheckBox(CB_INST_EXT_MIDI);
    showCheckBox(CB_INST_EXT_MUTE);

    showScrollBar(SB_INST_EXT_MIDI_CH);
    showScrollBar(SB_INST_EXT_MIDI_PRG);
    showScrollBar(SB_INST_EXT_MIDI_BEND);

    for id in PB_INST_EXT_MIDI_CH_DOWN..=PB_INST_EXT_MIDI_BEND_UP {
        showPushButton(id);
    }

    drawMIDICh();
    drawMIDIPrg();
    drawMIDIBend();
}

#[no_mangle]
pub unsafe extern "C" fn showInstEditorExt() {
    if ui.extendedPatternEditor {
        exitPatternEditorExtended();
    }

    hideTopScreen();
    showTopScreen(DONT_RESTORE_SCREENS);

    ui.instEditorExtShown = true;
    ui.scopesShown = false;
    drawInstEditorExt();
}

#[no_mangle]
pub unsafe extern "C" fn hideInstEditorExt() {
    hideScrollBar(SB_INST_EXT_MIDI_CH);
    hideScrollBar(SB_INST_EXT_MIDI_PRG);
    hideScrollBar(SB_INST_EXT_MIDI_BEND);
    hideCheckBox(CB_INST_EXT_MIDI);
    hideCheckBox(CB_INST_EXT_MUTE);
    for id in PB_INST_EXT_MIDI_CH_DOWN..=PB_INST_EXT_MIDI_BEND_UP {
        hidePushButton(id);
    }

    ui.instEditorExtShown = false;
    ui.scopesShown = true;
    drawScopeFramework();
}

#[no_mangle]
pub unsafe extern "C" fn toggleInstEditorExt() {
    if ui.instEditorExtShown {
        hideInstEditorExt();
    } else {
        showInstEditorExt();
    }
}

/* ------------------------- instrument switcher ------------------------- */

/// A click on an instrument switcher entry (`row` of 11 pixels from y0):
/// `None` on the one-pixel spacer.
fn switcherRow(y: i32, y0: i32) -> Option<u8> {
    ((y - y0) % 11 != 10).then(|| ((y - y0) / 11) as u8)
}

unsafe fn setDestInstr(newEntry: u8) {
    if editor.curInstr != newEntry {
        editor.curInstr = newEntry;
        updateTextBoxPointers();
        updateNewInstrument();
    }
}

unsafe fn setSrcInstr(newEntry: u8) {
    if editor.srcInstr != newEntry {
        editor.srcInstr = newEntry;
        updateInstrumentSwitcher();

        if ui.advEditShown {
            updateAdvEdit();
        }
    }
}

/// Welcome to the Jungle
unsafe fn testInstrSwitcherNormal() -> bool {
    let (x, y) = (mouse.x, mouse.y);
    if !(424..=585).contains(&x) {
        return false;
    }

    if (5..=91).contains(&y) {
        // instruments
        let dest = (446..=584).contains(&x);
        if dest || (424..=438).contains(&x) {
            mouse.lastUsedObjectType = OBJECT_INSTRSWITCH;

            let Some(row) = switcherRow(y, 5) else {
                return true; // we clicked on the one-pixel spacer
            };

            let newEntry = editor.instrBankOffset.wrapping_add(1).wrapping_add(row);
            if dest {
                setDestInstr(newEntry); // destination instrument
            } else {
                setSrcInstr(newEntry); // source instrument
            }

            return true;
        }
    } else if (99..=152).contains(&y) {
        // samples
        let dest = (446..=560).contains(&x);
        if dest || (423..=438).contains(&x) {
            mouse.lastUsedObjectType = OBJECT_INSTRSWITCH;

            let Some(row) = switcherRow(y, 99) else {
                return true; // we clicked on the one-pixel spacer
            };

            let newEntry = editor.sampleBankOffset.wrapping_add(row);
            if dest {
                // destination sample
                if editor.curSmp != newEntry {
                    editor.curSmp = newEntry;
                    updateInstrumentSwitcher();
                    updateSampleEditorSample();

                    if ui.sampleEditorShown {
                        updateSampleEditor();
                    } else if ui.instEditorShown {
                        updateInstEditor();
                    }
                }
            } else if editor.srcSmp != newEntry {
                // source sample
                editor.srcSmp = newEntry;
                updateInstrumentSwitcher();
            }

            return true;
        }
    }

    false
}

/// Welcome to the Jungle 2 - The Happening
unsafe fn testInstrSwitcherExtended() -> bool {
    let (x, y) = (mouse.x, mouse.y);
    if !(5..=47).contains(&y) {
        return false;
    }

    // (column: first instrument of the column, source or destination)
    let column = if x >= 511 {
        if x <= 525 {
            Some((5, false))
        } else if (529..=626).contains(&x) {
            Some((5, true))
        } else {
            None
        }
    } else if x >= 388 {
        if x <= 402 {
            Some((1, false))
        } else if (406..=503).contains(&x) {
            Some((1, true))
        } else {
            None
        }
    } else {
        None
    };

    let Some((first, dest)) = column else { return false };

    mouse.lastUsedObjectType = OBJECT_INSTRSWITCH;

    let Some(row) = switcherRow(y, 5) else {
        return true; // we clicked on the one-pixel spacer
    };

    let newEntry = editor.instrBankOffset.wrapping_add(first).wrapping_add(row);
    if dest {
        setDestInstr(newEntry);
    } else {
        setSrcInstr(newEntry);
    }

    true
}

#[no_mangle]
pub unsafe extern "C" fn testInstrSwitcherMouseDown() -> bool {
    if !ui.instrSwitcherShown {
        return false;
    }

    if ui.extendedPatternEditor {
        testInstrSwitcherExtended()
    } else {
        testInstrSwitcherNormal()
    }
}

/* -------------------------------- files -------------------------------- */

#[inline]
fn le16(b: &[u8], o: usize) -> i16 {
    i16::from_le_bytes([b[o], b[o + 1]])
}

#[inline]
fn le32(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Reads up to `n` bytes (zeros past the end of the file).
unsafe fn readUpTo(f: *mut c_void, n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    fread(b.as_mut_ptr() as *mut c_void, 1, n, f);
    b
}

/// The sample length in bytes (`SAMPLE_LENGTH_BYTES()`).
#[inline]
fn sampleLengthBytes(s: &Sample) -> i32 {
    if s.flags & SAMPLE_16BIT != 0 {
        s.length.wrapping_mul(2)
    } else {
        s.length
    }
}

unsafe fn saveInstrThread() {
    let ok = 'save: {
        if editor.tmpFilenameU.is_null() {
            messageThreadSafe(c"General I/O error during saving! Is the file in use?");
            break 'save None;
        }

        let numSamples = getUsedSamples(saveInstrNum as i16) as i32;
        if numSamples == 0 || instr[saveInstrNum as usize].is_null() {
            messageThreadSafe(c"Instrument is empty!");
            break 'save None;
        }

        let f = ufopen(editor.tmpFilenameU, "wb");
        if f.is_null() {
            messageThreadSafe(c"General I/O error during saving! Is the file in use?");
            break 'save None;
        }

        // (all zero: also clears the reserved stuff)
        let mut ih = vec![0u8; INSTR_XI_HEADER_SIZE + 16 * XM_SMP_HDR_SIZE];

        ih[..21].copy_from_slice(b"Extended Instrument: ");
        ih[64..66].copy_from_slice(&0x0102u16.to_le_bytes());

        // instrument name (FT2 pads the names with spaces)
        let name = CStr::from_ptr(song.instrName[saveInstrNum as usize].as_ptr()).to_bytes();
        let n = name.len().min(22);
        ih[21..43].fill(b' ');
        ih[21..21 + n].copy_from_slice(&name[..n]);
        ih[43] = 0x1A;

        // program/tracker name
        let n = PROG_NAME_STR.len().min(20);
        ih[44..64].fill(b' ');
        ih[44..44 + n].copy_from_slice(&PROG_NAME_STR[..n]);

        // copy over instrument struct data to instrument header
        let ins = &*instr[saveInstrNum as usize];
        ih[66..162].copy_from_slice(&ins.note2SampleLUT);
        for i in 0..12 {
            for j in 0..2 {
                ih[162 + (i * 4) + (j * 2)..][..2].copy_from_slice(&ins.volEnvPoints[i][j].to_le_bytes());
                ih[210 + (i * 4) + (j * 2)..][..2].copy_from_slice(&ins.panEnvPoints[i][j].to_le_bytes());
            }
        }
        ih[258..272].copy_from_slice(&[
            ins.volEnvLength,
            ins.panEnvLength,
            ins.volEnvSustain,
            ins.volEnvLoopStart,
            ins.volEnvLoopEnd,
            ins.panEnvSustain,
            ins.panEnvLoopStart,
            ins.panEnvLoopEnd,
            ins.volEnvFlags,
            ins.panEnvFlags,
            ins.autoVibType,
            ins.autoVibSweep,
            ins.autoVibDepth,
            ins.autoVibRate,
        ]);
        ih[272..274].copy_from_slice(&ins.fadeout.to_le_bytes());
        ih[274] = ins.midiOn as u8;
        ih[275] = ins.midiChannel;
        ih[276..278].copy_from_slice(&ins.midiProgram.to_le_bytes());
        ih[278..280].copy_from_slice(&ins.midiBend.to_le_bytes());
        ih[280] = ins.mute as u8;
        ih[296..298].copy_from_slice(&(numSamples as u16).to_le_bytes());

        // copy over sample struct datas to sample headers
        for (i, s) in ins.smp.iter().enumerate().take(numSamples as usize) {
            let dst = &mut ih[INSTR_XI_HEADER_SIZE + i * XM_SMP_HDR_SIZE..][..XM_SMP_HDR_SIZE];

            let shift = if s.flags & SAMPLE_16BIT != 0 { 1 } else { 0 };
            let length = if s.dataPtr.is_null() { 0 } else { s.length << shift };
            dst[0..4].copy_from_slice(&length.to_le_bytes());
            dst[4..8].copy_from_slice(&(s.loopStart << shift).to_le_bytes());
            dst[8..12].copy_from_slice(&(s.loopLength << shift).to_le_bytes());

            dst[12] = s.volume;
            dst[13] = s.finetune as u8;
            dst[14] = s.flags;
            dst[15] = s.panning;
            dst[16] = s.relativeNote as u8;

            let name = CStr::from_ptr(s.name.as_ptr()).to_bytes();
            let n = name.len().min(255).min(22);
            dst[17] = n as u8;
            dst[18..18 + n].copy_from_slice(&name[..n]);
        }

        let headerBytes = INSTR_XI_HEADER_SIZE + (numSamples as usize * XM_SMP_HDR_SIZE);
        if fwrite(ih.as_ptr() as *const c_void, headerBytes, 1, f) != 1 {
            messageThreadSafe(c"Error saving instrument: general I/O error!");
            break 'save Some(f);
        }

        pauseAudio();
        let ins = &mut *instr[saveInstrNum as usize];
        for s in ins.smp.iter_mut().take(numSamples as usize) {
            if !s.dataPtr.is_null() && s.length > 0 {
                unfixSample(s);
                samp2Delta(s.dataPtr, s.length, s.flags);

                let bytes = sampleLengthBytes(s);
                let result = fwrite(s.dataPtr as *const c_void, 1, bytes as usize, f);

                delta2Samp(s.dataPtr, s.length, s.flags);
                fixSample(s);

                if result != bytes as usize {
                    // write not OK
                    resumeAudio();
                    messageThreadSafe(c"Error saving instrument: general I/O error!");
                    break 'save Some(f);
                }
            }
        }
        resumeAudio();

        fclose(f);
        write_volatile(addr_of_mut!(editor.diskOpReadDir), true); // force diskop re-read
        setMouseBusy(false);
        return;
    };

    if let Some(f) = ok {
        fclose(f);
    }

    write_volatile(addr_of_mut!(editor.diskOpReadDir), true); // force diskop re-read
    setMouseBusy(false);
}

#[no_mangle]
pub unsafe extern "C" fn saveInstr(filenameU: *mut Unichar, insNum: i16) {
    if insNum == 0 {
        return;
    }

    saveInstrNum = insNum as u16;
    ustrcpy(editor.tmpFilenameU, filenameU);

    mouseAnimOn();
    if !spawn("instrument save thread", saveInstrThread) {
        message(c"Couldn't create thread!");
    }
}

/// The note of a .pat frequency (in 1/1000 Hz).
fn getPATNote(freq: u32) -> i16 {
    let dNote = (((freq as f64 / 1000.0) / 440.0).log2() * 12.0) + 9.0;
    // (the C's double -> int16_t conversion: through 32 bits on arm64/x86)
    (NOTE_C4 as f64 + dNote).round() as i32 as i16
}

/// Loads an .xi: (samples in the file, any stereo samples, the instrument
/// was emptied).
unsafe fn loadXI(f: *mut c_void, h: &[u8], stereoWarning: &mut bool, emptied: &mut bool) -> i32 {
    let version = le16(h, 64) as u16;
    if version != 0x0101 && version != 0x0102 {
        messageThreadSafe(c"Incompatible format version!");
        return 0;
    }

    let mut numSamples = le16(h, 296);
    let (mut midiProgram, mut midiBend, mut mute) = (le16(h, 276), le16(h, 278), h[280]);

    // not even FT2.01 can save old v1.01 .XI files, so I have no way to verify this
    if version == 0x0101 {
        fseek(f, -20, SEEK_CUR);
        numSamples = midiProgram;
        midiProgram = 0;
        midiBend = 0;
        mute = 0;
    }

    let ci = editor.curInstr as usize;
    for (d, &s) in song.instrName[ci].iter_mut().zip(&h[21..43]) {
        *d = s as c_char;
    }
    song.instrName[ci][22] = 0;

    pauseAudio();

    freeInstr(ci as i32);
    *emptied = true;

    // (the C read the data of all samples into smp[0..numSamples], past the
    // instrument with more than 16)
    let samplesToLoad = (numSamples as i32).min(MAX_SMP_PER_INST as i32);

    if numSamples > 0 {
        if !allocateInstr(ci as i16) {
            resumeAudio();
            messageThreadSafe(c"Not enough memory!");
            return numSamples as i32;
        }

        // copy instrument header elements to our instrument struct
        let ins = &mut *instr[ci];
        ins.note2SampleLUT.copy_from_slice(&h[66..162]);
        for i in 0..12 {
            for j in 0..2 {
                ins.volEnvPoints[i][j] = le16(h, 162 + (i * 4) + (j * 2));
                ins.panEnvPoints[i][j] = le16(h, 210 + (i * 4) + (j * 2));
            }
        }
        ins.volEnvLength = h[258];
        ins.panEnvLength = h[259];
        ins.volEnvSustain = h[260];
        ins.volEnvLoopStart = h[261];
        ins.volEnvLoopEnd = h[262];
        ins.panEnvSustain = h[263];
        ins.panEnvLoopStart = h[264];
        ins.panEnvLoopEnd = h[265];
        ins.volEnvFlags = h[266];
        ins.panEnvFlags = h[267];
        ins.autoVibType = h[268];
        ins.autoVibSweep = h[269];
        ins.autoVibDepth = h[270];
        ins.autoVibRate = h[271];
        ins.fadeout = le16(h, 272) as u16;
        ins.midiOn = h[274] == 1;
        ins.midiChannel = h[275];
        ins.midiProgram = midiProgram;
        ins.midiBend = midiBend;
        ins.mute = mute == 1; // correct logic! Don't mess with this
        ins.numSamples = numSamples; // used in loadInstrSample()

        let mut sh = vec![0u8; samplesToLoad as usize * XM_SMP_HDR_SIZE];
        if fread(sh.as_mut_ptr() as *mut c_void, sh.len(), 1, f) != 1 {
            freeInstr(ci as i32);
            resumeAudio();
            messageThreadSafe(c"General I/O error during loading! Is the file in use?");
            return numSamples as i32;
        }

        if numSamples as i32 > MAX_SMP_PER_INST as i32 {
            let sampleHeadersToSkip = numSamples as i64 - MAX_SMP_PER_INST as i64;
            fseek(f, (sampleHeadersToSkip * XM_SMP_HDR_SIZE as i64) as std::ffi::c_long, SEEK_CUR);
        }

        for i in 0..samplesToLoad as usize {
            let s = &mut ins.smp[i];
            let src = &sh[i * XM_SMP_HDR_SIZE..][..XM_SMP_HDR_SIZE];

            // copy sample header elements to our sample struct
            s.length = le32(src, 0);
            s.loopStart = le32(src, 4);
            s.loopLength = le32(src, 8);
            s.volume = src[12];
            s.finetune = src[13] as i8;
            s.flags = src[14];
            s.panning = src[15];
            s.relativeNote = src[16] as i8;
            for (d, &c) in s.name.iter_mut().zip(&src[18..40]) {
                *d = c as c_char;
            }
            s.name[22] = 0;

            // dst->dataPtr is set up later
        }
    }

    for i in 0..samplesToLoad.max(0) as usize {
        let s = &mut (*instr[ci]).smp[i];

        if s.length <= 0 {
            s.length = 0;
            s.loopStart = 0;
            s.loopLength = 0;
            s.flags = 0;
            continue;
        }

        let lengthInFile = s.length;
        let sample16Bit = s.flags & SAMPLE_16BIT != 0;
        let stereoSample = s.flags & SAMPLE_STEREO != 0;

        if sample16Bit {
            // we use units of samples (not bytes like in FT2)
            s.length >>= 1;
            s.loopStart >>= 1;
            s.loopLength >>= 1;
        }

        if s.length > MAX_SAMPLE_LEN {
            s.length = MAX_SAMPLE_LEN;
        }

        if !allocateSmpData(s, s.length, sample16Bit) {
            freeInstr(ci as i32);
            resumeAudio();
            messageThreadSafe(c"Not enough memory!");
            return numSamples as i32;
        }

        let sampleLengthInBytes = sampleLengthBytes(s);
        if fread(s.dataPtr as *mut c_void, sampleLengthInBytes as usize, 1, f) != 1 {
            freeInstr(ci as i32);
            resumeAudio();
            messageThreadSafe(c"General I/O error during loading! Is the file in use?");
            return numSamples as i32;
        }

        if sampleLengthInBytes < lengthInFile {
            fseek(f, (lengthInFile - sampleLengthInBytes) as std::ffi::c_long, SEEK_CUR);
        }

        delta2Samp(s.dataPtr, s.length, s.flags); // stereo samples are handled here

        // check if it was a stereo sample
        if stereoSample {
            s.flags &= !SAMPLE_STEREO;

            s.length >>= 1;
            s.loopStart >>= 1;
            s.loopLength >>= 1;

            reallocateSmpData(s, s.length, sample16Bit);
            *stereoWarning = true;
        }
    }

    resumeAudio();
    numSamples as i32
}

/// Loads a .pat: the number of samples.
unsafe fn loadPAT(f: *mut c_void, h: &[u8], emptied: &mut bool) -> i32 {
    let mut numSamples = h[198];
    if numSamples == 0 {
        numSamples = 1; // 0 samples really means 1 (for quirky .PAT files)
    }

    if h[151] > 1 || numSamples as usize > MAX_SMP_PER_INST {
        messageThreadSafe(c"Incompatible instrument!");
        return 0;
    }

    let ci = editor.curInstr as usize;

    pauseAudio();
    freeInstr(ci as i32);
    *emptied = true;

    if !allocateInstr(ci as i16) {
        resumeAudio(); // (the C didn't)
        messageThreadSafe(c"Not enough memory!");
        return numSamples as i32;
    }

    for (d, &s) in song.instrName[ci].iter_mut().zip(&h[131..147]) {
        *d = s as c_char;
    }
    song.instrName[ci][16] = 0;

    for i in 0..numSamples as usize {
        let mut w = [0u8; PAT_WAVE_HDR_SIZE];
        if fread(w.as_mut_ptr() as *mut c_void, 1, PAT_WAVE_HDR_SIZE, f) != PAT_WAVE_HDR_SIZE {
            freeInstr(ci as i32);
            resumeAudio();
            messageThreadSafe(c"General I/O error during loading! Is the file in use?");
            return numSamples as i32;
        }

        let ins = &mut *instr[ci];
        let s = &mut ins.smp[i];

        let lengthInFile = le32(&w, 8);
        let flags = w[55];
        let sample16Bit = flags & 1 != 0;

        s.length = lengthInFile;
        if sample16Bit {
            s.flags |= SAMPLE_16BIT;
            s.length >>= 1;
        }

        if s.length > MAX_SAMPLE_LEN {
            s.length = MAX_SAMPLE_LEN;
        }

        if !allocateSmpData(s, s.length, sample16Bit) {
            freeInstr(ci as i32);
            resumeAudio();
            messageThreadSafe(c"Not enough memory!");
            return numSamples as i32;
        }

        if i == 0 {
            ins.autoVibSweep = w[52];
            ins.autoVibRate = ((w[53] as i32 + 1) >> 2) as u8;
            ins.autoVibDepth = ((w[54] as i32 + 1) >> 1) as u8;
        }

        let s = &mut ins.smp[i];

        for (d, &c) in s.name.iter_mut().zip(&w[0..7]) {
            *d = c as c_char;
        }
        s.name[7] = 0;

        if flags & 4 != 0 {
            // loop enabled?
            s.flags |= if flags & 8 != 0 { LOOP_PINGPONG } else { LOOP_FORWARD };
        }

        let balance = w[36];
        s.panning = ((balance << 4) & 0xF0) | (balance & 0xF); // 0..15 -> 0..255
        s.loopStart = le32(&w, 12);
        s.loopLength = le32(&w, 16).wrapping_sub(le32(&w, 12));

        if sample16Bit {
            s.loopStart >>= 1;
            s.loopLength >>= 1;
        }

        let mut dC4Freq = u16::from_le_bytes([w[20], w[21]]) as f64;
        if u16::from_le_bytes([w[58], w[59]]) > 0 {
            let dMidiC4Freq = 261.625_565_300_598_6; // 440*2^(-9/12)
            let dRatio = dMidiC4Freq / (le32(&w, 30) as f64 / 1000.0);
            dC4Freq *= dRatio;
        }

        setSampleC4Hz(s, dC4Freq);

        let a = clamp(getPATNote(le32(&w, 22) as u32), 0, 95);
        let b = clamp(getPATNote(le32(&w, 26) as u32), 0, 95);
        for j in a..=b {
            ins.note2SampleLUT[j as usize] = i as u8;
        }

        let s = &mut ins.smp[i];
        let sampleLengthInBytes = sampleLengthBytes(s);
        if fread(s.dataPtr as *mut c_void, sampleLengthInBytes as usize, 1, f) != 1 {
            freeInstr(ci as i32);
            resumeAudio();
            messageThreadSafe(c"General I/O error during loading! Is the file in use?");
            return numSamples as i32;
        }

        if sampleLengthInBytes < lengthInFile {
            fseek(f, (lengthInFile - sampleLengthInBytes) as std::ffi::c_long, SEEK_CUR);
        }

        if flags & 2 != 0 {
            // unsigned samples?
            if sample16Bit {
                conv16BitSample(s.dataPtr, s.length, false);
            } else {
                conv8BitSample(s.dataPtr, s.length, false);
            }
        }
    }

    resumeAudio();
    numSamples as i32
}

unsafe fn loadInstrThread() {
    let mut numLoadedSamples = 0;
    let mut stereoWarning = false;
    let mut emptied = false;

    'load: {
        if editor.tmpInstrFilenameU.is_null() {
            messageThreadSafe(c"General I/O error during loading! Is the file in use?");
            break 'load;
        }

        let f = ufopen(editor.tmpInstrFilenameU, "rb");
        if f.is_null() {
            messageThreadSafe(c"General I/O error during loading! Is the file in use?");
            break 'load;
        }

        let h = readUpTo(f, INSTR_XI_HEADER_SIZE);
        if &h[..21] == b"Extended Instrument: " {
            // XI - Extended Instrument
            numLoadedSamples = loadXI(f, &h, &mut stereoWarning, &mut emptied);
        } else {
            fseek(f, 0, 0); // rewind()
            let h = readUpTo(f, INSTR_HEADER_SIZE_PAT);
            if &h[..22] == b"GF1PATCH110\0ID#000002\0" {
                // PAT - Gravis Ultrasound patch
                numLoadedSamples = loadPAT(f, &h, &mut emptied);
            }
        }

        fclose(f);
    }

    if numLoadedSamples > 0 {
        let samples = clamp(numLoadedSamples, 1, MAX_SMP_PER_INST as i32);

        let ins = instr[editor.curInstr as usize];
        if !ins.is_null() {
            sanitizeInstrument(ins);
            for s in (*ins).smp.iter_mut().take(samples as usize) {
                sanitizeSample(s);

                if !s.dataPtr.is_null() {
                    fixSample(s);
                }
            }

            fixInstrAndSampleNames(editor.curInstr as i16);
        }
        // (setMouseBusy(false) is called in the input/video thread when done)
        write_volatile(addr_of_mut!(editor.updateCurInstr), true);

        // (the C tested the clamped count: never shown)
        if numLoadedSamples > MAX_SMP_PER_INST as i32 {
            messageThreadSafe(c"Warning: The instrument contained >16 samples. The extra samples were discarded!");
        }

        if stereoWarning {
            messageThreadSafe(c"Warning: The instrument contained stereo sample(s). They were mixed to mono!");
        }
    } else if emptied {
        // (the C left an emptied instrument (an .xi with no samples) not redrawn and the mouse busy)
        write_volatile(addr_of_mut!(editor.updateCurInstr), true);
    } else {
        // (the C left the busy mouse pointer on after a failed load)
        setMouseBusy(false);
    }
}

#[no_mangle]
pub unsafe extern "C" fn fileIsInstr(filenameU: *mut Unichar) -> bool {
    let f = ufopen(filenameU, "rb");
    if f.is_null() {
        return false;
    }

    // (zeros past the end of a short file; the C compared uninitialized bytes)
    let header = readUpTo(f, 22);
    fclose(f);

    &header[..21] == b"Extended Instrument: " || &header[..22] == b"GF1PATCH110\0ID#000002\0"
}

#[no_mangle]
pub unsafe extern "C" fn loadInstr(filenameU: *mut Unichar) {
    if editor.curInstr == 0 {
        message(c"The zero-instrument cannot hold intrument data.");
        return;
    }

    ustrcpy(editor.tmpInstrFilenameU, filenameU);

    if fileIsInstr(filenameU) {
        // load as instrument
        mouseAnimOn();
        if !spawn("instrument load thread", loadInstrThread) {
            message(c"Couldn't create thread!");
        }
    } else {
        // load as sample into sample slot #0 (and clear instrument)
        loadSample(editor.tmpInstrFilenameU, 0, true);
    }
}

/// The statics (the reference C uses these: see the test).
#[cfg(test)]
pub(crate) unsafe fn test_static_ptrs() -> (*mut bool, *mut bool, *mut [bool; 96], [*mut i32; 4], *mut u16) {
    (
        addr_of_mut!(updateVolEnv),
        addr_of_mut!(updatePanEnv),
        addr_of_mut!(pianoKeyStatus),
        [addr_of_mut!(lastMouseX), addr_of_mut!(lastMouseY), addr_of_mut!(saveMouseX), addr_of_mut!(saveMouseY)],
        addr_of_mut!(saveInstrNum),
    )
}
