//! Screen composition (the rest of `ft2_gui.c`): showing and hiding the
//! main screens, releasing a stuck widget, and setting up the GUI at
//! startup. The screens themselves (Disk Op, config, editors, ...) are
//! still C.

use std::ffi::{c_char, c_void};

use super::checkboxes::{checkBoxes, drawCheckBox, CHECKBOX_PRESSED, CHECKBOX_UNPRESSED};
use super::pushbuttons::{drawPushButton, hidePushButton, pushButtons, showPushButton, PUSHBUTTON_PRESSED, PUSHBUTTON_UNPRESSED};
use super::radiobuttons::{drawRadioButton, radioButtons, RADIOBUTTON_PRESSED, RADIOBUTTON_UNCHECKED};
use super::scrollbars::{
    drawScrollBar, hideScrollBar, initializeScrollBars, scrollBars, setScrollBarPos, showScrollBar, SB_POS_ED,
    SCROLLBAR_PRESSED, SCROLLBAR_UNPRESSED,
};
use super::textboxes::{hideTextBox, setupInitialTextBoxPointers, showTextBox, textBoxes, updateTextBoxPointers, TB_SONG_NAME};
use crate::ft2_pattern_ed::{drawAdvEdit, drawEditPattern, drawGlobalVol, drawIDAdd, drawPatternLength, drawPlaybackTime, drawPosEdNums, drawSongBPM, drawSongLength, drawSongLoopStart, drawSongName, drawSongSpeed, drawTranspose, hideAdvEdit, hideInstrumentSwitcher, hideTranspose, showInstrumentSwitcher, showPatternEditor, updatePatternWidth};
use crate::ft2_draw::{charOutShadow, drawFramework, textOutShadow, FRAMEWORK_TYPE1, PAL_DSKTOP2, PAL_FORGRND};
use crate::ft2_mouse::{
    mouse, setMouseMode, MOUSE_MODE_NORMAL, OBJECT_CHECKBOX, OBJECT_ID_NONE, OBJECT_NONE, OBJECT_PUSHBUTTON,
    OBJECT_RADIOBUTTON, OBJECT_SCROLLBAR,
};
use crate::ft2_replayer::song;
use crate::ft2_structs::{editor, ui, Unichar};
use crate::ft2_trim::{drawTrimScreen, hideTrimScreen, setInitialTrimFlags};
use crate::ft2_video::{setLeftLoopPinState, setRightLoopPinState};
use crate::scopes::ft2_scopes::drawScopeFramework;
use crate::ft2_inst_ed::{drawInstEditorExt, hideInstEditorExt, showInstEditor};
use crate::ft2_sample_ed::{drawSampleEditorExt, hideSampleEditorExt, showSampleEditor, updateSampleEditorSample};
use crate::widgets::sysreqs::showErrorMsg;

pub const FRAMEWORK_TYPE2: u8 = 1;
pub const DONT_RESTORE_SCREENS: bool = false;

// push button IDs (ft2_pushbuttons.h; checked against the C in ft2_layout.rs)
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
pub const PB_BPM_UP: u16 = 18;
pub const PB_BPM_DOWN: u16 = 19;
pub const PB_SPEED_UP: u16 = 20;
pub const PB_SPEED_DOWN: u16 = 21;
pub const PB_EDITADD_UP: u16 = 22;
pub const PB_EDITADD_DOWN: u16 = 23;
pub const PB_PATT_UP: u16 = 24;
pub const PB_PATT_DOWN: u16 = 25;
pub const PB_PATTLEN_UP: u16 = 26;
pub const PB_PATTLEN_DOWN: u16 = 27;
pub const PB_PATT_EXPAND: u16 = 28;
pub const PB_PATT_SHRINK: u16 = 29;
pub const PB_LOGO: u16 = 30;
pub const PB_BADGE: u16 = 31;
pub const PB_ABOUT: u16 = 32;
pub const PB_NIBBLES: u16 = 33;
pub const PB_ZAP: u16 = 34;
pub const PB_TRIM: u16 = 35;
pub const PB_EXTEND_VIEW: u16 = 36;
pub const PB_TRANSPOSE: u16 = 37;
pub const PB_INST_ED_EXT: u16 = 38;
pub const PB_SMP_ED_EXT: u16 = 39;
pub const PB_ADV_EDIT: u16 = 40;
pub const PB_ADD_CHANNELS: u16 = 41;
pub const PB_SUB_CHANNELS: u16 = 42;
pub const PB_PLAY_SONG: u16 = 43;
pub const PB_PLAY_PATT: u16 = 44;
pub const PB_STOP: u16 = 45;
pub const PB_RECORD_SONG: u16 = 46;
pub const PB_RECORD_PATT: u16 = 47;
pub const PB_DISK_OP: u16 = 48;
pub const PB_INST_ED: u16 = 49;
pub const PB_SMP_ED: u16 = 50;
pub const PB_CONFIG: u16 = 51;
pub const PB_HELP: u16 = 52;

