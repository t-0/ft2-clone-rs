//! Keyboard handling (port of `ft2_keyboard.c`): the key down/up handlers
//! (dialogs, Nibbles, text editing, note keys and pattern editing via
//! ft2_edit.rs, then the shortcut keys: instrument banks, numpad, function
//! keys, transposing, cut/copy/paste, screen switching, macros, master
//! volume, row movement), the modifier state and the note key table.

#![allow(non_snake_case, non_upper_case_globals, dead_code, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::c_int;

use crate::ft2_about::{hideAboutScreen, showAboutScreen};
use crate::ft2_audio::{audio, lockAudio, lockMixerCallback, setAudioAmp, unlockAudio, unlockMixerCallback};
use crate::ft2_config::{
    config, hideConfigScreen, showConfigScreen, BITDEPTH_32, CONFIG_SCREEN_AUDIO, RB_CONFIG_AUDIO, RB_CONFIG_LAYOUT,
    RB_CONFIG_MIDI_INPUT, RB_CONFIG_MISCELLANEOUS,
};
use crate::ft2_diskop::{diskOpGoParent, hideDiskOpScreen, showDiskOpScreen};
use crate::ft2_edit::*;
use crate::ft2_help::{hideHelpScreen, showHelpScreen};
use crate::ft2_inst_ed::{hideInstEditor, hideInstEditorExt, showInstEditor, showInstEditorExt, updateNewInstrument};
use crate::ft2_mouse::{mouse, setMouseMode, MOUSE_MODE_NORMAL};
use crate::ft2_nibbles::{hideNibblesScreen, nibblesKeyAdministrator, showNibblesScreen, testNibblesCheatCodes};
use crate::ft2_pattern_ed::*;
use crate::ft2_replayer::{
    decCurIns, decSongPos, freeInstr, incCurIns, incSongPos, instr, patternNumRows, playMode, setSongModifiedFlag, song,
    songPlaying, startPlaying, stopPlaying, NOTE_OFF, PLAYMODE_EDIT, PLAYMODE_IDLE, PLAYMODE_PATT, PLAYMODE_RECPATT,
    PLAYMODE_SONG,
};
use crate::ft2_sample_ed::{
    clearSample, hideSampleEditor, hideSampleEditorExt, rangeAll, sampCopy, sampCrop, sampCut, sampPaste, showRange,
    showSampleEditor, showSampleEditorExt, zoomOut,
};
use crate::ft2_structs::{cursor, editor, ui};
use crate::ft2_trim::{hideTrimScreen, showTrimScreen};
use crate::ft2_video::{resetFPSCounter, toggleFullscreen, video};
use crate::ft2_wav_renderer::hideWavRenderer;
use crate::widgets::gui::{showBottomScreen, showTopScreen, DONT_RESTORE_SCREENS};
use crate::widgets::radiobuttons::checkRadioButton;
use crate::widgets::sysreqs::{okBox, quitBox};
use crate::widgets::textboxes::handleTextEditControl;

/// `keyb_t` (ft2_keyboard.h)
#[repr(C)]
pub struct Keyb {
    pub keyRepeat: u8,
    pub keyPressed: u8,
    pub ignoreCurrKeyUp: bool,
    pub ignoreTextEditKey: bool,
    pub ignoreNoteEnterKey: bool,
    pub numPadPlusPressed: bool,
    pub keyModifierDown: bool,
    pub leftCommandPressed: bool,
    pub leftWinKeyDown: bool,
    pub leftShiftPressed: bool,
    pub leftCtrlPressed: bool,
    pub leftAltPressed: bool,
}

#[no_mangle]
pub static mut keyb: Keyb = Keyb {
    keyRepeat: 0,
    keyPressed: 0,
    ignoreCurrKeyUp: false,
    ignoreTextEditKey: false,
    ignoreNoteEnterKey: false,
    numPadPlusPressed: false,
    keyModifierDown: false,
    leftCommandPressed: false,
    leftWinKeyDown: false,
    leftShiftPressed: false,
    leftCtrlPressed: false,
    leftAltPressed: false,
};

