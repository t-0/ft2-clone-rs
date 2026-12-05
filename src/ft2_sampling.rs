//! Audio sampling (port of `ft2_sampling.c`): recording from the audio
//! input device into the current sample (mono, or stereo into two sample
//! slots), with a live waveform preview in the sample editor.

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, c_void, CStr};
use std::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};

use crate::ft2_audio::{audio, pauseAudio, resumeAudio, SdlAudioSpec};
use crate::ft2_audioselector::DEFAULT_AUDIO_DEV_STR;
use crate::ft2_config::{config, INPUT_FREQ_44KHZ, INPUT_FREQ_96KHZ};
use crate::ft2_draw::{fillRect, hLine, hexOut, PAL_DESKTOP, PAL_FORGRND, SCREEN_W};
use crate::ft2_mouse::{mouseAnimOff, mouseAnimOn};
use crate::ft2_replayer::{allocateInstr, freeSample, instr, setSampleC4Hz, setSongModifiedFlag, Sample, MAX_SMP_PER_INST, SAMPLE_16BIT};
use crate::ft2_structs::editor;
use crate::ft2_video::{video, SAMPLE_AREA_HEIGHT};
use crate::loaders::common::{reallocateSmpData, MAX_SAMPLE_LEN};
use crate::widgets::sysreqs::okBox;
use crate::ft2_sample_ed::{fixSample, sampleLine, updateSampleEditor, updateSampleEditorSample};

pub(crate) const SAMPLE_AREA_WIDTH: i32 = 632;
pub(crate) const SAMPLE_AREA_Y_CENTER: i32 = 250;

const STEREO_SAMPLE_HEIGHT: i32 = SAMPLE_AREA_HEIGHT as i32 / 2;
const SAMPLE_L_CENTER: i32 = SAMPLE_AREA_Y_CENTER - STEREO_SAMPLE_HEIGHT / 2;
const SAMPLE_R_CENTER: i32 = SAMPLE_AREA_Y_CENTER + STEREO_SAMPLE_HEIGHT / 2;

const MONO_SAMPLE_HEIGHT: i32 = SAMPLE_AREA_HEIGHT as i32;
const SAMPLE_CENTER: i32 = SAMPLE_AREA_Y_CENTER;

/// this number may change when the audio input device is opened (must be 2^n)
const SAMPLING_BUFFER_SIZE: u16 = 2048;

/// (must be 2^n)
#[cfg(any(windows, target_os = "macos"))]
pub(crate) const PREVIEW_SAMPLES: usize = 2048;
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) const PREVIEW_SAMPLES: usize = 8192;

const AUDIO_S16: u16 = 0x8010; // AUDIO_S16LSB

static mut sampleInStereo: bool = false;
static mut drawSamplingBufferFlag: bool = false; // volatile
static mut outOfMemoryFlag: bool = false; // volatile
static mut noMoreRoomFlag: bool = false; // volatile
static mut previewBufL: [[i16; PREVIEW_SAMPLES]; 2] = [[0; PREVIEW_SAMPLES]; 2];
static mut previewBufR: [[i16; PREVIEW_SAMPLES]; 2] = [[0; PREVIEW_SAMPLES]; 2];
static mut samplesSampled: i32 = 0;
static mut samplingBufferSize: i32 = 0;
static mut currPreviewBufNum: i32 = 0;
static mut oldPreviewSmpPos: i32 = 0;
static mut currSampleLen: i32 = 0;
static mut samplingRate: u32 = 0;
static mut smpL: *mut Sample = std::ptr::null_mut();
static mut smpR: *mut Sample = std::ptr::null_mut();
static mut recordDev: u32 = 0;

extern "C" {
    fn SDL_OpenAudioDevice(device: *const c_char, iscapture: c_int, desired: *const SdlAudioSpec, obtained: *mut SdlAudioSpec, allowed_changes: c_int) -> u32;
    fn SDL_CloseAudioDevice(dev: u32);
    fn SDL_PauseAudioDevice(dev: u32, pause_on: c_int);

    // not ported yet (ft2_sample_ed.c)
}