extern "C" {
    fn malloc(size: usize) -> *mut c_void;


    fn setPalette(p: *const crate::ft2_tables::Pal16, redrawScreen: bool);

    // not ported yet
    fn initAboutScreen();
    fn initFTHelp();
    fn showDiskOpScreen();
    fn hideDiskOpScreen();
    fn drawWavRenderer();
    fn hideWavRenderer();
    fn showAboutScreen();
    fn hideAboutScreen();
    fn showConfigScreen();
    fn hideConfigScreen();
    fn showHelpScreen();
    fn hideHelpScreen();
    fn showNibblesScreen();
    fn hideNibblesScreen();
}

unsafe fn releaseMouseStates() {
    mouse.lastUsedObjectID = OBJECT_ID_NONE;
    mouse.lastUsedObjectType = OBJECT_NONE;
    mouse.leftButtonPressed = false;
    mouse.leftButtonReleased = false;
    mouse.rightButtonPressed = false;
    mouse.rightButtonReleased = false;
    mouse.firstTimePressingButton = false;
    mouse.buttonCounter = 0;
    mouse.lastX = 0;
    mouse.lastY = 0;
    ui.sampleDataOrLoopDrag = -1;
    ui.leftLoopPinMoving = false;
    ui.rightLoopPinMoving = false;
}

/// Releases the widget (or sample loop pin) the mouse was holding, e.g.
/// after a dialog interrupted a click, and resets the mouse button state.
#[no_mangle]
pub unsafe extern "C" fn unstuckLastUsedGUIElement() {
    let id = mouse.lastUsedObjectID;
    if id == OBJECT_ID_NONE {
        // unstuck the sample loop pins if they were being moved
        if ui.leftLoopPinMoving {
            setLeftLoopPinState(false);
            ui.leftLoopPinMoving = false;
        }
        if ui.rightLoopPinMoving {
            setRightLoopPinState(false);
            ui.rightLoopPinMoving = false;
        }
        releaseMouseStates();
        return;
    }

    let i = id as usize; // (the C asserts the ID is in range)
    match mouse.lastUsedObjectType {
        OBJECT_PUSHBUTTON => {
            if let Some(p) = pushButtons.get_mut(i) {
                if p.state == PUSHBUTTON_PRESSED {
                    p.state = PUSHBUTTON_UNPRESSED;
                    if p.visible {
                        drawPushButton(id as u16);
                    }
                }
            }
        }
        OBJECT_RADIOBUTTON => {
            if let Some(r) = radioButtons.get_mut(i) {
                if r.state == RADIOBUTTON_PRESSED {
                    r.state = RADIOBUTTON_UNCHECKED;
                    if r.visible {
                        drawRadioButton(id as u16);
                    }
                }
            }
        }
        OBJECT_CHECKBOX => {
            if let Some(c) = checkBoxes.get_mut(i) {
                if c.state == CHECKBOX_PRESSED {
                    c.state = CHECKBOX_UNPRESSED;
                    if c.visible {
                        drawCheckBox(id as u16);
                    }
                }
            }
        }
        OBJECT_SCROLLBAR => {
            if let Some(s) = scrollBars.get_mut(i) {
                if s.state == SCROLLBAR_PRESSED {
                    s.state = SCROLLBAR_UNPRESSED;
                    if s.visible {
                        drawScrollBar(id as u16);
                    }
                }
            }
        }
        _ => {}
    }
    releaseMouseStates();
}

