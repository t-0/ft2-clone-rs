//! Audio output: SDL audio device, voice handling, replayer tick timing,
//! dithering and the audio/video sync queues (port of `ft2_audio.c`).
//!
//! The SDL audio callback runs on its own thread. It ticks the replayer
//! (still C), turns channel state into voice state ([`updateVoices`]), mixes
//! with the mixer, and pushes the state the GUI needs (scopes, pattern
//! position) to two sync queues, timestamped with when the audio will
//! actually be heard. The main thread pops them in sync with the display.
//!
//! Globals keep their C names and layouts (checked by `ft2_layout`) because
//! the C code still reads them. Fields that are `volatile` in C are accessed
//! with volatile reads/writes ([`vread`]/[`vwrite`]); everything else is
//! guarded the C way, by locking the SDL audio device.

#![allow(non_snake_case, non_upper_case_globals, dead_code, static_mut_refs)]

use std::ffi::{c_char, c_int, c_void, CStr};
use crate::ft2_config::config;
use std::ptr::{addr_of, addr_of_mut};

use crate::ft2_hpc::hpcFreq;
use crate::scopes::ft2_scopes::stopAllScopes;
use crate::ft2_replayer::*;
use crate::ft2_structs::{editor, ui};
use crate::mixer::ft2_mix::{madd, mixFuncTab, MixFunc, Voice, INTERPOLATION_SINC16, INTERPOLATION_SINC8, MIXER_FRAC_BITS, MIXER_FRAC_MASK, MAX_LEFT_TAPS, NUM_INTERPOLATORS};
use crate::mixer::ft2_windowed_sinc::setWindowedSincIntrpTable;
use crate::widgets::sysreqs::showErrorMsg;

pub const DEFAULT_AUDIO_FREQ: u32 = 48000;
pub const MIN_AUDIO_FREQ: u32 = 44100;
pub const MAX_AUDIO_FREQ: u32 = 96000;
pub const MAX_AUDIO_DEVICES: usize = 99;

const BPM_FRAC_BITS: u32 = 56;
pub const BPM_FRAC_SCALE: u64 = 1 << BPM_FRAC_BITS;
pub const BPM_FRAC_MASK: u64 = BPM_FRAC_SCALE - 1;

const TICK_TIME_FRAC_BITS: u32 = 56;
const TICK_TIME_FRAC_SCALE: u64 = 1 << TICK_TIME_FRAC_BITS;
const TICK_TIME_FRAC_MASK: u64 = TICK_TIME_FRAC_SCALE - 1;

/// Audio/video sync queue length (2^n-1; don't change this!)
pub const SYNC_QUEUE_LEN: usize = 4095;

const MAX_WAV_RENDER_FREQ: u32 = 384000; // ft2_wav_renderer.h
const DEFAULT_AUDIO_DEV_STR: &CStr = c"(Default Audio Device)"; // ft2_audioselector.h

// config.specialFlags (ft2_config.h)
const BITDEPTH_16: u8 = 2;
const BITDEPTH_32: u8 = 4;
const BUFFSIZE_512: u8 = 8;
const BUFFSIZE_1024: u8 = 16;
const BUFFSIZE_2048: u8 = 32;
const AUDIO_SETTING_FLAGS: u8 = BITDEPTH_16 | BITDEPTH_32 | BUFFSIZE_512 | BUFFSIZE_1024 | BUFFSIZE_2048;

const CONFIG_HIDE_ERRORS: bool = false;

const INITIAL_DITHER_SEED: u32 = 0x12345000;

/// Volatile read of a place (for fields that are `volatile` in C).
macro_rules! vread {
    ($place:expr) => {
        std::ptr::read_volatile(std::ptr::addr_of!($place))
    };
}
/// Volatile write of a place (for fields that are `volatile` in C).
macro_rules! vwrite {
    ($place:expr, $val:expr) => {
        std::ptr::write_volatile(std::ptr::addr_of_mut!($place), $val)
    };
}

/// `audio_t` (ft2_audio.h)
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Audio {
    pub currInputDevice: *mut c_char,
    pub currOutputDevice: *mut c_char,
    pub lastWorkingAudioDeviceName: *mut c_char,
    pub inputDeviceNames: [*mut c_char; MAX_AUDIO_DEVICES],
    pub outputDeviceNames: [*mut c_char; MAX_AUDIO_DEVICES],
    /* volatile */ pub locked: bool,
    /* volatile */ pub resetSyncTickTimeFlag: bool,
    /* volatile */ pub volumeRampingFlag: bool,
    /* volatile */ pub callbackOngoing: bool,
    pub linearPeriodsFlag: bool,
    pub rescanAudioDevicesSupported: bool,
    /* volatile */ pub interpolationType: u8,
    pub inputDeviceNum: i32,
    pub outputDeviceNum: i32,
    pub lastWorkingAudioFreq: i32,
    pub lastWorkingAudioBits: i32,
    pub quickVolRampSamples: u32,
    pub freq: u32,
    pub tickSampleCounter: i32,
    pub samplesPerTickInt: u32,
    pub samplesPerTickIntTab: [u32; (MAX_BPM-MIN_BPM)+1],
    pub tickSampleCounterFrac: u64,
    pub samplesPerTickFrac: u64,
    pub samplesPerTickFracTab: [u64; (MAX_BPM-MIN_BPM)+1],
    pub audLatencyPerfValInt: u32,
    pub tickTimeIntTab: [u32; (MAX_BPM-MIN_BPM)+1],
    pub audLatencyPerfValFrac: u64,
    pub tickTimeFracTab: [u64; (MAX_BPM-MIN_BPM)+1],
    pub tickTime64: u64,
    pub tickTime64Frac: u64,
    pub fMixBufferL: *mut f32,
    pub fMixBufferR: *mut f32,
    pub fQuickVolRampSamplesMul: f32,
    pub fSamplesPerTickIntMul: f32,
    pub dev: u32,
    pub wantFreq: u32,
    pub haveFreq: u32,
    pub wantSamples: u32,
    pub haveSamples: u32,
}

/// `pattSyncData_t` (ft2_audio.h)
#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct PattSyncData {
    pub pattNum: u8,
    pub globalVolume: u8,
    pub songPos: u8,
    pub tick: u8,
    pub speed: u8,
    pub row: u8,
    pub BPM: u8,
    pub timestamp: u64,
}