/// Tests: replaces SDL's capture device (open, close, pause).
#[cfg(test)]
pub(crate) struct TestCapture {
    pub open: unsafe fn(*const c_char, *const SdlAudioSpec, *mut SdlAudioSpec) -> u32,
    pub close: unsafe fn(u32),
    pub pause: unsafe fn(u32, c_int),
}

#[cfg(test)]
pub(crate) static mut TEST_CAPTURE: Option<TestCapture> = None;

unsafe fn open_capture(device: *const c_char, want: *const SdlAudioSpec, have: *mut SdlAudioSpec) -> u32 {
    #[cfg(test)]
    if let Some(t) = &TEST_CAPTURE {
        return (t.open)(device, want, have);
    }
    SDL_OpenAudioDevice(device, 1, want, have, 0)
}

unsafe fn close_capture(dev: u32) {
    #[cfg(test)]
    if let Some(t) = &TEST_CAPTURE {
        return (t.close)(dev);
    }
    SDL_CloseAudioDevice(dev)
}

unsafe fn pause_capture(dev: u32, pause_on: c_int) {
    #[cfg(test)]
    if let Some(t) = &TEST_CAPTURE {
        return (t.pause)(dev, pause_on);
    }
    SDL_PauseAudioDevice(dev, pause_on)
}

/// Tests: the fakes for the original C (its SDL calls are renamed to these).
#[cfg(test)]
mod test_exports {
    use super::*;
    #[no_mangle]
    unsafe extern "C" fn ft2_testOpenAudioDevice(device: *const c_char, _iscapture: c_int, want: *const SdlAudioSpec, have: *mut SdlAudioSpec, _allowed: c_int) -> u32 {
        open_capture(device, want, have)
    }
    #[no_mangle]
    unsafe extern "C" fn ft2_testCloseAudioDevice(dev: u32) {
        close_capture(dev)
    }
    #[no_mangle]
    unsafe extern "C" fn ft2_testPauseAudioDevice(dev: u32, pause_on: c_int) {
        pause_capture(dev, pause_on)
    }
}

macro_rules! vset {
    ($place:expr, $v:expr) => {
        write_volatile(addr_of_mut!($place), $v)
    };
}
macro_rules! vget {
    ($place:expr) => {
        read_volatile(addr_of!($place))
    };
}

/// After `samples` new samples: fills the preview buffer not being shown
/// once enough samples have come in.
unsafe fn update_preview(stereo: bool) {
    if samplesSampled >= PREVIEW_SAMPLES as i32 {
        samplesSampled -= PREVIEW_SAMPLES as i32;

        if oldPreviewSmpPos > 0 {
            let n = (currPreviewBufNum ^ 1) as usize;
            let pos = oldPreviewSmpPos as usize;
            let src = std::slice::from_raw_parts((*smpL).dataPtr as *const i16, pos + PREVIEW_SAMPLES);
            previewBufL[n].copy_from_slice(&src[pos..]);
            if stereo {
                let src = std::slice::from_raw_parts((*smpR).dataPtr as *const i16, pos + PREVIEW_SAMPLES);
                previewBufR[n].copy_from_slice(&src[pos..]);
            }
            vset!(drawSamplingBufferFlag, true);
        }

        oldPreviewSmpPos = (*smpL).length - PREVIEW_SAMPLES as i32;
    }
}

