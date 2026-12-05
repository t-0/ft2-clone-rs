//! Configuration (port of `ft2_config.c`): the `config` struct (the exact
//! FT2.CFG layout), loading/saving FT2.CFG, finding its location, and the
//! Config screen (audio, layout, miscellaneous, MIDI input) with its
//! widget callbacks.

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};

use crate::ft2_pattern_ed::{changeBadgeType, changeLogoType, exitPatternEditorExtended};
use crate::ft2_audio::{
    audio, audioSetInterpolationType, audioSetVolRamp, lockMixerCallback, setAudioAmp, setNewAudioSettings,
    unlockMixerCallback,
};
use crate::ft2_audioselector::{
    drawAudioInputList, drawAudioOutputList, getAudioInputDeviceFromConfig, getAudioOutputDeviceFromConfig, saveAudioDevicesToConfig,
    setToDefaultAudioInputDevice, setToDefaultAudioOutputDevice,
};
use crate::ft2_bmp::bmp;
use crate::ft2_pattern_draw::updatePattFontPtrs;
use crate::ft2_midi::{drawMidiInputList, midi, rescanMidiInputDevices, saveMidiInputDeviceToConfig, setMidiInputDeviceFromConfig};
use crate::ft2_draw::*;
use crate::ft2_mouse::{createMouseCursors, resetMouseBusyAnimation, setMouseShape, USE_OS_MOUSE_POINTER};
use crate::ft2_replayer::{calcReplayerVars, setLinearPeriods};
use crate::ft2_structs::{cursor, editor, ui, Unichar};
use crate::ft2_tables::{defConfigData, palTable, Pal16};
use crate::ft2_video::{
    enterFullscreen, leaveFullscreen, recreateTexture, setWindowSizeFromConfig, video, FORCE_VSYNC_OFF,
    HARDWARE_MOUSE, PIXEL_FILTER, STRETCH_IMAGE, WINSIZE_1X, WINSIZE_2X, WINSIZE_3X, WINSIZE_4X, WINSIZE_AUTO,
};
use crate::widgets::checkboxes::{checkBoxes, drawCheckBox, hideCheckBox, showCheckBox};
use crate::widgets::gui::{hideTopScreen, showBottomScreen, showTopScreen, FRAMEWORK_TYPE2, DONT_RESTORE_SCREENS};
use crate::widgets::pushbuttons::{hidePushButton, showPushButton};
use crate::widgets::radiobuttons::{
    checkRadioButton, hideRadioButtonGroup, radioButtons, showRadioButtonGroup, uncheckRadioButtonGroup,
    RADIOBUTTON_CHECKED,
};
use crate::widgets::scrollbars::{hideScrollBar, scrollBarScrollLeft, scrollBarScrollRight, setScrollBarPos, showScrollBar};
use crate::widgets::sysreqs::okBox;
use crate::widgets::textboxes::{drawTextBox, hideTextBox, showTextBox};
use crate::widgets::sysreqs::showErrorMsg;

pub use ids::*;

/// Size of FT2.CFG in bytes (`CONFIG_FILE_SIZE` in `ft2_config.h`).
pub const CONFIG_FILE_SIZE: usize = 1736;
pub const CFG_ID_STR: &[u8; 35] = b"FastTracker 2.0 configuration file\x1A";

// config screens
pub const CONFIG_SCREEN_AUDIO: u8 = 0;
pub const CONFIG_SCREEN_LAYOUT: u8 = 1;
pub const CONFIG_SCREEN_MISCELLANEOUS: u8 = 2;
pub const CONFIG_SCREEN_MIDI_INPUT: u8 = 3;

pub const CONFIG_SHOW_ERRORS: bool = true;

pub const MAX_CHANS_SHOWN_4: i16 = 0;
pub const MAX_CHANS_SHOWN_6: i16 = 1;
pub const MAX_CHANS_SHOWN_8: i16 = 2;
pub const MAX_CHANS_SHOWN_12: i16 = 3;

pub const PATT_FONT_CAPITALS: i16 = 0;
pub const PATT_FONT_LOWERCASE: i16 = 1;
pub const PATT_FONT_FUTURE: i16 = 2;
pub const PATT_FONT_BOLD: i16 = 3;

pub const FILESORT_EXT: i16 = 0;
pub const FILESORT_NAME: i16 = 1;

pub const DONT_SHOW_IMPORT_WARNING_FLAG: u8 = 64;
pub const DONT_SHOW_NOT_YET_APPLIED_WARNING_FLAG: u8 = 32;

// config.specialFlags
pub const NO_VOLRAMP_FLAG: u8 = 1;
pub const BITDEPTH_16: u8 = 2;
pub const BITDEPTH_32: u8 = 4;
pub const BUFFSIZE_512: u8 = 8;
pub const BUFFSIZE_1024: u8 = 16;
pub const BUFFSIZE_2048: u8 = 32;
pub const LINED_SCOPES: u8 = 128;

// config.specialFlags2 (HARDWARE_MOUSE, STRETCH_IMAGE: ft2_video.rs; USE_OS_MOUSE_POINTER: ft2_mouse.rs)
pub const PRECISE_BPM: u8 = 16;

// config.windowFlags (the rest: ft2_video.rs)
pub const START_IN_FULLSCR: u8 = 128;