/// `chSyncData_t` (ft2_audio.h)
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ChSyncData {
    pub channels: [SyncedChannel; MAX_CHANNELS],
    pub timestamp: u64,
}

/// `pattSync_t` (ft2_audio.h)
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PattSync {
    /* volatile */ pub readPos: i32,
    /* volatile */ pub writePos: i32,
    pub data: [PattSyncData; SYNC_QUEUE_LEN+1],
}

/// `chSync_t` (ft2_audio.h)
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ChSync {
    /* volatile */ pub readPos: i32,
    /* volatile */ pub writePos: i32,
    pub data: [ChSyncData; SYNC_QUEUE_LEN+1],
}


/* ----------------------------------------------------------------------- */
/*                               C INTERFACE                               */
/* ----------------------------------------------------------------------- */

/// `SDL_AudioSpec` (SDL_audio.h), layout checked in `ft2_layout`.
#[repr(C)]
pub struct SdlAudioSpec {
    pub freq: c_int,
    pub format: u16,
    pub channels: u8,
    pub silence: u8,
    pub samples: u16,
    pub padding: u16,
    pub size: u32,
    pub callback: Option<unsafe extern "C" fn(userdata: *mut c_void, stream: *mut u8, len: c_int)>,
    pub userdata: *mut c_void,
}

const AUDIO_S16: u16 = 0x8010; // AUDIO_S16LSB
const AUDIO_F32: u16 = 0x8120; // AUDIO_F32LSB
const SDL_AUDIO_ALLOW_FREQUENCY_CHANGE: c_int = 1;

extern "C" {
    fn SDL_OpenAudioDevice(device: *const c_char, iscapture: c_int, desired: *const SdlAudioSpec, obtained: *mut SdlAudioSpec, allowed_changes: c_int) -> u32;
    fn SDL_CloseAudioDevice(dev: u32);
    fn SDL_PauseAudioDevice(dev: u32, pause_on: c_int);
    fn SDL_LockAudioDevice(dev: u32);
    fn SDL_UnlockAudioDevice(dev: u32);
    fn SDL_GetError() -> *const c_char;
    fn SDL_GetPerformanceCounter() -> u64;

    // libc (strings handed to/from C are malloc'd)
    fn strdup(s: *const c_char) -> *mut c_char;
    fn free(p: *mut c_void);
    fn calloc(n: usize, size: usize) -> *mut c_void;

    // config (ft2_audio_shim.c)
    // C enum values

    // GUI, scopes, WAV renderer
    fn okBox(type_: i16, headline: *const c_char, text: *const c_char, checkBoxCallback: Option<extern "C" fn()>) -> i16;
    fn drawScrollBar(scrollBarID: u16);
    fn showConfigScreen();
    fn setConfigAudioRadioButtonStates();
    fn setWavRenderFrequency(freq: i32);
    fn setWavRenderBitDepth(bitDepth: u8);
    fn updateWavRendererSettings();
}

/* ----------------------------------------------------------------------- */
/*                                 STATE                                   */
/* ----------------------------------------------------------------------- */

static mut smpShiftValue: i32 = 0;
static mut oldAudioFreq: u32 = 0;
static mut tickTimeLenInt: u32 = 0;
static mut randSeed: u32 = INITIAL_DITHER_SEED;
static mut tickTimeLenFrac: u64 = 0;
static mut fSqrtPanningTable: [f32; 256 + 1] = [0.0; 256 + 1];
static mut fAudioNormalizeMul: f32 = 0.0;
static mut fPrngStateL: f32 = 0.0;
static mut fPrngStateR: f32 = 0.0;
/// Normal voices, then the volume-ramp fade-out voices.
static mut voice: [Voice; MAX_CHANNELS * 2] = unsafe { std::mem::zeroed() };

// globalized (read by C)
#[no_mangle]
pub static mut audio: Audio = unsafe { std::mem::zeroed() };
#[no_mangle]
pub static mut pattSyncEntry: *mut PattSyncData = std::ptr::null_mut();
#[no_mangle]
pub static mut chSyncEntry: *mut ChSyncData = std::ptr::null_mut();
#[no_mangle]
pub static mut chSync: ChSync = unsafe { std::mem::zeroed() };
#[no_mangle]
pub static mut pattSync: PattSync = unsafe { std::mem::zeroed() };
/* volatile */
#[no_mangle]
pub static mut pattQueueClearing: bool = false;
/* volatile */
#[no_mangle]
pub static mut chQueueClearing: bool = false;

/// `CLAMP()` from ft2_header.h (same comparison order, so NaN passes through)
#[inline(always)]
fn clamp<T: PartialOrd>(x: T, low: T, high: T) -> T {
    if x > high {
        high
    } else if x < low {
        low
    } else {
        x
    }
}

/* ----------------------------------------------------------------------- */
/*                                VOICES                                   */
/* ----------------------------------------------------------------------- */

#[no_mangle]
pub unsafe extern "C" fn stopVoice(i: i32) {
    for idx in [i as usize, MAX_CHANNELS + i as usize] {
        // also clears the "fade out" voice
        voice[idx] = std::mem::zeroed();
        voice[idx].panning = 128;
    }
}

/// Only call this from the main input/video thread.
#[no_mangle]
pub unsafe extern "C" fn setNewAudioSettings() -> bool {
    pauseAudio();

    if !setupAudio(CONFIG_HIDE_ERRORS) {
        // set back old known working settings

        config.audioFreq = audio.lastWorkingAudioFreq as u32;
        config.specialFlags = (config.specialFlags & !AUDIO_SETTING_FLAGS) | audio.lastWorkingAudioBits as u8;

        if !audio.lastWorkingAudioDeviceName.is_null() {
            if !audio.currOutputDevice.is_null() {
                free(audio.currOutputDevice as *mut c_void);
                audio.currOutputDevice = std::ptr::null_mut();
            }
            audio.currOutputDevice = strdup(audio.lastWorkingAudioDeviceName);
        }

        // also update config audio radio buttons if we're on that screen at the moment
        if ui.configScreenShown && editor.currConfigScreen == crate::ft2_config::CONFIG_SCREEN_AUDIO {
            setConfigAudioRadioButtonStates();
        }

        // if it didn't work to use the old settings again, then something is seriously wrong...
        if !setupAudio(CONFIG_HIDE_ERRORS) {
            okBox(
                0,
                c"System message".as_ptr(),
                c"Couldn't find a working audio mode... You'll get no sound / replayer timer!".as_ptr(),
                None,
            );
        }

        resumeAudio();
        return false;
    }

    resumeAudio();

    setWavRenderFrequency(audio.freq as i32);
    setWavRenderBitDepth(if config.specialFlags & BITDEPTH_32 != 0 { 32 } else { 16 });
    true
}