/// Startup: file name buffers, text box render buffers, widget states, palette, first screen.
#[no_mangle]
pub unsafe extern "C" fn setupGUI() -> bool {
    let oom = || {
        showErrorMsg(c"Not enough memory!");
        false
    };

    // (malloc'd: other C code may free or realloc these)
    let path_len = (crate::ft2_diskop::PATH_MAX + 1) * std::mem::size_of::<Unichar>();
    editor.tmpFilenameU = malloc(path_len) as *mut Unichar;
    editor.tmpInstrFilenameU = malloc(path_len) as *mut Unichar;
    if editor.tmpFilenameU.is_null() || editor.tmpInstrFilenameU.is_null() {
        return oom();
    }
    *editor.tmpFilenameU = 0;
    *editor.tmpInstrFilenameU = 0;

    // text boxes (entry 0 belongs to inputBox())
    for t in textBoxes.iter_mut().skip(1) {
        t.visible = false;
        t.bufOffset = 0;
        t.cursorPos = 0;
        t.textPtr = std::ptr::null_mut();
        t.renderBufW = (9 + 1) * t.maxChars; // 9 = widest glyph (+1 for kerning)
        t.renderBufH = 10; // 10 = tallest glyph
        t.renderW = t.w - t.tx as u16 * 2;
        t.renderBuf = malloc(t.renderBufW as usize * t.renderBufH as usize) as *mut u8; // (freed in freeTextBoxes())
        if t.renderBuf.is_null() {
            return oom();
        }
    }

    for (i, p) in pushButtons.iter_mut().enumerate() {
        p.state = 0;
        p.visible = false;
        if i == PB_LOGO as usize || i == PB_BADGE as usize {
            p.bitmapFlag = true;
        } else {
            p.bitmapFlag = false;
            p.bitmapUnpressed = std::ptr::null();
            p.bitmapPressed = std::ptr::null();
        }
    }
    for c in checkBoxes.iter_mut() {
        c.state = 0;
        c.checked = false;
        c.visible = false;
    }
    for r in radioButtons.iter_mut() {
        r.state = 0;
        r.visible = false;
    }
    for s in scrollBars.iter_mut() {
        s.visible = false;
        s.state = 0;
        s.pos = 0;
        s.page = 0;
        s.end = 0;
        s.thumbX = 0;
        s.thumbY = 0;
        s.thumbW = 0;
        s.thumbH = 0;
    }

    // the palette chosen in the config (no redraw)
    setPalette(crate::ft2_tables::palTable[crate::ft2_config::config.cfg_StdPalNum as usize].as_ptr(), false);
    initAboutScreen();
    setupInitialTextBoxPointers();
    setInitialTrimFlags();
    initializeScrollBars();
    setMouseMode(MOUSE_MODE_NORMAL as u8);
    updateTextBoxPointers();
    drawGUIOnRunTime();
    updateSampleEditorSample();
    updatePatternWidth();
    initFTHelp();
    true
}

/// Push buttons of the top left main screen, in the C's order: position
/// editor `[..10]`, logo buttons `[10..12]`, left menu `[12..23]`,
/// song/pattern `[23..]`
const TOP_LEFT_BUTTONS: [u16; 35] = [
    // position editor
    PB_POSED_POS_UP, PB_POSED_POS_DOWN, PB_POSED_INS, PB_POSED_PATT_UP, PB_POSED_PATT_DOWN, PB_POSED_DEL,
    PB_POSED_LEN_UP, PB_POSED_LEN_DOWN, PB_POSED_REP_UP, PB_POSED_REP_DOWN,
    // logo buttons
    PB_LOGO, PB_BADGE,
    // left menu
    PB_ABOUT, PB_NIBBLES, PB_ZAP, PB_TRIM, PB_EXTEND_VIEW, PB_TRANSPOSE, PB_INST_ED_EXT, PB_SMP_ED_EXT, PB_ADV_EDIT,
    PB_ADD_CHANNELS, PB_SUB_CHANNELS,
    // song/pattern
    PB_BPM_UP, PB_BPM_DOWN, PB_SPEED_UP, PB_SPEED_DOWN, PB_EDITADD_UP, PB_EDITADD_DOWN, PB_PATT_UP, PB_PATT_DOWN,
    PB_PATTLEN_UP, PB_PATTLEN_DOWN, PB_PATT_EXPAND, PB_PATT_SHRINK,
];