/// GUI element IDs and other C constants used here (checked in ft2_layout.rs)
#[allow(dead_code)]
pub mod ids {
    pub const AUDIO_SELECTORS_BOX_WIDTH: i32 = 247;
    pub const CB_CONF_ACCIDENTAL: u16 = 40;
    pub const CB_CONF_AUTOSAVE: u16 = 35;
    pub const CB_CONF_CHANGE_PATTLEN_INS_DEL: u16 = 57;
    pub const CB_CONF_CHANNUMS: u16 = 44;
    pub const CB_CONF_ENABLE_CUSTOM_POINTER: u16 = 46;
    pub const CB_CONF_FILE_OVERWRITE_WARN: u16 = 51;
    pub const CB_CONF_FORCE_VSYNC_OFF: u16 = 64;
    pub const CB_CONF_FRAMEWORK: u16 = 42;
    pub const CB_CONF_HEXCOUNT: u16 = 39;
    pub const CB_CONF_KILL_NOTES_AT_STOP: u16 = 50;
    pub const CB_CONF_LINECOLORS: u16 = 43;
    pub const CB_CONF_MIDI_ENABLE: u16 = 59;
    pub const CB_CONF_MIDI_REC_AFTERTOUCH: u16 = 63;
    pub const CB_CONF_MIDI_REC_ALL: u16 = 60;
    pub const CB_CONF_MIDI_REC_TRANS: u16 = 61;
    pub const CB_CONF_MIDI_REC_VELOC: u16 = 62;
    pub const CB_CONF_MORE_PRECISE_BPM: u16 = 36;
    pub const CB_CONF_MULTICHAN_EDIT: u16 = 54;
    pub const CB_CONF_MULTICHAN_JAZZ: u16 = 53;
    pub const CB_CONF_MULTICHAN_REC: u16 = 52;
    pub const CB_CONF_ORIG_FT2_PATT_LAYOUT: u16 = 58;
    pub const CB_CONF_PATT_CUT_TO_BUF: u16 = 49;
    pub const CB_CONF_PATTSTRETCH: u16 = 38;
    pub const CB_CONF_PIXEL_FILTER: u16 = 67;
    pub const CB_CONF_QUANTIZATION: u16 = 56;
    pub const CB_CONF_REC_KEYOFF: u16 = 55;
    pub const CB_CONF_SAMP_CUT_TO_BUF: u16 = 48;
    pub const CB_CONF_SHOW_VOLCOL: u16 = 45;
    pub const CB_CONF_SHOWZEROES: u16 = 41;
    pub const CB_CONF_SOFTWARE_MOUSE: u16 = 47;
    pub const CB_CONF_START_IN_FULLSCREEN: u16 = 65;
    pub const CB_CONF_STRETCH_IMAGE: u16 = 66;
    pub const CB_CONF_VOL_RAMP: u16 = 37;
    pub const CURSOR_EFX0: i8 = 5;
    pub const CURSOR_VOL1: i8 = 3;
    pub const CURSOR_VOL2: i8 = 4;
    pub const DEFAULT_AUDIO_FREQ: u32 = 48000;
    pub const FT2_REF_AUDIO_RATE: i32 = 44000;
    pub const INPUT_FREQ_44KHZ: u8 = 2;
    pub const INPUT_FREQ_48KHZ: u8 = 4;
    pub const INPUT_FREQ_96KHZ: u8 = 8;
    pub const INTERPOLATION_CUBIC: u8 = 4;
    pub const INTERPOLATION_DISABLED: u8 = 0;
    pub const INTERPOLATION_LINEAR: u8 = 2;
    pub const INTERPOLATION_QUADRATIC: u8 = 5;
    pub const INTERPOLATION_SINC16: u8 = 3;
    pub const INTERPOLATION_SINC8: u8 = 1;
    pub const MAX_AUDIO_FREQ: u32 = 96000;
    pub const NUM_INTERPOLATORS: u8 = 6;
    pub const PB_CONFIG_AMP_DOWN: u16 = 240;
    pub const PB_CONFIG_AMP_UP: u16 = 241;
    pub const PB_CONFIG_AUDIO_INPUT_DOWN: u16 = 238;
    pub const PB_CONFIG_AUDIO_INPUT_UP: u16 = 239;
    pub const PB_CONFIG_AUDIO_OUTPUT_DOWN: u16 = 236;
    pub const PB_CONFIG_AUDIO_OUTPUT_UP: u16 = 237;
    pub const PB_CONFIG_AUDIO_RESCAN: u16 = 235;
    pub const PB_CONFIG_EXIT: u16 = 234;
    pub const PB_CONFIG_LOAD: u16 = 232;
    pub const PB_CONFIG_MASTVOL_DOWN: u16 = 242;
    pub const PB_CONFIG_MASTVOL_UP: u16 = 243;
    pub const PB_CONFIG_MIDI_INPUT_DOWN: u16 = 260;
    pub const PB_CONFIG_MIDI_INPUT_UP: u16 = 261;
    pub const PB_CONFIG_MIDICHN_DOWN: u16 = 255;
    pub const PB_CONFIG_MIDICHN_UP: u16 = 254;
    pub const PB_CONFIG_MIDISENS_DOWN: u16 = 258;
    pub const PB_CONFIG_MIDISENS_UP: u16 = 259;
    pub const PB_CONFIG_MIDITRANS_DOWN: u16 = 257;
    pub const PB_CONFIG_MIDITRANS_UP: u16 = 256;
    pub const PB_CONFIG_PAL_B_DOWN: u16 = 248;
    pub const PB_CONFIG_PAL_B_UP: u16 = 249;
    pub const PB_CONFIG_PAL_CONT_DOWN: u16 = 250;
    pub const PB_CONFIG_PAL_CONT_UP: u16 = 251;
    pub const PB_CONFIG_PAL_G_DOWN: u16 = 246;
    pub const PB_CONFIG_PAL_G_UP: u16 = 247;
    pub const PB_CONFIG_PAL_R_DOWN: u16 = 244;
    pub const PB_CONFIG_PAL_R_UP: u16 = 245;
    pub const PB_CONFIG_QUANTIZE_DOWN: u16 = 253;
    pub const PB_CONFIG_QUANTIZE_UP: u16 = 252;
    pub const PB_CONFIG_RESET: u16 = 231;
    pub const PB_CONFIG_SAVE: u16 = 233;
    pub const RB_CONFIG_AUDIO: u16 = 21;
    pub const RB_CONFIG_AUDIO_16BIT: u16 = 28;
    pub const RB_CONFIG_AUDIO_24BIT: u16 = 29;
    pub const RB_CONFIG_AUDIO_44KHZ: u16 = 36;
    pub const RB_CONFIG_AUDIO_48KHZ: u16 = 37;
    pub const RB_CONFIG_AUDIO_96KHZ: u16 = 38;
    pub const RB_CONFIG_AUDIO_INPUT_44KHZ: u16 = 39;
    pub const RB_CONFIG_AUDIO_INPUT_48KHZ: u16 = 40;
    pub const RB_CONFIG_AUDIO_INPUT_96KHZ: u16 = 41;
    pub const RB_CONFIG_AUDIO_INTRP_CUBIC: u16 = 33;
    pub const RB_CONFIG_AUDIO_INTRP_DISABLED: u16 = 30;
    pub const RB_CONFIG_AUDIO_INTRP_LINEAR: u16 = 31;
    pub const RB_CONFIG_AUDIO_INTRP_QUADRATIC: u16 = 32;
    pub const RB_CONFIG_AUDIO_INTRP_SINC16: u16 = 35;
    pub const RB_CONFIG_AUDIO_INTRP_SINC8: u16 = 34;
    pub const RB_CONFIG_BIGGER_LATENCY: u16 = 27;
    pub const RB_CONFIG_FILESORT_EXT: u16 = 78;
    pub const RB_CONFIG_FILESORT_NAME: u16 = 79;
    pub const RB_CONFIG_FONT_BOLD: u16 = 59;
    pub const RB_CONFIG_FONT_CAPITALS: u16 = 56;
    pub const RB_CONFIG_FONT_FUTURE: u16 = 58;
    pub const RB_CONFIG_FONT_LOWERCASE: u16 = 57;
    pub const RB_CONFIG_FREQ_SLIDES_AMIGA: u16 = 42;
    pub const RB_CONFIG_FREQ_SLIDES_LINEAR: u16 = 43;
    pub const RB_CONFIG_LAYOUT: u16 = 22;
    pub const RB_CONFIG_MAXCHAN_12: u16 = 55;
    pub const RB_CONFIG_MAXCHAN_4: u16 = 52;
    pub const RB_CONFIG_MAXCHAN_6: u16 = 53;
    pub const RB_CONFIG_MAXCHAN_8: u16 = 54;
    pub const RB_CONFIG_MEDIUM_LATENCY: u16 = 26;
    pub const RB_CONFIG_MIDI_INPUT: u16 = 24;
    pub const RB_CONFIG_MISCELLANEOUS: u16 = 23;
    pub const RB_CONFIG_MOUSE_AWFUL: u16 = 46;
    pub const RB_CONFIG_MOUSE_BUSY_CLOCK: u16 = 49;
    pub const RB_CONFIG_MOUSE_BUSY_GLASS: u16 = 48;
    pub const RB_CONFIG_MOUSE_NICE: u16 = 44;
    pub const RB_CONFIG_MOUSE_UGLY: u16 = 45;
    pub const RB_CONFIG_MOUSE_USABLE: u16 = 47;
    pub const RB_CONFIG_PAL_ARCTIC: u16 = 66;
    pub const RB_CONFIG_PAL_AURORA_BOREALIS: u16 = 68;
    pub const RB_CONFIG_PAL_BLUES: u16 = 70;
    pub const RB_CONFIG_PAL_DARK_MODE: u16 = 71;
    pub const RB_CONFIG_PAL_GOLD: u16 = 72;
    pub const RB_CONFIG_PAL_HEAVY_METAL: u16 = 74;
    pub const RB_CONFIG_PAL_JUNGLE: u16 = 76;
    pub const RB_CONFIG_PAL_LITHE_DARK: u16 = 67;
    pub const RB_CONFIG_PAL_PATTERNTEXT: u16 = 60;
    pub const RB_CONFIG_PAL_ROSE: u16 = 69;
    pub const RB_CONFIG_PAL_USER_DEFINED: u16 = 77;
    pub const RB_CONFIG_PAL_VIOLENT: u16 = 73;
    pub const RB_CONFIG_PAL_WHY_COLORS: u16 = 75;
    pub const RB_CONFIG_SCOPE_LINED: u16 = 51;
    pub const RB_CONFIG_SCOPE_NORMAL: u16 = 50;
    pub const RB_CONFIG_SMALLER_LATENCY: u16 = 25;
    pub const RB_CONFIG_WIN_SIZE_1X: u16 = 81;
    pub const RB_CONFIG_WIN_SIZE_2X: u16 = 83;
    pub const RB_CONFIG_WIN_SIZE_3X: u16 = 82;
    pub const RB_CONFIG_WIN_SIZE_4X: u16 = 84;
    pub const RB_CONFIG_WIN_SIZE_AUTO: u16 = 80;
    pub const RB_GROUP_CONFIG_AUDIO_BIT_DEPTH: u16 = 110;
    pub const RB_GROUP_CONFIG_AUDIO_FREQ: u16 = 112;
    pub const RB_GROUP_CONFIG_AUDIO_INPUT_FREQ: u16 = 113;
    pub const RB_GROUP_CONFIG_AUDIO_INTERPOLATION: u16 = 111;
    pub const RB_GROUP_CONFIG_FILESORT: u16 = 122;
    pub const RB_GROUP_CONFIG_FONT: u16 = 119;
    pub const RB_GROUP_CONFIG_FREQ_SLIDES: u16 = 114;
    pub const RB_GROUP_CONFIG_MOUSE: u16 = 115;
    pub const RB_GROUP_CONFIG_MOUSE_BUSY: u16 = 116;
    pub const RB_GROUP_CONFIG_PAL_ENTRIES: u16 = 120;
    pub const RB_GROUP_CONFIG_PAL_PRESET: u16 = 121;
    pub const RB_GROUP_CONFIG_PATTERN_CHANS: u16 = 118;
    pub const RB_GROUP_CONFIG_SCOPE: u16 = 117;
    pub const RB_GROUP_CONFIG_SELECT: u16 = 108;
    pub const RB_GROUP_CONFIG_SOUND_BUFF_SIZE: u16 = 109;
    pub const RB_GROUP_CONFIG_WIN_SIZE: u16 = 123;
    pub const REDRAW_SCREEN: bool = true;
    pub const RESTORE_SCREENS: bool = true;
    pub const SB_AMP_SCROLL: u16 = 20;
    pub const SB_AUDIO_INPUT_SCROLL: u16 = 19;
    pub const SB_AUDIO_OUTPUT_SCROLL: u16 = 18;
    pub const SB_MASTERVOL_SCROLL: u16 = 21;
    pub const SB_MIDI_INPUT_SCROLL: u16 = 27;
    pub const SB_MIDI_SENS: u16 = 26;
    pub const SB_PAL_B: u16 = 24;
    pub const SB_PAL_CONTRAST: u16 = 25;
    pub const SB_PAL_G: u16 = 23;
    pub const SB_PAL_R: u16 = 22;
    pub const TB_CONF_DEF_INSTRS_DIR: u16 = 17;
    pub const TB_CONF_DEF_MODS_DIR: u16 = 16;
    pub const TB_CONF_DEF_PATTS_DIR: u16 = 19;
    pub const TB_CONF_DEF_SAMPS_DIR: u16 = 18;
    pub const TB_CONF_DEF_TRACKS_DIR: u16 = 20;
    pub const UPDATE_RENDERER: bool = true;
}

/// `highScoreType` (ft2_config.h)
#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct HighScore {
    pub nameLen: u8,
    pub name: [c_char; 22],
    pub score: i32,
    pub level: u8,
}

/// `config_t` (ft2_config.h)
#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct Config {
    pub cfgID: [c_char; 35],
    pub version: u16,
    pub audioFreq: u32,
    pub utEnhet: i16,
    pub masterVol: i16,
    pub inputVol: i16,
    pub inputDev: i16,
    pub interpolation: u8,
    pub internMode: u8,
    pub stereoMode: u8,
    pub specialFlags2: u8,
    pub dontShowAgainFlags: u8,
    pub inEnhet: i16,
    pub sbPort: i16,
    pub sbDMA: i16,
    pub sbHiDMA: i16,
    pub sbInt: i16,
    pub sbOutFilter: i16,
    pub true16Bit: u8,
    pub ptnStretch: u8,
    pub ptnHex: u8,
    pub ptnInstrZero: u8,
    pub ptnFrmWrk: u8,
    pub ptnLineLight: u8,
    pub ptnShowVolColumn: u8,
    pub ptnChnNumbers: u8,
    pub ptnLineLightStep: i16,
    pub ptnFont: i16,
    pub ptnAcc: i16,
    pub userPal: [Pal16; 16],
    pub comMacro: [u16; 10],
    pub volMacro: [u16; 10],
    pub multiRec: u8,
    pub multiKeyJazz: u8,
    pub multiEdit: u8,
    pub multiRecChn: [u8; 32],
    pub recRelease: u8,
    pub recQuant: u8,
    pub recQuantRes: i16,
    pub recTrueInsert: u8,
    pub recMIDIChn: i16,
    pub recMIDIAllChn: u8,
    pub recMIDITransp: u8,
    pub recMIDITranspVal: i16,
    pub recMIDIVelocity: u8,
    pub recMIDIAftert: u8,
    pub recMIDIVolSens: i16,
    pub ptnAlternativeLayout: u8,
    pub smpCutToBuffer: u8,
    pub ptnCutToBuffer: u8,
    pub killNotesOnStopPlay: u8,
    pub specialFlags: u8,
    pub windowFlags: u8,
    pub modulesPathLen: u8,
    pub modulesPath: [c_char; 79+1],
    pub instrPathLen: u8,
    pub instrPath: [c_char; 79+1],
    pub samplesPathLen: u8,
    pub samplesPath: [c_char; 79+1],
    pub patternsPathLen: u8,
    pub patternsPath: [c_char; 79+1],
    pub tracksPathLen: u8,
    pub tracksPath: [c_char; 79+1],
    pub id_FastLogo: u8,
    pub id_TritonProd: u8,
    pub cfg_StdPalNum: i16,
    pub cfg_AutoSave: u8,
    pub smpEd_SampleNote: i16,
    pub NI_HighScore: [HighScore; 10],
    pub NI_NumPlayers: i16,
    pub NI_Speed: i16,
    pub NI_Surround: u8,
    pub NI_Grid: u8,
    pub NI_Wrap: u8,
    pub NI_HighScoreChecksum: i32,
    pub mouseType: i16,
    pub mouseAnimType: i16,
    pub mouseSpeed: i16,
    pub keyLayout: i16,
    pub boostLevel: i16,
    pub stdEnvPoints: [[[[i16; 2]; 12]; 2]; 6],
    pub stdVolEnvLength: [u16; 6],
    pub stdVolEnvSustain: [u16; 6],
    pub stdVolEnvLoopStart: [u16; 6],
    pub stdVolEnvLoopEnd: [u16; 6],
    pub stdPanEnvLength: [u16; 6],
    pub stdPanEnvSustain: [u16; 6],
    pub stdPanEnvLoopStart: [u16; 6],
    pub stdPanEnvLoopEnd: [u16; 6],
    pub stdFadeout: [u16; 6],
    pub stdVibRate: [u16; 6],
    pub stdVibDepth: [u16; 6],
    pub stdVibSweep: [u16; 6],
    pub stdVibType: [u16; 6],
    pub stdVolEnvFlags: [u16; 6],
    pub stdPanEnvFlags: [u16; 6],
    pub antStars: i16,
    pub ptnMaxChannels: i16,
    pub sampleRates: [u16; 16],
    pub cfg_OverwriteWarning: u8,
    pub cfg_SortPriority: i16,
    pub cfg_DPMIMemLimit: i16,
    pub cfg_DPMIMemLimitEnabled: u8,
    pub audioInputFreq: u8,
}

#[no_mangle]
pub static mut config: Config = unsafe { std::mem::zeroed() };

pub(crate) static mut configBuffer: [u8; CONFIG_FILE_SIZE] = [0; CONFIG_FILE_SIZE];

extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(p: *mut c_void);
    fn SDL_ShowCursor(toggle: c_int) -> c_int;

    // not ported yet
    fn setPalette(p: *const Pal16, redrawScreen: bool);
    fn showPaletteEditor();
    fn updateChanNums();
    fn updateWavRendererSettings();
    static cfg_ColorNum: u8;
}

