//! The FT2 replayer (port of `ft2_replayer.c`): song/pattern playback,
//! effects, envelopes, auto-vibrato and the period -> pitch maths, plus
//! instrument/pattern memory and the GUI-facing play controls.
//!
//! `tickReplayer()` runs once per tick on the audio thread (from
//! `ft2_audio`), turning pattern data into per-channel state (`channel[]`:
//! periods, volumes, panning and `status` update flags) which `ft2_audio`
//! then turns into mixer voices.
//!
//! The C replayer was itself a port of FT2's, keeping its quirks and bugs
//! (marked "FT2 bug"/"FT2 quirk" below); they're preserved here, along with
//! the C integer semantics (wrapping u8/u16 arithmetic, signed/unsigned
//! comparisons), since songs depend on them. A differential test
//! (`ft2_replayer_ref_tests`) checks this against the original C tick by
//! tick.
//!
//! Globals keep their C names/layouts (checked by `ft2_layout`) since much
//! of the remaining C code uses them. Channels are handled through raw
//! pointers: effects like global volume touch every channel while one is
//! being processed, which `&mut` references wouldn't allow.

#![allow(non_snake_case, non_upper_case_globals, dead_code, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_void};
use crate::ft2_pattern_ed::{checkMarkLimits, getMaxVisibleChannels, killPatternIfUnused, pbSwapInstrBank, resetPlaybackTime, updateAdvEdit};
use crate::ft2_config::config;
use std::ptr::{addr_of, addr_of_mut, null_mut};

use crate::ft2_audio::{
    audio, calcPanningTable, chQueueClearing, chQueuePeek, chQueuePop, chQueueReadSize, chSyncEntry, getChQueueTimestamp,
    getPattQueueTimestamp, lockAudio, lockMixerCallback, pattQueueClearing, pattQueuePeek, pattQueuePop, pattQueueReadSize,
    pattSyncEntry, pauseAudio, resetAudioDither, resumeAudio, setMixerBPM, stopVoice, unlockAudio, unlockMixerCallback,
    ChSyncData,
};
use crate::ft2_hpc::hpcFreq;
use crate::scopes::ft2_scopes::{lastChInstr, stopAllScopes};
use crate::ft2_structs::{cursor, editor, ui};
use crate::ft2_tables::{amigaPeriodLUT, arpeggioTab, autoVibSineTab, linearPeriodLUT, vibratoTab};
use crate::mixer::ft2_mix::{MAX_TAPS, MIXER_FRAC_SCALE};
use crate::mixer::ft2_windowed_sinc::freeWindowedSincTables;
use crate::ft2_inst_ed::{drawSampleC4Hz, updateNewInstrument, updateNewSample};
use crate::ft2_sample_ed::{freeSmpData};
use crate::widgets::sysreqs::showErrorMsg;

pub use crate::ft2_structs::MAX_CHANNELS;

pub const MAX_PATTERNS: usize = 256;
pub const MAX_PATT_LEN: usize = 256;
pub const MAX_INST: usize = 128;
pub const MAX_SMP_PER_INST: usize = 16;
pub const MAX_ORDERS: usize = 256;
pub const MIN_BPM: usize = 32;
pub const MAX_BPM: usize = 255;
pub const MAX_NOTES: usize = (10 * 12 * 16) + 16;
pub const NOTE_OFF: u8 = 97;
pub const NOTE_C4: i32 = 4 * 12;
pub const C4_FREQ: i32 = 8363;
pub const TRACK_WIDTH: usize = 5 * MAX_CHANNELS;
pub const FT2_REF_AUDIO_RATE: i32 = 44000;

// channel_t.status flags
pub const CS_UPDATE_VOL: u8 = 1;
pub const CF_UPDATE_PERIOD: u8 = 2;
pub const CS_TRIGGER_VOICE: u8 = 4;
pub const CS_UPDATE_PAN: u8 = 8;
pub const CS_USE_QUICK_VOLRAMP: u8 = 16; // 5ms vol. ramp instead of the duration of a tick

// sample_t.flags
pub const LOOP_DISABLED: u8 = 0;
pub const LOOP_FORWARD: u8 = 1;
pub const LOOP_PINGPONG: u8 = 2;
pub const SAMPLE_16BIT: u8 = 16;
pub const SAMPLE_STEREO: u8 = 32;

// envelope flags
pub const ENV_ENABLED: u8 = 1;
pub const ENV_SUSTAIN: u8 = 2;
pub const ENV_LOOP: u8 = 4;

// playMode
pub const PLAYMODE_IDLE: i8 = 0;
pub const PLAYMODE_EDIT: i8 = 1;
pub const PLAYMODE_SONG: i8 = 2;
pub const PLAYMODE_PATT: i8 = 3;
pub const PLAYMODE_RECSONG: i8 = 4;
pub const PLAYMODE_RECPATT: i8 = 5;

// for setSongPos()
pub const DONT_RESET_SONG_TICK: bool = false;
pub const RESET_SONG_TICK: bool = true;

// scopes (ft2_scopes.h)
pub const SCOPE_HZ: i32 = 64;
pub const SCOPE_FRAC_SCALE: i64 = 1 << 32;

const BPM_FRAC_SCALE: u64 = 1 << 56; // ft2_audio.h
const TICK_TIME_FRAC_SCALE: u64 = 1 << 56; // ft2_audio.h

#[inline]
pub fn get_loop_type(smp_flags: u8) -> u8 {
    smp_flags & (LOOP_FORWARD | LOOP_PINGPONG)
}

/// `sample_t` (ft2_replayer.h)
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Sample {
    pub name: [c_char; 22+1],
    pub isFixed: bool,
    pub finetune: i8,
    pub relativeNote: i8,
    pub dataPtr: *mut i8,
    pub origDataPtr: *mut i8,
    pub volume: u8,
    pub flags: u8,
    pub panning: u8,
    pub length: i32,
    pub loopStart: i32,
    pub loopLength: i32,
    pub leftEdgeTapSamples8: [i8; MAX_TAPS*2],
    pub leftEdgeTapSamples16: [i16; MAX_TAPS*2],
    pub fixedSmp: [i16; MAX_TAPS*2],
    pub fixedPos: i32,
}

/// `instr_t` (ft2_replayer.h)
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Instr {
    pub midiOn: bool,
    pub mute: bool,
    pub midiChannel: u8,
    pub note2SampleLUT: [u8; 96],
    pub volEnvLength: u8,
    pub panEnvLength: u8,
    pub volEnvSustain: u8,
    pub volEnvLoopStart: u8,
    pub volEnvLoopEnd: u8,
    pub panEnvSustain: u8,
    pub panEnvLoopStart: u8,
    pub panEnvLoopEnd: u8,
    pub volEnvFlags: u8,
    pub panEnvFlags: u8,
    pub autoVibType: u8,
    pub autoVibSweep: u8,
    pub autoVibDepth: u8,
    pub autoVibRate: u8,
    pub fadeout: u16,
    pub volEnvPoints: [[i16; 2]; 12],
    pub panEnvPoints: [[i16; 2]; 12],
    pub midiProgram: i16,
    pub midiBend: i16,
    pub numSamples: i16,
    pub smp: [Sample; 16],
}

/// `channel_t` (ft2_replayer.h)
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Channel {
    pub dontRenderThisChannel: bool,
    pub keyOff: bool,
    pub channelOff: bool,
    pub mute: bool,
    pub semitonePortaMode: bool,
    /* volatile */ pub status: u8,
    /* volatile */ pub tmpStatus: u8,
    pub relativeNote: i8,
    pub finetune: i8,
    pub smpNum: u8,
    pub instrNum: u8,
    pub efxData: u8,
    pub efx: u8,
    pub sampleOffset: u8,
    pub tremorParam: u8,
    pub tremorPos: u8,
    pub globVolSlideSpeed: u8,
    pub panningSlideSpeed: u8,
    pub vibTremCtrl: u8,
    pub portamentoDirection: u8,
    pub vibratoPos: u8,
    pub tremoloPos: u8,
    pub vibratoSpeed: u8,
    pub vibratoDepth: u8,
    pub tremoloSpeed: u8,
    pub tremoloDepth: u8,
    pub patternLoopStartRow: u8,
    pub patternLoopCounter: u8,
    pub volSlideSpeed: u8,
    pub fVolSlideUpSpeed: u8,
    pub fVolSlideDownSpeed: u8,
    pub fPitchSlideUpSpeed: u8,
    pub fPitchSlideDownSpeed: u8,
    pub efPitchSlideUpSpeed: u8,
    pub efPitchSlideDownSpeed: u8,
    pub pitchSlideUpSpeed: u8,
    pub pitchSlideDownSpeed: u8,
    pub noteRetrigSpeed: u8,
    pub noteRetrigCounter: u8,
    pub noteRetrigVol: u8,
    pub volColumnVol: u8,
    pub noteNum: u8,
    pub panEnvPos: u8,
    pub autoVibPos: u8,
    pub volEnvPos: u8,
    pub realVol: u8,
    pub oldVol: u8,
    pub outVol: u8,
    pub oldPan: u8,
    pub outPan: u8,
    pub finalPan: u8,
    pub midiPitch: i16,
    pub volEnvDelta: i16,
    pub volEnvValue: i16,
    pub panEnvDelta: i16,
    pub panEnvValue: i16,
    pub outPeriod: u16,
    pub realPeriod: u16,
    pub finalPeriod: u16,
    pub copyOfInstrAndNote: u16,
    pub portamentoTargetPeriod: u16,
    pub portamentoSpeed: u16,
    pub volEnvTick: u16,
    pub panEnvTick: u16,
    pub autoVibAmp: u16,
    pub autoVibSweep: u16,
    pub midiVibDepth: u16,
    pub fadeoutVol: u16,
    pub fadeoutSpeed: u16,
    pub smpStartPos: i32,
    pub fFinalVol: f32,
    pub smpPtr: *mut Sample,
    pub instrPtr: *mut Instr,
}

/// `song_t` (ft2_replayer.h)
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Song {
    pub pBreakFlag: bool,
    pub posJumpFlag: bool,
    pub isModified: bool,
    pub name: [c_char; 20+1],
    pub instrName: [[c_char; 22+1]; 1+MAX_INST],
    pub curReplayerTick: u8,
    pub curReplayerRow: u8,
    pub curReplayerSongPos: u8,
    pub curReplayerPattNum: u8,
    pub pattDelTime: u8,
    pub pattDelTime2: u8,
    pub pBreakPos: u8,
    pub orders: [u8; MAX_ORDERS],
    pub songPos: i16,
    pub pattNum: i16,
    pub row: i16,
    pub currNumRows: i16,
    pub songLength: u16,
    pub songLoopStart: u16,
    pub BPM: u16,
    pub speed: u16,
    pub initialSpeed: u16,
    pub globalVolume: u16,
    pub tick: u16,
    pub numChannels: i32,
    /* volatile */ pub playbackSeconds: u32,
    /* volatile */ pub playbackSecondsFrac56fp: u64,
}

/// `syncedChannel_t` (ft2_replayer.h)
#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct SyncedChannel {
    pub status: u8,
    pub pianoNoteNum: u8,
    pub smpNum: u8,
    pub instrNum: u8,
    pub scopeVolume: u16,
    pub period: u16,
    pub smpStartPos: i32,
}

/// `note_t` (ft2_replayer.h)
#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct Note {
    pub note: u8,
    pub instr: u8,
    pub vol: u8,
    pub efx: u8,
    pub efxData: u8,
}

/// `lastChInstr_t` (ft2_scopes.h)
#[repr(C)]
#[derive(Clone, Copy)]
pub struct LastChInstr {
    pub smpNum: u8,
    pub instrNum: u8,
}


/* ----------------------------------------------------------------------- */
/*                               C INTERFACE                               */
/* ----------------------------------------------------------------------- */

extern "C" {
    fn SDL_GetPerformanceCounter() -> u64;
    fn malloc(size: usize) -> *mut c_void;
    fn free(p: *mut c_void);

    // ft2_replayer_shim.c


    // GUI
    fn setConfigAudioRadioButtonStates();
    fn setScrollBarEnd(scrollBarID: u16, end: u32);
    fn setScrollBarPos(scrollBarID: u16, pos: u32, triggerCallBack: bool);
    fn setScrollBarPageLength(scrollBarID: u16, pageLength: u32);
    fn showScrollBar(scrollBarID: u16);
    fn hideScrollBar(scrollBarID: u16);
    fn showPushButton(pushButtonID: u16);
    fn hidePushButton(pushButtonID: u16);
    fn updateTextBoxPointers();
    fn handleScopesFromChQueue(chSyncData: *mut ChSyncData, scopeUpdateStatus: *mut u8);
}

const DONT_TRIGGER_CALLBACK: bool = false;
const TRIGGER_CALLBACK: bool = true;

/// Volatile read of a place (for fields that are `volatile` in C).
macro_rules! vread {
    ($place:expr) => {
        std::ptr::read_volatile(std::ptr::addr_of!($place))
    };
}

/* ----------------------------------------------------------------------- */
/*                                 STATE                                   */
/* ----------------------------------------------------------------------- */

static mut logTab: [u32; 4 * 12 * 16] = [0; 4 * 12 * 16];
static mut frequencyMulFactor: u32 = 0;
static mut frequencyDivFactor: u32 = 0;
static mut songTickDuration56fp: [u64; (MAX_BPM - MIN_BPM) + 1] = [0; (MAX_BPM - MIN_BPM) + 1];
static mut dDeltaMul: f64 = 0.0;
static mut dScopeDeltaMul: f64 = 0.0;
static mut dScopeDrawDeltaMul: f64 = 0.0;
static mut bxxOverflow: bool = false;
static nilPatternLine: [Note; MAX_CHANNELS] = [Note { note: 0, instr: 0, vol: 0, efx: 0, efxData: 0 }; MAX_CHANNELS];

// globally accessed
#[no_mangle]
pub static mut playMode: i8 = 0;
#[no_mangle]
pub static mut songPlaying: bool = false;
#[no_mangle]
pub static mut audioPaused: bool = false;
#[no_mangle]
pub static mut musicPaused: bool = false;
/* volatile */
#[no_mangle]
pub static mut replayerBusy: bool = false;
#[no_mangle]
pub static mut note2PeriodLUT: *const u16 = std::ptr::null();
#[no_mangle]
pub static mut patternNumRows: [i16; MAX_PATTERNS] = [0; MAX_PATTERNS];
#[no_mangle]
pub static mut channel: [Channel; MAX_CHANNELS] = unsafe { std::mem::zeroed() };
#[no_mangle]
pub static mut song: Song = unsafe { std::mem::zeroed() };
/// 128 instruments + extra placeholder instruments (0, 130, 131).
#[no_mangle]
pub static mut instr: [*mut Instr; 128 + 4] = [null_mut(); 128 + 4];
#[no_mangle]
pub static mut pattern: [*mut Note; MAX_PATTERNS] = [null_mut(); MAX_PATTERNS];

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

/// `note2PeriodLUT[i]` (the LUT has 1936 entries; indices are kept in range by callers)
#[inline(always)]
unsafe fn note2period(i: usize) -> u16 {
    *note2PeriodLUT.add(i)
}

