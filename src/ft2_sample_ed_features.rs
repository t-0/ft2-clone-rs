//! The sample editor's Resample, Echo, Mix and Volume dialogs (port of
//! `ft2_sample_ed_features.c`): each is a small modal window with its own
//! input loop, and does its work on a thread.
//!
//! Differences from the C (see C_BUGS.md):
//! - Enter in a dialog set `ui.sysReqEnterPressed`, which nothing cleared
//!   while the dialog was open, so the dialog started its thread again on
//!   every frame until the first one closed the dialog. A slow operation
//!   (a long echo) then had several threads working on the same sample at
//!   once (use after free). Enter now starts it once.
//! - Mix into an instrument that didn't exist yet took the sample pointer
//!   before allocating the instrument and wrote through it (a crash).

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int};
#[cfg(test)]
use std::ffi::c_void;
use std::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::ft2_audio::{pauseAudio, resumeAudio};
use crate::ft2_draw::{charOut, charOutShadow, fillRect, hLine, hexOut, textOutFixed, textOutShadow, vLine, PAL_FORGRND};
use crate::ft2_keyboard::keyb;
use crate::ft2_mouse::{mouseAnimOff, mouseAnimOn, setMouseBusy};
use crate::ft2_palette::PAL_BUTTONS;
use crate::ft2_replayer::{
    allocateInstr, instr, setSongModifiedFlag, setSyncedReplayerVars, Sample, LOOP_DISABLED, SAMPLE_16BIT,
};
use crate::ft2_structs::{editor, ui};
use crate::ft2_tables::dec3StrTab;
use crate::ft2_video::{flipFrame, handleRedrawing};
use crate::loaders::common::MAX_SAMPLE_LEN;
use crate::widgets::checkboxes::{checkBoxes, drawCheckBox, hideCheckBox, CheckBox};
use crate::widgets::gui::unstuckLastUsedGUIElement;
use crate::widgets::pushbuttons::{drawPushButton, hidePushButton, pushButtons, PushButton};
use crate::widgets::scrollbars::{
    drawScrollBar, hideScrollBar, scrollBars, setScrollBarEnd, setScrollBarPageLength, setScrollBarPos, ScrollBar,
};
use crate::widgets::sysreqs::okBox;
use crate::widgets::{PAL_BUTTON1, PAL_BUTTON2};
use crate::ft2_inst_ed::{updateNewSample};
use crate::ft2_sample_ed::{SmpPtr, allocateSmpDataPtr, fixSample, freeSmpData, getSampleValue, putSampleValue, reallocateSmpData, sanitizeSample, setSmpDataPtr, smpEd_Rx1, smpEd_Rx2, unfixSample, writeSample};
use crate::ft2_events::readInput;

const DONT_TRIGGER_CALLBACK: bool = false;
const FORCE_SAMPLE_REDRAW: bool = true;
const SDL_DROPFILE: u32 = 0x1000;
const SDL_DISABLE: c_int = 0;
const SDL_ENABLE: c_int = 1;


extern "C" {
    fn SDL_EventState(type_: u32, state: c_int) -> u8;

    // not ported yet
    // ft2_sample_ed.c
}

static stopThread: AtomicBool = AtomicBool::new(false);
static mut echo_AddMemory: bool = false;
static mut exitFlag: bool = false;
static mut outOfMemory: bool = false;
static mut smpEd_RelReSmp: i8 = 0;
static mut mix_Balance: i8 = 50;
static mut echo_nEcho: i16 = 1;
static mut echo_VolChange: i16 = 30;
static mut echo_Distance: i32 = 0x100;
static mut dVol_StartVol: f64 = 100.0;
static mut dVol_EndVol: f64 = 100.0;

/* ---------------------------- test hooks ------------------------------- */

/// Tests run the dialog threads themselves (inline, or later) and feed the
/// dialog loops' input.
#[cfg(test)]
pub(crate) static mut TEST_SPAWN: Option<unsafe fn(unsafe fn())> = None;
#[cfg(test)]
pub(crate) static mut TEST_READ_INPUT: Option<unsafe fn()> = None;

/// Starts `f` on its own thread.
unsafe fn spawn(name: &str, f: unsafe fn()) -> bool {
    #[cfg(test)]
    if let Some(hook) = TEST_SPAWN {
        hook(f);
        return true;
    }
    std::thread::Builder::new().name(name.into()).spawn(move || unsafe { f() }).is_ok()
}

unsafe fn read_input() {
    #[cfg(test)]
    if let Some(hook) = TEST_READ_INPUT {
        hook();
        return;
    }
    readInput();
}

/// The reference C's SDL_CreateThread() in tests (renamed to this): goes
/// through the same hook.
#[cfg(test)]
#[no_mangle]
pub unsafe extern "C" fn ft2_testCreateThread(
    f: unsafe extern "C" fn(*mut c_void) -> c_int,
    _name: *const c_char,
    data: *mut c_void,
) -> *mut c_void {
    static mut PENDING: Vec<(unsafe extern "C" fn(*mut c_void) -> c_int, usize)> = Vec::new();
    unsafe fn run_pending() {
        if let Some((f, data)) = PENDING.pop() {
            f(data as *mut c_void);
        }
    }
    PENDING.push((f, data as usize));
    match TEST_SPAWN {
        Some(hook) => hook(run_pending),
        None => run_pending(),
    }
    1 as *mut c_void
}

