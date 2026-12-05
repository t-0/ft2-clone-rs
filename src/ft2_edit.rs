//! Pattern editing (port of `ft2_edit.c`): note/data entry from the
//! keyboard, recording (with quantization), macros, inserting and deleting
//! notes and lines, transposing, cut/copy/paste of tracks, patterns and
//! blocks with the copy/paste/transparency masks, instrument remapping and
//! volume scale-fading.
//!
//! Differences from the C (see C_BUGS.md):
//! - pasting used the copy mask; it now uses the paste mask (the "Paste
//!   mask" check boxes had no effect).
//! - recording a key release ("Rec. release") at the end of a pattern while
//!   the song plays wrote the note-off into the next pattern of the order
//!   list without allocating it (a crash if it was empty).
//! - the scale-fade dialog wrote its last factors with sprintf() into a
//!   33-byte buffer (overflow with large factors); scale-fade now redraws
//!   the pattern and marks the song as modified.
//! - remapping a block resumed the replayer twice instead of pausing it.

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, CStr};
use std::ptr::{addr_of, read_volatile};

use crate::ft2_pattern_ed::{allocatePattern, killPatternIfUnused};
use crate::ft2_config::config;
use crate::ft2_keyboard::{keyb, SDLK_DELETE};
use crate::ft2_midi::midi;
use crate::ft2_pattern_draw::pattMark;
use crate::ft2_replayer::{
    instr, pattern, patternNumRows, pauseMusic, playMode, playTone, resumeMusic, setPatternLen, setSongModifiedFlag,
    setSongPos, song, songPlaying, Note, MAX_CHANNELS, MAX_INST, MAX_PATTERNS, MAX_PATT_LEN, NOTE_OFF, PLAYMODE_EDIT,
    PLAYMODE_RECPATT, PLAYMODE_RECSONG, RESET_SONG_TICK,
};
use crate::ft2_structs::{cursor, editor, ui};
use crate::ft2_tables::{key2EfxTab, key2HexTab, key2VolTab};
use crate::widgets::sysreqs::{inputBox, okBox};
use crate::ft2_keyboard::scancodeKeyToNote;

// cursor objects (ft2_replayer.h)
const CURSOR_NOTE: i8 = 0;
const CURSOR_INST1: i8 = 1;
const CURSOR_INST2: i8 = 2;
const CURSOR_VOL1: i8 = 3;
const CURSOR_VOL2: i8 = 4;
const CURSOR_EFX0: i8 = 5;
const CURSOR_EFX1: i8 = 6;
const CURSOR_EFX2: i8 = 7;

// transpose modes (ft2_pattern_ed.h)
const TRANSP_TRACK: u8 = 0;
const TRANSP_PATT: u8 = 1;
const TRANSP_SONG: u8 = 2;
const TRANSP_BLOCK: u8 = 3;
const TRANSP_CUR_INSTRUMENT: bool = false;
const TRANSP_ALL_INSTRUMENTS: bool = true;

// SDL scancodes
const SDL_SCANCODE_1: c_int = 30;
const SDL_SCANCODE_0: c_int = 39;
const SDL_SCANCODE_RETURN: c_int = 40;
const SDL_SCANCODE_MINUS: c_int = 45;
const SDL_SCANCODE_EQUALS: c_int = 46;

const EMPTY_NOTE: Note = Note { note: 0, instr: 0, vol: 0, efx: 0, efxData: 0 };

extern "C" {
    // not ported yet
    fn atof(s: *const c_char) -> f64;
}

static mut dVolScaleFK1: f64 = 1.0;
static mut dVolScaleFK2: f64 = 1.0;

// for block cut/copy/paste
static mut blockCopied: bool = false;
static mut ptnBufLen: u16 = 0;
static mut trkBufLen: u16 = 0;
static mut markXSize: i32 = 0;
static mut markYSize: i32 = 0;
static mut blkCopyBuff: [Note; MAX_PATT_LEN * MAX_CHANNELS] = [EMPTY_NOTE; MAX_PATT_LEN * MAX_CHANNELS];
static mut ptnCopyBuff: [Note; MAX_PATT_LEN * MAX_CHANNELS] = [EMPTY_NOTE; MAX_PATT_LEN * MAX_CHANNELS];
static mut trackCopyBuff: [Note; MAX_PATT_LEN] = [EMPTY_NOTE; MAX_PATT_LEN];

// for recordNote()
const tickArr: [i8; 16] = [16, 8, 0, 4, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 1];

/* ------------------------------ helpers -------------------------------- */

/// The pattern being edited and the row (read with the replayer paused).
unsafe fn editPos() -> (u16, i16) {
    pauseMusic();
    let curPattern = read_volatile(addr_of!(editor.editPattern));
    let row = read_volatile(addr_of!(editor.row));
    resumeMusic();
    (curPattern, row)
}

/// The block mark (read with the replayer paused) and the pattern.
unsafe fn markPos() -> (u16, i32, i32, i32, i32) {
    pauseMusic();
    let curPattern = read_volatile(addr_of!(editor.editPattern));
    let m = read_volatile(addr_of!(pattMark));
    resumeMusic();
    (curPattern, m.markX1 as i32, m.markX2 as i32, m.markY1 as i32, m.markY2 as i32)
}

unsafe fn editMode() -> bool {
    ui.patternEditorShown && playMode == PLAYMODE_EDIT
}

unsafe fn recMode() -> bool {
    playMode == PLAYMODE_RECSONG || playMode == PLAYMODE_RECPATT
}

/// The note at `row`, `ch` of an allocated pattern.
#[inline]
unsafe fn noteAt(pattNum: u16, row: i32, ch: i32) -> *mut Note {
    pattern[pattNum as usize].offset((row as isize * MAX_CHANNELS as isize) + ch as isize)
}

/// In edit mode: the cursor moves down by the edit skip.
unsafe fn advanceRow(row: i16, numRows: i16) {
    if playMode == PLAYMODE_EDIT && numRows >= 1 {
        setSongPos(-1, ((row as i32 + editor.editRowSkip as i32) % numRows as i32) as i16, RESET_SONG_TICK);
    }
}

/// The block mark clipped to the song's channels and the pattern (the C's
/// clamps, including `markY2 = numRows - markY1`; the mark is normally kept
/// within the pattern by checkMarkLimits()). `None` without a mark.
fn clipMark(markX1: i32, markX2: i32, markY1: i32, markY2: i32, numChannels: i32, numRows: i32) -> Option<(i32, i32, i32, i32)> {
    if markY1 >= markY2 {
        return None;
    }

    let x1 = markX1.min(numChannels - 1);
    let mut x2 = markX2.min(numChannels - 1);
    if x2 < x1 {
        x2 = x1;
    }

    let mut y1 = markY1;
    let mut y2 = markY2;
    if y1 >= numRows {
        y1 = numRows - 1;
    }
    if y2 > numRows {
        y2 = numRows - y1;
    }

    Some((x1, x2, y1, y2))
}