/// Push buttons of the top right main screen (right menu)
const TOP_RIGHT_BUTTONS: [u16; 10] = [
    PB_PLAY_SONG, PB_PLAY_PATT, PB_STOP, PB_RECORD_SONG, PB_RECORD_PATT, PB_DISK_OP, PB_INST_ED, PB_SMP_ED, PB_CONFIG,
    PB_HELP,
];

unsafe fn label(x: u16, y: u16, text: &std::ffi::CStr) {
    textOutShadow(x, y, PAL_FORGRND, PAL_DSKTOP2, text.as_ptr());
}

#[no_mangle]
pub unsafe extern "C" fn showTopLeftMainScreen(restoreScreens: bool) {
    ui.diskOpShown = false;
    ui.sampleEditorExtShown = false;
    ui.instEditorExtShown = false;
    ui.transposeShown = false;
    ui.advEditShown = false;
    ui.wavRendererShown = false;
    ui.trimScreenShown = false;

    ui.scopesShown = true;
    if restoreScreens {
        match ui.oldTopLeftScreen {
            1 => ui.diskOpShown = true,
            2 => ui.sampleEditorExtShown = true,
            3 => ui.instEditorExtShown = true,
            4 => ui.transposeShown = true,
            5 => ui.advEditShown = true,
            6 => ui.wavRendererShown = true,
            7 => ui.trimScreenShown = true,
            _ => {}
        }
        if ui.oldTopLeftScreen > 0 {
            ui.scopesShown = false;
        }
    }
    ui.oldTopLeftScreen = 0;

    if ui.diskOpShown {
        showDiskOpScreen();
        return;
    }

    let show = |ids: &[u16]| ids.iter().for_each(|&id| showPushButton(id));

    // position editor
    drawFramework(0, 0, 112, 77, FRAMEWORK_TYPE1);
    drawFramework(2, 2, 51, 19, FRAMEWORK_TYPE2);
    drawFramework(2, 30, 51, 19, FRAMEWORK_TYPE2);
    showScrollBar(SB_POS_ED);
    show(&TOP_LEFT_BUTTONS[..10]);
    label(4, 52, c"Songlen.");
    label(4, 64, c"Repstart");
    drawPosEdNums(song.songPos);
    drawSongLength();
    drawSongLoopStart();

    // logo buttons
    show(&TOP_LEFT_BUTTONS[10..12]);

    // left menu
    drawFramework(291, 0, 65, 173, FRAMEWORK_TYPE1);
    show(&TOP_LEFT_BUTTONS[12..23]);

    // song/pattern
    drawFramework(112, 32, 94, 45, FRAMEWORK_TYPE1);
    drawFramework(206, 32, 85, 45, FRAMEWORK_TYPE1);
    show(&TOP_LEFT_BUTTONS[23..]);
    label(116, 36, c"BPM");
    label(116, 50, c"Spd.");
    label(116, 64, c"Add.");
    label(210, 36, c"Ptn.");
    label(210, 50, c"Ln.");
    drawSongBPM(song.BPM);
    drawSongSpeed(song.speed);
    drawEditPattern(editor.editPattern);
    drawPatternLength(editor.editPattern);
    drawIDAdd();

    // status bar
    drawFramework(0, 77, 291, 15, FRAMEWORK_TYPE1);
    label(4, 80, c"Global volume");
    drawGlobalVol(song.globalVolume);

    ui.updatePosSections = true;

    label(204, 80, c"Time");
    charOutShadow(250, 80, PAL_FORGRND, PAL_DSKTOP2, b':' as c_char);
    charOutShadow(270, 80, PAL_FORGRND, PAL_DSKTOP2, b':' as c_char);
    drawPlaybackTime();

    if ui.sampleEditorExtShown {
        drawSampleEditorExt();
    } else if ui.instEditorExtShown {
        drawInstEditorExt();
    } else if ui.transposeShown {
        drawTranspose();
    } else if ui.advEditShown {
        drawAdvEdit();
    } else if ui.wavRendererShown {
        drawWavRenderer();
    } else if ui.trimScreenShown {
        drawTrimScreen();
    }

    if ui.scopesShown {
        drawScopeFramework();
    }
}