#[cfg(test)]
#[no_mangle]
pub unsafe extern "C" fn ft2_testDetachThread(_thread: *mut c_void) {}

#[cfg(test)]
#[no_mangle]
pub unsafe extern "C" fn ft2_testReadInput() {
    read_input();
}

/* ------------------------------ helpers -------------------------------- */

#[inline]
unsafe fn dialogShown() -> bool {
    read_volatile(addr_of!(ui.sysReqShown))
}

#[inline]
unsafe fn closeDialog() {
    write_volatile(addr_of_mut!(ui.sysReqShown), false);
}

/// Enter pressed (once: the C left the flag set, starting the action again
/// every frame).
unsafe fn takeEnter() -> bool {
    if ui.sysReqEnterPressed {
        ui.sysReqEnterPressed = false;
        true
    } else {
        false
    }
}

unsafe extern "C" fn pbExit() {
    closeDialog();
    exitFlag = true;
}

unsafe fn windowOpen() {
    ui.sysReqShown = true;
    ui.sysReqEnterPressed = false;

    unstuckLastUsedGUIElement();
    SDL_EventState(SDL_DROPFILE, SDL_DISABLE);
}

unsafe fn windowClose(rewriteSample: bool) {
    SDL_EventState(SDL_DROPFILE, SDL_ENABLE);

    if exitFlag || rewriteSample {
        writeSample(FORCE_SAMPLE_REDRAW);
    } else {
        updateNewSample();
    }

    mouseAnimOff();
}

/// Runs `apply` on a thread (busy mouse pointer meanwhile).
unsafe fn startThread(name: &str, f: unsafe fn()) {
    mouseAnimOn();
    if !spawn(name, f) {
        okBox(0, c"System message".as_ptr(), c"Couldn't create thread!".as_ptr(), None);
    }
}

/// Ends a dialog's thread after an allocation failure.
unsafe fn threadOutOfMemory() {
    outOfMemory = true;
    setMouseBusy(false);
    closeDialog();
}

/// The dialogs' frame.
unsafe fn drawBox(x: u16, y: u16, w: u16, h: u16) {
    // main fill
    fillRect(x + 1, y + 1, w - 2, h - 2, PAL_BUTTONS);

    // outer border
    vLine(x, y, h - 1, PAL_BUTTON1);
    hLine(x + 1, y, w - 2, PAL_BUTTON1);
    vLine(x + w - 1, y, h, PAL_BUTTON2);
    hLine(x, y + h - 1, w - 1, PAL_BUTTON2);

    // inner border
    vLine(x + 2, y + 2, h - 5, PAL_BUTTON2);
    hLine(x + 3, y + 2, w - 6, PAL_BUTTON2);
    vLine(x + w - 3, y + 2, h - 4, PAL_BUTTON1);
    hLine(x + 2, y + h - 3, w - 4, PAL_BUTTON1);
}

/// A dialog push button (index `i`).
unsafe fn setButton(i: usize, caption: &'static std::ffi::CStr, x: u16, y: u16, w: u16, onUp: unsafe extern "C" fn()) {
    let p: &mut PushButton = &mut pushButtons[i];
    *p = std::mem::zeroed();
    p.caption = caption.as_ptr() as *mut c_char;
    p.x = x;
    p.y = y;
    p.w = w;
    p.h = 16;
    p.callbackFuncOnUp = Some(onUp);
    p.visible = true;
}

/// A scroll bar arrow button (index `i`): repeats while held.
unsafe fn setArrow(i: usize, right: bool, x: u16, y: u16, onDown: unsafe extern "C" fn()) {
    let p: &mut PushButton = &mut pushButtons[i];
    *p = std::mem::zeroed();
    p.caption = if right { c"\x04" } else { c"\x03" }.as_ptr() as *mut c_char;
    p.x = x;
    p.y = y;
    p.w = 23;
    p.h = 13;
    p.preDelay = 1;
    p.delayFrames = 3;
    p.callbackFuncOnDown = Some(onDown);
    p.visible = true;
}

/// A dialog scroll bar (index `i`) from 0 to `end`.
unsafe fn setScrollBar(i: u16, x: u16, y: u16, w: u16, end: u32, cb: unsafe extern "C" fn(u32)) {
    let s: &mut ScrollBar = &mut scrollBars[i as usize];
    *s = std::mem::zeroed();
    s.x = x;
    s.y = y;
    s.w = w;
    s.h = 13;
    s.callbackFunc = Some(cb);
    s.visible = true;
    setScrollBarPageLength(i, 1);
    setScrollBarEnd(i, end);
}

/// A dialog's input/draw loop until it's closed; `onEnter` runs when Enter
/// is pressed, `draw` draws the dialog each frame.
unsafe fn dialogLoop(mut onEnter: impl FnMut(), mut draw: impl FnMut()) {
    while dialogShown() {
        read_input();
        if takeEnter() {
            onEnter();
        }

        setSyncedReplayerVars();
        handleRedrawing();

        draw();

        flipFrame();
    }
}

/// The current sample's marked range (clipped), else the whole sample;
/// `None` if the mark lies outside the sample.
unsafe fn markedRange(s: *const Sample) -> Option<(i32, i32)> {
    if smpEd_Rx1 < smpEd_Rx2 {
        let x1 = smpEd_Rx1.max(0);
        let x2 = smpEd_Rx2.min((*s).length);
        (x2 > x1).then_some((x1, x2))
    } else {
        // no mark, operate on whole sample
        Some((0, (*s).length))
    }
}