// SDL2 key codes, scan codes and modifiers (SDL_keycode.h, SDL_scancode.h)
pub const SDLK_RETURN: i32 = 13;
pub const SDLK_ESCAPE: i32 = 27;
pub const SDLK_BACKSPACE: i32 = 8;
pub const SDLK_DELETE: i32 = 127;
pub const SDLK_a: i32 = b'a' as i32;
pub const SDLK_c: i32 = b'c' as i32;
pub const SDLK_v: i32 = b'v' as i32;
pub const SDLK_x: i32 = b'x' as i32;
pub const SDLK_HOME: i32 = 0x4000_004A;
pub const SDLK_END: i32 = 0x4000_004D;
pub const SDLK_RIGHT: i32 = 0x4000_004F;
pub const SDLK_LEFT: i32 = 0x4000_0050;
pub const SDLK_KP_ENTER: i32 = 0x4000_0058;
pub const SDL_SCANCODE_B: i32 = 5;
pub const SDL_SCANCODE_SLASH: i32 = 56;
pub const SDL_SCANCODE_CAPSLOCK: i32 = 57;
pub const SDL_SCANCODE_NONUSBACKSLASH: i32 = 100;
pub const SDL_SCANCODE_KP_PLUS: i32 = 87;
pub const SDL_SCANCODE_ESCAPE: i32 = 41;
pub const SDL_SCANCODE_NUMLOCKCLEAR: i32 = 83;
pub const SDL_SCANCODE_KP_DIVIDE: i32 = 84;
pub const SDL_SCANCODE_KP_MULTIPLY: i32 = 85;
pub const SDL_SCANCODE_KP_MINUS: i32 = 86;
pub const SDL_SCANCODE_KP_ENTER: i32 = 88;
pub const SDL_SCANCODE_KP_PERIOD: i32 = 99;
pub const SDL_SCANCODE_KP_0: i32 = 98;
pub const SDL_SCANCODE_KP_1: i32 = 89;
pub const SDL_SCANCODE_KP_2: i32 = 90;
pub const SDL_SCANCODE_KP_3: i32 = 91;
pub const SDL_SCANCODE_KP_4: i32 = 92;
pub const SDL_SCANCODE_KP_5: i32 = 93;
pub const SDL_SCANCODE_KP_6: i32 = 94;
pub const SDL_SCANCODE_KP_7: i32 = 95;
pub const SDL_SCANCODE_KP_8: i32 = 96;
pub const SDL_SCANCODE_GRAVE: i32 = 53;
pub const SDLK_UNKNOWN: i32 = 0x0;
pub const SDLK_RSHIFT: i32 = 0x400000E5;
pub const SDLK_RGUI: i32 = 0x400000E7;
pub const SDLK_RCTRL: i32 = 0x400000E4;
pub const SDLK_MODE: i32 = 0x40000101;
pub const SDLK_RALT: i32 = 0x400000E6;
pub const SDLK_SPACE: i32 = 0x20;
pub const SDLK_TAB: i32 = 0x9;
pub const SDLK_F1: i32 = 0x4000003A;
pub const SDLK_F2: i32 = 0x4000003B;
pub const SDLK_F3: i32 = 0x4000003C;
pub const SDLK_F4: i32 = 0x4000003D;
pub const SDLK_F5: i32 = 0x4000003E;
pub const SDLK_F6: i32 = 0x4000003F;
pub const SDLK_F7: i32 = 0x40000040;
pub const SDLK_F8: i32 = 0x40000041;
pub const SDLK_F9: i32 = 0x40000042;
pub const SDLK_F10: i32 = 0x40000043;
pub const SDLK_F11: i32 = 0x40000044;
pub const SDLK_F12: i32 = 0x40000045;
pub const SDLK_INSERT: i32 = 0x40000049;
pub const SDLK_UP: i32 = 0x40000052;
pub const SDLK_DOWN: i32 = 0x40000051;
pub const SDLK_PAGEUP: i32 = 0x4000004B;
pub const SDLK_PAGEDOWN: i32 = 0x4000004E;
pub const SDLK_b: i32 = 0x62;
pub const SDLK_d: i32 = 0x64;
pub const SDLK_e: i32 = 0x65;
pub const SDLK_f: i32 = 0x66;
pub const SDLK_g: i32 = 0x67;
pub const SDLK_h: i32 = 0x68;
pub const SDLK_i: i32 = 0x69;
pub const SDLK_j: i32 = 0x6A;
pub const SDLK_k: i32 = 0x6B;
pub const SDLK_m: i32 = 0x6D;
pub const SDLK_n: i32 = 0x6E;
pub const SDLK_p: i32 = 0x70;
pub const SDLK_q: i32 = 0x71;
pub const SDLK_r: i32 = 0x72;
pub const SDLK_s: i32 = 0x73;
pub const SDLK_t: i32 = 0x74;
pub const SDLK_u: i32 = 0x75;
pub const SDLK_w: i32 = 0x77;
pub const SDLK_y: i32 = 0x79;
pub const SDLK_z: i32 = 0x7A;
pub const SDLK_0: i32 = 0x30;
pub const SDLK_1: i32 = 0x31;
pub const SDLK_2: i32 = 0x32;
pub const SDLK_3: i32 = 0x33;
pub const SDLK_4: i32 = 0x34;
pub const SDLK_5: i32 = 0x35;
pub const SDLK_6: i32 = 0x36;
pub const SDLK_7: i32 = 0x37;
pub const SDLK_8: i32 = 0x38;
pub const SDLK_9: i32 = 0x39;
pub const KMOD_LSHIFT: u32 = 0x1;
pub const KMOD_LCTRL: u32 = 0x40;
pub const KMOD_LALT: u32 = 0x100;
pub const KMOD_LGUI: u32 = 0x400;