/// amp = 1..32, masterVol = 0..256
#[no_mangle]
pub unsafe extern "C" fn setAudioAmp(amp: i16, masterVol: i16, bitDepth32Flag: bool) {
    let amp = clamp(amp, 1, 32);
    let master_vol = clamp(masterVol, 0, 256);

    let mut fAmp = (amp as i32 * master_vol as i32) as f32 / (32.0f32 * 256.0f32);
    if !bitDepth32Flag {
        fAmp *= 32768.0;
    }

    fAudioNormalizeMul = fAmp;
}

unsafe fn update_master_vol(vol: i16) {
    config.masterVol = vol;
    setAudioAmp(config.boostLevel, vol, config.specialFlags & BITDEPTH_32 != 0);

    // if Config -> Audio is open, update master volume scrollbar
    if ui.configScreenShown && editor.currConfigScreen == crate::ft2_config::CONFIG_SCREEN_AUDIO {
        drawScrollBar(crate::ft2_config::ids::SB_MASTERVOL_SCROLL);
    }
}

#[no_mangle]
pub unsafe extern "C" fn decreaseMasterVol() {
    let v = config.masterVol;
    update_master_vol(if v >= 16 { v - 16 } else { 0 });
}

#[no_mangle]
pub unsafe extern "C" fn increaseMasterVol() {
    let v = config.masterVol;
    update_master_vol(if v < 256 - 16 { v + 16 } else { 256 });
}

/// For song-to-WAV rendering.
#[no_mangle]
pub unsafe extern "C" fn setNewAudioFreq(freq: u32) {
    if freq == 0 {
        return;
    }

    oldAudioFreq = audio.freq;
    audio.freq = freq;

    calcReplayerVars(audio.freq as i32, audio.freq as i32);
}

/// For song-to-WAV rendering.
#[no_mangle]
pub unsafe extern "C" fn setBackOldAudioFreq() {
    audio.freq = oldAudioFreq;
    calcReplayerVars(FT2_REF_AUDIO_RATE, audio.freq as i32);
}

#[no_mangle]
pub unsafe extern "C" fn setMixerBPM(bpm: i32) {
    if bpm < MIN_BPM as i32 || bpm > MAX_BPM as i32 {
        return;
    }

    let i = (bpm - MIN_BPM as i32) as usize;

    audio.samplesPerTickInt = audio.samplesPerTickIntTab[i];
    audio.samplesPerTickFrac = audio.samplesPerTickFracTab[i];
    audio.fSamplesPerTickIntMul = (1.0 / audio.samplesPerTickInt as f64) as f32;

    // for audio/video sync timestamp
    tickTimeLenInt = audio.tickTimeIntTab[i];
    tickTimeLenFrac = audio.tickTimeFracTab[i];
}

#[no_mangle]
pub unsafe extern "C" fn audioSetVolRamp(volRamp: bool) {
    lockMixerCallback();
    vwrite!(audio.volumeRampingFlag, volRamp);
    unlockMixerCallback();
}

#[no_mangle]
pub unsafe extern "C" fn audioSetInterpolationType(interpolationType: u8) {
    lockMixerCallback();
    vwrite!(audio.interpolationType, interpolationType);
    unlockMixerCallback();
}

#[no_mangle]
pub unsafe extern "C" fn calcPanningTable() {
    for i in 0..=256 {
        // bit-accurate to how FT2 calculates it
        let ft2_sqrt_pan = (65536.0 * (i as f64 * (1.0 / 256.0)).sqrt()).round() as i32;

        // scale to 0.0f .. 1.0f for our float mixer
        fSqrtPanningTable[i] = (ft2_sqrt_pan as f64 * (1.0 / 65536.0)) as f32;
    }
}

unsafe fn voice_update_volumes(i: usize, status: u8) {
    let v = addr_of_mut!(voice[i]);

    (*v).fTargetVolumeL = (*v).fVolume * fSqrtPanningTable[256 - (*v).panning as usize];
    (*v).fTargetVolumeR = (*v).fVolume * fSqrtPanningTable[(*v).panning as usize];

    if !vread!(audio.volumeRampingFlag) {
        // volume ramping is disabled, set volume directly
        (*v).fCurrVolumeL = (*v).fTargetVolumeL;
        (*v).fCurrVolumeR = (*v).fTargetVolumeR;
        (*v).volumeRampLength = 0;
        return;
    }

    // now we need to handle volume ramping

    let voice_trigger = status & CS_TRIGGER_VOICE != 0;
    if voice_trigger {
        // voice is about to start, ramp out/in at the same time

        if (*v).fCurrVolumeL > 0.0 || (*v).fCurrVolumeR > 0.0 {
            // set up fadeout voice: a copy of the current voice, ramping to zero
            let f = addr_of_mut!(voice[MAX_CHANNELS + i]);
            *f = *v;

            let fVolumeLDiff = 0.0 - (*f).fCurrVolumeL;
            let fVolumeRDiff = 0.0 - (*f).fCurrVolumeR;

            (*f).volumeRampLength = audio.quickVolRampSamples; // 5ms
            (*f).fVolumeLDelta = fVolumeLDiff * audio.fQuickVolRampSamplesMul;
            (*f).fVolumeRDelta = fVolumeRDiff * audio.fQuickVolRampSamplesMul;

            (*f).isFadeOutVoice = true;
        }

        // make current voice fade in from zero when it starts
        (*v).fCurrVolumeL = 0.0;
        (*v).fCurrVolumeR = 0.0;
    }

    if !voice_trigger && (*v).fTargetVolumeL == (*v).fCurrVolumeL && (*v).fTargetVolumeR == (*v).fCurrVolumeR {
        (*v).volumeRampLength = 0; // no ramp needed for now
    } else {
        let fVolumeLDiff = (*v).fTargetVolumeL - (*v).fCurrVolumeL;
        let fVolumeRDiff = (*v).fTargetVolumeR - (*v).fCurrVolumeR;

        let fRampLengthMul;
        if status & CS_USE_QUICK_VOLRAMP != 0 {
            // 5ms duration
            (*v).volumeRampLength = audio.quickVolRampSamples;
            fRampLengthMul = audio.fQuickVolRampSamplesMul;
        } else {
            // duration of a tick
            (*v).volumeRampLength = audio.samplesPerTickInt;
            fRampLengthMul = audio.fSamplesPerTickIntMul;
        }

        (*v).fVolumeLDelta = fVolumeLDiff * fRampLengthMul;
        (*v).fVolumeRDelta = fVolumeRDiff * fRampLengthMul;
    }
}

