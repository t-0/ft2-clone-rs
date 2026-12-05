//! The sample editor's effects panel (port of `ft2_smpfx.c`): generated
//! waveforms (triangle, saw, sine, square), resonant low/high-pass filters
//! (with preview), bass/treble, amplitude, normalization and a one-step
//! undo.
//!
//! Differences from the C (see C_BUGS.md):
//! - the waveform buttons did nothing to stop at instrument 0 (the
//!   placeholder that empty instruments play from) and wrote the waveform
//!   into it; they now do nothing there, like the other effects.
//! - generating a waveform resumed audio before the new sample data was
//!   written; audio now stays paused until the sample is ready.

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, CStr};
use std::ptr::{addr_of, null_mut};

use crate::ft2_audio::{pauseAudio, resumeAudio};
use crate::ft2_draw::{
    drawFramework, fillRect, textOut, textOutShadow, FRAMEWORK_TYPE1, PAL_DESKTOP, PAL_DSKTOP2, PAL_FORGRND,
};
use crate::ft2_replayer::{
    allocateInstr, channel, getSampleC4Hz, instr, resetVolumes, setSongModifiedFlag, triggerInstrument, triggerNote,
    updateVolPanAutoVib, Sample, CS_TRIGGER_VOICE, LOOP_FORWARD, SAMPLE_16BIT,
};
use crate::ft2_structs::{editor, ui};
use crate::mixer::ft2_mix::{MAX_LEFT_TAPS, MAX_RIGHT_TAPS};
use crate::widgets::checkboxes::{checkBoxes, hideCheckBox, showCheckBox};
use crate::widgets::gui::FRAMEWORK_TYPE2;
use crate::widgets::pushbuttons::{hidePushButton, showPushButton};
use crate::widgets::sysreqs::{inputBox, okBox};

/// Widget IDs (ft2_checkboxes.h, ft2_pushbuttons.h)
pub mod ids {
    pub const CB_SAMPFX_NORMALIZATION: u16 = 28;
    pub const PB_SAMP_PNOTE_UP: u16 = 121;
    pub const PB_SAMP_PNOTE_DOWN: u16 = 122;
    pub const PB_SAMP_STOP: u16 = 123;
    pub const PB_SAMP_PWAVE: u16 = 124;
    pub const PB_SAMP_PRANGE: u16 = 125;
    pub const PB_SAMP_PDISPLAY: u16 = 126;
    pub const PB_SAMP_SHOW_RANGE: u16 = 127;
    pub const PB_SAMP_RANGE_ALL: u16 = 128;
    pub const PB_SAMP_CLR_RANGE: u16 = 129;
    pub const PB_SAMP_ZOOM_OUT: u16 = 130;
    pub const PB_SAMP_SHOW_ALL: u16 = 131;
    pub const PB_SAMP_SAVE_RNG: u16 = 132;
    pub const PB_SAMP_CUT: u16 = 133;
    pub const PB_SAMP_COPY: u16 = 134;
    pub const PB_SAMP_PASTE: u16 = 135;
    pub const PB_SAMP_CROP: u16 = 136;
    pub const PB_SAMP_VOLUME: u16 = 137;
    pub const PB_SAMP_EFFECTS: u16 = 138;
    pub const PB_SAMPFX_CYCLES_UP: u16 = 146;
    pub const PB_SAMPFX_CYCLES_DOWN: u16 = 147;
    pub const PB_SAMPFX_TRIANGLE: u16 = 148;
    pub const PB_SAMPFX_SAW: u16 = 149;
    pub const PB_SAMPFX_SINE: u16 = 150;
    pub const PB_SAMPFX_SQUARE: u16 = 151;
    pub const PB_SAMPFX_RESO_UP: u16 = 152;
    pub const PB_SAMPFX_RESO_DOWN: u16 = 153;
    pub const PB_SAMPFX_LOWPASS: u16 = 154;
    pub const PB_SAMPFX_HIGHPASS: u16 = 155;
    pub const PB_SAMPFX_SUB_BASS: u16 = 156;
    pub const PB_SAMPFX_SUB_TREBLE: u16 = 157;
    pub const PB_SAMPFX_ADD_BASS: u16 = 158;
    pub const PB_SAMPFX_ADD_TREBLE: u16 = 159;
    pub const PB_SAMPFX_SET_AMP: u16 = 160;
    pub const PB_SAMPFX_UNDO: u16 = 161;
    pub const PB_SAMPFX_XFADE: u16 = 162;
    pub const PB_SAMPFX_BACK: u16 = 163;
}
use ids::*;
use crate::ft2_sample_ed::{allocateSmpData, fixSample, freeSmpData, getCurSample, reallocateSmpData, smpEd_Rx1, smpEd_Rx2, unfixSample, updateSampleEditor, updateSampleEditorSample, writeSample};

