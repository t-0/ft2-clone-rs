//! The sample editor (port of `ft2_sample_ed.c`): sample data allocation and
//! the mixer's interpolation fix-ups (`fixSample()`/`unfixSample()`), the
//! waveform view (zoom, scroll, range marking, loop pins, playback position
//! line), drawing sample data with the mouse, cut/copy/paste/crop (on
//! threads), X-Fade, loop type and bit depth, minimize, the loop buttons, the
//! extension screen (backwards, sign/byte swap, DC fix, copy/exchange) and
//! saving a range.
//!
//! Differences from the C (see C_BUGS.md):
//! - pasting over a marked range moved the loop points by the copied length
//!   plus the range length instead of minus it (shifting the loop or
//!   disabling it);
//! - a copy or cut of part of a sample kept the "whole sample was copied"
//!   flag of an earlier whole-sample copy, so pasting into an empty sample
//!   gave it the earlier sample's length with the new, shorter data (written
//!   past the allocation);
//! - the threads' error paths (out of memory, "Not enough room in sample!")
//!   left the busy mouse pointer on; 16-bit conversion's also left audio
//!   paused.

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_void, CStr};
use std::ptr::{addr_of, addr_of_mut, null_mut, read_volatile, write_volatile};

use crate::ft2_audio::{lockMixerCallback, pauseAudio, resumeAudio, unlockMixerCallback};
use crate::ft2_config::config;
use crate::ft2_diskop::{changeFilenameExt, cp850ToUnichar, createFileOverwriteText, fileExistsAnsi};
use crate::ft2_draw::{
    charOutBg, charOutShadow, drawFramework, hLine, hexOutBg, textOutShadow, FRAMEWORK_TYPE1, PAL_BCKGRND, PAL_DESKTOP,
    PAL_DSKTOP2, PAL_FORGRND, SCREEN_H, SCREEN_W,
};
use crate::ft2_inst_ed::{hideInstEditor, updateNewSample};
use crate::ft2_keyboard::keyb;
use crate::ft2_mouse::{mouse, mouseAnimOn, setMouseBusy, OBJECT_SMPDATA};
use crate::ft2_palette::PAL_PATTEXT;
use crate::ft2_pattern_ed::{exitPatternEditorExtended, hidePatternEditor, showPatternEditor};
use crate::ft2_replayer::{
    allocateInstr, freeSample, instr, playRange, playSample, setSongModifiedFlag, Sample, LOOP_DISABLED, LOOP_FORWARD,
    LOOP_PINGPONG, SAMPLE_16BIT,
};
use crate::ft2_smpfx::{hideSampleEffectsScreen, pbEffects};
use crate::ft2_structs::{cursor, editor, ui, Unichar};

use crate::ft2_video::{
    getSpritePosX, hideSprite, setLeftLoopPinState, setRightLoopPinState, setSpritePos, video, SPRITE_LEFT_LOOP_PIN,
    SPRITE_RIGHT_LOOP_PIN,
};
use crate::loaders::common::MAX_SAMPLE_LEN;
use crate::mixer::ft2_mix::{MAX_LEFT_TAPS, MAX_RIGHT_TAPS, MAX_TAPS};
use crate::savers::sample::saveSample;
use crate::scopes::ft2_scopes::{drawScopeFramework, getSamplePositionFromScopes, lastChInstr};
use crate::widgets::gui::{hideTopScreen, showTopScreen, DONT_RESTORE_SCREENS, FRAMEWORK_TYPE2};
use crate::widgets::pushbuttons::{hidePushButton, showPushButton};
use crate::widgets::radiobuttons::{
    hideRadioButtonGroup, radioButtons, showRadioButtonGroup, uncheckRadioButtonGroup, RADIOBUTTON_CHECKED,
};
use crate::widgets::scrollbars::{hideScrollBar, setScrollBarEnd, setScrollBarPageLength, setScrollBarPos, showScrollBar, SB_SAMP_SCROLL};
use crate::widgets::sysreqs::{inputBox, okBox, okBoxThreadSafe};

/// Widget IDs (ft2_pushbuttons.h, ft2_radiobuttons.h)
pub mod ids {
    pub const PB_SAMP_SCROLL_LEFT: u16 = 119;
    #[allow(dead_code)] // (checked against the C in the layout test)
    pub const PB_SAMP_SCROLL_RIGHT: u16 = 120;
    /// the sample editor's buttons are PB_SAMP_SCROLL_LEFT..=PB_SAMP_REPLEN_DOWN
    /// (the effects screen's PB_SAMPFX_* follow)
    pub const PB_SAMP_REPLEN_DOWN: u16 = 145;
    #[allow(dead_code)] // (checked against the C in the layout test)
    pub const PB_SAMP_EXIT: u16 = 139;
    /// the extension's: PB_SAMP_EXT_CLEAR_COPYBUF..=PB_SAMP_EXT_MIX_SAMPLE
    pub const PB_SAMP_EXT_CLEAR_COPYBUF: u16 = 164;
    pub const PB_SAMP_EXT_MIX_SAMPLE: u16 = 175;
    pub const RB_SAMPLE_NO_LOOP: u16 = 12;
    pub const RB_SAMPLE_FORWARD_LOOP: u16 = 13;
    pub const RB_SAMPLE_PINGPONG_LOOP: u16 = 14;
    pub const RB_SAMPLE_8BIT: u16 = 15;
    pub const RB_SAMPLE_16BIT: u16 = 16;
    pub const RB_GROUP_SAMPLE_LOOP: u16 = 105;
    pub const RB_GROUP_SAMPLE_DEPTH: u16 = 106;
}
use ids::*;

pub const SAMPLE_AREA_HEIGHT: i32 = 154;
pub const SAMPLE_AREA_WIDTH: i32 = 632;
pub const SAMPLE_AREA_Y_CENTER: i32 = 250;
pub const FORCE_SAMPLE_REDRAW: bool = true;
pub const DONT_FORCE_SAMPLE_REDRAW: bool = false;

pub const SMP_DAT_OFFSET: usize = (MAX_LEFT_TAPS * 2) + 1;
pub const SAMPLE_PAD_LENGTH: usize = SMP_DAT_OFFSET + (MAX_RIGHT_TAPS * 2);

const DONT_TRIGGER_CALLBACK: bool = false;
const SAVE_RANGE: bool = true;
const SMP_SAVE_MODE_RAW: u8 = 0;
const SMP_SAVE_MODE_IFF: u8 = 1;

/// `smpPtr_t`
#[repr(C)]
pub struct SmpPtr {
    pub origPtr: *mut i8,
    pub ptr: *mut i8,
}

extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn realloc(p: *mut c_void, size: usize) -> *mut c_void;
    fn free(p: *mut c_void);
}

const sharpNote1Char: [u8; 12] = *b"CCDDEFFGGAAB";
const sharpNote2Char: [u8; 12] = *b"-#-#--#-#-#-";
const flatNote1Char: [u8; 12] = *b"CDDEEFGGAABB";
const flatNote2Char: [u8; 12] = *b"-b-b--b-b-b-";

static mut smpEd_SysReqText: [c_char; 64] = [0; 64];
static mut smpCopyBuff: *mut i8 = null_mut();
static mut updateLoopsOnMouseUp: bool = false;
static mut writeSampleFlag: bool = false;
static mut smpCopyDidCopyWholeSample: bool = false;
static mut smpEd_OldSmpPosLine: i32 = -1;
static mut smpEd_ViewSize: i32 = 0;
static mut smpEd_ScrPos: i32 = 0;
static mut smpCopySize: i32 = 0;
static mut smpCopyBits: i32 = 0;
static mut old_Rx1: i32 = 0;
static mut old_Rx2: i32 = 0;
static mut old_ViewSize: i32 = 0;
static mut old_SmpScrPos: i32 = 0;
static mut lastMouseX: i32 = 0;
static mut lastMouseY: i32 = 0;
static mut lastDrawX: i32 = 0;
static mut lastDrawY: i32 = 0;
static mut mouseXOffs: i32 = 0;
static mut curSmpLoopStart: i32 = 0;
static mut curSmpLoopLength: i32 = 0;
static mut dScrPosScaled: f64 = 0.0;
static mut dPos2ScrMul: f64 = 0.0;
static mut dScr2SmpPosMul: f64 = 0.0;
static mut smpCopySample: Sample = unsafe { std::mem::zeroed() };

#[no_mangle]
pub static mut smpEd_Rx1: i32 = 0;
#[no_mangle]
pub static mut smpEd_Rx2: i32 = 0;

#[inline]
fn getLoopType(flags: u8) -> u8 {
    flags & (LOOP_FORWARD | LOOP_PINGPONG)
}