/// The current sample, if it has data (the dialogs only open then).
unsafe fn curSampleWithData() -> bool {
    editor.curInstr != 0
        && !instr[editor.curInstr as usize].is_null()
        && !(*instr[editor.curInstr as usize]).smp[editor.curSmp as usize].dataPtr.is_null()
}

unsafe fn curSample() -> *mut Sample {
    &mut (*instr[editor.curInstr as usize]).smp[editor.curSmp as usize]
}

/* ----------------------------- resample -------------------------------- */

unsafe extern "C" fn sbSetResampleTones(pos: u32) {
    if smpEd_RelReSmp != pos.wrapping_sub(36) as i8 {
        smpEd_RelReSmp = pos.wrapping_sub(36) as i8;
    }
}

unsafe extern "C" fn pbResampleTonesDown() {
    if smpEd_RelReSmp > -36 {
        smpEd_RelReSmp -= 1;
    }
}

unsafe extern "C" fn pbResampleTonesUp() {
    if smpEd_RelReSmp < 36 {
        smpEd_RelReSmp += 1;
    }
}

/// The resample ratio and the new length.
unsafe fn resampleRatio(s: *const Sample) -> (f64, f64) {
    let dRatio = 2.0f64.powf(smpEd_RelReSmp as i32 as f64 * (1.0 / 12.0));

    let mut dNewLen = (*s).length as f64 * dRatio;
    if dNewLen > MAX_SAMPLE_LEN as f64 {
        dNewLen = MAX_SAMPLE_LEN as f64;
    }
    (dRatio, dNewLen)
}

unsafe fn resampleThread() {
    if instr[editor.curInstr as usize].is_null() {
        return;
    }

    let s = curSample();
    let sample16Bit = (*s).flags & SAMPLE_16BIT != 0;

    let (dRatio, dNewLen) = resampleRatio(s);
    let newLen = dNewLen.floor() as i32 as u32;

    let mut sp = SmpPtr { origPtr: std::ptr::null_mut(), ptr: std::ptr::null_mut() };
    if !allocateSmpDataPtr(&mut sp, newLen as i32, sample16Bit) {
        threadOutOfMemory();
        return;
    }

    // 32.32 fixed-point logic
    let delta64 = ((u32::MAX as f64 + 1.0) / dRatio).round() as u64;
    let mut posFrac64: u64 = 0;

    pauseAudio();
    unfixSample(s);

    /* Fast nearest-neighbor resampling.
    **
    ** Could benefit from windowed-sinc interpolation,
    ** but it seems like some people prefer it the way it is.
    */
    if sample16Bit {
        let src16 = (*s).dataPtr as *const i16;
        let dst16 = sp.ptr as *mut i16;
        for i in 0..newLen as usize {
            *dst16.add(i) = *src16.add((posFrac64 >> 32) as usize);
            posFrac64 = posFrac64.wrapping_add(delta64);
        }
    } else {
        let src8 = (*s).dataPtr as *const i8;
        let dst8 = sp.ptr;
        for i in 0..newLen as usize {
            *dst8.add(i) = *src8.add((posFrac64 >> 32) as usize);
            posFrac64 = posFrac64.wrapping_add(delta64);
        }
    }

    freeSmpData(s);
    setSmpDataPtr(s, &mut sp);

    (*s).relativeNote = (*s).relativeNote.wrapping_add(smpEd_RelReSmp);
    (*s).length = newLen as i32;
    (*s).loopStart = ((*s).loopStart as f64 * dRatio) as i32;
    (*s).loopLength = ((*s).loopLength as f64 * dRatio) as i32;

    sanitizeSample(s);

    fixSample(s);
    resumeAudio();

    setSongModifiedFlag();
    setMouseBusy(false);

    closeDialog();
}

unsafe extern "C" fn pbDoResampling() {
    startThread("resample thread", resampleThread);
}

unsafe fn drawResampleBox() {
    drawBox(209, 230, 214, 54);

    let s = curSample();
    let (_, dNewLen) = resampleRatio(s);

    textOutShadow(215, 236, PAL_FORGRND, PAL_BUTTON2, c"Rel. h.tones".as_ptr());
    textOutShadow(215, 250, PAL_FORGRND, PAL_BUTTON2, c"New sample size".as_ptr());
    hexOut(361, 250, PAL_FORGRND, dNewLen as i32 as u32, 8);

    let sign = match smpEd_RelReSmp {
        0 => b' ',
        x if x < 0 => b'-',
        _ => b'+',
    } as c_char;

    let val = (smpEd_RelReSmp as i32).unsigned_abs() as u16;
    if val > 9 {
        charOut(291, 236, PAL_FORGRND, sign);
        charOut(298, 236, PAL_FORGRND, (b'0' + ((val / 10) % 10) as u8) as c_char);
        charOut(305, 236, PAL_FORGRND, (b'0' + (val % 10) as u8) as c_char);
    } else {
        charOut(298, 236, PAL_FORGRND, sign);
        charOut(305, 236, PAL_FORGRND, (b'0' + (val % 10) as u8) as c_char);
    }
}

unsafe fn setupResampleBoxWidgets() {
    setButton(0, c"Apply", 214, 264, 73, pbDoResampling);
    setButton(1, c"Exit", 345, 264, 73, pbExit);

    // scrollbar buttons
    setArrow(2, false, 314, 234, pbResampleTonesDown);
    setArrow(3, true, 395, 234, pbResampleTonesUp);

    setScrollBar(0, 337, 234, 58, 36 * 2, sbSetResampleTones);
}