const CURSOR_NOTE: i8 = 0;

extern "C" {
    fn SDL_GetModState() -> u32;
}

/// Keys (USB usage page standard) to FT2 notes look-up table
const scancodeKey2Note: [u8; 52] = [
    0x08, 0x05, 0x04, 0x11, 0x00, 0x07, 0x09, 0x19, 0x0B, 0x00, 0x0E, 0x0C, 0x0A, 0x1B, 0x1D, 0x0D, 0x12, 0x02, 0x14, 0x18,
    0x06, 0x0F, 0x03, 0x16, 0x01, 0x00, 0x0E, 0x10, 0x00, 0x13, 0x15, 0x17, 0x00, 0x1A, 0x1C, 0x22, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x1F, 0x1E, 0x20, 0x13, 0x00, 0x10, 0x00, 0x00, 0x0D, 0x0F, 0x11,
];

#[no_mangle]
pub unsafe extern "C" fn scancodeKeyToNote(scancode: c_int) -> i8 {
    if scancode == SDL_SCANCODE_CAPSLOCK || scancode == SDL_SCANCODE_NONUSBACKSLASH {
        return NOTE_OFF as i8;
    }

    // translate key to note
    let note = if (SDL_SCANCODE_B..=SDL_SCANCODE_SLASH).contains(&scancode) {
        scancodeKey2Note[(scancode - SDL_SCANCODE_B) as usize]
    } else {
        0
    };

    if note == 0 {
        return -1; // not a note key, do further key handling
    }

    (note as i32 + editor.curOctave as i32 * 12) as i8
}

#[no_mangle]
pub unsafe extern "C" fn readKeyModifiers() {
    let modState = SDL_GetModState();

    keyb.leftCtrlPressed = modState & KMOD_LCTRL != 0;
    keyb.leftAltPressed = modState & KMOD_LALT != 0;
    keyb.leftShiftPressed = modState & KMOD_LSHIFT != 0;
    #[cfg(target_os = "macos")]
    {
        keyb.leftCommandPressed = modState & KMOD_LGUI != 0;
    }
    keyb.keyModifierDown = modState & (KMOD_LSHIFT | KMOD_LCTRL | KMOD_LALT | KMOD_LGUI) != 0;

    #[cfg(windows)]
    {
        keyb.leftWinKeyDown = modState & KMOD_LGUI != 0;
    }
}

#[no_mangle]
pub unsafe extern "C" fn keyUpHandler(scancode: c_int, keycode: i32) {
    if editor.editTextFlag || ui.sysReqShown {
        return; // kludge: don't handle key up! (XXX: Is this hack really needed anymore?)
    }

    // kludge for enter/return during text editing (could cause note trigger)
    if keycode == SDLK_RETURN {
        keyb.ignoreNoteEnterKey = false;
    }

    // Yet another kludge for not leaving a ghost key-up event after an
    // inputBox/okBox was exited with a key press. They could be picked up as
    // note release events.
    if keyb.ignoreCurrKeyUp {
        keyb.ignoreCurrKeyUp = false;
        return;
    }

    if cursor.object == CURSOR_NOTE && !keyb.keyModifierDown {
        testNoteKeysRelease(scancode);
    }

    if scancode == SDL_SCANCODE_KP_PLUS {
        keyb.numPadPlusPressed = false;
    }

    keyb.keyRepeat = 0;
}