/// `points[idx]` of an envelope, read like the C did: an out-of-range index
/// (possible with odd loop/sustain values) reads the neighbouring instrument
/// fields instead of panicking.
#[inline(always)]
unsafe fn env_point(points: *const [i16; 2], idx: isize) -> [i16; 2] {
    std::ptr::read_unaligned(points.offset(idx))
}

/* ----------------------------------------------------------------------- */
/*                          SONG/SAMPLE HELPERS                            */
/* ----------------------------------------------------------------------- */

/// Removes trailing spaces and 0x1A chars, and terminates at `lastChrPos+1`.
#[no_mangle]
pub unsafe extern "C" fn fixString(str: *mut c_char, lastChrPos: i32) {
    let mut i = lastChrPos;
    while i >= 0 {
        let c = str.offset(i as isize);
        if *c as u8 == b' ' || *c as u8 == 0x1A {
            *c = 0;
        } else if *c != 0 {
            break;
        }
        i -= 1;
    }
    *str.offset(lastChrPos as isize + 1) = 0;
}

#[no_mangle]
pub unsafe extern "C" fn fixSongName() {
    fixString(song.name.as_mut_ptr(), 19);
}

#[no_mangle]
pub unsafe extern "C" fn fixInstrAndSampleNames(insNum: i16) {
    fixString(song.instrName[insNum as usize].as_mut_ptr(), 21);
    let ins = instr[insNum as usize];
    if !ins.is_null() {
        for s in (*ins).smp.iter_mut() {
            fixString(s.name.as_mut_ptr(), 21);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn resetReplayerState() {
    song.pattDelTime = 0;
    song.pattDelTime2 = 0;
    song.posJumpFlag = false;
    song.pBreakPos = 0;
    song.pBreakFlag = false;

    for i in 0..song.numChannels.max(0) as usize {
        channel[i].patternLoopStartRow = 0;
        channel[i].patternLoopCounter = 0;
    }

    // reset global volume (if song was playing)
    if songPlaying {
        song.globalVolume = 64;
        for i in 0..song.numChannels.max(0) as usize {
            channel[i].status |= CS_UPDATE_VOL;
        }
    }
}

/// Runs `f` with the audio device locked (if it wasn't already).
unsafe fn with_audio_locked<R>(f: impl FnOnce() -> R) -> R {
    let audio_wasnt_locked = !vread!(audio.locked);
    if audio_wasnt_locked {
        lockAudio();
    }
    let r = f();
    if audio_wasnt_locked {
        unlockAudio();
    }
    r
}

#[no_mangle]
pub unsafe extern "C" fn resetChannels() {
    with_audio_locked(|| {
        channel = std::mem::zeroed();

        for i in 0..MAX_CHANNELS {
            let ch = addr_of_mut!(channel[i]);
            (*ch).instrPtr = instr[0];
            (*ch).status = CS_UPDATE_VOL;
            (*ch).oldPan = 128;
            (*ch).outPan = 128;
            (*ch).finalPan = 128;

            (*ch).channelOff = editor.channelMuted[i]; // set channel mute flag from global mute flag
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn setSongModifiedFlag() {
    song.isModified = true;
    std::ptr::write_volatile(addr_of_mut!(editor.updateWindowTitle), true);
}

#[no_mangle]
pub unsafe extern "C" fn removeSongModifiedFlag() {
    song.isModified = false;
    std::ptr::write_volatile(addr_of_mut!(editor.updateWindowTitle), true);
}

/// Sets a sample's relative note and finetune according to input C-4 rate.
///
/// Uses only 5 finetune bits (like FT2's replayer), so that the resulting
/// finetune is the same when loading it in a tracker that *does* support
/// the full 8 finetune bits.
#[no_mangle]
pub unsafe extern "C" fn setSampleC4Hz(s: *mut Sample, dC4Hz: f64) {
    let dC4Hz = if dC4Hz <= 0.0 { 44100.0 } else { dC4Hz };

    let dC4PeriodOffset = ((NOTE_C4 * 16) + 16) as f64;
    let note = (dC4PeriodOffset + ((dC4Hz / C4_FREQ as f64).log2() * (12.0 * 16.0))).round() as i32;

    // Hi-limit is A#9 at highest finetune. B-9 is bugged in FT2, don't include it.
    let note = clamp(note, 0, (10 * 12 * 16) - 1);

    (*s).finetune = (((note & 31) - 16) << 3) as i8; // 0..31 -> -128..120 (scale back to 8 bits)
    (*s).relativeNote = (((note & !31) >> 4) - NOTE_C4) as i8;
}

#[no_mangle]
pub unsafe extern "C" fn setPatternLen(pattNum: u16, numRows: i16) {
    if (numRows < 1 || numRows as usize > MAX_PATT_LEN) || numRows == patternNumRows[pattNum as usize] {
        return;
    }

    with_audio_locked(|| {
        patternNumRows[pattNum as usize] = numRows;

        if !pattern[pattNum as usize].is_null() {
            killPatternIfUnused(pattNum);
        }

        // non-FT2 security
        song.pattDelTime = 0;
        song.pattDelTime2 = 0;
        song.pBreakFlag = false;
        song.posJumpFlag = false;
        song.pBreakPos = 0;

        song.currNumRows = numRows;
        if song.row >= song.currNumRows {
            song.row = song.currNumRows - 1;
            editor.row = song.row;
        }

        checkMarkLimits();
    });

    ui.updatePatternEditor = true;
    ui.updatePosSections = true;
}

#[no_mangle]
pub unsafe extern "C" fn getUsedSamples(smpNum: i16) -> i16 {
    let ins = instr[smpNum as usize];
    if ins.is_null() {
        return 0;
    }

    let mut i: i16 = 16 - 1;
    while i >= 0 && (*ins).smp[i as usize].dataPtr.is_null() && (*ins).smp[i as usize].name[0] == 0 {
        i -= 1;
    }

    // Yes, 'i' can be -1 here, and will be set to at least 0 because of the
    // note->sample table values. Possibly an FT2 bug...
    for j in 0..96 {
        if (*ins).note2SampleLUT[j] as i16 > i {
            i = (*ins).note2SampleLUT[j] as i16;
        }
    }

    i + 1
}

#[no_mangle]
pub unsafe extern "C" fn getRealUsedSamples(smpNum: i16) -> i16 {
    let ins = instr[smpNum as usize];
    if ins.is_null() {
        return 0;
    }

    let mut i: i8 = 16 - 1;
    while i >= 0 && (*ins).smp[i as usize].dataPtr.is_null() {
        i -= 1;
    }

    (i + 1) as i16
}

/// Returns a 16.16fp value at 44000Hz (max FT2 mix rate for SB16).
unsafe fn period2Ft2Delta(period: u32) -> i32 {
    let period = period & 0xFFFF; // just in case (actual period range is 0..65535)

    if period == 0 {
        return 0; // in FT2, a period of 0 results in 0Hz
    }

    let ft2_delta: u32 = if audio.linearPeriodsFlag {
        let inv_period = ((12 * 192 * 4u32).wrapping_sub(period)) & 0xFFFF; // mask needed for FT2 period overflow quirk

        let quotient = inv_period / (12 * 16 * 4);
        let remainder = inv_period % (12 * 16 * 4);
        let shift_value = (14u32.wrapping_sub(quotient) & 31) as u8;

        let d = ((logTab[remainder as usize] as u64 * frequencyMulFactor as u64) >> 24) as u32;
        d >> shift_value
    } else {
        frequencyDivFactor / period
    };

    ft2_delta as i32
}

#[no_mangle]
pub unsafe extern "C" fn period2VoiceDelta(period: u32) -> i64 {
    ((period2Ft2Delta(period) as f64 * dDeltaMul) + 0.5) as i64
}

#[no_mangle]
pub unsafe extern "C" fn period2ScopeDelta(period: u32) -> i64 {
    ((period2Ft2Delta(period) as f64 * dScopeDeltaMul) + 0.5) as i64
}

#[no_mangle]
pub unsafe extern "C" fn period2ScopeDrawDelta(period: u32) -> i64 {
    ((period2Ft2Delta(period) as f64 * dScopeDrawDeltaMul) + 0.5) as i64
}

/// Returns nominal FT2 C-4 voice rate (depending on finetune, relativeNote
/// and linear/Amiga period mode).
#[no_mangle]
pub unsafe extern "C" fn getSampleC4Hz(s: *mut Sample) -> i32 {
    let note = NOTE_C4 + (*s).relativeNote as i32;
    if note < 0 || note >= (10 * 12) - 1 {
        return 0; // also returns 0 for B-9 (note is bugged in FT2)
    }

    let c4_period = ((note << 4) + (((*s).finetune >> 3) as i32 + 16)) as usize;

    let period = if audio.linearPeriodsFlag { linearPeriodLUT[c4_period] } else { amigaPeriodLUT[c4_period] } as u32;
    if period == 0 {
        return 0;
    }

    let hz = if audio.linearPeriodsFlag {
        let inv_period = (6 * 12 * 16 * 4) - period as i32;
        (8363.0 * (inv_period as f64 / (12.0 * 16.0 * 4.0)).exp2()).round() as i32
    } else {
        ((8363.0 * 1712.0) / period as f64).round() as i32
    };

    hz.max(0)
}

#[no_mangle]
pub unsafe extern "C" fn setLinearPeriods(linearPeriodsFlag: bool) {
    pauseAudio();

    audio.linearPeriodsFlag = linearPeriodsFlag;
    note2PeriodLUT = if linearPeriodsFlag { linearPeriodLUT.as_ptr() } else { amigaPeriodLUT.as_ptr() };

    resumeAudio();

    if ui.configScreenShown && editor.currConfigScreen == crate::ft2_config::CONFIG_SCREEN_AUDIO {
        setConfigAudioRadioButtonStates(); // update "frequency slides" radiobutton, if it's shown
    }

    // update mid-C freq. in instr. editor (it can differ between Amiga/linear)
    if ui.instEditorShown {
        drawSampleC4Hz();
    }
}

#[no_mangle]
pub unsafe extern "C" fn resetVolumes(ch: *mut Channel) {
    (*ch).realVol = (*ch).oldVol;
    (*ch).outVol = (*ch).oldVol;
    (*ch).outPan = (*ch).oldPan;

    (*ch).status |= CS_UPDATE_VOL + CS_UPDATE_PAN + CS_USE_QUICK_VOLRAMP;
}

#[no_mangle]
pub unsafe extern "C" fn triggerInstrument(ch: *mut Channel) {
    // reset vibrato pos
    if (*ch).vibTremCtrl & 0x04 == 0 {
        (*ch).vibratoPos = 0;
    }

    // In original FT2, if the sixth bit of vibTremCtrl is set (from effect E7x
    // where x is $4..$7 or $C..$F) and you trigger a note, the replayer
    // interrupt will freeze / lock up, because of a label bug in the original
    // code (it jumps back to itself indefinitely).

    // safely reset tremolo position ;)
    if (*ch).vibTremCtrl & 0x40 == 0 {
        (*ch).tremoloPos = 0;
    }

    (*ch).noteRetrigCounter = 0;
    (*ch).tremorPos = 0;
    (*ch).keyOff = false;

    let ins = (*ch).instrPtr;
    if !ins.is_null() {
        // reset volume envelope
        if (*ins).volEnvFlags & ENV_ENABLED != 0 {
            (*ch).volEnvTick = 65535; // will be increased to 0 on envelope handling
            (*ch).volEnvPos = 0;
        }

        // reset panning envelope
        if (*ins).panEnvFlags & ENV_ENABLED != 0 {
            (*ch).panEnvTick = 65535; // will be increased to 0 on envelope handling
            (*ch).panEnvPos = 0;
        }

        // reset fadeout
        (*ch).fadeoutSpeed = (*ins).fadeout;

        // final fadeout range is in fact 0..32768, and not 0..65536 like the XM format doc says
        (*ch).fadeoutVol = 32768;

        // reset auto-vibrato
        if (*ins).autoVibDepth > 0 {
            (*ch).autoVibPos = 0;

            if (*ins).autoVibSweep > 0 {
                (*ch).autoVibAmp = 0;
                (*ch).autoVibSweep = (((*ins).autoVibDepth as i32) << 8) as u16 / (*ins).autoVibSweep as u16;
            } else {
                (*ch).autoVibAmp = ((*ins).autoVibDepth as u16) << 8;
                (*ch).autoVibSweep = 0;
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn keyOff(ch: *mut Channel) {
    (*ch).keyOff = true;

    let ins = (*ch).instrPtr;

    if (*ins).volEnvFlags & ENV_ENABLED != 0 {
        let x = env_point((*ins).volEnvPoints.as_ptr(), (*ch).volEnvPos as isize)[0];
        if (*ch).volEnvTick >= x as u16 {
            (*ch).volEnvTick = (x as i32 - 1) as u16;
        }
    } else {
        (*ch).realVol = 0;
        (*ch).outVol = 0;
        (*ch).status |= CS_UPDATE_VOL + CS_USE_QUICK_VOLRAMP;
    }

    if (*ins).panEnvFlags & ENV_ENABLED == 0 {
        // FT2 logic bug!
        let x = env_point((*ins).panEnvPoints.as_ptr(), (*ch).panEnvPos as isize)[0];
        if (*ch).panEnvTick >= x as u16 {
            (*ch).panEnvTick = (x as i32 - 1) as u16;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn calcReplayerVars(referenceFt2AudioFreq: i32, audioFreq: i32) {
    if audioFreq <= 0 {
        return;
    }

    const FT2_MIX_FRAC_SCALE: f64 = 65536.0;
    const FT2_MID_C_RATE: f64 = 8363.0;
    const FT2_MID_C_AMIGA_PERIOD: f64 = 1712.0;

    // referenceFt2AudioFreq is the reference FT2 audio output rate: 44000Hz
    // for tracker in live mode (matches FT2+SB16 at max rate) and actual WAV
    // render rate (up to 48kHz) for WAV render mode.

    // max rate possible in FT2 (WAV render mode)
    let ref_freq = referenceFt2AudioFreq.min(48000);
    let dRefFreq = ref_freq as f64;

    // "Boy, what a mess."
    frequencyMulFactor = (256.0 * FT2_MIX_FRAC_SCALE / dRefFreq * FT2_MID_C_RATE).round() as u32;
    frequencyDivFactor = (FT2_MIX_FRAC_SCALE * FT2_MID_C_AMIGA_PERIOD / dRefFreq * FT2_MID_C_RATE).round() as u32;
    dScopeDeltaMul = ((SCOPE_FRAC_SCALE as f64 / FT2_MIX_FRAC_SCALE) * dRefFreq) / SCOPE_HZ as f64;
    dScopeDrawDeltaMul = ((SCOPE_FRAC_SCALE as f64 / FT2_MIX_FRAC_SCALE) * dRefFreq) / (FT2_MID_C_RATE / 2.0);
    dDeltaMul = ((MIXER_FRAC_SCALE as f64 / FT2_MIX_FRAC_SCALE) * dRefFreq) / audioFreq as f64;

    let dQuickVolRampSamples = ref_freq as f64 / (ref_freq / 200) as f64;
    audio.quickVolRampSamples = (audioFreq as f64 / dQuickVolRampSamples).round() as u32;
    audio.fQuickVolRampSamplesMul = (1.0 / audio.quickVolRampSamples as f64) as f32;

    let precise_bpm = config.specialFlags2 & crate::ft2_config::PRECISE_BPM != 0;
    for bpm in MIN_BPM as i32..=MAX_BPM as i32 {
        let dFt2BPMHz = if precise_bpm {
            bpm as f64 / 2.5 // what you see is what you get ;)
        } else {
            // use same lower BPM precision as FT2 w/ SB16 at 44000Hz (max rate)
            let ft2_samples_per_tick = ((ref_freq << 1) + (ref_freq >> 1)) / bpm;
            ref_freq as f64 / ft2_samples_per_tick as f64
        };

        let dSamplesPerTick = audioFreq as f64 / dFt2BPMHz;

        // for performance counter (syncing visuals to audio)
        let dTickTime = hpcFreq.freq64 as f64 / dFt2BPMHz;

        let i = (bpm - MIN_BPM as i32) as usize;
        audio.samplesPerTickIntTab[i] = dSamplesPerTick.trunc() as u32;
        audio.samplesPerTickFracTab[i] = (dSamplesPerTick.fract() * BPM_FRAC_SCALE as f64) as u64;

        songTickDuration56fp[i] = ((1.0 / dFt2BPMHz) * (1u64 << 56) as f64).round() as u64;

        audio.tickTimeIntTab[i] = dTickTime.trunc() as u32;
        audio.tickTimeFracTab[i] = (dTickTime.fract() * TICK_TIME_FRAC_SCALE as f64) as u64;
    }
}

/// For the piano in Instr. Ed. (values outside 0..95 can and will happen).
#[no_mangle]
pub unsafe extern "C" fn getPianoKey(period: i32, finetune: i8, relativeNote: i8) -> i32 {
    if audio.linearPeriodsFlag {
        let mut period = period >> 2;
        period += (finetune >> 3) as i32;

        (((10 * 12 * 16) - period) >> 4) - relativeNote as i32
    } else {
        // amiga periods, requires slower method (binary search in amiga period LUT)

        if period > amigaPeriodLUT[0] as i32 {
            return -1; // outside left piano edge
        }

        let finetune = ((finetune >> 3) as i32 + 16) as i8 as i32; // -128..127 -> 0..31

        let mut hi_period: i32 = 10 * 12 * 16;
        let mut lo_period: i32 = 0;

        for _ in 0..7 {
            let tmp_period = (((lo_period + hi_period) >> 1) & !15) + finetune;

            let look_up = (tmp_period - 16).max(0);

            if period >= amigaPeriodLUT[look_up as usize] as i32 {
                hi_period = (tmp_period - finetune) & !15;
            } else {
                lo_period = (tmp_period - finetune) & !15;
            }
        }

        (lo_period >> 4) - relativeNote as i32
    }
}

#[no_mangle]
pub unsafe extern "C" fn triggerNote(note: u8, efx: u8, efxData: u8, ch: *mut Channel) {
    let mut note = note;

    if note == NOTE_OFF {
        keyOff(ch);
        return;
    }

    // If we came from effect Rxy (retrig), we didn't check note yet. Do it here.
    if note == 0 {
        note = (*ch).noteNum;
        if note == 0 {
            return; // if still no note, exit from routine
        }
    }

    (*ch).noteNum = note;

    let mut ins = instr[(*ch).instrNum as usize];
    if ins.is_null() {
        ins = instr[0]; // empty instruments use this placeholder instrument
    }

    (*ch).instrPtr = ins;
    (*ch).mute = (*ins).mute;

    if note > 96 {
        note = 96; // non-FT2 sanity check
    }

    (*ch).smpNum = (*ins).note2SampleLUT[(note - 1) as usize] & 0xF; // FT2 doesn't mask here, but let's do it anyway
    let s = addr_of_mut!((*ins).smp[(*ch).smpNum as usize]);

    (*ch).smpPtr = s;
    (*ch).relativeNote = (*s).relativeNote;

    note = note.wrapping_add((*ch).relativeNote as u8);
    if note >= 10 * 12 {
        return; // unsigned check (also handles note < 0)
    }

    (*ch).oldVol = (*s).volume;
    (*ch).oldPan = (*s).panning;

    if efx == 0xE && (efxData & 0xF0) == 0x50 {
        (*ch).finetune = (((efxData & 0x0F) as i32 * 16) - 128) as i8; // E5x (Set Finetune)
    } else {
        (*ch).finetune = (*s).finetune;
    }

    if note != 0 {
        let note_index = (((note as i32 - 1) * 16) + (((*ch).finetune >> 3) as i32 + 16)) as u16; // 0..1935
        let period = note2period(note_index as usize);
        (*ch).outPeriod = period;
        (*ch).realPeriod = period;
    }

    (*ch).status |= CF_UPDATE_PERIOD + CS_UPDATE_VOL + CS_UPDATE_PAN + CS_TRIGGER_VOICE + CS_USE_QUICK_VOLRAMP;

    if efx == 9 {
        // 9xx (Set Sample Offset)
        if efxData > 0 {
            (*ch).sampleOffset = (*ch).efxData; // (sic: the channel's, not the parameter)
        }
        (*ch).smpStartPos = ((*ch).sampleOffset as i32) << 8;
    } else {
        (*ch).smpStartPos = 0; // no 9xx, reset sample offset
    }
}

/* ----------------------------------------------------------------------- */
/*                          TICK-ZERO EFFECTS                              */
/* ----------------------------------------------------------------------- */

type EfxRoutine = unsafe fn(ch: *mut Channel, param: u8);
type VolColumnEfxRoutine = unsafe fn(ch: *mut Channel);
type VolColumnEfxRoutine2 = unsafe fn(ch: *mut Channel, volColumnData: &mut u8);

unsafe fn dummy(_ch: *mut Channel, _param: u8) {}

unsafe fn finePitchSlideUp(ch: *mut Channel, param: u8) {
    let param = if param == 0 { (*ch).fPitchSlideUpSpeed } else { param };
    (*ch).fPitchSlideUpSpeed = param;

    (*ch).realPeriod = (*ch).realPeriod.wrapping_sub(param as u16 * 4);
    if ((*ch).realPeriod as i16) < 1 {
        (*ch).realPeriod = 1;
    }

    (*ch).outPeriod = (*ch).realPeriod;
    (*ch).status |= CF_UPDATE_PERIOD;
}

unsafe fn finePitchSlideDown(ch: *mut Channel, param: u8) {
    let param = if param == 0 { (*ch).fPitchSlideDownSpeed } else { param };
    (*ch).fPitchSlideDownSpeed = param;

    (*ch).realPeriod = (*ch).realPeriod.wrapping_add(param as u16 * 4);
    if ((*ch).realPeriod as i16) >= 32000 {
        (*ch).realPeriod = 32000 - 1; // FT2 bug, should've been unsigned comparison
    }

    (*ch).outPeriod = (*ch).realPeriod;
    (*ch).status |= CF_UPDATE_PERIOD;
}

unsafe fn setPortamentoCtrl(ch: *mut Channel, param: u8) {
    (*ch).semitonePortaMode = param != 0;
}

unsafe fn setVibratoCtrl(ch: *mut Channel, param: u8) {
    (*ch).vibTremCtrl = ((*ch).vibTremCtrl & 0xF0) | param;
}

unsafe fn patternLoop(ch: *mut Channel, param: u8) {
    if param == 0 {
        (*ch).patternLoopStartRow = (song.row & 0xFF) as u8;
    } else if (*ch).patternLoopCounter == 0 {
        (*ch).patternLoopCounter = param;

        song.pBreakPos = (*ch).patternLoopStartRow;
        song.pBreakFlag = true;
    } else {
        (*ch).patternLoopCounter = (*ch).patternLoopCounter.wrapping_sub(1);
        if (*ch).patternLoopCounter > 0 {
            song.pBreakPos = (*ch).patternLoopStartRow;
            song.pBreakFlag = true;
        }
    }
}

unsafe fn setTremoloCtrl(ch: *mut Channel, param: u8) {
    (*ch).vibTremCtrl = (param << 4) | ((*ch).vibTremCtrl & 0x0F);
}

unsafe fn fineVolSlideUp(ch: *mut Channel, param: u8) {
    let param = if param == 0 { (*ch).fVolSlideUpSpeed } else { param };
    (*ch).fVolSlideUpSpeed = param;

    (*ch).realVol = (*ch).realVol.wrapping_add(param);
    if (*ch).realVol > 64 {
        (*ch).realVol = 64;
    }

    (*ch).outVol = (*ch).realVol;
    (*ch).status |= CS_UPDATE_VOL;
}

unsafe fn fineVolFineDown(ch: *mut Channel, param: u8) {
    let param = if param == 0 { (*ch).fVolSlideDownSpeed } else { param };
    (*ch).fVolSlideDownSpeed = param;

    (*ch).realVol = (*ch).realVol.wrapping_sub(param);
    if ((*ch).realVol as i8) < 0 {
        (*ch).realVol = 0;
    }

    (*ch).outVol = (*ch).realVol;
    (*ch).status |= CS_UPDATE_VOL;
}

unsafe fn noteCut0(ch: *mut Channel, param: u8) {
    if param == 0 {
        // only a parameter of zero is handled here
        (*ch).realVol = 0;
        (*ch).outVol = 0;
        (*ch).status |= CS_UPDATE_VOL + CS_USE_QUICK_VOLRAMP;
    }
}

unsafe fn patternDelay(_ch: *mut Channel, param: u8) {
    if song.pattDelTime2 == 0 {
        song.pattDelTime = param.wrapping_add(1);
    }
}

static EJumpTab_TickZero: [EfxRoutine; 16] = [
    dummy,              // 0
    finePitchSlideUp,   // 1
    finePitchSlideDown, // 2
    setPortamentoCtrl,  // 3
    setVibratoCtrl,     // 4
    dummy,              // 5
    patternLoop,        // 6
    setTremoloCtrl,     // 7
    dummy,              // 8
    dummy,              // 9
    fineVolSlideUp,     // A
    fineVolFineDown,    // B
    noteCut0,           // C
    dummy,              // D
    patternDelay,       // E
    dummy,              // F
];

unsafe fn E_Effects_TickZero(ch: *mut Channel, param: u8) {
    let efx = param >> 4;
    let param = param & 0x0F;

    if (*ch).channelOff {
        // channel is muted, only handle certain E effects
        if efx == 0x6 {
            patternLoop(ch, param);
        } else if efx == 0xE {
            patternDelay(ch, param);
        }
        return;
    }

    EJumpTab_TickZero[efx as usize](ch, param);
}

unsafe fn positionJump(_ch: *mut Channel, param: u8) {
    if playMode != PLAYMODE_PATT && playMode != PLAYMODE_RECPATT {
        let pos = param as i16 - 1;
        if pos < 0 || pos as i32 >= song.songLength as i32 {
            bxxOverflow = true; // security fix not present in FT2...
        } else {
            song.songPos = pos;
        }
    }

    song.pBreakPos = 0;
    song.posJumpFlag = true;
}

unsafe fn patternBreak(_ch: *mut Channel, param: u8) {
    let param = ((param >> 4) * 10).wrapping_add(param & 0x0F);
    song.pBreakPos = if param <= 63 { param } else { 0 };
    song.posJumpFlag = true;
}

unsafe fn setSpeed(_ch: *mut Channel, param: u8) {
    if param >= 32 {
        song.BPM = param as u16;
        setMixerBPM(song.BPM as i32);
    } else {
        song.speed = param as u16;
        song.tick = param as u16;
    }
}

unsafe fn update_all_channel_volumes() {
    for i in 0..song.numChannels.max(0) as usize {
        channel[i].status |= CS_UPDATE_VOL;
    }
}

unsafe fn setGlobalVolume(_ch: *mut Channel, param: u8) {
    song.globalVolume = param.min(64) as u16;
    update_all_channel_volumes();
}

/// Lxx: set the volume (and, through an FT2 bug, maybe panning) envelope
/// position. `points`/`length` select the envelope; returns (pos, delta, value).
unsafe fn set_envelope_pos_for(
    points: *const [i16; 2],
    length: u8,
    param: u8,
    delta: &mut i16,
    value: &mut i16,
) -> u8 {
    let mut point: i8 = 0;
    let mut env_update = true;
    let mut tick: i32 = param as i32;

    if length > 1 {
        point += 1;
        for _ in 0..(length as i32 - 1) {
            if tick < env_point(points, point as isize)[0] as i32 {
                point -= 1;

                tick -= env_point(points, point as isize)[0] as i32;
                if tick == 0 {
                    // FT2 doesn't test for <= 0 here
                    env_update = false;
                    break;
                }

                let x0 = env_point(points, point as isize)[0];
                let x1 = env_point(points, point as isize + 1)[0];

                let x_diff = x1.wrapping_sub(x0);
                if x_diff <= 0 {
                    env_update = true;
                    break;
                }

                let y0 = env_point(points, point as isize)[1];
                let y1 = env_point(points, point as isize + 1)[1];

                let y_diff = y1.wrapping_sub(y0) as i8;
                *delta = (((y_diff as i32) << 8) / x_diff as i32) as i16;

                *value = (((y0 as i8 as i32) << 8) + ((*delta as i32).wrapping_mul(tick - 1) as i16) as i32) as i16;

                point += 1;

                env_update = false;
                break;
            }

            point += 1;
        }

        if env_update {
            point -= 1;
        }
    }

    if env_update {
        *delta = 0;
        *value = ((env_point(points, point as isize)[1] as i8 as i32) << 8) as i16;
    }

    if point as i32 >= length as i32 {
        point = (length as i32 - 1) as i8;
        if point < 0 {
            point = 0;
        }
    }

    point as u8
}

unsafe fn setEnvelopePos(ch: *mut Channel, param: u8) {
    let ins = (*ch).instrPtr;

    // *** VOLUME ENVELOPE ***
    if (*ins).volEnvFlags & ENV_ENABLED != 0 {
        (*ch).volEnvTick = (param as i32 - 1) as u16;
        let (mut delta, mut value) = ((*ch).volEnvDelta, (*ch).volEnvValue);
        (*ch).volEnvPos = set_envelope_pos_for((*ins).volEnvPoints.as_ptr(), (*ins).volEnvLength, param, &mut delta, &mut value);
        (*ch).volEnvDelta = delta;
        (*ch).volEnvValue = value;
    }

    // *** PANNING ENVELOPE ***
    if (*ins).volEnvFlags & ENV_SUSTAIN != 0 {
        // FT2 logic bug: should've been ins->panEnvFlags
        (*ch).panEnvTick = (param as i32 - 1) as u16;
        let (mut delta, mut value) = ((*ch).panEnvDelta, (*ch).panEnvValue);
        (*ch).panEnvPos = set_envelope_pos_for((*ins).panEnvPoints.as_ptr(), (*ins).panEnvLength, param, &mut delta, &mut value);
        (*ch).panEnvDelta = delta;
        (*ch).panEnvValue = value;
    }
}

static JumpTab_TickZero: [EfxRoutine; 36] = [
    dummy,              // 0
    dummy,              // 1
    dummy,              // 2
    dummy,              // 3
    dummy,              // 4
    dummy,              // 5
    dummy,              // 6
    dummy,              // 7
    dummy,              // 8
    dummy,              // 9
    dummy,              // A
    positionJump,       // B
    dummy,              // C
    patternBreak,       // D
    E_Effects_TickZero, // E
    setSpeed,           // F
    setGlobalVolume,    // G
    dummy,              // H
    dummy,              // I
    dummy,              // J
    dummy,              // K
    setEnvelopePos,     // L
    dummy,              // M
    dummy,              // N
    dummy,              // O
    dummy,              // P
    dummy,              // Q
    dummy,              // R
    dummy,              // S
    dummy,              // T
    dummy,              // U
    dummy,              // V
    dummy,              // W
    dummy,              // X
    dummy,              // Y
    dummy,              // Z
];

/// Called even if the channel is muted!
unsafe fn handleMoreEffects_TickZero(ch: *mut Channel) {
    if (*ch).efx > 35 {
        return;
    }
    JumpTab_TickZero[(*ch).efx as usize](ch, (*ch).efxData);
}

// -- tick-zero volume column effects --
// The 2nd parameter is used for a volume column quirk with the Rxy effect (multiNoteRetrig).

unsafe fn v_SetVibSpeed(ch: *mut Channel, vcd: &mut u8) {
    *vcd = ((*ch).volColumnVol & 0x0F) * 4;
    if *vcd != 0 {
        (*ch).vibratoSpeed = *vcd;
    }
}

unsafe fn v_SetVolume(ch: *mut Channel, vcd: &mut u8) {
    *vcd = vcd.wrapping_sub(16);
    if *vcd > 64 {
        *vcd = 64; // unnecessary check, but keep it just in case...
    }

    (*ch).realVol = *vcd;
    (*ch).outVol = *vcd;
    (*ch).status |= CS_UPDATE_VOL + CS_USE_QUICK_VOLRAMP;
}

unsafe fn v_FineVolSlideDown(ch: *mut Channel, vcd: &mut u8) {
    *vcd = (0u8.wrapping_sub((*ch).volColumnVol & 0x0F)).wrapping_add((*ch).realVol);
    if (*vcd as i8) < 0 {
        *vcd = 0;
    }

    (*ch).realVol = *vcd;
    (*ch).outVol = *vcd;
    (*ch).status |= CS_UPDATE_VOL;
}

unsafe fn v_FineVolSlideUp(ch: *mut Channel, vcd: &mut u8) {
    *vcd = ((*ch).volColumnVol & 0x0F).wrapping_add((*ch).realVol);
    if *vcd > 64 {
        *vcd = 64;
    }

    (*ch).realVol = *vcd;
    (*ch).outVol = *vcd;
    (*ch).status |= CS_UPDATE_VOL;
}

unsafe fn v_SetPan(ch: *mut Channel, vcd: &mut u8) {
    *vcd <<= 4;

    (*ch).outPan = *vcd;
    (*ch).status |= CS_UPDATE_PAN;
}

// -- non-tick-zero volume column effects --

unsafe fn v_VolSlideDown(ch: *mut Channel) {
    let mut new_vol = (0u8.wrapping_sub((*ch).volColumnVol & 0x0F)).wrapping_add((*ch).realVol);
    if (new_vol as i8) < 0 {
        new_vol = 0;
    }

    (*ch).realVol = new_vol;
    (*ch).outVol = new_vol;
    (*ch).status |= CS_UPDATE_VOL;
}

unsafe fn v_VolSlideUp(ch: *mut Channel) {
    let mut new_vol = ((*ch).volColumnVol & 0x0F).wrapping_add((*ch).realVol);
    if new_vol > 64 {
        new_vol = 64;
    }

    (*ch).realVol = new_vol;
    (*ch).outVol = new_vol;
    (*ch).status |= CS_UPDATE_VOL;
}

unsafe fn v_Vibrato(ch: *mut Channel) {
    let param = (*ch).volColumnVol & 0xF;
    if param > 0 {
        (*ch).vibratoDepth = param;
    }
    doVibrato(ch);
}

unsafe fn v_PanSlideLeft(ch: *mut Channel) {
    let mut tmp16 = ((*ch).outPan as u16).wrapping_add(0u8.wrapping_sub((*ch).volColumnVol & 0x0F) as u16);
    if tmp16 < 256 {
        tmp16 = 0; // includes an FT2 bug: pan-slide-left of 0 = set pan to 0
    }

    (*ch).outPan = tmp16 as u8;
    (*ch).status |= CS_UPDATE_PAN;
}

unsafe fn v_PanSlideRight(ch: *mut Channel) {
    let mut tmp16 = (*ch).outPan as u16 + ((*ch).volColumnVol & 0x0F) as u16;
    if tmp16 > 255 {
        tmp16 = 255;
    }

    (*ch).outPan = tmp16 as u8;
    (*ch).status |= CS_UPDATE_PAN;
}

unsafe fn v_Portamento(ch: *mut Channel) {
    portamento(ch, 0); // the last parameter is actually not used in portamento()
}

unsafe fn v_dummy(_ch: *mut Channel) {}

unsafe fn v_dummy2(_ch: *mut Channel, _vcd: &mut u8) {}

static VJumpTab_TickNonZero: [VolColumnEfxRoutine; 16] = [
    v_dummy, v_dummy, v_dummy, v_dummy,
    v_dummy, v_dummy, v_VolSlideDown, v_VolSlideUp,
    v_dummy, v_dummy, v_dummy, v_Vibrato,
    v_dummy, v_PanSlideLeft, v_PanSlideRight, v_Portamento,
];

static VJumpTab_TickZero: [VolColumnEfxRoutine2; 16] = [
    v_dummy2, v_SetVolume, v_SetVolume, v_SetVolume,
    v_SetVolume, v_SetVolume, v_dummy2, v_dummy2,
    v_FineVolSlideDown, v_FineVolSlideUp, v_SetVibSpeed, v_dummy2,
    v_SetPan, v_dummy2, v_dummy2, v_dummy2,
];

unsafe fn setPan(ch: *mut Channel, param: u8) {
    (*ch).outPan = param;
    (*ch).status |= CS_UPDATE_PAN;
}

unsafe fn setVol(ch: *mut Channel, param: u8) {
    let param = param.min(64);
    (*ch).realVol = param;
    (*ch).outVol = param;
    (*ch).status |= CS_UPDATE_VOL + CS_USE_QUICK_VOLRAMP;
}

unsafe fn extraFinePitchSlide(ch: *mut Channel, param: u8) {
    let slide_type = param >> 4;
    let param = param & 0x0F;

    if slide_type == 1 {
        // slide up
        let param = if param == 0 { (*ch).efPitchSlideUpSpeed } else { param };
        (*ch).efPitchSlideUpSpeed = param;

        let mut new_period = (*ch).realPeriod.wrapping_sub(param as u16);
        if (new_period as i16) < 1 {
            new_period = 1;
        }

        (*ch).outPeriod = new_period;
        (*ch).realPeriod = new_period;
        (*ch).status |= CF_UPDATE_PERIOD;
    } else if slide_type == 2 {
        // slide down
        let param = if param == 0 { (*ch).efPitchSlideDownSpeed } else { param };
        (*ch).efPitchSlideDownSpeed = param;

        let mut new_period = (*ch).realPeriod.wrapping_add(param as u16);
        if (new_period as i16) >= 32000 {
            new_period = 32000 - 1; // FT2 bug, should've been unsigned comparison
        }

        (*ch).outPeriod = new_period;
        (*ch).realPeriod = new_period;
        (*ch).status |= CF_UPDATE_PERIOD;
    }
}

/// `param` is never used (needed for the effect jump table structure).
unsafe fn doMultiNoteRetrig(ch: *mut Channel, _param: u8) {
    let cnt = (*ch).noteRetrigCounter.wrapping_add(1);
    if cnt < (*ch).noteRetrigSpeed {
        (*ch).noteRetrigCounter = cnt;
        return;
    }

    (*ch).noteRetrigCounter = 0;

    let mut vol = (*ch).realVol as i16;
    match (*ch).noteRetrigVol {
        0x1 => vol -= 1,
        0x2 => vol -= 2,
        0x3 => vol -= 4,
        0x4 => vol -= 8,
        0x5 => vol -= 16,
        0x6 => vol = (vol >> 1) + (vol >> 3) + (vol >> 4),
        0x7 => vol >>= 1,
        0x8 => {} // does not change the volume
        0x9 => vol += 1,
        0xA => vol += 2,
        0xB => vol += 4,
        0xC => vol += 8,
        0xD => vol += 16,
        0xE => vol = (vol >> 1) + vol,
        0xF => vol += vol,
        _ => {}
    }
    let vol = clamp(vol, 0, 64);

    (*ch).realVol = vol as u8;
    (*ch).outVol = (*ch).realVol;

    if (0x10..=0x50).contains(&(*ch).volColumnVol) {
        (*ch).outVol = (*ch).volColumnVol - 0x10;
        (*ch).realVol = (*ch).outVol;
    } else if (0xC0..=0xCF).contains(&(*ch).volColumnVol) {
        (*ch).outPan = ((*ch).volColumnVol & 0x0F) << 4;
    }

    triggerNote(0, 0, 0, ch);
}

unsafe fn multiNoteRetrig(ch: *mut Channel, param: u8, volume_column_data: u8) {
    let speed = param & 0x0F;
    (*ch).noteRetrigSpeed = if speed == 0 { (*ch).noteRetrigSpeed } else { speed };

    let vol = param >> 4;
    (*ch).noteRetrigVol = if vol == 0 { (*ch).noteRetrigVol } else { vol };

    if volume_column_data == 0 {
        doMultiNoteRetrig(ch, 0);
    }
}

unsafe fn handleEffects_TickZero(ch: *mut Channel) {
    // volume column effects

    // FT2 quirk: this one is changed by vol column effects, then used for a Rxy (multiNoteRetrig) check
    let mut new_vol_col = (*ch).volColumnVol;
    VJumpTab_TickZero[((*ch).volColumnVol >> 4) as usize](ch, &mut new_vol_col);

    // normal effects
    let param = (*ch).efxData;
    if (*ch).efx == 0 && param == 0 {
        return; // no effect
    }

    match (*ch).efx {
        8 => setPan(ch, param),
        12 => setVol(ch, param),
        27 => multiNoteRetrig(ch, param, new_vol_col),
        33 => extraFinePitchSlide(ch, param),
        _ => {}
    }

    handleMoreEffects_TickZero(ch);
}

unsafe fn preparePortamento(ch: *mut Channel, p: *const Note, inst: u8) {
    if (*p).note > 0 {
        if (*p).note == NOTE_OFF {
            keyOff(ch);
        } else {
            let note = ((((*p).note as i32 - 1) + (*ch).relativeNote as i32) * 16 + (((*ch).finetune >> 3) as i32 + 16)) as u16;
            if (note as usize) < MAX_NOTES {
                (*ch).portamentoTargetPeriod = note2period(note as usize);

                (*ch).portamentoDirection = if (*ch).portamentoTargetPeriod == (*ch).realPeriod {
                    0
                } else if (*ch).portamentoTargetPeriod > (*ch).realPeriod {
                    1
                } else {
                    2
                };
            }
        }
    }

    if inst > 0 {
        resetVolumes(ch);
        if (*p).note != NOTE_OFF {
            triggerInstrument(ch);
        }
    }
}

unsafe fn getNewNote(ch: *mut Channel, p: *const Note) {
    let p_note = (*p).note;
    let p_instr = (*p).instr;
    let p_efx = (*p).efx;
    let p_efx_data = (*p).efxData;

    (*ch).volColumnVol = (*p).vol;

    if (*ch).efx == 0 {
        if (*ch).efxData > 0 {
            // we have an arpeggio running, set period back
            (*ch).outPeriod = (*ch).realPeriod;
            (*ch).status |= CF_UPDATE_PERIOD;
        }
    } else if ((*ch).efx == 4 || (*ch).efx == 6) && (p_efx != 4 && p_efx != 6) {
        // if we have a vibrato on previous row (ch) that ends at current row (p), set period back
        (*ch).outPeriod = (*ch).realPeriod;
        (*ch).status |= CF_UPDATE_PERIOD;
    }

    (*ch).efx = p_efx;
    (*ch).efxData = p_efx_data;
    (*ch).copyOfInstrAndNote = ((p_instr as u16) << 8) | p_note as u16;

    if (*ch).channelOff {
        // channel is muted, only handle certain effects
        handleMoreEffects_TickZero(ch);
        return;
    }

    // this "inst" variable is used for later if-checks...
    let mut inst = p_instr;
    if inst > 0 {
        if inst as usize <= MAX_INST {
            (*ch).instrNum = inst;
        } else {
            inst = 0;
        }
    }

    if p_efx == 0x0E && (0xD1..=0xDF).contains(&p_efx_data) {
        return; // we have a note delay (ED1..EDF)
    }

    // only handle effects here while no E90 (retrigger note w/ parameter zero)
    if p_efx != 0x0E || p_efx_data != 0x90 {
        if ((*ch).volColumnVol & 0xF0) == 0xF0 {
            // gxx
            let param = (*ch).volColumnVol & 0x0F;
            if param > 0 {
                (*ch).portamentoSpeed = ((param as u16) << 4) * 4;
            }

            preparePortamento(ch, p, inst);
            handleEffects_TickZero(ch);
            return;
        }

        if p_efx == 3 || p_efx == 5 {
            // 3xx or 5xx
            if p_efx != 5 && p_efx_data != 0 {
                (*ch).portamentoSpeed = p_efx_data as u16 * 4;
            }

            preparePortamento(ch, p, inst);
            handleEffects_TickZero(ch);
            return;
        }

        if p_efx == 0x14 && p_efx_data == 0 {
            // K00 (KeyOff - only handle tick 0 here)
            keyOff(ch);

            if inst != 0 {
                resetVolumes(ch);
            }

            handleEffects_TickZero(ch);
            return;
        }

        if p_note == 0 {
            if inst > 0 {
                resetVolumes(ch);
                triggerInstrument(ch);
            }

            handleEffects_TickZero(ch);
            return;
        }
    }

    if p_note == NOTE_OFF {
        keyOff(ch);
    } else {
        triggerNote(p_note, p_efx, p_efx_data, ch);
    }

    if inst > 0 {
        resetVolumes(ch);
        if p_note != NOTE_OFF {
            triggerInstrument(ch);
        }
    }

    handleEffects_TickZero(ch);
}

/* ----------------------------------------------------------------------- */
/*                    ENVELOPES, AUTO-VIBRATO, OUTPUT                      */
/* ----------------------------------------------------------------------- */

/// One tick of a volume or panning envelope. Returns the (unclamped) value.
unsafe fn tick_envelope(
    points: *const [i16; 2],
    length: u8,
    flags: u8,
    sustain: u8,
    loop_start: u8,
    loop_end: u8,
    key_off: bool,
    env_tick: &mut u16,
    env_pos: &mut u8,
    env_delta: &mut i16,
    env_value: &mut i16,
) -> i16 {
    let mut env_val: i16 = 0;
    let mut did_interpolate = false;
    let mut pos = *env_pos;

    *env_tick = env_tick.wrapping_add(1);

    if *env_tick as i32 == env_point(points, pos as isize)[0] as i32 {
        *env_value = ((env_point(points, pos as isize)[1] as i8 as i32) << 8) as i16;

        pos = pos.wrapping_add(1);
        if flags & ENV_LOOP != 0 {
            pos = pos.wrapping_sub(1);

            if pos == loop_end && (flags & ENV_SUSTAIN == 0 || pos != sustain || !key_off) {
                pos = loop_start;
                *env_tick = env_point(points, pos as isize)[0] as u16;
                *env_value = ((env_point(points, pos as isize)[1] as i8 as i32) << 8) as i16;
            }

            pos = pos.wrapping_add(1);
        }

        if pos < length {
            let mut interpolate = true;
            if flags & ENV_SUSTAIN != 0 && !key_off && pos as i32 - 1 == sustain as i32 {
                pos = pos.wrapping_sub(1);
                *env_delta = 0;
                interpolate = false;
            }

            if interpolate {
                *env_pos = pos;

                let x0 = env_point(points, pos as isize - 1)[0];
                let x1 = env_point(points, pos as isize)[0];

                let x_diff = x1.wrapping_sub(x0);
                if x_diff > 0 {
                    let y0 = env_point(points, pos as isize - 1)[1];
                    let y1 = env_point(points, pos as isize)[1];

                    let y_diff = y1.wrapping_sub(y0) as i8;
                    *env_delta = (((y_diff as i32) << 8) / x_diff as i32) as i16;

                    env_val = *env_value;
                    did_interpolate = true;
                } else {
                    *env_delta = 0;
                }
            }
        } else {
            *env_delta = 0;
        }
    }

    if !did_interpolate {
        *env_value = env_value.wrapping_add(*env_delta);
        env_val = *env_value;

        // FT2 tests the upper byte here (unsigned test!)
        let env_hi_byte = (env_val >> 8) as u8;
        if env_hi_byte > 64 {
            env_val = if env_hi_byte <= 160 { 64 * 256 } else { 0 }; // 160 unsigned is -64 signed
            *env_delta = 0;
        }
    }

    env_val
}

#[no_mangle]
pub unsafe extern "C" fn updateVolPanAutoVib(ch: *mut Channel) {
    let ins = (*ch).instrPtr;

    // *** FADEOUT ON KEY OFF ***
    if (*ch).keyOff {
        if (*ch).fadeoutSpeed > (*ch).fadeoutVol {
            (*ch).fadeoutVol = 0;
            (*ch).fadeoutSpeed = 0;
        } else {
            (*ch).fadeoutVol -= (*ch).fadeoutSpeed;
        }

        (*ch).status |= CS_UPDATE_VOL; // always update volume, even if fadeout has reached 0
    }

    // handle volumes

    if !(*ch).mute {
        let vol = (song.globalVolume as i32).wrapping_mul((*ch).outVol as i32).wrapping_mul((*ch).fadeoutVol as i32);
        let mut fVol = vol as f32 * (1.0f32 / (64.0f32 * 64.0f32 * 32768.0f32));

        // *** VOLUME ENVELOPE ***
        if (*ins).volEnvFlags & ENV_ENABLED != 0 {
            let (mut tick, mut pos, mut delta, mut value) = ((*ch).volEnvTick, (*ch).volEnvPos, (*ch).volEnvDelta, (*ch).volEnvValue);
            let env_val = tick_envelope(
                (*ins).volEnvPoints.as_ptr(),
                (*ins).volEnvLength,
                (*ins).volEnvFlags,
                (*ins).volEnvSustain,
                (*ins).volEnvLoopStart,
                (*ins).volEnvLoopEnd,
                (*ch).keyOff,
                &mut tick,
                &mut pos,
                &mut delta,
                &mut value,
            );
            (*ch).volEnvTick = tick;
            (*ch).volEnvPos = pos;
            (*ch).volEnvDelta = delta;
            (*ch).volEnvValue = value;

            // FT2 shifts envVal to the right by 8 here, but we prefer to keep all the bits :)
            // (calculated in single-precision float instead of bit-reduced integer arithmetic)
            let mut fEnvVal = env_val as u16 as f32 * (1.0f32 / (64.0f32 * 256.0f32));
            if fEnvVal > 1.0 {
                fEnvVal = 1.0; // can happen when we don't shift envVal to the right by 8 first
            }

            fVol *= fEnvVal;

            (*ch).status |= CS_UPDATE_VOL; // update mixer vol every tick when vol envelope is enabled
        }

        // FT2 doesn't clamp the volume, but let's do it just in case
        if fVol > 1.0 {
            fVol = 1.0;
        }

        (*ch).fFinalVol = fVol;
    } else {
        (*ch).fFinalVol = 0.0; // instrument muted, zero out volume
    }

    // *** PANNING ENVELOPE ***

    if (*ins).panEnvFlags & ENV_ENABLED != 0 {
        let (mut tick, mut pos, mut delta, mut value) = ((*ch).panEnvTick, (*ch).panEnvPos, (*ch).panEnvDelta, (*ch).panEnvValue);
        let mut env_val = tick_envelope(
            (*ins).panEnvPoints.as_ptr(),
            (*ins).panEnvLength,
            (*ins).panEnvFlags,
            (*ins).panEnvSustain,
            (*ins).panEnvLoopStart,
            (*ins).panEnvLoopEnd,
            (*ch).keyOff,
            &mut tick,
            &mut pos,
            &mut delta,
            &mut value,
        );
        (*ch).panEnvTick = tick;
        (*ch).panEnvPos = pos;
        (*ch).panEnvDelta = delta;
        (*ch).panEnvValue = value;

        let mut pan_mul: i16 = (*ch).outPan as i16 - 128;
        if pan_mul >= 0 {
            pan_mul = -pan_mul;
        }
        pan_mul += 128;
        pan_mul <<= 3;

        env_val = env_val.wrapping_sub(32 * 256); // center pan env. value (0*256..64*256 -> -32*256..32*256)
        let pan_add = ((env_val as i32 * pan_mul as i32) >> 16) as i8;

        (*ch).finalPan = (*ch).outPan.wrapping_add(pan_add as u8);
        (*ch).status |= CS_UPDATE_PAN; // update pan every tick because pan envelope is enabled
    } else {
        (*ch).finalPan = (*ch).outPan;
    }

    // *** AUTO VIBRATO ***
    let midi_enabled = std::ptr::read_volatile(std::ptr::addr_of!(crate::ft2_midi::midi.enable));
    if (*ch).midiVibDepth > 0 || (*ins).autoVibDepth > 0 {
        let mut auto_vib_amp: u16;

        if (*ch).autoVibSweep > 0 {
            auto_vib_amp = (*ch).autoVibSweep;
            if !(*ch).keyOff {
                auto_vib_amp = auto_vib_amp.wrapping_add((*ch).autoVibAmp);
                if (auto_vib_amp >> 8) > (*ins).autoVibDepth as u16 {
                    auto_vib_amp = ((*ins).autoVibDepth as u16) << 8;
                    (*ch).autoVibSweep = 0;
                }

                (*ch).autoVibAmp = auto_vib_amp;
            }
        } else {
            auto_vib_amp = (*ch).autoVibAmp;
        }

        // non-FT2 hack to make modulation wheel work when auto vibrato rate is zero
        if (*ch).midiVibDepth > 0 && (*ins).autoVibRate == 0 {
            (*ins).autoVibRate = 0x20;
        }

        auto_vib_amp = auto_vib_amp.wrapping_add((*ch).midiVibDepth);
        (*ch).autoVibPos = (*ch).autoVibPos.wrapping_add((*ins).autoVibRate);

        let pos = (*ch).autoVibPos as i32;
        let mut auto_vib_val: i16 = match (*ins).autoVibType {
            1 => if pos > 127 { 64 } else { -64 },             // square
            2 => ((((pos >> 1) + 64) & 127) - 64) as i16,      // ramp up
            3 => (((-(pos >> 1) + 64) & 127) - 64) as i16,     // ramp down
            _ => autoVibSineTab[pos as usize] as i16,          // sine
        };

        auto_vib_val = ((auto_vib_val as i32 * auto_vib_amp as i16 as i32) >> (6 + 8)) as i16;

        let mut tmp_period = (*ch).outPeriod.wrapping_add(auto_vib_val as u16);
        if tmp_period >= 32000 {
            tmp_period = 0; // unsigned comparison!
        }

        if midi_enabled {
            tmp_period = tmp_period.wrapping_sub((*ch).midiPitch as u16);
        }

        (*ch).finalPeriod = tmp_period;
        (*ch).status |= CF_UPDATE_PERIOD;
    } else {
        (*ch).finalPeriod = (*ch).outPeriod;

        if midi_enabled {
            (*ch).finalPeriod = (*ch).finalPeriod.wrapping_sub((*ch).midiPitch as u16);
            (*ch).status |= CF_UPDATE_PERIOD;
        }
    }
}

/* ----------------------------------------------------------------------- */
/*                         NON-ZERO-TICK EFFECTS                           */
/* ----------------------------------------------------------------------- */

/// For arpeggio and portamento (semitone-slide mode).
unsafe fn period2NotePeriod(period: u16, output_note_offset: u8, ch: *mut Channel) -> u16 {
    let fine_tune = ((*ch).finetune >> 3) as i32 + 16;

    // FT2 bug, should've been 10*12*16. Notes above B-7 (95) will have issues.
    // You can only achieve such high notes by having a high relative note setting.
    let mut hi_period: i32 = 8 * 12 * 16;
    let mut lo_period: i32 = 0;

    for _ in 0..8 {
        let tmp_period = (((lo_period + hi_period) >> 1) & !15) + fine_tune;

        // safety fix (C-0 w/ f.tune <= -65). This seems to result in 0 in FT2 (TODO: verify)
        let look_up = (tmp_period - 8).max(0);

        if period >= note2period(look_up as usize) {
            hi_period = (tmp_period - fine_tune) & !15;
        } else {
            lo_period = (tmp_period - fine_tune) & !15;
        }
    }

    let mut tmp_period = lo_period + fine_tune + ((output_note_offset as i32) << 4);
    if tmp_period >= (8 * 12 * 16 + 15) - 1 {
        tmp_period = (8 * 12 * 16 + 16) - 1; // FT2 bug, should've been 10*12*16+16 (also notice the +2 difference)
    }

    note2period(tmp_period as usize)
}

unsafe fn doVibrato(ch: *mut Channel) {
    let mut tmp_vib: u8 = ((*ch).vibratoPos >> 2) & 0x1F;

    match (*ch).vibTremCtrl & 3 {
        0 => tmp_vib = vibratoTab[tmp_vib as usize], // sine
        1 => {
            // ramp
            tmp_vib <<= 3;
            if ((*ch).vibratoPos as i8) < 0 {
                tmp_vib = !tmp_vib;
            }
        }
        _ => tmp_vib = 255, // square
    }

    tmp_vib = ((tmp_vib as u32 * (*ch).vibratoDepth as u32) >> 5) as u8; // logical shift (unsigned calc.), not arithmetic shift

    (*ch).outPeriod = if ((*ch).vibratoPos as i8) < 0 {
        (*ch).realPeriod.wrapping_sub(tmp_vib as u16)
    } else {
        (*ch).realPeriod.wrapping_add(tmp_vib as u16)
    };

    (*ch).status |= CF_UPDATE_PERIOD;
    (*ch).vibratoPos = (*ch).vibratoPos.wrapping_add((*ch).vibratoSpeed);
}

unsafe fn arpeggio(ch: *mut Channel, param: u8) {
    let tick = arpeggioTab[(song.tick & 31) as usize];
    if tick == 0 {
        (*ch).outPeriod = (*ch).realPeriod;
    } else {
        let note_offset = if tick == 1 { param >> 4 } else { param & 0x0F }; // tick 2
        (*ch).outPeriod = period2NotePeriod((*ch).realPeriod, note_offset, ch);
    }

    (*ch).status |= CF_UPDATE_PERIOD;
}

unsafe fn pitchSlideUp(ch: *mut Channel, param: u8) {
    let param = if param == 0 { (*ch).pitchSlideUpSpeed } else { param };
    (*ch).pitchSlideUpSpeed = param;

    (*ch).realPeriod = (*ch).realPeriod.wrapping_sub(param as u16 * 4);
    if ((*ch).realPeriod as i16) < 1 {
        (*ch).realPeriod = 1;
    }

    (*ch).outPeriod = (*ch).realPeriod;
    (*ch).status |= CF_UPDATE_PERIOD;
}

unsafe fn pitchSlideDown(ch: *mut Channel, param: u8) {
    let param = if param == 0 { (*ch).pitchSlideDownSpeed } else { param };
    (*ch).pitchSlideDownSpeed = param;

    (*ch).realPeriod = (*ch).realPeriod.wrapping_add(param as u16 * 4);
    if ((*ch).realPeriod as i16) >= 32000 {
        (*ch).realPeriod = 32000 - 1; // FT2 bug, should've been unsigned comparison
    }

    (*ch).outPeriod = (*ch).realPeriod;
    (*ch).status |= CF_UPDATE_PERIOD;
}

/// `_param` is not used (here for the effect jump table structure).
unsafe fn portamento(ch: *mut Channel, _param: u8) {
    if (*ch).portamentoDirection == 0 {
        return;
    }

    if (*ch).portamentoDirection > 1 {
        (*ch).realPeriod = (*ch).realPeriod.wrapping_sub((*ch).portamentoSpeed);
        if ((*ch).realPeriod as i16) <= ((*ch).portamentoTargetPeriod as i16) {
            (*ch).portamentoDirection = 1;
            (*ch).realPeriod = (*ch).portamentoTargetPeriod;
        }
    } else {
        (*ch).realPeriod = (*ch).realPeriod.wrapping_add((*ch).portamentoSpeed);
        if (*ch).realPeriod >= (*ch).portamentoTargetPeriod {
            (*ch).portamentoDirection = 1;
            (*ch).realPeriod = (*ch).portamentoTargetPeriod;
        }
    }

    (*ch).outPeriod = if (*ch).semitonePortaMode { period2NotePeriod((*ch).realPeriod, 0, ch) } else { (*ch).realPeriod };

    (*ch).status |= CF_UPDATE_PERIOD;
}

unsafe fn vibrato(ch: *mut Channel, param: u8) {
    if param > 0 {
        let depth = param & 0x0F;
        if depth > 0 {
            (*ch).vibratoDepth = depth;
        }

        let speed = (param & 0xF0) >> 2;
        if speed > 0 {
            (*ch).vibratoSpeed = speed;
        }
    }

    doVibrato(ch);
}

unsafe fn portamentoPlusVolSlide(ch: *mut Channel, param: u8) {
    portamento(ch, 0);
    volSlide(ch, param);
}

unsafe fn vibratoPlusVolSlide(ch: *mut Channel, param: u8) {
    doVibrato(ch);
    volSlide(ch, param);
}

unsafe fn tremolo(ch: *mut Channel, param: u8) {
    if param > 0 {
        let depth = param & 0x0F;
        if depth > 0 {
            (*ch).tremoloDepth = depth;
        }

        let speed = (param & 0xF0) >> 2;
        if speed > 0 {
            (*ch).tremoloSpeed = speed;
        }
    }

    let mut tmp_trem: u8 = ((*ch).tremoloPos >> 2) & 0x1F;
    match ((*ch).vibTremCtrl >> 4) & 3 {
        0 => tmp_trem = vibratoTab[tmp_trem as usize], // sine
        1 => {
            // ramp
            tmp_trem <<= 3;
            if ((*ch).vibratoPos as i8) < 0 {
                tmp_trem = !tmp_trem; // FT2 bug, should've been ch->tremoloPos
            }
        }
        _ => tmp_trem = 255, // square
    }
    tmp_trem = ((tmp_trem as u32 * (*ch).tremoloDepth as u32) >> 6) as u8; // logical shift (unsigned calc.), not arithmetic shift

    let trem_vol: i16 = if ((*ch).tremoloPos as i8) < 0 {
        ((*ch).realVol as i16 - tmp_trem as i16).max(0)
    } else {
        ((*ch).realVol as i16 + tmp_trem as i16).min(64)
    };

    (*ch).outVol = trem_vol as u8;
    (*ch).status |= CS_UPDATE_VOL;

    (*ch).tremoloPos = (*ch).tremoloPos.wrapping_add((*ch).tremoloSpeed);
}

unsafe fn volSlide(ch: *mut Channel, param: u8) {
    let param = if param == 0 { (*ch).volSlideSpeed } else { param };
    (*ch).volSlideSpeed = param;

    let mut new_vol = (*ch).realVol;
    if (param & 0xF0) == 0 {
        new_vol = new_vol.wrapping_sub(param);
        if (new_vol as i8) < 0 {
            new_vol = 0;
        }
    } else {
        new_vol = new_vol.wrapping_add(param >> 4);
        if new_vol > 64 {
            new_vol = 64;
        }
    }

    (*ch).realVol = new_vol;
    (*ch).outVol = new_vol;
    (*ch).status |= CS_UPDATE_VOL;
}

unsafe fn globalVolSlide(ch: *mut Channel, param: u8) {
    let param = if param == 0 { (*ch).globVolSlideSpeed } else { param };
    (*ch).globVolSlideSpeed = param;

    let mut new_vol = song.globalVolume as u8;
    if (param & 0xF0) == 0 {
        new_vol = new_vol.wrapping_sub(param);
        if (new_vol as i8) < 0 {
            new_vol = 0;
        }
    } else {
        new_vol = new_vol.wrapping_add(param >> 4);
        if new_vol > 64 {
            new_vol = 64;
        }
    }

    song.globalVolume = new_vol as u16;
    update_all_channel_volumes();
}

unsafe fn keyOffCmd(ch: *mut Channel, param: u8) {
    if (song.speed.wrapping_sub(song.tick)) as u8 == (param & 31) {
        keyOff(ch);
    }
}

unsafe fn panningSlide(ch: *mut Channel, param: u8) {
    let param = if param == 0 { (*ch).panningSlideSpeed } else { param };
    (*ch).panningSlideSpeed = param;

    let mut new_pan = (*ch).outPan as i16;
    if (param & 0xF0) == 0 {
        new_pan = (new_pan - param as i16).max(0);
    } else {
        new_pan = (new_pan + (param >> 4) as i16).min(255);
    }

    (*ch).outPan = new_pan as u8;
    (*ch).status |= CS_UPDATE_PAN;
}

unsafe fn tremor(ch: *mut Channel, param: u8) {
    let param = if param == 0 { (*ch).tremorParam } else { param };
    (*ch).tremorParam = param;

    let mut tremor_sign = (*ch).tremorPos & 0x80;
    let mut tremor_data = ((*ch).tremorPos & 0x7F).wrapping_sub(1);

    if (tremor_data as i8) < 0 {
        if tremor_sign == 0x80 {
            tremor_sign = 0x00;
            tremor_data = param & 0x0F;
        } else {
            tremor_sign = 0x80;
            tremor_data = param >> 4;
        }
    }

    (*ch).tremorPos = tremor_sign | tremor_data;
    (*ch).outVol = if tremor_sign == 0x80 { (*ch).realVol } else { 0 };
    (*ch).status |= CS_UPDATE_VOL + CS_USE_QUICK_VOLRAMP;
}

unsafe fn retrigNote(ch: *mut Channel, param: u8) {
    if param == 0 {
        return; // E9x with a param of zero is handled in getNewNote()
    }

    if (song.speed as i32 - song.tick as i32) % param as i32 == 0 {
        triggerNote(0, 0, 0, ch);
        triggerInstrument(ch);
    }
}

unsafe fn noteCut(ch: *mut Channel, param: u8) {
    if (song.speed.wrapping_sub(song.tick)) as u8 == param {
        (*ch).realVol = 0;
        (*ch).outVol = 0;
        (*ch).status |= CS_UPDATE_VOL + CS_USE_QUICK_VOLRAMP;
    }
}

unsafe fn noteDelay(ch: *mut Channel, param: u8) {
    if (song.speed.wrapping_sub(song.tick)) as u8 == param {
        let note = ((*ch).copyOfInstrAndNote & 0x00FF) as u8;
        triggerNote(note, 0, 0, ch);

        let instrument = ((*ch).copyOfInstrAndNote >> 8) as u8;
        if instrument > 0 {
            resetVolumes(ch);
        }

        triggerInstrument(ch);

        if (0x10..=0x50).contains(&(*ch).volColumnVol) {
            (*ch).outVol = (*ch).volColumnVol - 16;
            (*ch).realVol = (*ch).outVol;
        } else if (0xC0..=0xCF).contains(&(*ch).volColumnVol) {
            (*ch).outPan = ((*ch).volColumnVol & 0x0F) << 4;
        }
    }
}

static EJumpTab_TickNonZero: [EfxRoutine; 16] = [
    dummy,      // 0
    dummy,      // 1
    dummy,      // 2
    dummy,      // 3
    dummy,      // 4
    dummy,      // 5
    dummy,      // 6
    dummy,      // 7
    dummy,      // 8
    retrigNote, // 9
    dummy,      // A
    dummy,      // B
    noteCut,    // C
    noteDelay,  // D
    dummy,      // E
    dummy,      // F
];

unsafe fn E_Effects_TickNonZero(ch: *mut Channel, param: u8) {
    EJumpTab_TickNonZero[(param >> 4) as usize](ch, param & 0xF);
}

static JumpTab_TickNonZero: [EfxRoutine; 36] = [
    arpeggio,               // 0
    pitchSlideUp,           // 1
    pitchSlideDown,         // 2
    portamento,             // 3
    vibrato,                // 4
    portamentoPlusVolSlide, // 5
    vibratoPlusVolSlide,    // 6
    tremolo,                // 7
    dummy,                  // 8
    dummy,                  // 9
    volSlide,               // A
    dummy,                  // B
    dummy,                  // C
    dummy,                  // D
    E_Effects_TickNonZero,  // E
    dummy,                  // F
    dummy,                  // G
    globalVolSlide,         // H
    dummy,                  // I
    dummy,                  // J
    keyOffCmd,              // K
    dummy,                  // L
    dummy,                  // M
    dummy,                  // N
    dummy,                  // O
    panningSlide,           // P
    dummy,                  // Q
    doMultiNoteRetrig,      // R
    dummy,                  // S
    tremor,                 // T
    dummy,                  // U
    dummy,                  // V
    dummy,                  // W
    dummy,                  // X
    dummy,                  // Y
    dummy,                  // Z
];

unsafe fn handleEffects_TickNonZero(ch: *mut Channel) {
    if (*ch).channelOff {
        return; // muted
    }

    // volume column effects
    VJumpTab_TickNonZero[((*ch).volColumnVol >> 4) as usize](ch);

    // normal effects
    if ((*ch).efx == 0 && (*ch).efxData == 0) || (*ch).efx > 35 {
        return; // no effect
    }

    JumpTab_TickNonZero[(*ch).efx as usize](ch, (*ch).efxData);
}

/* ----------------------------------------------------------------------- */
/*                              TICK HANDLER                               */
/* ----------------------------------------------------------------------- */

unsafe fn getNextPos() {
    if song.tick != 1 {
        return;
    }

    song.row = song.row.wrapping_add(1);

    if song.pattDelTime > 0 {
        song.pattDelTime2 = song.pattDelTime;
        song.pattDelTime = 0;
    }

    if song.pattDelTime2 > 0 {
        song.pattDelTime2 -= 1;
        if song.pattDelTime2 > 0 {
            song.row = song.row.wrapping_sub(1);
        }
    }

    if song.pBreakFlag {
        song.pBreakFlag = false;
        song.row = song.pBreakPos as i16;
    }

    if song.row >= song.currNumRows || song.posJumpFlag {
        song.row = song.pBreakPos as i16;
        song.pBreakPos = 0;
        song.posJumpFlag = false;

        if playMode != PLAYMODE_PATT && playMode != PLAYMODE_RECPATT {
            if bxxOverflow {
                song.songPos = 0;
                bxxOverflow = false;
            } else {
                song.songPos = song.songPos.wrapping_add(1);
                if song.songPos as i32 >= song.songLength as i32 {
                    std::ptr::write_volatile(addr_of_mut!(editor.wavReachedEndFlag), true);
                    song.songPos = song.songLoopStart as i16;
                }
            }

            song.pattNum = song.orders[(song.songPos & 0xFF) as usize] as i16;
            song.currNumRows = patternNumRows[(song.pattNum & 0xFF) as usize];
        }

        // Because of a bug in FT2, pattern loop commands will manipulate the row
        // the next pattern will begin at (should be 0). However, this can
        // overflow the number of rows (length) for that pattern and cause
        // out-of-bounds reads. Set to row 0 in this case.
        if song.row >= song.currNumRows {
            song.row = 0;
        }
    }
}

/// Stops reading pattern data.
#[no_mangle]
pub unsafe extern "C" fn pauseMusic() {
    std::ptr::write_volatile(addr_of_mut!(musicPaused), true);
    while vread!(replayerBusy) {
        std::hint::spin_loop();
    }
}

/// Starts reading pattern data.
#[no_mangle]
pub unsafe extern "C" fn resumeMusic() {
    std::ptr::write_volatile(addr_of_mut!(musicPaused), false);
}

/// Periodically called from the audio callback.
#[no_mangle]
pub unsafe extern "C" fn tickReplayer() {
    let num_channels = song.numChannels.max(0) as usize;

    if !songPlaying {
        for i in 0..num_channels {
            updateVolPanAutoVib(addr_of_mut!(channel[i]));
        }
        return;
    }

    // for song playback counter (hh:mm:ss)
    if song.BPM as usize >= MIN_BPM && song.BPM as usize <= MAX_BPM {
        song.playbackSecondsFrac56fp += songTickDuration56fp[song.BPM as usize - MIN_BPM];

        if song.playbackSecondsFrac56fp >= (1u64 << 56) {
            song.playbackSecondsFrac56fp &= (1u64 << 56) - 1;

            let mut seconds = vread!(song.playbackSeconds) + 1;
            if seconds >= (99 * 60 * 60) + 60 {
                seconds = 0; // wrap around 99:59:59 -> 00:00:00
            }
            std::ptr::write_volatile(addr_of_mut!(song.playbackSeconds), seconds);
        }
    }

    let mut tick_zero = false;
    song.tick = song.tick.wrapping_sub(1);
    if song.tick == 0 {
        song.tick = song.speed;
        tick_zero = true;
    }

    song.curReplayerTick = song.tick as u8; // for audio/video syncing (and recording)

    let read_new_note = tick_zero && song.pattDelTime2 == 0;
    if read_new_note {
        // set audio/video syncing variables
        song.curReplayerRow = song.row as u8;
        song.curReplayerPattNum = song.pattNum as u8;
        song.curReplayerSongPos = song.songPos as u8;

        let patt = pattern[song.pattNum as usize & 0xFF];
        let p: *const Note = if patt.is_null() {
            nilPatternLine.as_ptr()
        } else {
            patt.offset(song.row as isize * MAX_CHANNELS as isize)
        };

        for i in 0..num_channels {
            let ch = addr_of_mut!(channel[i]);
            getNewNote(ch, p.add(i));
            updateVolPanAutoVib(ch);
        }
    } else {
        for i in 0..num_channels {
            let ch = addr_of_mut!(channel[i]);
            handleEffects_TickNonZero(ch);
            updateVolPanAutoVib(ch);
        }
    }

    getNextPos();
}

/* ----------------------------------------------------------------------- */
/*                             SONG POSITION                               */
/* ----------------------------------------------------------------------- */

#[no_mangle]
pub unsafe extern "C" fn resetMusic() {
    with_audio_locked(|| {
        song.tick = 1;
        stopVoices();
    });

    setSongPos(0, 0, DONT_RESET_SONG_TICK);

    if !songPlaying {
        setScrollBarEnd(crate::widgets::scrollbars::SB_POS_ED, ((song.songLength as i32 - 1) + 5) as u32);
        setScrollBarPos(crate::widgets::scrollbars::SB_POS_ED, 0, DONT_TRIGGER_CALLBACK);
    }
}

#[no_mangle]
pub unsafe extern "C" fn setSongPos(songPos: i16, row: i16, resetTick: bool) {
    with_audio_locked(|| {
        if songPos > -1 {
            song.songPos = songPos;
            if song.songLength > 0 && song.songPos as i32 >= song.songLength as i32 {
                song.songPos = (song.songLength - 1) as i16;
            }

            song.pattNum = song.orders[(song.songPos & 0xFF) as usize] as i16;
            song.currNumRows = patternNumRows[song.pattNum as usize];

            checkMarkLimits(); // non-FT2 safety
        }

        if row > -1 {
            song.row = row;
            if song.row >= song.currNumRows {
                song.row = song.currNumRows - 1;
            }
        }

        // if not playing, update local position variables
        if !songPlaying {
            if row > -1 {
                editor.row = row as u8 as i16;
                ui.updatePatternEditor = true;
            }

            if songPos > -1 {
                editor.editPattern = song.pattNum as u8 as u16;
                editor.songPos = song.songPos;
                ui.updatePosSections = true;
            }
        }

        if resetTick {
            song.tick = 1;
        }
    });
}

/* ----------------------------------------------------------------------- */
/*                           SAMPLE CONVERSION                             */
/* ----------------------------------------------------------------------- */

/// Delta-decode sample data (stereo is mixed to mono, in the left half).
#[no_mangle]
pub unsafe extern "C" fn delta2Samp(p: *mut i8, length: i32, smpFlags: u8) {
    let sample_16bit = smpFlags & SAMPLE_16BIT != 0;
    let stereo = smpFlags & SAMPLE_STEREO != 0;

    if stereo {
        let length = (length >> 1).max(0) as usize;

        if sample_16bit {
            let l = std::slice::from_raw_parts_mut(p as *mut i16, length * 2);
            let (mut old_l, mut old_r) = (0i16, 0i16);
            for i in 0..length {
                old_l = l[i].wrapping_add(old_l);
                old_r = l[length + i].wrapping_add(old_r);
                l[length + i] = old_r;
                l[i] = ((old_l as i32 + old_r as i32) >> 1) as i16;
            }
        } else {
            let l = std::slice::from_raw_parts_mut(p, length * 2);
            let (mut old_l, mut old_r) = (0i8, 0i8);
            for i in 0..length {
                old_l = l[i].wrapping_add(old_l);
                old_r = l[length + i].wrapping_add(old_r);
                l[length + i] = old_r;
                l[i] = ((old_l as i32 + old_r as i32) >> 1) as i8;
            }
        }
    } else {
        // mono (normal sample)
        let length = length.max(0) as usize;
        if sample_16bit {
            let s = std::slice::from_raw_parts_mut(p as *mut i16, length);
            let mut old = 0i16;
            for x in s {
                old = x.wrapping_add(old);
                *x = old;
            }
        } else {
            let s = std::slice::from_raw_parts_mut(p, length);
            let mut old = 0i8;
            for x in s {
                old = x.wrapping_add(old);
                *x = old;
            }
        }
    }
}

/// Delta-encode sample data.
#[no_mangle]
pub unsafe extern "C" fn samp2Delta(p: *mut i8, length: i32, smpFlags: u8) {
    let length = length.max(0) as usize;
    if smpFlags & SAMPLE_16BIT != 0 {
        let s = std::slice::from_raw_parts_mut(p as *mut i16, length);
        let mut prev = 0i16;
        for x in s {
            let old = *x;
            *x = x.wrapping_sub(prev);
            prev = old;
        }
    } else {
        let s = std::slice::from_raw_parts_mut(p, length);
        let mut prev = 0i8;
        for x in s {
            let old = *x;
            *x = x.wrapping_sub(prev);
            prev = old;
        }
    }
}

/// Changes sample sign (unsigned <-> signed); stereo is mixed to mono.
#[no_mangle]
pub unsafe extern "C" fn conv8BitSample(p: *mut i8, length: i32, stereo: bool) {
    if stereo {
        let length = (length >> 1).max(0) as usize;
        let s = std::slice::from_raw_parts_mut(p, length * 2);
        for i in 0..length {
            let l = (s[i] as u8 ^ 0x80) as i8;
            let r = (s[length + i] as u8 ^ 0x80) as i8;
            s[i] = ((l as i32 + r as i32) >> 1) as i8;
        }
    } else {
        for x in std::slice::from_raw_parts_mut(p, length.max(0) as usize) {
            *x = (*x as u8 ^ 0x80) as i8;
        }
    }
}

/// Changes sample sign (unsigned <-> signed); stereo is mixed to mono.
#[no_mangle]
pub unsafe extern "C" fn conv16BitSample(p: *mut i8, length: i32, stereo: bool) {
    let p16 = p as *mut i16;
    if stereo {
        let length = (length >> 1).max(0) as usize;
        let s = std::slice::from_raw_parts_mut(p16, length * 2);
        for i in 0..length {
            let l = (s[i] as u16 ^ 0x8000) as i16;
            let r = (s[length + i] as u16 ^ 0x8000) as i16;
            s[i] = ((l as i32 + r as i32) >> 1) as i16;
        }
    } else {
        for x in std::slice::from_raw_parts_mut(p16, length.max(0) as usize) {
            *x = (*x as u16 ^ 0x8000) as i16;
        }
    }
}

/* ----------------------------------------------------------------------- */
/*                       INSTRUMENT/PATTERN MEMORY                         */
/* ----------------------------------------------------------------------- */
// Instruments and patterns are malloc'd: other C code allocates/frees them too.

#[no_mangle]
pub unsafe extern "C" fn allocateInstr(insNum: i16) -> bool {
    if !instr[insNum as usize].is_null() {
        return false; // already allocated
    }

    let p = malloc(std::mem::size_of::<Instr>()) as *mut Instr;
    if p.is_null() {
        return false;
    }

    std::ptr::write_bytes(p, 0, 1);
    for s in (*p).smp.iter_mut() {
        s.panning = 128;
        s.volume = 64;
    }

    setStdEnvelope(p, 0, 3);

    with_audio_locked(|| {
        instr[insNum as usize] = p;
    });

    true
}

unsafe fn free_instr_and_samples(ins_num: usize) {
    let ins = instr[ins_num];
    for s in (*ins).smp.iter_mut() {
        freeSmpData(s); // free sample data
    }
    free(ins as *mut c_void);
    instr[ins_num] = null_mut();
}

#[no_mangle]
pub unsafe extern "C" fn freeInstr(insNum: i32) {
    if instr[insNum as usize].is_null() {
        return; // not allocated
    }

    pauseAudio(); // channel instrument pointers are now cleared
    free_instr_and_samples(insNum as usize);
    resumeAudio();
}

#[no_mangle]
pub unsafe extern "C" fn freeAllInstr() {
    pauseAudio(); // channel instrument pointers are now cleared
    for i in 1..=MAX_INST {
        if !instr[i].is_null() {
            free_instr_and_samples(i);
        }
    }
    resumeAudio();
}

#[no_mangle]
pub unsafe extern "C" fn freeSample(insNum: i16, smpNum: i16) {
    let ins = instr[insNum as usize];
    if ins.is_null() {
        return; // instrument not allocated
    }

    pauseAudio(); // voice sample pointers are now cleared

    let s = addr_of_mut!((*ins).smp[smpNum as usize]);
    freeSmpData(s);

    std::ptr::write_bytes(s, 0, 1);
    (*s).panning = 128;
    (*s).volume = 64;

    resumeAudio();
}

#[no_mangle]
pub unsafe extern "C" fn freeAllPatterns() {
    pauseAudio();
    for p in pattern.iter_mut() {
        if !p.is_null() {
            free(*p as *mut c_void);
            *p = null_mut();
        }
    }
    resumeAudio();
}

#[no_mangle]
pub unsafe extern "C" fn setStdEnvelope(ins: *mut Instr, i: i16, type_: u8) {
    if ins.is_null() {
        return;
    }

    pauseMusic();
    copy_std_envelope(&mut *ins, i as usize, type_);
    resumeMusic();
}

/// Copies stored envelope preset `i` from the config (`type_`: 1 volume, 2 panning).
/// The C took the pan envelope's points from preset `i` but its length,
/// sustain, loop and flags from preset 0; this function is unused, and the
/// instrument editor's own copy uses `i` throughout, as here (see C_BUGS.md).
unsafe fn copy_std_envelope(ins: &mut Instr, i: usize, type_: u8) {
    let c = &crate::ft2_config::config;
    let Some(points) = { c.stdEnvPoints }.get(i).copied() else { return };
    if type_ & 1 != 0 {
        ins.volEnvPoints = points[0];
        ins.volEnvLength = { c.stdVolEnvLength }[i] as u8;
        ins.volEnvSustain = { c.stdVolEnvSustain }[i] as u8;
        ins.volEnvLoopStart = { c.stdVolEnvLoopStart }[i] as u8;
        ins.volEnvLoopEnd = { c.stdVolEnvLoopEnd }[i] as u8;
        ins.fadeout = { c.stdFadeout }[i];
        ins.autoVibRate = { c.stdVibRate }[i] as u8;
        ins.autoVibDepth = { c.stdVibDepth }[i] as u8;
        ins.autoVibSweep = { c.stdVibSweep }[i] as u8;
        ins.autoVibType = { c.stdVibType }[i] as u8;
        ins.volEnvFlags = { c.stdVolEnvFlags }[i] as u8;
    }
    if type_ & 2 != 0 {
        ins.panEnvPoints = points[1];
        ins.panEnvLength = { c.stdPanEnvLength }[i] as u8;
        ins.panEnvSustain = { c.stdPanEnvSustain }[i] as u8;
        ins.panEnvLoopStart = { c.stdPanEnvLoopStart }[i] as u8;
        ins.panEnvLoopEnd = { c.stdPanEnvLoopEnd }[i] as u8;
        ins.panEnvFlags = { c.stdPanEnvFlags }[i] as u8;
    }
}

#[no_mangle]
pub unsafe extern "C" fn setNoEnvelope(ins: *mut Instr) {
    if ins.is_null() {
        return;
    }

    pauseMusic();

    // envelope points etc. from stored preset 0
    {
        let c = &crate::ft2_config::config;
        let ins = &mut *ins;
        let points = { c.stdEnvPoints }[0];
        ins.volEnvPoints = points[0];
        ins.volEnvLength = { c.stdVolEnvLength }[0] as u8;
        ins.volEnvSustain = { c.stdVolEnvSustain }[0] as u8;
        ins.volEnvLoopStart = { c.stdVolEnvLoopStart }[0] as u8;
        ins.volEnvLoopEnd = { c.stdVolEnvLoopEnd }[0] as u8;
        ins.panEnvPoints = points[1];
        ins.panEnvLength = { c.stdPanEnvLength }[0] as u8;
        ins.panEnvSustain = { c.stdPanEnvSustain }[0] as u8;
        ins.panEnvLoopStart = { c.stdPanEnvLoopStart }[0] as u8;
        ins.panEnvLoopEnd = { c.stdPanEnvLoopEnd }[0] as u8;
    }
    (*ins).volEnvFlags = 0;
    (*ins).panEnvFlags = 0;

    (*ins).fadeout = 0;
    (*ins).autoVibRate = 0;
    (*ins).autoVibDepth = 0;
    (*ins).autoVibSweep = 0;
    (*ins).autoVibType = 0;

    resumeMusic();
}

#[no_mangle]
pub unsafe extern "C" fn patternEmpty(pattNum: u16) -> bool {
    let p = pattern[pattNum as usize];
    if p.is_null() {
        return true;
    }

    let len = (patternNumRows[pattNum as usize] as i32 * TRACK_WIDTH as i32).max(0) as usize;
    std::slice::from_raw_parts(p as *const u8, len).iter().all(|&b| b == 0)
}

#[no_mangle]
pub unsafe extern "C" fn updateChanNums() {
    let max_channels_shown = getMaxVisibleChannels() as i32;

    let channels_shown = song.numChannels.min(max_channels_shown);

    ui.numChannelsShown = channels_shown as u8;
    ui.pattChanScrollShown = song.numChannels > max_channels_shown;

    if ui.patternEditorShown && ui.channelOffset as i32 > song.numChannels - ui.numChannelsShown as i32 {
        setScrollBarPos(crate::widgets::scrollbars::SB_CHAN_SCROLL, (song.numChannels - ui.numChannelsShown as i32) as u32, TRIGGER_CALLBACK);
    }

    if ui.pattChanScrollShown {
        if ui.patternEditorShown {
            showScrollBar(crate::widgets::scrollbars::SB_CHAN_SCROLL);
            showPushButton(crate::ft2_pattern_ed::ids::PB_CHAN_SCROLL_LEFT);
            showPushButton(crate::ft2_pattern_ed::ids::PB_CHAN_SCROLL_RIGHT);
        }

        setScrollBarEnd(crate::widgets::scrollbars::SB_CHAN_SCROLL, song.numChannels as u32);
        setScrollBarPageLength(crate::widgets::scrollbars::SB_CHAN_SCROLL, ui.numChannelsShown as u32);
    } else {
        hideScrollBar(crate::widgets::scrollbars::SB_CHAN_SCROLL);
        hidePushButton(crate::ft2_pattern_ed::ids::PB_CHAN_SCROLL_LEFT);
        hidePushButton(crate::ft2_pattern_ed::ids::PB_CHAN_SCROLL_RIGHT);

        setScrollBarPos(crate::widgets::scrollbars::SB_CHAN_SCROLL, 0, DONT_TRIGGER_CALLBACK);

        ui.channelOffset = 0;
    }

    if cursor.ch as i32 >= ui.channelOffset as i32 + ui.numChannelsShown as i32 {
        cursor.ch = (ui.channelOffset as i32 + ui.numChannelsShown as i32 - 1) as u8;
    }
}

/* ----------------------------------------------------------------------- */
/*                              SETUP/TEARDOWN                             */
/* ----------------------------------------------------------------------- */

unsafe fn free_reserved_instr(i: usize) {
    if !instr[i].is_null() {
        free(instr[i] as *mut c_void);
        instr[i] = null_mut();
    }
}

#[no_mangle]
pub unsafe extern "C" fn closeReplayer() {
    freeAllInstr();
    freeAllPatterns();

    // free reserved instruments
    for i in [0, 130, 131] {
        free_reserved_instr(i);
    }

    freeWindowedSincTables();
}

#[no_mangle]
pub unsafe extern "C" fn calcMiscReplayerVars() {
    for (i, v) in logTab.iter_mut().enumerate() {
        *v = (16777216.0 * (i as f64 * (1.0 / 768.0)).exp2()).round() as u32;
    }
}

#[no_mangle]
pub unsafe extern "C" fn setupReplayer() -> bool {
    patternNumRows = [64; MAX_PATTERNS];

    playMode = PLAYMODE_IDLE;
    songPlaying = false;

    // unmute all channels (must be done before resetChannels() call)
    editor.channelMuted = [false; MAX_CHANNELS];

    resetChannels();

    song.songLength = 1;
    song.numChannels = 8;
    song.BPM = 125;
    editor.BPM = 125;
    song.speed = 6;
    song.initialSpeed = 6;
    editor.speed = 6;
    song.globalVolume = 64;
    editor.globalVolume = 64;
    audio.linearPeriodsFlag = true;
    note2PeriodLUT = linearPeriodLUT.as_ptr();

    calcPanningTable();

    setSongPos(0, 0, RESET_SONG_TICK); // important!

    let oom = || {
        showErrorMsg(c"Not enough memory!");
        false
    };

    if !allocateInstr(0) {
        return oom();
    }
    (*instr[0]).smp[0].volume = 0;

    if !allocateInstr(130) {
        return oom();
    }
    std::ptr::write_bytes(instr[130], 0, 1);

    // Instr. Ed. display instrument for unallocated/empty instruments
    if !allocateInstr(131) {
        return oom();
    }
    std::ptr::write_bytes(instr[131], 0, 1);
    for s in (*instr[131]).smp.iter_mut() {
        s.panning = 128;
    }

    editor.tmpPattern = 65535; // pattern editor update/redraw kludge
    true
}

/* ----------------------------------------------------------------------- */
/*                                PLAYBACK                                 */
/* ----------------------------------------------------------------------- */

#[no_mangle]
pub unsafe extern "C" fn startPlaying(mode: i8, row: i16) {
    lockMixerCallback();

    if mode == PLAYMODE_PATT || mode == PLAYMODE_RECPATT {
        setSongPos(-1, row, RESET_SONG_TICK);
    } else {
        setSongPos(editor.songPos, row, RESET_SONG_TICK);
    }

    playMode = mode;
    songPlaying = true;

    resetReplayerState();
    resetPlaybackTime();

    // non-FT2 fix: If song speed was 0, set it back to initial speed on play
    if song.speed == 0 {
        song.speed = song.initialSpeed;
    }

    // zero tick sample counter so that it will instantly initiate a tick
    audio.tickSampleCounterFrac = 0;
    audio.tickSampleCounter = 0;

    unlockMixerCallback();

    ui.updatePosSections = true;
    ui.updatePatternEditor = true;
}

#[no_mangle]
pub unsafe extern "C" fn stopPlaying() {
    let song_was_playing = songPlaying;
    playMode = PLAYMODE_IDLE;
    songPlaying = false;

    if config.killNotesOnStopPlay != 0 {
        // safely kills all voices
        lockMixerCallback();
        unlockMixerCallback();
    } else {
        for i in 0..MAX_CHANNELS as u8 {
            playTone(i, 0, NOTE_OFF, -1, 0, 0);
        }
    }

    // if song was playing, update local row (fixes certain glitches)
    if song_was_playing {
        editor.row = song.row;
    }

    crate::ft2_midi::midi.currMIDIVibDepth = 0;
    crate::ft2_midi::midi.currMIDIPitch = 0;

    editor.keyOnTab = [0; MAX_CHANNELS];

    // kludge to prevent UI from being out of sync with replayer vars on stop
    song.songPos = editor.songPos;
    song.row = editor.row;
    song.pattNum = editor.editPattern as i16;

    ui.updatePosSections = true;
    ui.updatePatternEditor = true;

    // certain non-FT2 fixes
    song.tick = 1;
    editor.tick = 1;
    song.globalVolume = 64;
    editor.globalVolume = 64;
    ui.drawGlobVolFlag = true;
}

/// From keyboard/smp. ed.
#[no_mangle]
pub unsafe extern "C" fn playTone(chNum: u8, insNum: u8, note: u8, vol: i8, midiVibDepth: u16, midiPitch: u16) {
    let ins = instr[insNum as usize];
    if ins.is_null() {
        return;
    }

    let ch = addr_of_mut!(channel[chNum as usize]);

    // FT2 bugfix: don't play note if certain requirements are not met
    if note != NOTE_OFF {
        if note == 0 || note > 96 {
            return;
        }

        let s = &(*ins).smp[((*ins).note2SampleLUT[(note - 1) as usize] & 0xF) as usize];

        let final_note = note as i16 + s.relativeNote as i16;
        if s.dataPtr.is_null() || s.length == 0 || final_note <= 0 || final_note >= 12 * 10 {
            return;
        }
    }

    lockAudio();

    if insNum != 0 && note != NOTE_OFF {
        (*ch).copyOfInstrAndNote = ((insNum as u16) << 8) | ((*ch).copyOfInstrAndNote & 0xFF);
        (*ch).instrNum = insNum;
    }

    (*ch).copyOfInstrAndNote = ((*ch).copyOfInstrAndNote & 0xFF00) | note as u16;
    (*ch).efx = 0;
    (*ch).efxData = 0;

    triggerNote(note, 0, 0, ch);

    if note != NOTE_OFF {
        resetVolumes(ch);
        triggerInstrument(ch);

        if vol != -1 {
            // if jamming note keys, vol -1 = use sample's volume
            (*ch).realVol = vol as u8;
            (*ch).outVol = vol as u8;
            (*ch).oldVol = vol as u8;
        }
    }

    (*ch).midiVibDepth = midiVibDepth;
    (*ch).midiPitch = midiPitch as i16;

    updateVolPanAutoVib(ch);

    unlockAudio();
}

/// Plays `length` samples from `offset` (whole sample if `range` is None)
/// on placeholder instrument 130. Shared by playSample/playRange.
unsafe fn play_sample_common(
    chNum: u8,
    insNum: u8,
    smpNum: u8,
    note: u8,
    midiVibDepth: u16,
    midiPitch: u16,
    range: Option<(i32, i32)>,
) {
    if instr[insNum as usize].is_null() {
        return;
    }

    // for sampling playback line in Smp. Ed.
    lastChInstr[chNum as usize].instrNum = 255;
    lastChInstr[chNum as usize].smpNum = 255;
    editor.curPlayInstr = 255;
    editor.curPlaySmp = 255;

    let ch = addr_of_mut!(channel[chNum as usize]);
    let s = addr_of_mut!((*instr[130]).smp[0]);

    *s = (*instr[insNum as usize]).smp[smpNum as usize];
    let vol = (*instr[insNum as usize]).smp[smpNum as usize].volume;

    lockAudio();

    if let Some((offset, length)) = range {
        (*s).length = offset + length;
        (*s).loopStart = 0;
        (*s).loopLength = 0;
        (*s).flags &= !(LOOP_FORWARD | LOOP_PINGPONG); // disable loop on sample #129 (placeholder)
    }

    (*ch).instrNum = 130;
    (*ch).copyOfInstrAndNote = (((*ch).instrNum as u16) << 8) | note as u16;
    (*ch).efx = 0;
    if range.is_some() {
        (*ch).efxData = 0; // (only playRange() did this)
    }

    triggerNote(note, 0, 0, ch);

    if let Some((offset, _)) = range {
        (*ch).smpStartPos = offset;
    }

    if note != NOTE_OFF {
        resetVolumes(ch);
        triggerInstrument(ch);

        (*ch).realVol = vol;
        (*ch).outVol = vol;
        (*ch).oldVol = vol;
    }

    (*ch).midiVibDepth = midiVibDepth;
    (*ch).midiPitch = midiPitch as i16;

    updateVolPanAutoVib(ch);

    unlockAudio();

    // wait for voice to trigger in mixer
    while vread!((*ch).status) & CS_TRIGGER_VOICE != 0 {
        std::hint::spin_loop();
    }

    // for sampling playback line in Smp. Ed.
    editor.curPlayInstr = editor.curInstr;
    editor.curPlaySmp = editor.curSmp;
}

/// Smp. ed.
#[no_mangle]
pub unsafe extern "C" fn playSample(chNum: u8, insNum: u8, smpNum: u8, note: u8, midiVibDepth: u16, midiPitch: u16) {
    play_sample_common(chNum, insNum, smpNum, note, midiVibDepth, midiPitch, None);
}

/// Smp. ed.
#[no_mangle]
pub unsafe extern "C" fn playRange(
    chNum: u8,
    insNum: u8,
    smpNum: u8,
    note: u8,
    midiVibDepth: u16,
    midiPitch: u16,
    smpOffset: i32,
    length: i32,
) {
    play_sample_common(chNum, insNum, smpNum, note, midiVibDepth, midiPitch, Some((smpOffset, length)));
}

#[no_mangle]
pub unsafe extern "C" fn stopVoices() {
    with_audio_locked(|| {
        for i in 0..MAX_CHANNELS {
            lastChInstr[i].smpNum = 255;
            lastChInstr[i].instrNum = 255;

            let ch = addr_of_mut!(channel[i]);
            (*ch).copyOfInstrAndNote = 0;
            (*ch).relativeNote = 0;
            (*ch).smpNum = 0;
            (*ch).smpPtr = null_mut();
            (*ch).instrNum = 0;
            (*ch).instrPtr = instr[0]; // important: set instrument pointer to instr 0 (placeholder instrument)
            (*ch).status = CS_UPDATE_VOL;
            (*ch).realVol = 0;
            (*ch).outVol = 0;
            (*ch).oldVol = 0;
            (*ch).fFinalVol = 0.0;
            (*ch).oldPan = 128;
            (*ch).outPan = 128;
            (*ch).finalPan = 128;
            (*ch).vibratoDepth = 0;
            (*ch).midiVibDepth = 0;
            (*ch).midiPitch = 0;
            (*ch).portamentoDirection = 0; // FT2 bugfix: fixes weird portamento behavior

            stopVoice(i as i32);
        }

        // for sampling playback line in Smp. Ed.
        editor.curPlayInstr = 255;
        editor.curPlaySmp = 255;

        stopAllScopes();
        resetAudioDither();

        // wait for scope thread to finish, making sure pointers aren't illegal
        while vread!(editor.scopeThreadBusy) {
            std::hint::spin_loop();
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn setNewSongPos(pos: i32) {
    resetReplayerState(); // FT2 bugfix
    setSongPos(pos as i16, 0, RESET_SONG_TICK);

    // FT2 fix: if song speed was 0, set it back to initial speed
    if song.speed == 0 {
        song.speed = song.initialSpeed;
    }
}

#[no_mangle]
pub unsafe extern "C" fn decSongPos() {
    if song.songPos == 0 {
        return;
    }

    with_audio_locked(|| {
        if song.songPos > 0 {
            setNewSongPos(song.songPos as i32 - 1);
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn incSongPos() {
    if song.songPos as i32 == song.songLength as i32 - 1 {
        return;
    }

    with_audio_locked(|| {
        if (song.songPos as i32) < song.songLength as i32 - 1 {
            setNewSongPos(song.songPos as i32 + 1);
        }
    });
}

unsafe fn update_after_instr_change() {
    updateTextBoxPointers();
    updateNewInstrument();

    if ui.advEditShown {
        updateAdvEdit();
    }
}

#[no_mangle]
pub unsafe extern "C" fn decCurIns() {
    if editor.curInstr <= 1 {
        return;
    }

    editor.curInstr -= 1;
    if (editor.curInstr > 0x40 && !editor.instrBankSwapped) || (editor.curInstr <= 0x40 && editor.instrBankSwapped) {
        pbSwapInstrBank();
    }

    editor.instrBankOffset = ((editor.curInstr - 1) / 8) * 8;
    update_after_instr_change();
}

#[no_mangle]
pub unsafe extern "C" fn incCurIns() {
    if editor.curInstr as usize >= MAX_INST {
        return;
    }

    editor.curInstr += 1;
    if (editor.curInstr > 0x40 && !editor.instrBankSwapped) || (editor.curInstr <= 0x40 && editor.instrBankSwapped) {
        pbSwapInstrBank();
    }

    editor.instrBankOffset = ((editor.curInstr - 1) / 8) * 8;
    if editor.instrBankOffset as usize > MAX_INST - 8 {
        editor.instrBankOffset = (MAX_INST - 8) as u8;
    }

    update_after_instr_change();
}

unsafe fn update_after_smp_change() {
    setScrollBarPos(crate::widgets::scrollbars::SB_SAMPLE_LIST, editor.sampleBankOffset as u32, TRIGGER_CALLBACK);
    updateTextBoxPointers();
    updateNewSample();
}

#[no_mangle]
pub unsafe extern "C" fn decCurSmp() {
    if editor.curSmp == 0 {
        return;
    }

    editor.curSmp -= 1;
    editor.sampleBankOffset = (editor.curSmp / 5) * 5;
    update_after_smp_change();
}

#[no_mangle]
pub unsafe extern "C" fn incCurSmp() {
    if editor.curSmp as usize >= MAX_SMP_PER_INST - 1 {
        return;
    }

    editor.curSmp += 1;

    editor.sampleBankOffset = (editor.curSmp / 5) * 5;
    if editor.sampleBankOffset as usize > MAX_SMP_PER_INST - 5 {
        editor.sampleBankOffset = (MAX_SMP_PER_INST - 5) as u8;
    }

    update_after_smp_change();
}

#[no_mangle]
pub unsafe extern "C" fn pbPlaySong() {
    startPlaying(PLAYMODE_SONG, 0);
}

#[no_mangle]
pub unsafe extern "C" fn pbPlayPtn() {
    startPlaying(PLAYMODE_PATT, 0);
}

#[no_mangle]
pub unsafe extern "C" fn pbRecSng() {
    startPlaying(PLAYMODE_RECSONG, 0);
}

#[no_mangle]
pub unsafe extern "C" fn pbRecPtn() {
    startPlaying(PLAYMODE_RECPATT, 0);
}

/// Main thread: consume the audio/video sync queues up to "now" and update
/// the scopes and the GUI's replayer position (BPM, speed, row, ...).
#[no_mangle]
pub unsafe extern "C" fn setSyncedReplayerVars() {
    let mut scope_update_status = [0u8; MAX_CHANNELS];

    pattSyncEntry = null_mut();
    chSyncEntry = null_mut();

    let frame_time64 = SDL_GetPerformanceCounter();

    // handle channel sync queue

    while vread!(chQueueClearing) {
        std::hint::spin_loop();
    }
    while chQueueReadSize() > 0 {
        if frame_time64 < getChQueueTimestamp() {
            break; // we have no more stuff to render for now
        }

        chSyncEntry = chQueuePeek();
        if chSyncEntry.is_null() {
            break;
        }

        for i in 0..song.numChannels.clamp(0, MAX_CHANNELS as i32) as usize {
            scope_update_status[i] |= (*chSyncEntry).channels[i].status;
        }

        if !chQueuePop() {
            break;
        }
    }

    // Extra validation because of possible issues when the buffer is full and
    // positions are being reset, which is not entirely thread safe.
    if !chSyncEntry.is_null() && (*chSyncEntry).timestamp == 0 {
        chSyncEntry = null_mut();
    }

    // handle pattern sync queue

    while vread!(pattQueueClearing) {
        std::hint::spin_loop();
    }
    while pattQueueReadSize() > 0 {
        if frame_time64 < getPattQueueTimestamp() {
            break; // we have no more stuff to render for now
        }

        pattSyncEntry = pattQueuePeek();
        if pattSyncEntry.is_null() {
            break;
        }

        if !pattQueuePop() {
            break;
        }
    }

    // (same extra validation)
    if !pattSyncEntry.is_null() && std::ptr::read_unaligned(addr_of!((*pattSyncEntry).timestamp)) == 0 {
        pattSyncEntry = null_mut();
    }

    // do actual updates

    if !chSyncEntry.is_null() {
        handleScopesFromChQueue(chSyncEntry, scope_update_status.as_mut_ptr());
        ui.drawReplayerPianoFlag = true;
    }

    if !songPlaying || pattSyncEntry.is_null() {
        return;
    }

    // we have a new tick
    let e = std::ptr::read_unaligned(pattSyncEntry);

    editor.tick = e.tick as u16;

    if editor.BPM != e.BPM as u16 {
        editor.BPM = e.BPM as u16;
        ui.drawBPMFlag = true;
    }

    if editor.speed != e.speed as u16 {
        editor.speed = e.speed as u16;
        ui.drawSpeedFlag = true;
    }

    if editor.globalVolume != e.globalVolume as i16 {
        editor.globalVolume = e.globalVolume as i16;
        ui.drawGlobVolFlag = true;
    }

    if editor.songPos != e.songPos as i16 {
        editor.songPos = e.songPos as i16;
        ui.drawPosEdFlag = true;
    }

    // somewhat of a kludge...
    if editor.tmpPattern != e.pattNum as u16 || editor.row != e.row as i16 {
        // set pattern number
        editor.editPattern = e.pattNum as u16;
        editor.tmpPattern = e.pattNum as u16;
        checkMarkLimits();
        ui.drawPattNumLenFlag = true;

        // set row
        editor.row = e.row as i16;
        ui.updatePatternEditor = true;
    }
}