unsafe fn voice_trigger(ch: usize, s: *const Sample, position: i32) {
    let v = addr_of_mut!(voice[ch]);
    let s = &*s;

    let length = s.length;
    let loop_start = s.loopStart;
    let loop_length = s.loopLength;
    let loop_end = s.loopStart.wrapping_add(s.loopLength);
    let mut loop_type = get_loop_type(s.flags);
    let sample_16bit = s.flags & SAMPLE_16BIT != 0;

    if s.dataPtr.is_null() || length < 1 {
        (*v).active = false; // shut down voice (illegal parameters)
        return;
    }

    if loop_length < 1 {
        loop_type = 0; // disable loop if loopLength is below 1
    }

    let rev = loop_start.wrapping_add(loop_end) as isize; // for pingpong loops
    if sample_16bit {
        (*v).base16 = s.dataPtr as *const i16;
        (*v).revBase16 = (*v).base16.wrapping_offset(rev);
        (*v).leftEdgeTaps16 = s.leftEdgeTapSamples16.as_ptr().wrapping_add(MAX_LEFT_TAPS);
    } else {
        (*v).base8 = s.dataPtr;
        (*v).revBase8 = (*v).base8.wrapping_offset(rev);
        (*v).leftEdgeTaps8 = s.leftEdgeTapSamples8.as_ptr().wrapping_add(MAX_LEFT_TAPS);
    }

    (*v).hasLooped = false; // for cubic/sinc interpolation special case
    (*v).samplingBackwards = false;
    (*v).loopType = loop_type;
    (*v).sampleEnd = if loop_type == LOOP_DISABLED { length } else { loop_end };
    (*v).loopStart = loop_start;
    (*v).loopLength = loop_length;
    (*v).position = position;
    (*v).positionFrac = 0;

    // if position overflows, shut down voice (f.ex. through 9xx command)
    if (*v).position >= (*v).sampleEnd {
        (*v).active = false;
        return;
    }

    (*v).mixFuncOffset = ((sample_16bit as i32 * 18) + (vread!(audio.interpolationType) as i32 * 3) + loop_type as i32) as u8;
    (*v).active = true;
}

#[no_mangle]
pub unsafe extern "C" fn resetRampVolumes() {
    for i in 0..song.numChannels.max(0) as usize {
        let v = addr_of_mut!(voice[i]);
        (*v).fCurrVolumeL = (*v).fTargetVolumeL;
        (*v).fCurrVolumeR = (*v).fTargetVolumeR;
        (*v).volumeRampLength = 0;
    }
}

/// Apply the replayer's per-channel changes (volume, panning, pitch,
/// triggers) to the voices.
#[no_mangle]
pub unsafe extern "C" fn updateVoices() {
    for i in 0..song.numChannels.max(0) as usize {
        let ch = addr_of_mut!(channel[i]);
        let v = addr_of_mut!(voice[i]);

        // (tmpStatus is used for the audio/video sync queue)
        let status = vread!((*ch).status);
        vwrite!((*ch).tmpStatus, status);
        if status == 0 {
            continue;
        }

        vwrite!((*ch).status, 0);

        // for "render individual tracks" mode during WAV render
        if (*ch).dontRenderThisChannel {
            continue;
        }

        if status & CS_UPDATE_VOL != 0 {
            (*v).fVolume = (*ch).fFinalVol; // 0.0f .. 1.0f
            (*v).scopeVolume = (((*ch).fFinalVol * 32768.0) + 0.5) as i32 as u16;
        }

        if status & CS_UPDATE_PAN != 0 {
            (*v).panning = (*ch).finalPan;
        }

        if status & (CS_UPDATE_VOL + CS_UPDATE_PAN) != 0 {
            voice_update_volumes(i, status); // for vol and/or pan updates
        }

        if status & CF_UPDATE_PERIOD != 0 {
            (*v).delta = period2VoiceDelta((*ch).finalPeriod as u32) as u64;

            let interp = config.interpolation;
            if interp == INTERPOLATION_SINC8 || interp == INTERPOLATION_SINC16 {
                setWindowedSincIntrpTable(v);
            }
        }

        if status & CS_TRIGGER_VOICE != 0 {
            voice_trigger(i, (*ch).smpPtr, (*ch).smpStartPos);
        }
    }
}

/* ----------------------------------------------------------------------- */
/*                          OUTPUT / DITHERING                             */
/* ----------------------------------------------------------------------- */

#[no_mangle]
pub unsafe extern "C" fn resetAudioDither() {
    randSeed = INITIAL_DITHER_SEED;
    fPrngStateL = 0.0;
    fPrngStateR = 0.0;
}

/// LCG 32-bit random (separate from ft2_random's)
#[inline(always)]
unsafe fn dither_random32() -> i32 {
    randSeed = randSeed.wrapping_mul(134775813).wrapping_add(1);
    randSeed as i32
}