/// The config as the bytes of FT2.CFG.
unsafe fn config_bytes() -> &'static mut [u8; CONFIG_FILE_SIZE] {
    &mut *(addr_of_mut!(config) as *mut [u8; CONFIG_FILE_SIZE])
}

/// FT2.CFG is "encrypted" by XORing each byte with its position * 7.
fn xorConfigBuffer(buf: &mut [u8; CONFIG_FILE_SIZE]) {
    for (i, b) in buf.iter_mut().enumerate() {
        *b ^= (i as u8).wrapping_mul(7);
    }
}

/// Checksum of the Nibbles high score data.
fn calcChecksum(p: &[u8]) -> i32 {
    let mut data: u16 = 0;
    let mut checksum: u32 = 0;
    for (k, &b) in p.iter().enumerate() {
        let i = (p.len() - k) as u16;
        data = ((data | b as u16).wrapping_add(i)) ^ i;
        checksum = checksum.wrapping_add(data as u32);
        data <<= 8;
    }
    checksum as i32
}

/// `CLAMP()` for i16
fn clamp16(x: i16, lo: i16, hi: i16) -> i16 {
    if x > hi {
        hi
    } else if x < lo {
        lo
    } else {
        x
    }
}

/// The high score table as bytes.
unsafe fn high_score_bytes() -> &'static mut [u8] {
    let p = addr_of_mut!(config.NI_HighScore) as *mut u8;
    std::slice::from_raw_parts_mut(p, std::mem::size_of::<[HighScore; 10]>())
}

/// Clears a Pascal-string path's bytes after its length (FT2 can save garbage there).
fn clear_after(path: &mut [c_char; 80], len: u8) {
    if (len as usize) < 80 {
        path[len as usize..].fill(0);
    }
}

pub(crate) unsafe fn loadConfigFromBuffer(defaults: bool) {
    lockMixerCallback();

    *config_bytes() = configBuffer;

    if defaults {
        config.audioFreq = DEFAULT_AUDIO_FREQ;
    }
    if config.audioFreq > MAX_AUDIO_FREQ {
        config.audioFreq = MAX_AUDIO_FREQ;
    }

    // a wrong Nibbles high score checksum loads the default high scores
    let newChecksum = calcChecksum(high_score_bytes());
    if newChecksum != config.NI_HighScoreChecksum {
        let hs = high_score_bytes();
        let n = hs.len();
        hs.copy_from_slice(&defConfigData[636..636 + n]);
    }

    // sanitize the high score names
    for i in 0..10 {
        config.NI_HighScore[i].name[21] = 0;
        if config.NI_HighScore[i].nameLen > 21 {
            config.NI_HighScore[i].nameLen = 21;
        }
    }

    // clamp the user palette (the C only clamped entry 0, 16 times; see C_BUGS.md)
    for i in 0..16 {
        let p = &mut config.userPal[i];
        p.r = p.r.min(63);
        p.g = p.g.min(63);
        p.b = p.b.min(63);
    }
    palTable[11] = config.userPal;

    // sanitize the default paths
    config.modulesPath[79] = 0;
    config.instrPath[79] = 0;
    config.samplesPath[79] = 0;
    config.patternsPath[79] = 0;
    config.tracksPath[79] = 0;
    clear_after(&mut config.modulesPath, config.modulesPathLen);
    clear_after(&mut config.instrPath, config.instrPathLen);
    clear_after(&mut config.samplesPath, config.samplesPathLen);
    clear_after(&mut config.patternsPath, config.patternsPathLen);
    clear_after(&mut config.tracksPath, config.tracksPathLen);

    config.boostLevel = clamp16(config.boostLevel, 1, 32);
    config.masterVol = clamp16(config.masterVol, 0, 256);
    config.ptnMaxChannels = clamp16(config.ptnMaxChannels, 0, 3);
    config.ptnFont = clamp16(config.ptnFont, 0, 3);
    config.mouseType = clamp16(config.mouseType, 0, 3);
    config.cfg_StdPalNum = clamp16(config.cfg_StdPalNum, 0, 11);
    config.cfg_SortPriority = clamp16(config.cfg_SortPriority, 0, 1);
    config.NI_NumPlayers = clamp16(config.NI_NumPlayers, 0, 1);
    config.NI_Speed = clamp16(config.NI_Speed, 0, 3);
    config.recMIDIVolSens = clamp16(config.recMIDIVolSens, 0, 200);
    config.recMIDIChn = clamp16(config.recMIDIChn, 1, 16);

    if config.interpolation >= NUM_INTERPOLATORS {
        config.interpolation = INTERPOLATION_SINC8; // default (sinc, 8 point)
    }
    if config.recTrueInsert > 1 {
        config.recTrueInsert = 1;
    }
    if config.mouseAnimType != 0 && config.mouseAnimType != 2 {
        config.mouseAnimType = 0;
    }
    if !matches!(config.recQuantRes, 1 | 2 | 4 | 8 | 16) {
        config.recQuantRes = 16;
    }
    if !matches!(config.audioFreq, 44100 | 48000 | 96000) {
        config.audioFreq = DEFAULT_AUDIO_FREQ;
    }
    if config.audioInputFreq <= 1 {
        config.audioInputFreq = INPUT_FREQ_48KHZ; // FT2's default value (this was cdr_Sync)
    }
    if config.specialFlags == 64 {
        config.specialFlags = BUFFSIZE_1024 | BITDEPTH_16; // FT2's default value (was ptnDefaultLen byte #1)
    }
    if config.specialFlags & 64 != 0 {
        // the deprecated BUFFSIZE_4096 ("Very large") setting: use the largest now ("Large", 2048)
        config.specialFlags &= !(BUFFSIZE_1024 + 64);
        config.specialFlags |= BUFFSIZE_2048;
    }
    if config.windowFlags == 0 {
        config.windowFlags = WINSIZE_AUTO; // FT2's default value (was ptnDefaultLen byte #2)
    }
    // audio bit depth: 16-bit wins if both are set
    if config.specialFlags & BITDEPTH_16 != 0 && config.specialFlags & BITDEPTH_32 != 0 {
        config.specialFlags &= !BITDEPTH_32;
    }

    if audio.dev != 0 {
        setNewAudioSettings();
    }

    audioSetInterpolationType(config.interpolation);
    audioSetVolRamp(config.specialFlags & NO_VOLRAMP_FLAG == 0);
    setAudioAmp(config.boostLevel, config.masterVol, config.specialFlags & BITDEPTH_32 != 0);
    setMouseShape(config.mouseType);
    changeLogoType(config.id_FastLogo);
    changeBadgeType(config.id_TritonProd);
    ui.maxVisibleChannels = (2 + (config.ptnMaxChannels + 1) * 2) as u8;
    setPalette(palTable[config.cfg_StdPalNum as usize].as_ptr(), REDRAW_SCREEN);
    updatePattFontPtrs();

    unlockMixerCallback();
}

unsafe fn text_fixed(x: u16, y: u16, s: &str) {
    let s = CString::new(s).unwrap_or_default();
    textOutFixed(x, y, PAL_FORGRND, PAL_DESKTOP, s.as_ptr());
}

unsafe fn configDrawAmp() {
    text_fixed(607, 105, &format!("{:02}", { config.boostLevel }));
}

unsafe fn configDrawMasterVol() {
    fillRect(607, 133, 20, 8, PAL_DESKTOP);
    text_fixed(607, 133, &format!("{:3}", { config.masterVol }));
}

unsafe fn setDefaultConfigSettings() {
    configBuffer = defConfigData;
    loadConfigFromBuffer(true);
}

unsafe fn updateImageStretchAndPixelFilter(oldWindowFlags: u8, oldSpecialFlags2: u8) {
    let mut didFullscreenUpdate = false;

    // pixel filter changed
    if (oldWindowFlags & PIXEL_FILTER) != (config.windowFlags & PIXEL_FILTER) {
        recreateTexture();
        if video.fullscreen {
            // force an update in fullscreen mode
            leaveFullscreen();
            enterFullscreen();
            didFullscreenUpdate = true;
        }
    }

    // image stretch changed
    if (oldSpecialFlags2 & STRETCH_IMAGE) != (config.specialFlags2 & STRETCH_IMAGE) && video.fullscreen && !didFullscreenUpdate {
        leaveFullscreen();
        enterFullscreen();
    }
}

unsafe fn show_cursor_for_config() {
    SDL_ShowCursor((config.specialFlags2 & HARDWARE_MOUSE != 0) as c_int);
}

unsafe fn message(text: &CStr) {
    okBox(0, c"System message".as_ptr(), text.as_ptr(), None);
}

#[no_mangle]
pub unsafe extern "C" fn resetConfig() {
    let q = c"Are you sure you want to reset your FT2 configuration?";
    if okBox(2, c"System request".as_ptr(), q.as_ptr(), None) != 1 {
        return;
    }

    let oldWindowFlags = config.windowFlags;
    let oldSpecialFlags2 = config.specialFlags2;

    setDefaultConfigSettings();
    setToDefaultAudioOutputDevice();
    setToDefaultAudioInputDevice();

    saveConfig(false);

    // redraw with the new settings
    showTopScreen(DONT_RESTORE_SCREENS);
    showBottomScreen();

    setWindowSizeFromConfig(UPDATE_RENDERER);
    updateImageStretchAndPixelFilter(oldWindowFlags, oldSpecialFlags2);
    show_cursor_for_config();
}

/// A `UNICHAR` string (UTF-8 bytes, or UTF-16 on Windows) as a path.
unsafe fn unichar_path(p: *const Unichar) -> std::path::PathBuf {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        std::ffi::OsString::from_wide(std::slice::from_raw_parts(p, n)).into()
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::ffi::OsStrExt;
        std::ffi::OsStr::from_bytes(CStr::from_ptr(p).to_bytes()).into()
    }
}

/// A path as a malloc'd `UNICHAR` string (the C frees these).
unsafe fn malloc_unichar(path: &std::path::Path) -> *mut Unichar {
    #[cfg(windows)]
    let units: Vec<u16> = {
        use std::os::windows::ffi::OsStrExt;
        path.as_os_str().encode_wide().collect()
    };
    #[cfg(not(windows))]
    let units: Vec<c_char> = {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes().iter().map(|&b| b as c_char).collect()
    };
    let p = malloc((units.len() + 1) * std::mem::size_of::<Unichar>()) as *mut Unichar;
    if !p.is_null() {
        std::ptr::copy_nonoverlapping(units.as_ptr(), p, units.len());
        *p.add(units.len()) = 0;
    }
    p
}

/// How reading FT2.CFG into `configBuffer` failed.
enum ReadError {
    Open,
    Invalid,
    Io,
}

/// Reads and decrypts FT2.CFG into `configBuffer`; checks the size and ID.
unsafe fn read_config_file(path: &std::path::Path) -> Result<(), ReadError> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|_| ReadError::Open)?;
    let fileSize = f.metadata().map(|m| m.len()).map_err(|_| ReadError::Open)? as usize;

    // a valid FT2.CFG (its size varies by FT2 version)
    if !(1732..=CONFIG_FILE_SIZE).contains(&fileSize) {
        return Err(ReadError::Invalid);
    }
    if fileSize < CONFIG_FILE_SIZE {
        configBuffer = [0; CONFIG_FILE_SIZE]; // an old version: zero the entries it lacks
    }
    f.read_exact(&mut configBuffer[..fileSize]).map_err(|_| ReadError::Io)?;

    xorConfigBuffer(&mut configBuffer); // decrypt
    if &configBuffer[..35] != CFG_ID_STR {
        return Err(ReadError::Invalid);
    }
    Ok(())
}