/* ---------------------------- note entry ------------------------------- */

/// When the cursor is at the note slot.
unsafe fn testNoteKeys(scancode: c_int) -> bool {
    // kludge for using enter/return to exit text edit mode causing note trigger
    if scancode == SDL_SCANCODE_RETURN && keyb.ignoreNoteEnterKey {
        return false;
    }

    let noteNum = scancodeKeyToNote(scancode);
    if noteNum as u8 == NOTE_OFF {
        // inserts "note off" if editing song
        if editMode() || recMode() {
            let (curPattern, row) = editPos();

            if !allocatePattern(curPattern) {
                return true; // key pressed
            }

            (*noteAt(curPattern, row as i32, cursor.ch as i32)).note = NOTE_OFF;

            let numRows = patternNumRows[curPattern as usize] as u16;
            if playMode == PLAYMODE_EDIT && numRows >= 1 {
                setSongPos(-1, ((row as i32 + editor.editRowSkip as i32) % numRows as i32) as i16, RESET_SONG_TICK);
            }

            ui.updatePatternEditor = true;
            setSongModifiedFlag();
        }

        return true; // key pressed
    }

    if noteNum > 0 && noteNum <= 96 {
        recordNote(noteNum as u8, -1);
        return true; // note key pressed (and note triggered)
    }

    false // no note key pressed
}

/// When the cursor is at the note slot.
#[no_mangle]
pub unsafe extern "C" fn testNoteKeysRelease(scancode: c_int) {
    let noteNum = scancodeKeyToNote(scancode); // convert key scancode to note number
    if noteNum > 0 && noteNum <= 96 {
        recordNote(noteNum as u8, 0); // release note
    }
}

/// The table index of `keycode` (`None` if it isn't in the table).
fn keyIndex(table: &[i32], keycode: i32) -> Option<i32> {
    table.iter().position(|&k| k == keycode).map(|i| i as i32)
}

unsafe fn testEditKeys(scancode: c_int, keycode: i32) -> bool {
    let editmode = editMode();

    if cursor.object == CURSOR_NOTE {
        // the edit cursor is at the note slot
        if testNoteKeys(scancode) {
            keyb.keyRepeat = editmode as u8; // repeat keys only if in edit mode
            return true; // we jammed an instrument
        }

        return false; // no note key pressed, test other keys
    }

    if !editmode && !recMode() {
        return false; // we're not editing, test other keys
    }

    // convert key to slot data
    let i: i32 = if cursor.object == CURSOR_VOL1 {
        // volume column effect type (mixed keys)
        keyIndex(&key2VolTab, keycode).unwrap_or(
            // volume column key not found, let's try a hack for '-' and '+' keys first
            match scancode {
                SDL_SCANCODE_MINUS => 5,
                SDL_SCANCODE_EQUALS => 6,
                _ => -1, // invalid key for slot
            },
        )
    } else if cursor.object == CURSOR_EFX0 {
        // effect type (mixed keys)
        keyIndex(&key2EfxTab, keycode).unwrap_or(-1)
    } else {
        // all other slots (hex keys)
        keyIndex(&key2HexTab, keycode).unwrap_or(-1)
    };

    let (curPattern, row) = editPos();

    if i == -1 || !allocatePattern(curPattern) {
        return false; // no edit to be done
    }
    let i = i as u8;

    // insert slot data

    let p = &mut *noteAt(curPattern, row as i32, cursor.ch as i32);
    let modified = match cursor.object {
        CURSOR_INST1 => {
            let oldVal = p.instr;
            p.instr = (p.instr & 0x0F) | (i << 4);
            if p.instr as usize > MAX_INST {
                p.instr = MAX_INST as u8;
            }
            p.instr != oldVal
        }
        CURSOR_INST2 => {
            let oldVal = p.instr;
            p.instr = (p.instr & 0xF0) | i;
            p.instr != oldVal
        }
        CURSOR_VOL1 => {
            let oldVal = p.vol;
            p.vol = (p.vol & 0x0F) | ((i + 1) << 4);
            if (0x51..=0x5F).contains(&p.vol) {
                p.vol = 0x50;
            }
            p.vol != oldVal
        }
        CURSOR_VOL2 => {
            let oldVal = p.vol;
            if p.vol < 0x10 {
                p.vol = 0x10 + i;
            } else {
                p.vol = (p.vol & 0xF0) | i;
            }
            if (0x51..=0x5F).contains(&p.vol) {
                p.vol = 0x50;
            }
            p.vol != oldVal
        }
        CURSOR_EFX0 => {
            let oldVal = p.efx;
            p.efx = i;
            p.efx != oldVal
        }
        CURSOR_EFX1 => {
            let oldVal = p.efxData;
            p.efxData = (p.efxData & 0x0F) | (i << 4);
            p.efxData != oldVal
        }
        CURSOR_EFX2 => {
            let oldVal = p.efxData;
            p.efxData = (p.efxData & 0xF0) | i;
            p.efxData != oldVal
        }
        _ => false,
    };
    if modified {
        setSongModifiedFlag();
    }

    // increase row (only in edit mode)
    advanceRow(row, patternNumRows[curPattern as usize]);

    if i == 0 {
        // if we inserted a zero, check if pattern is empty
        killPatternIfUnused(curPattern);
    }

    ui.updatePatternEditor = true;
    true
}

/// The song position, pattern, row and tick a note recorded now goes to
/// (with quantization).
unsafe fn evaluateTimeStamp() -> (i16, i16, i16, i16) {
    let mut outSongPos = editor.songPos;
    let mut outPattern = editor.editPattern as i16;
    let mut outRow = editor.row;
    let speed = editor.speed as i32;
    let mut outTick = (speed - editor.tick as i32) as i16;

    // CLAMP(outTick, 0, speed-1)
    outTick = if outTick as i32 > speed - 1 { (speed - 1) as i16 } else { outTick.max(0) };

    // this is needed, but also breaks quantization on speed>15
    if outTick > 15 {
        outTick = 15;
    }

    let numRows = patternNumRows[outPattern as u16 as usize];

    if config.recQuant > 0 {
        if config.recQuantRes >= 16 {
            outTick += ((speed >> 1) + 1) as i16;
        } else {
            let r = tickArr[(config.recQuantRes - 1) as usize] as i16;
            let p = outRow & (r - 1);

            if p < (r >> 1) {
                outRow -= p;
            } else {
                outRow = (outRow + r) - p;
            }

            outTick = 0;
        }
    }

    if outTick as i32 > speed {
        outTick -= speed as i16;
        outRow += 1;
    }

    if outRow >= numRows {
        outRow = 0;

        if playMode == PLAYMODE_RECSONG {
            outSongPos += 1;
        }

        if outSongPos as i32 >= song.songLength as i32 {
            outSongPos = song.songLoopStart as i16;
        }

        outPattern = song.orders[outSongPos as u16 as usize] as i16;
    }

    (outSongPos, outPattern, outRow, outTick)
}