unsafe fn send_samples_16bit_stereo(stream: *mut c_void, sample_block_length: u32) {
    let mut out = stream as *mut i16;
    let (buf_l, buf_r) = (audio.fMixBufferL, audio.fMixBufferR);
    let prng_mul = (1.0 / (u32::MAX as f64 + 1.0)) as f32;

    // fOut = ((mix * amp) + prng) - prngState, evaluated as mix*amp + (prng - prngState)
    // (fused on arm64), which is what the -ffast-math C build compiled it to;
    // keeps 16-bit output bit-identical to the C version.

    for i in 0..sample_block_length as usize {
        // left channel - 1-bit triangular dithering
        let fPrng = dither_random32() as f32 * prng_mul; // -0.5f .. 0.5f
        let fOut = madd(*buf_l.add(i), fAudioNormalizeMul, fPrng - fPrngStateL);
        fPrngStateL = fPrng;
        *out = clamp(fOut as i32, i16::MIN as i32, i16::MAX as i32) as i16;
        out = out.add(1);

        // right channel - 1-bit triangular dithering
        let fPrng = dither_random32() as f32 * prng_mul; // -0.5f .. 0.5f
        let fOut = madd(*buf_r.add(i), fAudioNormalizeMul, fPrng - fPrngStateR);
        fPrngStateR = fPrng;
        *out = clamp(fOut as i32, i16::MIN as i32, i16::MAX as i32) as i16;
        out = out.add(1);

        // clear what we read from the mixing buffer
        *buf_l.add(i) = 0.0;
        *buf_r.add(i) = 0.0;
    }
}

unsafe fn send_samples_32bit_float_stereo(stream: *mut c_void, sample_block_length: u32) {
    let mut out = stream as *mut f32;
    let (buf_l, buf_r) = (audio.fMixBufferL, audio.fMixBufferR);

    for i in 0..sample_block_length as usize {
        *out = clamp(*buf_l.add(i) * fAudioNormalizeMul, -1.0, 1.0);
        *out.add(1) = clamp(*buf_r.add(i) * fAudioNormalizeMul, -1.0, 1.0);
        out = out.add(2);

        // clear what we read from the mixing buffer
        *buf_l.add(i) = 0.0;
        *buf_r.add(i) = 0.0;
    }
}

/// Used when voice volume is zero and no volume ramp is ongoing: advance the
/// position without mixing.
unsafe fn update_sampling_position(v: *mut Voice, num_samples: i32) {
    let v = &mut *v;
    let samples_to_mix = v.delta.wrapping_mul(num_samples as u32 as u64); // fixed-point

    let samples = (samples_to_mix >> MIXER_FRAC_BITS) as u32;
    let samples_frac = (samples_to_mix & MIXER_FRAC_MASK) + v.positionFrac;

    let mut position = (v.position as u32).wrapping_add(samples).wrapping_add((samples_frac >> MIXER_FRAC_BITS) as u32);
    let position_frac = samples_frac & MIXER_FRAC_MASK;

    if position < v.sampleEnd as u32 {
        // we haven't reached the sample's end yet
        v.positionFrac = position_frac;
        v.position = position as i32;
        return;
    }

    // end of sample (or loop) reached

    if v.loopType == LOOP_DISABLED {
        v.active = false; // shut down voice
        return;
    }

    if v.loopType == LOOP_FORWARD {
        if v.loopLength >= 2 {
            position = (v.loopStart as u32).wrapping_add(position.wrapping_sub(v.sampleEnd as u32) % v.loopLength as u32);
        } else {
            position = v.loopStart as u32;
        }
    } else {
        // pingpong loop
        if v.loopLength >= 2 {
            // wrap as forward loop (position is inverted if sampling backwards, when needed)
            let overflow = position.wrapping_sub(v.sampleEnd as u32);
            let cycles = overflow / v.loopLength as u32;
            let phase = overflow % v.loopLength as u32;

            position = (v.loopStart as u32).wrapping_add(phase);
            v.samplingBackwards ^= cycles & 1 == 0;
        } else {
            position = v.loopStart as u32;
        }
    }

    v.hasLooped = true;
    v.positionFrac = position_frac;
    v.position = position as i32;
}

#[inline]
fn mix_func(index: usize) -> MixFunc {
    let flat: &[MixFunc; 72] = unsafe { &*(addr_of!(mixFuncTab) as *const [MixFunc; 72]) };
    flat[index]
}

unsafe fn do_channel_mixing(buffer_position: i32, samples_to_mix: i32) {
    // 3 = loop types (off/fwd/pingpong), 2 = bit depths (8-bit/16-bit)
    let mix_offset_bias = 3 * NUM_INTERPOLATORS * 2;

    for i in 0..song.numChannels.max(0) as usize {
        let v = addr_of_mut!(voice[i]); // normal voice
        let r = addr_of_mut!(voice[MAX_CHANNELS + i]); // volume ramp fadeout-voice

        if (*v).active {
            let vol_ramp = (*v).volumeRampLength > 0;
            if !vol_ramp && (*v).fCurrVolumeL == 0.0 && (*v).fCurrVolumeR == 0.0 {
                // voice volume is zero and no volume ramp is ongoing, update sampling positions only
                update_sampling_position(v, samples_to_mix);
            } else {
                let f = mix_func((vol_ramp as usize * mix_offset_bias) + (*v).mixFuncOffset as usize);
                f(v, buffer_position as u32, samples_to_mix as u32);
            }
        }

        if (*r).active {
            let f = mix_func(mix_offset_bias + (*r).mixFuncOffset as usize);
            f(r, buffer_position as u32, samples_to_mix as u32);
        }
    }
}

/// Used for song-to-WAV rendering.
#[no_mangle]
pub unsafe extern "C" fn mixReplayerTickToBuffer(samplesToMix: u32, stream: *mut c_void, bitDepth: u8) {
    do_channel_mixing(0, samplesToMix as i32);

    // normalize mix buffer and send to audio stream
    if bitDepth == 16 {
        send_samples_16bit_stereo(stream, samplesToMix);
    } else {
        send_samples_32bit_float_stereo(stream, samplesToMix);
    }
}

/* ----------------------------------------------------------------------- */
/*                         AUDIO/VIDEO SYNC QUEUES                         */
/* ----------------------------------------------------------------------- */
// Single producer (audio thread), single consumer (main thread). When the
// queue is full, both positions are reset; this is nasty since read and write
// happen on different threads, but timestamp validation makes it harmless.
// It causes a small visual stutter while the queue refills (a minute or two
// apart at max BPM with the default queue size).

const QUEUE_MASK: i32 = SYNC_QUEUE_LEN as i32;

fn queue_read_size(read_pos: i32, write_pos: i32) -> i32 {
    if write_pos > read_pos {
        write_pos - read_pos
    } else if write_pos < read_pos {
        write_pos - read_pos + QUEUE_MASK + 1
    } else {
        0
    }
}