#[inline]
fn disableLoop(flags: &mut u8) {
    *flags &= !(LOOP_FORWARD | LOOP_PINGPONG);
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

/// C's SGN() (0 counts as positive).
#[inline]
fn sgn(x: i32) -> i32 {
    if x >= 0 {
        1
    } else {
        -1
    }
}

#[inline]
fn is16(s: &Sample) -> bool {
    s.flags & SAMPLE_16BIT != 0
}

#[inline]
unsafe fn setWriteSampleFlag() {
    write_volatile(addr_of_mut!(writeSampleFlag), true);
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

/// mouseAnimOn() and `f` on its own thread.
unsafe fn startThread(name: &str, f: unsafe fn()) {
    mouseAnimOn();
    if !spawn(name, f) {
        message(c"Couldn't create thread!");
    }
}

unsafe fn message(text: &CStr) {
    okBox(0, c"System message".as_ptr(), text.as_ptr(), None);
}

unsafe fn request(type_: i16, text: &CStr) -> i16 {
    okBox(type_, c"System request".as_ptr(), text.as_ptr(), None)
}

unsafe fn messageThreadSafe(text: &CStr) {
    okBoxThreadSafe(0, c"System message".as_ptr(), text.as_ptr(), None);
}

/* --------------------------- sample memory ----------------------------- */

/// The bytes to allocate for `length` bytes of data, computed in `int32_t`
/// like the C: a 16-bit sample near MAX_SAMPLE_LEN wraps to a negative
/// (huge) size, so its allocation fails instead of taking over 2 GB.
#[inline]
fn allocSize(length: i32) -> usize {
    length.wrapping_add(SAMPLE_PAD_LENGTH as i32) as isize as usize
}

/// Allocates sample data with padding for branchless interpolation.
#[no_mangle]
pub unsafe extern "C" fn allocateSmpData(s: *mut Sample, mut length: i32, sample16Bit: bool) -> bool {
    if sample16Bit {
        length <<= 1;
    }

    (*s).origDataPtr = malloc(allocSize(length)) as *mut i8;
    if (*s).origDataPtr.is_null() {
        (*s).dataPtr = null_mut();
        return false;
    }

    (*s).dataPtr = (*s).origDataPtr.add(SMP_DAT_OFFSET);
    true
}

#[no_mangle]
pub unsafe extern "C" fn allocateSmpDataPtr(sp: *mut SmpPtr, mut length: i32, sample16Bit: bool) -> bool {
    if sample16Bit {
        length <<= 1;
    }

    let newPtr = malloc(allocSize(length)) as *mut i8;
    if newPtr.is_null() {
        return false;
    }

    (*sp).origPtr = newPtr;
    (*sp).ptr = newPtr.add(SMP_DAT_OFFSET);
    true
}

/// Reallocates sample data with padding for branchless interpolation.
#[no_mangle]
pub unsafe extern "C" fn reallocateSmpData(s: *mut Sample, mut length: i32, sample16Bit: bool) -> bool {
    if (*s).origDataPtr.is_null() {
        return allocateSmpData(s, length, sample16Bit);
    }

    if sample16Bit {
        length <<= 1;
    }

    let newPtr = realloc((*s).origDataPtr as *mut c_void, allocSize(length)) as *mut i8;
    if newPtr.is_null() {
        return false;
    }

    (*s).origDataPtr = newPtr;
    (*s).dataPtr = newPtr.add(SMP_DAT_OFFSET);
    true
}

#[no_mangle]
pub unsafe extern "C" fn reallocateSmpDataPtr(sp: *mut SmpPtr, mut length: i32, sample16Bit: bool) -> bool {
    if (*sp).origPtr.is_null() {
        return allocateSmpDataPtr(sp, length, sample16Bit);
    }

    if sample16Bit {
        length <<= 1;
    }

    let newPtr = realloc((*sp).origPtr as *mut c_void, allocSize(length)) as *mut i8;
    if newPtr.is_null() {
        return false;
    }

    (*sp).origPtr = newPtr;
    (*sp).ptr = newPtr.add(SMP_DAT_OFFSET);
    true
}

#[no_mangle]
pub unsafe extern "C" fn setSmpDataPtr(s: *mut Sample, sp: *mut SmpPtr) {
    (*s).origDataPtr = (*sp).origPtr;
    (*s).dataPtr = (*sp).ptr;
}

#[no_mangle]
pub unsafe extern "C" fn freeSmpDataPtr(sp: *mut SmpPtr) {
    if !(*sp).origPtr.is_null() {
        free((*sp).origPtr as *mut c_void);
        (*sp).origPtr = null_mut();
    }

    (*sp).ptr = null_mut();
}

#[no_mangle]
pub unsafe extern "C" fn freeSmpData(s: *mut Sample) {
    if !(*s).origDataPtr.is_null() {
        free((*s).origDataPtr as *mut c_void);
        (*s).origDataPtr = null_mut();
    }

    (*s).dataPtr = null_mut();
    (*s).isFixed = false;
}

#[no_mangle]
pub unsafe extern "C" fn cloneSample(src: *mut Sample, dst: *mut Sample) -> bool {
    freeSmpData(dst);

    if src.is_null() {
        std::ptr::write_bytes(dst, 0, 1);
        return true;
    }

    *dst = *src;

    // zero out stuff that wasn't supposed to be cloned
    (*dst).origDataPtr = null_mut();
    (*dst).dataPtr = null_mut();
    (*dst).isFixed = false;
    (*dst).fixedPos = 0;

    // if source sample isn't empty, allocate room and copy it over (and fix it)
    if (*src).length > 0 && !(*src).dataPtr.is_null() {
        let sample16Bit = is16(&*src);
        let mut sp = SmpPtr { origPtr: null_mut(), ptr: null_mut() };
        if !allocateSmpDataPtr(&mut sp, (*src).length, sample16Bit) {
            (*dst).length = 0;
            return false;
        }

        setSmpDataPtr(dst, &mut sp);
        std::ptr::copy_nonoverlapping((*src).dataPtr, (*dst).dataPtr, ((*src).length << sample16Bit as i32) as usize);
        fixSample(dst);
    }

    true
}

#[no_mangle]
pub unsafe extern "C" fn getCurSample() -> *mut Sample {
    if editor.curInstr == 0 || instr[editor.curInstr as usize].is_null() {
        return null_mut();
    }

    addr_of_mut!((*instr[editor.curInstr as usize]).smp[editor.curSmp as usize])
}

/// The current sample, if it has data.
#[inline]
unsafe fn curSampleWithData() -> Option<&'static mut Sample> {
    let s = getCurSample();
    if s.is_null() || (*s).dataPtr.is_null() || (*s).length <= 0 {
        None
    } else {
        Some(&mut *s)
    }
}

#[no_mangle]
pub unsafe extern "C" fn sanitizeSample(s: *mut Sample) {
    if s.is_null() {
        return;
    }
    let s = &mut *s;

    // if a sample has both forward loop and pingpong loop set, it means pingpong loop (FT2 mixer behavior)
    if getLoopType(s.flags) == (LOOP_FORWARD | LOOP_PINGPONG) {
        s.flags &= !LOOP_FORWARD;
    }

    if s.volume > 64 {
        s.volume = 64;
    }

    s.relativeNote = clamp(s.relativeNote, -48, 71);
    s.length = clamp(s.length, 0, MAX_SAMPLE_LEN);

    if s.loopStart < 0 || s.loopLength <= 0 || s.loopStart.wrapping_add(s.loopLength) > s.length {
        s.loopStart = 0;
        s.loopLength = 0;
        disableLoop(&mut s.flags);
    }
}

/// Works on negative numbers.
#[inline]
fn myMod(a: i32, b: i32) -> i32 {
    let c = a % b;
    if c < 0 {
        c + b
    } else {
        c
    }
}

/// The sample point type (8- or 16-bit) for the fix-ups.
trait Point: Copy {
    fn to16(self) -> i16;
    fn from16(v: i16) -> Self;
}

impl Point for i8 {
    fn to16(self) -> i16 {
        self as i16
    }
    fn from16(v: i16) -> Self {
        v as i8
    }
}

impl Point for i16 {
    fn to16(self) -> i16 {
        self
    }
    fn from16(v: i16) -> Self {
        v
    }
}

/// fixSample() for one point type (`taps`: leftEdgeTapSamples8/16).
unsafe fn fixSampleT<T: Point>(s: &mut Sample, p: *mut T, taps: *mut T, loopType: u8, length: i32, loopStart: i32, loopLength: i32) {
    let loopEnd = loopStart + loopLength;
    let at = |i: i32| p.offset(i as isize);

    // All negative taps should be equal to the first sample point when at
    // sampling position #0 (on sample trigger), until an eventual loop cycle,
    // where we do a special left edge case with replaced tap data. The sample
    // pointer is offset and has allocated data before it, so this is safe.
    for i in 0..MAX_LEFT_TAPS as i32 {
        *at(i - MAX_LEFT_TAPS as i32) = *at(0);
    }

    if loopType == LOOP_DISABLED {
        for i in 0..MAX_RIGHT_TAPS as i32 {
            *at(length + i) = *at(length - 1);
        }

        s.fixedPos = 0; // this value is not used for non-looping samples, set to zero
        s.isFixed = false; // no fixed samples inside actual sample data
        return;
    }

    s.fixedPos = loopEnd;
    s.isFixed = true;

    let tap = |i: i32| taps.offset(MAX_LEFT_TAPS as isize + i as isize);

    if loopType == LOOP_FORWARD {
        // left edge (we need MAX_TAPS amount of taps starting from the center tap)
        for i in -(MAX_LEFT_TAPS as i32)..MAX_TAPS as i32 {
            *tap(i) = *at(loopStart + myMod(i, loopLength));
        }

        // right edge (change actual sample data since data after loop is never used)
        let mut pos = loopStart;
        for i in 0..MAX_RIGHT_TAPS as i32 {
            s.fixedSmp[i as usize] = (*at(loopEnd + i)).to16();
            *at(loopEnd + i) = *at(pos);

            pos += 1;
            if pos >= loopEnd {
                pos -= loopLength;
            }
        }
        return;
    }

    // pingpong loop: one step of the bouncing position
    let bounce = |pos: &mut i32, backwards: &mut bool| {
        if *backwards {
            if *pos < loopStart {
                *pos = loopStart;
                *backwards = false;
            }
        } else if *pos >= loopEnd {
            *pos = loopEnd - 1;
            *backwards = true;
        }
    };
    let advance = |pos: &mut i32, backwards: bool| {
        if backwards {
            *pos -= 1;
        } else {
            *pos += 1;
        }
    };

    // left edge (positive taps, we need MAX_TAPS amount of taps starting from the center tap)
    let mut pos = loopStart;
    let mut backwards = false;
    for i in 0..MAX_TAPS as i32 {
        bounce(&mut pos, &mut backwards);
        *tap(i) = *at(pos);
        advance(&mut pos, backwards);
    }

    // left edge (negative taps)
    for i in 0..MAX_LEFT_TAPS as i32 {
        *tap(-1 - i) = *tap(1 + i);
    }

    // right edge (change actual sample data since data after loop is never used)
    pos = loopEnd - 1;
    backwards = true;
    for i in 0..MAX_RIGHT_TAPS as i32 {
        bounce(&mut pos, &mut backwards);
        s.fixedSmp[i as usize] = (*at(loopEnd + i)).to16();
        *at(loopEnd + i) = *at(pos);
        advance(&mut pos, backwards);
    }
}

/// Modifies samples before index 0, and after loop/end (for branchless mixer interpolation).
#[no_mangle]
pub unsafe extern "C" fn fixSample(s: *mut Sample) {
    let s = &mut *s;
    if s.dataPtr.is_null() || s.length <= 0 {
        s.isFixed = false;
        s.fixedPos = 0;
        return; // empty sample
    }

    let mut loopType = getLoopType(s.flags);
    let mut loopStart = s.loopStart;
    let mut loopLength = s.loopLength;

    // treat loop as disabled if loopLen == 0 (FT2 does this)
    if loopType != 0 && loopLength <= 0 {
        loopType = 0;
        loopStart = 0;
        loopLength = 0;
    }

    let length = s.length;
    if is16(s) {
        let taps = s.leftEdgeTapSamples16.as_mut_ptr();
        fixSampleT(s, s.dataPtr as *mut i16, taps, loopType, length, loopStart, loopLength);
    } else {
        let taps = s.leftEdgeTapSamples8.as_mut_ptr();
        fixSampleT(s, s.dataPtr, taps, loopType, length, loopStart, loopLength);
    }
}

/// Restores interpolation tap samples after loop/end.
#[no_mangle]
pub unsafe extern "C" fn unfixSample(s: *mut Sample) {
    let s = &mut *s;
    if s.dataPtr.is_null() || !s.isFixed {
        return; // empty sample or not fixed (f.ex. no loop)
    }

    if is16(s) {
        let p = (s.dataPtr as *mut i16).offset(s.fixedPos as isize);
        for (i, &v) in s.fixedSmp.iter().take(MAX_RIGHT_TAPS).enumerate() {
            *p.add(i) = v;
        }
    } else {
        let p = s.dataPtr.offset(s.fixedPos as isize);
        for (i, &v) in s.fixedSmp.iter().take(MAX_RIGHT_TAPS).enumerate() {
            *p.add(i) = v as i8;
        }
    }

    s.isFixed = false;
}

#[no_mangle]
pub unsafe extern "C" fn getSampleValue(smpData: *mut i8, position: i32, sample16Bit: bool) -> f64 {
    if smpData.is_null() {
        return 0.0;
    }

    if sample16Bit {
        (smpData.offset((position << 1) as isize) as *mut i16).read_unaligned() as f64
    } else {
        *smpData.offset(position as isize) as f64
    }
}

#[no_mangle]
pub unsafe extern "C" fn putSampleValue(smpData: *mut i8, position: i32, dSample: f64, sample16Bit: bool) {
    let sample = dSample.round() as i32;

    if sample16Bit {
        let v = clamp(sample, i16::MIN as i32, i16::MAX as i32) as i16;
        (smpData.offset((position << 1) as isize) as *mut i16).write_unaligned(v);
    } else {
        *smpData.offset(position as isize) = clamp(sample, i8::MIN as i32, i8::MAX as i32) as i8;
    }
}

#[no_mangle]
pub unsafe extern "C" fn clearCopyBuffer() {
    if !smpCopyBuff.is_null() {
        free(smpCopyBuff as *mut c_void);
        smpCopyBuff = null_mut();
    }

    smpCopySize = 0;
    smpCopyBits = 8;
    smpCopyDidCopyWholeSample = false;
}

#[no_mangle]
pub unsafe extern "C" fn getSampleRangeStart() -> i32 {
    smpEd_Rx1
}

#[no_mangle]
pub unsafe extern "C" fn getSampleRangeEnd() -> i32 {
    smpEd_Rx2
}

#[no_mangle]
pub unsafe extern "C" fn getSampleRangeLength() -> i32 {
    smpEd_Rx2.wrapping_sub(smpEd_Rx1)
}

/* ------------------------------ the view ------------------------------- */

/// For smpPos2Scr() / scr2SmpPos().
unsafe fn updateViewSize() {
    dPos2ScrMul = if smpEd_ViewSize == 0 { 1.0 } else { SAMPLE_AREA_WIDTH as f64 / smpEd_ViewSize as f64 };
    dScr2SmpPosMul = smpEd_ViewSize as f64 * (1.0 / SAMPLE_AREA_WIDTH as f64);
}

unsafe fn updateScrPos() {
    dScrPosScaled = (smpEd_ScrPos as f64 * dPos2ScrMul).floor();
}

/// Sample pos -> screen x pos (if outside of visible area, will return <0 or >=SCREEN_W).
unsafe fn smpPos2Scr(mut pos: i32) -> i32 {
    if smpEd_ViewSize <= 0 {
        return -1;
    }

    let s = getCurSample();
    if s.is_null() {
        return -1;
    }

    if pos > (*s).length {
        pos = (*s).length;
    }

    let mut dPos = (pos as f64 * dPos2ScrMul) + 0.5; // pre-rounding bias is needed here
    dPos -= dScrPosScaled;

    // this is important, or else the result can mess up in some cases
    clamp(dPos, i32::MIN as f64, i32::MAX as f64) as i32
}

/// Screen x pos -> sample pos.
unsafe fn scr2SmpPos(mut x: i32) -> i32 {
    if smpEd_ViewSize <= 0 {
        return 0;
    }

    let s = getCurSample();
    if s.is_null() {
        return 0;
    }

    if x < 0 {
        x = 0;
    }

    let dPos = (dScrPosScaled + x as f64) * dScr2SmpPosMul;

    (dPos as i32).min((*s).length)
}

unsafe fn hideLoopPinSprites() {
    hideSprite(SPRITE_LEFT_LOOP_PIN);
    hideSprite(SPRITE_RIGHT_LOOP_PIN);
}

unsafe fn fixLoopGadgets() {
    if !ui.sampleEditorShown {
        hideLoopPinSprites();
        return;
    }

    let s = getCurSample();
    let showLoopPins =
        !(s.is_null() || (*s).dataPtr.is_null() || (*s).length <= 0 || getLoopType((*s).flags) == LOOP_DISABLED);

    // draw Repeat/Replen. numbers
    hexOutBg(536, 375, PAL_FORGRND, PAL_DESKTOP, curSmpLoopStart as u32, 8);
    hexOutBg(536, 387, PAL_FORGRND, PAL_DESKTOP, curSmpLoopLength as u32, 8);

    if !showLoopPins {
        hideLoopPinSprites();
        return;
    }

    // draw sample loop points
    let loopStart = smpPos2Scr(curSmpLoopStart);
    let loopEnd = smpPos2Scr(curSmpLoopStart.wrapping_add(curSmpLoopLength));

    // do -8 test because part of the loop sprite sticks out on the left/right
    if (-8..=SAMPLE_AREA_WIDTH + 8).contains(&loopStart) {
        setSpritePos(SPRITE_LEFT_LOOP_PIN, (loopStart - 8) as i16 as i32, 174);
    } else {
        hideSprite(SPRITE_LEFT_LOOP_PIN);
    }

    if (-8..=SAMPLE_AREA_WIDTH + 8).contains(&loopEnd) {
        setSpritePos(SPRITE_RIGHT_LOOP_PIN, (loopEnd - 8) as i16 as i32, 174);
    } else {
        hideSprite(SPRITE_RIGHT_LOOP_PIN);
    }
}

unsafe fn fixSampleScrollbar() {
    if getCurSample().is_null() {
        setScrollBarPageLength(SB_SAMP_SCROLL, 0);
        setScrollBarEnd(SB_SAMP_SCROLL, 0);
        setScrollBarPos(SB_SAMP_SCROLL, 0, DONT_TRIGGER_CALLBACK);
        return;
    }

    setScrollBarPageLength(SB_SAMP_SCROLL, smpEd_ViewSize as u32);
    setScrollBarEnd(SB_SAMP_SCROLL, (*instr[editor.curInstr as usize]).smp[editor.curSmp as usize].length as u32);
    setScrollBarPos(SB_SAMP_SCROLL, smpEd_ScrPos as u32, DONT_TRIGGER_CALLBACK);
}

/// A new copy buffer of `size` points.
unsafe fn getCopyBuffer(mut size: i32, sample16Bit: bool) -> bool {
    if !smpCopyBuff.is_null() {
        free(smpCopyBuff as *mut c_void);
    }

    // (the C kept the flag of an earlier whole-sample copy: see sampCopyThread())
    smpCopyDidCopyWholeSample = false;

    if size > MAX_SAMPLE_LEN {
        size = MAX_SAMPLE_LEN;
    }

    smpCopyBuff = malloc((size << sample16Bit as i32) as isize as usize) as *mut i8;
    if smpCopyBuff.is_null() {
        smpCopySize = 0;
        return false;
    }

    smpCopySize = size;
    true
}

/* -------------------------- copy/exchange ------------------------------ */

unsafe fn copySampleThread() {
    pauseAudio();

    let src = if instr[editor.srcInstr as usize].is_null() {
        null_mut()
    } else {
        addr_of_mut!((*instr[editor.srcInstr as usize]).smp[editor.srcSmp as usize])
    };

    let ok = (!instr[editor.curInstr as usize].is_null() || allocateInstr(editor.curInstr as i16))
        && cloneSample(src, addr_of_mut!((*instr[editor.curInstr as usize]).smp[editor.curSmp as usize]));

    resumeAudio();

    if !ok {
        messageThreadSafe(c"Not enough memory!");
        setMouseBusy(false); // (the C left the busy pointer on)
        return;
    }

    write_volatile(addr_of_mut!(editor.updateCurSmp), true);
    setSongModifiedFlag();
    setMouseBusy(false);
}

/// Copy sample from srcInstr->srcSmp to curInstr->curSmp.
#[no_mangle]
pub unsafe extern "C" fn copySmp() {
    if editor.curInstr == 0 || (editor.curInstr == editor.srcInstr && editor.curSmp == editor.srcSmp) {
        return;
    }

    startThread("copy sample thread", copySampleThread);
}

/// dstSmp <-> srcSmp (of the current instrument)
#[no_mangle]
pub unsafe extern "C" fn xchgSmp() {
    if editor.curInstr == 0
        || (editor.curInstr == editor.srcInstr && editor.curSmp == editor.srcSmp)
        || instr[editor.curInstr as usize].is_null()
    {
        return;
    }

    let ins = instr[editor.curInstr as usize];

    lockMixerCallback();
    (*ins).smp.swap(editor.srcSmp as usize, editor.curSmp as usize);
    unlockMixerCallback();

    updateNewSample();
    setSongModifiedFlag();
}

/* ---------------------------- the waveform ----------------------------- */

#[inline]
unsafe fn palette(idx: u32) -> u32 {
    // (idx is a palette index read back from the screen: always in range here)
    video.palette.get(idx as usize).copied().unwrap_or(0)
}

unsafe fn writeRange() {
    // very first sample (rx1=0,rx2=0) is the "no range" special case
    if !ui.sampleEditorShown || smpEd_ViewSize == 0 || (smpEd_Rx1 == 0 && smpEd_Rx2 == 0) {
        return;
    }

    // test if range is outside of view (passed it by scrolling)
    let start = smpPos2Scr(smpEd_Rx1);
    if start >= SAMPLE_AREA_WIDTH {
        return;
    }

    // test if range is outside of view (passed it by scrolling)
    let end = smpPos2Scr(smpEd_Rx2);
    if end < 0 {
        return;
    }

    let start = clamp(start, 0, SAMPLE_AREA_WIDTH - 1);
    let end = clamp(end, 0, SAMPLE_AREA_WIDTH - 1);
    let rangeLen = (end + 1) - start;

    let mut p = video.frameBuffer.add((174 * SCREEN_W) + start as usize);
    for _ in 0..SAMPLE_AREA_HEIGHT {
        for x in 0..rangeLen.max(0) as usize {
            // ">> 24" to get palette, XOR 2 to switch between mark/normal palette
            *p.add(x) = palette((*p.add(x) >> 24) ^ 2);
        }
        p = p.add(SCREEN_W);
    }
}

/// For the sample data viewer.
unsafe fn getScaledSample(s: &Sample, index: i32) -> i32 {
    let loopEnd = s.loopStart.wrapping_add(s.loopLength);

    if s.dataPtr.is_null() || index < 0 || index >= s.length {
        return 0;
    }

    // don't read fixed mixer interpolation samples, read the pristine ones instead
    let fixed = index >= s.fixedPos && index < s.fixedPos + MAX_RIGHT_TAPS as i32 && s.length > loopEnd && s.isFixed;

    let sample = if is16(s) {
        let tmp32 =
            if fixed { s.fixedSmp[(index - s.fixedPos) as usize] as i32 } else { *(s.dataPtr as *mut i16).add(index as usize) as i32 };
        ((tmp32 * SAMPLE_AREA_HEIGHT) >> 16) as i8
    } else {
        let tmp32 = if fixed { s.fixedSmp[(index - s.fixedPos) as usize] as i32 } else { *s.dataPtr.add(index as usize) as i32 };
        ((tmp32 * SAMPLE_AREA_HEIGHT) >> 8) as i8
    };

    SAMPLE_AREA_Y_CENTER - sample as i32
}

#[no_mangle]
pub unsafe extern "C" fn sampleLine(x1: i32, x2: i32, y1: i32, y2: i32) {
    let dx = x2 - x1;
    let ax = dx.abs() * 2;
    let sx = sgn(dx);
    let dy = y2 - y1;
    let ay = dy.abs() * 2;
    let sy = sgn(dy);
    let mut x = x1;
    let mut y = y1;
    let pal1 = video.palette[PAL_DESKTOP as usize];
    let pal2 = video.palette[PAL_FORGRND as usize];
    let pixVal = video.palette[PAL_PATTEXT as usize];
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
        let mut d = ay - (ax >> 1);
        loop {
            plot(dst);
            if x == x2 {
                break;
            }
            if d >= 0 {
                d -= ax;
                dst = dst.offset(pitch);
            }
            x += sx;
            d += ay;
            dst = dst.offset(sx as isize);
        }
    } else {
        let mut d = ax - (ay >> 1);
        loop {
            plot(dst);
            if y == y2 {
                break;
            }
            if d >= 0 {
                d -= ay;
                dst = dst.offset(sx as isize);
            }
            y += sy;
            d += ax;
            dst = dst.offset(pitch);
        }
    }
}