#[no_mangle]
pub unsafe extern "C" fn keyDownHandler(scancode: c_int, keycode: i32, keyWasRepeated: bool) {
    if keycode == SDLK_UNKNOWN {
        return;
    }

    // revert "delete/rename" mouse modes (disk op.)
    if mouse.mode != MOUSE_MODE_NORMAL {
        setMouseMode(MOUSE_MODE_NORMAL as u8);
    }

    if ui.sysReqShown {
        if keycode == SDLK_RETURN {
            ui.sysReqEnterPressed = true;
        } else if keycode == SDLK_ESCAPE {
            ui.sysReqShown = false;
        }
        return;
    }

    if testNibblesCheatCodes(keycode) {
        return; // current key (+ modifiers) matches nibbles cheat code sequence, ignore current key here
    }

    if keyWasRepeated && (editor.NI_Play || keyb.keyRepeat == 0) {
        return; // do NOT repeat keys in Nibbles or if keyRepeat is disabled
    }

    if scancode != SDL_SCANCODE_ESCAPE {
        keyb.keyRepeat = 1;
    }

    // handle certain keys (home/end/left/right etc) when editing text
    if editor.editTextFlag {
        handleTextEditControl(keycode);
        return;
    }

    if editor.NI_Play {
        nibblesKeyAdministrator(scancode);
        return;
    }

    if keycode == SDLK_ESCAPE {
        if quitBox(false) == 1 {
            editor.throwExit = true;
        }
        return;
    }

    if scancode == SDL_SCANCODE_KP_PLUS {
        keyb.numPadPlusPressed = true;
    }

    if handleEditKeys(keycode, scancode) {
        return;
    }

    if keyb.keyModifierDown && checkModifiedKeys(keycode) {
        return;
    }

    handleKeys(keycode, scancode); // no pattern editing, do general key handling
}

/// Instrument bank `n` (1..8, or 9..16 when the banks are swapped).
unsafe fn setInstrBank(n: u8) {
    let n = if editor.instrBankSwapped { n + 8 } else { n };
    match n {
        1 => pbSetInstrBank1(),
        2 => pbSetInstrBank2(),
        3 => pbSetInstrBank3(),
        4 => pbSetInstrBank4(),
        5 => pbSetInstrBank5(),
        6 => pbSetInstrBank6(),
        7 => pbSetInstrBank7(),
        8 => pbSetInstrBank8(),
        9 => pbSetInstrBank9(),
        10 => pbSetInstrBank10(),
        11 => pbSetInstrBank11(),
        12 => pbSetInstrBank12(),
        13 => pbSetInstrBank13(),
        14 => pbSetInstrBank14(),
        15 => pbSetInstrBank15(),
        _ => pbSetInstrBank16(),
    }
}

/// Numpad Ctrl+minus/plus: master volume down/up by 16 (non-FT2 feature).
unsafe fn changeMasterVolume(delta: i16) {
    config.masterVol = if delta < 0 {
        if config.masterVol >= 16 { config.masterVol - 16 } else { 0 }
    } else if config.masterVol <= 256 - 16 {
        config.masterVol + 16
    } else {
        256
    };

    setAudioAmp(config.boostLevel, config.masterVol, config.specialFlags & BITDEPTH_32 != 0);
    if ui.configScreenShown && editor.currConfigScreen == CONFIG_SCREEN_AUDIO {
        showConfigScreen();
    }
}

/// Moves the song row (`f` from the current one), with the audio locked.
unsafe fn setSongRow(f: impl FnOnce(i16) -> i16) {
    let audioWasntLocked = !audio.locked;
    if audioWasntLocked {
        lockAudio();
    }

    song.row = f(song.row);
    if !songPlaying {
        editor.row = song.row as u8 as i16;
        ui.updatePatternEditor = true;
    }

    if audioWasntLocked {
        unlockAudio();
    }
}

/// F9..F12: jump to stored row `i`.
unsafe fn jumpToStoredRow(i: usize) {
    lockAudio();

    song.row = editor.ptnJumpPos[i] as i16;
    if song.row >= song.currNumRows {
        song.row = song.currNumRows - 1;
    }

    if !songPlaying {
        editor.row = song.row as u8 as i16;
        ui.updatePatternEditor = true;
    }

    unlockAudio();
}

/// The modifier-selected function of F1..F8 (shift: track, ctrl: pattern,
/// alt: block), else the octave.
unsafe fn functionKey(track: unsafe extern "C" fn(), patt: unsafe extern "C" fn(), block: unsafe extern "C" fn(), octave: u8) {
    if keyb.leftShiftPressed {
        track();
    } else if keyb.leftCtrlPressed {
        patt();
    } else if keyb.leftAltPressed {
        block();
    } else {
        editor.curOctave = octave;
    }
}