unsafe extern "C" fn stereoSamplingCallback(_userdata: *mut c_void, stream: *mut u8, len: c_int) {
    let samples = len >> 2;
    if instr[editor.curInstr as usize].is_null() || samples < 0 || samples > samplingBufferSize {
        return;
    }

    if !reallocateSmpData(smpL, (*smpL).length + samples, true) || !reallocateSmpData(smpR, (*smpR).length + samples, true) {
        vset!(drawSamplingBufferFlag, false);
        vset!(outOfMemoryFlag, true);
        return;
    }

    let n = samples as usize;
    let src = std::slice::from_raw_parts(stream as *const i16, n * 2);
    let dstL = std::slice::from_raw_parts_mut(((*smpL).dataPtr as *mut i16).add((*smpL).length as usize), n);
    let dstR = std::slice::from_raw_parts_mut(((*smpR).dataPtr as *mut i16).add((*smpR).length as usize), n);
    for i in 0..n {
        dstL[i] = src[i * 2];
        dstR[i] = src[i * 2 + 1];
    }

    (*smpL).length += samples;
    (*smpR).length += samples;

    if (*smpL).length > MAX_SAMPLE_LEN {
        // length overflow
        (*smpL).length -= samples;
        (*smpR).length -= samples;
        vset!(noMoreRoomFlag, true);
        return;
    }

    currSampleLen = (*smpL).length;

    // if we have gathered enough samples, fill the current display buffer
    samplesSampled += samples;
    update_preview(true);
}

unsafe extern "C" fn monoSamplingCallback(_userdata: *mut c_void, stream: *mut u8, len: c_int) {
    let samples = len >> 1;
    if instr[editor.curInstr as usize].is_null() || samples < 0 || samples > samplingBufferSize {
        return;
    }

    if !reallocateSmpData(smpL, (*smpL).length + samples, true) {
        vset!(drawSamplingBufferFlag, false);
        vset!(outOfMemoryFlag, true);
        return;
    }

    std::ptr::copy_nonoverlapping(stream as *const i16, ((*smpL).dataPtr as *mut i16).add((*smpL).length as usize), samples as usize);

    (*smpL).length += samples;
    if (*smpL).length > MAX_SAMPLE_LEN {
        // length overflow
        (*smpL).length -= samples;
        vset!(noMoreRoomFlag, true);
        return;
    }

    // if we have gathered enough samples, fill the current display buffer
    samplesSampled += samples;
    update_preview(false);

    currSampleLen = (*smpL).length;
}

#[no_mangle]
pub unsafe extern "C" fn stopSampling() {
    resumeAudio();
    mouseAnimOff();

    close_capture(recordDev);

    if !smpL.is_null() {
        fixSample(smpL);
    }
    if !smpR.is_null() {
        fixSample(smpR);
    }

    editor.samplingAudioFlag = false;

    updateSampleEditorSample();
    editor.updateCurInstr = true;
}

/// Min and max of `p[position..position+scanLen]`.
fn get_min_max16(p: &[i16], position: usize, scanLen: usize) -> (i16, i16) {
    p[position..position + scanLen].iter().fold((32767, -32768), |(mn, mx), &s| (mn.min(s), mx.max(s)))
}

fn scr2BufPos(x: i32) -> i32 {
    let dXScaleMul = PREVIEW_SAMPLES as f64 / SAMPLE_AREA_WIDTH as f64;
    (x as f64 * dXScaleMul) as i32
}