#[no_mangle]
pub unsafe extern "C" fn loadConfig(showErrorFlag: bool) -> bool {
    // (this can be called at any time, so free these first)
    if !audio.currOutputDevice.is_null() {
        free(audio.currOutputDevice as *mut c_void);
        audio.currOutputDevice = std::ptr::null_mut();
    }
    if !audio.currInputDevice.is_null() {
        free(audio.currInputDevice as *mut c_void);
        audio.currInputDevice = std::ptr::null_mut();
    }

    // the audio devices from audiodev.ini
    audio.currOutputDevice = getAudioOutputDeviceFromConfig();
    audio.currInputDevice = getAudioInputDeviceFromConfig();

    if read_volatile(addr_of!(midi.initThreadDone)) {
        setMidiInputDeviceFromConfig();
        if ui.configScreenShown && editor.currConfigScreen == CONFIG_SCREEN_MIDI_INPUT {
            drawMidiInputList();
        }
    }

    let fail = |text: &CStr| {
        if showErrorFlag {
            message(text);
        }
        false
    };

    if editor.configFileLocationU.is_null() {
        return fail(c"Error opening config file for reading!");
    }
    match read_config_file(&unichar_path(editor.configFileLocationU)) {
        Ok(()) => {}
        Err(ReadError::Invalid) => return fail(c"Error loading config: the config file is not valid!"),
        Err(_) => return fail(c"Error opening config file for reading!"),
    }

    loadConfigFromBuffer(false);
    true
}

/// "Load config" button
#[no_mangle]
pub unsafe extern "C" fn loadConfig2() {
    let oldWindowFlags = config.windowFlags;
    let oldSpecialFlags2 = config.specialFlags2;

    loadConfig(CONFIG_SHOW_ERRORS);

    // redraw with the new settings
    showTopScreen(DONT_RESTORE_SCREENS);
    showBottomScreen();

    setWindowSizeFromConfig(UPDATE_RENDERER);
    updateImageStretchAndPixelFilter(oldWindowFlags, oldSpecialFlags2);
    show_cursor_for_config();
}

/// Length of a NUL-terminated path field (at most 80)
fn path_len(p: &[c_char; 80]) -> u8 {
    p.iter().position(|&c| c == 0).unwrap_or(80) as u8
}

#[no_mangle]
pub unsafe extern "C" fn saveConfig(showErrorFlag: bool) -> bool {
    if editor.configFileLocationU.is_null() {
        if showErrorFlag {
            message(c"General I/O error during saving! Is the file in use?");
        }
        return false;
    }

    saveAudioDevicesToConfig(audio.currOutputDevice, audio.currInputDevice);
    saveMidiInputDeviceToConfig();

    let path = unichar_path(editor.configFileLocationU);
    let io_error = || {
        if showErrorFlag {
            message(c"General I/O error during config saving! Is the file in use?");
        }
        false
    };
    let Ok(mut f) = std::fs::File::create(&path) else { return io_error() };

    config.NI_HighScoreChecksum = calcChecksum(high_score_bytes());

    // path lengths (Pascal strings)
    config.modulesPathLen = path_len(&config.modulesPath);
    config.instrPathLen = path_len(&config.instrPath);
    config.samplesPathLen = path_len(&config.samplesPath);
    config.patternsPathLen = path_len(&config.patternsPath);
    config.tracksPathLen = path_len(&config.tracksPath);

    config.userPal = palTable[11];

    // copy to the buffer and encrypt
    configBuffer = *config_bytes();
    xorConfigBuffer(&mut configBuffer);

    use std::io::Write;
    if f.write_all(&configBuffer).is_err() {
        return io_error();
    }
    true
}

/// "Save config" button
#[no_mangle]
pub unsafe extern "C" fn saveConfig2() {
    saveConfig(CONFIG_SHOW_ERRORS);
}

/// `dir/name`, sharing FT2.CFG's directory
fn sibling(cfg: &std::path::Path, name: &str) -> std::path::PathBuf {
    cfg.with_file_name(name)
}

/// The directory FT2.CFG lives in: the current directory if it has one,
/// otherwise the platform's config directory (created if needed). Like the
/// C, this changes the current directory along the way on macOS/Linux
/// (Windows restores it).
unsafe fn find_config_dir() -> Option<std::path::PathBuf> {
    use std::env::{current_dir, set_current_dir, var_os};
    let cwd = current_dir().ok()?;
    if std::fs::File::open("FT2.CFG").is_ok() {
        return Some(cwd);
    }

    // try "FT2 clone" in the config directory, creating it if needed
    let enter_ft2_dir = || -> bool {
        if set_current_dir("FT2 clone").is_ok() {
            return true;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            let _ = std::fs::DirBuilder::new().mode(0o775).create("FT2 clone"); // S_IRWXU|S_IRWXG|S_IROTH|S_IXOTH
        }
        #[cfg(not(unix))]
        let _ = std::fs::create_dir("FT2 clone");
        set_current_dir("FT2 clone").is_ok()
    };

    #[cfg(windows)]
    {
        let mut dir = cwd.clone();
        if let Some(appdata) = var_os("APPDATA") {
            if set_current_dir(&appdata).is_ok() && enter_ft2_dir() {
                if let Ok(d) = current_dir() {
                    dir = d;
                }
            }
        }
        let _ = set_current_dir(&cwd);
        Some(dir)
    }
    #[cfg(target_os = "macos")]
    {
        let ok = var_os("HOME").is_some_and(|h| set_current_dir(h).is_ok())
            && set_current_dir("Library/Application Support").is_ok()
            && enter_ft2_dir();
        Some(if ok { current_dir().unwrap_or(cwd) } else { cwd })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // $XDG_CONFIG_HOME, else $HOME/.config
        let ok = match var_os("XDG_CONFIG_HOME") {
            Some(x) => set_current_dir(x).is_ok(),
            None => var_os("HOME").is_some_and(|h| set_current_dir(h).is_ok()) && set_current_dir(".config").is_ok(),
        } && enter_ft2_dir();
        Some(if ok { current_dir().unwrap_or(cwd) } else { cwd })
    }
}

unsafe fn setConfigFileLocation() {
    let Some(dir) = find_config_dir() else {
        editor.configFileLocationU = std::ptr::null_mut();
        showErrorMsg(c"Error: Couldn't set config file location. You can't load/save the config!");
        return;
    };

    let cfg = dir.join("FT2.CFG");
    editor.configFileLocationU = malloc_unichar(&cfg);
    if editor.configFileLocationU.is_null() {
        showErrorMsg(c"Error: Couldn't set config file location. You can't load/save the config!");
        return;
    }
    editor.midiConfigFileLocationU = malloc_unichar(&sibling(&cfg, "mididev.ini"));
    editor.audioDevConfigFileLocationU = malloc_unichar(&sibling(&cfg, "audiodev.ini"));
}

#[no_mangle]
pub unsafe extern "C" fn loadConfigOrSetDefaults() {
    setConfigFileLocation();
    if editor.configFileLocationU.is_null() {
        setDefaultConfigSettings();
        return;
    }

    let corrupt = c"The configuration file (FT2.CFG) was corrupt, default settings were loaded.";
    match read_config_file(&unichar_path(editor.configFileLocationU)) {
        Ok(()) => loadConfigFromBuffer(false),
        Err(ReadError::Open) => setDefaultConfigSettings(),
        Err(ReadError::Invalid) => {
            setDefaultConfigSettings();
            showErrorMsg(corrupt);
        }
        Err(ReadError::Io) => {
            setDefaultConfigSettings();
            showErrorMsg(c"I/O error while reading FT2.CFG, default settings were loaded.");
        }
    }
}

// ---------------------------------------------------------------------------
// the config screen

unsafe fn drawQuantValue() {
    text_fixed(354, 122, &format!("{:02}", { config.recQuantRes }));
}

unsafe fn drawMIDIChanValue() {
    text_fixed(578, 109, &format!("{:02}", { config.recMIDIChn }));
}

unsafe fn drawMIDITransp() {
    fillRect(571, 123, 20, 8, PAL_DESKTOP);

    let v = config.recMIDITranspVal;
    let sign = if v < 0 { b'-' } else { b'+' } as c_char;
    let val = (v as i32).abs() as i8; // (int8_t)ABS() as in the C
    let digit = |d: i8| (b'0' as i8).wrapping_add(d) as c_char;
    if val >= 10 {
        charOut(571, 123, PAL_FORGRND, sign);
        charOut(578, 123, PAL_FORGRND, digit((val / 10) % 10));
        charOut(585, 123, PAL_FORGRND, digit(val % 10));
    } else {
        if val > 0 {
            charOut(578, 123, PAL_FORGRND, sign);
        }
        charOut(585, 123, PAL_FORGRND, digit(val % 10));
    }
}

unsafe fn drawMIDISens() {
    text_fixed(525, 160, &format!("{:03}", { config.recMIDIVolSens }));
}

/// Unchecks the group, then checks `id`.
unsafe fn check_in_group(group: u16, id: u16) {
    uncheckRadioButtonGroup(group);
    radioButtons[id as usize].state = RADIOBUTTON_CHECKED;
}

unsafe fn setConfigRadioButtonStates() {
    let id = match editor.currConfigScreen {
        CONFIG_SCREEN_LAYOUT => RB_CONFIG_LAYOUT,
        CONFIG_SCREEN_MISCELLANEOUS => RB_CONFIG_MISCELLANEOUS,
        CONFIG_SCREEN_MIDI_INPUT => RB_CONFIG_MIDI_INPUT,
        _ => RB_CONFIG_AUDIO,
    };
    check_in_group(RB_GROUP_CONFIG_SELECT, id);
    showRadioButtonGroup(RB_GROUP_CONFIG_SELECT);
}

/// Also used by other screens.
#[no_mangle]
pub unsafe extern "C" fn setConfigAudioRadioButtonStates() {
    // buffer size
    let id = if config.specialFlags & BUFFSIZE_512 != 0 {
        RB_CONFIG_SMALLER_LATENCY
    } else if config.specialFlags & BUFFSIZE_2048 != 0 {
        RB_CONFIG_BIGGER_LATENCY
    } else {
        RB_CONFIG_MEDIUM_LATENCY
    };
    check_in_group(RB_GROUP_CONFIG_SOUND_BUFF_SIZE, id);

    // bit depth
    let id = if config.specialFlags & BITDEPTH_32 != 0 { RB_CONFIG_AUDIO_24BIT } else { RB_CONFIG_AUDIO_16BIT };
    check_in_group(RB_GROUP_CONFIG_AUDIO_BIT_DEPTH, id);

    // interpolation
    let id = match config.interpolation {
        INTERPOLATION_DISABLED => RB_CONFIG_AUDIO_INTRP_DISABLED,
        INTERPOLATION_LINEAR => RB_CONFIG_AUDIO_INTRP_LINEAR,
        INTERPOLATION_SINC16 => RB_CONFIG_AUDIO_INTRP_SINC16,
        INTERPOLATION_CUBIC => RB_CONFIG_AUDIO_INTRP_CUBIC,
        INTERPOLATION_QUADRATIC => RB_CONFIG_AUDIO_INTRP_QUADRATIC,
        _ => RB_CONFIG_AUDIO_INTRP_SINC8, // default
    };
    check_in_group(RB_GROUP_CONFIG_AUDIO_INTERPOLATION, id);

    // output rate
    let id = match config.audioFreq {
        44100 => RB_CONFIG_AUDIO_44KHZ,
        96000 => RB_CONFIG_AUDIO_96KHZ,
        _ => RB_CONFIG_AUDIO_48KHZ,
    };
    check_in_group(RB_GROUP_CONFIG_AUDIO_FREQ, id);

    // input rate
    let id = match config.audioInputFreq {
        INPUT_FREQ_44KHZ => RB_CONFIG_AUDIO_INPUT_44KHZ,
        INPUT_FREQ_96KHZ => RB_CONFIG_AUDIO_INPUT_96KHZ,
        _ => RB_CONFIG_AUDIO_INPUT_48KHZ,
    };
    check_in_group(RB_GROUP_CONFIG_AUDIO_INPUT_FREQ, id);

    // frequency slides
    let id = if audio.linearPeriodsFlag { RB_CONFIG_FREQ_SLIDES_LINEAR } else { RB_CONFIG_FREQ_SLIDES_AMIGA };
    check_in_group(RB_GROUP_CONFIG_FREQ_SLIDES, id);

    for g in [
        RB_GROUP_CONFIG_SOUND_BUFF_SIZE,
        RB_GROUP_CONFIG_AUDIO_BIT_DEPTH,
        RB_GROUP_CONFIG_AUDIO_INTERPOLATION,
        RB_GROUP_CONFIG_AUDIO_FREQ,
        RB_GROUP_CONFIG_AUDIO_INPUT_FREQ,
        RB_GROUP_CONFIG_FREQ_SLIDES,
    ] {
        showRadioButtonGroup(g);
    }
}