#[no_mangle]
pub unsafe extern "C" fn hideTopLeftMainScreen() {
    hideDiskOpScreen();
    hideInstEditorExt();
    hideSampleEditorExt();
    hideTranspose();
    hideAdvEdit();
    hideWavRenderer();
    hideTrimScreen();

    ui.scopesShown = false;

    hideScrollBar(SB_POS_ED);
    for id in TOP_LEFT_BUTTONS {
        hidePushButton(id);
    }
}

#[no_mangle]
pub unsafe extern "C" fn showTopRightMainScreen() {
    // right menu
    drawFramework(356, 0, 65, 173, FRAMEWORK_TYPE1);
    for id in TOP_RIGHT_BUTTONS {
        showPushButton(id);
    }

    // instrument switcher
    ui.instrSwitcherShown = true;
    showInstrumentSwitcher();

    // song name
    showTextBox(TB_SONG_NAME as u16);
    drawSongName();
}

#[no_mangle]
pub unsafe extern "C" fn hideTopRightMainScreen() {
    for id in TOP_RIGHT_BUTTONS {
        hidePushButton(id);
    }

    hideInstrumentSwitcher();
    ui.instrSwitcherShown = false;

    hideTextBox(TB_SONG_NAME as u16);
}

/// Remembers which top left screen was open, for showTopLeftMainScreen(true).
#[no_mangle]
pub unsafe extern "C" fn setOldTopLeftScreenFlag() {
    if ui.diskOpShown {
        ui.oldTopLeftScreen = 1;
    } else if ui.sampleEditorExtShown {
        ui.oldTopLeftScreen = 2;
    } else if ui.instEditorExtShown {
        ui.oldTopLeftScreen = 3;
    } else if ui.transposeShown {
        ui.oldTopLeftScreen = 4;
    } else if ui.advEditShown {
        ui.oldTopLeftScreen = 5;
    } else if ui.wavRendererShown {
        ui.oldTopLeftScreen = 6;
    } else if ui.trimScreenShown {
        ui.oldTopLeftScreen = 7;
    }
}

#[no_mangle]
pub unsafe extern "C" fn hideTopLeftScreen() {
    setOldTopLeftScreenFlag();

    hideTopLeftMainScreen();
    hideNibblesScreen();
    hideConfigScreen();
    hideAboutScreen();
    hideHelpScreen();
}

#[no_mangle]
pub unsafe extern "C" fn hideTopScreen() {
    setOldTopLeftScreenFlag();

    hideTopLeftMainScreen();
    hideTopRightMainScreen();
    hideNibblesScreen();
    hideConfigScreen();
    hideAboutScreen();
    hideHelpScreen();

    ui.instrSwitcherShown = false;
    ui.scopesShown = false;
}

#[no_mangle]
pub unsafe extern "C" fn showTopScreen(restoreScreens: bool) {
    ui.scopesShown = false;

    if ui.aboutScreenShown {
        showAboutScreen();
    } else if ui.configScreenShown {
        showConfigScreen();
    } else if ui.helpScreenShown {
        showHelpScreen();
    } else if ui.nibblesShown {
        showNibblesScreen();
    } else {
        showTopLeftMainScreen(restoreScreens); // (also sets ui.scopesShown)
        showTopRightMainScreen();
    }
}

#[no_mangle]
pub unsafe extern "C" fn showBottomScreen() {
    if ui.extendedPatternEditor || ui.patternEditorShown {
        showPatternEditor();
    } else if ui.instEditorShown {
        showInstEditor();
    } else if ui.sampleEditorShown {
        showSampleEditor();
    }
}

#[no_mangle]
pub unsafe extern "C" fn drawGUIOnRunTime() {
    setScrollBarPos(SB_POS_ED, 0, false);

    showTopScreen(DONT_RESTORE_SCREENS);
    showPatternEditor();

    ui.updatePosSections = true;
}