/// The buttons the effects panel replaces in the sample editor.
const SAMPLE_EDITOR_BUTTONS: [u16; 18] = [
    PB_SAMP_PNOTE_UP,
    PB_SAMP_PNOTE_DOWN,
    PB_SAMP_STOP,
    PB_SAMP_PWAVE,
    PB_SAMP_PRANGE,
    PB_SAMP_PDISPLAY,
    PB_SAMP_SHOW_RANGE,
    PB_SAMP_RANGE_ALL,
    PB_SAMP_CLR_RANGE,
    PB_SAMP_ZOOM_OUT,
    PB_SAMP_SHOW_ALL,
    PB_SAMP_SAVE_RNG,
    PB_SAMP_CUT,
    PB_SAMP_COPY,
    PB_SAMP_PASTE,
    PB_SAMP_CROP,
    PB_SAMP_VOLUME,
    PB_SAMP_EFFECTS,
];

/// The effects panel's buttons.
const EFFECTS_BUTTONS: [u16; 18] = [
    PB_SAMPFX_CYCLES_UP,
    PB_SAMPFX_CYCLES_DOWN,
    PB_SAMPFX_TRIANGLE,
    PB_SAMPFX_SAW,
    PB_SAMPFX_SINE,
    PB_SAMPFX_SQUARE,
    PB_SAMPFX_RESO_UP,
    PB_SAMPFX_RESO_DOWN,
    PB_SAMPFX_LOWPASS,
    PB_SAMPFX_HIGHPASS,
    PB_SAMPFX_SUB_BASS,
    PB_SAMPFX_SUB_TREBLE,
    PB_SAMPFX_ADD_BASS,
    PB_SAMPFX_ADD_TREBLE,
    PB_SAMPFX_SET_AMP,
    PB_SAMPFX_UNDO,
    PB_SAMPFX_XFADE,
    PB_SAMPFX_BACK,
];

const RESONANCE_RANGE: i32 = 99;
const RESONANCE_MIN: f64 = 0.01; // prevent massive blow-up
const CUTOFF_EPSILON: f64 = 1E-4;
const MY_PI: f64 = std::f64::consts::PI;

const REMOVE_SAMPLE_MARK: bool = false;
const KEEP_SAMPLE_MARK: bool = true;

const FORCE_SAMPLE_REDRAW: bool = true;
const DONT_FORCE_SAMPLE_REDRAW: bool = false;

const SMP_DAT_OFFSET: usize = (MAX_LEFT_TAPS * 2) + 1;
const SAMPLE_PAD_LENGTH: usize = SMP_DAT_OFFSET + (MAX_RIGHT_TAPS * 2);

const FILTER_LOWPASS: u8 = 0;
const FILTER_HIGHPASS: u8 = 1;

extern "C" {
    fn malloc(size: usize) -> *mut std::ffi::c_void;
    fn free(p: *mut std::ffi::c_void);
    fn atoi(s: *const c_char) -> i32;
    fn SDL_Delay(ms: u32);

    // not ported yet (ft2_sample_ed.c)
}

/// The one-step undo of the last effect.
struct SampleUndo {
    filled: bool,
    keepSampleMark: bool,
    flags: u8,
    undoInstr: u8,
    undoSmp: u8,
    length: u32,
    loopStart: u32,
    loopLength: u32,
    /// the sample data (bytes of 8-bit or 16-bit samples)
    data: Option<Vec<u8>>,
}

static mut sampleUndo: SampleUndo = SampleUndo {
    filled: false,
    keepSampleMark: false,
    flags: 0,
    undoInstr: 0,
    undoSmp: 0,
    length: 0,
    loopStart: 0,
    loopLength: 0,
    data: None,
};

/// A 12dB/oct resonant filter (`resoFilter_t`).
#[derive(Default)]
struct ResoFilter {
    a1: f64,
    a2: f64,
    a3: f64,
    b1: f64,
    b2: f64,
    inTmp: [f64; 2],
    outTmp: [f64; 2],
}

impl ResoFilter {
    /// One sample through the filter (the C's expression, in its order).
    #[inline]
    fn step(&mut self, x: f64) -> f64 {
        let out = (self.a1 * x) + (self.a2 * self.inTmp[0]) + (self.a3 * self.inTmp[1])
            - (self.b1 * self.outTmp[0])
            - (self.b2 * self.outTmp[1]);

        self.inTmp[1] = self.inTmp[0];
        self.inTmp[0] = x;

        self.outTmp[1] = self.outTmp[0];
        self.outTmp[0] = out;

        out
    }
}

static mut normalization: bool = false;
static mut lastFilterType: u8 = 0;
static mut lastLpCutoff: i32 = 2000;
static mut lastHpCutoff: i32 = 200;
static mut filterResonance: i32 = 0;
static mut smpCycles: i32 = 1;
static mut lastWaveLength: i32 = 64;
static mut lastAmp: i32 = 75;