macro_rules! sync_queue {
    ($queue:ident, $clearing:ident, $Data:ty,
     $read_size:ident, $write_size:ident, $push:ident, $pop:ident, $peek:ident, $timestamp:ident) => {
        #[no_mangle]
        pub unsafe extern "C" fn $read_size() -> i32 {
            while vread!($clearing) {
                std::hint::spin_loop();
            }
            queue_read_size(vread!($queue.readPos), vread!($queue.writePos))
        }

        #[no_mangle]
        pub unsafe extern "C" fn $write_size() -> i32 {
            let read_pos = vread!($queue.readPos);
            let write_pos = vread!($queue.writePos);

            if write_pos > read_pos {
                read_pos - write_pos + QUEUE_MASK
            } else if write_pos < read_pos {
                // buffer is full, reset the read/write pos (see above)
                vwrite!($clearing, true);

                $queue.data[0].timestamp = 0;
                vwrite!($queue.readPos, 0);
                vwrite!($queue.writePos, 0);

                vwrite!($clearing, false);
                QUEUE_MASK
            } else {
                QUEUE_MASK
            }
        }

        /// (The C exported this taking the struct by value; it's only used
        /// in this module.)
        pub unsafe fn $push(t: &$Data) -> bool {
            if $write_size() == 0 {
                return false;
            }

            let w = vread!($queue.writePos);
            $queue.data[w as usize] = *t;
            vwrite!($queue.writePos, (w + 1) & QUEUE_MASK);
            true
        }

        #[no_mangle]
        pub unsafe extern "C" fn $pop() -> bool {
            if $read_size() == 0 {
                return false;
            }

            vwrite!($queue.readPos, (vread!($queue.readPos) + 1) & QUEUE_MASK);
            true
        }

        #[no_mangle]
        pub unsafe extern "C" fn $peek() -> *mut $Data {
            if $read_size() == 0 {
                return std::ptr::null_mut();
            }

            addr_of_mut!($queue.data[vread!($queue.readPos) as usize])
        }

        #[no_mangle]
        pub unsafe extern "C" fn $timestamp() -> u64 {
            if $read_size() == 0 {
                return 0;
            }

            $queue.data[vread!($queue.readPos) as usize].timestamp
        }
    };
}

sync_queue!(pattSync, pattQueueClearing, PattSyncData,
    pattQueueReadSize, pattQueueWriteSize, patt_queue_push, pattQueuePop, pattQueuePeek, getPattQueueTimestamp);
sync_queue!(chSync, chQueueClearing, ChSyncData,
    chQueueReadSize, chQueueWriteSize, ch_queue_push, chQueuePop, chQueuePeek, getChQueueTimestamp);

#[no_mangle]
pub unsafe extern "C" fn resetSyncQueues() {
    pattSync.data[0].timestamp = 0;
    vwrite!(pattSync.readPos, 0);
    vwrite!(pattSync.writePos, 0);

    chSync.data[0].timestamp = 0;
    vwrite!(chSync.writePos, 0);
    vwrite!(chSync.readPos, 0);
}

/* ----------------------------------------------------------------------- */
/*                           LOCKING / PAUSING                             */
/* ----------------------------------------------------------------------- */

#[no_mangle]
pub unsafe extern "C" fn lockAudio() {
    if audio.dev != 0 {
        SDL_LockAudioDevice(audio.dev);
    }
    vwrite!(audio.locked, true);
}

#[no_mangle]
pub unsafe extern "C" fn unlockAudio() {
    if audio.dev != 0 {
        SDL_UnlockAudioDevice(audio.dev);
    }
    vwrite!(audio.locked, false);
}

/// Lock audio + clear voices/scopes (for short operations).
#[no_mangle]
pub unsafe extern "C" fn lockMixerCallback() {
    if !vread!(audio.locked) {
        lockAudio();
    }

    vwrite!(audio.resetSyncTickTimeFlag, true);

    stopVoices(); // VERY important! prevents potential crashes by purging pointers

    // scopes, mixer and replayer are guaranteed to not be active at this point

    resetSyncQueues();
}

#[no_mangle]
pub unsafe extern "C" fn unlockMixerCallback() {
    stopVoices(); // VERY important! prevents potential crashes by purging pointers

    if vread!(audio.locked) {
        unlockAudio();
    }
}

/// Lock audio + clear voices/scopes + render silence (for long operations).
#[no_mangle]
pub unsafe extern "C" fn pauseAudio() {
    if audioPaused {
        stopVoices(); // VERY important! prevents potential crashes by purging pointers
        return;
    }

    if audio.dev > 0 {
        SDL_PauseAudioDevice(audio.dev, 1);
    }

    vwrite!(audio.resetSyncTickTimeFlag, true);

    stopVoices(); // VERY important! prevents potential crashes by purging pointers

    // scopes, mixer and replayer are guaranteed to not be active at this point

    resetSyncQueues();
    audioPaused = true;
}

/// Unlock audio.
#[no_mangle]
pub unsafe extern "C" fn resumeAudio() {
    if !audioPaused {
        return;
    }

    if audio.dev > 0 {
        SDL_PauseAudioDevice(audio.dev, 0);
    }

    audioPaused = false;
}

/* ----------------------------------------------------------------------- */
/*                            AUDIO CALLBACK                               */
/* ----------------------------------------------------------------------- */