#[no_mangle]
pub unsafe extern "C" fn pbSampleResample() {
    if !curSampleWithData() {
        return;
    }

    setupResampleBoxWidgets();
    windowOpen();

    outOfMemory = false;

    exitFlag = false;
    dialogLoop(
        || unsafe { pbDoResampling() },
        || unsafe {
            drawResampleBox();
            setScrollBarPos(0, (smpEd_RelReSmp as i32 + 36) as u32, DONT_TRIGGER_CALLBACK);
            drawCheckBox(0);
            for i in 0..4 {
                drawPushButton(i);
            }
            drawScrollBar(0);
        },
    );

    for i in 0..4 {
        hidePushButton(i);
    }
    hideScrollBar(0);

    windowClose(false);

    if outOfMemory {
        okBox(0, c"System message".as_ptr(), c"Not enough memory!".as_ptr(), None);
    }
}

/* ------------------------------- echo ---------------------------------- */

unsafe extern "C" fn cbEchoAddMemory() {
    echo_AddMemory ^= true;
}

unsafe extern "C" fn sbSetEchoNumPos(pos: u32) {
    if echo_nEcho as i32 != pos as i32 {
        echo_nEcho = pos as i16;
    }
}

unsafe extern "C" fn sbSetEchoDistPos(pos: u32) {
    if echo_Distance != pos as i32 {
        echo_Distance = pos as i32;
    }
}

unsafe extern "C" fn sbSetEchoFadeoutPos(pos: u32) {
    if echo_VolChange as i32 != pos as i32 {
        echo_VolChange = pos as i16;
    }
}

unsafe extern "C" fn pbEchoNumDown() {
    if echo_nEcho > 0 {
        echo_nEcho -= 1;
    }
}

unsafe extern "C" fn pbEchoNumUp() {
    if echo_nEcho < 64 {
        echo_nEcho += 1;
    }
}

unsafe extern "C" fn pbEchoDistDown() {
    if echo_Distance > 0 {
        echo_Distance -= 1;
    }
}

unsafe extern "C" fn pbEchoDistUp() {
    if echo_Distance < 16384 {
        echo_Distance += 1;
    }
}

unsafe extern "C" fn pbEchoFadeoutDown() {
    if echo_VolChange > 0 {
        echo_VolChange -= 1;
    }
}

unsafe extern "C" fn pbEchoFadeoutUp() {
    if echo_VolChange < 100 {
        echo_VolChange += 1;
    }
}

/// One echo output point: the input at `writeIdx` plus up to `nEchoes - 1`
/// earlier points `distance` apart, each `dVolChange` quieter.
#[inline]
fn echoPoint(read: impl Fn(i32) -> f64, writeIdx: i32, readLen: i32, distance: i32, nEchoes: i32, dVolChange: f64) -> f64 {
    let mut dSmpOut = 0.0;
    let mut dSmpMul = 1.0;

    let mut echoRead = writeIdx;
    let mut echoCycle = nEchoes;

    while !stopThread.load(Ordering::Relaxed) {
        if echoRead < readLen {
            dSmpOut += read(echoRead) * dSmpMul;
        }

        dSmpMul *= dVolChange;

        // (the echo of point 0 is never added: "<= 0")
        echoRead -= distance;
        echoCycle -= 1;
        if echoRead <= 0 || echoCycle <= 0 {
            break;
        }
    }

    dSmpOut
}

unsafe fn createEchoThread() {
    if echo_nEcho < 1 {
        closeDialog();
        return;
    }

    let s = curSample();

    let readLen = (*s).length;
    let readPtr = (*s).dataPtr;
    let sample16Bit = (*s).flags & SAMPLE_16BIT != 0;
    let distance = echo_Distance * 16;
    let dVolChange = echo_VolChange as f64 / 100.0;

    // calculate real number of echoes
    let mut dSmp = if sample16Bit { 32768.0 } else { 128.0 };
    let mut k = 0;
    while k < echo_nEcho as i32 && dSmp >= 1.0 {
        dSmp *= dVolChange;
        k += 1;
    }
    let nEchoes = k + 1;

    // set write length (either original length or full echo length)
    let mut writeLen = readLen;
    if echo_AddMemory {
        let tmp64 = (distance as i64 * (nEchoes - 1) as i64 + writeLen as i64).min(MAX_SAMPLE_LEN as i64);
        writeLen = tmp64 as i32;
    }

    let mut sp = SmpPtr { origPtr: std::ptr::null_mut(), ptr: std::ptr::null_mut() };
    if !allocateSmpDataPtr(&mut sp, writeLen, sample16Bit) {
        threadOutOfMemory();
        return;
    }

    pauseAudio();
    unfixSample(s);

    // (only the inner loop checks the stop flag, so a stopped echo is
    // written out as silence to the end)
    let mut writeIdx: i32 = 0;
    if sample16Bit {
        let readPtr16 = readPtr as *const i16;
        let writePtr16 = sp.ptr as *mut i16;
        while writeIdx < writeLen {
            let dSmpOut = echoPoint(|i| unsafe { *readPtr16.add(i as usize) } as f64, writeIdx, readLen, distance, nEchoes, dVolChange);
            let smp32 = dSmpOut.round() as i32;
            *writePtr16.add(writeIdx as usize) = smp32.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            writeIdx += 1;
        }
    } else {
        let writePtr8 = sp.ptr;
        while writeIdx < writeLen {
            let dSmpOut = echoPoint(|i| unsafe { *readPtr.add(i as usize) } as f64, writeIdx, readLen, distance, nEchoes, dVolChange);
            let smp32 = dSmpOut.round() as i32;
            *writePtr8.add(writeIdx as usize) = smp32.clamp(i8::MIN as i32, i8::MAX as i32) as i8;
            writeIdx += 1;
        }
    }

    freeSmpData(s);
    setSmpDataPtr(s, &mut sp);

    if stopThread.load(Ordering::Relaxed) {
        // we stopped before echo was done, realloc length
        writeLen = writeIdx;
        reallocateSmpData(s, writeLen, sample16Bit);
        editor.updateCurSmp = true;
    }

    (*s).length = writeLen;

    fixSample(s);
    resumeAudio();

    setSongModifiedFlag();
    setMouseBusy(false);

    closeDialog();
}