/// The lowest and highest of `n` points.
unsafe fn getMinMax<T: Copy + Ord>(p: *const T, n: i32, init: (T, T)) -> (T, T) {
    let (mut minVal, mut maxVal) = init;
    for i in 0..n.max(0) as usize {
        let v = *p.add(i);
        if v < minVal {
            minVal = v;
        }
        if v > maxVal {
            maxVal = v;
        }
    }
    (minVal, maxVal)
}

/// For scanning sample data peaks where loopEnd+MAX_RIGHT_TAPS is within the
/// scan range (the fixed interpolation tap samples are read from fixedSmp).
unsafe fn getSpecialMinMax<T: Point + Ord>(s: &Sample, mut index: i32, scanEnd: i32, init: (T, T)) -> (T, T) {
    let p = s.dataPtr as *const T;
    let (mut minVal, mut maxVal) = init;

    // read samples before fixed samples (if needed)
    if index < s.fixedPos {
        (minVal, maxVal) = getMinMax(p.add(index as usize), s.fixedPos - index, init);
        index = s.fixedPos;
    }

    // read fixed samples (we are guaranteed to be within the fixed samples here)
    let tapIndex = index - s.fixedPos;
    let scanLength = MAX_RIGHT_TAPS as i32 - tapIndex;
    let tmpScanEnd = (index + scanLength).min(scanEnd);

    let mut t = tapIndex as usize;
    while index < tmpScanEnd {
        let v = T::from16(s.fixedSmp[t]);
        t += 1;
        if v < minVal {
            minVal = v;
        }
        if v > maxVal {
            maxVal = v;
        }
        index += 1;
    }

    // read samples after fixed samples (if needed)
    if index < scanEnd {
        let (min2, max2) = getMinMax(p.add(index as usize), scanEnd - index, init);
        if min2 < minVal {
            minVal = min2;
        }
        if max2 > maxVal {
            maxVal = max2;
        }
    }

    (minVal, maxVal)
}

/// The screen y of the lowest and highest point of `length` points.
unsafe fn getSampleDataPeak(s: &Sample, index: i32, length: i32) -> (i16, i16) {
    if length == 0 || s.dataPtr.is_null() || s.length <= 0 {
        return (SAMPLE_AREA_Y_CENTER as i16, SAMPLE_AREA_Y_CENTER as i16);
    }

    let scale16 = |v: i16| (SAMPLE_AREA_Y_CENTER - ((v as i32 * SAMPLE_AREA_HEIGHT) >> 16)) as i16;
    let scale8 = |v: i8| (SAMPLE_AREA_Y_CENTER - ((v as i32 * SAMPLE_AREA_HEIGHT) >> 8)) as i16;

    if s.isFixed && s.length > s.loopLength.wrapping_add(s.loopStart) {
        let scanEnd = index + length;

        // If the scan area includes the fixed samples (for branchless mixer
        // interpolation), scan the original non-touched samples when needed.
        let insideRange = index >= s.fixedPos && index < s.fixedPos + MAX_RIGHT_TAPS as i32;
        if insideRange || (index < s.fixedPos && scanEnd >= s.fixedPos) {
            return if is16(s) {
                let (min, max) = getSpecialMinMax::<i16>(s, index, scanEnd, (i16::MAX, i16::MIN));
                (scale16(min), scale16(max))
            } else {
                let (min, max) = getSpecialMinMax::<i8>(s, index, scanEnd, (i8::MAX, i8::MIN));
                (scale8(min), scale8(max))
            };
        }
    }

    if is16(s) {
        let (min, max) = getMinMax((s.dataPtr as *const i16).add(index as usize), length, (i16::MAX, i16::MIN));
        (scale16(min), scale16(max))
    } else {
        let (min, max) = getMinMax(s.dataPtr.add(index as usize) as *const i8, length, (i8::MAX, i8::MIN));
        (scale8(min), scale8(max))
    }
}