/// Draws one channel's preview around `center`, `height` pixels high.
unsafe fn draw_preview_channel(smpData: &[i16; PREVIEW_SAMPLES], center: i32, height: i32) {
    let mut oldMin = center;
    let mut oldMax = center;

    for x in 0..SAMPLE_AREA_WIDTH {
        let smpIdx = scr2BufPos(x);
        let smpNum = (scr2BufPos(x + 1) - smpIdx).min(PREVIEW_SAMPLES as i32 - smpIdx);
        if smpNum <= 0 {
            continue;
        }

        let (min, max) = get_min_max16(smpData, smpIdx as usize, smpNum as usize);
        let min = (center - ((min as i32 * height) >> 16)) as i16 as i32;
        let max = (center - ((max as i32 * height) >> 16)) as i16 as i32;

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

unsafe fn drawSamplingPreview() {
    // clear sample data area
    let fb = std::slice::from_raw_parts_mut(video.frameBuffer.add(174 * SCREEN_W), SAMPLE_AREA_WIDTH as usize * SAMPLE_AREA_HEIGHT as usize);
    fb.fill(0);

    let n = currPreviewBufNum as usize;
    if sampleInStereo {
        hLine(0, SAMPLE_L_CENTER as u16, SAMPLE_AREA_WIDTH as u16, PAL_DESKTOP); // draw center line
        hLine(0, SAMPLE_R_CENTER as u16, SAMPLE_AREA_WIDTH as u16, PAL_DESKTOP); // draw center line

        // (the C draws both channels in one loop: per x, left then right)
        let (l, r) = (&previewBufL[n], &previewBufR[n]);
        let mut old = [(SAMPLE_L_CENTER, SAMPLE_L_CENTER), (SAMPLE_R_CENTER, SAMPLE_R_CENTER)];
        for x in 0..SAMPLE_AREA_WIDTH {
            let smpIdx = scr2BufPos(x);
            let smpNum = (scr2BufPos(x + 1) - smpIdx).min(PREVIEW_SAMPLES as i32 - smpIdx);
            if smpNum <= 0 {
                continue;
            }
            for (ch, (data, center)) in [(l, SAMPLE_L_CENTER), (r, SAMPLE_R_CENTER)].into_iter().enumerate() {
                let (min, max) = get_min_max16(data, smpIdx as usize, smpNum as usize);
                let min = (center - ((min as i32 * STEREO_SAMPLE_HEIGHT) >> 16)) as i16 as i32;
                let max = (center - ((max as i32 * STEREO_SAMPLE_HEIGHT) >> 16)) as i16 as i32;
                let (oldMin, oldMax) = old[ch];

                if x != 0 {
                    if min > oldMax {
                        sampleLine(x - 1, x, oldMax, min);
                    }
                    if max < oldMin {
                        sampleLine(x - 1, x, oldMin, max);
                    }
                }

                sampleLine(x, x, max, min);
                old[ch] = (min, max);
            }
        }
    } else {
        hLine(0, SAMPLE_CENTER as u16, SAMPLE_AREA_WIDTH as u16, PAL_DESKTOP); // draw center line
        draw_preview_channel(&previewBufL[n], SAMPLE_CENTER, MONO_SAMPLE_HEIGHT);
    }
}

unsafe fn message(text: &CStr) {
    okBox(0, c"System message".as_ptr(), text.as_ptr(), None);
}

#[no_mangle]
pub unsafe extern "C" fn handleSamplingUpdates() {
    if vget!(outOfMemoryFlag) {
        vset!(outOfMemoryFlag, false);
        stopSampling();
        message(c"Not enough memory!");
        return;
    }

    if vget!(noMoreRoomFlag) {
        vset!(noMoreRoomFlag, false);
        stopSampling();
        message(c"Not more room in sample!");
        return;
    }

    if vget!(drawSamplingBufferFlag) {
        vset!(drawSamplingBufferFlag, false);

        drawSamplingPreview();
        currPreviewBufNum ^= 1;
    }

    // clear and draw new sample length number
    fillRect(536, 362, 56, 10, PAL_DESKTOP);
    hexOut(536, 362, PAL_FORGRND, currSampleLen as u32, 8);
}

/// Sets up a sample slot for sampling into.
unsafe fn init_sample(smpNum: u8, rate: u32) -> *mut Sample {
    let s = &mut (*instr[editor.curInstr as usize]).smp[smpNum as usize] as *mut Sample;
    freeSample(editor.curInstr as i16, smpNum as i16); // also sets pan to 128 and vol to 64
    setSampleC4Hz(s, rate as f64);
    (*s).flags |= SAMPLE_16BIT;
    s
}

unsafe fn set_name(s: *mut Sample, name: &CStr) {
    let b = name.to_bytes_with_nul();
    std::ptr::copy_nonoverlapping(b.as_ptr() as *const c_char, (*s).name.as_mut_ptr(), b.len());
}

#[no_mangle]
pub unsafe extern "C" fn startSampling() {
    if editor.samplingAudioFlag || editor.curInstr == 0 {
        return;
    }

    let result = okBox(5, c"System request".as_ptr(), c"Stereo sampling will use the next sample slot. While ongoing, press any key to stop.".as_ptr(), None);
    if result == 0 || result == 3 {
        return;
    }

    sampleInStereo = result == 2;
    mouseAnimOn();

    // (the C keeps the previous session's sample pointers, so stopSampling()
    // would fix those samples again, or a freed instrument's)
    smpL = std::ptr::null_mut();
    smpR = std::ptr::null_mut();

    samplingRate = match config.audioInputFreq {
        INPUT_FREQ_44KHZ => 44100,
        INPUT_FREQ_96KHZ => 96000,
        _ => 48000, // INPUT_FREQ_48KHZ
    };

    let want = SdlAudioSpec {
        freq: samplingRate as c_int,
        format: AUDIO_S16,
        channels: if sampleInStereo { 2 } else { 1 },
        silence: 0,
        samples: SAMPLING_BUFFER_SIZE,
        padding: 0,
        size: 0,
        callback: Some(if sampleInStereo { stereoSamplingCallback } else { monoSamplingCallback }),
        userdata: std::ptr::null_mut(),
    };
    let mut have: SdlAudioSpec = std::mem::zeroed();

    let mut device = audio.currInputDevice as *const c_char;
    if !device.is_null() && CStr::from_ptr(device) == DEFAULT_AUDIO_DEV_STR {
        device = std::ptr::null(); // force default device
    }

    recordDev = open_capture(device, &want, &mut have);
    if recordDev == 0 {
        message(c"Couldn't open the input device! Try adjusting the input rate at the config screen.");
        return;
    }

    samplingRate = have.freq as u32;
    samplingBufferSize = have.samples as i32;

    pauseAudio();

    if instr[editor.curInstr as usize].is_null() && !allocateInstr(editor.curInstr as i16) {
        stopSampling();
        message(c"Not enough memory!");
        return;
    }

    if sampleInStereo && editor.curSmp as usize + 1 >= MAX_SMP_PER_INST {
        stopSampling();
        message(c"Error: No free sample slot for the right channel!");
        return;
    }

    smpL = init_sample(editor.curSmp, samplingRate);

    if sampleInStereo {
        smpR = init_sample(editor.curSmp + 1, samplingRate);

        set_name(smpL, c"Left sample");
        (*smpL).panning = 0;

        set_name(smpR, c"Right sample");
        (*smpR).panning = 255;
    } else {
        set_name(smpL, c"Mono sample");
    }

    previewBufL = [[0; PREVIEW_SAMPLES]; 2];
    previewBufR = [[0; PREVIEW_SAMPLES]; 2];
    currPreviewBufNum = 0;

    samplesSampled = 0;
    currSampleLen = 0;
    oldPreviewSmpPos = 0;
    vset!(noMoreRoomFlag, false);
    vset!(outOfMemoryFlag, false);
    vset!(drawSamplingBufferFlag, false);

    updateSampleEditorSample();
    updateSampleEditor();
    setSongModifiedFlag();

    editor.samplingAudioFlag = true;
    pause_capture(recordDev, 0);
}

/// Tests: the module's state as text (same format as the reference group's
/// `ref_samplingDump()`).
#[cfg(test)]
pub(crate) unsafe fn test_dump() -> String {
    let sum = |b: &[[i16; PREVIEW_SAMPLES]; 2]| -> u64 {
        b.iter().flatten().fold(0u64, |h, &v| h.wrapping_mul(31).wrapping_add(v as u16 as u64))
    };
    format!(
        "stereo={} draw={} oom={} noroom={} sampled={} bufsize={} curbuf={} oldpos={} len={} rate={} dev={} prevL={:x} prevR={:x}",
        sampleInStereo as i32,
        drawSamplingBufferFlag as i32,
        outOfMemoryFlag as i32,
        noMoreRoomFlag as i32,
        samplesSampled,
        samplingBufferSize,
        currPreviewBufNum,
        oldPreviewSmpPos,
        currSampleLen,
        samplingRate,
        recordDev,
        sum(&previewBufL),
        sum(&previewBufR),
    )
}