unsafe extern "C" fn pbCreateEcho() {
    stopThread.store(false, Ordering::Relaxed);
    startThread("echo thread", createEchoThread);
}

unsafe fn drawEchoBox() {
    drawBox(171, 220, 291, 66);

    textOutShadow(177, 226, PAL_FORGRND, PAL_BUTTON2, c"Number of echoes".as_ptr());
    textOutShadow(177, 240, PAL_FORGRND, PAL_BUTTON2, c"Echo distance".as_ptr());
    textOutShadow(177, 254, PAL_FORGRND, PAL_BUTTON2, c"Fade out".as_ptr());
    textOutShadow(192, 270, PAL_FORGRND, PAL_BUTTON2, c"Add memory to sample".as_ptr());

    charOut(315 + (2 * 7), 226, PAL_FORGRND, (b'0' as i32 + (echo_nEcho as i32 / 10)) as c_char);
    charOut(315 + (3 * 7), 226, PAL_FORGRND, (b'0' as i32 + (echo_nEcho as i32 % 10)) as c_char);

    hexOut(308, 240, PAL_FORGRND, (echo_Distance << 4) as u32, 5);

    textOutFixed(312, 254, PAL_FORGRND, PAL_BUTTONS, dec3StrTab[echo_VolChange as u8 as usize].0);

    charOutShadow(313 + (3 * 7), 254, PAL_FORGRND, PAL_BUTTON2, b'%' as c_char);
}

unsafe fn setupEchoBoxWidgets() {
    // "Add memory to sample" checkbox
    let c: &mut CheckBox = &mut checkBoxes[0];
    *c = std::mem::zeroed();
    c.x = 176;
    c.y = 268;
    c.clickAreaWidth = 146;
    c.clickAreaHeight = 12;
    c.callbackFunc = Some(cbEchoAddMemory);
    c.checked = echo_AddMemory;
    c.visible = true;

    setButton(0, c"Apply", 345, 266, 56, pbCreateEcho);
    setButton(1, c"Exit", 402, 266, 55, pbExit);

    // scrollbar buttons
    setArrow(2, false, 345, 224, pbEchoNumDown);
    setArrow(3, true, 434, 224, pbEchoNumUp);
    setArrow(4, false, 345, 238, pbEchoDistDown);
    setArrow(5, true, 434, 238, pbEchoDistUp);
    setArrow(6, false, 345, 252, pbEchoFadeoutDown);
    setArrow(7, true, 434, 252, pbEchoFadeoutUp);

    setScrollBar(0, 368, 224, 66, 64, sbSetEchoNumPos); // echo num
    setScrollBar(1, 368, 238, 66, 16384, sbSetEchoDistPos); // echo distance
    setScrollBar(2, 368, 252, 66, 100, sbSetEchoFadeoutPos); // echo fadeout
}

#[no_mangle]
pub unsafe extern "C" fn handleEchoToolPanic() {
    stopThread.store(true, Ordering::Relaxed);
}

#[no_mangle]
pub unsafe extern "C" fn pbSampleEcho() {
    if !curSampleWithData() {
        return;
    }

    setupEchoBoxWidgets();
    windowOpen();

    outOfMemory = false;

    exitFlag = false;
    dialogLoop(
        || unsafe { pbCreateEcho() },
        || unsafe {
            drawEchoBox();
            setScrollBarPos(0, echo_nEcho as i32 as u32, DONT_TRIGGER_CALLBACK);
            setScrollBarPos(1, echo_Distance as u32, DONT_TRIGGER_CALLBACK);
            setScrollBarPos(2, echo_VolChange as i32 as u32, DONT_TRIGGER_CALLBACK);
            drawCheckBox(0);
            for i in 0..8 {
                drawPushButton(i);
            }
            for i in 0..3 {
                drawScrollBar(i);
            }
        },
    );

    hideCheckBox(0);
    for i in 0..8 {
        hidePushButton(i);
    }
    for i in 0..3 {
        hideScrollBar(i);
    }

    windowClose(!echo_AddMemory);

    if outOfMemory {
        okBox(0, c"System message".as_ptr(), c"Not enough memory!".as_ptr(), None);
    }
}

/* -------------------------------- mix ---------------------------------- */