/// Sets a check box's state and shows it.
unsafe fn show_checked(id: u16, checked: bool) {
    checkBoxes[id as usize].checked = checked;
    showCheckBox(id);
}

unsafe fn setConfigAudioCheckButtonStates() {
    show_checked(CB_CONF_MORE_PRECISE_BPM, config.specialFlags2 & PRECISE_BPM != 0);
    show_checked(CB_CONF_VOL_RAMP, config.specialFlags & NO_VOLRAMP_FLAG == 0);
}

unsafe fn setConfigLayoutCheckButtonStates() {
    let c = &config;
    let states = [
        (CB_CONF_PATTSTRETCH, c.ptnStretch != 0),
        (CB_CONF_HEXCOUNT, c.ptnHex != 0),
        (CB_CONF_ACCIDENTAL, c.ptnAcc != 0),
        (CB_CONF_SHOWZEROES, c.ptnInstrZero != 0),
        (CB_CONF_FRAMEWORK, c.ptnFrmWrk != 0),
        (CB_CONF_LINECOLORS, c.ptnLineLight != 0),
        (CB_CONF_CHANNUMS, c.ptnChnNumbers != 0),
        (CB_CONF_SHOW_VOLCOL, c.ptnShowVolColumn != 0),
        (CB_CONF_ENABLE_CUSTOM_POINTER, c.specialFlags2 & USE_OS_MOUSE_POINTER == 0),
        (CB_CONF_SOFTWARE_MOUSE, c.specialFlags2 & HARDWARE_MOUSE == 0),
    ];
    // (the C sets all, then shows all)
    for &(id, checked) in &states {
        checkBoxes[id as usize].checked = checked;
    }
    for &(id, _) in &states {
        showCheckBox(id);
    }
}

fn mouse_shape_button(mouseType: i16) -> u16 {
    match mouseType {
        1 => RB_CONFIG_MOUSE_UGLY,
        2 => RB_CONFIG_MOUSE_AWFUL,
        3 => RB_CONFIG_MOUSE_USABLE,
        _ => RB_CONFIG_MOUSE_NICE,
    }
}

unsafe fn setConfigLayoutRadioButtonStates() {
    check_in_group(RB_GROUP_CONFIG_MOUSE, mouse_shape_button(config.mouseType));

    let id = if config.mouseAnimType == 2 { RB_CONFIG_MOUSE_BUSY_GLASS } else { RB_CONFIG_MOUSE_BUSY_CLOCK };
    check_in_group(RB_GROUP_CONFIG_MOUSE_BUSY, id);

    let id = if config.specialFlags & LINED_SCOPES != 0 { RB_CONFIG_SCOPE_LINED } else { RB_CONFIG_SCOPE_NORMAL };
    check_in_group(RB_GROUP_CONFIG_SCOPE, id);

    // (the C sets the mouse shape button a second time here; harmless)
    radioButtons[mouse_shape_button(config.mouseType) as usize].state = RADIOBUTTON_CHECKED;

    let id = match config.ptnMaxChannels {
        MAX_CHANS_SHOWN_6 => RB_CONFIG_MAXCHAN_6,
        MAX_CHANS_SHOWN_8 => RB_CONFIG_MAXCHAN_8,
        MAX_CHANS_SHOWN_12 => RB_CONFIG_MAXCHAN_12,
        _ => RB_CONFIG_MAXCHAN_4,
    };
    check_in_group(RB_GROUP_CONFIG_PATTERN_CHANS, id);

    let id = match config.ptnFont {
        PATT_FONT_LOWERCASE => RB_CONFIG_FONT_LOWERCASE,
        PATT_FONT_FUTURE => RB_CONFIG_FONT_FUTURE,
        PATT_FONT_BOLD => RB_CONFIG_FONT_BOLD,
        _ => RB_CONFIG_FONT_CAPITALS,
    };
    check_in_group(RB_GROUP_CONFIG_FONT, id);

    // palette entry being edited
    check_in_group(RB_GROUP_CONFIG_PAL_ENTRIES, RB_CONFIG_PAL_PATTERNTEXT + cfg_ColorNum as u16);
    showRadioButtonGroup(RB_GROUP_CONFIG_PAL_ENTRIES);

    // palette preset (the buttons are in preset order)
    let presets = [
        RB_CONFIG_PAL_ARCTIC,
        RB_CONFIG_PAL_AURORA_BOREALIS,
        RB_CONFIG_PAL_BLUES,
        RB_CONFIG_PAL_GOLD,
        RB_CONFIG_PAL_HEAVY_METAL,
        RB_CONFIG_PAL_JUNGLE,
        RB_CONFIG_PAL_LITHE_DARK,
        RB_CONFIG_PAL_ROSE,
        RB_CONFIG_PAL_DARK_MODE,
        RB_CONFIG_PAL_VIOLENT,
        RB_CONFIG_PAL_WHY_COLORS,
        RB_CONFIG_PAL_USER_DEFINED,
    ];
    let id = presets.get(config.cfg_StdPalNum as usize).copied().unwrap_or(RB_CONFIG_PAL_ARCTIC);
    check_in_group(RB_GROUP_CONFIG_PAL_PRESET, id);

    for g in [
        RB_GROUP_CONFIG_MOUSE,
        RB_GROUP_CONFIG_MOUSE_BUSY,
        RB_GROUP_CONFIG_SCOPE,
        RB_GROUP_CONFIG_PATTERN_CHANS,
        RB_GROUP_CONFIG_FONT,
        RB_GROUP_CONFIG_PAL_PRESET,
    ] {
        showRadioButtonGroup(g);
    }
}

unsafe fn setConfigMiscCheckButtonStates() {
    let c = &config;
    let states = [
        (CB_CONF_SAMP_CUT_TO_BUF, c.smpCutToBuffer != 0),
        (CB_CONF_PATT_CUT_TO_BUF, c.ptnCutToBuffer != 0),
        (CB_CONF_KILL_NOTES_AT_STOP, c.killNotesOnStopPlay != 0),
        (CB_CONF_FILE_OVERWRITE_WARN, c.cfg_OverwriteWarning != 0),
        (CB_CONF_MULTICHAN_REC, c.multiRec != 0),
        (CB_CONF_MULTICHAN_JAZZ, c.multiKeyJazz != 0),
        (CB_CONF_MULTICHAN_EDIT, c.multiEdit != 0),
        (CB_CONF_REC_KEYOFF, c.recRelease != 0),
        (CB_CONF_QUANTIZATION, c.recQuant != 0),
        (CB_CONF_CHANGE_PATTLEN_INS_DEL, c.recTrueInsert != 0),
        (CB_CONF_ORIG_FT2_PATT_LAYOUT, c.ptnAlternativeLayout == 0),
        (CB_CONF_MIDI_ENABLE, read_volatile(addr_of!(midi.enable))),
        (CB_CONF_MIDI_REC_ALL, c.recMIDIAllChn != 0),
        (CB_CONF_MIDI_REC_TRANS, c.recMIDITransp != 0),
        (CB_CONF_MIDI_REC_VELOC, c.recMIDIVelocity != 0),
        (CB_CONF_MIDI_REC_AFTERTOUCH, c.recMIDIAftert != 0),
        (CB_CONF_FORCE_VSYNC_OFF, c.windowFlags & FORCE_VSYNC_OFF != 0),
        (CB_CONF_START_IN_FULLSCREEN, c.windowFlags & START_IN_FULLSCR != 0),
        (CB_CONF_PIXEL_FILTER, c.windowFlags & PIXEL_FILTER != 0),
        (CB_CONF_STRETCH_IMAGE, c.specialFlags2 & STRETCH_IMAGE != 0),
    ];
    for &(id, checked) in &states {
        checkBoxes[id as usize].checked = checked;
    }
    for &(id, _) in &states {
        showCheckBox(id);
    }
}

unsafe fn setConfigMiscRadioButtonStates() {
    let id = if config.cfg_SortPriority == FILESORT_NAME { RB_CONFIG_FILESORT_NAME } else { RB_CONFIG_FILESORT_EXT };
    check_in_group(RB_GROUP_CONFIG_FILESORT, id);

    let w = config.windowFlags;
    let id = if w & WINSIZE_AUTO != 0 {
        RB_CONFIG_WIN_SIZE_AUTO
    } else if w & WINSIZE_1X != 0 {
        RB_CONFIG_WIN_SIZE_1X
    } else if w & WINSIZE_2X != 0 {
        RB_CONFIG_WIN_SIZE_2X
    } else if w & WINSIZE_3X != 0 {
        RB_CONFIG_WIN_SIZE_3X
    } else if w & WINSIZE_4X != 0 {
        RB_CONFIG_WIN_SIZE_4X
    } else {
        RB_CONFIG_WIN_SIZE_AUTO // (the C used an uninitialized ID here; see C_BUGS.md)
    };
    check_in_group(RB_GROUP_CONFIG_WIN_SIZE, id);

    showRadioButtonGroup(RB_GROUP_CONFIG_FILESORT);
    showRadioButtonGroup(RB_GROUP_CONFIG_WIN_SIZE);
}

unsafe fn label(x: u16, y: u16, text: &CStr) {
    textOutShadow(x, y, PAL_FORGRND, PAL_DSKTOP2, text.as_ptr());
}

unsafe fn labels(list: &[(u16, u16, &CStr)]) {
    for &(x, y, t) in list {
        label(x, y, t);
    }
}

unsafe fn frameworks(list: &[(u16, u16, u16, u16, u8)]) {
    for &(x, y, w, h, t) in list {
        drawFramework(x, y, w, h, t);
    }
}

const T1: u8 = FRAMEWORK_TYPE1;
const T2: u8 = FRAMEWORK_TYPE2;

#[no_mangle]
pub unsafe extern "C" fn showConfigScreen() {
    if ui.extendedPatternEditor {
        exitPatternEditorExtended();
    }

    hideTopScreen();
    ui.configScreenShown = true;

    drawFramework(0, 0, 110, 173, T1);

    setConfigRadioButtonStates();

    checkBoxes[CB_CONF_AUTOSAVE as usize].checked = config.cfg_AutoSave != 0;
    showCheckBox(CB_CONF_AUTOSAVE);

    for id in [PB_CONFIG_RESET, PB_CONFIG_LOAD, PB_CONFIG_SAVE, PB_CONFIG_EXIT] {
        showPushButton(id);
    }

    labels(&[
        (4, 4, c"Configuration:"),
        (21, 19, c"Audio"),
        (21, 35, c"Layout"),
        (21, 51, c"Miscellaneous"),
        (21, 67, c"MIDI input"),
        (20, 93, c"Auto save"),
    ]);

    match editor.currConfigScreen {
        CONFIG_SCREEN_LAYOUT => show_layout_screen(),
        CONFIG_SCREEN_MISCELLANEOUS => show_misc_screen(),
        CONFIG_SCREEN_MIDI_INPUT => show_midi_screen(),
        _ => show_audio_screen(),
    }
}

