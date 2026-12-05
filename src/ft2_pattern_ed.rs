//! The pattern editor around the pattern data (port of `ft2_pattern_ed.c`):
//! pattern allocation, the Advanced Edit and Transpose screens, cursor
//! movement, the extended pattern editor, block marking with the mouse and
//! keyboard, track/pattern files, the position editor and song/pattern
//! buttons, the instrument switcher, Zap, and shrink/expand.
//!
//! Differences from the C (see C_BUGS.md):
//! - the playback time's hours are capped at 99 (the C read past its table
//!   after 100 hours of playback).

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_void};
use std::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};

use crate::ft2_audio::{audio, lockAudio, lockMixerCallback, setMixerBPM, unlockAudio, unlockMixerCallback};
use crate::ft2_bmp::bmp;
use crate::ft2_config::config;
use crate::ft2_diskop::{diskOpSetFilename, resetDiskOpModuleFilename};
use crate::ft2_draw::{
    charOutShadow, clearRect, drawFramework, fillRect, hexOut, hexOutBg, textOutFixed, textOutShadow, FRAMEWORK_TYPE1,
    PAL_BCKGRND, PAL_DESKTOP, PAL_DSKTOP2, PAL_FORGRND, SCREEN_W,
};
use crate::ft2_mouse::{mouse, OBJECT_PATTERNMARK};
use crate::ft2_palette::{PAL_BUTTONS, PAL_PATTEXT};
use crate::ft2_pattern_draw::{drawPatternBorders, pattTwoHexOut, PattMark};
use crate::ft2_replayer::{
    decSongPos, freeAllPatterns, freeInstr, incSongPos, pattern, patternEmpty, patternNumRows, pauseMusic, resetChannels,
    resetMusic, resumeMusic, setLinearPeriods, setNewSongPos, setPatternLen, setSongModifiedFlag, setSongPos, song,
    songPlaying, updateChanNums, Note, DONT_RESET_SONG_TICK, MAX_CHANNELS, MAX_INST, MAX_PATTERNS, MAX_PATT_LEN,
    RESET_SONG_TICK, TRACK_WIDTH,
};
use crate::ft2_structs::{cursor, editor, ui, Unichar};
use crate::ft2_tables::{chanWidths, dec2StrTab, dec3StrTab, maxVisibleChans1, maxVisibleChans2, pattCoordMouseTable};
use crate::ft2_video::video;
use crate::ft2_wav_renderer::resetWavRenderer;
use crate::savers::common::ufopen;
use crate::scopes::ft2_scopes::drawScopeFramework;
use crate::widgets::checkboxes::{checkBoxes, hideCheckBox, showCheckBox};
use crate::widgets::gui::{
    hideTopScreen, showBottomScreen, showTopLeftMainScreen, showTopRightMainScreen, showTopScreen, DONT_RESTORE_SCREENS,
    FRAMEWORK_TYPE2,
};
use crate::widgets::pushbuttons::{drawPushButton, hidePushButton, pushButtons, showPushButton};
use crate::widgets::scrollbars::{
    hideScrollBar, scrollBarScrollDown, scrollBarScrollLeft, scrollBarScrollRight, scrollBarScrollUp, scrollBars,
    setScrollBarEnd, setScrollBarPos, showScrollBar, SB_CHAN_SCROLL, SB_POS_ED, SB_SAMPLE_LIST,
};
use crate::widgets::sysreqs::okBox;
use crate::widgets::textboxes::{drawTextBox, hideTextBox, showTextBox, textBoxes, updateTextBoxPointers};

/// Widget IDs (ft2_checkboxes.h, ft2_pushbuttons.h, ft2_textboxes.h)
pub mod ids {
    pub const CB_ENABLE_MASKING: u16 = 4;
    pub const CB_COPY_MASK_0: u16 = 5;
    pub const CB_PASTE_MASK_0: u16 = 10;
    pub const CB_TRANSP_MASK_0: u16 = 15;
    pub const CB_TRANSP_MASK_4: u16 = 19;
    pub const PB_POSED_POS_UP: u16 = 8;
    pub const PB_POSED_POS_DOWN: u16 = 9;
    pub const PB_POSED_INS: u16 = 10;
    pub const PB_POSED_PATT_UP: u16 = 11;
    pub const PB_POSED_PATT_DOWN: u16 = 12;
    pub const PB_POSED_DEL: u16 = 13;
    pub const PB_POSED_LEN_UP: u16 = 14;
    pub const PB_POSED_LEN_DOWN: u16 = 15;
    pub const PB_POSED_REP_UP: u16 = 16;
    pub const PB_POSED_REP_DOWN: u16 = 17;
    pub const PB_PATT_UP: u16 = 24;
    pub const PB_PATT_DOWN: u16 = 25;
    pub const PB_PATTLEN_UP: u16 = 26;
    pub const PB_PATTLEN_DOWN: u16 = 27;
    pub const PB_LOGO: u16 = 30;
    pub const PB_BADGE: u16 = 31;
    pub const PB_EXIT_EXT_PATT: u16 = 53;
    pub const PB_RANGE1: u16 = 54;
    pub const PB_SWAP_BANK: u16 = 70;
    pub const PB_SAMPLE_LIST_UP: u16 = 71;
    pub const PB_SAMPLE_LIST_DOWN: u16 = 72;
    pub const PB_REMAP_TRACK: u16 = 77;
    pub const PB_REMAP_PATTERN: u16 = 78;
    pub const PB_REMAP_SONG: u16 = 79;
    pub const PB_REMAP_BLOCK: u16 = 80;
    pub const PB_CHAN_SCROLL_LEFT: u16 = 85;
    pub const PB_CHAN_SCROLL_RIGHT: u16 = 86;
    /// the 32 transpose buttons (track/pattern/song/block, current/all
    /// instruments, up/down/12 up/12 down) follow this one
    pub const PB_TRANSP_CUR_INS_TRK_UP: u16 = 87;
    pub const PB_TRANSP_ALL_INS_BLK_12DN: u16 = 118;
    pub const TB_INST1: u16 = 1;
    pub const TB_INST5: u16 = 5;
    pub const TB_SAMP1: u16 = 9;
    pub const TB_SONG_NAME: u16 = 14;
}
use ids::*;
use crate::ft2_inst_ed::{hideInstEditor, updateInstEditor, updateNewInstrument};
use crate::ft2_sample_ed::{hideSampleEditor, updateSampleEditor, updateSampleEditorSample};

// cursor objects (ft2_replayer.h)
const CURSOR_NOTE: i8 = 0;
const CURSOR_VOL1: i8 = 3;
const CURSOR_VOL2: i8 = 4;
const CURSOR_EFX2: i8 = 7;

const TRIGGER_CALLBACK: bool = true;
const DONT_TRIGGER_CALLBACK: bool = false;
const RESTORE_SCREENS: bool = true;

// Disk Op items (ft2_diskop.h)
const DISKOP_ITEM_PATTERN: u8 = 3;
const DISKOP_ITEM_TRACK: u8 = 4;

extern "C" {
    fn calloc(n: usize, size: usize) -> *mut c_void;
    fn free(p: *mut c_void);
    fn fread(ptr: *mut c_void, size: usize, n: usize, f: *mut c_void) -> usize;
    fn fwrite(ptr: *const c_void, size: usize, n: usize, f: *mut c_void) -> usize;
    fn fclose(f: *mut c_void) -> i32;

    // not ported yet
}

// for pattern marking w/ keyboard
static mut lastChMark: i8 = 0;
static mut lastRowMark: i16 = 0;

// for pattern marking w/ mouse
static mut lastMarkX1: i32 = -1;
static mut lastMarkX2: i32 = -1;
static mut lastMarkY1: i32 = -1;
static mut lastMarkY2: i32 = -1;

const ptnNumRows: [u8; 8] = [27, 25, 20, 19, 42, 40, 31, 30];
const ptnLineSub: [u8; 8] = [13, 12, 9, 9, 20, 19, 15, 14];
const iSwitchExtW: [u8; 4] = [40, 40, 40, 39];
const iSwitchExtY: [u8; 8] = [2, 2, 2, 2, 19, 19, 19, 19];
const iSwitchY: [u8; 8] = [2, 19, 36, 53, 73, 90, 107, 124];
const iSwitchExtX: [u16; 4] = [221, 262, 303, 344];

static mut lastMouseX: i32 = 0;
static mut lastMouseY: i32 = 0;
static mut last_TimeH: i32 = 0;
static mut last_TimeM: i32 = 0;
static mut last_TimeS: i32 = 0;

/// The block mark (globalized; volatile in the C).
#[no_mangle]
pub static mut pattMark: PattMark = PattMark { markX1: 0, markX2: 0, markY1: 0, markY2: 0 };

/// Reads the block mark.
#[inline]
pub(crate) unsafe fn getPattMark() -> PattMark {
    read_volatile(addr_of!(pattMark))
}

#[inline]
unsafe fn setPattMark(m: PattMark) {
    write_volatile(addr_of_mut!(pattMark), m);
}

/// Runs `f` with the audio locked (unless it already is).
unsafe fn withAudioLocked<R>(f: impl FnOnce() -> R) -> R {
    let audioWasntLocked = !read_volatile(addr_of!(audio.locked));
    if audioWasntLocked {
        lockAudio();
    }
    let r = f();
    if audioWasntLocked {
        unlockAudio();
    }
    r
}

/* ------------------------------ patterns ------------------------------- */

/// For tracker use only, not in loader!
#[no_mangle]
pub unsafe extern "C" fn allocatePattern(pattNum: u16) -> bool {
    withAudioLocked(|| unsafe {
        if pattern[pattNum as usize].is_null() {
            /* Original FT2 allocates only the amount of rows needed, but we don't
            ** do that to avoid out of boundary row look-up between out-of-sync replayer
            ** state and tracker state (yes it used to happen, rarely). We're not wasting
            ** too much RAM for a modern computer anyway. Worst case: 256 allocated
            ** patterns would be ~10MB.
            **/
            let p = calloc((MAX_PATT_LEN * TRACK_WIDTH) + 16, 1) as *mut Note;
            if p.is_null() {
                return false;
            }
            pattern[pattNum as usize] = p;

            song.currNumRows = patternNumRows[pattNum as usize];
        }
        true
    })
}