unsafe fn handleKeys(keycode: i32, scanKey: c_int) {
    // if we're holding numpad plus but not pressing bank keys, don't check any other key
    if keyb.numPadPlusPressed
        && !keyb.leftCtrlPressed
        && scanKey != SDL_SCANCODE_NUMLOCKCLEAR
        && scanKey != SDL_SCANCODE_KP_DIVIDE
        && scanKey != SDL_SCANCODE_KP_MULTIPLY
        && scanKey != SDL_SCANCODE_KP_MINUS
    {
        return;
    }

    // handle scankeys (actual key on keyboard, using US keyb. layout)
    let bankOffset = if keyb.numPadPlusPressed { 4 } else { 0 };
    match scanKey {
        SDL_SCANCODE_KP_ENTER => {
            pbSwapInstrBank();
            return;
        }
        SDL_SCANCODE_NUMLOCKCLEAR => {
            setInstrBank(1 + bankOffset);
            return;
        }
        SDL_SCANCODE_KP_DIVIDE => {
            setInstrBank(2 + bankOffset);
            return;
        }
        SDL_SCANCODE_KP_MULTIPLY => {
            setInstrBank(3 + bankOffset);
            return;
        }
        SDL_SCANCODE_KP_MINUS => {
            if keyb.leftCtrlPressed {
                // non-FT2 feature: Decrease master volume by 16
                changeMasterVolume(-16);
            } else {
                setInstrBank(4 + bankOffset);
            }
            return;
        }
        SDL_SCANCODE_KP_PLUS => {
            if keyb.leftCtrlPressed {
                // non-FT2 feature: Increase master volume by 16
                changeMasterVolume(16);
            }
            return;
        }
        SDL_SCANCODE_KP_PERIOD => {
            if editor.curInstr > 0 {
                if keyb.leftShiftPressed {
                    // this only triggers if num lock is off. Probably an SDL bug...
                    clearSample();
                } else {
                    if instr[editor.curInstr as usize].is_null() {
                        return;
                    }

                    if okBox(1, c"System request".as_ptr(), c"Clear instrument?".as_ptr(), None) == 1 {
                        freeInstr(editor.curInstr as i32);
                        song.instrName[editor.curInstr as usize] = [0; 23];
                        updateNewInstrument();
                        setSongModifiedFlag();
                    }
                }
            }
            return;
        }
        SDL_SCANCODE_KP_0 => {
            setNewInstr(0);
            return;
        }
        SDL_SCANCODE_KP_1..=SDL_SCANCODE_KP_8 => {
            setNewInstr(editor.instrBankOffset as i16 + (scanKey - SDL_SCANCODE_KP_1 + 1) as i16);
            return;
        }
        SDL_SCANCODE_GRAVE => {
            // "key below esc"
            if keyb.leftShiftPressed {
                // decrease edit skip
                editor.editRowSkip = if editor.editRowSkip == 0 { 16 } else { editor.editRowSkip - 1 };
            } else {
                // increase edit skip
                editor.editRowSkip = if editor.editRowSkip == 16 { 0 } else { editor.editRowSkip + 1 };
            }

            if !ui.nibblesShown
                && !ui.configScreenShown
                && !ui.aboutScreenShown
                && !ui.diskOpShown
                && !ui.helpScreenShown
                && !ui.extendedPatternEditor
            {
                drawIDAdd();
            }
            return;
        }
        _ => {}
    }

    // no normal key (keycode) pressed (XXX: shouldn't happen..?)
    if keycode == SDLK_UNKNOWN {
        return;
    }

    // handle normal keys (keycodes - affected by keyb. layout in OS)
    match keycode {
        SDLK_DELETE => {
            // non-FT2 addition
            if ui.sampleEditorShown {
                sampCut();
            }
        }

        // EDIT/PLAY KEYS

        // record pattern
        SDLK_RSHIFT => startPlaying(PLAYMODE_RECPATT, 0),

        // play song
        SDLK_RCTRL => startPlaying(PLAYMODE_SONG, 0),
        #[cfg(target_os = "macos")]
        SDLK_RGUI => startPlaying(PLAYMODE_SONG, 0), // for Apple keyboards

        // play pattern
        SDLK_MODE | SDLK_RALT => {
            // (Alt Gr is SDLK_MODE on some keyboards/layouts)
            if !keyb.leftCtrlPressed {
                // kludge for Mac (toggle fullscreen)
                startPlaying(PLAYMODE_PATT, 0);
            }
        }

        SDLK_SPACE => {
            if playMode == PLAYMODE_IDLE {
                lockMixerCallback();
                editor.keyOnTab = [0; 32];
                playMode = PLAYMODE_EDIT;
                ui.updatePosSections = true; // for updating mode text
                unlockMixerCallback();
            } else {
                stopPlaying();
            }
        }

        SDLK_TAB => {
            if keyb.leftShiftPressed {
                cursorTabLeft();
            } else {
                cursorTabRight();
            }
        }

        SDLK_LEFT => cursorLeft(),
        SDLK_RIGHT => cursorRight(),

        // function Keys (F1..F12)
        SDLK_F1 => functionKey(trackTranspAllInsDn, pattTranspAllInsDn, blockTranspAllInsDn, 0),
        SDLK_F2 => functionKey(trackTranspAllInsUp, pattTranspAllInsUp, blockTranspAllInsUp, 1),
        SDLK_F3 => functionKey(cutTrack, cutPattern, cutBlock, 2),
        SDLK_F4 => functionKey(copyTrack, copyPattern, copyBlock, 3),
        SDLK_F5 => functionKey(pasteTrack, pastePattern, pasteBlock, 4),
        SDLK_F6 => editor.curOctave = 5,
        SDLK_F7 => functionKey(trackTranspCurInsDn, pattTranspCurInsDn, blockTranspCurInsDn, 6),
        // (octave 6 too: F1..F7 select the octave)
        SDLK_F8 => functionKey(trackTranspCurInsUp, pattTranspCurInsUp, blockTranspCurInsUp, 6),
        SDLK_F9 => jumpToStoredRow(0),
        SDLK_F10 => jumpToStoredRow(1),
        SDLK_F11 => jumpToStoredRow(2),
        SDLK_F12 => jumpToStoredRow(3),

        // PATTERN EDITOR POSITION KEYS
        SDLK_INSERT => {
            if keyb.leftShiftPressed {
                insertPatternLine();
            } else {
                insertPatternNote();
            }
        }

        SDLK_BACKSPACE => {
            if ui.diskOpShown {
                diskOpGoParent();
            } else if keyb.leftShiftPressed {
                deletePatternLine();
            } else {
                deletePatternNote();
            }
        }

        SDLK_UP => {
            if keyb.leftShiftPressed {
                decCurIns();
            } else if keyb.leftAltPressed {
                keybPattMarkUp();
            } else {
                rowOneUpWrap();
            }
        }

        SDLK_DOWN => {
            if keyb.leftShiftPressed {
                incCurIns();
            } else if keyb.leftAltPressed {
                keybPattMarkDown();
            } else {
                rowOneDownWrap();
            }
        }

        SDLK_PAGEUP => setSongRow(|row| (row - 16).max(0)),
        SDLK_PAGEDOWN => setSongRow(|row| {
            let row = row + 16;
            if row >= song.currNumRows {
                song.currNumRows - 1
            } else {
                row
            }
        }),
        SDLK_HOME => setSongRow(|_| 0),
        SDLK_END => setSongRow(|_| song.currNumRows - 1),

        _ => {}
    }
}