unsafe fn show_audio_screen() {
    frameworks(&[
        (110, 0, 276, 87, T1),
        (110, 87, 276, 86, T1),
        (386, 0, 133, 44, T1),
        (386, 44, 133, 29, T1),
        (386, 73, 133, 100, T1),
        (519, 0, 113, 58, T1),
        (519, 102, 113, 71, T1),
        (519, 58, 113, 44, T1),
        (112, 16, AUDIO_SELECTORS_BOX_WIDTH as u16 + 4, 69, T2),
        (112, 103, AUDIO_SELECTORS_BOX_WIDTH as u16 + 4, 47, T2),
    ]);

    drawAudioOutputList();
    drawAudioInputList();

    if audio.rescanAudioDevicesSupported {
        showPushButton(PB_CONFIG_AUDIO_RESCAN);
    }
    for id in [
        PB_CONFIG_AUDIO_OUTPUT_DOWN,
        PB_CONFIG_AUDIO_OUTPUT_UP,
        PB_CONFIG_AUDIO_INPUT_DOWN,
        PB_CONFIG_AUDIO_INPUT_UP,
        PB_CONFIG_AMP_DOWN,
        PB_CONFIG_AMP_UP,
        PB_CONFIG_MASTVOL_DOWN,
        PB_CONFIG_MASTVOL_UP,
    ] {
        showPushButton(id);
    }

    labels(&[
        (114, 4, c"Audio output devices:"),
        (114, 91, c"Audio input devices (sampling):"),
        (114, 157, c"Input rate:"),
        (194, 157, c"44.1kHz"),
        (265, 157, c"48.0kHz"),
        (336, 157, c"96.0kHz"),
        (405, 3, c"Smaller latency"),
        (405, 17, c"Medium latency"),
        (405, 31, c"Bigger latency"),
        (390, 47, c"Audio bit depth:"),
        (405, 60, c"16-bit"),
        (468, 60, c"32-bit"),
        (406, 76, c"No interpolation"),
        (406, 90, c"Linear (FT2)"),
        (406, 104, c"Quadratic spline"),
        (406, 118, c"Cubic spline"),
        (406, 132, c"Sinc (8 point)"),
        (406, 146, c"Sinc (16 point)"),
        (406, 160, c"More precise BPM"),
        (523, 3, c"Audio output rate:"),
        (538, 17, c"44100Hz"),
        (538, 31, c"48000Hz"),
        (538, 45, c"96000Hz"),
        (523, 61, c"Frequency slides:"),
        (538, 75, c"Amiga"),
        (538, 89, c"Linear (default)"),
        (523, 105, c"Amplification:"),
    ]);
    charOutShadow(621, 105, PAL_FORGRND, PAL_DSKTOP2, b'x' as c_char);
    labels(&[(523, 133, c"Master vol.:"), (538, 160, c"Volume ramping")]);

    setConfigAudioRadioButtonStates();
    setConfigAudioCheckButtonStates();

    configDrawAmp();
    configDrawMasterVol();

    setScrollBarPos(SB_AMP_SCROLL, (config.boostLevel - 1) as u32, false);
    setScrollBarPos(SB_MASTERVOL_SCROLL, config.masterVol as u32, false);

    for id in [SB_AUDIO_INPUT_SCROLL, SB_AUDIO_OUTPUT_SCROLL, SB_AMP_SCROLL, SB_MASTERVOL_SCROLL] {
        showScrollBar(id);
    }
}

unsafe fn show_layout_screen() {
    frameworks(&[
        (110, 0, 142, 106, T1),
        (252, 0, 142, 98, T1),
        (394, 0, 238, 86, T1),
        (110, 106, 142, 67, T1),
        (252, 98, 142, 45, T1),
        (394, 86, 238, 87, T1),
        (252, 143, 142, 30, T1),
    ]);

    labels(&[
        (114, 109, c"Mouse shape:"),
        (130, 121, c"Nice"),
        (194, 121, c"Ugly"),
        (130, 135, c"Awful"),
        (194, 135, c"Usable"),
        (114, 148, c"Mouse busy shape:"),
        (130, 160, c"Vogue"),
        (194, 160, c"Mr. H"),
        (114, 3, c"Pattern layout:"),
        (130, 16, c"Pattern stretch"),
        (130, 29, c"Hex line numbers"),
        (130, 42, c"Accidential"),
        (130, 55, c"Show zeroes"),
        (130, 68, c"Framework"),
        (130, 81, c"Line number colors"),
        (130, 94, c"Channel numbering"),
        (256, 3, c"Pattern modes:"),
        (271, 16, c"Show volume column"),
        (256, 30, c"Maximum visible chn.:"),
        (272, 43, c"4 channels"),
        (272, 57, c"6 channels"),
        (272, 71, c"8 channels"),
        (272, 85, c"12 channels"),
        (257, 101, c"Pattern font:"),
        (272, 115, c"Capitals"),
        (338, 114, c"Lower-c."),
        (272, 130, c"Future"),
        (338, 129, c"Bold"),
        (256, 146, c"Scopes:"),
        (319, 146, c"FT2"),
        (360, 146, c"Lined"),
        (272, 160, c"Software mouse"),
        (414, 3, c"Pattern text"),
        (414, 17, c"Block mark"),
        (414, 31, c"Text on block"),
        (414, 45, c"Mouse"),
        (414, 59, c"Desktop"),
        (414, 73, c"Buttons"),
        (414, 90, c"Arctic"),
        (528, 90, c"LiTHe dark"),
        (414, 104, c"Aurora Borealis"),
        (528, 104, c"Rose"),
        (414, 118, c"Blues"),
        (528, 118, c"Dark mode"),
        (414, 132, c"Gold"),
        (528, 132, c"Violent"),
        (414, 146, c"Heavy Metal"),
        (528, 146, c"Why colors?"),
        (414, 160, c"Jungle"),
        (528, 160, c"User defined"),
    ]);

    showPaletteEditor();

    setConfigLayoutCheckButtonStates();
    setConfigLayoutRadioButtonStates();
}

unsafe fn show_misc_screen() {
    frameworks(&[
        (110, 0, 99, 43, T1),
        (209, 0, 199, 55, T1),
        (408, 0, 224, 91, T1),
        (110, 43, 99, 57, T1),
        (209, 55, 199, 118 - 16, T1),
        (408, 91, 224, 82, T1),
        (110, 100, 99, 73, T1),
        (209, 157, 199, 16, T1),
        // text boxes
        (485, 15, 145, 14, T2),
        (485, 30, 145, 14, T2),
        (485, 45, 145, 14, T2),
        (485, 60, 145, 14, T2),
        (485, 75, 145, 14, T2),
    ]);

    labels(&[
        (114, 3, c"Dir. sorting pri.:"),
        (130, 16, c"Extension"),
        (130, 30, c"Filename"),
        (228, 4, c"Sample \"cut to buffer\""),
        (228, 17, c"Pattern \"cut to buffer\""),
        (228, 30, c"Kill voices at music stop"),
        (228, 43, c"File-overwrite warning"),
        (464, 3, c"Default directories:"),
        (413, 17, c"Modules"),
        (413, 32, c"Instruments"),
        (413, 47, c"Samples"),
        (413, 62, c"Patterns"),
        (413, 77, c"Tracks"),
        (114, 46, c"Window size:"),
        (130, 59, c"Auto fit"),
        (130, 73, c"1x"),
        (172, 73, c"3x"),
        (130, 87, c"2x"),
        (172, 87, c"4x"),
        (114, 103, c"Video settings:"),
        (130, 117, c"VSync off"),
        (130, 130, c"Fullscreen"),
        (130, 143, c"Stretched"),
        (130, 156, c"Pixel filter"),
        (213, 57, c"Rec./Edit/Play:"),
        (228, 70, c"Multichannel record"),
        (228, 83, c"Multichannel \"key jazz\""),
        (228, 96, c"Multichannel edit"),
        (228, 109, c"Record key-off notes"),
        (228, 122, c"Quantization"),
        (338, 122, c"1/"),
        (228, 135, c"Change pattern length when"),
        (228, 146, c"inserting/deleting line."),
        (228, 161, c"Original FT2 pattern layout"),
        (428, 95, c"Enable MIDI"),
        (412, 108, c"Record MIDI chn."),
    ]);
    charOutShadow(523, 108, PAL_FORGRND, PAL_DSKTOP2, b'(' as c_char);
    labels(&[
        (546, 108, c"all )"),
        (428, 121, c"Record transpose"),
        (428, 134, c"Record velocity"),
        (428, 147, c"Record aftertouch"),
        (412, 160, c"Vel./A.t. senstvty."),
    ]);
    charOutShadow(547, 160, PAL_FORGRND, PAL_DSKTOP2, b'%' as c_char);

    setConfigMiscCheckButtonStates();
    setConfigMiscRadioButtonStates();

    drawQuantValue();
    drawMIDIChanValue();
    drawMIDITransp();
    drawMIDISens();

    for id in [
        PB_CONFIG_QUANTIZE_UP,
        PB_CONFIG_QUANTIZE_DOWN,
        PB_CONFIG_MIDICHN_UP,
        PB_CONFIG_MIDICHN_DOWN,
        PB_CONFIG_MIDITRANS_UP,
        PB_CONFIG_MIDITRANS_DOWN,
        PB_CONFIG_MIDISENS_DOWN,
        PB_CONFIG_MIDISENS_UP,
    ] {
        showPushButton(id);
    }

    let boxes = [
        TB_CONF_DEF_MODS_DIR,
        TB_CONF_DEF_INSTRS_DIR,
        TB_CONF_DEF_SAMPS_DIR,
        TB_CONF_DEF_PATTS_DIR,
        TB_CONF_DEF_TRACKS_DIR,
    ];
    for id in boxes {
        showTextBox(id);
    }
    for id in boxes {
        drawTextBox(id);
    }

    setScrollBarPos(SB_MIDI_SENS, config.recMIDIVolSens as u32, false);
    showScrollBar(SB_MIDI_SENS);
}

unsafe fn show_midi_screen() {
    frameworks(&[(110, 0, 394, 173, T1), (112, 2, 369, 169, T2), (504, 0, 128, 173, T1)]);
    label(528, 112, c"Input Devices");
    blitFast(517, 51, bmp.midiLogo, 103, 55);

    showPushButton(PB_CONFIG_MIDI_INPUT_DOWN);
    showPushButton(PB_CONFIG_MIDI_INPUT_UP);
    rescanMidiInputDevices();
    drawMidiInputList();
    showScrollBar(SB_MIDI_INPUT_SCROLL);
}