/// For tracker use only, not in loader!
#[no_mangle]
pub unsafe extern "C" fn killPatternIfUnused(pattNum: u16) {
    withAudioLocked(|| unsafe {
        if patternEmpty(pattNum) && !pattern[pattNum as usize].is_null() {
            free(pattern[pattNum as usize] as *mut c_void);
            pattern[pattNum as usize] = std::ptr::null_mut();
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn getMaxVisibleChannels() -> u8 {
    let i = config.ptnMaxChannels as usize;
    if config.ptnShowVolColumn != 0 {
        maxVisibleChans1[i] as u8
    } else {
        maxVisibleChans2[i] as u8
    }
}

#[no_mangle]
pub unsafe extern "C" fn updatePatternWidth() {
    if ui.numChannelsShown > ui.maxVisibleChannels {
        ui.numChannelsShown = ui.maxVisibleChannels;
    }

    ui.patternChannelWidth = chanWidths[((ui.numChannelsShown / 2) as usize).wrapping_sub(1)] + 3;
}

/* ------------------------- advanced edit screen ------------------------ */

#[no_mangle]
pub unsafe extern "C" fn updateAdvEdit() {
    hexOutBg(92, 113, PAL_FORGRND, PAL_DESKTOP, editor.srcInstr as u32, 2);
    hexOutBg(92, 126, PAL_FORGRND, PAL_DESKTOP, editor.curInstr as u32, 2);
}

#[no_mangle]
pub unsafe extern "C" fn setAdvEditCheckBoxes() {
    checkBoxes[CB_ENABLE_MASKING as usize].checked = editor.copyMaskEnable;
    for i in 0..5 {
        checkBoxes[(CB_COPY_MASK_0 + i) as usize].checked = editor.copyMask[i as usize] != 0;
        checkBoxes[(CB_PASTE_MASK_0 + i) as usize].checked = editor.pasteMask[i as usize] != 0;
        checkBoxes[(CB_TRANSP_MASK_0 + i) as usize].checked = editor.transpMask[i as usize] != 0;
    }

    for id in CB_ENABLE_MASKING..=CB_TRANSP_MASK_4 {
        showCheckBox(id);
    }
}

unsafe fn label(x: u16, y: u16, text: &std::ffi::CStr) {
    textOutShadow(x, y, PAL_FORGRND, PAL_DSKTOP2, text.as_ptr());
}

#[no_mangle]
pub unsafe extern "C" fn drawAdvEdit() {
    drawFramework(0, 92, 110, 17, FRAMEWORK_TYPE1);
    drawFramework(0, 109, 110, 64, FRAMEWORK_TYPE1);
    drawFramework(110, 92, 124, 81, FRAMEWORK_TYPE1);
    drawFramework(234, 92, 19, 81, FRAMEWORK_TYPE1);
    drawFramework(253, 92, 19, 81, FRAMEWORK_TYPE1);
    drawFramework(272, 92, 19, 81, FRAMEWORK_TYPE1);

    label(4, 96, c"Instr. remap:");
    label(4, 113, c"Old number");
    label(4, 126, c"New number");
    label(129, 96, c"Masking enable");
    label(114, 109, c"Note");
    label(114, 122, c"Instrument number");
    label(114, 135, c"Volume column");
    label(114, 148, c"Effect digit 1");
    label(114, 161, c"Effect digit 2,3");

    charOutShadow(239, 95, PAL_FORGRND, PAL_DSKTOP2, b'C' as c_char);
    charOutShadow(258, 95, PAL_FORGRND, PAL_DSKTOP2, b'P' as c_char);
    charOutShadow(277, 95, PAL_FORGRND, PAL_DSKTOP2, b'T' as c_char);

    showPushButton(PB_REMAP_TRACK);
    showPushButton(PB_REMAP_PATTERN);
    showPushButton(PB_REMAP_SONG);
    showPushButton(PB_REMAP_BLOCK);

    setAdvEditCheckBoxes();

    updateAdvEdit();
}

#[no_mangle]
pub unsafe extern "C" fn hideAdvEdit() {
    ui.advEditShown = false;

    hidePushButton(PB_REMAP_TRACK);
    hidePushButton(PB_REMAP_PATTERN);
    hidePushButton(PB_REMAP_SONG);
    hidePushButton(PB_REMAP_BLOCK);

    for id in CB_ENABLE_MASKING..=CB_TRANSP_MASK_4 {
        hideCheckBox(id);
    }

    ui.scopesShown = true;
    drawScopeFramework();
}

#[no_mangle]
pub unsafe extern "C" fn showAdvEdit() {
    if ui.extendedPatternEditor {
        exitPatternEditorExtended();
    }

    hideTopScreen();
    showTopScreen(DONT_RESTORE_SCREENS);

    ui.advEditShown = true;
    ui.scopesShown = false;
    drawAdvEdit();
}

#[no_mangle]
pub unsafe extern "C" fn toggleAdvEdit() {
    if ui.advEditShown {
        hideAdvEdit();
    } else {
        showAdvEdit();
    }
}

/* ---------------------------- transpose screen ------------------------- */

#[no_mangle]
pub unsafe extern "C" fn drawTranspose() {
    drawFramework(0, 92, 53, 16, FRAMEWORK_TYPE1);
    drawFramework(53, 92, 119, 16, FRAMEWORK_TYPE1);
    drawFramework(172, 92, 119, 16, FRAMEWORK_TYPE1);
    drawFramework(0, 108, 53, 65, FRAMEWORK_TYPE1);
    drawFramework(53, 108, 119, 65, FRAMEWORK_TYPE1);
    drawFramework(172, 108, 119, 65, FRAMEWORK_TYPE1);

    label(4, 95, c"Transp.");
    label(58, 95, c"Current instrument");
    label(188, 95, c"All instruments");
    label(4, 114, c"Track");
    label(4, 129, c"Pattern");
    label(4, 144, c"Song");
    label(4, 159, c"Block");

    for id in PB_TRANSP_CUR_INS_TRK_UP..=PB_TRANSP_ALL_INS_BLK_12DN {
        showPushButton(id);
    }
}

#[no_mangle]
pub unsafe extern "C" fn showTranspose() {
    if ui.extendedPatternEditor {
        exitPatternEditorExtended();
    }

    hideTopScreen();
    showTopScreen(DONT_RESTORE_SCREENS);

    ui.transposeShown = true;
    ui.scopesShown = false;
    drawTranspose();
}

#[no_mangle]
pub unsafe extern "C" fn hideTranspose() {
    for id in PB_TRANSP_CUR_INS_TRK_UP..=PB_TRANSP_ALL_INS_BLK_12DN {
        hidePushButton(id);
    }

    ui.transposeShown = false;
    ui.scopesShown = true;
    drawScopeFramework();
}

#[no_mangle]
pub unsafe extern "C" fn toggleTranspose() {
    if ui.transposeShown {
        hideTranspose();
    } else {
        showTranspose();
    }
}

/* ------------------------- pattern cursor functions -------------------- */

#[no_mangle]
pub unsafe extern "C" fn cursorChannelLeft() {
    cursor.object = CURSOR_EFX2;

    if cursor.ch == 0 {
        cursor.ch = (song.numChannels - 1) as u8;
        if ui.pattChanScrollShown {
            setScrollBarPos(SB_CHAN_SCROLL, song.numChannels as u32, TRIGGER_CALLBACK);
        }
    } else {
        cursor.ch -= 1;
        if ui.pattChanScrollShown && cursor.ch < ui.channelOffset {
            scrollBarScrollUp(SB_CHAN_SCROLL, 1);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn cursorChannelRight() {
    cursor.object = CURSOR_NOTE;

    if cursor.ch as i32 >= song.numChannels - 1 {
        cursor.ch = 0;
        if ui.pattChanScrollShown {
            setScrollBarPos(SB_CHAN_SCROLL, 0, TRIGGER_CALLBACK);
        }
    } else {
        cursor.ch += 1;
        if ui.pattChanScrollShown && cursor.ch as i32 >= ui.channelOffset as i32 + ui.numChannelsShown as i32 {
            scrollBarScrollDown(SB_CHAN_SCROLL, 1);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn cursorTabLeft() {
    if cursor.object == CURSOR_NOTE {
        cursorChannelLeft();
    }

    cursor.object = CURSOR_NOTE;
    ui.updatePatternEditor = true;
}

#[no_mangle]
pub unsafe extern "C" fn cursorTabRight() {
    cursorChannelRight();
    cursor.object = CURSOR_NOTE;
    ui.updatePatternEditor = true;
}

#[no_mangle]
pub unsafe extern "C" fn chanLeft() {
    cursorChannelLeft();
    cursor.object = CURSOR_NOTE;
    ui.updatePatternEditor = true;
}

#[no_mangle]
pub unsafe extern "C" fn chanRight() {
    cursorChannelRight();
    cursor.object = CURSOR_NOTE;
    ui.updatePatternEditor = true;
}

#[no_mangle]
pub unsafe extern "C" fn cursorLeft() {
    cursor.object = cursor.object.wrapping_sub(1);

    if config.ptnShowVolColumn == 0 {
        while cursor.object == CURSOR_VOL1 || cursor.object == CURSOR_VOL2 {
            cursor.object -= 1;
        }
    }

    if cursor.object == -1 {
        cursor.object = CURSOR_EFX2;
        cursorChannelLeft();
    }

    ui.updatePatternEditor = true;
}

#[no_mangle]
pub unsafe extern "C" fn cursorRight() {
    cursor.object = cursor.object.wrapping_add(1);

    if config.ptnShowVolColumn == 0 {
        while cursor.object == CURSOR_VOL1 || cursor.object == CURSOR_VOL2 {
            cursor.object += 1;
        }
    }

    if cursor.object == 8 {
        cursor.object = CURSOR_NOTE;
        cursorChannelRight();
    }

    ui.updatePatternEditor = true;
}

#[no_mangle]
pub unsafe extern "C" fn showPatternEditor() {
    ui.patternEditorShown = true;
    updateChanNums();
    drawPatternBorders();
    ui.updatePatternEditor = true;
}

#[no_mangle]
pub unsafe extern "C" fn hidePatternEditor() {
    hideScrollBar(SB_CHAN_SCROLL);
    hidePushButton(PB_CHAN_SCROLL_LEFT);
    hidePushButton(PB_CHAN_SCROLL_RIGHT);

    ui.patternEditorShown = false;
}

/* ------------------------ extended pattern editor ---------------------- */

/// Moves the widgets for the normal/extended pattern editor layout.
unsafe fn updatePatternEditorGUI() {
    let pb = |id: u16| unsafe { &mut pushButtons[id as usize] };

    if ui.extendedPatternEditor {
        // extended pattern editor

        // instrument names
        for i in 0..8u16 {
            let t = &mut textBoxes[(TB_INST1 + i) as usize];
            if i < 4 {
                t.x = 406;
                t.y = 5 + (i * 11);
            } else {
                t.x = 529;
                t.y = 5 + ((i - 4) * 11);
            }

            t.w = 99;
            t.renderW = t.w.wrapping_sub(t.tx as u16 * 2);
        }

        scrollBars[SB_POS_ED as usize].h = 23;

        pb(PB_POSED_POS_DOWN).y = 38;
        pb(PB_POSED_PATT_UP).y = 20;
        pb(PB_POSED_PATT_DOWN).y = 20;
        pb(PB_POSED_DEL).y = 35;
        let p = pb(PB_SWAP_BANK);
        p.caption = c"Swap B.".as_ptr() as *mut c_char;
        p.caption2 = std::ptr::null_mut();
        (p.x, p.y, p.w, p.h) = (162, 35, 53, 16);
        (pb(PB_POSED_LEN_UP).x, pb(PB_POSED_LEN_UP).y) = (180, 3);
        (pb(PB_POSED_LEN_DOWN).x, pb(PB_POSED_LEN_DOWN).y) = (197, 3);
        (pb(PB_POSED_REP_UP).x, pb(PB_POSED_REP_UP).y) = (180, 17);
        (pb(PB_POSED_REP_DOWN).x, pb(PB_POSED_REP_DOWN).y) = (197, 17);
        (pb(PB_PATT_UP).x, pb(PB_PATT_UP).y) = (267, 37);
        (pb(PB_PATT_DOWN).x, pb(PB_PATT_DOWN).y) = (284, 37);
        (pb(PB_PATTLEN_UP).x, pb(PB_PATTLEN_UP).y) = (348, 37);
        (pb(PB_PATTLEN_DOWN).x, pb(PB_PATTLEN_DOWN).y) = (365, 37);

        // instrument switcher
        for i in 0..16usize {
            let p = pb(PB_RANGE1 + i as u16);
            p.w = iSwitchExtW[i & 3] as u16;
            p.x = iSwitchExtX[i & 3];
            p.y = iSwitchExtY[i & 7] as u16;
        }
    } else {
        // instrument names
        for i in 0..8u16 {
            let t = &mut textBoxes[(TB_INST1 + i) as usize];
            t.y = 5 + (i * 11);
            t.x = 446;
            t.w = 140;
            t.renderW = t.w.wrapping_sub(t.tx as u16 * 2);
        }

        // normal pattern editor

        scrollBars[SB_POS_ED as usize].h = 21;

        pb(PB_POSED_POS_DOWN).y = 36;
        pb(PB_POSED_PATT_UP).y = 19;
        pb(PB_POSED_PATT_DOWN).y = 19;
        pb(PB_POSED_DEL).y = 33;
        let p = pb(PB_SWAP_BANK);
        p.caption = c"Swap".as_ptr() as *mut c_char;
        p.caption2 = c"Bank".as_ptr() as *mut c_char;
        (p.x, p.y, p.w, p.h) = (590, 144, 39, 27);
        (pb(PB_POSED_LEN_UP).x, pb(PB_POSED_LEN_UP).y) = (74, 50);
        (pb(PB_POSED_LEN_DOWN).x, pb(PB_POSED_LEN_DOWN).y) = (91, 50);
        (pb(PB_POSED_REP_UP).x, pb(PB_POSED_REP_UP).y) = (74, 62);
        (pb(PB_POSED_REP_DOWN).x, pb(PB_POSED_REP_DOWN).y) = (91, 62);
        (pb(PB_PATT_UP).x, pb(PB_PATT_UP).y) = (253, 34);
        (pb(PB_PATT_DOWN).x, pb(PB_PATT_DOWN).y) = (270, 34);
        (pb(PB_PATTLEN_UP).x, pb(PB_PATTLEN_UP).y) = (253, 48);
        (pb(PB_PATTLEN_DOWN).x, pb(PB_PATTLEN_DOWN).y) = (270, 48);

        // instrument switcher
        for i in 0..16usize {
            let p = pb(PB_RANGE1 + i as u16);
            p.w = 39;
            p.x = 590;
            p.y = iSwitchY[i & 7] as u16;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn patternEditorExtended() {
    // backup old screen flags
    ui._aboutScreenShown = ui.aboutScreenShown;
    ui._helpScreenShown = ui.helpScreenShown;
    ui._configScreenShown = ui.configScreenShown;
    ui._diskOpShown = ui.diskOpShown;
    ui._nibblesShown = ui.nibblesShown;
    ui._transposeShown = ui.transposeShown;
    ui._instEditorShown = ui.instEditorShown;
    ui._instEditorExtShown = ui.instEditorExtShown;
    ui._sampleEditorExtShown = ui.sampleEditorExtShown;
    ui._sampleEditorEffectsShown = ui.sampleEditorEffectsShown;
    ui._patternEditorShown = ui.patternEditorShown;
    ui._sampleEditorShown = ui.sampleEditorShown;
    ui._advEditShown = ui.advEditShown;
    ui._wavRendererShown = ui.wavRendererShown;
    ui._trimScreenShown = ui.trimScreenShown;

    hideTopScreen();
    hideSampleEditor();
    hideInstEditor();

    ui.extendedPatternEditor = true;
    ui.patternEditorShown = true;
    updatePatternEditorGUI(); // change pattern editor layout (based on ui.extended flag)
    ui.updatePatternEditor = true; // redraw pattern editor

    drawFramework(0, 0, 112, 53, FRAMEWORK_TYPE1);
    drawFramework(112, 0, 106, 33, FRAMEWORK_TYPE1);
    drawFramework(112, 33, 106, 20, FRAMEWORK_TYPE1);
    drawFramework(218, 0, 168, 53, FRAMEWORK_TYPE1);

    // pos ed. stuff

    drawFramework(2, 2, 51, 20, FRAMEWORK_TYPE2);
    drawFramework(2, 31, 51, 20, FRAMEWORK_TYPE2);

    drawFramework(0, 53, SCREEN_W as u16, 15, FRAMEWORK_TYPE1);

    showScrollBar(SB_POS_ED);

    for id in [
        PB_POSED_POS_UP,
        PB_POSED_POS_DOWN,
        PB_POSED_INS,
        PB_POSED_PATT_UP,
        PB_POSED_PATT_DOWN,
        PB_POSED_DEL,
        PB_POSED_LEN_UP,
        PB_POSED_LEN_DOWN,
        PB_POSED_REP_UP,
        PB_POSED_REP_DOWN,
        PB_SWAP_BANK,
        PB_PATT_UP,
        PB_PATT_DOWN,
        PB_PATTLEN_UP,
        PB_PATTLEN_DOWN,
        PB_EXIT_EXT_PATT,
    ] {
        showPushButton(id);
    }

    label(116, 5, c"Sng.len.");
    label(116, 19, c"Repst.");
    label(222, 39, c"Ptn.");
    label(305, 39, c"Ln.");

    label(4, 56, c"Global volume");
    label(545, 56, c"Time");
    charOutShadow(591, 56, PAL_FORGRND, PAL_DSKTOP2, b':' as c_char);
    charOutShadow(611, 56, PAL_FORGRND, PAL_DSKTOP2, b':' as c_char);

    ui.instrSwitcherShown = true;
    showInstrumentSwitcher();

    drawSongLength();
    drawSongLoopStart();
    drawEditPattern(editor.editPattern);
    drawPatternLength(editor.editPattern);
    drawPosEdNums(editor.songPos);
    ui.updatePosSections = true;

    // kludge to fix scrollbar thumb when the scrollbar height changes during playback
    if songPlaying {
        setScrollBarPos(SB_POS_ED, editor.songPos as u32, DONT_TRIGGER_CALLBACK);
    }
}

#[no_mangle]
pub unsafe extern "C" fn exitPatternEditorExtended() {
    ui.extendedPatternEditor = false;
    updatePatternEditorGUI();
    hidePushButton(PB_EXIT_EXT_PATT);

    // set back old screen flags
    ui.aboutScreenShown = ui._aboutScreenShown;
    ui.helpScreenShown = ui._helpScreenShown;
    ui.configScreenShown = ui._configScreenShown;
    ui.diskOpShown = ui._diskOpShown;
    ui.nibblesShown = ui._nibblesShown;
    ui.transposeShown = ui._transposeShown;
    ui.instEditorShown = ui._instEditorShown;
    ui.instEditorExtShown = ui._instEditorExtShown;
    ui.sampleEditorExtShown = ui._sampleEditorExtShown;
    ui.sampleEditorEffectsShown = ui._sampleEditorEffectsShown;
    ui.patternEditorShown = ui._patternEditorShown;
    ui.sampleEditorShown = ui._sampleEditorShown;
    ui.advEditShown = ui._advEditShown;
    ui.wavRendererShown = ui._wavRendererShown;
    // (the C assigned trimScreenShown to itself; showTopScreen() below sets
    // these from ui.oldTopLeftScreen anyway)
    ui.trimScreenShown = ui._trimScreenShown;

    showTopScreen(RESTORE_SCREENS);
    showBottomScreen();

    // kludge to fix scrollbar thumb when the scrollbar height changes during playback
    if songPlaying {
        setScrollBarPos(SB_POS_ED, editor.songPos as u32, DONT_TRIGGER_CALLBACK);
    }
}

#[no_mangle]
pub unsafe extern "C" fn togglePatternEditorExtended() {
    if ui.extendedPatternEditor {
        exitPatternEditorExtended();
    } else {
        patternEditorExtended();
    }
}

/* ---------------------------- block marking ---------------------------- */

#[no_mangle]
pub unsafe extern "C" fn clearPattMark() {
    setPattMark(PattMark::default());

    lastMarkX1 = -1;
    lastMarkX2 = -1;
    lastMarkY1 = -1;
    lastMarkY2 = -1;
}

/// C's CLAMP() (the high limit wins).
#[inline]
fn clamp16(x: i16, low: i16, high: i16) -> i16 {
    if x > high {
        high
    } else if x < low {
        low
    } else {
        x
    }
}

#[no_mangle]
pub unsafe extern "C" fn checkMarkLimits() {
    let m = getPattMark();

    let limitY = patternNumRows[editor.editPattern as usize];
    let markY1 = clamp16(m.markY1, 0, limitY);
    let markY2 = clamp16(m.markY2, 0, limitY);

    let limitX = (song.numChannels - 1) as i16;
    let mut markX1 = clamp16(m.markX1, 0, limitX);
    let markX2 = clamp16(m.markX2, 0, limitX);

    // XXX: will probably never happen? FT2 has this in CheckMarkLimits() though...
    if markX1 > markX2 {
        markX1 = markX2;
    }

    setPattMark(PattMark { markX1, markX2, markY1, markY2 });
}

/// The channel at the mouse x (for pattern marking).
unsafe fn mouseXToCh() -> i8 {
    if ui.patternChannelWidth == 0 {
        return 0;
    }

    let mouseX = (mouse.x - 29).clamp(0, 573);

    let chEnd = (ui.channelOffset as i32 + ui.numChannelsShown as i32 - 1) as i8;

    let ch = (ui.channelOffset as i32 + (mouseX / ui.patternChannelWidth as i32)) as i8;
    let mut ch = if ch > chEnd { chEnd } else { ch.max(0) };

    // in some setups there can be non-used channels to the right, do clamping
    if ch as i32 >= song.numChannels {
        ch = (song.numChannels - 1) as i8;
    }

    ch
}

/// The row at the mouse y (for pattern marking).
unsafe fn mouseYToRow() -> i16 {
    let pcm = &pattCoordMouseTable[config.ptnStretch as usize][ui.pattChanScrollShown as usize][ui.extendedPatternEditor as usize];

    // clamp mouse y to boundaries
    let maxY: i32 = if ui.pattChanScrollShown { 382 } else { 396 };
    let my = (if mouse.y > maxY { maxY } else { mouse.y.max(pcm.upper_rows_y as i32) }) as i16;

    let charHeight: i16 = if config.ptnStretch != 0 { 11 } else { 8 };

    // test top/middle/bottom rows
    if my < pcm.mid_row_y as i16 {
        // top rows
        let row = editor.row - (pcm.num_upper_rows as i16 - ((my - pcm.upper_rows_y as i16) / charHeight));
        row.max(0)
    } else if my >= pcm.mid_row_y as i16 && my <= pcm.mid_row_y as i16 + 10 {
        // current row (middle)
        editor.row
    } else {
        // bottom rows
        let mut row = (editor.row + 1) + ((my - pcm.lower_rows_y as i16) / charHeight);

        // prevent being able to mark the next unseen row on the bottom (in some configurations)
        let mode = (ui.extendedPatternEditor as usize * 4) + (config.ptnStretch as usize * 2) + ui.pattChanScrollShown as usize;

        let maxRow = (ptnNumRows[mode] as i16 + (editor.row - ptnLineSub[mode] as i16)) - 1;
        if row > maxRow {
            row = maxRow;
        }

        // clamp to pattern length
        let patternLen = patternNumRows[editor.editPattern as usize];
        if row >= patternLen {
            row = patternLen - 1;
        }

        row
    }
}

#[no_mangle]
pub unsafe extern "C" fn handlePatternDataMouseDown(mouseButtonHeld: bool) {
    // non-FT2 feature: Use right mouse button to remove pattern marking
    if mouse.rightButtonPressed {
        clearPattMark();
        ui.updatePatternEditor = true;
        return;
    }

    if !mouseButtonHeld {
        // we clicked inside the pattern data area for the first time, set initial vars

        mouse.lastUsedObjectType = OBJECT_PATTERNMARK;

        lastMouseX = mouse.x;
        lastMouseY = mouse.y;

        lastChMark = mouseXToCh();
        lastRowMark = mouseYToRow();

        setPattMark(PattMark {
            markX1: lastChMark as i16,
            markX2: lastChMark as i16,
            markY1: lastRowMark,
            markY2: lastRowMark + 1,
        });

        checkMarkLimits();

        ui.updatePatternEditor = true;
        return;
    }

    // we're holding down the mouse button inside the pattern data area

    let mut forceMarking = songPlaying;

    // scroll left/right with mouse
    if ui.pattChanScrollShown {
        if mouse.x < 29 {
            scrollBarScrollUp(SB_CHAN_SCROLL, 1);
            forceMarking = true;
        } else if mouse.x > 604 {
            scrollBarScrollDown(SB_CHAN_SCROLL, 1);
            forceMarking = true;
        }
    }

    // mark channels
    if forceMarking || lastMouseX != mouse.x {
        lastMouseX = mouse.x;

        let chTmp = mouseXToCh();
        let mut m = getPattMark();
        if chTmp < lastChMark {
            m.markX1 = chTmp as i16;
            m.markX2 = lastChMark as i16;
        } else {
            m.markX2 = chTmp as i16;
            m.markX1 = lastChMark as i16;
        }
        setPattMark(m);

        if lastMarkX1 != m.markX1 as i32 || lastMarkX2 != m.markX2 as i32 {
            checkMarkLimits();
            ui.updatePatternEditor = true;

            let m = getPattMark();
            lastMarkX1 = m.markX1 as i32;
            lastMarkX2 = m.markX2 as i32;
        }
    }

    // scroll down/up with mouse (if song is not playing)
    if !songPlaying {
        let y1 = if ui.extendedPatternEditor { 71 } else { 176 };
        let y2 = if ui.pattChanScrollShown { 382 } else { 396 };

        if mouse.y < y1 {
            if editor.row > 0 {
                setSongPos(-1, editor.row - 1, RESET_SONG_TICK);
            }

            forceMarking = true;
            ui.updatePatternEditor = true;
        } else if mouse.y > y2 {
            let numRows = patternNumRows[editor.editPattern as usize];
            if editor.row < numRows - 1 {
                setSongPos(-1, editor.row + 1, RESET_SONG_TICK);
            }

            forceMarking = true;
            ui.updatePatternEditor = true;
        }
    }

    // mark rows
    if forceMarking || lastMouseY != mouse.y {
        lastMouseY = mouse.y;

        let rowTmp = mouseYToRow();
        let mut m = getPattMark();
        if rowTmp < lastRowMark {
            m.markY1 = rowTmp;
            m.markY2 = lastRowMark + 1;
        } else {
            m.markY2 = rowTmp + 1;
            m.markY1 = lastRowMark;
        }
        setPattMark(m);

        if lastMarkY1 != m.markY1 as i32 || lastMarkY2 != m.markY2 as i32 {
            checkMarkLimits();
            ui.updatePatternEditor = true;

            let m = getPattMark();
            lastMarkY1 = m.markY1 as i32;
            lastMarkY2 = m.markY2 as i32;
        }
    }
}

/* ----------------------------- row movement ---------------------------- */

#[no_mangle]
pub unsafe extern "C" fn rowOneUpWrap() {
    withAudioLocked(|| unsafe {
        if song.currNumRows > 0 {
            song.row = ((song.row as i32 - 1 + song.currNumRows as i32) % song.currNumRows as i32) as i16;

            if !songPlaying {
                editor.row = song.row as u8 as i16;
                ui.updatePatternEditor = true;
            }
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn rowOneDownWrap() {
    withAudioLocked(|| unsafe {
        if songPlaying {
            song.tick = 2;
        } else if song.currNumRows > 0 {
            song.row = ((song.row as i32 + 1 + song.currNumRows as i32) % song.currNumRows as i32) as i16;
            editor.row = song.row as u8 as i16;
            ui.updatePatternEditor = true;
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn rowUp(amount: u16) {
    withAudioLocked(|| unsafe {
        song.row = (song.row as i32 - amount as i32) as i16;
        if song.row < 0 {
            song.row = 0;
        }

        if !songPlaying {
            editor.row = song.row as u8 as i16;
            ui.updatePatternEditor = true;
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn rowDown(amount: u16) {
    withAudioLocked(|| unsafe {
        song.row = (song.row as i32 + amount as i32) as i16;
        if song.row >= song.currNumRows {
            song.row = song.currNumRows - 1;
        }

        if !songPlaying {
            editor.row = song.row as u8 as i16;
            ui.updatePatternEditor = true;
        }
    });
}

/* ----------------------- block marking (keyboard) ---------------------- */

/// A one-channel, one-row mark at `ch`, `row`.
fn markAt(ch: i8, row: i16) -> PattMark {
    PattMark { markX1: ch as i16, markX2: ch as i16, markY1: row, markY2: row + 1 }
}

#[no_mangle]
pub unsafe extern "C" fn keybPattMarkUp() {
    let xPos = cursor.ch as i8;
    let row = editor.row;
    let mut m = getPattMark();

    if xPos as i16 != m.markX1 && xPos as i16 != m.markX2 {
        m = markAt(xPos, row);
    }

    if row == m.markY1 - 1 {
        m.markY1 = row;
    } else if row == m.markY2 {
        m.markY2 = row - 1;
    } else if row != m.markY1 && row != m.markY2 {
        m = markAt(xPos, row);
    }

    setPattMark(m);
    checkMarkLimits();
    rowOneUpWrap();
}

#[no_mangle]
pub unsafe extern "C" fn keybPattMarkDown() {
    let xPos = cursor.ch as i8;
    let row = editor.row;
    let mut m = getPattMark();

    if xPos as i16 != m.markX1 && xPos as i16 != m.markX2 {
        m = markAt(xPos, row);
    }

    if row == m.markY2 {
        m.markY2 = row + 1;
    } else if row == m.markY1 - 1 {
        m.markY1 = row + 2;
    } else if row != m.markY1 && row != m.markY2 {
        m = markAt(xPos, row);
    }

    setPattMark(m);
    checkMarkLimits();
    rowOneDownWrap();
}

#[no_mangle]
pub unsafe extern "C" fn keybPattMarkLeft() {
    let xPos = cursor.ch as i8 as i16;
    let row = editor.row;
    let mut m = getPattMark();

    if row != m.markY1 - 1 && row != m.markY2 {
        m.markY1 = row - 1;
        m.markY2 = row;
    }

    if xPos == m.markX1 {
        m.markX1 = xPos - 1;
    } else if xPos == m.markX2 {
        m.markX2 = xPos - 1;
    } else {
        m = PattMark { markX1: xPos - 1, markX2: xPos, markY1: row - 1, markY2: row };
    }

    setPattMark(m);
    checkMarkLimits();
    chanLeft();
}

#[no_mangle]
pub unsafe extern "C" fn keybPattMarkRight() {
    let xPos = cursor.ch as i8 as i16;
    let row = editor.row;
    let mut m = getPattMark();

    if row != m.markY1 - 1 && row != m.markY2 {
        m.markY1 = row - 1;
        m.markY2 = row;
    }

    if xPos == m.markX2 {
        m.markX2 = xPos + 1;
    } else if xPos == m.markX1 {
        m.markX1 = xPos + 1;
    } else {
        m = PattMark { markX1: xPos, markX2: xPos + 1, markY1: row - 1, markY2: row };
    }

    setPattMark(m);
    checkMarkLimits();
    chanRight();
}

/* -------------------------- track/pattern files ------------------------ */

unsafe fn message(text: &std::ffi::CStr) {
    okBox(0, c"System message".as_ptr(), text.as_ptr(), None);
}

const LOAD_ERROR: &std::ffi::CStr = c"General I/O error during loading! Is the file in use?";
const SAVE_ERROR: &std::ffi::CStr = c"General I/O error during saving! Is the file in use?";

/// The .xt/.xp header: version, number of rows (little endian u16s).
unsafe fn readHeader(f: *mut c_void) -> Option<(u16, u16)> {
    let mut h = [0u8; 4];
    (fread(h.as_mut_ptr() as *mut c_void, 1, 4, f) == 4)
        .then(|| (u16::from_ne_bytes([h[0], h[1]]), u16::from_ne_bytes([h[2], h[3]])))
}

/// Removes illegal values from loaded pattern data (FT2 doesn't do this!);
/// `maxInstr` is what too high instrument numbers become.
fn sanitizeNote(p: &mut Note, maxInstr: u8) {
    if p.note > 97 {
        p.note = 0;
    }

    if p.instr > 128 {
        p.instr = maxInstr;
    }

    if p.efx > 35 {
        p.efx = 0;
        p.efxData = 0;
    }
}

#[no_mangle]
pub unsafe extern "C" fn loadTrack(filenameU: *mut Unichar) -> bool {
    let mut loadBuff = [Note { note: 0, instr: 0, vol: 0, efx: 0, efxData: 0 }; MAX_PATT_LEN];

    let f = ufopen(filenameU, "rb");
    if f.is_null() {
        message(LOAD_ERROR);
        return false;
    }

    let ok = 'load: {
        let Some((version, mut hNumRows)) = readHeader(f) else {
            message(LOAD_ERROR);
            break 'load false;
        };

        if version != 1 {
            message(c"Incompatible format version!");
            break 'load false;
        }

        if hNumRows as usize > MAX_PATT_LEN {
            hNumRows = MAX_PATT_LEN as u16;
        }

        let mut numRows = patternNumRows[editor.editPattern as usize];
        if numRows as i32 > hNumRows as i32 {
            numRows = hNumRows as i16;
        }

        let bytes = (numRows as isize * std::mem::size_of::<Note>() as isize) as usize;
        if fread(loadBuff.as_mut_ptr() as *mut c_void, bytes, 1, f) != 1 {
            message(LOAD_ERROR);
            break 'load false;
        }

        if !allocatePattern(editor.editPattern) {
            message(c"Not enough memory!");
            break 'load false;
        }

        lockMixerCallback();
        for (i, n) in loadBuff.iter().enumerate().take(numRows.max(0) as usize) {
            let p = &mut *pattern[editor.editPattern as usize].add((i * MAX_CHANNELS) + cursor.ch as usize);
            *p = *n;
            sanitizeNote(p, 0);
        }
        unlockMixerCallback();
        true
    };

    fclose(f);
    if !ok {
        return false;
    }

    ui.updatePatternEditor = true;
    ui.updatePosSections = true;

    diskOpSetFilename(DISKOP_ITEM_TRACK, filenameU);
    setSongModifiedFlag();

    true
}

#[no_mangle]
pub unsafe extern "C" fn saveTrack(filenameU: *mut Unichar) -> bool {
    let p = pattern[editor.editPattern as usize];
    if p.is_null() {
        message(c"The current pattern is empty!");
        return false;
    }

    let f = ufopen(filenameU, "wb");
    if f.is_null() {
        message(SAVE_ERROR);
        return false;
    }

    let numRows = patternNumRows[editor.editPattern as usize] as u16;
    let mut h = [0u8; 4];
    h[..2].copy_from_slice(&1u16.to_ne_bytes());
    h[2..].copy_from_slice(&numRows.to_ne_bytes());

    let saveBuff: Vec<Note> = (0..numRows as usize).map(|i| unsafe { *p.add((i * MAX_CHANNELS) + cursor.ch as usize) }).collect();

    if fwrite(h.as_ptr() as *const c_void, 4, 1, f) != 1 {
        fclose(f);
        message(SAVE_ERROR);
        return false;
    }

    if fwrite(saveBuff.as_ptr() as *const c_void, numRows as usize * std::mem::size_of::<Note>(), 1, f) != 1 {
        fclose(f);
        message(SAVE_ERROR);
        return false;
    }

    fclose(f);
    true
}

#[no_mangle]
pub unsafe extern "C" fn loadPattern(filenameU: *mut Unichar) -> bool {
    let f = ufopen(filenameU, "rb");
    if f.is_null() {
        message(LOAD_ERROR);
        return false;
    }

    let ok = 'load: {
        if !allocatePattern(editor.editPattern) {
            message(c"Not enough memory!");
            break 'load false;
        }

        let Some((version, mut hNumRows)) = readHeader(f) else {
            message(LOAD_ERROR);
            break 'load false;
        };

        if version != 1 {
            message(c"Incompatible format version!");
            break 'load false;
        }

        if hNumRows as usize > MAX_PATT_LEN {
            hNumRows = MAX_PATT_LEN as u16;
        }

        lockMixerCallback();

        let p = pattern[editor.editPattern as usize];
        if fread(p as *mut c_void, hNumRows as usize * TRACK_WIDTH, 1, f) != 1 {
            unlockMixerCallback();
            message(LOAD_ERROR);
            break 'load false;
        }

        // sanitize data (FT2 doesn't do this!)
        for i in 0..hNumRows as usize * MAX_CHANNELS {
            sanitizeNote(&mut *p.add(i), 128);
        }

        // set new pattern length (FT2 doesn't do this, strange...)
        patternNumRows[editor.editPattern as usize] = hNumRows as i16;
        song.currNumRows = hNumRows as i16;

        if song.row >= song.currNumRows {
            song.row = song.currNumRows - 1;
            if !songPlaying {
                editor.row = song.row;
            }
        }

        unlockMixerCallback();
        true
    };

    fclose(f);
    if !ok {
        return false;
    }

    ui.updatePatternEditor = true;
    ui.updatePosSections = true;

    diskOpSetFilename(DISKOP_ITEM_PATTERN, filenameU);
    setSongModifiedFlag();

    true
}

#[no_mangle]
pub unsafe extern "C" fn savePattern(filenameU: *mut Unichar) -> bool {
    let p = pattern[editor.editPattern as usize];
    if p.is_null() {
        message(c"The current pattern is empty!");
        return false;
    }

    let f = ufopen(filenameU, "wb");
    if f.is_null() {
        message(SAVE_ERROR);
        return false;
    }

    let numRows = patternNumRows[editor.editPattern as usize] as u16;
    let mut h = [0u8; 4];
    h[..2].copy_from_slice(&1u16.to_ne_bytes());
    h[2..].copy_from_slice(&numRows.to_ne_bytes());

    if fwrite(h.as_ptr() as *const c_void, 1, 4, f) != 4 {
        fclose(f);
        message(SAVE_ERROR);
        return false;
    }

    if fwrite(p as *const c_void, numRows as usize * TRACK_WIDTH, 1, f) != 1 {
        fclose(f);
        message(SAVE_ERROR);
        return false;
    }

    fclose(f);
    true
}

/* --------------------------- channel scrolling ------------------------- */

#[no_mangle]
pub unsafe extern "C" fn scrollChannelLeft() {
    scrollBarScrollLeft(SB_CHAN_SCROLL, 1);
}

#[no_mangle]
pub unsafe extern "C" fn scrollChannelRight() {
    scrollBarScrollRight(SB_CHAN_SCROLL, 1);
}

#[no_mangle]
pub unsafe extern "C" fn setChannelScrollPos(pos: u32) {
    if !ui.pattChanScrollShown {
        ui.channelOffset = 0;
        return;
    }

    if ui.channelOffset == pos as u8 {
        return;
    }

    ui.channelOffset = pos as u8;

    if ui.channelOffset as i32 >= song.numChannels - ui.numChannelsShown as i32 {
        ui.channelOffset = (song.numChannels - ui.numChannelsShown as i32) as u8;
    }

    if cursor.ch as i32 >= ui.channelOffset as i32 + ui.numChannelsShown as i32 {
        cursor.object = CURSOR_NOTE;
        cursor.ch = (ui.channelOffset as i32 + ui.numChannelsShown as i32 - 1) as u8;
    } else if cursor.ch < ui.channelOffset {
        cursor.object = CURSOR_NOTE;
        cursor.ch = ui.channelOffset;
    }

    ui.updatePatternEditor = true;
}

/// For ALT+q..i ALT+a..k
#[no_mangle]
pub unsafe extern "C" fn jumpToChannel(chNr: u8) {
    if ui.sampleEditorShown || ui.instEditorShown {
        return;
    }

    let chNr = (chNr as i32 % song.numChannels) as u8;
    if cursor.ch == chNr {
        return;
    }

    if ui.pattChanScrollShown {
        let end = ui.channelOffset as i32 + ui.numChannelsShown as i32;
        if chNr as i32 >= end {
            scrollBarScrollDown(SB_CHAN_SCROLL, ((chNr as i32 - end) + 1) as u32);
        } else if chNr < ui.channelOffset {
            scrollBarScrollUp(SB_CHAN_SCROLL, (ui.channelOffset - chNr) as u32);
        }
    }

    cursor.ch = chNr; // set it here since scrollBarScrollX() changes it...
    ui.updatePatternEditor = true;
}

/* --------------------------- position editor --------------------------- */

#[no_mangle]
pub unsafe extern "C" fn sbPosEdPos(pos: u32) {
    withAudioLocked(|| unsafe {
        if song.songPos != pos as i16 {
            setNewSongPos(pos as i16 as i32);
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn pbPosEdPosUp() {
    incSongPos();
}

#[no_mangle]
pub unsafe extern "C" fn pbPosEdPosDown() {
    decSongPos();
}

#[no_mangle]
pub unsafe extern "C" fn pbPosEdIns() {
    if song.songLength >= 255 {
        return;
    }

    lockMixerCallback();

    let songPos = song.songPos as u16 as usize;
    let oldPatt = song.orders[songPos];
    for i in 0..255usize.wrapping_sub(songPos) {
        song.orders[255 - i] = song.orders[254 - i];
    }
    song.orders[songPos] = oldPatt;

    song.songLength += 1;

    ui.updatePosSections = true;
    ui.updatePosEdScrollBar = true;
    setSongModifiedFlag();

    unlockMixerCallback();
}

#[no_mangle]
pub unsafe extern "C" fn pbPosEdDel() {
    if song.songLength <= 1 {
        return;
    }

    lockMixerCallback();

    let oldPattern = song.orders[song.songPos as u16 as usize];

    if song.songPos < 254 {
        let songPos = song.songPos as usize;
        for i in 0..254 - songPos {
            song.orders[songPos + i] = song.orders[songPos + 1 + i];
        }
    }

    song.songLength -= 1;
    if song.songLoopStart >= song.songLength {
        song.songLoopStart = song.songLength - 1;
    }

    if song.songPos as i32 > song.songLength as i32 - 1 {
        song.songPos = (song.songLength - 1) as i16;
        editor.songPos = song.songPos;
    }

    if song.orders[song.songPos as u16 as usize] != oldPattern {
        setSongPos(song.songPos, -1, DONT_RESET_SONG_TICK);
        ui.updatePatternEditor = true;
    }

    unlockMixerCallback();

    ui.updatePosSections = true;
    ui.updatePosEdScrollBar = true;
    setSongModifiedFlag();
}

/// The song's current pattern changed: rows, edit pattern and mark follow.
unsafe fn newPattNum() {
    song.currNumRows = patternNumRows[song.pattNum as u16 as usize];
    if song.row >= song.currNumRows {
        song.row = song.currNumRows - 1;
        if !songPlaying {
            editor.row = song.row;
        }
    }

    if !songPlaying {
        editor.editPattern = song.pattNum as u8 as u16;
    }

    checkMarkLimits();
    ui.updatePatternEditor = true;
    ui.updatePosSections = true;
}

#[no_mangle]
pub unsafe extern "C" fn pbPosEdPattUp() {
    let pos = song.songPos as u16 as usize;
    if song.orders[pos] == 255 {
        return;
    }

    lockMixerCallback();
    song.orders[pos] += 1;
    song.pattNum = song.orders[pos] as i16;
    newPattNum();
    setSongModifiedFlag();
    unlockMixerCallback();
}

#[no_mangle]
pub unsafe extern "C" fn pbPosEdPattDown() {
    let pos = song.songPos as u16 as usize;
    if song.orders[pos] == 0 {
        return;
    }

    lockMixerCallback();
    song.orders[pos] -= 1;
    song.pattNum = song.orders[pos] as i16;
    newPattNum();
    setSongModifiedFlag();
    unlockMixerCallback();
}

#[no_mangle]
pub unsafe extern "C" fn pbPosEdLenUp() {
    if song.songLength >= 255 {
        return;
    }

    withAudioLocked(|| unsafe {
        song.songLength += 1;

        ui.updatePosSections = true;
        ui.updatePosEdScrollBar = true;
        setSongModifiedFlag();
    });
}

#[no_mangle]
pub unsafe extern "C" fn pbPosEdLenDown() {
    if song.songLength <= 1 {
        return;
    }

    withAudioLocked(|| unsafe {
        song.songLength -= 1;
        if song.songLoopStart >= song.songLength {
            song.songLoopStart = song.songLength - 1;
        }

        if song.songPos as i32 >= song.songLength as i32 {
            song.songPos = (song.songLength - 1) as i16;
            setSongPos(song.songPos, -1, DONT_RESET_SONG_TICK);
        }

        ui.updatePosSections = true;
        ui.updatePosEdScrollBar = true;
        setSongModifiedFlag();
    });
}

#[no_mangle]
pub unsafe extern "C" fn pbPosEdRepSUp() {
    withAudioLocked(|| unsafe {
        if (song.songLoopStart as i32) < song.songLength as i32 - 1 {
            song.songLoopStart += 1;
            ui.updatePosSections = true;
            setSongModifiedFlag();
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn pbPosEdRepSDown() {
    withAudioLocked(|| unsafe {
        if song.songLoopStart > 0 {
            song.songLoopStart -= 1;
            ui.updatePosSections = true;
            setSongModifiedFlag();
        }
    });
}

/* ------------------------- song/pattern buttons ------------------------ */

#[no_mangle]
pub unsafe extern "C" fn pbBPMUp() {
    if song.BPM == 255 {
        return;
    }

    withAudioLocked(|| unsafe {
        if song.BPM < 255 {
            song.BPM += 1;
            setMixerBPM(song.BPM as i32);

            // if song is playing, the update is handled in the audio/video sync queue
            if !songPlaying {
                editor.BPM = song.BPM;
                drawSongBPM(song.BPM);
            }
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn pbBPMDown() {
    if song.BPM == 32 {
        return;
    }

    withAudioLocked(|| unsafe {
        if song.BPM > 32 {
            song.BPM -= 1;
            setMixerBPM(song.BPM as i32);

            // if song is playing, the update is handled in the audio/video sync queue
            if !songPlaying {
                editor.BPM = song.BPM;
                drawSongBPM(editor.BPM);
            }
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn pbSpeedUp() {
    if song.speed == 31 {
        return;
    }

    withAudioLocked(|| unsafe {
        if song.speed < 31 {
            song.speed += 1;

            // if song is playing, the update is handled in the audio/video sync queue
            if !songPlaying {
                editor.speed = song.speed;
                drawSongSpeed(editor.speed);
            }
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn pbSpeedDown() {
    if song.speed == 0 {
        return;
    }

    withAudioLocked(|| unsafe {
        if song.speed > 0 {
            song.speed -= 1;

            // if song is playing, the update is handled in the audio/video sync queue
            if !songPlaying {
                editor.speed = song.speed;
                drawSongSpeed(editor.speed);
            }
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn pbIncAdd() {
    if editor.editRowSkip == 16 {
        editor.editRowSkip = 0;
    } else {
        editor.editRowSkip += 1;
    }

    drawIDAdd();
}

#[no_mangle]
pub unsafe extern "C" fn pbDecAdd() {
    if editor.editRowSkip == 0 {
        editor.editRowSkip = 16;
    } else {
        editor.editRowSkip -= 1;
    }

    drawIDAdd();
}

/// After adding/removing channels: the top screens and the pattern editor.
unsafe fn redrawAfterChannels() {
    hideTopScreen();
    showTopLeftMainScreen(RESTORE_SCREENS);
    showTopRightMainScreen();

    if ui.patternEditorShown {
        showPatternEditor();
    }

    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn pbAddChan() {
    if song.numChannels > 30 {
        return;
    }

    lockMixerCallback();
    song.numChannels += 2;
    redrawAfterChannels();
    unlockMixerCallback();
}

#[no_mangle]
pub unsafe extern "C" fn pbSubChan() {
    if song.numChannels < 4 {
        return;
    }

    lockMixerCallback();
    song.numChannels -= 2;
    checkMarkLimits();
    redrawAfterChannels();
    unlockMixerCallback();
}

#[no_mangle]
pub unsafe extern "C" fn pbEditPattUp() {
    withAudioLocked(|| unsafe {
        if song.pattNum < 255 {
            song.pattNum += 1;
            newPattNum();
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn pbEditPattDown() {
    withAudioLocked(|| unsafe {
        if song.pattNum > 0 {
            song.pattNum -= 1;
            newPattNum();
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn pbPattLenUp() {
    let numRows = patternNumRows[editor.editPattern as usize] as u16;
    if numRows as usize >= MAX_PATT_LEN {
        return;
    }

    withAudioLocked(|| unsafe {
        song.pattNum = editor.editPattern as i16; // kludge
        setPatternLen(editor.editPattern, (numRows + 1) as i16);

        ui.updatePatternEditor = true;
        ui.updatePosSections = true;
        setSongModifiedFlag();
    });
}

#[no_mangle]
pub unsafe extern "C" fn pbPattLenDown() {
    let numRows = patternNumRows[editor.editPattern as usize] as u16;
    if numRows <= 1 {
        return;
    }

    withAudioLocked(|| unsafe {
        song.pattNum = editor.editPattern as i16; // kludge
        setPatternLen(editor.editPattern, (numRows - 1) as i16);

        ui.updatePatternEditor = true;
        ui.updatePosSections = true;
        setSongModifiedFlag();
    });
}

/* -------------------------------- drawing ------------------------------ */

#[no_mangle]
pub unsafe extern "C" fn drawPosEdNums(songPos: i16) {
    let mut songPos = songPos;
    if songPos as i32 >= song.songLength as i32 {
        songPos = (song.songLength as i32 - 1) as i16;
    }

    // clear
    let ext = ui.extendedPatternEditor;
    if ext {
        clearRect(8, 4, 39, 16);
        fillRect(8, 23, 39, 7, PAL_DESKTOP);
        clearRect(8, 33, 39, 16);
    } else {
        clearRect(8, 4, 39, 15);
        fillRect(8, 22, 39, 7, PAL_DESKTOP);
        clearRect(8, 32, 39, 15);
    }

    let color1 = video.palette[PAL_PATTEXT as usize];
    let color2 = video.palette[PAL_FORGRND as usize];
    let step: u32 = if ext { 9 } else { 8 };
    let order = |entry: i16| unsafe { song.orders[entry as u16 as usize & 0xFF] };

    // top two
    for y in 0..2i16 {
        let entry = songPos - (2 - y);
        if entry < 0 {
            continue;
        }

        pattTwoHexOut(8, 4 + (y as u32 * step), entry as u8, color1);
        pattTwoHexOut(32, 4 + (y as u32 * step), order(entry), color1);
    }

    // middle
    let midY = if ext { 23 } else { 22 };
    pattTwoHexOut(8, midY, songPos as u8, color2);
    pattTwoHexOut(32, midY, order(songPos), color2);

    // bottom two
    let bottomY = if ext { 33 } else { 32 };
    for y in 0..2i16 {
        let entry = songPos + (1 + y);
        if entry as i32 >= song.songLength as i32 {
            break;
        }

        pattTwoHexOut(8, bottomY + (y as u32 * step), entry as u8, color1);
        pattTwoHexOut(32, bottomY + (y as u32 * step), order(entry), color1);
    }
}

#[no_mangle]
pub unsafe extern "C" fn drawSongLength() {
    let (x, y) = if ui.extendedPatternEditor { (165, 5) } else { (59, 52) };
    hexOutBg(x, y, PAL_FORGRND, PAL_DESKTOP, song.songLength as u8 as u32, 2);
}

#[no_mangle]
pub unsafe extern "C" fn drawSongLoopStart() {
    let (x, y) = if ui.extendedPatternEditor { (165, 19) } else { (59, 64) };
    hexOutBg(x, y, PAL_FORGRND, PAL_DESKTOP, song.songLoopStart as u8 as u32, 2);
}

#[no_mangle]
pub unsafe extern "C" fn drawSongBPM(val: u16) {
    if ui.extendedPatternEditor {
        return;
    }

    textOutFixed(145, 36, PAL_FORGRND, PAL_DESKTOP, dec3StrTab[val.min(255) as usize].0);
}

#[no_mangle]
pub unsafe extern "C" fn drawSongSpeed(val: u16) {
    if ui.extendedPatternEditor {
        return;
    }

    textOutFixed(152, 50, PAL_FORGRND, PAL_DESKTOP, dec2StrTab[val.min(99) as usize].0);
}

#[no_mangle]
pub unsafe extern "C" fn drawEditPattern(editPattern: u16) {
    let (x, y) = if ui.extendedPatternEditor { (252, 39) } else { (237, 36) };
    hexOutBg(x, y, PAL_FORGRND, PAL_DESKTOP, editPattern as u32, 2);
}

#[no_mangle]
pub unsafe extern "C" fn drawPatternLength(editPattern: u16) {
    let (x, y) = if ui.extendedPatternEditor { (326, 39) } else { (230, 50) };
    hexOutBg(x, y, PAL_FORGRND, PAL_DESKTOP, patternNumRows[editPattern as usize] as u16 as u32, 3);
}

#[no_mangle]
pub unsafe extern "C" fn drawGlobalVol(val: u16) {
    let y = if ui.extendedPatternEditor { 56 } else { 80 };
    textOutFixed(87, y, PAL_FORGRND, PAL_DESKTOP, dec2StrTab[val as usize].0);
}

#[no_mangle]
pub unsafe extern "C" fn drawIDAdd() {
    textOutFixed(152, 64, PAL_FORGRND, PAL_DESKTOP, dec2StrTab[editor.editRowSkip as usize].0);
}

#[no_mangle]
pub unsafe extern "C" fn resetPlaybackTime() {
    song.playbackSecondsFrac56fp = 0;
    song.playbackSeconds = 0;
    last_TimeH = 0;
    last_TimeM = 0;
    last_TimeS = 0;
}

#[no_mangle]
pub unsafe extern "C" fn drawPlaybackTime() {
    if songPlaying {
        let mut seconds = read_volatile(addr_of!(song.playbackSeconds));

        last_TimeH = (seconds / 3600) as i32;
        seconds -= last_TimeH as u32 * 3600;

        last_TimeM = (seconds / 60) as i32;
        seconds -= last_TimeM as u32 * 60;

        last_TimeS = seconds as i32;
    }

    let (x, y) = if ui.extendedPatternEditor { (576, 56) } else { (235, 80) };

    // (the C read past dec2StrTab[] after 100 hours)
    textOutFixed(x, y, PAL_FORGRND, PAL_DESKTOP, dec2StrTab[last_TimeH.min(99) as usize].0);
    textOutFixed(x + 20, y, PAL_FORGRND, PAL_DESKTOP, dec2StrTab[last_TimeM as usize].0);
    textOutFixed(x + 40, y, PAL_FORGRND, PAL_DESKTOP, dec2StrTab[last_TimeS as usize].0);
}

#[no_mangle]
pub unsafe extern "C" fn drawSongName() {
    drawFramework(421, 155, 166, 18, FRAMEWORK_TYPE1);
    drawFramework(423, 157, 162, 14, FRAMEWORK_TYPE2);
    drawTextBox(TB_SONG_NAME);
}

#[no_mangle]
pub unsafe extern "C" fn changeLogoType(logoType: u8) {
    let p = &mut pushButtons[PB_LOGO as usize];
    p.bitmapFlag = true;

    let first = if logoType == 0 { 0 } else { 2 };
    p.bitmapUnpressed = bmp.ft2LogoBadges.add((154 * 32) * first);
    p.bitmapPressed = bmp.ft2LogoBadges.add((154 * 32) * (first + 1));

    drawPushButton(PB_LOGO);
}

#[no_mangle]
pub unsafe extern "C" fn changeBadgeType(badgeType: u8) {
    let p = &mut pushButtons[PB_BADGE as usize];
    p.bitmapFlag = true;

    let first = if badgeType == 0 { 0 } else { 2 };
    p.bitmapUnpressed = bmp.ft2ByBadges.add((25 * 32) * first);
    p.bitmapPressed = bmp.ft2ByBadges.add((25 * 32) * (first + 1));

    drawPushButton(PB_BADGE);
}

/* -------------------------- instrument switcher ------------------------ */

#[no_mangle]
pub unsafe extern "C" fn updateInstrumentSwitcher() {
    if ui.aboutScreenShown || ui.configScreenShown || ui.helpScreenShown || ui.nibblesShown {
        return; // don't redraw instrument switcher when it's not shown!
    }

    let bank = editor.instrBankOffset as i32;
    let selectedY = |ins: u8| -> Option<i32> {
        let ins = ins as i32;
        (ins >= bank && ins <= bank + 8).then(|| 5 + ((ins - bank - 1) * 11)).filter(|&y| (5..=82).contains(&y))
    };

    if ui.extendedPatternEditor {
        // extended pattern editor

        // INSTRUMENTS

        clearRect(388, 5, 116, 43); // left box
        clearRect(511, 5, 116, 43); // right box

        // draw source instrument selection
        if let Some(y) = selectedY(editor.srcInstr) {
            if y <= 47 {
                fillRect(388, y as u16, 15, 10, PAL_BUTTONS); // left box
            } else {
                fillRect(511, (y - 44) as u16, 15, 10, PAL_BUTTONS); // right box
            }
        }

        // draw destination instrument selection
        if let Some(y) = selectedY(editor.curInstr) {
            if y <= 47 {
                fillRect(406, y as u16, 98, 10, PAL_BUTTONS); // left box
            } else {
                fillRect(529, (y - 44) as u16, 98, 10, PAL_BUTTONS); // right box
            }
        }

        // draw numbers and texts
        for i in 0..4u16 {
            hexOut(388, 5 + (i * 11), PAL_FORGRND, (1 + bank + i as i32) as u32, 2);
            hexOut(511, 5 + (i * 11), PAL_FORGRND, (5 + bank + i as i32) as u32, 2);
            drawTextBox(TB_INST1 + i);
            drawTextBox(TB_INST5 + i);
        }
    } else {
        // normal pattern editor

        // INSTRUMENTS

        clearRect(424, 5, 15, 87); // src instrument
        clearRect(446, 5, 139, 87); // main instrument

        // draw source instrument selection
        if let Some(y) = selectedY(editor.srcInstr) {
            fillRect(424, y as u16, 15, 10, PAL_BUTTONS);
        }

        // draw destination instrument selection
        if let Some(y) = selectedY(editor.curInstr) {
            fillRect(446, y as u16, 139, 10, PAL_BUTTONS);
        }

        // draw numbers and texts
        for i in 0..8u16 {
            hexOut(424, 5 + (i * 11), PAL_FORGRND, (1 + bank + i as i32) as u32, 2);
            drawTextBox(TB_INST1 + i);
        }

        // SAMPLES

        clearRect(424, 99, 15, 54); // src sample
        clearRect(446, 99, 115, 54); // main sample

        let smpBank = editor.sampleBankOffset as i32;
        let sampleY = |smp: u8| -> Option<i32> {
            let smp = smp as i32;
            (smp >= smpBank && smp <= smpBank + 4).then(|| 99 + ((smp - smpBank) * 11)).filter(|&y| (36..=143).contains(&y))
        };

        // draw source sample selection
        if let Some(y) = sampleY(editor.srcSmp) {
            fillRect(424, y as u16, 15, 10, PAL_BUTTONS);
        }

        // draw destination sample selection
        if let Some(y) = sampleY(editor.curSmp) {
            fillRect(446, y as u16, 115, 10, PAL_BUTTONS);
        }

        // draw numbers and texts
        for i in 0..5u16 {
            hexOut(424, 99 + (i * 11), PAL_FORGRND, (smpBank + i as i32) as u32, 2);
            drawTextBox(TB_SAMP1 + i);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn showInstrumentSwitcher() {
    if !ui.instrSwitcherShown {
        return;
    }

    for i in 0..8 {
        showTextBox(TB_INST1 + i);
    }

    if ui.extendedPatternEditor {
        hidePushButton(PB_SAMPLE_LIST_UP);
        hidePushButton(PB_SAMPLE_LIST_DOWN);
        hideScrollBar(SB_SAMPLE_LIST);

        drawFramework(386, 0, 246, 3, FRAMEWORK_TYPE1);
        drawFramework(506, 3, 3, 47, FRAMEWORK_TYPE1);
        drawFramework(386, 50, 246, 3, FRAMEWORK_TYPE1);
        drawFramework(629, 3, 3, 47, FRAMEWORK_TYPE1);

        clearRect(386, 3, 120, 47);
        clearRect(509, 3, 120, 47);
    } else {
        drawFramework(421, 0, 166, 3, FRAMEWORK_TYPE1);
        drawFramework(442, 3, 3, 91, FRAMEWORK_TYPE1);
        drawFramework(421, 94, 166, 3, FRAMEWORK_TYPE1);
        drawFramework(442, 97, 3, 58, FRAMEWORK_TYPE1);
        drawFramework(563, 97, 24, 58, FRAMEWORK_TYPE1);
        drawFramework(587, 0, 45, 71, FRAMEWORK_TYPE1);
        drawFramework(587, 71, 45, 71, FRAMEWORK_TYPE1);
        drawFramework(587, 142, 45, 31, FRAMEWORK_TYPE1);

        fillRect(421, 3, 21, 91, PAL_BCKGRND);
        fillRect(445, 3, 142, 91, PAL_BCKGRND);
        fillRect(421, 97, 21, 58, PAL_BCKGRND);
        fillRect(445, 97, 118, 58, PAL_BCKGRND);

        showPushButton(PB_SAMPLE_LIST_UP);
        showPushButton(PB_SAMPLE_LIST_DOWN);
        showScrollBar(SB_SAMPLE_LIST);

        for i in 0..5 {
            showTextBox(TB_SAMP1 + i);
        }
    }

    updateInstrumentSwitcher();

    for i in 0..8 {
        showPushButton(PB_RANGE1 + i + (editor.instrBankSwapped as u16 * 8));
    }

    showPushButton(PB_SWAP_BANK);
}

#[no_mangle]
pub unsafe extern "C" fn hideInstrumentSwitcher() {
    for i in 0..16 {
        hidePushButton(PB_RANGE1 + i);
    }

    hidePushButton(PB_SWAP_BANK);
    hidePushButton(PB_SAMPLE_LIST_UP);
    hidePushButton(PB_SAMPLE_LIST_DOWN);
    hideScrollBar(SB_SAMPLE_LIST);

    for i in 0..8 {
        hideTextBox(TB_INST1 + i);
    }

    for i in 0..5 {
        hideTextBox(TB_SAMP1 + i);
    }
}

#[no_mangle]
pub unsafe extern "C" fn pbSwapInstrBank() {
    editor.instrBankSwapped ^= true;

    if editor.instrBankSwapped {
        editor.instrBankOffset = editor.instrBankOffset.wrapping_add(8 * 8);
    } else {
        editor.instrBankOffset = editor.instrBankOffset.wrapping_sub(8 * 8);
    }

    updateTextBoxPointers();

    if ui.instrSwitcherShown {
        updateInstrumentSwitcher();
        for i in 0..8 {
            hidePushButton(PB_RANGE1 + i + (!editor.instrBankSwapped as u16 * 8));
            showPushButton(PB_RANGE1 + i + (editor.instrBankSwapped as u16 * 8));
        }
    }
}

/// Bank buttons 1..16.
unsafe fn setInstrBank(bank: u8) {
    editor.instrBankOffset = bank * 8;

    updateTextBoxPointers();
    updateInstrumentSwitcher();
}

macro_rules! bank_fns {
    ($($name:ident: $bank:expr;)*) => {
        $(
            #[no_mangle]
            pub unsafe extern "C" fn $name() {
                setInstrBank($bank);
            }
        )*
    };
}

bank_fns! {
    pbSetInstrBank1: 0;
    pbSetInstrBank2: 1;
    pbSetInstrBank3: 2;
    pbSetInstrBank4: 3;
    pbSetInstrBank5: 4;
    pbSetInstrBank6: 5;
    pbSetInstrBank7: 6;
    pbSetInstrBank8: 7;
    pbSetInstrBank9: 8;
    pbSetInstrBank10: 9;
    pbSetInstrBank11: 10;
    pbSetInstrBank12: 11;
    pbSetInstrBank13: 12;
    pbSetInstrBank14: 13;
    pbSetInstrBank15: 14;
    pbSetInstrBank16: 15;
}

#[no_mangle]
pub unsafe extern "C" fn setNewInstr(ins: i16) {
    if ins as i32 <= MAX_INST as i32 {
        editor.curInstr = ins as u8;
        updateTextBoxPointers();
        updateInstrumentSwitcher();
        updateNewInstrument();
    }
}

#[no_mangle]
pub unsafe extern "C" fn sampleListScrollUp() {
    scrollBarScrollUp(SB_SAMPLE_LIST, 1);
}

#[no_mangle]
pub unsafe extern "C" fn sampleListScrollDown() {
    scrollBarScrollDown(SB_SAMPLE_LIST, 1);
}

/* --------------------------------- zap --------------------------------- */

unsafe fn zapSong() {
    lockMixerCallback();

    song.songLength = 1;
    song.songLoopStart = 0; // FT2 doesn't do this!
    song.BPM = 125;
    song.speed = 6;
    song.songPos = 0;
    song.globalVolume = 64;

    song.name = [0; 20 + 1];
    song.orders = [0; 256];

    // zero all pattern data and reset pattern lengths

    freeAllPatterns();
    patternNumRows = [64; MAX_PATTERNS];
    song.currNumRows = patternNumRows[song.pattNum as u16 as usize];

    resetMusic();
    setMixerBPM(song.BPM as i32);

    editor.songPos = song.songPos;
    editor.editPattern = song.pattNum as u16;
    editor.BPM = song.BPM;
    editor.speed = song.speed;
    editor.globalVolume = song.globalVolume as i16;
    editor.tick = 1;

    resetPlaybackTime();

    if !audio.linearPeriodsFlag {
        setLinearPeriods(true);
    }

    clearPattMark();
    resetWavRenderer();
    resetChannels();
    unlockMixerCallback();

    setScrollBarPos(SB_POS_ED, 0, DONT_TRIGGER_CALLBACK);
    setScrollBarEnd(SB_POS_ED, (song.songLength as u32 - 1) + 5);

    resetDiskOpModuleFilename(); // also updates the window title
}

unsafe fn zapInstrs() {
    lockMixerCallback();

    for (i, name) in song.instrName.iter_mut().enumerate().skip(1) {
        freeInstr(i as i32);
        *name = [0; 22 + 1];
    }

    updateNewInstrument();

    editor.currVolEnvPoint = 0;
    editor.currPanEnvPoint = 0;

    updateSampleEditorSample();

    if ui.sampleEditorShown {
        updateSampleEditor();
    } else if ui.instEditorShown || ui.instEditorExtShown {
        updateInstEditor();
    }

    unlockMixerCallback();
}

#[no_mangle]
pub unsafe extern "C" fn pbZap() {
    let choice = okBox(3, c"System request".as_ptr(), c"What do you want to clear?".as_ptr(), None);

    match choice {
        1 => {
            // "everything"
            zapSong();
            zapInstrs();
        }
        2 => zapSong(),       // "song"
        3 => zapInstrs(),     // "instruments"
        _ => return,
    }

    // redraw top screens
    hideTopScreen();
    showTopScreen(RESTORE_SCREENS);

    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn sbSmpBankPos(pos: u32) {
    if editor.sampleBankOffset as u32 != pos {
        editor.sampleBankOffset = pos as u8;

        updateTextBoxPointers();
        updateInstrumentSwitcher();
    }
}

#[no_mangle]
pub unsafe extern "C" fn pbToggleLogo() {
    config.id_FastLogo ^= 1;
    changeLogoType(config.id_FastLogo);
}

#[no_mangle]
pub unsafe extern "C" fn pbToggleBadge() {
    config.id_TritonProd ^= 1;
    changeBadgeType(config.id_TritonProd);
}

#[no_mangle]
pub unsafe extern "C" fn resetChannelOffset() {
    ui.pattChanScrollShown = song.numChannels > getMaxVisibleChannels() as i32;
    cursor.object = CURSOR_NOTE;
    cursor.ch = 0;
    setScrollBarPos(SB_CHAN_SCROLL, 0, TRIGGER_CALLBACK);
    ui.channelOffset = 0;
}

/* --------------------------- shrink/expand ----------------------------- */

#[no_mangle]
pub unsafe extern "C" fn shrinkPattern() {
    pauseMusic();
    let curPattern = read_volatile(addr_of!(editor.editPattern));
    let numRows = patternNumRows[curPattern as usize];
    resumeMusic();

    if numRows <= 1 {
        message(c"Pattern is too short to be shrunk!");
        return;
    }

    if okBox(2, c"System request".as_ptr(), c"Shrink pattern?".as_ptr(), None) != 1 {
        return;
    }

    lockMixerCallback();

    let p = pattern[curPattern as usize];
    if !p.is_null() {
        for i in 0..(numRows / 2) as usize {
            for j in 0..MAX_CHANNELS {
                *p.add((i * MAX_CHANNELS) + j) = *p.add(((i * 2) * MAX_CHANNELS) + j);
            }
        }
    }

    patternNumRows[curPattern as usize] /= 2;
    let numRows = patternNumRows[curPattern as usize];

    if song.pattNum as u16 == curPattern {
        song.currNumRows = numRows;
    }

    song.row /= 2;
    if song.row >= numRows {
        song.row = numRows - 1;
    }

    editor.row = song.row;

    ui.updatePatternEditor = true;
    ui.updatePosSections = true;

    unlockMixerCallback();
    setSongModifiedFlag();
}

#[no_mangle]
pub unsafe extern "C" fn expandPattern() {
    pauseMusic();
    let curPattern = read_volatile(addr_of!(editor.editPattern));
    let numRows = patternNumRows[curPattern as usize];
    resumeMusic();

    if numRows as usize > MAX_PATT_LEN / 2 {
        message(c"Pattern is too long to be expanded!");
        return;
    }

    lockMixerCallback();

    let p = pattern[curPattern as usize];
    if !p.is_null() {
        let rows = numRows.max(0) as usize;
        let tmpPattern: Vec<Note> = std::slice::from_raw_parts(p, rows * MAX_CHANNELS).to_vec();

        for i in 0..rows {
            for j in 0..MAX_CHANNELS {
                *p.add(((i * 2) * MAX_CHANNELS) + j) = tmpPattern[(i * MAX_CHANNELS) + j];
            }

            for j in 0..MAX_CHANNELS {
                *p.add((((i * 2) + 1) * MAX_CHANNELS) + j) = Note { note: 0, instr: 0, vol: 0, efx: 0, efxData: 0 };
            }
        }
    }

    patternNumRows[curPattern as usize] *= 2;
    let numRows = patternNumRows[curPattern as usize];

    if song.pattNum as u16 == curPattern {
        song.currNumRows = numRows;
    }

    song.row *= 2;
    if song.row >= numRows {
        song.row = numRows - 1;
    }

    editor.row = song.row;

    ui.updatePatternEditor = true;
    ui.updatePosSections = true;

    unlockMixerCallback();
    setSongModifiedFlag();
}

/// The statics (lastChMark, lastRowMark, lastMarkX1/X2/Y1/Y2, lastMouseX/Y,
/// last_TimeH/M/S), for the test to share them with the reference C.
#[cfg(test)]
pub(crate) unsafe fn test_statics() -> [i32; 11] {
    [
        lastChMark as i32, lastRowMark as i32, lastMarkX1, lastMarkX2, lastMarkY1, lastMarkY2, lastMouseX, lastMouseY,
        last_TimeH, last_TimeM, last_TimeS,
    ]
}

/// The playback time statics (the reference C uses these).
#[cfg(test)]
pub(crate) unsafe fn test_time_ptrs() -> (*mut i32, *mut i32, *mut i32) {
    (addr_of_mut!(last_TimeH), addr_of_mut!(last_TimeM), addr_of_mut!(last_TimeS))
}

#[cfg(test)]
pub(crate) unsafe fn test_set_statics(v: [i32; 11]) {
    lastChMark = v[0] as i8;
    lastRowMark = v[1] as i16;
    [lastMarkX1, lastMarkX2, lastMarkY1, lastMarkY2, lastMouseX, lastMouseY, last_TimeH, last_TimeM, last_TimeS] =
        [v[2], v[3], v[4], v[5], v[6], v[7], v[8], v[9], v[10]];
}

/// The statics as text (same format as the reference group's ref_patternEdDump()).
#[cfg(test)]
pub(crate) unsafe fn test_dump() -> String {
    format!(
        "lastCh={} lastRow={} lastMark={},{},{},{} lastMouse={},{} time={}:{}:{}",
        lastChMark, lastRowMark, lastMarkX1, lastMarkX2, lastMarkY1, lastMarkY2, lastMouseX, lastMouseY, last_TimeH, last_TimeM,
        last_TimeS
    )
}