/// Plays/records a note (`vol` -1: default volume, 0: key released).
/// Directly ported from the original FT2 code - what a mess, but it works...
#[no_mangle]
pub unsafe extern "C" fn recordNote(noteNum: u8, mut vol: i8) {
    let oldRow = editor.row;

    let (mut songPos, mut pattNum, mut row, tick) = if songPlaying {
        // row quantization
        evaluateTimeStamp()
    } else {
        (editor.songPos, editor.editPattern as i16, editor.row, 0)
    };

    let editmode = editMode();
    let recmode = recMode();
    let numChannels = song.numChannels.clamp(0, MAX_CHANNELS as i32) as usize;

    if noteNum == NOTE_OFF {
        vol = 0;
    }

    let mut c: i8 = -1;
    let mut k: i8 = -1;

    if editmode || recmode {
        // find out what channel is the most suitable in edit/record mode
        if (config.multiEdit != 0 && editmode) || (config.multiRec != 0 && recmode) {
            let mut time = i32::MAX;
            for i in 0..numChannels {
                if !editor.channelMuted[i] && config.multiRecChn[i] != 0 && editor.keyOffTime[i] < time && editor.keyOnTab[i] == 0 {
                    c = i as i8;
                    time = editor.keyOffTime[i];
                }
            }
        } else {
            c = cursor.ch as i8;
        }

        for i in 0..numChannels {
            if noteNum == editor.keyOnTab[i] && config.multiRecChn[i] != 0 {
                k = i as i8;
            }
        }
    } else {
        // find out what channel is the most suitable in idle/play mode (jamming)
        if config.multiKeyJazz != 0 {
            let mut time = i32::MAX;
            c = 0;

            if songPlaying {
                for i in 0..numChannels {
                    if editor.keyOffTime[i] < time && editor.keyOnTab[i] == 0 && config.multiRecChn[i] != 0 {
                        c = i as i8;
                        time = editor.keyOffTime[i];
                    }
                }
            }

            if time == i32::MAX {
                for i in 0..numChannels {
                    if editor.keyOffTime[i] < time && editor.keyOnTab[i] == 0 {
                        c = i as i8;
                        time = editor.keyOffTime[i];
                    }
                }
            }
        } else {
            c = cursor.ch as i8;
        }

        for (i, &on) in editor.keyOnTab.iter().enumerate().take(numChannels) {
            if noteNum == on {
                k = i as i8;
            }
        }
    }

    if vol != 0 {
        if c < 0 || (k >= 0 && (config.multiEdit != 0 || (recmode || !editmode))) {
            return;
        }

        // play note

        editor.keyOnTab[c as usize] = noteNum;

        if row >= oldRow {
            // non-FT2 fix: only do this if we didn't quantize to next row
            playTone(c as u8, editor.curInstr, noteNum, vol, midi.currMIDIVibDepth as u16, midi.currMIDIPitch as u16);
        }

        if (editmode || recmode) && allocatePattern(pattNum as u16) {
            let numRows = patternNumRows[pattNum as u16 as usize];
            let p = &mut *noteAt(pattNum as u16, row as i32, c as i32);

            // insert data
            p.note = noteNum;
            if editor.curInstr > 0 {
                p.instr = editor.curInstr;
            }

            if vol >= 0 {
                p.vol = (0x10 + vol as i32) as u8;
            }

            if !recmode {
                // increase row (only in edit mode)
                if numRows >= 1 {
                    setSongPos(-1, ((editor.row as i32 + editor.editRowSkip as i32) % numRows as i32) as i16, RESET_SONG_TICK);
                }
            } else if config.recQuant == 0 && tick > 0 {
                // apply tick delay for note if quantization is disabled
                p.efx = 0x0E;
                p.efxData = 0xD0 + (tick & 0x0F) as u8;
            }

            ui.updatePatternEditor = true;
            setSongModifiedFlag();
        }
    } else {
        // note off

        if k != -1 {
            c = k;
        }

        if c < 0 {
            return;
        }

        editor.keyOffNr = editor.keyOffNr.wrapping_add(1);

        editor.keyOnTab[c as usize] = 0;
        editor.keyOffTime[c as usize] = editor.keyOffNr;

        if row >= oldRow {
            // non-FT2 fix: only do this if we didn't quantize to next row
            playTone(c as u8, editor.curInstr, NOTE_OFF, vol, midi.currMIDIVibDepth as u16, midi.currMIDIPitch as u16);
        }

        if config.recRelease != 0 && recmode && allocatePattern(pattNum as u16) {
            // insert data

            let mut numRows = patternNumRows[pattNum as u16 as usize];

            if (*noteAt(pattNum as u16, row as i32, c as i32)).note != 0 {
                row += 1;
            }

            if row >= numRows {
                row = 0;

                if songPlaying {
                    songPos += 1;
                    if songPos as i32 >= song.songLength as i32 {
                        songPos = song.songLoopStart as i16;
                    }

                    pattNum = song.orders[songPos as u16 as usize] as i16;
                    numRows = patternNumRows[pattNum as u16 as usize];

                    // (the C wrote into this pattern without allocating it)
                    if !allocatePattern(pattNum as u16) {
                        return;
                    }
                }
            }

            let p = &mut *noteAt(pattNum as u16, row as i32, c as i32);
            p.note = NOTE_OFF;

            if !recmode {
                // increase row (only in edit mode)
                if numRows >= 1 {
                    setSongPos(-1, ((editor.row as i32 + editor.editRowSkip as i32) % numRows as i32) as i16, RESET_SONG_TICK);
                }
            } else if config.recQuant == 0 && tick > 0 {
                // apply tick delay for note if quantization is disabled
                p.efx = 0x0E;
                p.efxData = 0xD0 + (tick & 0x0F) as u8;
            }

            ui.updatePatternEditor = true;
            setSongModifiedFlag();
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn handleEditKeys(keycode: i32, scancode: c_int) -> bool {
    // special case for delete - manipulate note data
    if keycode == SDLK_DELETE {
        if !editMode() && !recMode() {
            return false; // we're not editing, test other keys
        }

        let (curPattern, row) = editPos();

        if pattern[curPattern as usize].is_null() {
            return true;
        }

        let p = &mut *noteAt(curPattern, row as i32, cursor.ch as i32);

        if keyb.leftShiftPressed {
            // delete all
            *p = EMPTY_NOTE;
        } else if keyb.leftCtrlPressed {
            // delete volume column + effect
            p.vol = 0;
            p.efx = 0;
            p.efxData = 0;
        } else if keyb.leftAltPressed {
            // delete effect
            p.efx = 0;
            p.efxData = 0;
        } else if cursor.object == CURSOR_VOL1 || cursor.object == CURSOR_VOL2 {
            // delete volume column
            p.vol = 0;
        } else {
            // delete note + instrument
            p.note = 0;
            p.instr = 0;
        }

        killPatternIfUnused(curPattern);

        // increase row (only in edit mode)
        advanceRow(row, patternNumRows[curPattern as usize]);

        ui.updatePatternEditor = true;
        setSongModifiedFlag();

        return true;
    }

    // a kludge for french keyb. layouts to allow writing numbers in the pattern data with left SHIFT
    let frKeybHack = keyb.leftShiftPressed
        && !keyb.leftAltPressed
        && !keyb.leftCtrlPressed
        && (SDL_SCANCODE_1..=SDL_SCANCODE_0).contains(&scancode);

    if frKeybHack || !keyb.keyModifierDown {
        return testEditKeys(scancode, keycode);
    }

    false
}

/* ------------------------------- macros -------------------------------- */

#[no_mangle]
pub unsafe extern "C" fn writeToMacroSlot(slot: u8) {
    let (curPattern, row) = editPos();

    let mut writeVol: u16 = 0;
    let mut writeEfx: u16 = 0;

    if !pattern[curPattern as usize].is_null() {
        let p = &*noteAt(curPattern, row as i32, cursor.ch as i32);
        writeVol = p.vol as u16;
        writeEfx = ((p.efx as u16) << 8) | p.efxData as u16;
    }

    if cursor.object == CURSOR_VOL1 || cursor.object == CURSOR_VOL2 {
        config.volMacro[slot as usize] = writeVol;
    } else {
        config.comMacro[slot as usize] = writeEfx;
    }
}

#[no_mangle]
pub unsafe extern "C" fn writeFromMacroSlot(slot: u8) {
    let (curPattern, row) = editPos();

    if !editMode() && !recMode() {
        return;
    }

    if !allocatePattern(curPattern) {
        return;
    }

    let p = &mut *noteAt(curPattern, row as i32, cursor.ch as i32);
    if cursor.object == CURSOR_VOL1 || cursor.object == CURSOR_VOL2 {
        p.vol = config.volMacro[slot as usize] as u8;
    } else {
        let efx = (config.comMacro[slot as usize] >> 8) as u8;
        if efx > 35 {
            // illegal effect
            p.efx = 0;
            p.efxData = 0;
        } else {
            p.efx = efx;
            p.efxData = (config.comMacro[slot as usize] & 0xFF) as u8;
        }
    }

    advanceRow(row, patternNumRows[curPattern as usize]);

    killPatternIfUnused(curPattern);

    ui.updatePatternEditor = true;
    setSongModifiedFlag();
}

/* ------------------------- insert/delete notes ------------------------- */

#[no_mangle]
pub unsafe extern "C" fn insertPatternNote() {
    let (curPattern, row) = editPos();

    if !editMode() && !recMode() {
        return;
    }

    if pattern[curPattern as usize].is_null() {
        return;
    }

    let numRows = patternNumRows[curPattern as usize] as i32;
    let ch = cursor.ch as i32;

    if numRows > 1 {
        let mut i = numRows - 2;
        while i >= row as i32 {
            *noteAt(curPattern, i + 1, ch) = *noteAt(curPattern, i, ch);
            i -= 1;
        }
    }

    *noteAt(curPattern, row as i32, ch) = EMPTY_NOTE;

    killPatternIfUnused(curPattern);

    ui.updatePatternEditor = true;
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn insertPatternLine() {
    let (curPattern, row) = editPos();

    if !editMode() && !recMode() {
        return;
    }

    // config.recTrueInsert is 0 or 1
    setPatternLen(curPattern, patternNumRows[curPattern as usize] + config.recTrueInsert as i16);

    if !pattern[curPattern as usize].is_null() {
        let numRows = patternNumRows[curPattern as usize] as i32;

        if numRows > 1 {
            let mut i = numRows - 2;
            while i >= row as i32 {
                for j in 0..MAX_CHANNELS as i32 {
                    *noteAt(curPattern, i + 1, j) = *noteAt(curPattern, i, j);
                }
                i -= 1;
            }
        }

        for j in 0..MAX_CHANNELS as i32 {
            *noteAt(curPattern, row as i32, j) = EMPTY_NOTE;
        }

        killPatternIfUnused(curPattern);
    }

    ui.updatePatternEditor = true;
    setSongModifiedFlag();
}

/// Moves the cursor up a row (deleting) and returns the new row (`None`
/// at the top).
unsafe fn rowUp(row: i16) -> Option<i16> {
    if row > 0 {
        let row = row - 1;
        editor.row = row;
        song.row = row;
        Some(row)
    } else {
        None
    }
}

#[no_mangle]
pub unsafe extern "C" fn deletePatternNote() {
    let (curPattern, row) = editPos();

    if !editMode() && !recMode() {
        return;
    }

    let numRows = patternNumRows[curPattern as usize] as i32;
    let ch = cursor.ch as i32;

    if let Some(row) = rowUp(row) {
        if !pattern[curPattern as usize].is_null() {
            for i in row as i32..numRows - 1 {
                *noteAt(curPattern, i, ch) = *noteAt(curPattern, i + 1, ch);
            }

            *noteAt(curPattern, numRows - 1, ch) = EMPTY_NOTE;
        }
    }

    killPatternIfUnused(curPattern);

    ui.updatePatternEditor = true;
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn deletePatternLine() {
    let (curPattern, row) = editPos();

    if !editMode() && !recMode() {
        return;
    }

    let numRows = patternNumRows[curPattern as usize];

    if let Some(row) = rowUp(row) {
        if !pattern[curPattern as usize].is_null() {
            for i in row as i32..numRows as i32 - 1 {
                for j in 0..MAX_CHANNELS as i32 {
                    *noteAt(curPattern, i, j) = *noteAt(curPattern, i + 1, j);
                }
            }

            for j in 0..MAX_CHANNELS as i32 {
                *noteAt(curPattern, numRows as i32 - 1, j) = EMPTY_NOTE;
            }
        }
    }

    if config.recTrueInsert != 0 && numRows > 1 {
        setPatternLen(curPattern, numRows - 1);
    }

    killPatternIfUnused(curPattern);

    ui.updatePatternEditor = true;
    setSongModifiedFlag();
}

/* ------------------------------ transpose ------------------------------ */

/// Calls `f` for each note a transpose works on: (pattern, row, channel).
unsafe fn forEachTransposeNote(
    mode: u8,
    curPattern: u16,
    numRows: i32,
    mark: (i32, i32, i32, i32),
    mut f: impl FnMut(*mut Note),
) {
    let numChannels = song.numChannels;
    let mut area = |pattNum: u16, x1: i32, x2: i32, y1: i32, y2: i32| {
        for row in y1..y2 {
            for ch in x1..=x2 {
                f(noteAt(pattNum, row, ch));
            }
        }
    };

    match mode {
        TRANSP_TRACK => {
            if !pattern[curPattern as usize].is_null() {
                area(curPattern, cursor.ch as i32, cursor.ch as i32, 0, numRows);
            }
        }
        TRANSP_PATT => {
            if !pattern[curPattern as usize].is_null() {
                area(curPattern, 0, numChannels - 1, 0, numRows);
            }
        }
        TRANSP_SONG => {
            for i in 0..MAX_PATTERNS {
                if !pattern[i].is_null() {
                    area(i as u16, 0, numChannels - 1, 0, patternNumRows[i] as i32);
                }
            }
        }
        TRANSP_BLOCK => {
            let Some((x1, x2, y1, y2)) = clipMark(mark.0, mark.1, mark.2, mark.3, numChannels, numRows) else { return };
            if pattern[curPattern as usize].is_null() || x1 < 0 || y1 < 0 || x2 < 0 || y2 < 0 {
                return;
            }
            area(curPattern, x1, x2, y1, y2);
        }
        _ => {}
    }
}

/// Is this a note that the transpose works on?
#[inline]
unsafe fn transposes(p: &Note, allInstrumentsFlag: bool) -> bool {
    (1..=96).contains(&p.note) && (allInstrumentsFlag || p.instr == editor.curInstr)
}

unsafe fn doTranspose(mode: u8, addValue: i8, allInstrumentsFlag: bool) {
    pauseMusic();
    let curPattern = read_volatile(addr_of!(editor.editPattern));
    let numRows = patternNumRows[curPattern as usize] as i32;
    let m = read_volatile(addr_of!(pattMark));
    resumeMusic();
    let mark = (m.markX1 as i32, m.markX2 as i32, m.markY1 as i32, m.markY2 as i32);

    // "addValue" is never <-12 or >12, so unsigned 8-bit testing for >96 is safe
    let mut overflowingNotes: u32 = 0;
    forEachTransposeNote(mode, curPattern, numRows, mark, |p| unsafe {
        let p = &*p;
        if transposes(p, allInstrumentsFlag) {
            let n = p.note as i8 as i32 + addValue as i32;
            if n > 96 || n <= 0 {
                overflowingNotes += 1;
            }
        }
    });

    if overflowingNotes > 0 {
        let text = format!("{overflowingNotes} note(s) will be erased! Proceed?\0");
        if okBox(2, c"System request".as_ptr(), text.as_ptr() as *const c_char, None) != 1 {
            return;
        }
    }

    forEachTransposeNote(mode, curPattern, numRows, mark, |p| unsafe {
        let p = &mut *p;
        if transposes(p, allInstrumentsFlag) {
            let mut note = p.note.wrapping_add(addValue as u8);
            if note > 96 {
                note = 0; // also handles underflow
            }
            p.note = note;
        }
    });

    // (the C returned without these for an unallocated track/pattern or no block)
    let didSomething = match mode {
        TRANSP_TRACK | TRANSP_PATT => !pattern[curPattern as usize].is_null(),
        TRANSP_BLOCK => {
            clipMark(mark.0, mark.1, mark.2, mark.3, song.numChannels, numRows).is_some_and(|(x1, x2, y1, y2)| {
                !pattern[curPattern as usize].is_null() && x1 >= 0 && y1 >= 0 && x2 >= 0 && y2 >= 0
            })
        }
        _ => true,
    };
    if didSomething {
        ui.updatePatternEditor = true;
        setSongModifiedFlag();
    }
}

macro_rules! transpose_fns {
    ($($name:ident: $mode:expr, $add:expr, $all:expr;)*) => {
        $(
            #[no_mangle]
            pub unsafe extern "C" fn $name() {
                doTranspose($mode, $add, $all);
            }
        )*
    };
}

transpose_fns! {
    trackTranspCurInsUp: TRANSP_TRACK, 1, TRANSP_CUR_INSTRUMENT;
    trackTranspCurInsDn: TRANSP_TRACK, -1, TRANSP_CUR_INSTRUMENT;
    trackTranspCurIns12Up: TRANSP_TRACK, 12, TRANSP_CUR_INSTRUMENT;
    trackTranspCurIns12Dn: TRANSP_TRACK, -12, TRANSP_CUR_INSTRUMENT;
    trackTranspAllInsUp: TRANSP_TRACK, 1, TRANSP_ALL_INSTRUMENTS;
    trackTranspAllInsDn: TRANSP_TRACK, -1, TRANSP_ALL_INSTRUMENTS;
    trackTranspAllIns12Up: TRANSP_TRACK, 12, TRANSP_ALL_INSTRUMENTS;
    trackTranspAllIns12Dn: TRANSP_TRACK, -12, TRANSP_ALL_INSTRUMENTS;
    pattTranspCurInsUp: TRANSP_PATT, 1, TRANSP_CUR_INSTRUMENT;
    pattTranspCurInsDn: TRANSP_PATT, -1, TRANSP_CUR_INSTRUMENT;
    pattTranspCurIns12Up: TRANSP_PATT, 12, TRANSP_CUR_INSTRUMENT;
    pattTranspCurIns12Dn: TRANSP_PATT, -12, TRANSP_CUR_INSTRUMENT;
    pattTranspAllInsUp: TRANSP_PATT, 1, TRANSP_ALL_INSTRUMENTS;
    pattTranspAllInsDn: TRANSP_PATT, -1, TRANSP_ALL_INSTRUMENTS;
    pattTranspAllIns12Up: TRANSP_PATT, 12, TRANSP_ALL_INSTRUMENTS;
    pattTranspAllIns12Dn: TRANSP_PATT, -12, TRANSP_ALL_INSTRUMENTS;
    songTranspCurInsUp: TRANSP_SONG, 1, TRANSP_CUR_INSTRUMENT;
    songTranspCurInsDn: TRANSP_SONG, -1, TRANSP_CUR_INSTRUMENT;
    songTranspCurIns12Up: TRANSP_SONG, 12, TRANSP_CUR_INSTRUMENT;
    songTranspCurIns12Dn: TRANSP_SONG, -12, TRANSP_CUR_INSTRUMENT;
    songTranspAllInsUp: TRANSP_SONG, 1, TRANSP_ALL_INSTRUMENTS;
    songTranspAllInsDn: TRANSP_SONG, -1, TRANSP_ALL_INSTRUMENTS;
    songTranspAllIns12Up: TRANSP_SONG, 12, TRANSP_ALL_INSTRUMENTS;
    songTranspAllIns12Dn: TRANSP_SONG, -12, TRANSP_ALL_INSTRUMENTS;
    blockTranspCurInsUp: TRANSP_BLOCK, 1, TRANSP_CUR_INSTRUMENT;
    blockTranspCurInsDn: TRANSP_BLOCK, -1, TRANSP_CUR_INSTRUMENT;
    blockTranspCurIns12Up: TRANSP_BLOCK, 12, TRANSP_CUR_INSTRUMENT;
    blockTranspCurIns12Dn: TRANSP_BLOCK, -12, TRANSP_CUR_INSTRUMENT;
    blockTranspAllInsUp: TRANSP_BLOCK, 1, TRANSP_ALL_INSTRUMENTS;
    blockTranspAllInsDn: TRANSP_BLOCK, -1, TRANSP_ALL_INSTRUMENTS;
    blockTranspAllIns12Up: TRANSP_BLOCK, 12, TRANSP_ALL_INSTRUMENTS;
    blockTranspAllIns12Dn: TRANSP_BLOCK, -12, TRANSP_ALL_INSTRUMENTS;
}

/* --------------------------- cut/copy/paste ---------------------------- */

/// Copies a note (only the copy mask's fields, with masking enabled).
unsafe fn copyNote(src: &Note, dst: &mut Note) {
    if editor.copyMaskEnable {
        let m = editor.copyMask;
        if m[0] != 0 {
            dst.note = src.note;
        }
        if m[1] != 0 {
            dst.instr = src.instr;
        }
        if m[2] != 0 {
            dst.vol = src.vol;
        }
        if m[3] != 0 {
            dst.efx = src.efx;
        }
        if m[4] != 0 {
            dst.efxData = src.efxData;
        }
    } else {
        *dst = *src;
    }
}

/// Pastes a note (with masking enabled: only the paste mask's fields, and
/// empty fields not at all where they're transparent). The C used the copy
/// mask here, so the paste mask did nothing.
unsafe fn pasteNote(src: &Note, dst: &mut Note) {
    if editor.copyMaskEnable {
        let m = editor.pasteMask;
        let t = editor.transpMask;
        if m[0] != 0 && (src.note != 0 || t[0] == 0) {
            dst.note = src.note;
        }
        if m[1] != 0 && (src.instr != 0 || t[1] == 0) {
            dst.instr = src.instr;
        }
        if m[2] != 0 && (src.vol != 0 || t[2] == 0) {
            dst.vol = src.vol;
        }
        if m[3] != 0 && (src.efx != 0 || t[3] == 0) {
            dst.efx = src.efx;
        }
        if m[4] != 0 && (src.efxData != 0 || t[4] == 0) {
            dst.efxData = src.efxData;
        }
    } else {
        *dst = *src;
    }
}

#[no_mangle]
pub unsafe extern "C" fn cutTrack() {
    let curPattern = read_volatile(addr_of!(editor.editPattern));

    if pattern[curPattern as usize].is_null() {
        return;
    }

    let numRows = patternNumRows[curPattern as usize] as i32;
    let ch = cursor.ch as i32;

    if config.ptnCutToBuffer != 0 {
        trackCopyBuff = [EMPTY_NOTE; MAX_PATT_LEN];
        for i in 0..numRows {
            copyNote(&*noteAt(curPattern, i, ch), &mut trackCopyBuff[i as usize]);
        }
        trkBufLen = numRows as u16;
    }

    pauseMusic();
    for i in 0..numRows {
        *noteAt(curPattern, i, ch) = EMPTY_NOTE;
    }
    resumeMusic();

    killPatternIfUnused(curPattern);

    ui.updatePatternEditor = true;
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn copyTrack() {
    let curPattern = read_volatile(addr_of!(editor.editPattern));

    if !pattern[curPattern as usize].is_null() {
        trackCopyBuff = [EMPTY_NOTE; MAX_PATT_LEN];

        let numRows = patternNumRows[curPattern as usize] as i32;
        for i in 0..numRows {
            copyNote(&*noteAt(curPattern, i, cursor.ch as i32), &mut trackCopyBuff[i as usize]);
        }

        trkBufLen = numRows as u16;
    }
}

#[no_mangle]
pub unsafe extern "C" fn pasteTrack() {
    let curPattern = read_volatile(addr_of!(editor.editPattern));

    if trkBufLen == 0 || !allocatePattern(curPattern) {
        return;
    }

    let numRows = patternNumRows[curPattern as usize] as i32;

    pauseMusic();
    for i in 0..numRows {
        pasteNote(&trackCopyBuff[i as usize], &mut *noteAt(curPattern, i, cursor.ch as i32));
    }
    resumeMusic();

    killPatternIfUnused(curPattern);

    ui.updatePatternEditor = true;
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn cutPattern() {
    let curPattern = read_volatile(addr_of!(editor.editPattern));

    if pattern[curPattern as usize].is_null() {
        return;
    }

    let numRows = patternNumRows[curPattern as usize] as i32;

    if config.ptnCutToBuffer != 0 {
        ptnCopyBuff = [EMPTY_NOTE; MAX_PATT_LEN * MAX_CHANNELS];
        for x in 0..song.numChannels {
            for i in 0..numRows {
                copyNote(&*noteAt(curPattern, i, x), &mut ptnCopyBuff[(i as usize * MAX_CHANNELS) + x as usize]);
            }
        }
        ptnBufLen = numRows as u16;
    }

    pauseMusic();
    for x in 0..song.numChannels {
        for i in 0..numRows {
            *noteAt(curPattern, i, x) = EMPTY_NOTE;
        }
    }
    resumeMusic();

    killPatternIfUnused(curPattern);

    ui.updatePatternEditor = true;
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn copyPattern() {
    let curPattern = read_volatile(addr_of!(editor.editPattern));

    if !pattern[curPattern as usize].is_null() {
        ptnCopyBuff = [EMPTY_NOTE; MAX_PATT_LEN * MAX_CHANNELS];

        let numRows = patternNumRows[curPattern as usize] as i32;
        for x in 0..song.numChannels {
            for i in 0..numRows {
                copyNote(&*noteAt(curPattern, i, x), &mut ptnCopyBuff[(i as usize * MAX_CHANNELS) + x as usize]);
            }
        }

        ptnBufLen = numRows as u16;
    }
}

#[no_mangle]
pub unsafe extern "C" fn pastePattern() {
    let curPattern = read_volatile(addr_of!(editor.editPattern));

    if ptnBufLen == 0 {
        return;
    }

    if patternNumRows[curPattern as usize] as u16 != ptnBufLen
        && okBox(2, c"System request".as_ptr(), c"Adjust pattern length to match copied pattern length?".as_ptr(), None) == 1
    {
        setPatternLen(curPattern, ptnBufLen as i16);
    }

    if !allocatePattern(curPattern) {
        return;
    }

    let numRows = patternNumRows[curPattern as usize] as i32;

    pauseMusic();
    for x in 0..song.numChannels {
        for i in 0..numRows {
            pasteNote(&ptnCopyBuff[(i as usize * MAX_CHANNELS) + x as usize], &mut *noteAt(curPattern, i, x));
        }
    }
    resumeMusic();

    killPatternIfUnused(curPattern);

    ui.updatePatternEditor = true;
    setSongModifiedFlag();
}

/// The block mark clipped for cut/copy (`None` if there's nothing to do).
unsafe fn blockArea() -> Option<(u16, i32, i32, i32, i32)> {
    let (curPattern, markX1, markX2, markY1, markY2) = markPos();
    let numRows = patternNumRows[curPattern as usize] as i32;
    let (x1, x2, y1, y2) = clipMark(markX1, markX2, markY1, markY2, song.numChannels, numRows)?;
    (!pattern[curPattern as usize].is_null() && y1 >= 0 && x1 >= 0 && x2 >= 0 && y2 >= 0).then_some((curPattern, x1, x2, y1, y2))
}

#[no_mangle]
pub unsafe extern "C" fn cutBlock() {
    let Some((curPattern, x1, x2, y1, y2)) = blockArea() else { return };

    pauseMusic();
    for x in x1..=x2 {
        for y in y1..y2 {
            let n = noteAt(curPattern, y, x);

            if config.ptnCutToBuffer != 0 {
                copyNote(&*n, &mut blkCopyBuff[((y - y1) as usize * MAX_CHANNELS) + (x - x1) as usize]);
            }

            *n = EMPTY_NOTE;
        }
    }
    resumeMusic();

    killPatternIfUnused(curPattern);

    if config.ptnCutToBuffer != 0 {
        markXSize = x2 - x1;
        markYSize = y2 - y1;
        blockCopied = true;
    }

    ui.updatePatternEditor = true;
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn copyBlock() {
    let Some((curPattern, x1, x2, y1, y2)) = blockArea() else { return };

    for x in x1..=x2 {
        for y in y1..y2 {
            copyNote(&*noteAt(curPattern, y, x), &mut blkCopyBuff[((y - y1) as usize * MAX_CHANNELS) + (x - x1) as usize]);
        }
    }

    markXSize = x2 - x1;
    markYSize = y2 - y1;
    blockCopied = true;
}

#[no_mangle]
pub unsafe extern "C" fn pasteBlock() {
    let (curPattern, curRow) = editPos();

    if !blockCopied || !allocatePattern(curPattern) {
        return;
    }

    let numRows = patternNumRows[curPattern as usize] as i32;
    let chStart = (cursor.ch as i32).min(song.numChannels - 1);
    let rowStart = (curRow as u16 as i32).min(numRows - 1);

    let mut markedChannels = markXSize + 1;
    if chStart + markedChannels > song.numChannels {
        markedChannels = song.numChannels - chStart;
    }

    let mut markedRows = markYSize;
    if rowStart + markedRows > numRows {
        markedRows = numRows - rowStart;
    }

    if markedChannels > 0 && markedRows > 0 {
        pauseMusic();
        for x in chStart..chStart + markedChannels {
            for y in rowStart..rowStart + markedRows {
                pasteNote(
                    &blkCopyBuff[((y - rowStart) as usize * MAX_CHANNELS) + (x - chStart) as usize],
                    &mut *noteAt(curPattern, y, x),
                );
            }
        }
        resumeMusic();
    }

    killPatternIfUnused(curPattern);

    ui.updatePatternEditor = true;
    setSongModifiedFlag();
}

/* ------------------------------- remap --------------------------------- */

/// Replaces instrument `src` with `dst` in the area (rows `y1..=y2`).
unsafe fn remapInstrXY(pattNum: u16, mut x1: i32, y1: i32, mut x2: i32, y2: i32, src: u8, dst: u8) {
    if pattern[pattNum as usize].is_null() {
        return;
    }

    let numChannels = song.numChannels;
    if x1 > numChannels - 1 {
        x1 = numChannels - 1;
    }
    if x2 > numChannels - 1 {
        x2 = numChannels - 1;
    }
    if x2 < x1 {
        x2 = x1;
    }

    let numRows = patternNumRows[pattNum as usize] as i32;
    let mut y1 = y1;
    let mut y2 = y2;
    if y1 >= numRows {
        y1 = numRows - 1;
    }
    if y2 > numRows {
        y2 = numRows - y1;
    }

    for y in y1..=y2 {
        for x in x1..=x2 {
            let p = &mut *noteAt(pattNum, y, x);
            if p.instr == src {
                p.instr = dst;
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn remapBlock() {
    let (curPattern, markX1, markX2, markY1, markY2) = markPos();

    if editor.srcInstr == editor.curInstr || markY1 >= markY2 {
        return;
    }

    // (the C resumed instead of pausing here)
    pauseMusic();
    remapInstrXY(curPattern, markX1, markY1, markX2, markY2 - 1, editor.srcInstr, editor.curInstr);
    resumeMusic();

    ui.updatePatternEditor = true;
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn remapTrack() {
    let curPattern = read_volatile(addr_of!(editor.editPattern));

    if editor.srcInstr == editor.curInstr {
        return;
    }

    pauseMusic();
    let lastRow = patternNumRows[curPattern as usize] as i32 - 1;
    remapInstrXY(curPattern, cursor.ch as i32, 0, cursor.ch as i32, lastRow, editor.srcInstr, editor.curInstr);
    resumeMusic();

    ui.updatePatternEditor = true;
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn remapPattern() {
    let curPattern = read_volatile(addr_of!(editor.editPattern));

    if editor.srcInstr == editor.curInstr {
        return;
    }

    pauseMusic();
    let lastRow = patternNumRows[curPattern as usize] as i32 - 1;
    remapInstrXY(curPattern, 0, 0, song.numChannels - 1, lastRow, editor.srcInstr, editor.curInstr);
    resumeMusic();

    ui.updatePatternEditor = true;
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn remapSong() {
    if editor.srcInstr == editor.curInstr {
        return;
    }

    pauseMusic();
    for (i, &numRows) in patternNumRows.iter().enumerate() {
        // remapInstrXY() also checks if pattern is not allocated!
        let lastRow = numRows as i32 - 1;
        remapInstrXY(i as u16, 0, 0, song.numChannels - 1, lastRow, editor.srcInstr, editor.curInstr);
    }
    resumeMusic();

    ui.updatePatternEditor = true;
    setSongModifiedFlag();
}

/* ---------------------------- scale-fade ------------------------------- */

/// The note's volume: Cxx, else the volume column, else the instrument's
/// first sample's (-1: none).
unsafe fn getNoteVolume(p: &Note) -> i8 {
    let vv: i8 = if (0x10..=0x50).contains(&p.vol) { (p.vol - 0x10) as i8 } else { -1 };
    let ev: i8 = if p.efx == 0xC { p.efxData.min(64) as i8 } else { -1 };
    let nv: i8 = if p.instr != 0 && !instr[p.instr as usize].is_null() {
        (*instr[p.instr as usize]).smp[0].volume as i8
    } else {
        -1
    };

    let mut finalv = -1;
    if nv >= 0 {
        finalv = nv;
    }
    if vv >= 0 {
        finalv = vv;
    }
    if ev >= 0 {
        finalv = ev;
    }
    finalv
}

unsafe fn setNoteVolume(p: &mut Note, mut newVol: i8) {
    if newVol < 0 {
        return;
    }

    if newVol > 64 {
        newVol = 64;
    }

    // (as in the C: compares the raw volume column byte with the volume)
    let oldv = getNoteVolume(p);
    if p.vol as i32 == oldv as i32 {
        return; // volume is the same
    }

    if p.efx == 0x0C {
        p.efxData = newVol as u8; // Cxx effect
    } else {
        p.vol = (0x10 + newVol as i32) as u8; // volume column
    }
}

unsafe fn scaleNote(pattNum: u16, ch: i32, row: i32, dScale: f64) {
    if pattern[pattNum as usize].is_null() {
        return;
    }

    let numRows = patternNumRows[pattNum as usize] as i32;
    if row < 0 || row >= numRows || ch < 0 || ch >= song.numChannels {
        return;
    }

    let p = &mut *noteAt(pattNum, row, ch);

    let mut vol = getNoteVolume(p) as i32;
    if vol >= 0 {
        vol = ((vol as f64 * dScale) + 0.5) as i32; // rounded
        vol = vol.clamp(0, 64);
        setNoteVolume(p, vol as i8);
    }
}

/// C's "%0.2f" (the dialog's text is at most 32 characters; the C's sprintf()
/// overflowed its buffer with large factors).
fn factorText(a: f64, b: f64) -> String {
    let f = |x: f64| {
        if x.is_nan() {
            if x.is_sign_negative() { "-nan".to_string() } else { "nan".to_string() }
        } else {
            format!("{x:.2}") // ("inf", "-inf" as in C)
        }
    };
    let mut s = format!("{},{}", f(a), f(b));
    s.truncate(32);
    s
}

unsafe fn askForScaleFade(msg: &CStr) -> bool {
    let mut volstr = [0 as c_char; 32 + 1];
    for (d, b) in volstr.iter_mut().zip(factorText(dVolScaleFK1, dVolScaleFK2).bytes()) {
        *d = b as c_char;
    }

    if inputBox(1, msg.as_ptr(), volstr.as_mut_ptr(), (volstr.len() - 1) as u16) != 1 {
        return false;
    }

    let text = CStr::from_ptr(volstr.as_ptr()).to_bytes();
    let comma = text.iter().position(|&b| b == b',');
    // (the C: the whole text and the part from the comma at least 3 characters)
    let error = text.len() < 3 || comma.is_none_or(|c| text.len() - c < 3);
    if error {
        okBox(0, c"System message".as_ptr(), c"Invalid constant expressions.".as_ptr(), None);
        return false;
    }

    dVolScaleFK1 = atof(volstr.as_ptr());
    dVolScaleFK2 = atof(volstr.as_ptr().add(comma.unwrap() + 1));

    true
}

/// Scales the volumes of `rows` rows from `y1` in channels `x1..=x2`, the
/// factor going from the first to the second over the rows.
unsafe fn scaleFade(curPattern: u16, x1: i32, x2: i32, y1: i32, y2: i32, numRows: i32) {
    let dVolDelta = if numRows > 0 { (dVolScaleFK2 - dVolScaleFK1) / numRows as f64 } else { 0.0 };
    let mut dVol = dVolScaleFK1;

    pauseMusic();
    for row in y1..y2 {
        for ch in x1..=x2 {
            scaleNote(curPattern, ch, row, dVol);
        }
        dVol += dVolDelta;
    }
    resumeMusic();

    // (the C didn't redraw or mark the song as modified)
    ui.updatePatternEditor = true;
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn scaleFadeVolumeTrack() {
    if !askForScaleFade(c"Volume scale-fade track (start-, end scale)") {
        return;
    }

    let curPattern = read_volatile(addr_of!(editor.editPattern));
    if pattern[curPattern as usize].is_null() {
        return;
    }

    let numRows = patternNumRows[curPattern as usize] as i32;
    scaleFade(curPattern, cursor.ch as i32, cursor.ch as i32, 0, numRows, numRows);
}

#[no_mangle]
pub unsafe extern "C" fn scaleFadeVolumePattern() {
    if !askForScaleFade(c"Volume scale-fade pattern (start-, end scale)") {
        return;
    }

    let curPattern = read_volatile(addr_of!(editor.editPattern));
    if pattern[curPattern as usize].is_null() {
        return;
    }

    let numRows = patternNumRows[curPattern as usize] as i32;
    scaleFade(curPattern, 0, song.numChannels - 1, 0, numRows, numRows);
}

#[no_mangle]
pub unsafe extern "C" fn scaleFadeVolumeBlock() {
    if !askForScaleFade(c"Volume scale-fade block (start-, end scale)") {
        return;
    }

    let (curPattern, markX1, markX2, markY1, markY2) = markPos();

    if pattern[curPattern as usize].is_null() || markY1 >= markY2 {
        return;
    }

    scaleFade(curPattern, markX1, markX2, markY1, markY2, markY2 - markY1);
}

/* ------------------------------- masks --------------------------------- */

#[no_mangle]
pub unsafe extern "C" fn toggleCopyMaskEnable() {
    editor.copyMaskEnable ^= true;
}

macro_rules! mask_fns {
    ($($name:ident: $field:ident[$i:expr];)*) => {
        $(
            #[no_mangle]
            pub unsafe extern "C" fn $name() {
                editor.$field[$i] ^= 1;
            }
        )*
    };
}

mask_fns! {
    toggleCopyMask0: copyMask[0];
    toggleCopyMask1: copyMask[1];
    toggleCopyMask2: copyMask[2];
    toggleCopyMask3: copyMask[3];
    toggleCopyMask4: copyMask[4];
    togglePasteMask0: pasteMask[0];
    togglePasteMask1: pasteMask[1];
    togglePasteMask2: pasteMask[2];
    togglePasteMask3: pasteMask[3];
    togglePasteMask4: pasteMask[4];
    toggleTranspMask0: transpMask[0];
    toggleTranspMask1: transpMask[1];
    toggleTranspMask2: transpMask[2];
    toggleTranspMask3: transpMask[3];
    toggleTranspMask4: transpMask[4];
}

/// The statics back to their initial values (the Rust-only tests change them).
#[cfg(test)]
pub(crate) unsafe fn test_reset() {
    dVolScaleFK1 = 1.0;
    dVolScaleFK2 = 1.0;
    blockCopied = false;
    ptnBufLen = 0;
    trkBufLen = 0;
    markXSize = 0;
    markYSize = 0;
    blkCopyBuff = [EMPTY_NOTE; MAX_PATT_LEN * MAX_CHANNELS];
    ptnCopyBuff = [EMPTY_NOTE; MAX_PATT_LEN * MAX_CHANNELS];
    trackCopyBuff = [EMPTY_NOTE; MAX_PATT_LEN];
}

/// The statics as text (same format as the reference group's ref_editDump()).
#[cfg(test)]
pub(crate) unsafe fn test_dump() -> String {
    let hash = |n: &[Note]| -> u32 {
        let b = std::slice::from_raw_parts(n.as_ptr() as *const u8, std::mem::size_of_val(n));
        b.iter().fold(0u32, |h, &x| h.wrapping_mul(31).wrapping_add(x as u32))
    };
    format!(
        "fk={:.6},{:.6} blk={} ptnLen={} trkLen={} markSize={},{} blkBuf={:08x} ptnBuf={:08x} trkBuf={:08x}",
        dVolScaleFK1,
        dVolScaleFK2,
        blockCopied as u8,
        ptnBufLen,
        trkBufLen,
        markXSize,
        markYSize,
        hash(&blkCopyBuff),
        hash(&ptnCopyBuff),
        hash(&trackCopyBuff)
    )
}