/// A sample's data, length and flags for mixing (none if it doesn't exist).
unsafe fn mixInput(ins: i16, smp: i16) -> (*mut i8, i32, u8) {
    if instr[ins as usize].is_null() {
        return (std::ptr::null_mut(), 0, 0);
    }
    let s = &(*instr[ins as usize]).smp[smp as usize];
    if s.dataPtr.is_null() {
        (std::ptr::null_mut(), 0, 0)
    } else {
        (s.dataPtr, s.length, s.flags)
    }
}

unsafe fn mixThread() {
    let dstIns = editor.curInstr as i16;
    let dstSmp = editor.curSmp as i16;
    let mixIns = editor.srcInstr as i16;
    let mixSmp = editor.srcSmp as i16;

    if dstIns == mixIns && dstSmp == mixSmp {
        setMouseBusy(false);
        closeDialog();
        return;
    }

    let (mixPtr, mixLen, mixFlags) = mixInput(mixIns, mixSmp);
    let (dstPtr, dstLen, dstFlags) = mixInput(dstIns, dstSmp);

    let src16Bits = mixFlags & SAMPLE_16BIT != 0;
    let dst16Bits = dstFlags & SAMPLE_16BIT != 0;

    let maxLen = dstLen.max(mixLen);
    if maxLen == 0 {
        setMouseBusy(false);
        closeDialog();
        return;
    }

    let mut sp = SmpPtr { origPtr: std::ptr::null_mut(), ptr: std::ptr::null_mut() };
    if !allocateSmpDataPtr(&mut sp, maxLen, dst16Bits) {
        threadOutOfMemory();
        return;
    }
    std::ptr::write_bytes(sp.ptr, 0, maxLen as usize);

    if instr[dstIns as usize].is_null() && !allocateInstr(dstIns) {
        threadOutOfMemory();
        return;
    }

    // (after allocating: the C took this pointer before, from NULL)
    let s: *mut Sample = &mut (*instr[dstIns as usize]).smp[dstSmp as usize];
    let sSrc: *mut Sample =
        if instr[mixIns as usize].is_null() { std::ptr::null_mut() } else { &mut (*instr[mixIns as usize]).smp[mixSmp as usize] };

    pauseAudio();
    unfixSample(s);

    // unfix source sample
    if !sSrc.is_null() {
        unfixSample(sSrc);
    }

    let dAmp1 = mix_Balance as f64 / 100.0;
    let dAmp2 = 1.0 - dAmp1;
    let dSmp1ScaleMul = if src16Bits { 1.0 / 32768.0 } else { 1.0 / 128.0 };
    let dSmp2ScaleMul = if dst16Bits { 1.0 / 32768.0 } else { 1.0 / 128.0 };
    let dNormalizeMul = if dst16Bits { 32768.0 } else { 128.0 };

    for i in 0..maxLen {
        let dSmp1 = if i >= mixLen { 0.0 } else { getSampleValue(mixPtr, i, src16Bits) * dSmp1ScaleMul }; // -1.0 .. 0.999inf
        let dSmp2 = if i >= dstLen { 0.0 } else { getSampleValue(dstPtr, i, dst16Bits) * dSmp2ScaleMul }; // -1.0 .. 0.999inf

        let dSmp = ((dSmp1 * dAmp1) + (dSmp2 * dAmp2)) * dNormalizeMul;
        putSampleValue(sp.ptr, i, dSmp, dst16Bits);
    }

    freeSmpData(s);
    setSmpDataPtr(s, &mut sp);

    (*s).length = maxLen;
    (*s).flags = dstFlags;

    fixSample(s);

    // re-fix source sample again
    if !sSrc.is_null() {
        fixSample(sSrc);
    }

    resumeAudio();

    setSongModifiedFlag();
    setMouseBusy(false);

    closeDialog();
}

unsafe extern "C" fn pbMix() {
    startThread("sample mix thread", mixThread);
}

unsafe extern "C" fn sbSetMixBalancePos(pos: u32) {
    if mix_Balance != pos as i8 {
        mix_Balance = pos as i8;
    }
}

unsafe extern "C" fn pbMixBalanceDown() {
    if mix_Balance > 0 {
        mix_Balance -= 1;
    }
}

unsafe extern "C" fn pbMixBalanceUp() {
    if mix_Balance < 100 {
        mix_Balance += 1;
    }
}

unsafe fn drawMixSampleBox() {
    drawBox(192, 240, 248, 38);

    textOutShadow(198, 246, PAL_FORGRND, PAL_BUTTON2, c"Mixing balance".as_ptr());
    textOutFixed(299, 246, PAL_FORGRND, PAL_BUTTONS, dec3StrTab[mix_Balance as u8 as usize].0);
}

unsafe fn setupMixBoxWidgets() {
    setButton(0, c"Apply", 197, 258, 73, pbMix);
    setButton(1, c"Exit", 361, 258, 73, pbExit);

    // scrollbar buttons
    setArrow(2, false, 322, 244, pbMixBalanceDown);
    setArrow(3, true, 411, 244, pbMixBalanceUp);

    setScrollBar(0, 345, 244, 66, 100, sbSetMixBalancePos); // mixing balance
}

#[no_mangle]
pub unsafe extern "C" fn pbSampleMix() {
    if editor.curInstr == 0 {
        return;
    }

    setupMixBoxWidgets();
    windowOpen();

    outOfMemory = false;

    exitFlag = false;
    dialogLoop(
        || unsafe { pbMix() },
        || unsafe {
            drawMixSampleBox();
            setScrollBarPos(0, mix_Balance as i32 as u32, DONT_TRIGGER_CALLBACK);
            for i in 0..4 {
                drawPushButton(i);
            }
            drawScrollBar(0);
        },
    );

    for i in 0..4 {
        hidePushButton(i);
    }
    hideScrollBar(0);

    windowClose(false);

    if outOfMemory {
        okBox(0, c"System message".as_ptr(), c"Not enough memory!".as_ptr(), None);
    }
}