unsafe fn writeWaveform() {
    // clear sample data area
    std::ptr::write_bytes(video.frameBuffer.add(174 * SCREEN_W), 0, (SAMPLE_AREA_WIDTH * SAMPLE_AREA_HEIGHT) as usize);

    // draw center line
    hLine(0, SAMPLE_AREA_Y_CENTER as u16, SAMPLE_AREA_WIDTH as u16, PAL_DESKTOP);

    if instr[editor.curInstr as usize].is_null() || smpEd_ViewSize == 0 {
        return;
    }

    let s = &(*instr[editor.curInstr as usize]).smp[editor.curSmp as usize];
    if s.dataPtr.is_null() || s.length <= 0 {
        return;
    }

    if smpEd_ViewSize <= SAMPLE_AREA_WIDTH {
        // zoomed in (or 1:1)
        for x in 0..=SAMPLE_AREA_WIDTH {
            let currSmpPos = scr2SmpPos(x).min(s.length - 1);
            let nextSmpPos = scr2SmpPos(x + 1).min(s.length - 1);

            let x1 = clamp(smpPos2Scr(currSmpPos), 0, SAMPLE_AREA_WIDTH - 1);
            let mut x2 = clamp(smpPos2Scr(nextSmpPos), 0, SAMPLE_AREA_WIDTH - 1);
            let y1 = getScaledSample(s, currSmpPos);
            let y2 = getScaledSample(s, nextSmpPos);

            // kludge: sometimes the last point wouldn't reach the end of the sample window
            if x == SAMPLE_AREA_WIDTH {
                x2 = SAMPLE_AREA_WIDTH - 1;
            }

            sampleLine(x1, x2, y1, y2);
        }
    } else {
        // zoomed out
        let firstSamplePoint = getScaledSample(s, scr2SmpPos(0));

        let mut oldMin = firstSamplePoint;
        let mut oldMax = firstSamplePoint;

        for x in 0..SAMPLE_AREA_WIDTH {
            let smpIdx = scr2SmpPos(x);
            let mut smpNum = scr2SmpPos(x + 1) - smpIdx;

            // prevent look-up overflow (yes, this can happen near the end of the sample)
            if smpIdx + smpNum > s.length {
                smpNum = s.length - smpIdx;
            }

            if smpNum > 0 {
                let (min, max) = getSampleDataPeak(s, smpIdx, smpNum);
                let (min, max) = (min as i32, max as i32);

                if x != 0 {
                    if min > oldMax {
                        sampleLine(x - 1, x, oldMax, min);
                    }
                    if max < oldMin {
                        sampleLine(x - 1, x, oldMin, max);
                    }
                }

                sampleLine(x, x, max, min);

                oldMin = min;
                oldMax = max;
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn writeSample(forceSmpRedraw: bool) {
    // update sample loop points for visuals
    let s = if instr[editor.curInstr as usize].is_null() {
        &(*instr[0]).smp[0]
    } else {
        &(*instr[editor.curInstr as usize]).smp[editor.curSmp as usize]
    };

    curSmpLoopStart = s.loopStart;
    curSmpLoopLength = s.loopLength;

    // exchange range variables if x1 is after x2
    if smpEd_Rx1 > smpEd_Rx2 {
        std::mem::swap(&mut smpEd_Rx1, &mut smpEd_Rx2);
    }

    // clamp range
    smpEd_Rx1 = clamp(smpEd_Rx1, 0, s.length);
    smpEd_Rx2 = clamp(smpEd_Rx2, 0, s.length);

    // sanitize sample scroll position
    if smpEd_ScrPos.wrapping_add(smpEd_ViewSize) > s.length {
        smpEd_ScrPos = s.length.wrapping_sub(smpEd_ViewSize);
        updateScrPos();
    }

    if smpEd_ScrPos < 0 {
        smpEd_ScrPos = 0;
        updateScrPos();

        if smpEd_ViewSize > s.length {
            smpEd_ViewSize = s.length;
            updateViewSize();
        }
    }

    // handle updating
    if ui.sampleEditorShown {
        // check if we need to redraw sample data
        if forceSmpRedraw || old_SmpScrPos != smpEd_ScrPos || old_ViewSize != smpEd_ViewSize {
            writeWaveform();

            old_SmpScrPos = smpEd_ScrPos;
            old_ViewSize = smpEd_ViewSize;

            writeRange(); // range was overwritten, draw it again

            smpEd_OldSmpPosLine = -1;

            old_Rx1 = smpEd_Rx1;
            old_Rx2 = smpEd_Rx2;
        }

        // check if we need to write new range
        if old_Rx1 != smpEd_Rx1 || old_Rx2 != smpEd_Rx2 {
            let (tmpRx1, tmpRx2) = (smpEd_Rx1, smpEd_Rx2);

            // remove old range
            smpEd_Rx1 = old_Rx1;
            smpEd_Rx2 = old_Rx2;
            writeRange();

            // write new range
            smpEd_Rx1 = tmpRx1;
            smpEd_Rx2 = tmpRx2;
            writeRange();

            old_Rx1 = smpEd_Rx1;
            old_Rx2 = smpEd_Rx2;
        }

        fixLoopGadgets();
        fixSampleScrollbar();
    }

    updateSampleEditor();
}

unsafe fn setSampleRange(start: i32, end: i32) {
    if instr[editor.curInstr as usize].is_null() {
        smpEd_Rx1 = 0;
        smpEd_Rx2 = 0;
        return;
    }

    smpEd_Rx1 = scr2SmpPos(start.max(0));
    smpEd_Rx2 = scr2SmpPos(end.max(0));
}

#[no_mangle]
pub unsafe extern "C" fn updateSampleEditorSample() {
    smpEd_Rx1 = 0;
    smpEd_Rx2 = 0;

    smpEd_ScrPos = 0;
    updateScrPos();

    smpEd_ViewSize = if instr[editor.curInstr as usize].is_null() {
        0
    } else {
        (*instr[editor.curInstr as usize]).smp[editor.curSmp as usize].length
    };

    updateViewSize();

    writeSample(FORCE_SAMPLE_REDRAW);
}

#[no_mangle]
pub unsafe extern "C" fn updateSampleEditor() {
    if !ui.sampleEditorShown {
        return;
    }

    let (flags, sampleLength) = if instr[editor.curInstr as usize].is_null() {
        (0, 0)
    } else {
        let s = &(*instr[editor.curInstr as usize]).smp[editor.curSmp as usize];
        (s.flags, s.length)
    };

    // sample bit depth radio buttons
    uncheckRadioButtonGroup(RB_GROUP_SAMPLE_DEPTH);
    let depth = if flags & SAMPLE_16BIT != 0 { RB_SAMPLE_16BIT } else { RB_SAMPLE_8BIT };
    radioButtons[depth as usize].state = RADIOBUTTON_CHECKED;
    showRadioButtonGroup(RB_GROUP_SAMPLE_DEPTH);

    // sample loop radio buttons
    uncheckRadioButtonGroup(RB_GROUP_SAMPLE_LOOP);
    let loop_ = match getLoopType(flags) {
        LOOP_DISABLED => RB_SAMPLE_NO_LOOP,
        LOOP_FORWARD => RB_SAMPLE_FORWARD_LOOP,
        _ => RB_SAMPLE_PINGPONG_LOOP,
    };
    radioButtons[loop_ as usize].state = RADIOBUTTON_CHECKED;
    showRadioButtonGroup(RB_GROUP_SAMPLE_LOOP);

    if !ui.sampleEditorEffectsShown {
        // draw sample play note
        let noteNr = (editor.smpEd_NoteNr as u32).wrapping_sub(1);
        let note = (noteNr % 12) as usize;
        let octave = noteNr / 12;

        let (c1, c2) = if config.ptnAcc == 0 {
            (sharpNote1Char[note], sharpNote2Char[note])
        } else {
            (flatNote1Char[note], flatNote2Char[note])
        };

        charOutBg(7, 369, PAL_FORGRND, PAL_BCKGRND, c1 as c_char);
        charOutBg(15, 369, PAL_FORGRND, PAL_BCKGRND, c2 as c_char);
        charOutBg(23, 369, PAL_FORGRND, PAL_BCKGRND, (b'0' as u32).wrapping_add(octave) as u8 as c_char);
    }

    // draw sample display/length
    hexOutBg(536, 350, PAL_FORGRND, PAL_DESKTOP, smpEd_ViewSize as u32, 8);
    hexOutBg(536, 362, PAL_FORGRND, PAL_DESKTOP, sampleLength as u32, 8);
}

#[no_mangle]
pub unsafe extern "C" fn sampPlayNoteUp() {
    if editor.smpEd_NoteNr < 96 {
        editor.smpEd_NoteNr += 1;
        updateSampleEditor();
    }
}

#[no_mangle]
pub unsafe extern "C" fn sampPlayNoteDown() {
    if editor.smpEd_NoteNr > 1 {
        editor.smpEd_NoteNr -= 1;
        updateSampleEditor();
    }
}

/// The current sample's length (0 without an instrument).
unsafe fn curSampleLength() -> i32 {
    if instr[editor.curInstr as usize].is_null() {
        0
    } else {
        (*instr[editor.curInstr as usize]).smp[editor.curSmp as usize].length
    }
}

#[no_mangle]
pub unsafe extern "C" fn scrollSampleDataLeft() {
    let sampleLen = curSampleLength();
    if smpEd_ViewSize == 0 || smpEd_ViewSize == sampleLen {
        return;
    }

    let scrollAmount = ((smpEd_ViewSize as u32 / 32) as i32).max(1);

    smpEd_ScrPos = smpEd_ScrPos.wrapping_sub(scrollAmount).max(0);
    updateScrPos();
}

#[no_mangle]
pub unsafe extern "C" fn scrollSampleDataRight() {
    let sampleLen = curSampleLength();
    if smpEd_ViewSize == 0 || smpEd_ViewSize == sampleLen {
        return;
    }

    let scrollAmount = ((smpEd_ViewSize as u32 / 32) as i32).max(1);

    smpEd_ScrPos = smpEd_ScrPos.wrapping_add(scrollAmount);
    if smpEd_ScrPos.wrapping_add(smpEd_ViewSize) > sampleLen {
        smpEd_ScrPos = sampleLen.wrapping_sub(smpEd_ViewSize);
    }

    updateScrPos();
}

#[no_mangle]
pub unsafe extern "C" fn scrollSampleData(pos: u32) {
    let sampleLen = curSampleLength();
    if smpEd_ViewSize == 0 || smpEd_ViewSize == sampleLen {
        return;
    }

    smpEd_ScrPos = pos as i32;
    updateScrPos();
}

#[no_mangle]
pub unsafe extern "C" fn sampPlayWave() {
    playSample(cursor.ch, editor.curInstr, editor.curSmp, editor.smpEd_NoteNr, 0, 0);
}

#[no_mangle]
pub unsafe extern "C" fn sampPlayDisplay() {
    playRange(cursor.ch, editor.curInstr, editor.curSmp, editor.smpEd_NoteNr, 0, 0, smpEd_ScrPos, smpEd_ViewSize);
}

#[no_mangle]
pub unsafe extern "C" fn sampPlayRange() {
    playRange(cursor.ch, editor.curInstr, editor.curSmp, editor.smpEd_NoteNr, 0, 0, smpEd_Rx1, smpEd_Rx2.wrapping_sub(smpEd_Rx1));
}

#[no_mangle]
pub unsafe extern "C" fn showRange() {
    if editor.curInstr == 0 || instr[editor.curInstr as usize].is_null() {
        return;
    }

    if (*instr[editor.curInstr as usize]).smp[editor.curSmp as usize].dataPtr.is_null() {
        return;
    }

    if smpEd_Rx1 < smpEd_Rx2 {
        smpEd_ViewSize = (smpEd_Rx2 - smpEd_Rx1).max(2);
        updateViewSize();

        smpEd_ScrPos = smpEd_Rx1;
        updateScrPos();
    } else {
        message(c"Cannot show empty range!");
    }
}

/// The current sample, if the instrument isn't 0 and the sample has data
/// (the zoom and range buttons' test).
unsafe fn curSampleForView() -> Option<&'static mut Sample> {
    if editor.curInstr == 0 || instr[editor.curInstr as usize].is_null() {
        return None;
    }

    let s = &mut (*instr[editor.curInstr as usize]).smp[editor.curSmp as usize];
    (!s.dataPtr.is_null()).then_some(s)
}

#[no_mangle]
pub unsafe extern "C" fn rangeAll() {
    if curSampleForView().is_none() {
        return;
    }

    smpEd_Rx1 = smpEd_ScrPos;
    smpEd_Rx2 = smpEd_ScrPos.wrapping_add(smpEd_ViewSize);
}

/// The zoom step's scroll adjustment for the mouse at `x`.
fn zoomScrollAdjust(x: i32, step: i32) -> i32 {
    let mut tmp32 = (x - (SAMPLE_AREA_WIDTH / 2)).wrapping_mul(step);
    tmp32 = tmp32.wrapping_add(SAMPLE_AREA_WIDTH / 4); // rounding bias
    tmp32 / (SAMPLE_AREA_WIDTH / 2)
}

unsafe fn zoomSampleDataIn(mut step: i32, x: i32) {
    let Some(s) = curSampleForView() else { return };

    if old_ViewSize <= 2 {
        return;
    }

    step = step.max(1);

    smpEd_ViewSize = old_ViewSize.wrapping_sub(step.wrapping_mul(2)).max(2);
    updateViewSize();

    step = step.wrapping_add(zoomScrollAdjust(x, step));

    let mut newScrPos64 = old_SmpScrPos as i64 + step as i64;
    if newScrPos64 + smpEd_ViewSize as i64 > s.length as i64 {
        newScrPos64 = s.length as i64 - smpEd_ViewSize as i64;
    }

    smpEd_ScrPos = newScrPos64 as u32 as i32;
    updateScrPos();
}

unsafe fn zoomSampleDataOut(mut step: i32, x: i32) {
    let Some(s) = curSampleForView() else { return };

    if old_ViewSize == s.length {
        return;
    }

    step = step.max(1);

    let newViewSize64 = old_ViewSize as i64 + step.wrapping_mul(2) as i64;
    if newViewSize64 > s.length as i64 {
        smpEd_ViewSize = s.length;
        smpEd_ScrPos = 0;
    } else {
        step = step.wrapping_add(zoomScrollAdjust(x, step));

        smpEd_ViewSize = (newViewSize64 & 0xFFFFFFFF) as i32;

        smpEd_ScrPos = old_SmpScrPos.wrapping_sub(step).max(0);
        if smpEd_ScrPos.wrapping_add(smpEd_ViewSize) > s.length {
            smpEd_ScrPos = s.length.wrapping_sub(smpEd_ViewSize);
        }
    }

    updateViewSize();
    updateScrPos();
}

#[no_mangle]
pub unsafe extern "C" fn mouseZoomSampleDataIn() {
    if curSampleForView().is_none() {
        return;
    }

    zoomSampleDataIn(old_ViewSize.wrapping_add(5) / 10, mouse.x);
}

#[no_mangle]
pub unsafe extern "C" fn mouseZoomSampleDataOut() {
    if curSampleForView().is_none() {
        return;
    }

    zoomSampleDataOut(old_ViewSize.wrapping_add(5) / 10, mouse.x);
}

#[no_mangle]
pub unsafe extern "C" fn zoomOut() {
    let Some(s) = curSampleForView() else { return };

    if old_ViewSize == s.length {
        return;
    }

    let tmp32 = old_ViewSize.wrapping_add(1) >> 1; // rounding bias

    smpEd_ScrPos = old_SmpScrPos.wrapping_sub(tmp32).max(0);

    smpEd_ViewSize = old_ViewSize.wrapping_mul(2);
    if smpEd_ViewSize < old_ViewSize {
        smpEd_ViewSize = s.length;
        smpEd_ScrPos = 0;
    } else if smpEd_ViewSize.wrapping_add(smpEd_ScrPos) > s.length {
        smpEd_ViewSize = s.length.wrapping_sub(smpEd_ScrPos);
    }

    updateViewSize();
    updateScrPos();
}

#[no_mangle]
pub unsafe extern "C" fn showAll() {
    let Some(s) = curSampleForView() else { return };

    smpEd_ScrPos = 0;
    updateScrPos();

    smpEd_ViewSize = s.length;
    updateViewSize();
}

#[no_mangle]
pub unsafe extern "C" fn saveRange() {
    if curSampleForView().is_none() {
        return;
    }

    if smpEd_Rx1 == smpEd_Rx2 {
        message(c"No range specified!");
        return;
    }

    let text = smpEd_SysReqText.as_mut_ptr();
    let maxLen = smpEd_SysReqText.len() as i32 - 1;
    *text = 0;
    if inputBox(1, c"Enter filename:".as_ptr(), text, maxLen as u16) != 1 {
        return;
    }

    if *text == 0 {
        message(c"Filename can't be empty!");
        return;
    }

    if *text as u8 == b'.' {
        message(c"The very first character in the filename can't be '.' (dot)!");
        return;
    }

    if CStr::from_ptr(text).to_bytes().iter().any(|c| b"\\/:*?\"<>|".contains(c)) {
        message(c"The filename can't contain the following characters: \\ / : * ? \" < > |");
        return;
    }

    let ext = match editor.sampleSaveMode {
        SMP_SAVE_MODE_RAW => c".raw",
        SMP_SAVE_MODE_IFF => c".iff",
        _ => c".wav",
    };
    changeFilenameExt(text, ext.as_ptr() as *mut c_char, maxLen);

    let filenameU = cp850ToUnichar(text) as *mut Unichar;
    if filenameU.is_null() {
        message(c"Not enough memory!");
        return;
    }

    if fileExistsAnsi(text) {
        let mut buf = [0 as c_char; 256];
        createFileOverwriteText(text, buf.as_mut_ptr());
        if okBox(2, c"System request".as_ptr(), buf.as_ptr(), None) != 1 {
            free(filenameU as *mut c_void); // (the C leaked it)
            return;
        }
    }

    saveSample(filenameU, SAVE_RANGE);
    free(filenameU as *mut c_void);
}

/* -------------------------- cut/copy/paste ----------------------------- */

/// Removes points r1..r2 (`cropMode`: the crop thread does the pausing,
/// fixing and messages).
unsafe fn cutRange(cropMode: bool, r1: i32, r2: i32) -> bool {
    let s = getCurSample();
    if s.is_null() {
        return false;
    }
    let s = &mut *s;

    let sample16Bit = is16(s);
    let sh = sample16Bit as i32;

    if !cropMode {
        if editor.curInstr == 0 || s.dataPtr.is_null() || s.length == 0 {
            return false;
        }

        pauseAudio();
        unfixSample(s);

        if config.smpCutToBuffer != 0 {
            if !getCopyBuffer(r2 - r1, sample16Bit) {
                fixSample(s);
                resumeAudio();

                messageThreadSafe(c"Not enough memory!");
                return false;
            }

            std::ptr::copy_nonoverlapping(s.dataPtr.add((r1 << sh) as usize), smpCopyBuff, ((r2 - r1) << sh) as usize);
            smpCopyBits = if sample16Bit { 16 } else { 8 };
        }
    }

    std::ptr::copy(s.dataPtr.add((r2 << sh) as usize), s.dataPtr.add((r1 << sh) as usize), ((s.length - r2) << sh) as usize);

    let length = s.length - r2 + r1;
    if length > 0 {
        if !reallocateSmpData(s, length, sample16Bit) {
            freeSample(editor.curInstr as i16, editor.curSmp as i16);
            write_volatile(addr_of_mut!(editor.updateCurSmp), true);

            if !cropMode {
                resumeAudio();
            }

            messageThreadSafe(c"Not enough memory!");
            return false;
        }

        s.length = length;

        let mut loopEnd = s.loopStart + s.loopLength;
        if s.loopStart > r1 {
            s.loopStart -= r2 - r1;
            if s.loopStart < r1 {
                s.loopStart = r1;
            }
        }

        if loopEnd > r1 {
            loopEnd -= r2 - r1;
            if loopEnd < r1 {
                loopEnd = r1;
            }
        }

        s.loopLength = (loopEnd - s.loopStart).max(0);

        if s.loopStart + s.loopLength > length {
            s.loopLength = length - s.loopStart;
        }

        if s.loopLength <= 0 {
            s.loopStart = 0;
            disableLoop(&mut s.flags);
        }

        if !cropMode {
            fixSample(s);
        }
    } else {
        freeSample(editor.curInstr as i16, editor.curSmp as i16);
        write_volatile(addr_of_mut!(editor.updateCurSmp), true);
    }

    if !cropMode {
        resumeAudio();
        setSongModifiedFlag();

        setMouseBusy(false);

        smpEd_Rx2 = r1;
        setWriteSampleFlag();
    }

    true
}

unsafe fn sampCutThread() {
    if !cutRange(false, smpEd_Rx1, smpEd_Rx2) {
        messageThreadSafe(c"Not enough memory! (Disable \"cut to buffer\")");
        setMouseBusy(false); // (the C left the busy pointer on)
    } else {
        setWriteSampleFlag();
    }
}

/// Whether there's a sample with data and a range to cut or copy.
unsafe fn canCutOrCopy() -> bool {
    let s = getCurSample();
    !(s.is_null() || (*s).dataPtr.is_null() || (*s).length <= 0 || smpEd_Rx2 == 0 || smpEd_Rx2 < smpEd_Rx1)
}

#[no_mangle]
pub unsafe extern "C" fn sampCut() {
    if canCutOrCopy() {
        startThread("sample cut thread", sampCutThread);
    }
}

unsafe fn sampCopyThread() {
    let s = &mut *getCurSample();
    let sample16Bit = is16(s);
    let sh = sample16Bit as i32;

    if !getCopyBuffer(smpEd_Rx2 - smpEd_Rx1, sample16Bit) {
        messageThreadSafe(c"Not enough memory!");
        setMouseBusy(false); // (the C left the busy pointer on)
        return;
    }

    unfixSample(s);
    std::ptr::copy_nonoverlapping(s.dataPtr.add((smpEd_Rx1 << sh) as usize), smpCopyBuff, ((smpEd_Rx2 - smpEd_Rx1) << sh) as usize);
    fixSample(s);

    setMouseBusy(false);

    // copy sample information (in case we paste over an empty sample)
    if smpEd_Rx1 == 0 && smpEd_Rx2 == s.length {
        smpCopySample = *s;
        smpCopyDidCopyWholeSample = true;
    }

    smpCopyBits = if sample16Bit { 16 } else { 8 };
}

#[no_mangle]
pub unsafe extern "C" fn sampCopy() {
    if canCutOrCopy() {
        startThread("sample copy thread", sampCopyThread);
    }
}

/// Replaces the sample with the copy buffer.
unsafe fn pasteOverwrite(s: &mut Sample) {
    let sample16Bit = smpCopyBits == 16;

    if !reallocateSmpData(s, smpCopySize, sample16Bit) {
        messageThreadSafe(c"Not enough memory!");
        setMouseBusy(false); // (the C left the busy pointer on)
        return;
    }

    pauseAudio();

    std::ptr::copy_nonoverlapping(smpCopyBuff, s.dataPtr, (smpCopySize << sample16Bit as i32) as usize);

    if smpCopyDidCopyWholeSample {
        let src = &smpCopySample;
        s.name = src.name;
        s.length = src.length;
        s.loopStart = src.loopStart;
        s.loopLength = src.loopLength;
        s.volume = src.volume;
        s.panning = src.panning;
        s.finetune = src.finetune;
        s.relativeNote = src.relativeNote;
        s.flags = src.flags;
    } else {
        s.name[0] = 0;
        s.length = smpCopySize;
        s.loopStart = 0;
        s.loopLength = 0;
        s.volume = 64;
        s.panning = 128;
        s.finetune = 0;
        s.relativeNote = 0;
        s.flags = if smpCopyBits == 16 { SAMPLE_16BIT } else { 0 };
    }

    s.isFixed = false;

    fixSample(s);
    resumeAudio();

    write_volatile(addr_of_mut!(editor.updateCurSmp), true);
    setSongModifiedFlag();
    setMouseBusy(false);
}

/// Copies the copy buffer into `dataPtr` at `offset`, converting it to the
/// destination's bit depth.
unsafe fn pasteCopiedData(dataPtr: *mut i8, offset: i32, length: i32, sample16Bit: bool) {
    let n = length as usize;
    if sample16Bit {
        // destination sample is 16-bits
        if smpCopyBits == 16 {
            std::ptr::copy_nonoverlapping(smpCopyBuff, dataPtr.add((offset << 1) as usize), n * 2);
        } else {
            let p = (dataPtr as *mut i16).add(offset as usize);
            for i in 0..n {
                p.add(i).write_unaligned((*smpCopyBuff.add(i) as i16) << 8);
            }
        }
    } else if smpCopyBits == 8 {
        // destination sample is 8-bits
        std::ptr::copy_nonoverlapping(smpCopyBuff, dataPtr.add(offset as usize), n);
    } else {
        let p = dataPtr.add(offset as usize);
        let src = smpCopyBuff as *const i16;
        for i in 0..n {
            *p.add(i) = (src.add(i).read_unaligned() >> 8) as i8;
        }
    }
}

unsafe fn sampPasteThread() {
    if instr[editor.curInstr as usize].is_null() && !allocateInstr(editor.curInstr as i16) {
        messageThreadSafe(c"Not enough memory!");
        setMouseBusy(false); // (the C left the busy pointer on)
        return;
    }

    let s = &mut *getCurSample();
    if smpEd_Rx2 == 0 || s.dataPtr.is_null() {
        pasteOverwrite(s);
        return;
    }

    let sample16Bit = is16(s);
    let sh = sample16Bit as i32;

    if s.length as i64 + smpCopySize as i64 > MAX_SAMPLE_LEN as i64 {
        messageThreadSafe(c"Not enough room in sample!");
        setMouseBusy(false); // (the C left the busy pointer on)
        return;
    }

    let (rx1, rx2) = (smpEd_Rx1, smpEd_Rx2);
    let newLength = s.length + smpCopySize - (rx2 - rx1);
    if newLength <= 0 {
        setMouseBusy(false); // (never: the copy buffer isn't empty)
        return;
    }

    if newLength > MAX_SAMPLE_LEN {
        messageThreadSafe(c"Not enough room in sample!");
        setMouseBusy(false); // (the C left the busy pointer on)
        return;
    }

    let mut sp = SmpPtr { origPtr: null_mut(), ptr: null_mut() };
    if !allocateSmpDataPtr(&mut sp, newLength, sample16Bit) {
        messageThreadSafe(c"Not enough memory!");
        setMouseBusy(false); // (the C left the busy pointer on)
        return;
    }

    pauseAudio();
    unfixSample(s);

    // paste left part of original sample
    if rx1 > 0 {
        std::ptr::copy_nonoverlapping(s.dataPtr, sp.ptr, (rx1 << sh) as usize);
    }

    // paste copied data
    pasteCopiedData(sp.ptr, rx1, smpCopySize, sample16Bit);

    // paste right part of original sample
    if rx2 < s.length {
        std::ptr::copy(s.dataPtr.add((rx2 << sh) as usize), sp.ptr.add(((rx1 + smpCopySize) << sh) as usize), ((s.length - rx2) << sh) as usize);
    }

    freeSmpData(s);
    setSmpDataPtr(s, &mut sp);

    // adjust loop points if necessary
    if rx2 - rx1 != smpCopySize {
        // (the C added the range length instead: smpCopySize - (smpEd_Rx1 - smpEd_Rx2))
        let loopAdjust = smpCopySize - (rx2 - rx1);

        if s.loopStart > rx2 {
            s.loopStart += loopAdjust;
            s.loopLength -= loopAdjust;
        }

        if s.loopStart + s.loopLength > rx2 {
            s.loopLength += loopAdjust;
        }

        if s.loopStart > newLength {
            s.loopStart = 0;
            s.loopLength = 0;
        }

        if s.loopStart + s.loopLength > newLength {
            s.loopLength = newLength - s.loopStart;
        }
    }

    s.length = newLength;

    fixSample(s);
    resumeAudio();

    setSongModifiedFlag();
    setMouseBusy(false);

    // set new range
    smpEd_Rx2 = rx1 + smpCopySize;

    setWriteSampleFlag();
}

#[no_mangle]
pub unsafe extern "C" fn sampPaste() {
    if editor.curInstr == 0 || smpEd_Rx2 < smpEd_Rx1 || smpCopyBuff.is_null() || smpCopySize == 0 {
        return;
    }

    if smpEd_Rx2 == 0 {
        // no sample data marked, overwrite sample with copy buffer
        let s = getCurSample();
        if !s.is_null()
            && !(*s).dataPtr.is_null()
            && (*s).length > 0
            && request(2, c"The current sample is not empty. Do you really want to overwrite it?") != 1
        {
            return;
        }
    }

    startThread("sample paste thread", sampPasteThread);
}

unsafe fn sampCropThread() {
    let s = &mut *getCurSample();

    let r1 = smpEd_Rx1;
    let r2 = smpEd_Rx2;

    pauseAudio();
    unfixSample(s);

    if !cutRange(true, 0, r1) || !cutRange(true, r2 - r1, s.length) {
        fixSample(s);
        resumeAudio();
        setMouseBusy(false); // (the C left the busy pointer on)
        return;
    }

    fixSample(s);
    resumeAudio();

    setSongModifiedFlag();
    setMouseBusy(false);

    smpEd_Rx1 = 0;
    smpEd_Rx2 = s.length;

    setWriteSampleFlag();
}

#[no_mangle]
pub unsafe extern "C" fn sampCrop() {
    let Some(s) = curSampleWithData() else { return };
    if smpEd_Rx1 == smpEd_Rx2 {
        return;
    }

    if smpEd_Rx1 == 0 && smpEd_Rx2 == s.length {
        return; // nothing to crop (the whole sample is marked)
    }

    startThread("sample crop thread", sampCropThread);
}

/* ------------------------------- X-Fade -------------------------------- */

/// The pingpong loop X-Fade around loop point `y1` (`d1` points each way).
unsafe fn xfadePingpong(s: &mut Sample, y1: i32, d1: i32, d2: i32, d3: i32, sample16Bit: bool) {
    let dD2Mul = 1.0 / d2 as f64;
    let dD3Mul = 1.0 / d3 as f64;

    pauseAudio();
    unfixSample(s);

    for i in 0..d1 {
        let aIdx = y1 - i - 1;
        let bIdx = y1 + i;
        let dI = i as f64;

        let dA = getSampleValue(s.dataPtr, aIdx, sample16Bit);
        let dB = getSampleValue(s.dataPtr, bIdx, sample16Bit);

        if i < d2 {
            let dS1 = 1.0 - (dI * dD2Mul);
            let dS2 = 2.0 - dS1;
            let dSample = (dA * dS2 + dB * dS1) / (dS1 + dS2);
            putSampleValue(s.dataPtr, aIdx, dSample, sample16Bit);
        }

        if i < d3 {
            let dS1 = 1.0 - (dI * dD3Mul);
            let dS2 = 2.0 - dS1;
            let dSample = (dB * dS2 + dA * dS1) / (dS1 + dS2);
            putSampleValue(s.dataPtr, bIdx, dSample, sample16Bit);
        }
    }

    fixSample(s);
    resumeAudio();
}

#[no_mangle]
pub unsafe extern "C" fn sampXFade() {
    let Some(s) = curSampleWithData() else { return };

    // check if the sample has the loop flag enabled
    if getLoopType(s.flags) == LOOP_DISABLED {
        message(c"X-Fade can only be used on a loop-enabled sample!");
        return;
    }

    // check if we selected a range
    if smpEd_Rx2 == 0 {
        message(c"No range selected! Make a small range that includes loop start or loop end.");
        return;
    }

    // check if we selected a valid range length
    if smpEd_Rx2 - smpEd_Rx1 <= 2 {
        message(c"Invalid range!");
        return;
    }

    let mut x1 = smpEd_Rx1;
    let mut x2 = smpEd_Rx2;

    let sample16Bit = is16(s);

    if getLoopType(s.flags) == LOOP_PINGPONG {
        let mut y1 = s.loopStart;
        if x1 <= y1 {
            // first loop point
            if x2 <= y1 || x2 >= s.loopStart + s.loopLength {
                message(c"Error: No loop point found inside marked data.");
                return;
            }
        } else {
            // last loop point
            y1 += s.loopLength;
            if x1 >= y1 || x2 <= y1 || x2 >= s.length {
                message(c"Error: No loop point found inside marked data.");
                return;
            }
        }

        let d1 = (y1 - x1).max(x2 - y1);
        let d2 = y1 - x1;
        let d3 = x2 - y1;

        if d1 < 1 || d2 < 1 || d3 < 1 {
            message(c"Invalid range! Try to mark more data.");
            return;
        }

        if y1 - d1 < 0 || y1 + d1 >= s.length {
            message(c"Not enough sample data outside loop!");
            return;
        }

        xfadePingpong(s, y1, d1, d2, d3, sample16Bit);
    } else {
        // forward loop
        if x1 > s.loopStart {
            x1 -= s.loopLength;
            x2 -= s.loopLength;
        }

        if x1 < 0 || x2 <= x1 || x2 >= s.length {
            message(c"Invalid range!");
            return;
        }

        let length = x2 - x1;

        let x = (length + 1) >> 1;
        let y1 = s.loopStart - x;
        let y2 = s.loopStart + s.loopLength - x;

        if y1 < 0 || y2 + length >= s.length {
            message(c"Not enough sample data outside loop!");
            return;
        }

        let d1 = length;
        let d2 = s.loopStart - y1;
        let d3 = length - d2;

        if y1 + length <= s.loopStart || d1 == 0 || d3 == 0 || d1 > s.loopLength {
            message(c"Invalid range!");
            return;
        }

        let dR = (s.loopStart - x) as f64 / length as f64;
        let dD1 = d1 as f64;
        let dD1Mul = 1.0 / d1 as f64;
        let dD2Mul = 1.0 / d2 as f64;
        let dD3Mul = 1.0 / d3 as f64;

        pauseAudio();
        unfixSample(s);

        for i in 0..length {
            let aIdx = y1 + i;
            let bIdx = y2 + i;
            let dI = i as f64;

            let dA = getSampleValue(s.dataPtr, aIdx, sample16Bit);
            let dB = getSampleValue(s.dataPtr, bIdx, sample16Bit);
            let dS2 = dI * dD1Mul;
            let dS1 = 1.0 - dS2;

            let (dC, dD) = if y1 + i < s.loopStart {
                let dS3 = 1.0 - (1.0 - dR) * dI * dD2Mul;
                let dS4 = dR * dI * dD2Mul;

                ((dA * dS3 + dB * dS4) / (dS3 + dS4), (dA * dS2 + dB * dS1) / (dS1 + dS2))
            } else {
                let dS3 = 1.0 - (1.0 - dR) * (dD1 - dI) * dD3Mul;
                let dS4 = dR * (dD1 - dI) * dD3Mul;

                ((dA * dS2 + dB * dS1) / (dS1 + dS2), (dA * dS4 + dB * dS3) / (dS3 + dS4))
            };

            putSampleValue(s.dataPtr, aIdx, dC, sample16Bit);
            putSampleValue(s.dataPtr, bIdx, dD, sample16Bit);
        }

        fixSample(s);
        resumeAudio();
    }

    writeSample(FORCE_SAMPLE_REDRAW);
    setSongModifiedFlag();
}

/* ------------------------ loop type, bit depth ------------------------- */

/// Sets the loop type (`f` changes the flags and loop points).
unsafe fn setLoopType(f: impl FnOnce(&mut Sample)) {
    let Some(s) = curSampleWithData() else { return };

    lockMixerCallback();
    unfixSample(s);

    f(s);

    fixSample(s);
    unlockMixerCallback();

    updateSampleEditor();
    writeSample(FORCE_SAMPLE_REDRAW);
    setSongModifiedFlag();
}

/// Turns the loop on with `loopType` (the whole sample if it had no loop points).
fn enableLoop(s: &mut Sample, loopType: u8) {
    disableLoop(&mut s.flags);
    s.flags |= loopType;

    if s.loopStart.wrapping_add(s.loopLength) == 0 {
        s.loopStart = 0;
        s.loopLength = s.length;
    }
}

#[no_mangle]
pub unsafe extern "C" fn rbSampleNoLoop() {
    setLoopType(|s| disableLoop(&mut s.flags));
}

#[no_mangle]
pub unsafe extern "C" fn rbSampleForwardLoop() {
    setLoopType(|s| enableLoop(s, LOOP_FORWARD));
}

#[no_mangle]
pub unsafe extern "C" fn rbSamplePingpongLoop() {
    setLoopType(|s| enableLoop(s, LOOP_PINGPONG));
}

unsafe fn convSmp8Bit() {
    let s = &mut *getCurSample();

    pauseAudio();
    unfixSample(s);

    let src16 = s.dataPtr as *const i16;
    for i in 0..s.length.max(0) as usize {
        *s.dataPtr.add(i) = (src16.add(i).read_unaligned() >> 8) as i8;
    }

    reallocateSmpData(s, s.length, false);

    s.flags &= !SAMPLE_16BIT; // remove 16-bit flag

    fixSample(s);
    resumeAudio();

    setSongModifiedFlag();
    setMouseBusy(false);

    write_volatile(addr_of_mut!(editor.updateCurSmp), true);
}

/// Changes the sample's bit depth without converting the data.
unsafe fn reinterpretBitDepth(s: &mut Sample, to16: bool) {
    lockMixerCallback();
    unfixSample(s);

    if to16 {
        s.flags |= SAMPLE_16BIT;
        s.length >>= 1;

        // (the C kept a loop that now ends past the halved sample, and
        // fixSample() wrote past the sample data)
        if s.loopStart.wrapping_add(s.loopLength) > s.length {
            s.loopLength = (s.length - s.loopStart).max(0);
            if s.loopLength == 0 {
                s.loopStart = 0;
                disableLoop(&mut s.flags);
            }
        }
    } else {
        s.flags &= !SAMPLE_16BIT; // remove 16-bit flag
        s.length <<= 1;
    }
    // no need to call reallocateSmpData, number of bytes allocated is the same

    fixSample(s);
    unlockMixerCallback();

    updateSampleEditorSample();
    updateSampleEditor();
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn rbSample8bit() {
    let Some(s) = curSampleWithData() else { return };

    if request(2, c"Pre-convert sample data?") == 1 {
        startThread("sample convert thread", convSmp8Bit);
    } else {
        reinterpretBitDepth(s, false);
    }
}

unsafe fn convSmp16Bit() {
    let s = &mut *getCurSample();

    pauseAudio();
    unfixSample(s);

    if !reallocateSmpData(s, s.length, true) {
        // (the C left audio paused, the sample unfixed and the busy pointer on)
        fixSample(s);
        resumeAudio();
        messageThreadSafe(c"Not enough memory!");
        setMouseBusy(false);
        return;
    }

    let dst16 = s.dataPtr as *mut i16;
    for i in (0..s.length.max(0) as usize).rev() {
        dst16.add(i).write_unaligned((*s.dataPtr.add(i) as i16) << 8);
    }

    s.flags |= SAMPLE_16BIT;

    fixSample(s);
    resumeAudio();

    setSongModifiedFlag();
    setMouseBusy(false);

    write_volatile(addr_of_mut!(editor.updateCurSmp), true);
}

#[no_mangle]
pub unsafe extern "C" fn rbSample16bit() {
    let Some(s) = curSampleWithData() else { return };

    if request(2, c"Pre-convert sample data?") == 1 {
        startThread("sample convert thread", convSmp16Bit);
    } else {
        reinterpretBitDepth(s, true);
    }
}

#[no_mangle]
pub unsafe extern "C" fn clearSample() {
    if curSampleWithData().is_none() {
        return;
    }

    if request(1, c"Clear sample?") != 1 {
        return;
    }

    freeSample(editor.curInstr as i16, editor.curSmp as i16);
    updateNewSample();
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn sampMinimize() {
    let Some(s) = curSampleWithData() else { return };

    if getLoopType(s.flags) == LOOP_DISABLED {
        message(c"Only a looped sample can be minimized!");
        return;
    }

    if s.loopStart.wrapping_add(s.loopLength) >= s.length {
        message(c"This sample is already minimized.");
        return;
    }

    if request(1, c"Minimize sample?") != 1 {
        return;
    }

    lockMixerCallback();

    s.length = s.loopStart + s.loopLength;

    let sample16Bit = is16(s);
    reallocateSmpData(s, s.length, sample16Bit);
    // note: we don't need to make a call to fixSample()

    unlockMixerCallback();

    updateSampleEditorSample();
    updateSampleEditor();
    setSongModifiedFlag();
}

/* -------------------------- the loop buttons --------------------------- */

#[no_mangle]
pub unsafe extern "C" fn sampRepeatUp() {
    let Some(s) = curSampleWithData() else { return };

    let mut loopStart = curSmpLoopStart;
    let mut loopLength = curSmpLoopLength;

    if loopStart < s.length - 2 {
        loopStart += 1;
    }

    if loopStart.wrapping_add(loopLength) > s.length {
        loopLength = s.length - loopStart;
    }

    curSmpLoopStart = loopStart;
    curSmpLoopLength = loopLength;

    fixLoopGadgets();
    updateLoopsOnMouseUp = true;
}

#[no_mangle]
pub unsafe extern "C" fn sampRepeatDown() {
    if curSampleWithData().is_none() {
        return;
    }

    curSmpLoopStart = curSmpLoopStart.wrapping_sub(1).max(0);

    fixLoopGadgets();
    updateLoopsOnMouseUp = true;
}

#[no_mangle]
pub unsafe extern "C" fn sampReplenUp() {
    let Some(s) = curSampleWithData() else { return };

    let mut loopLength = curSmpLoopLength.wrapping_add(1);
    if curSmpLoopStart.wrapping_add(loopLength) > s.length {
        loopLength = s.length.wrapping_sub(curSmpLoopStart);
    }

    curSmpLoopLength = loopLength;

    fixLoopGadgets();
    updateLoopsOnMouseUp = true;
}

#[no_mangle]
pub unsafe extern "C" fn sampReplenDown() {
    if curSampleWithData().is_none() {
        return;
    }

    curSmpLoopLength = curSmpLoopLength.wrapping_sub(1).max(0);

    fixLoopGadgets();
    updateLoopsOnMouseUp = true;
}

/* ----------------------------- the screen ------------------------------ */

#[no_mangle]
pub unsafe extern "C" fn hideSampleEditor() {
    hideSampleEffectsScreen();

    for id in PB_SAMP_SCROLL_LEFT..=PB_SAMP_REPLEN_DOWN {
        hidePushButton(id);
    }

    hideRadioButtonGroup(RB_GROUP_SAMPLE_LOOP);
    hideRadioButtonGroup(RB_GROUP_SAMPLE_DEPTH);

    hideScrollBar(SB_SAMP_SCROLL);

    ui.sampleEditorShown = false;

    hideSprite(SPRITE_LEFT_LOOP_PIN);
    hideSprite(SPRITE_RIGHT_LOOP_PIN);
}

#[no_mangle]
pub unsafe extern "C" fn exitSampleEditor() {
    hideSampleEditor();

    if ui.sampleEditorExtShown {
        hideSampleEditorExt();
    }

    showPatternEditor();
}

#[no_mangle]
pub unsafe extern "C" fn showSampleEditor() {
    if ui.extendedPatternEditor {
        exitPatternEditorExtended();
    }

    hideInstEditor();
    hidePatternEditor();
    ui.sampleEditorShown = true;

    drawFramework(0, 329, 632, 17, FRAMEWORK_TYPE1);
    drawFramework(0, 346, 115, 54, FRAMEWORK_TYPE1);
    drawFramework(115, 346, 133, 54, FRAMEWORK_TYPE1);
    drawFramework(248, 346, 49, 54, FRAMEWORK_TYPE1);
    drawFramework(297, 346, 56, 54, FRAMEWORK_TYPE1);
    drawFramework(353, 346, 74, 54, FRAMEWORK_TYPE1);
    drawFramework(427, 346, 205, 54, FRAMEWORK_TYPE1);
    drawFramework(2, 366, 34, 15, FRAMEWORK_TYPE2);

    for (x, y, text) in [
        (5, 352, c"Play:"),
        (371, 352, c"No loop"),
        (371, 369, c"Forward"),
        (371, 386, c"Pingpong"),
        (446, 369, c"8-bit"),
        (445, 384, c"16-bit"),
        (488, 350, c"Display"),
        (488, 362, c"Length"),
        (488, 375, c"Repeat"),
        (488, 387, c"Replen."),
    ] {
        textOutShadow(x, y, PAL_FORGRND, PAL_DSKTOP2, text.as_ptr());
    }

    for id in PB_SAMP_SCROLL_LEFT..=PB_SAMP_REPLEN_DOWN {
        showPushButton(id);
    }

    showRadioButtonGroup(RB_GROUP_SAMPLE_LOOP);
    showRadioButtonGroup(RB_GROUP_SAMPLE_DEPTH);

    showScrollBar(SB_SAMP_SCROLL);

    // clear two lines in the sample data view that are never written to when the sampler is open
    hLine(0, 173, SAMPLE_AREA_WIDTH as u16, PAL_BCKGRND);
    hLine(0, 328, SAMPLE_AREA_WIDTH as u16, PAL_BCKGRND);

    updateSampleEditor();
    writeSample(FORCE_SAMPLE_REDRAW);

    if ui.sampleEditorEffectsShown {
        pbEffects();
    }
}

#[no_mangle]
pub unsafe extern "C" fn toggleSampleEditor() {
    hideInstEditor();

    if ui.sampleEditorShown {
        exitSampleEditor();
    } else {
        hidePatternEditor();
        showSampleEditor();
    }
}

unsafe fn invertSamplePosLine(x: i32) {
    if x < 0 || x >= SCREEN_W as i32 {
        return;
    }

    let mut p = video.frameBuffer.add((174 * SCREEN_W) + x as usize);
    for _ in 0..SAMPLE_AREA_HEIGHT {
        // ">> 24" to get palette, XOR 1 to switch between normal/inverted mode
        *p = palette((*p >> 24) ^ 1);
        p = p.add(SCREEN_W);
    }
}

unsafe fn writeSamplePosLine() {
    let c = &lastChInstr[editor.curSmpChannel as usize];

    let (ins, smp) = if c.instrNum == 130 {
        // "Play Wave/Range/Display" in Smp. Ed.
        (editor.curPlayInstr, editor.curPlaySmp)
    } else {
        (c.instrNum, c.smpNum)
    };

    if editor.curInstr == ins && editor.curSmp == smp {
        let smpPos = getSamplePositionFromScopes(editor.curSmpChannel);
        if smpPos != -1 {
            // convert sample position to screen position
            let scrPos = smpPos2Scr(smpPos);
            if scrPos != -1 {
                if scrPos != smpEd_OldSmpPosLine {
                    invertSamplePosLine(smpEd_OldSmpPosLine); // remove old line
                    invertSamplePosLine(scrPos); // write new line
                }

                smpEd_OldSmpPosLine = scrPos;
                return;
            }
        }
    }

    if smpEd_OldSmpPosLine != -1 {
        invertSamplePosLine(smpEd_OldSmpPosLine);
    }

    smpEd_OldSmpPosLine = -1;
}

#[no_mangle]
pub unsafe extern "C" fn handleSamplerRedrawing() {
    if !ui.sampleEditorShown || editor.samplingAudioFlag {
        return;
    }

    if read_volatile(addr_of!(writeSampleFlag)) {
        write_volatile(addr_of_mut!(writeSampleFlag), false);
        writeSample(FORCE_SAMPLE_REDRAW);
    } else if smpEd_Rx1 != old_Rx1 || smpEd_Rx2 != old_Rx2 || smpEd_ScrPos != old_SmpScrPos || smpEd_ViewSize != old_ViewSize {
        writeSample(DONT_FORCE_SAMPLE_REDRAW);
    }

    writeSamplePosLine();
}

/* ---------------------------- the mouse -------------------------------- */

unsafe fn setLeftLoopPinPos(x: i32) {
    if curSampleWithData().is_none() {
        return;
    }

    let newPos = scr2SmpPos(x).wrapping_sub(curSmpLoopStart);
    let mut loopStart = curSmpLoopStart.wrapping_add(newPos);
    let mut loopLength = curSmpLoopLength.wrapping_sub(newPos);

    if loopStart < 0 {
        loopLength = loopLength.wrapping_add(loopStart);
        loopStart = 0;
    }

    if loopLength < 0 {
        loopLength = 0;
        loopStart = curSmpLoopStart.wrapping_add(curSmpLoopLength);
    }

    curSmpLoopStart = loopStart;
    curSmpLoopLength = loopLength;

    fixLoopGadgets();
    updateLoopsOnMouseUp = true;
}

unsafe fn setRightLoopPinPos(x: i32) {
    let Some(s) = curSampleWithData() else { return };

    let mut loopLength = scr2SmpPos(x).wrapping_sub(curSmpLoopStart).max(0);

    if loopLength.wrapping_add(curSmpLoopStart) > s.length {
        loopLength = s.length.wrapping_sub(curSmpLoopStart);
    }

    curSmpLoopLength = loopLength.max(0);

    fixLoopGadgets();
    updateLoopsOnMouseUp = true;
}

fn mouseYToSampleY(my: i32) -> i32 {
    let my = my - 174; // 0..SAMPLE_AREA_HEIGHT-1

    let dTmp = my as f64 * (256.0 / SAMPLE_AREA_HEIGHT as f64);
    let tmp32 = (dTmp + 0.5) as i32; // rounded

    255 - clamp(tmp32, 0, 255)
}

/// Draws a line of sample data with the mouse (right button).
unsafe fn editSampleData(mouseButtonHeld: bool) {
    let Some(s) = curSampleWithData() else { return };

    let mx = mouse.x.min(SCREEN_W as i32);
    let my = mouse.y;

    if !mouseButtonHeld {
        pauseAudio();
        unfixSample(s);
        editor.editSampleFlag = true;

        lastDrawX = scr2SmpPos(mx);
        lastDrawY = mouseYToSampleY(my);

        lastMouseX = mx;
        lastMouseY = my;
    } else if mx == lastMouseX && my == lastMouseY {
        return; // don't continue if we didn't move the mouse
    }

    let mut p = if mx != lastMouseX { scr2SmpPos(mx) } else { lastDrawX };
    let mut vl = if !keyb.leftShiftPressed && my != lastMouseY { mouseYToSampleY(my) } else { lastDrawY };

    lastMouseX = mx;
    lastMouseY = my;

    let r = p;
    let rvl = vl;

    // swap x/y if needed
    if p > lastDrawX {
        std::mem::swap(&mut p, &mut lastDrawX);
        std::mem::swap(&mut lastDrawY, &mut vl);
    }

    let start = p.max(0);
    let end = (lastDrawX + 1).min(s.length);

    // the value for step i of the line (`p == lastDrawX`: a single value)
    let y = lastDrawY - vl;
    let x = lastDrawX - p;
    let dMul = 1.0 / x as f64;
    let value = |i: i32| -> i32 {
        // (y * i overflows in the C for lines over 8 million points)
        (((y.wrapping_mul(i)) as f64 * dMul) as i32).wrapping_add(vl) // tvl /= x
    };

    if is16(s) {
        let p16 = s.dataPtr as *mut i16;
        if p == lastDrawX {
            let smpVal = ((vl << 8) ^ 0x8000) as i16;
            for rl in start..end {
                *p16.add(rl as usize) = smpVal;
            }
        } else if x != 0 {
            for (i, rl) in (start..end).enumerate() {
                *p16.add(rl as usize) = ((value(i as i32) << 8) ^ 0x8000) as i16;
            }
        }
    } else if p == lastDrawX {
        let smpVal = (vl ^ 0x80) as i8;
        for rl in start..end {
            *s.dataPtr.add(rl as usize) = smpVal;
        }
    } else if x != 0 {
        for (i, rl) in (start..end).enumerate() {
            *s.dataPtr.add(rl as usize) = (value(i as i32) ^ 0x80) as i8;
        }
    }

    lastDrawY = rvl;
    lastDrawX = r;

    writeSample(FORCE_SAMPLE_REDRAW);
}

#[no_mangle]
pub unsafe extern "C" fn handleSampleDataMouseDown(mouseButtonHeld: bool) {
    if editor.curInstr == 0 {
        return;
    }

    let mut mx = clamp(mouse.x, 0, SCREEN_W as i32 + 8); // allow some pixels outside of the screen
    let my = clamp(mouse.y, 0, SCREEN_H as i32 - 1);

    if !mouseButtonHeld {
        ui.rightLoopPinMoving = false;
        ui.leftLoopPinMoving = false;
        ui.sampleDataOrLoopDrag = -1;

        mouseXOffs = 0;
        lastMouseX = mx;
        lastMouseY = my;

        mouse.lastUsedObjectType = OBJECT_SMPDATA;

        if mouse.leftButtonPressed {
            // move loop pins
            if my < 183 {
                let leftLoopPinPos = getSpritePosX(SPRITE_LEFT_LOOP_PIN);
                if mx >= leftLoopPinPos && mx <= leftLoopPinPos + 16 {
                    mouseXOffs = (leftLoopPinPos + 8) - mx;
                    ui.sampleDataOrLoopDrag = true as i32;
                    setLeftLoopPinState(true);
                    lastMouseX = mx;
                    ui.leftLoopPinMoving = true;
                    return;
                }
            } else if my > 318 {
                let rightLoopPinPos = getSpritePosX(SPRITE_RIGHT_LOOP_PIN);
                if mx >= rightLoopPinPos && mx <= rightLoopPinPos + 16 {
                    mouseXOffs = (rightLoopPinPos + 8) - mx;
                    ui.sampleDataOrLoopDrag = true as i32;
                    setRightLoopPinState(true);
                    lastMouseX = mx;
                    ui.rightLoopPinMoving = true;
                    return;
                }
            }

            // mark data
            lastMouseX = mx;
            ui.sampleDataOrLoopDrag = mx;

            setSampleRange(mx, mx);
        } else if mouse.rightButtonPressed {
            // edit data
            ui.sampleDataOrLoopDrag = true as i32;
            editSampleData(false);
        }

        return;
    }

    if mouse.rightButtonPressed {
        editSampleData(true);
        return;
    }

    if mx != lastMouseX && mouse.leftButtonPressed {
        if ui.leftLoopPinMoving {
            lastMouseX = mx;
            setLeftLoopPinPos(mouseXOffs + mx);
        } else if ui.rightLoopPinMoving {
            lastMouseX = mx;
            setRightLoopPinPos(mouseXOffs + mx);
        } else if ui.sampleDataOrLoopDrag >= 0 {
            // mark data
            lastMouseX = mx;

            // Edge-case hack for fullscreen sample marking where the width
            // of the image fills the whole screen (or close).
            if video.fullscreen && video.renderW >= video.displayW - 5 && mx == SCREEN_W as i32 - 1 {
                mx = SCREEN_W as i32;
            }

            let drag = ui.sampleDataOrLoopDrag;
            if mx > drag {
                setSampleRange(drag, mx);
            } else if mx == drag {
                setSampleRange(drag, drag);
            } else {
                setSampleRange(mx, drag);
            }
        }
    }
}

/* ----------------------- sample editor extension ----------------------- */

#[no_mangle]
pub unsafe extern "C" fn handleSampleEditorExtRedrawing() {
    hexOutBg(35, 96, PAL_FORGRND, PAL_DESKTOP, smpEd_Rx1 as u32, 8);
    hexOutBg(99, 96, PAL_FORGRND, PAL_DESKTOP, smpEd_Rx2 as u32, 8);
    hexOutBg(99, 110, PAL_FORGRND, PAL_DESKTOP, smpEd_Rx2.wrapping_sub(smpEd_Rx1) as u32, 8);
    hexOutBg(99, 124, PAL_FORGRND, PAL_DESKTOP, smpCopySize as u32, 8);
    hexOutBg(226, 96, PAL_FORGRND, PAL_DESKTOP, editor.srcInstr as u32, 2);
    hexOutBg(274, 96, PAL_FORGRND, PAL_DESKTOP, editor.srcSmp as u32, 2);
    hexOutBg(226, 109, PAL_FORGRND, PAL_DESKTOP, editor.curInstr as u32, 2);
    hexOutBg(274, 109, PAL_FORGRND, PAL_DESKTOP, editor.curSmp as u32, 2);
}

#[no_mangle]
pub unsafe extern "C" fn drawSampleEditorExt() {
    drawFramework(0, 92, 158, 44, FRAMEWORK_TYPE1);
    drawFramework(0, 136, 158, 37, FRAMEWORK_TYPE1);
    drawFramework(158, 92, 133, 81, FRAMEWORK_TYPE1);

    textOutShadow(4, 96, PAL_FORGRND, PAL_DSKTOP2, c"Rng.:".as_ptr());
    charOutShadow(91, 95, PAL_FORGRND, PAL_DSKTOP2, b'-' as c_char);
    for (x, y, text) in [
        (4, 110, c"Range size"),
        (4, 124, c"Copy buf. size"),
        (162, 96, c"Src.instr."),
        (245, 96, c"smp."),
        (162, 109, c"Dest.instr."),
        (245, 109, c"smp."),
    ] {
        textOutShadow(x, y, PAL_FORGRND, PAL_DSKTOP2, text.as_ptr());
    }

    for id in PB_SAMP_EXT_CLEAR_COPYBUF..=PB_SAMP_EXT_MIX_SAMPLE {
        showPushButton(id);
    }
}

#[no_mangle]
pub unsafe extern "C" fn showSampleEditorExt() {
    hideTopScreen();
    showTopScreen(DONT_RESTORE_SCREENS);

    if ui.extendedPatternEditor {
        exitPatternEditorExtended();
    }

    if !ui.sampleEditorShown {
        showSampleEditor();
    }

    ui.sampleEditorExtShown = true;
    ui.scopesShown = false;
    drawSampleEditorExt();
}

#[no_mangle]
pub unsafe extern "C" fn hideSampleEditorExt() {
    ui.sampleEditorExtShown = false;

    for id in PB_SAMP_EXT_CLEAR_COPYBUF..=PB_SAMP_EXT_MIX_SAMPLE {
        hidePushButton(id);
    }

    ui.scopesShown = true;
    drawScopeFramework();
}

#[no_mangle]
pub unsafe extern "C" fn toggleSampleEditorExt() {
    if ui.sampleEditorExtShown {
        hideSampleEditorExt();
    } else {
        showSampleEditorExt();
    }
}

/// The marked range of the current sample, else all of it (start, length).
unsafe fn markedOrAll(s: &Sample) -> (i32, i32) {
    if smpEd_Rx1 != smpEd_Rx2 {
        (smpEd_Rx1, smpEd_Rx2 - smpEd_Rx1)
    } else {
        (0, s.length)
    }
}

/// The end of a sample modification thread.
unsafe fn modificationDone() {
    setSongModifiedFlag();
    setMouseBusy(false);
    setWriteSampleFlag();
}

unsafe fn sampleBackwardsThread() {
    let s = &mut *getCurSample();
    let (start, length) = markedOrAll(s);

    pauseAudio();
    unfixSample(s);

    if is16(s) {
        reverse((s.dataPtr as *mut i16).offset(start as isize), length);
    } else {
        reverse(s.dataPtr.offset(start as isize), length);
    }

    fixSample(s);
    resumeAudio();

    modificationDone();
}

/// Reverses `n` points (none if `n` < 2).
unsafe fn reverse<T>(p: *mut T, n: i32) {
    let (mut a, mut b) = (p, p.offset(n as isize - 1));
    while a < b {
        std::ptr::swap(a, b);
        a = a.add(1);
        b = b.sub(1);
    }
}

#[no_mangle]
pub unsafe extern "C" fn sampleBackwards() {
    let s = getCurSample();
    if s.is_null() || (*s).dataPtr.is_null() || (*s).length < 2 {
        return;
    }

    startThread("sample modification thread", sampleBackwardsThread);
}

unsafe fn sampleChangeSignThread() {
    let s = &mut *getCurSample();

    pauseAudio();
    unfixSample(s);

    let n = s.length.max(0) as usize;
    if is16(s) {
        let p = s.dataPtr as *mut i16;
        for i in 0..n {
            *p.add(i) ^= i16::MIN; // ^= 0x8000
        }
    } else {
        for i in 0..n {
            *s.dataPtr.add(i) ^= i8::MIN; // ^= 0x80
        }
    }

    fixSample(s);
    resumeAudio();

    modificationDone();
}

#[no_mangle]
pub unsafe extern "C" fn sampleChangeSign() {
    if curSampleWithData().is_some() {
        startThread("sample modification thread", sampleChangeSignThread);
    }
}

unsafe fn sampleByteSwapThread() {
    let s = &mut *getCurSample();

    pauseAudio();
    unfixSample(s);

    let mut length = s.length;
    if !is16(s) {
        length >>= 1;
    }

    for i in 0..length.max(0) as usize {
        std::ptr::swap(s.dataPtr.add(i * 2), s.dataPtr.add(i * 2 + 1));
    }

    fixSample(s);
    resumeAudio();

    modificationDone();
}

#[no_mangle]
pub unsafe extern "C" fn sampleByteSwap() {
    let Some(s) = curSampleWithData() else { return };

    if !is16(s) && request(2, c"Byte swapping rarely makes sense on an 8-bit sample. Continue?") != 1 {
        return;
    }

    startThread("sample modification thread", sampleByteSwapThread);
}

/// Removes the average (DC offset) from `length` points.
unsafe fn removeDC<T: Copy + Into<i32>>(p: *mut T, length: i32, min: i32, max: i32, from32: fn(i32) -> T) {
    let n = length as usize;

    let mut averageDC: i64 = 0;
    for i in 0..n {
        averageDC += (*p.add(i)).into() as i64;
    }
    averageDC = (averageDC + (length >> 1) as i64) / length as i64; // rounded

    let smpSub = averageDC as i32;
    for i in 0..n {
        let smp32 = (*p.add(i)).into() - smpSub;
        *p.add(i) = from32(clamp(smp32, min, max));
    }
}

unsafe fn fixDCThread() {
    let s = &mut *getCurSample();
    let (start, length) = markedOrAll(s);

    if length < 0 || length > s.length {
        setMouseBusy(false);
        return;
    }

    pauseAudio();
    unfixSample(s);

    if is16(s) {
        removeDC((s.dataPtr as *mut i16).offset(start as isize), length, i16::MIN as i32, i16::MAX as i32, |v| v as i16);
    } else {
        removeDC(s.dataPtr.offset(start as isize), length, i8::MIN as i32, i8::MAX as i32, |v| v as i8);
    }

    fixSample(s);
    resumeAudio();

    modificationDone();
}

#[no_mangle]
pub unsafe extern "C" fn fixDC() {
    if curSampleWithData().is_some() {
        startThread("sample modification thread", fixDCThread);
    }
}

#[no_mangle]
pub unsafe extern "C" fn smpEdStop() {
    // safely kills all voices
    lockMixerCallback();
    unlockMixerCallback();
}

/// Used for setting new loop points.
#[no_mangle]
pub unsafe extern "C" fn testSmpEdMouseUp() {
    if !updateLoopsOnMouseUp {
        return;
    }
    updateLoopsOnMouseUp = false;

    let s = getCurSample();
    if s.is_null() {
        return;
    }
    let s = &mut *s;

    if s.loopStart != curSmpLoopStart || s.loopLength != curSmpLoopLength {
        lockMixerCallback();
        unfixSample(s);
        s.loopStart = curSmpLoopStart;
        s.loopLength = curSmpLoopLength;
        fixSample(s);
        unlockMixerCallback();

        setSongModifiedFlag();
        writeSample(FORCE_SAMPLE_REDRAW);
    }
}

/// Pointers to the statics, in `ref_sampleEdBind()`'s order (the reference C
/// uses these: see the test).
#[cfg(test)]
pub(crate) unsafe fn test_static_ptrs() -> [*mut c_void; 28] {
    [
        addr_of_mut!(smpEd_SysReqText) as _,
        addr_of_mut!(smpCopyBuff) as _,
        addr_of_mut!(updateLoopsOnMouseUp) as _,
        addr_of_mut!(writeSampleFlag) as _,
        addr_of_mut!(smpCopyDidCopyWholeSample) as _,
        addr_of_mut!(smpEd_OldSmpPosLine) as _,
        addr_of_mut!(smpEd_ViewSize) as _,
        addr_of_mut!(smpEd_ScrPos) as _,
        addr_of_mut!(smpCopySize) as _,
        addr_of_mut!(smpCopyBits) as _,
        addr_of_mut!(old_Rx1) as _,
        addr_of_mut!(old_Rx2) as _,
        addr_of_mut!(old_ViewSize) as _,
        addr_of_mut!(old_SmpScrPos) as _,
        addr_of_mut!(lastMouseX) as _,
        addr_of_mut!(lastMouseY) as _,
        addr_of_mut!(lastDrawX) as _,
        addr_of_mut!(lastDrawY) as _,
        addr_of_mut!(mouseXOffs) as _,
        addr_of_mut!(curSmpLoopStart) as _,
        addr_of_mut!(curSmpLoopLength) as _,
        addr_of_mut!(dScrPosScaled) as _,
        addr_of_mut!(dPos2ScrMul) as _,
        addr_of_mut!(dScr2SmpPosMul) as _,
        addr_of_mut!(smpCopySample) as _,
        addr_of_mut!(smpEd_Rx1) as _,
        addr_of_mut!(smpEd_Rx2) as _,
        null_mut(),
    ]
}