/// Jumps to channel `ch` (the Alt+letter keys).
unsafe fn altJump(ch: u8) -> bool {
    if keyb.leftAltPressed {
        jumpToChannel(ch);
        return true;
    }
    false
}

/// Hides the screens that the Ctrl+E/Ctrl+M extensions replace.
unsafe fn hideExtensionScreens() {
    if ui.aboutScreenShown {
        hideAboutScreen();
    }
    if ui.configScreenShown {
        hideConfigScreen();
    }
    if ui.helpScreenShown {
        hideHelpScreen();
    }
    if ui.nibblesShown {
        hideNibblesScreen();
    }
}

/// Alt+digit: write (shift) or read macro slot `slot`.
unsafe fn macroSlot(slot: u8) -> bool {
    if keyb.leftAltPressed {
        if keyb.leftShiftPressed {
            writeToMacroSlot(slot);
        } else {
            writeFromMacroSlot(slot);
        }
        return true;
    }
    false
}

/// Ctrl+digit: config screen `screen`.
unsafe fn configScreen(screen: u8, rb: u16) {
    editor.currConfigScreen = screen;
    showConfigScreen();
    checkRadioButton(rb);
}

/// Ctrl+F9..F12: play from stored row `i`; Shift: store the row.
unsafe fn storedRowKey(i: usize) -> bool {
    if keyb.leftCtrlPressed {
        startPlaying(PLAYMODE_PATT, editor.ptnJumpPos[i] as i16);
        return true;
    } else if keyb.leftShiftPressed {
        editor.ptnJumpPos[i] = editor.row as u8;
        return true;
    }
    false
}

