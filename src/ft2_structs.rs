//! Global editor/UI state (port of `ft2_structs.c`).
//!
//! `editor`, `ui` and `cursor` are read and written all over the C code, so
//! they are `#[no_mangle] static mut` with layouts identical to
//! `ft2_structs.h` (checked by `ft2_layout`, at startup and in tests).
//! If you change a field here or in the header, change both.
//!
//! Fields marked `volatile` in C are shared with other threads; Rust code
//! must access them with `read_volatile`/`write_volatile` (or atomics).
//!
//! The C build always defines HAS_MIDI, so `midiConfigFileLocationU` is
//! unconditional here.

#![allow(non_snake_case, non_upper_case_globals, dead_code)]

use std::ffi::c_void;

/// `MAX_CHANNELS` (ft2_replayer.h)
pub const MAX_CHANNELS: usize = 32;

/// `UNICHAR`: `wchar_t` (UTF-16) on Windows, UTF-8 `char` elsewhere.
#[cfg(windows)]
pub type Unichar = u16;
#[cfg(not(windows))]
pub type Unichar = std::ffi::c_char;

/// `editor_t` (ft2_structs.h)
#[repr(C)]
pub struct Editor {
    pub binaryPathU: *mut Unichar,
    pub tmpFilenameU: *mut Unichar,
    pub tmpInstrFilenameU: *mut Unichar,
    pub configFileLocationU: *mut Unichar,
    pub audioDevConfigFileLocationU: *mut Unichar,
    pub midiConfigFileLocationU: *mut Unichar,
    /* volatile */ pub mainLoopOngoing: bool,
    /* volatile */ pub busy: bool,
    /* volatile */ pub scopeThreadBusy: bool,
    /* volatile */ pub programRunning: bool,
    /* volatile */ pub wavIsRendering: bool,
    /* volatile */ pub wavReachedEndFlag: bool,
    /* volatile */ pub stopWavRender: bool,
    /* volatile */ pub updateCurSmp: bool,
    /* volatile */ pub updateCurInstr: bool,
    /* volatile */ pub diskOpReadDir: bool,
    /* volatile */ pub diskOpReadDone: bool,
    /* volatile */ pub updateWindowTitle: bool,
    /* volatile */ pub loadMusicEvent: u8,
    /* volatile */ pub wavRendererFileHandle: *mut c_void,
    pub autoPlayOnDrop: bool,
    pub trimThreadWasDone: bool,
    pub throwExit: bool,
    pub editTextFlag: bool,
    pub copyMaskEnable: bool,
    pub diskOpReadOnOpen: bool,
    pub samplingAudioFlag: bool,
    pub editSampleFlag: bool,
    pub instrBankSwapped: bool,
    pub channelMuted: [bool; MAX_CHANNELS],
    pub NI_Play: bool,
    pub curPlayInstr: u8,
    pub curPlaySmp: u8,
    pub curSmpChannel: u8,
    pub currPanEnvPoint: u8,
    pub currVolEnvPoint: u8,
    pub copyMask: [u8; 5],
    pub pasteMask: [u8; 5],
    pub transpMask: [u8; 5],
    pub smpEd_NoteNr: u8,
    pub instrBankOffset: u8,
    pub sampleBankOffset: u8,
    pub srcInstr: u8,
    pub curInstr: u8,
    pub srcSmp: u8,
    pub curSmp: u8,
    pub currHelpScreen: u8,
    pub currConfigScreen: u8,
    pub textCursorBlinkCounter: u8,
    pub keyOnTab: [u8; MAX_CHANNELS],
    pub editRowSkip: u8,
    pub curOctave: u8,
    pub sampleSaveMode: u8,
    pub moduleSaveMode: u8,
    pub ptnJumpPos: [u8; 4],
    pub globalVolume: i16,
    pub songPos: i16,
    pub row: i16,
    pub tmpPattern: u16,
    pub editPattern: u16,
    pub BPM: u16,
    pub speed: u16,
    pub tick: u16,
    pub ptnCursorY: u16,
    pub keyOffNr: i32,
    pub keyOffTime: [i32; MAX_CHANNELS],
    pub framesPassed: u32,
    pub wavRendererTime: u32,
}

/// `ui_t` (ft2_structs.h)
#[repr(C)]
pub struct Ui {
    /* volatile */ pub setMouseBusy: bool,
    /* volatile */ pub setMouseIdle: bool,
    pub sysReqEnterPressed: bool,
    pub extendedPatternEditor: bool,
    pub sysReqShown: bool,
    pub instrSwitcherShown: bool,
    pub aboutScreenShown: bool,
    pub helpScreenShown: bool,
    pub configScreenShown: bool,
    pub scopesShown: bool,
    pub diskOpShown: bool,
    pub nibblesShown: bool,
    pub transposeShown: bool,
    pub instEditorExtShown: bool,
    pub sampleEditorExtShown: bool,
    pub advEditShown: bool,
    pub wavRendererShown: bool,
    pub trimScreenShown: bool,
    pub drawBPMFlag: bool,
    pub drawSpeedFlag: bool,
    pub drawGlobVolFlag: bool,
    pub drawPosEdFlag: bool,
    pub drawPattNumLenFlag: bool,
    pub updatePosSections: bool,
    pub updatePosEdScrollBar: bool,
    pub oldTopLeftScreen: u8,
    pub patternEditorShown: bool,
    pub instEditorShown: bool,
    pub sampleEditorShown: bool,
    pub sampleEditorEffectsShown: bool,
    pub pattChanScrollShown: bool,
    pub leftLoopPinMoving: bool,
    pub rightLoopPinMoving: bool,
    pub drawReplayerPianoFlag: bool,
    pub drawPianoFlag: bool,
    pub updatePatternEditor: bool,
    pub channelOffset: u8,
    pub numChannelsShown: u8,
    pub maxVisibleChannels: u8,
    pub patternChannelWidth: u16,
    pub sampleDataOrLoopDrag: i32,
    pub _aboutScreenShown: bool,
    pub _helpScreenShown: bool,
    pub _configScreenShown: bool,
    pub _diskOpShown: bool,
    pub _nibblesShown: bool,
    pub _transposeShown: bool,
    pub _instEditorShown: bool,
    pub _instEditorExtShown: bool,
    pub _sampleEditorExtShown: bool,
    pub _sampleEditorEffectsShown: bool,
    pub _patternEditorShown: bool,
    pub _sampleEditorShown: bool,
    pub _advEditShown: bool,
    pub _wavRendererShown: bool,
    pub _trimScreenShown: bool,
}

/// `cursor_t` (ft2_structs.h)
#[repr(C)]
pub struct Cursor {
    pub ch: u8,
    pub object: i8,
}

// Zero-initialized, like the C globals they replace.
#[no_mangle]
pub static mut editor: Editor = unsafe { std::mem::zeroed() };
#[no_mangle]
pub static mut ui: Ui = unsafe { std::mem::zeroed() };
#[no_mangle]
pub static mut cursor: Cursor = unsafe { std::mem::zeroed() };