/* ------------------------------- volume -------------------------------- */

/// A volume scroll bar position as a percentage (snapping to 0 and ±100).
fn snappedVolume(pos: u32) -> i32 {
    let val = pos.wrapping_sub(200) as i32;
    if val.abs() < 10 {
        0
    } else if (val - 100).abs() < 10 {
        100
    } else if (val + 100).abs() < 10 {
        -100
    } else {
        val
    }
}

unsafe extern "C" fn sbSetStartVolPos(pos: u32) {
    if pos.wrapping_sub(200) as i32 != dVol_StartVol as i32 {
        dVol_StartVol = snappedVolume(pos) as f64;
    }
}

unsafe extern "C" fn sbSetEndVolPos(pos: u32) {
    if pos.wrapping_sub(200) as i32 != dVol_EndVol as i32 {
        dVol_EndVol = snappedVolume(pos) as f64;
    }
}

unsafe extern "C" fn pbSampStartVolDown() {
    if dVol_StartVol > -200.0 {
        dVol_StartVol -= 1.0;
    }
    dVol_StartVol = dVol_StartVol.floor();
}

unsafe extern "C" fn pbSampStartVolUp() {
    if dVol_StartVol < 200.0 {
        dVol_StartVol += 1.0;
    }
    dVol_StartVol = dVol_StartVol.floor();
}

unsafe extern "C" fn pbSampEndVolDown() {
    if dVol_EndVol > -200.0 {
        dVol_EndVol -= 1.0;
    }
    dVol_EndVol = dVol_EndVol.floor();
}

unsafe extern "C" fn pbSampEndVolUp() {
    if dVol_EndVol < 200.0 {
        dVol_EndVol += 1.0;
    }
    dVol_EndVol = dVol_EndVol.floor();
}

unsafe fn applyVolumeThread() {
    'apply: {
        if instr[editor.curInstr as usize].is_null() {
            break 'apply;
        }

        let s = curSample();
        let Some((x1, x2)) = markedRange(s) else { break 'apply };

        let len = x2 - x1;
        if len <= 0 {
            break 'apply;
        }

        let mustInterpolate = dVol_StartVol != dVol_EndVol;
        let dVolDelta = ((dVol_EndVol - dVol_StartVol) / 100.0) / len as f64;
        let mut dVol = dVol_StartVol / 100.0;

        pauseAudio();
        unfixSample(s);
        if (*s).flags & SAMPLE_16BIT != 0 {
            let ptr16 = std::slice::from_raw_parts_mut(((*s).dataPtr as *mut i16).add(x1 as usize), len as usize);
            for x in ptr16.iter_mut() {
                let smp32 = (*x as i32 as f64 * dVol) as i32;
                *x = smp32.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                if mustInterpolate {
                    dVol += dVolDelta;
                }
            }
        } else {
            let ptr8 = std::slice::from_raw_parts_mut((*s).dataPtr.add(x1 as usize), len as usize);
            for x in ptr8.iter_mut() {
                let smp32 = (*x as i32 as f64 * dVol) as i32;
                *x = smp32.clamp(i8::MIN as i32, i8::MAX as i32) as i8;
                if mustInterpolate {
                    dVol += dVolDelta;
                }
            }
        }
        fixSample(s);
        resumeAudio();

        setSongModifiedFlag();
    }

    setMouseBusy(false);
    closeDialog();
}

unsafe extern "C" fn pbApplyVolume() {
    if dVol_StartVol == 100.0 && dVol_EndVol == 100.0 {
        closeDialog();
        return; // no volume change to be done
    }

    startThread("sample modification thread", applyVolumeThread);
}

unsafe fn getMaxScaleThread() {
    'scan: {
        if instr[editor.curInstr as usize].is_null() {
            break 'scan;
        }

        let s = curSample();
        let Some((x1, x2)) = markedRange(s) else { break 'scan };

        let len = (x2 - x1) as u32;
        if len == 0 {
            dVol_StartVol = 100.0;
            dVol_EndVol = 100.0;
            break 'scan;
        }

        let mut dVolChange = 100.0;

        /* If sample is looped and the loopEnd point is inside the marked range,
        ** we need to unfix the fixed interpolation sample before scanning,
        ** and fix it again after we're done.
        */
        let hasLoop = (*s).flags & 3 != LOOP_DISABLED;
        let loopEnd = (*s).loopStart + (*s).loopLength;
        let fixedSampleInRange = hasLoop && x1 <= loopEnd && x2 >= loopEnd;

        if fixedSampleInRange {
            unfixSample(s);
        }

        if (*s).flags & SAMPLE_16BIT != 0 {
            let ptr16 = std::slice::from_raw_parts(((*s).dataPtr as *const i16).add(x1 as usize), len as usize);
            let maxAmp = ptr16.iter().map(|&x| (x as i32).abs()).max().unwrap_or(0);
            if maxAmp > 0 {
                dVolChange = (32767.0 / maxAmp as f64) * 100.0;
            }
        } else {
            let ptr8 = std::slice::from_raw_parts((*s).dataPtr.add(x1 as usize), len as usize);
            let maxAmp = ptr8.iter().map(|&x| (x as i32).abs()).max().unwrap_or(0);
            if maxAmp > 0 {
                dVolChange = (127.0 / maxAmp as f64) * 100.0;
            }
        }

        if fixedSampleInRange {
            fixSample(s);
        }

        if dVolChange < 100.0 {
            // yes, this can happen...
            dVolChange = 100.0;
        }

        dVol_StartVol = dVolChange;
        dVol_EndVol = dVolChange;
    }

    setMouseBusy(false);
}