/// The Cmd key (macOS) as an alternative to Alt/Ctrl for some shortcuts.
#[inline]
unsafe fn commandPressed() -> bool {
    cfg!(target_os = "macos") && keyb.leftCommandPressed
}

unsafe fn checkModifiedKeys(keycode: i32) -> bool {
    match keycode {
        SDLK_KP_ENTER | SDLK_RETURN => {
            if keyb.leftAltPressed && !keyb.leftCtrlPressed {
                toggleFullscreen();
                return true;
            } else if keyb.leftCommandPressed || keyb.leftCtrlPressed {
                if keyb.leftShiftPressed {
                    insertPatternLine();
                } else {
                    insertPatternNote();
                }
            }
        }

        SDLK_F9 => return storedRowKey(0),
        SDLK_F10 => return storedRowKey(1),
        SDLK_F11 => return storedRowKey(2),
        SDLK_F12 => return storedRowKey(3),

        SDLK_a => {
            if ui.sampleEditorShown {
                if keyb.leftCtrlPressed || keyb.leftAltPressed || commandPressed() {
                    rangeAll();
                    return true;
                }
            } else if keyb.leftCtrlPressed {
                showAdvEdit();
                return true;
            } else if keyb.leftAltPressed {
                jumpToChannel(8);
                return true;
            }
        }

        SDLK_b => {
            if keyb.leftCtrlPressed {
                if !ui.aboutScreenShown {
                    showAboutScreen();
                }
                return true;
            }
        }

        SDLK_c => {
            if keyb.leftAltPressed || commandPressed() {
                if ui.sampleEditorShown {
                    sampCopy();
                } else {
                    // mark current track (non-FT2 feature)
                    pattMark.markX1 = cursor.ch as i16;
                    pattMark.markX2 = pattMark.markX1;
                    pattMark.markY1 = 0;
                    pattMark.markY2 = patternNumRows[editor.editPattern as usize];

                    ui.updatePatternEditor = true;
                }
                return true;
            } else if keyb.leftCtrlPressed {
                if ui.sampleEditorShown {
                    sampCopy();
                } else {
                    showConfigScreen();
                }
                return true;
            }
        }

        SDLK_d => {
            if altJump(10) {
                return true;
            } else if keyb.leftCtrlPressed {
                if !ui.diskOpShown {
                    showDiskOpScreen();
                }
                return true;
            }
        }

        SDLK_e => {
            if altJump(2) {
                return true;
            } else if keyb.leftCtrlPressed {
                hideExtensionScreens();
                showSampleEditorExt();
                return true;
            }
        }

        SDLK_f => {
            if cfg!(target_os = "macos") && keyb.leftCommandPressed && keyb.leftCtrlPressed {
                toggleFullscreen();
                return true;
            } else if keyb.leftShiftPressed && keyb.leftCtrlPressed {
                resetFPSCounter();
                video.showFPSCounter ^= true;
                if !video.showFPSCounter {
                    if ui.extendedPatternEditor {
                        // yet another kludge...
                        exitPatternEditorExtended();
                    }
                    showTopScreen(DONT_RESTORE_SCREENS);
                }
            } else if altJump(11) {
                return true;
            }
        }

        SDLK_g => return altJump(12),

        SDLK_h => {
            if altJump(13) {
                return true;
            } else if keyb.leftCtrlPressed {
                showHelpScreen();
                return true;
            }
        }

        SDLK_i => {
            if altJump(7) {
                return true;
            } else if keyb.leftCtrlPressed {
                showInstEditor();
                return true;
            }
        }

        SDLK_j => return altJump(14),
        SDLK_k => return altJump(15),

        SDLK_m => {
            if keyb.leftCtrlPressed {
                hideExtensionScreens();
                showInstEditorExt();
                return true;
            }
        }

        SDLK_n => {
            if keyb.leftCtrlPressed {
                showNibblesScreen();
                return true;
            }
        }

        SDLK_p => {
            if keyb.leftCtrlPressed {
                if !ui.patternEditorShown {
                    if ui.sampleEditorShown {
                        hideSampleEditor();
                    }
                    if ui.sampleEditorExtShown {
                        hideSampleEditorExt();
                    }
                    if ui.instEditorShown {
                        hideInstEditor();
                    }

                    showPatternEditor();
                }
                return true;
            }
        }

        SDLK_q => return altJump(0),

        SDLK_r => {
            if keyb.leftAltPressed {
                if ui.sampleEditorShown {
                    sampCrop();
                } else {
                    jumpToChannel(3);
                }
                return true;
            } else if keyb.leftCtrlPressed {
                showTrimScreen();
                return true;
            }
        }

        SDLK_s => {
            if keyb.leftAltPressed {
                if ui.sampleEditorShown {
                    showRange();
                } else {
                    jumpToChannel(9);
                }
                return true;
            } else if keyb.leftCtrlPressed {
                showSampleEditor();
                return true;
            }
        }

        SDLK_t => {
            if altJump(4) {
                return true;
            } else if keyb.leftCtrlPressed {
                showTranspose();
                return true;
            }
        }

        SDLK_u => return altJump(6),

        SDLK_v => {
            if keyb.leftAltPressed || commandPressed() {
                if ui.sampleEditorShown {
                    sampPaste();
                } else if !ui.instEditorShown {
                    scaleFadeVolumeBlock();
                }
                return true;
            } else if keyb.leftCtrlPressed {
                if ui.sampleEditorShown {
                    sampPaste();
                } else if !ui.instEditorShown {
                    scaleFadeVolumePattern();
                }
                return true;
            } else if keyb.leftShiftPressed {
                if !ui.sampleEditorShown && !ui.instEditorShown {
                    keyb.ignoreTextEditKey = true; // ignore key from first frame
                    scaleFadeVolumeTrack();
                }
                return true;
            }
        }

        SDLK_w => return altJump(1),

        SDLK_x => {
            if keyb.leftAltPressed || commandPressed() {
                if ui.sampleEditorShown {
                    sampCut();
                }
                return true;
            } else if keyb.leftCtrlPressed {
                if ui.extendedPatternEditor {
                    exitPatternEditorExtended();
                }

                if ui.sampleEditorShown {
                    hideSampleEditor();
                }
                if ui.sampleEditorExtShown {
                    hideSampleEditorExt();
                }
                if ui.instEditorShown {
                    hideInstEditor();
                }
                if ui.instEditorExtShown {
                    hideInstEditorExt();
                }
                if ui.transposeShown {
                    hideTranspose();
                }
                if ui.aboutScreenShown {
                    hideAboutScreen();
                }
                if ui.configScreenShown {
                    hideConfigScreen();
                }
                if ui.helpScreenShown {
                    hideHelpScreen();
                }
                if ui.nibblesShown {
                    hideNibblesScreen();
                }
                if ui.diskOpShown {
                    hideDiskOpScreen();
                }
                if ui.advEditShown {
                    hideAdvEdit();
                }
                if ui.wavRendererShown {
                    hideWavRenderer();
                }
                if ui.trimScreenShown {
                    hideTrimScreen();
                }

                showTopScreen(DONT_RESTORE_SCREENS);
                showBottomScreen();

                showPatternEditor();
                return true;
            }
        }

        SDLK_y => return altJump(5),

        SDLK_z => {
            if keyb.leftAltPressed {
                if ui.sampleEditorShown {
                    zoomOut();
                }
                return true;
            } else if keyb.leftCtrlPressed {
                togglePatternEditorExtended();
                return true;
            }
        }

        SDLK_1..=SDLK_9 | SDLK_0 => {
            // (the macro slots: 1..9, then 0 for 10)
            let slot = if keycode == SDLK_0 { 9 } else { (keycode - SDLK_1) as u8 };
            if macroSlot(slot) {
                return true;
            }
            if keyb.leftCtrlPressed {
                match keycode {
                    SDLK_1 => configScreen(0, RB_CONFIG_AUDIO),
                    SDLK_2 => configScreen(1, RB_CONFIG_LAYOUT),
                    SDLK_3 => configScreen(2, RB_CONFIG_MISCELLANEOUS),
                    SDLK_4 => configScreen(3, RB_CONFIG_MIDI_INPUT), // (HAS_MIDI)
                    _ => return false,
                }
                return true;
            }
        }

        SDLK_LEFT => {
            if keyb.leftShiftPressed {
                decSongPos();
                return true;
            } else if keyb.leftCtrlPressed {
                pbEditPattDown();
                return true;
            } else if keyb.leftAltPressed {
                keybPattMarkLeft();
                return true;
            }
        }

        SDLK_RIGHT => {
            if keyb.leftShiftPressed {
                incSongPos();
                return true;
            } else if keyb.leftCtrlPressed {
                pbEditPattUp();
                return true;
            } else if keyb.leftAltPressed {
                keybPattMarkRight();
                return true;
            }
        }

        _ => {}
    }

    false
}