#[no_mangle]
pub unsafe extern "C" fn hideConfigScreen() {
    // left side
    hideRadioButtonGroup(RB_GROUP_CONFIG_SELECT);
    hideCheckBox(CB_CONF_AUTOSAVE);
    for id in [PB_CONFIG_RESET, PB_CONFIG_LOAD, PB_CONFIG_SAVE, PB_CONFIG_EXIT] {
        hidePushButton(id);
    }

    // audio
    for g in [
        RB_GROUP_CONFIG_SOUND_BUFF_SIZE,
        RB_GROUP_CONFIG_AUDIO_BIT_DEPTH,
        RB_GROUP_CONFIG_AUDIO_INTERPOLATION,
        RB_GROUP_CONFIG_AUDIO_FREQ,
        RB_GROUP_CONFIG_AUDIO_INPUT_FREQ,
        RB_GROUP_CONFIG_FREQ_SLIDES,
    ] {
        hideRadioButtonGroup(g);
    }
    hideCheckBox(CB_CONF_MORE_PRECISE_BPM);
    hideCheckBox(CB_CONF_VOL_RAMP);
    for id in [
        PB_CONFIG_AUDIO_RESCAN,
        PB_CONFIG_AUDIO_OUTPUT_DOWN,
        PB_CONFIG_AUDIO_OUTPUT_UP,
        PB_CONFIG_AUDIO_INPUT_DOWN,
        PB_CONFIG_AUDIO_INPUT_UP,
        PB_CONFIG_AMP_DOWN,
        PB_CONFIG_AMP_UP,
        PB_CONFIG_MASTVOL_DOWN,
        PB_CONFIG_MASTVOL_UP,
    ] {
        hidePushButton(id);
    }
    for id in [SB_AUDIO_INPUT_SCROLL, SB_AUDIO_OUTPUT_SCROLL, SB_AMP_SCROLL, SB_MASTERVOL_SCROLL] {
        hideScrollBar(id);
    }

    // layout
    for g in [
        RB_GROUP_CONFIG_MOUSE,
        RB_GROUP_CONFIG_MOUSE_BUSY,
        RB_GROUP_CONFIG_SCOPE,
        RB_GROUP_CONFIG_PATTERN_CHANS,
        RB_GROUP_CONFIG_FONT,
        RB_GROUP_CONFIG_PAL_ENTRIES,
        RB_GROUP_CONFIG_PAL_PRESET,
    ] {
        hideRadioButtonGroup(g);
    }
    for id in [
        CB_CONF_PATTSTRETCH,
        CB_CONF_HEXCOUNT,
        CB_CONF_ACCIDENTAL,
        CB_CONF_SHOWZEROES,
        CB_CONF_FRAMEWORK,
        CB_CONF_LINECOLORS,
        CB_CONF_CHANNUMS,
        CB_CONF_SHOW_VOLCOL,
        CB_CONF_ENABLE_CUSTOM_POINTER,
        CB_CONF_SOFTWARE_MOUSE,
    ] {
        hideCheckBox(id);
    }
    for id in [
        PB_CONFIG_PAL_R_DOWN,
        PB_CONFIG_PAL_R_UP,
        PB_CONFIG_PAL_G_DOWN,
        PB_CONFIG_PAL_G_UP,
        PB_CONFIG_PAL_B_DOWN,
        PB_CONFIG_PAL_B_UP,
        PB_CONFIG_PAL_CONT_DOWN,
        PB_CONFIG_PAL_CONT_UP,
    ] {
        hidePushButton(id);
    }
    for id in [SB_PAL_R, SB_PAL_G, SB_PAL_B, SB_PAL_CONTRAST] {
        hideScrollBar(id);
    }

    // miscellaneous
    hideRadioButtonGroup(RB_GROUP_CONFIG_FILESORT);
    hideRadioButtonGroup(RB_GROUP_CONFIG_WIN_SIZE);
    for id in [
        PB_CONFIG_QUANTIZE_UP,
        PB_CONFIG_QUANTIZE_DOWN,
        PB_CONFIG_MIDICHN_UP,
        PB_CONFIG_MIDICHN_DOWN,
        PB_CONFIG_MIDITRANS_UP,
        PB_CONFIG_MIDITRANS_DOWN,
        PB_CONFIG_MIDISENS_DOWN,
        PB_CONFIG_MIDISENS_UP,
    ] {
        hidePushButton(id);
    }
    for id in [
        CB_CONF_FORCE_VSYNC_OFF,
        CB_CONF_START_IN_FULLSCREEN,
        CB_CONF_PIXEL_FILTER,
        CB_CONF_STRETCH_IMAGE,
        CB_CONF_SAMP_CUT_TO_BUF,
        CB_CONF_PATT_CUT_TO_BUF,
        CB_CONF_KILL_NOTES_AT_STOP,
        CB_CONF_FILE_OVERWRITE_WARN,
        CB_CONF_MULTICHAN_REC,
        CB_CONF_MULTICHAN_JAZZ,
        CB_CONF_MULTICHAN_EDIT,
        CB_CONF_REC_KEYOFF,
        CB_CONF_QUANTIZATION,
        CB_CONF_CHANGE_PATTLEN_INS_DEL,
        CB_CONF_ORIG_FT2_PATT_LAYOUT,
        CB_CONF_MIDI_ENABLE,
        CB_CONF_MIDI_REC_ALL,
        CB_CONF_MIDI_REC_TRANS,
        CB_CONF_MIDI_REC_VELOC,
        CB_CONF_MIDI_REC_AFTERTOUCH,
    ] {
        hideCheckBox(id);
    }
    for id in [
        TB_CONF_DEF_MODS_DIR,
        TB_CONF_DEF_INSTRS_DIR,
        TB_CONF_DEF_SAMPS_DIR,
        TB_CONF_DEF_PATTS_DIR,
        TB_CONF_DEF_TRACKS_DIR,
    ] {
        hideTextBox(id);
    }
    hideScrollBar(SB_MIDI_SENS);

    // MIDI
    hidePushButton(PB_CONFIG_MIDI_INPUT_DOWN);
    hidePushButton(PB_CONFIG_MIDI_INPUT_UP);
    hideScrollBar(SB_MIDI_INPUT_SCROLL);

    ui.configScreenShown = false;
}

#[no_mangle]
pub unsafe extern "C" fn exitConfigScreen() {
    hideConfigScreen();
    showTopScreen(RESTORE_SCREENS);
}

// ---------------------------------------------------------------------------
// callbacks: audio

#[no_mangle]
pub unsafe extern "C" fn configToggleImportWarning() {
    config.dontShowAgainFlags ^= DONT_SHOW_IMPORT_WARNING_FLAG;
}

#[no_mangle]
pub unsafe extern "C" fn configToggleNotYetAppliedWarning() {
    config.dontShowAgainFlags ^= DONT_SHOW_NOT_YET_APPLIED_WARNING_FLAG;
}