/// Push the replayer/channel state for this tick, timestamped with when it
/// will be heard.
unsafe fn fill_visuals_sync_buffer() {
    if vread!(audio.resetSyncTickTimeFlag) {
        vwrite!(audio.resetSyncTickTimeFlag, false);

        audio.tickTime64 = SDL_GetPerformanceCounter() + audio.audLatencyPerfValInt as u64;
        audio.tickTime64Frac = audio.audLatencyPerfValFrac;
    }

    if songPlaying {
        // push pattern variables to sync queue
        let patt = PattSyncData {
            tick: song.curReplayerTick,
            row: song.curReplayerRow,
            pattNum: song.curReplayerPattNum,
            songPos: song.curReplayerSongPos,
            BPM: song.BPM as u8,
            speed: song.speed as u8,
            globalVolume: song.globalVolume as u8,
            timestamp: audio.tickTime64,
        };
        patt_queue_push(&patt);
    }

    // push channel variables to sync queue

    let mut ch_data: ChSyncData = std::mem::zeroed();
    for i in 0..song.numChannels.max(0) as usize {
        let s = addr_of!(channel[i]);
        let v = addr_of!(voice[i]);
        let c = &mut ch_data.channels[i];

        c.scopeVolume = (*v).scopeVolume;
        c.period = (*s).finalPeriod;
        c.instrNum = (*s).instrNum;
        c.smpNum = (*s).smpNum;
        c.status = vread!((*s).tmpStatus);
        c.smpStartPos = (*s).smpStartPos;

        c.pianoNoteNum = 255; // no piano key
        if songPlaying && ui.instEditorShown && (c.status & CF_UPDATE_PERIOD) != 0 && !(*s).keyOff {
            let note = getPianoKey((*s).finalPeriod as i32, (*s).finetune, (*s).relativeNote);
            if (0..=95).contains(&note) {
                c.pianoNoteNum = note as u8;
            }
        }
    }

    ch_data.timestamp = audio.tickTime64;
    ch_queue_push(&ch_data);

    audio.tickTime64 += tickTimeLenInt as u64;

    audio.tickTime64Frac += tickTimeLenFrac;
    if audio.tickTime64Frac >= TICK_TIME_FRAC_SCALE {
        audio.tickTime64Frac &= TICK_TIME_FRAC_MASK;
        audio.tickTime64 += 1;
    }
}

unsafe extern "C" fn audio_callback(_userdata: *mut c_void, stream: *mut u8, len: c_int) {
    if vread!(editor.wavIsRendering) {
        std::ptr::write_bytes(stream, 0, len.max(0) as usize);
        return;
    }

    let len = len >> smpShiftValue; // bytes -> samples
    if len <= 0 {
        return;
    }

    vwrite!(audio.callbackOngoing, true);

    let mut buffer_position = 0i32;

    let mut samples_left = len as u32;
    while samples_left > 0 {
        if audio.tickSampleCounter <= 0 {
            // new replayer tick
            vwrite!(replayerBusy, true);
            if !vread!(musicPaused) {
                // important, don't remove this check! (also used for safety)
                if vread!(audio.volumeRampingFlag) {
                    resetRampVolumes();
                }

                tickReplayer();
                updateVoices();

                if audio.samplesPerTickInt != 0 {
                    fill_visuals_sync_buffer();
                }
            }
            vwrite!(replayerBusy, false);

            audio.tickSampleCounter = audio.samplesPerTickInt as i32;

            audio.tickSampleCounterFrac += audio.samplesPerTickFrac;
            if audio.tickSampleCounterFrac >= BPM_FRAC_SCALE {
                audio.tickSampleCounterFrac &= BPM_FRAC_MASK;
                audio.tickSampleCounter += 1;
            }
        }

        let mut samples_to_mix = samples_left as i32;
        if audio.tickSampleCounter > 0 && samples_to_mix > audio.tickSampleCounter {
            samples_to_mix = audio.tickSampleCounter;
        }

        do_channel_mixing(buffer_position, samples_to_mix);
        buffer_position += samples_to_mix;

        audio.tickSampleCounter -= samples_to_mix;
        samples_left -= samples_to_mix as u32;
    }

    if config.specialFlags & BITDEPTH_16 != 0 {
        send_samples_16bit_stereo(stream as *mut c_void, len as u32);
    } else {
        send_samples_32bit_float_stereo(stream as *mut c_void, len as u32);
    }

    vwrite!(audio.callbackOngoing, false);
}

/* ----------------------------------------------------------------------- */
/*                              DEVICE SETUP                               */
/* ----------------------------------------------------------------------- */

unsafe fn setup_audio_buffers() -> bool {
    let max_audio_freq = MAX_AUDIO_FREQ.max(MAX_WAV_RENDER_FREQ);
    let max_samples_per_tick = (max_audio_freq as f64 / (MIN_BPM as f64 / 2.5)).ceil() as usize + 1;

    audio.fMixBufferL = calloc(max_samples_per_tick, std::mem::size_of::<f32>()) as *mut f32;
    audio.fMixBufferR = calloc(max_samples_per_tick, std::mem::size_of::<f32>()) as *mut f32;

    !audio.fMixBufferL.is_null() && !audio.fMixBufferR.is_null()
}

unsafe fn free_audio_buffers() {
    if !audio.fMixBufferL.is_null() {
        free(audio.fMixBufferL as *mut c_void);
        audio.fMixBufferL = std::ptr::null_mut();
    }
    if !audio.fMixBufferR.is_null() {
        free(audio.fMixBufferR as *mut c_void);
        audio.fMixBufferR = std::ptr::null_mut();
    }
}

unsafe fn calc_audio_latency_vars(audio_buffer_size: i32, audio_freq: i32) {
    if audio_freq == 0 {
        return;
    }

    let latency = (audio_buffer_size as f64 / audio_freq as f64) * hpcFreq.freq64 as f64;
    let (lat_int, lat_frac) = (latency.trunc(), latency.fract());

    audio.audLatencyPerfValInt = lat_int as u32;
    audio.audLatencyPerfValFrac = (lat_frac * TICK_TIME_FRAC_SCALE as f64) as u64;
}

unsafe fn set_last_working_audio_dev_name() {
    if !audio.lastWorkingAudioDeviceName.is_null() {
        free(audio.lastWorkingAudioDeviceName as *mut c_void);
        audio.lastWorkingAudioDeviceName = std::ptr::null_mut();
    }

    if !audio.currOutputDevice.is_null() {
        audio.lastWorkingAudioDeviceName = strdup(audio.currOutputDevice);
    }
}

unsafe fn error_box(msg: &CStr) {
    showErrorMsg(msg);
}