unsafe extern "C" fn pbGetMaxScale() {
    startThread("sample modification thread", getMaxScaleThread);
}

/// A volume (percent) at y: ">200" or a sign and up to three digits.
unsafe fn drawVolume(y: u16, vol: i32) {
    if vol > 200 {
        for (x, c) in [(253, b'>'), (260, b'2'), (267, b'0'), (274, b'0')] {
            charOut(x, y, PAL_FORGRND, c as c_char);
        }
        return;
    }

    let sign = match vol {
        0 => b' ',
        v if v < 0 => b'-',
        _ => b'+',
    } as c_char;

    let val = vol.unsigned_abs();
    let digit = |d: u32| (b'0' as u32 + d) as u8 as c_char;
    if val > 99 {
        charOut(253, y, PAL_FORGRND, sign);
        charOut(260, y, PAL_FORGRND, digit(val / 100));
        charOut(267, y, PAL_FORGRND, digit((val / 10) % 10));
        charOut(274, y, PAL_FORGRND, digit(val % 10));
    } else if val > 9 {
        charOut(260, y, PAL_FORGRND, sign);
        charOut(267, y, PAL_FORGRND, digit(val / 10));
        charOut(274, y, PAL_FORGRND, digit(val % 10));
    } else {
        charOut(267, y, PAL_FORGRND, sign);
        charOut(274, y, PAL_FORGRND, digit(val));
    }
}

unsafe fn drawSampleVolumeBox() {
    drawBox(166, 230, 301, 52);

    textOutShadow(172, 236, PAL_FORGRND, PAL_BUTTON2, c"Start volume".as_ptr());
    textOutShadow(172, 250, PAL_FORGRND, PAL_BUTTON2, c"End volume".as_ptr());
    charOutShadow(282, 236, PAL_FORGRND, PAL_BUTTON2, b'%' as c_char);
    charOutShadow(282, 250, PAL_FORGRND, PAL_BUTTON2, b'%' as c_char);

    drawVolume(236, dVol_StartVol as i32);
    drawVolume(250, dVol_EndVol as i32);
}

unsafe fn setupVolumeBoxWidgets() {
    setButton(0, c"Apply", 171, 262, 73, pbApplyVolume);
    setButton(1, c"Get maximum scale", 245, 262, 143, pbGetMaxScale);
    setButton(2, c"Exit", 389, 262, 73, pbExit);

    // scrollbar buttons
    setArrow(3, false, 292, 234, pbSampStartVolDown);
    setArrow(4, true, 439, 234, pbSampStartVolUp);
    setArrow(5, false, 292, 248, pbSampEndVolDown);
    setArrow(6, true, 439, 248, pbSampEndVolUp);

    setScrollBar(0, 315, 234, 124, 200 * 2, sbSetStartVolPos); // volume start
    setScrollBarPos(0, 200, DONT_TRIGGER_CALLBACK);

    setScrollBar(1, 315, 248, 124, 200 * 2, sbSetEndVolPos); // volume end
    setScrollBarPos(1, 200, DONT_TRIGGER_CALLBACK);
}

#[no_mangle]
pub unsafe extern "C" fn pbSampleVolume() {
    if !curSampleWithData() {
        return;
    }

    setupVolumeBoxWidgets();
    windowOpen();

    exitFlag = false;
    dialogLoop(
        || unsafe {
            pbApplyVolume();
            keyb.ignoreCurrKeyUp = true; // don't handle key up event for this key release
        },
        || unsafe {
            // this is needed for the "Get maximum scale" button
            if read_volatile(addr_of!(ui.setMouseIdle)) {
                mouseAnimOff();
            }

            drawSampleVolumeBox();

            let startVol = dVol_StartVol as i32;
            let endVol = dVol_EndVol as i32;

            setScrollBarPos(0, (200 + startVol) as u32, DONT_TRIGGER_CALLBACK);
            setScrollBarPos(1, (200 + endVol) as u32, DONT_TRIGGER_CALLBACK);
            for i in 0..7 {
                drawPushButton(i);
            }
            for i in 0..2 {
                drawScrollBar(i);
            }
        },
    );

    for i in 0..7 {
        hidePushButton(i);
    }
    for i in 0..2 {
        hideScrollBar(i);
    }

    windowClose(true);
}

/// The statics as text (same format as the reference group's ref_featuresDump()).
#[cfg(test)]
pub(crate) unsafe fn test_dump() -> String {
    format!(
        "stop={} mem={} exit={} oom={} reSmp={} bal={} nEcho={} vol={} dist={} start={:.6} end={:.6}",
        stopThread.load(Ordering::Relaxed) as u8,
        echo_AddMemory as u8,
        exitFlag as u8,
        outOfMemory as u8,
        smpEd_RelReSmp,
        mix_Balance,
        echo_nEcho,
        echo_VolChange,
        echo_Distance,
        dVol_StartVol,
        dVol_EndVol
    )
}