/// C's CLAMP() on doubles (NaN passes through).
#[inline]
fn clampd(x: f64, low: f64, high: f64) -> f64 {
    if x > high {
        high
    } else if x < low {
        low
    } else {
        x
    }
}

/// The sample's data as 16-bit or 8-bit samples.
enum Data {
    Bits16(&'static mut [i16]),
    Bits8(&'static mut [i8]),
}

/// `len` samples of `s`'s data from `x1`.
unsafe fn data(s: *mut Sample, x1: i32, len: i32) -> Data {
    let len = len.max(0) as usize;
    if (*s).flags & SAMPLE_16BIT != 0 {
        Data::Bits16(std::slice::from_raw_parts_mut(((*s).dataPtr as *mut i16).add(x1 as usize), len))
    } else {
        Data::Bits8(std::slice::from_raw_parts_mut((*s).dataPtr.add(x1 as usize), len))
    }
}

/// The marked range (clipped to the sample), else the whole sample; `None`
/// if the mark lies outside the sample.
unsafe fn range(s: *const Sample) -> Option<(i32, i32)> {
    if smpEd_Rx1 < smpEd_Rx2 {
        let x1 = smpEd_Rx1.max(0);
        let x2 = smpEd_Rx2.min((*s).length);
        (x2 > x1).then_some((x1, x2))
    } else {
        // no mark, operate on whole sample
        Some((0, (*s).length))
    }
}

#[no_mangle]
pub unsafe extern "C" fn clearSampleUndo() {
    sampleUndo.data = None;
    sampleUndo.filled = false;
    sampleUndo.keepSampleMark = false;
}

unsafe fn fillSampleUndo(keepSampleMark: bool) {
    sampleUndo.filled = false;

    let s = getCurSample();
    if !s.is_null() && (*s).length > 0 {
        pauseAudio();
        unfixSample(s);

        clearSampleUndo();

        sampleUndo.undoInstr = editor.curInstr;
        sampleUndo.undoSmp = editor.curSmp;
        sampleUndo.flags = (*s).flags;
        sampleUndo.length = (*s).length as u32;
        sampleUndo.loopStart = (*s).loopStart as u32;
        sampleUndo.loopLength = (*s).loopLength as u32;
        sampleUndo.keepSampleMark = keepSampleMark;

        let bytes = (*s).length as usize * if (*s).flags & SAMPLE_16BIT != 0 { 2 } else { 1 };
        sampleUndo.data = Some(std::slice::from_raw_parts((*s).dataPtr as *const u8, bytes).to_vec());
        sampleUndo.filled = true;

        fixSample(s);
        resumeAudio();
    }
}

/// Makes the current sample a new 16-bit sample of `length` (allocating the
/// instrument if needed). Audio must be paused (the C resumed it here, before
/// the new sample data was written).
unsafe fn setupNewSample(length: u32) -> *mut Sample {
    let ins = editor.curInstr as usize;
    if instr[ins].is_null() {
        allocateInstr(ins as i16);
    }

    if instr[ins].is_null() {
        return null_mut();
    }

    let s = &mut (*instr[ins]).smp[editor.curSmp as usize] as *mut Sample;

    if !reallocateSmpData(s, length as i32, true) {
        return null_mut();
    }

    (*s).isFixed = false;
    (*s).length = length as i32;
    (*s).loopStart = 0;
    (*s).loopLength = 0;
    (*s).flags = SAMPLE_16BIT;

    s
}

#[no_mangle]
pub unsafe extern "C" fn cbSfxNormalization() {
    normalization ^= true;
}

unsafe fn drawSampleCycles() {
    let x = 54;

    fillRect(x, 352, 7 * 3, 8, PAL_DESKTOP);

    let text = format!("{:03}\0", smpCycles);
    textOut(x, 352, PAL_FORGRND, text.as_ptr() as *const c_char);
}

#[no_mangle]
pub unsafe extern "C" fn pbSfxCyclesUp() {
    if smpCycles < 256 {
        smpCycles += 1;
        drawSampleCycles();
    }
}

#[no_mangle]
pub unsafe extern "C" fn pbSfxCyclesDown() {
    if smpCycles > 1 {
        smpCycles -= 1;
        drawSampleCycles();
    }
}

/// Asks for a number with an input box prefilled with `value` (at most
/// `maxLen` characters). `None` if cancelled or left empty.
unsafe fn askNumber(type_: i16, headline: &CStr, value: i32, maxLen: usize) -> Option<i32> {
    let mut buf = [0 as c_char; 6];
    let text = value.to_string();
    for (d, b) in buf.iter_mut().zip(text.bytes().take(maxLen)) {
        *d = b as c_char;
    }

    if inputBox(type_, headline.as_ptr(), buf.as_mut_ptr(), maxLen as u16) != 1 {
        return None;
    }

    if buf[0] == 0 {
        return None;
    }

    Some(atoi(buf.as_ptr()))
}

unsafe fn message(text: &CStr) {
    okBox(0, c"System message".as_ptr(), text.as_ptr(), None);
}

/// The waveform buttons: asks for the length of one cycle (from `minLength`,
/// `even` if it must be), makes the current sample `smpCycles` cycles of it
/// (looped) with `generate(i, cycleLength)` giving each sample point.
unsafe fn makeWaveform(headline: &CStr, minLength: i32, even: bool, generate: impl FnMut(u32, i32) -> i16) {
    let mut generate = generate;

    // (the C wrote into the placeholder instrument 0)
    if editor.curInstr == 0 {
        return;
    }

    let Some(length) = askNumber(1, headline, lastWaveLength, 5) else { return };

    lastWaveLength = length;
    if lastWaveLength < minLength || lastWaveLength > 9999 {
        let text = if minLength == 2 {
            c"Illegal length! Allowed range is 2..9999"
        } else if minLength == 3 {
            c"Illegal length! Allowed range is 3..9999"
        } else {
            c"Illegal length! Allowed range is 6..9999"
        };
        message(text);
        return;
    }

    if even && lastWaveLength & 1 != 0 {
        message(c"Illegal length! Length must be an even number (2, 4, 6, 8, ...)");
        return;
    }

    fillSampleUndo(REMOVE_SAMPLE_MARK);

    let newLength = (lastWaveLength * smpCycles) as u32;

    pauseAudio();

    let s = setupNewSample(newLength);
    if s.is_null() {
        resumeAudio();
        message(c"Not enough memory!");
        return;
    }

    let ptr16 = std::slice::from_raw_parts_mut((*s).dataPtr as *mut i16, newLength as usize);
    for (i, out) in ptr16.iter_mut().enumerate() {
        *out = generate(i as u32, lastWaveLength);
    }

    (*s).loopLength = newLength as i32;
    (*s).flags |= LOOP_FORWARD;
    fixSample(s);
    resumeAudio();

    updateSampleEditorSample();
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn pbSfxTriangle() {
    let mut dPhase = 0.0f64;
    makeWaveform(c"Enter new waveform length (3..9999):", 3, false, |_, waveLength| {
        let dDelta = 4.0 / waveLength as f64;

        let mut dT = dPhase;
        if dT > 3.0 {
            dT -= 4.0;
        } else if dT >= 1.0 {
            dT = 2.0 - dT;
        }

        dPhase = (dPhase + dDelta) % 4.0; // fmod()

        (i16::MAX as f64 * dT).round() as i32 as i16
    });
}

#[no_mangle]
pub unsafe extern "C" fn pbSfxSaw() {
    let mut dPoint = 0.0f64;
    makeWaveform(c"Enter new waveform length (3..9999):", 3, false, |_, waveLength| {
        let dDelta = (i16::MAX as f64 * 2.0) / waveLength as f64;

        // (wraps around in 16 bits: from 0 up to 32767, then -32768 up)
        let smp = dPoint.round() as i32;
        dPoint += dDelta;
        smp as i16
    });
}

#[no_mangle]
pub unsafe extern "C" fn pbSfxSine() {
    makeWaveform(c"Enter new waveform length (6..9999):", 6, false, |i, waveLength| {
        let dMul = (2.0 * std::f64::consts::PI) / waveLength as f64;
        (i16::MAX as f64 * (i as i32 as f64 * dMul).sin()).round() as i32 as i16
    });
}

#[no_mangle]
pub unsafe extern "C" fn pbSfxSquare() {
    let mut currValue = i16::MAX;
    let mut counter = 0u32;
    makeWaveform(c"Enter new waveform length (2..9999, even):", 2, true, |_, waveLength| {
        let halfWaveLength = (waveLength / 2) as u32;

        let out = currValue;
        counter += 1;
        if counter >= halfWaveLength {
            counter = 0;
            currValue = -currValue;
        }
        out
    });
}

#[no_mangle]
pub unsafe extern "C" fn drawFilterResonance() {
    let x = 172;

    fillRect(x, 352, 18, 12, PAL_DESKTOP);

    if filterResonance <= 0 {
        textOut(x, 352, PAL_FORGRND, c"off".as_ptr());
    } else {
        let text = format!("{:02}\0", filterResonance);
        textOut(x + 3, 352, PAL_FORGRND, text.as_ptr() as *const c_char);
    }
}

#[no_mangle]
pub unsafe extern "C" fn pbSfxResoUp() {
    if filterResonance < RESONANCE_RANGE {
        filterResonance += 1;
        drawFilterResonance();
    }
}

#[no_mangle]
pub unsafe extern "C" fn pbSfxResoDown() {
    if filterResonance > 0 {
        filterResonance -= 1;
        drawFilterResonance();
    }
}

/// The cutoff as a fraction of the sample's C-4 rate (below half of it),
/// and the resonance factor.
unsafe fn cutoffAndResonance(s: *mut Sample, mut cutoff: f64, resonance: u32, absoluteCutoff: bool) -> (f64, f64) {
    if !absoluteCutoff {
        let sampleFreq = getSampleC4Hz(s) as f64;
        if cutoff >= sampleFreq / 2.0 {
            cutoff = (sampleFreq / 2.0) - CUTOFF_EPSILON;
        }

        cutoff /= sampleFreq;
    }

    let mut r = 2.0f64.sqrt();
    if resonance > 0 {
        r = 10.0f64.powf((resonance as f64 * -24.0) / (RESONANCE_RANGE as f64 * 20.0));
        if r < RESONANCE_MIN {
            r = RESONANCE_MIN;
        }
    }

    (cutoff, r)
}

/// 12dB/oct resonant low-pass filter
unsafe fn setupResoLpFilter(s: *mut Sample, cutoff: f64, resonance: u32, absoluteCutoff: bool) -> ResoFilter {
    let (cutoff, r) = cutoffAndResonance(s, cutoff, resonance, absoluteCutoff);

    let c = 1.0 / (MY_PI * cutoff).tan();

    let a1 = 1.0 / (1.0 + r * c + c * c);
    ResoFilter {
        a1,
        a2: 2.0 * a1,
        a3: a1,
        b1: 2.0 * (1.0 - c * c) * a1,
        b2: (1.0 - r * c + c * c) * a1,
        ..Default::default() // (clear filter history)
    }
}

/// 12dB/oct resonant high-pass filter
unsafe fn setupResoHpFilter(s: *mut Sample, cutoff: f64, resonance: u32, absoluteCutoff: bool) -> ResoFilter {
    let (cutoff, r) = cutoffAndResonance(s, cutoff, resonance, absoluteCutoff);

    let c = (MY_PI * cutoff).tan();

    let a1 = 1.0 / (1.0 + r * c + c * c);
    ResoFilter {
        a1,
        a2: -2.0 * a1,
        a3: a1,
        b1: 2.0 * (c * c - 1.0) * a1,
        b2: (1.0 - r * c + c * c) * a1,
        ..Default::default() // (clear filter history)
    }
}

unsafe fn applyResoFilter(s: *mut Sample, f: &mut ResoFilter) -> bool {
    let Some((x1, x2)) = range(s) else { return true };
    let len = x2 - x1;

    pauseAudio();
    unfixSample(s);

    if !normalization {
        match data(s, x1, len) {
            Data::Bits16(d) => {
                for x in d.iter_mut() {
                    let dOut = f.step(*x as f64);
                    *x = clampd(dOut, i16::MIN as f64, i16::MAX as f64) as i32 as i16;
                }
            }
            Data::Bits8(d) => {
                for x in d.iter_mut() {
                    let dOut = f.step(*x as f64);
                    *x = clampd(dOut, i8::MIN as f64, i8::MAX as f64) as i32 as i8;
                }
            }
        }
    } else {
        // normalize peak, no clipping
        let mut dSmp: Vec<f64> = match data(s, x1, len) {
            Data::Bits16(d) => d.iter().map(|&x| x as f64).collect(),
            Data::Bits8(d) => d.iter().map(|&x| x as f64).collect(),
        };

        let mut peak = 0.0f64;
        for x in dSmp.iter_mut() {
            let dOut = f.step(*x);
            *x = dOut;

            let outAbs = dOut.abs();
            if outAbs > peak {
                peak = outAbs;
            }
        }

        match data(s, x1, len) {
            Data::Bits16(d) => {
                let dScale = i16::MAX as f64 / peak;
                for (x, &v) in d.iter_mut().zip(dSmp.iter()) {
                    *x = (v * dScale) as i32 as i16;
                }
            }
            Data::Bits8(d) => {
                let dScale = i8::MAX as f64 / peak;
                for (x, &v) in d.iter_mut().zip(dSmp.iter()) {
                    *x = (v * dScale) as i32 as i8;
                }
            }
        }
    }

    fixSample(s);
    resumeAudio();

    true
}

/// The low-pass and high-pass buttons.
unsafe fn filterButton(filterType: u8) {
    let s = getCurSample();
    if s.is_null() || (*s).dataPtr.is_null() {
        return;
    }

    lastFilterType = filterType;
    let (headline, last) = if filterType == FILTER_LOWPASS {
        (c"Enter low-pass filter cutoff (in Hz):", addr_of!(lastLpCutoff) as *mut i32)
    } else {
        (c"Enter high-pass filter cutoff (in Hz):", addr_of!(lastHpCutoff) as *mut i32)
    };

    let Some(cutoff) = askNumber(6, headline, *last, 5) else { return };

    *last = cutoff;
    if !(1..=99999).contains(&cutoff) {
        message(c"Illegal range! Allowed range is 1..99999");
        return;
    }

    let mut f = if filterType == FILTER_LOWPASS {
        setupResoLpFilter(s, cutoff as f64, filterResonance as u32, false)
    } else {
        setupResoHpFilter(s, cutoff as f64, filterResonance as u32, false)
    };
    fillSampleUndo(KEEP_SAMPLE_MARK);
    applyResoFilter(s, &mut f);
    writeSample(FORCE_SAMPLE_REDRAW);
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn pbSfxLowPass() {
    filterButton(FILTER_LOWPASS);
}

#[no_mangle]
pub unsafe extern "C" fn pbSfxHighPass() {
    filterButton(FILTER_HIGHPASS);
}

/// The filter dialog's Preview button: plays the filtered sample (or marked
/// range) for a second, then puts the original back.
#[no_mangle]
pub unsafe extern "C" fn sfxPreviewFilter(cutoff: u32) {
    let s = getCurSample();
    if s.is_null() || (*s).dataPtr.is_null() || (*s).length == 0 || !(1..=99999).contains(&cutoff) {
        return;
    }

    let Some((x1, x2)) = range(s) else { return };
    let len = x2 - x1;

    pauseAudio();
    unfixSample(s);
    let oldSample = *s;

    let mut f = if lastFilterType == FILTER_LOWPASS {
        setupResoLpFilter(s, cutoff as f64, filterResonance as u32, false)
    } else {
        setupResoHpFilter(s, cutoff as f64, filterResonance as u32, false)
    };

    // prepare new sample
    let bytesPerSample = if (*s).flags & SAMPLE_16BIT != 0 { 2 } else { 1 };
    let dataBytes = len as usize * bytesPerSample;
    let sampleData = malloc(dataBytes + SAMPLE_PAD_LENGTH) as *mut i8;
    if !sampleData.is_null() {
        std::ptr::copy_nonoverlapping(
            ((*s).dataPtr as *const u8).add(x1 as usize * bytesPerSample),
            (sampleData as *mut u8).add(SMP_DAT_OFFSET),
            dataBytes,
        );

        (*s).origDataPtr = sampleData;
        (*s).length = len;
        (*s).dataPtr = (*s).origDataPtr.add(SMP_DAT_OFFSET);
        if smpEd_Rx1 < smpEd_Rx2 {
            // disable loop if previewing marked section
            (*s).loopStart = 0;
            (*s).loopLength = 0;
        }
        fixSample(s);

        let oldX1 = smpEd_Rx1;
        let oldX2 = smpEd_Rx2;
        smpEd_Rx1 = 0;
        smpEd_Rx2 = 0;
        applyResoFilter(s, &mut f);
        smpEd_Rx1 = oldX1;
        smpEd_Rx2 = oldX2;

        // set up preview sample on channel 0
        let ch = &mut channel[0] as *mut crate::ft2_replayer::Channel;
        let note = editor.smpEd_NoteNr;
        (*ch).smpNum = editor.curSmp;
        (*ch).instrNum = editor.curInstr;
        (*ch).copyOfInstrAndNote = (((*ch).instrNum as u16) << 8) | note as u16;
        (*ch).efx = 0;
        (*ch).smpStartPos = 0;
        resumeAudio();
        triggerNote(note, 0, 0, ch);
        resetVolumes(ch);
        triggerInstrument(ch);
        (*ch).realVol = 64;
        (*ch).outVol = 64;
        (*ch).oldVol = 64;
        updateVolPanAutoVib(ch);

        // wait for voice to trigger in mixer
        while std::ptr::read_volatile(addr_of!((*ch).status)) & CS_TRIGGER_VOICE != 0 {
            std::hint::spin_loop();
        }
        SDL_Delay(1000); // wait 1 second

        // we're done, stop voice and free temporary data
        pauseAudio();
        free(sampleData as *mut std::ffi::c_void);
    }

    // set back old sample
    *s = oldSample;
    fixSample(s);
    resumeAudio();
}

/// Sub bass / sub treble: a fixed high-pass / low-pass filter.
unsafe fn fixedFilter(highPass: bool, cutoff: f64) {
    let s = getCurSample();
    if s.is_null() || (*s).dataPtr.is_null() {
        return;
    }

    let mut f = if highPass { setupResoHpFilter(s, cutoff, 0, true) } else { setupResoLpFilter(s, cutoff, 0, true) };
    fillSampleUndo(KEEP_SAMPLE_MARK);
    applyResoFilter(s, &mut f);
    writeSample(FORCE_SAMPLE_REDRAW);
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn pbSfxSubBass() {
    fixedFilter(true, 0.001);
}

#[no_mangle]
pub unsafe extern "C" fn pbSfxSubTreble() {
    fixedFilter(false, 0.33);
}

/// Add bass / add treble: mixes a quarter of the low-passed / high-passed
/// signal in (bass) or out (treble).
unsafe fn addFiltered(treble: bool) {
    let s = getCurSample();
    if s.is_null() || (*s).dataPtr.is_null() {
        return;
    }

    let Some((x1, x2)) = range(s) else { return };
    let len = x2 - x1;

    let mut f = if treble { setupResoHpFilter(s, 0.27, 0, true) } else { setupResoLpFilter(s, 0.015, 0, true) };
    // (the C's `x + (out * 0.25)` / `x - (out * 0.25)`)
    let mix = |x: f64, out: f64| if treble { x - (out * 0.25) } else { x + (out * 0.25) };

    fillSampleUndo(KEEP_SAMPLE_MARK);

    pauseAudio();
    unfixSample(s);

    let mut dSmp: Vec<f64> = match data(s, x1, len) {
        Data::Bits16(d) => d.iter().map(|&x| x as f64).collect(),
        Data::Bits8(d) => d.iter().map(|&x| x as f64).collect(),
    };

    if !normalization {
        for x in dSmp.iter_mut() {
            *x = f.step(*x);
        }

        match data(s, x1, len) {
            Data::Bits16(d) => {
                for (x, &v) in d.iter_mut().zip(dSmp.iter()) {
                    *x = clampd(mix(*x as f64, v), i16::MIN as f64, i16::MAX as f64) as i32 as i16;
                }
            }
            Data::Bits8(d) => {
                for (x, &v) in d.iter_mut().zip(dSmp.iter()) {
                    *x = clampd(mix(*x as f64, v), i8::MIN as f64, i8::MAX as f64) as i32 as i8;
                }
            }
        }
    } else {
        let mut peak = 0.0f64;
        match data(s, x1, len) {
            Data::Bits16(d) => {
                for (v, &x) in dSmp.iter_mut().zip(d.iter()) {
                    let out = f.step(*v);
                    *v = out;
                    let outAbs = mix(x as f64, out).abs();
                    if outAbs > peak {
                        peak = outAbs;
                    }
                }

                let scale = i16::MAX as f64 / peak;
                for (x, &v) in d.iter_mut().zip(dSmp.iter()) {
                    *x = (mix(*x as f64, v) * scale) as i32 as i16;
                }
            }
            Data::Bits8(d) => {
                for (v, &x) in dSmp.iter_mut().zip(d.iter()) {
                    let out = f.step(*v);
                    *v = out;
                    let outAbs = mix(x as f64, out).abs();
                    if outAbs > peak {
                        peak = outAbs;
                    }
                }

                let scale = i8::MAX as f64 / peak;
                for (x, &v) in d.iter_mut().zip(dSmp.iter()) {
                    *x = (mix(*x as f64, v) * scale) as i32 as i8;
                }
            }
        }
    }

    fixSample(s);
    resumeAudio();

    writeSample(FORCE_SAMPLE_REDRAW);
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn pbSfxAddBass() {
    addFiltered(false);
}

#[no_mangle]
pub unsafe extern "C" fn pbSfxAddTreble() {
    addFiltered(true);
}

#[no_mangle]
pub unsafe extern "C" fn pbSfxSetAmp() {
    let s = getCurSample();
    if s.is_null() || (*s).dataPtr.is_null() {
        return;
    }

    let Some((x1, x2)) = range(s) else { return };
    let len = x2 - x1;

    let Some(amp) = askNumber(1, c"Change sample amplitude (in percentage, 0..999):", lastAmp, 3) else { return };
    lastAmp = amp;

    fillSampleUndo(KEEP_SAMPLE_MARK);

    pauseAudio();
    unfixSample(s);

    let mul = ((1u32 << 22) as f64 * (lastAmp as f64 / 100.0)).round() as i32 as i64;

    match data(s, x1, len) {
        Data::Bits16(d) => {
            for x in d.iter_mut() {
                let sample = ((*x as i64 * mul) >> 22) as i32;
                *x = sample.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            }
        }
        Data::Bits8(d) => {
            for x in d.iter_mut() {
                let sample = ((*x as i64 * mul) >> 22) as i32;
                *x = sample.clamp(i8::MIN as i32, i8::MAX as i32) as i8;
            }
        }
    }

    fixSample(s);
    resumeAudio();

    writeSample(FORCE_SAMPLE_REDRAW);
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn pbSfxUndo() {
    if !sampleUndo.filled || sampleUndo.undoInstr != editor.curInstr || sampleUndo.undoSmp != editor.curSmp {
        return;
    }

    let s = getCurSample();
    if s.is_null() || (*s).dataPtr.is_null() {
        return;
    }

    pauseAudio();

    freeSmpData(s);
    (*s).flags = sampleUndo.flags;
    (*s).length = sampleUndo.length as i32;
    (*s).loopStart = sampleUndo.loopStart as i32;
    (*s).loopLength = sampleUndo.loopLength as i32;

    if allocateSmpData(s, (*s).length, (*s).flags & SAMPLE_16BIT != 0) {
        if let Some(d) = &sampleUndo.data {
            std::ptr::copy_nonoverlapping(d.as_ptr(), (*s).dataPtr as *mut u8, d.len());
        }

        fixSample(s);
        resumeAudio();
        setSongModifiedFlag();
    } else {
        resumeAudio();
        message(c"Not enough memory!");
    }

    let oldRx1 = smpEd_Rx1;
    let oldRx2 = smpEd_Rx2;

    updateSampleEditorSample();

    if sampleUndo.keepSampleMark && oldRx1 < oldRx2 {
        smpEd_Rx1 = oldRx1;
        smpEd_Rx2 = oldRx2;
        writeSample(DONT_FORCE_SAMPLE_REDRAW); // redraw sample mark only
    }

    sampleUndo.keepSampleMark = false;
    sampleUndo.filled = false;
}

#[no_mangle]
pub unsafe extern "C" fn hideSampleEffectsScreen() {
    ui.sampleEditorEffectsShown = false;

    hideCheckBox(CB_SAMPFX_NORMALIZATION);
    for id in EFFECTS_BUTTONS {
        hidePushButton(id);
    }

    drawFramework(0, 346, 115, 54, FRAMEWORK_TYPE1);
    drawFramework(115, 346, 133, 54, FRAMEWORK_TYPE1);
    drawFramework(248, 346, 49, 54, FRAMEWORK_TYPE1);
    drawFramework(297, 346, 56, 54, FRAMEWORK_TYPE1);

    for id in SAMPLE_EDITOR_BUTTONS {
        showPushButton(id);
    }

    drawFramework(2, 366, 34, 15, FRAMEWORK_TYPE2);
    textOutShadow(5, 352, PAL_FORGRND, PAL_DSKTOP2, c"Play:".as_ptr());
    updateSampleEditor();
}

#[no_mangle]
pub unsafe extern "C" fn pbEffects() {
    for id in SAMPLE_EDITOR_BUTTONS {
        hidePushButton(id);
    }

    drawFramework(0, 346, 116, 54, FRAMEWORK_TYPE1);
    drawFramework(116, 346, 114, 54, FRAMEWORK_TYPE1);
    drawFramework(230, 346, 67, 54, FRAMEWORK_TYPE1);
    drawFramework(297, 346, 56, 54, FRAMEWORK_TYPE1);

    checkBoxes[CB_SAMPFX_NORMALIZATION as usize].checked = normalization;
    showCheckBox(CB_SAMPFX_NORMALIZATION);
    for id in EFFECTS_BUTTONS {
        showPushButton(id);
    }

    textOutShadow(4, 352, PAL_FORGRND, PAL_DSKTOP2, c"Cycles:".as_ptr());
    drawSampleCycles();

    textOutShadow(121, 352, PAL_FORGRND, PAL_DSKTOP2, c"Reson.:".as_ptr());
    drawFilterResonance();

    textOutShadow(135, 386, PAL_FORGRND, PAL_DSKTOP2, c"Normalization".as_ptr());

    textOutShadow(235, 352, PAL_FORGRND, PAL_DSKTOP2, c"Bass".as_ptr());
    textOutShadow(235, 369, PAL_FORGRND, PAL_DSKTOP2, c"Treb.".as_ptr());

    ui.sampleEditorEffectsShown = true;
}

/// The statics the panel shows (the C sample editor draws the panel with
/// these, so the test runs the reference side with the C's values).
#[cfg(test)]
pub(crate) unsafe fn test_display() -> (bool, i32, i32) {
    (normalization, smpCycles, filterResonance)
}

#[cfg(test)]
pub(crate) unsafe fn test_set_display(d: (bool, i32, i32)) {
    (normalization, smpCycles, filterResonance) = d;
}

/// The statics as text (same format as the reference group's ref_smpfxDump()).
#[cfg(test)]
pub(crate) unsafe fn test_dump() -> String {
    let u = &sampleUndo;
    let mut h: u32 = 0;
    if let Some(d) = &u.data {
        for &b in d {
            h = h.wrapping_mul(31).wrapping_add(b as u32);
        }
    }
    format!(
        "norm={} type={} lp={} hp={} reso={} cycles={} wave={} amp={} undo={} {} {} {} {} {} {} {} {:08x}",
        normalization as u8,
        lastFilterType,
        lastLpCutoff,
        lastHpCutoff,
        filterResonance,
        smpCycles,
        lastWaveLength,
        lastAmp,
        u.filled as u8,
        u.keepSampleMark as u8,
        u.flags,
        u.undoInstr,
        u.undoSmp,
        u.length,
        u.loopStart,
        u.loopLength,
        h
    )
}