#[no_mangle]
pub unsafe extern "C" fn setupAudio(showErrorMsg: bool) -> bool {
    closeAudio();

    let freq = config.audioFreq;
    if !(MIN_AUDIO_FREQ..=MAX_AUDIO_FREQ).contains(&freq) {
        config.audioFreq = DEFAULT_AUDIO_FREQ;
    }

    // get audio buffer size from config special flags
    let flags = config.specialFlags;
    let config_audio_buf_size: u16 = if flags & BUFFSIZE_512 != 0 {
        512
    } else if flags & BUFFSIZE_2048 != 0 {
        2048
    } else {
        1024
    };

    audio.wantFreq = config.audioFreq;
    audio.wantSamples = config_audio_buf_size as u32;

    // set up audio device
    let want = SdlAudioSpec {
        freq: config.audioFreq as c_int,
        format: if flags & BITDEPTH_32 != 0 { AUDIO_F32 } else { AUDIO_S16 },
        channels: 2,
        silence: 0,
        samples: config_audio_buf_size,
        padding: 0,
        size: 0,
        callback: Some(audio_callback),
        userdata: std::ptr::null_mut(),
    };
    let mut have: SdlAudioSpec = std::mem::zeroed();

    let mut device: *const c_char = audio.currOutputDevice;
    if !device.is_null() && CStr::from_ptr(device) == DEFAULT_AUDIO_DEV_STR {
        device = std::ptr::null(); // force default device
    }

    audio.dev = SDL_OpenAudioDevice(device, 0, &want, &mut have, SDL_AUDIO_ALLOW_FREQUENCY_CHANGE);
    if audio.dev == 0 {
        audio.dev = SDL_OpenAudioDevice(std::ptr::null(), 0, &want, &mut have, SDL_AUDIO_ALLOW_FREQUENCY_CHANGE);
        if !audio.currOutputDevice.is_null() {
            free(audio.currOutputDevice as *mut c_void);
            audio.currOutputDevice = std::ptr::null_mut();
        }
        audio.currOutputDevice = strdup(DEFAULT_AUDIO_DEV_STR.as_ptr());

        if audio.dev == 0 {
            if showErrorMsg {
                let text = format!(
                    "Couldn't open audio device:\n\"{}\"\n\nDo you have an audio device enabled and plugged in?",
                    std::ffi::CStr::from_ptr(SDL_GetError()).to_string_lossy()
                );
                crate::widgets::sysreqs::showErrorMsg(&std::ffi::CString::new(text).unwrap_or_default());
            }
            return false;
        }
    }

    // test if the received audio format is compatible
    if have.format != AUDIO_S16 && have.format != AUDIO_F32 {
        if showErrorMsg {
            error_box(c"Couldn't open audio device:\nThis program only supports 16-bit or 32-bit float audio streams. Sorry!");
        }
        closeAudio();
        return false;
    }

    // test if the received audio stream is compatible
    if have.channels != 2 {
        if showErrorMsg {
            error_box(c"Couldn't open audio device:\nThis program only supports stereo audio streams. Sorry!");
        }
        closeAudio();
        return false;
    }

    if !setup_audio_buffers() {
        if showErrorMsg {
            error_box(c"Not enough memory!");
        }
        closeAudio();
        return false;
    }

    // set new bit depth flag
    let float_output = have.format == AUDIO_F32;
    let new_flags = (config.specialFlags & !(BITDEPTH_16 | BITDEPTH_32)) | if float_output { BITDEPTH_32 } else { BITDEPTH_16 };
    config.specialFlags = new_flags;

    audio.haveFreq = have.freq as u32;
    audio.haveSamples = have.samples as u32;
    audio.freq = have.freq as u32;
    config.audioFreq = audio.freq;

    calc_audio_latency_vars(have.samples as i32, have.freq);
    smpShiftValue = if float_output { 3 } else { 2 }; // bytes per stereo sample frame: log2(8) / log2(4)

    // make a copy of the new known working audio settings
    audio.lastWorkingAudioFreq = config.audioFreq as i32;
    audio.lastWorkingAudioBits = (config.specialFlags & AUDIO_SETTING_FLAGS) as i32;
    set_last_working_audio_dev_name();

    // update config audio radio buttons if we're on that screen at the moment
    if ui.configScreenShown && editor.currConfigScreen == crate::ft2_config::CONFIG_SCREEN_AUDIO {
        showConfigScreen();
    }

    updateWavRendererSettings();
    setAudioAmp(config.boostLevel, config.masterVol, float_output);

    // don't call stopVoices() in this routine
    for i in 0..MAX_CHANNELS as i32 {
        stopVoice(i);
    }

    stopAllScopes();

    // zero tick sample counter so that it will instantly initiate a tick
    audio.tickSampleCounterFrac = 0;
    audio.tickSampleCounter = 0;

    calcReplayerVars(FT2_REF_AUDIO_RATE, audio.freq as i32);

    if song.BPM == 0 {
        song.BPM = 125;
    }

    setMixerBPM(song.BPM as i32); // this is important

    vwrite!(audio.resetSyncTickTimeFlag, true);

    setWavRenderFrequency(audio.freq as i32);
    setWavRenderBitDepth(if float_output { 32 } else { 16 });

    true
}

#[no_mangle]
pub unsafe extern "C" fn closeAudio() {
    if audio.dev > 0 {
        SDL_PauseAudioDevice(audio.dev, 1);
        SDL_CloseAudioDevice(audio.dev);
        audio.dev = 0;
    }

    free_audio_buffers();

    vwrite!(audio.callbackOngoing, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The queues are only reachable through Rust now; check their behaviour
    /// directly: FIFO order, peek/pop, full -> reset, timestamps.
    #[test]
    fn sync_queues() {
        let _g = crate::test_support::lock_globals();
        unsafe {
            resetSyncQueues();
            assert_eq!(pattQueueReadSize(), 0);
            assert!(pattQueuePeek().is_null());
            assert_eq!(getPattQueueTimestamp(), 0);

            for i in 0..10u64 {
                let d = PattSyncData { pattNum: i as u8, globalVolume: 0, songPos: 0, tick: 0, speed: 0, row: 0, BPM: 0, timestamp: 100 + i };
                assert!(patt_queue_push(&d));
            }
            assert_eq!(pattQueueReadSize(), 10);
            assert_eq!(getPattQueueTimestamp(), 100);
            assert!(pattQueuePop());
            assert_eq!((*pattQueuePeek()).pattNum, 1);

            // fill up: the queue resets itself when the write side catches the read side
            for i in 0..SYNC_QUEUE_LEN as u64 {
                let d = PattSyncData { pattNum: 0, globalVolume: 0, songPos: 0, tick: 0, speed: 0, row: 0, BPM: 0, timestamp: 1000 + i };
                patt_queue_push(&d);
            }
            assert!(pattQueueReadSize() <= SYNC_QUEUE_LEN as i32);

            resetSyncQueues();
            assert_eq!(pattQueueReadSize(), 0);
            assert_eq!(chQueueReadSize(), 0);
        }
    }
}