unsafe fn switch_config_screen(button: u16, screen: u8) {
    checkRadioButton(button);
    editor.currConfigScreen = screen;
    hideConfigScreen();
    showConfigScreen();
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudio() {
    switch_config_screen(RB_CONFIG_AUDIO, CONFIG_SCREEN_AUDIO);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigLayout() {
    switch_config_screen(RB_CONFIG_LAYOUT, CONFIG_SCREEN_LAYOUT);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigMiscellaneous() {
    switch_config_screen(RB_CONFIG_MISCELLANEOUS, CONFIG_SCREEN_MISCELLANEOUS);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigMidiInput() {
    switch_config_screen(RB_CONFIG_MIDI_INPUT, CONFIG_SCREEN_MIDI_INPUT);
}

/// Sets the buffer size flag (clearing the others) and reopens the audio device.
unsafe fn set_buffer_size(flag: u8) {
    config.specialFlags &= !(BUFFSIZE_512 | BUFFSIZE_1024 | BUFFSIZE_2048) | flag;
    config.specialFlags |= flag;
    setNewAudioSettings();
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudioShorterLatency() {
    set_buffer_size(BUFFSIZE_512);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudioMediumLatency() {
    set_buffer_size(BUFFSIZE_1024);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudioBiggerLatency() {
    set_buffer_size(BUFFSIZE_2048);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudio16Bit() {
    config.specialFlags &= !BITDEPTH_32;
    config.specialFlags |= BITDEPTH_16;
    setNewAudioSettings();
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudio32BitFloat() {
    config.specialFlags &= !BITDEPTH_16;
    config.specialFlags |= BITDEPTH_32;
    setNewAudioSettings();
}

unsafe fn set_interpolation(kind: u8, button: u16) {
    config.interpolation = kind;
    audioSetInterpolationType(kind);
    checkRadioButton(button);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudioIntrpDisabled() {
    set_interpolation(INTERPOLATION_DISABLED, RB_CONFIG_AUDIO_INTRP_DISABLED);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudioIntrpLinear() {
    set_interpolation(INTERPOLATION_LINEAR, RB_CONFIG_AUDIO_INTRP_LINEAR);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudioIntrpQuadratic() {
    set_interpolation(INTERPOLATION_QUADRATIC, RB_CONFIG_AUDIO_INTRP_QUADRATIC);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudioIntrpCubic() {
    set_interpolation(INTERPOLATION_CUBIC, RB_CONFIG_AUDIO_INTRP_CUBIC);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudioIntrpSinc8() {
    set_interpolation(INTERPOLATION_SINC8, RB_CONFIG_AUDIO_INTRP_SINC8);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudioIntrpSinc16() {
    set_interpolation(INTERPOLATION_SINC16, RB_CONFIG_AUDIO_INTRP_SINC16);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudio44kHz() {
    config.audioFreq = 44100;
    setNewAudioSettings();
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudio48kHz() {
    config.audioFreq = 48000;
    setNewAudioSettings();
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudio96kHz() {
    config.audioFreq = 96000;
    setNewAudioSettings();
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudioInput44kHz() {
    config.audioInputFreq = INPUT_FREQ_44KHZ;
    checkRadioButton(RB_CONFIG_AUDIO_INPUT_44KHZ);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudioInput48kHz() {
    config.audioInputFreq = INPUT_FREQ_48KHZ;
    checkRadioButton(RB_CONFIG_AUDIO_INPUT_48KHZ);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigAudioInput96kHz() {
    config.audioInputFreq = INPUT_FREQ_96KHZ;
    checkRadioButton(RB_CONFIG_AUDIO_INPUT_96KHZ);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigFreqSlidesAmiga() {
    lockMixerCallback();
    setLinearPeriods(false);
    unlockMixerCallback();
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigFreqSlidesLinear() {
    lockMixerCallback();
    setLinearPeriods(true);
    unlockMixerCallback();
}

#[no_mangle]
pub unsafe extern "C" fn cbToggleAutoSaveConfig() {
    config.cfg_AutoSave ^= 1;
}

#[no_mangle]
pub unsafe extern "C" fn cbMorePreciseBPM() {
    config.specialFlags2 ^= PRECISE_BPM;
    checkBoxes[CB_CONF_MORE_PRECISE_BPM as usize].checked = config.specialFlags2 & PRECISE_BPM != 0;
    drawCheckBox(CB_CONF_MORE_PRECISE_BPM);

    lockMixerCallback();
    calcReplayerVars(FT2_REF_AUDIO_RATE as i32, audio.freq as i32);
    unlockMixerCallback();
}

#[no_mangle]
pub unsafe extern "C" fn cbConfigVolRamp() {
    config.specialFlags ^= NO_VOLRAMP_FLAG;
    audioSetVolRamp(config.specialFlags & NO_VOLRAMP_FLAG == 0);
}

// ---------------------------------------------------------------------------
// callbacks: layout

/// After changing a pattern editor setting.
unsafe fn redrawPatternEditor() {
    // volume column turned off with the cursor in it: move the cursor to the effect type
    if config.ptnShowVolColumn == 0 && (cursor.object == CURSOR_VOL1 || cursor.object == CURSOR_VOL2) {
        cursor.object = CURSOR_EFX0;
    }
    updateChanNums();
    ui.updatePatternEditor = true;
}

macro_rules! pattern_toggle {
    ($($name:ident => $field:ident),* $(,)?) => {$(
        #[no_mangle]
        pub unsafe extern "C" fn $name() {
            config.$field ^= 1;
            redrawPatternEditor();
        }
    )*};
}

pattern_toggle! {
    cbConfigPattStretch => ptnStretch,
    cbConfigHexCount => ptnHex,
    cbConfigShowZeroes => ptnInstrZero,
    cbConfigFramework => ptnFrmWrk,
    cbConfigLineColors => ptnLineLight,
    cbConfigChanNums => ptnChnNumbers,
    cbConfigShowVolCol => ptnShowVolColumn,
    cbAltPatternLayout => ptnAlternativeLayout,
}

#[no_mangle]
pub unsafe extern "C" fn cbConfigAccidential() {
    config.ptnAcc ^= 1;
    showCheckBox(CB_CONF_ACCIDENTAL);
    redrawPatternEditor();
}

#[no_mangle]
pub unsafe extern "C" fn cbEnableCustomPointer() {
    config.specialFlags2 ^= USE_OS_MOUSE_POINTER;
    checkBoxes[CB_CONF_ENABLE_CUSTOM_POINTER as usize].checked = config.specialFlags2 & USE_OS_MOUSE_POINTER == 0;
    drawCheckBox(CB_CONF_ENABLE_CUSTOM_POINTER);

    show_cursor_for_config();
    createMouseCursors();
}

#[no_mangle]
pub unsafe extern "C" fn cbSoftwareMouse() {
    config.specialFlags2 ^= HARDWARE_MOUSE;
    if !createMouseCursors() {
        message(c"Error: Couldn't create/show mouse cursor!");
    }

    checkBoxes[CB_CONF_SOFTWARE_MOUSE as usize].checked = config.specialFlags2 & HARDWARE_MOUSE == 0;
    drawCheckBox(CB_CONF_SOFTWARE_MOUSE);
    show_cursor_for_config();
}

unsafe fn set_mouse_type(kind: i16, button: u16) {
    config.mouseType = kind;
    checkRadioButton(button);
    createMouseCursors();
    setMouseShape(config.mouseType);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigMouseNice() {
    set_mouse_type(0, RB_CONFIG_MOUSE_NICE);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigMouseUgly() {
    set_mouse_type(1, RB_CONFIG_MOUSE_UGLY);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigMouseAwful() {
    set_mouse_type(2, RB_CONFIG_MOUSE_AWFUL);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigMouseUsable() {
    set_mouse_type(3, RB_CONFIG_MOUSE_USABLE);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigMouseBusyVogue() {
    config.mouseAnimType = 2; // MOUSE_BUSY_SHAPE_GLASS
    checkRadioButton(RB_CONFIG_MOUSE_BUSY_GLASS);
    resetMouseBusyAnimation();
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigMouseBusyMrH() {
    config.mouseAnimType = 0; // MOUSE_BUSY_SHAPE_CLOCK
    checkRadioButton(RB_CONFIG_MOUSE_BUSY_CLOCK);
    resetMouseBusyAnimation();
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigScopeStandard() {
    config.specialFlags &= !LINED_SCOPES;
    checkRadioButton(RB_CONFIG_SCOPE_NORMAL);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigScopeLined() {
    config.specialFlags |= LINED_SCOPES;
    checkRadioButton(RB_CONFIG_SCOPE_LINED);
}

unsafe fn set_max_channels(n: i16, button: u16) {
    config.ptnMaxChannels = n;
    checkRadioButton(button);
    ui.maxVisibleChannels = (2 + ((config.ptnMaxChannels as u8 as i32) + 1) * 2) as u8;
    redrawPatternEditor();
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPatt4Chans() {
    set_max_channels(MAX_CHANS_SHOWN_4, RB_CONFIG_MAXCHAN_4);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPatt6Chans() {
    set_max_channels(MAX_CHANS_SHOWN_6, RB_CONFIG_MAXCHAN_6);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPatt8Chans() {
    set_max_channels(MAX_CHANS_SHOWN_8, RB_CONFIG_MAXCHAN_8);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPatt12Chans() {
    set_max_channels(MAX_CHANS_SHOWN_12, RB_CONFIG_MAXCHAN_12);
}

unsafe fn set_font(font: i16, button: u16) {
    config.ptnFont = font;
    checkRadioButton(button);
    updatePattFontPtrs();
    redrawPatternEditor();
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigFontCapitals() {
    set_font(PATT_FONT_CAPITALS, RB_CONFIG_FONT_CAPITALS);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigFontLowerCase() {
    set_font(PATT_FONT_LOWERCASE, RB_CONFIG_FONT_LOWERCASE);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigFontFuture() {
    set_font(PATT_FONT_FUTURE, RB_CONFIG_FONT_FUTURE);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigFontBold() {
    set_font(PATT_FONT_BOLD, RB_CONFIG_FONT_BOLD);
}

// ---------------------------------------------------------------------------
// callbacks: miscellaneous

#[no_mangle]
pub unsafe extern "C" fn rbFileSortExt() {
    config.cfg_SortPriority = FILESORT_EXT;
    checkRadioButton(RB_CONFIG_FILESORT_EXT);
    editor.diskOpReadOnOpen = true;
}

#[no_mangle]
pub unsafe extern "C" fn rbFileSortName() {
    config.cfg_SortPriority = FILESORT_NAME;
    checkRadioButton(RB_CONFIG_FILESORT_NAME);
    editor.diskOpReadOnOpen = true;
}

unsafe fn set_window_size(flag: u8, button: u16) {
    if video.fullscreen {
        message(c"You can't change the window size while in fullscreen mode!");
        return;
    }
    config.windowFlags &= !(WINSIZE_AUTO | WINSIZE_1X | WINSIZE_2X | WINSIZE_3X | WINSIZE_4X) | flag;
    config.windowFlags |= flag;
    setWindowSizeFromConfig(UPDATE_RENDERER);
    checkRadioButton(button);
}

#[no_mangle]
pub unsafe extern "C" fn rbWinSizeAuto() {
    set_window_size(WINSIZE_AUTO, RB_CONFIG_WIN_SIZE_AUTO);
}

#[no_mangle]
pub unsafe extern "C" fn rbWinSize1x() {
    set_window_size(WINSIZE_1X, RB_CONFIG_WIN_SIZE_1X);
}

#[no_mangle]
pub unsafe extern "C" fn rbWinSize2x() {
    set_window_size(WINSIZE_2X, RB_CONFIG_WIN_SIZE_2X);
}

#[no_mangle]
pub unsafe extern "C" fn rbWinSize3x() {
    set_window_size(WINSIZE_3X, RB_CONFIG_WIN_SIZE_3X);
}

#[no_mangle]
pub unsafe extern "C" fn rbWinSize4x() {
    set_window_size(WINSIZE_4X, RB_CONFIG_WIN_SIZE_4X);
}

macro_rules! config_toggle {
    ($($name:ident => $field:ident),* $(,)?) => {$(
        #[no_mangle]
        pub unsafe extern "C" fn $name() {
            config.$field ^= 1;
        }
    )*};
}

config_toggle! {
    cbSampCutToBuff => smpCutToBuffer,
    cbPattCutToBuff => ptnCutToBuffer,
    cbKillNotesAtStop => killNotesOnStopPlay,
    cbFileOverwriteWarn => cfg_OverwriteWarning,
    cbMultiChanRec => multiRec,
    cbMultiChanKeyJazz => multiKeyJazz,
    cbMultiChanEdit => multiEdit,
    cbRecKeyOff => recRelease,
    cbQuantization => recQuant,
    cbChangePattLenInsDel => recTrueInsert,
    cbMIDIRecTransp => recMIDITransp,
    cbMIDIRecAllChn => recMIDIAllChn,
    cbMIDIRecVelocity => recMIDIVelocity,
    cbMIDIRecAftert => recMIDIAftert,
}

#[no_mangle]
pub unsafe extern "C" fn cbMIDIEnable() {
    write_volatile(addr_of_mut!(midi.enable), !read_volatile(addr_of!(midi.enable)));
}

/// Settings that only apply after a restart warn about it (unless turned off).
unsafe fn not_yet_applied_warning() {
    if config.dontShowAgainFlags & DONT_SHOW_NOT_YET_APPLIED_WARNING_FLAG == 0 {
        let text = c"This setting is not applied until you close and reopen the program.";
        okBox(0, c"System message".as_ptr(), text.as_ptr(), Some(configToggleNotYetAppliedWarning));
    }
}

#[no_mangle]
pub unsafe extern "C" fn cbVsyncOff() {
    config.windowFlags ^= FORCE_VSYNC_OFF;
    not_yet_applied_warning();
}

#[no_mangle]
pub unsafe extern "C" fn cbFullScreen() {
    config.windowFlags ^= START_IN_FULLSCR;
    not_yet_applied_warning();
}

#[no_mangle]
pub unsafe extern "C" fn cbPixelFilter() {
    config.windowFlags ^= PIXEL_FILTER;
    recreateTexture();
    if video.fullscreen {
        leaveFullscreen();
        enterFullscreen();
    }
}

#[no_mangle]
pub unsafe extern "C" fn cbStretchImage() {
    config.specialFlags2 ^= STRETCH_IMAGE;
    if video.fullscreen {
        leaveFullscreen();
        enterFullscreen();
    }
}

#[no_mangle]
pub unsafe extern "C" fn configQuantizeUp() {
    if config.recQuantRes <= 8 {
        config.recQuantRes = config.recQuantRes.wrapping_mul(2);
        drawQuantValue();
    }
}

#[no_mangle]
pub unsafe extern "C" fn configQuantizeDown() {
    if config.recQuantRes > 1 {
        config.recQuantRes /= 2;
        drawQuantValue();
    }
}

#[no_mangle]
pub unsafe extern "C" fn configMIDIChnUp() {
    let c = config.recMIDIChn.wrapping_add(1) as i32;
    config.recMIDIChn = (((c - 1) & 15) + 1) as i16;
    drawMIDIChanValue();
}

#[no_mangle]
pub unsafe extern "C" fn configMIDIChnDown() {
    let c = config.recMIDIChn.wrapping_sub(1);
    config.recMIDIChn = ((((c.wrapping_sub(1)) as u16) & 15) + 1) as i16;
    drawMIDIChanValue();
}

#[no_mangle]
pub unsafe extern "C" fn configMIDITransUp() {
    if config.recMIDITranspVal < 72 {
        config.recMIDITranspVal += 1;
        drawMIDITransp();
    }
}

#[no_mangle]
pub unsafe extern "C" fn configMIDITransDown() {
    if config.recMIDITranspVal > -72 {
        config.recMIDITranspVal -= 1;
        drawMIDITransp();
    }
}

#[no_mangle]
pub unsafe extern "C" fn configMIDISensDown() {
    scrollBarScrollLeft(SB_MIDI_SENS, 1);
}

#[no_mangle]
pub unsafe extern "C" fn configMIDISensUp() {
    scrollBarScrollRight(SB_MIDI_SENS, 1);
}

#[no_mangle]
pub unsafe extern "C" fn sbMIDISens(pos: u32) {
    if config.recMIDIVolSens != pos as i16 {
        config.recMIDIVolSens = pos as i16;
        drawMIDISens();
    }
}

#[no_mangle]
pub unsafe extern "C" fn sbAmp(pos: u32) {
    // (int8_t)pos + 1, as in the C
    let amp = (pos as i8 as i32 + 1) as i16;
    if config.boostLevel != amp {
        config.boostLevel = amp;
        setAudioAmp(config.boostLevel, config.masterVol, config.specialFlags & BITDEPTH_32 != 0);
        configDrawAmp();
        updateWavRendererSettings();
    }
}

#[no_mangle]
pub unsafe extern "C" fn configAmpDown() {
    scrollBarScrollLeft(SB_AMP_SCROLL, 1);
}

#[no_mangle]
pub unsafe extern "C" fn configAmpUp() {
    scrollBarScrollRight(SB_AMP_SCROLL, 1);
}

#[no_mangle]
pub unsafe extern "C" fn sbMasterVol(pos: u32) {
    if config.masterVol != pos as i16 {
        config.masterVol = pos as i16;
        setAudioAmp(config.boostLevel, config.masterVol, config.specialFlags & BITDEPTH_32 != 0);
        configDrawMasterVol();
    }
}

#[no_mangle]
pub unsafe extern "C" fn configMasterVolDown() {
    scrollBarScrollLeft(SB_MASTERVOL_SCROLL, 1);
}

#[no_mangle]
pub unsafe extern "C" fn configMasterVolUp() {
    scrollBarScrollRight(SB_MASTERVOL_SCROLL, 1);
}

#[cfg(all(test, ft2_ref_config))]
#[path = "ft2_config_ref_tests.rs"]
mod ref_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_and_crypto() {
        assert_eq!(std::mem::size_of::<Config>(), CONFIG_FILE_SIZE);
        let mut b = [0u8; CONFIG_FILE_SIZE];
        xorConfigBuffer(&mut b);
        assert_eq!(&b[..4], &[0, 7, 14, 21]);
        xorConfigBuffer(&mut b);
        assert!(b.iter().all(|&x| x == 0));
        assert_eq!(calcChecksum(&[]), 0);
        assert_eq!(calcChecksum(&[1]), 3); // ((0|1)+1)^1
    }
}
