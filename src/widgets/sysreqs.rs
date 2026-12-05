//! System requests (port of `ft2_sysreqs.c`): the modal OK/Yes/No-style
//! message box (`okBox()`), the text input box (`inputBox()`), the
//! thread-safe message box hand-over, and the quit dialogs.
//!
//! Both boxes run their own input/render loop until closed, using the first
//! eight push buttons, check box 0 and text box 0, which are reserved for
//! them. The printf-style loader message boxes stay in C
//! (`ft2_sysreqs_shim.c`): Rust can't define variadic functions.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr::{addr_of_mut, null_mut};

use super::checkboxes::{checkBoxes, drawCheckBox, hideCheckBox, handleCheckBoxesWhileMouseDown, testCheckBoxMouseDown, testCheckBoxMouseRelease};
use super::pushbuttons::{
    drawPushButton, handlePushButtonsWhileMouseDown, hidePushButton, pushButtons, testPushButtonMouseDown,
    testPushButtonMouseRelease,
};
use super::textboxes::{
    drawTextBox, exitTextEditing, handleTextBoxWhileMouseDown, handleTextEditControl, handleTextEditInputChar,
    hideTextBox, setTextCursorToEnd, testTextBoxMouseDown, textBoxes, TextBox,
};
use super::gui::{showBottomScreen, unstuckLastUsedGUIElement};
use super::{PAL_BUTTON1, PAL_BUTTON2, PAL_BUTTONS};
use crate::ft2_draw::{clearRect, fillRect, hLine, textOutShadow, textWidth, vLine, PAL_FORGRND, SCREEN_W};
use crate::ft2_keyboard::{keyb, SDLK_ESCAPE, SDLK_RETURN};
use crate::ft2_mouse::{
    mouse, mouseAnimOff, mouseAnimOn, readMouseXY, setMouseMode, MOUSE_MODE_NORMAL, OBJECT_CHECKBOX, OBJECT_ID_NONE,
    OBJECT_NONE, OBJECT_PUSHBUTTON, OBJECT_TEXTBOX, SDL_BUTTON_LEFT, SDL_BUTTON_RIGHT, SDL_EVENT_BUTTON_OFFSET,
    SDL_EVENT_SIZE, SDL_MOUSEBUTTONUP,
};
use crate::ft2_replayer::{setSyncedReplayerVars, song};
use crate::ft2_smpfx::sfxPreviewFilter;
use crate::ft2_structs::{editor, ui};
use crate::ft2_unicode::utf8ToCp850;
use crate::ft2_video::{beginFPSCounter, endFPSCounter, flipFrame, handleRedrawing, VBLANK_HZ};

pub const SYSTEM_REQUEST_H: u16 = 67;
pub const SYSTEM_REQUEST_Y: u16 = 249;
pub const SYSTEM_REQUEST_Y_EXT: u16 = 91;

pub const ASK_TYPE_QUIT: u8 = 0;

// SDL2 events (SDL_events.h); field offsets in SDL_Event are checked in ft2_layout.rs
pub const SDL_KEYDOWN: u32 = 0x300;
pub const SDL_TEXTINPUT: u32 = 0x303;
pub const SDL_MOUSEBUTTONDOWN: u32 = 0x401;
pub const SDL_DROPFILE: u32 = 0x1000;
pub const SDL_EVENT_KEY_REPEAT_OFFSET: usize = 13;
pub const SDL_EVENT_KEY_SYM_OFFSET: usize = 20;
pub const SDL_EVENT_TEXT_OFFSET: usize = 12;

const NUM_SYSREQ_TYPES: usize = 7;
const MAX_PUSHBUTTONS: usize = 5;

/// Button captions per dialog type
static buttonText: [[&CStr; MAX_PUSHBUTTONS]; NUM_SYSREQ_TYPES] = [
    // generic dialogs
    [c"OK", c"", c"", c"", c""],
    [c"OK", c"Cancel", c"", c"", c""],
    [c"Yes", c"No", c"", c"", c""],
    // custom dialogs
    [c"Everything", c"Song", c"Instruments", c"Cancel", c""], // "song clear"
    [c"Left channel", c"Right channel", c"Mix to mono", c"", c""], // "stereo sample loader"
    [c"Mono", c"Stereo", c"Cancel", c"", c""],                // "audio sampling"
    [c"OK", c"Preview", c"Cancel", c"", c""],                 // sample editor effects filters
];

/// Keyboard shortcut per button
static shortCut: [[i32; MAX_PUSHBUTTONS]; NUM_SYSREQ_TYPES] = {
    const fn k(c: u8) -> i32 {
        c as i32
    }
    [
        [k(b'o'), 0, 0, 0, 0],
        [k(b'o'), k(b'c'), 0, 0, 0],
        [k(b'y'), k(b'n'), 0, 0, 0],
        [k(b'e'), k(b's'), k(b'i'), k(b'c'), 0],
        [k(b'l'), k(b'r'), k(b'c'), 0, 0],
        [k(b'm'), k(b's'), k(b'c'), 0, 0],
        [k(b'o'), k(b'p'), k(b'c'), 0, 0],
    ]
};

/// (text, dialog type); some of the original FT2 texts edited or removed
static quitMessage: [(&CStr, i16); 11] = [
    (c"Do you really want to quit?", 2),
    (c"Tired already?", 2),
    (c"Dost thou wish to leave with such hasty abandon?", 2),
    (c"So, you think you can quit this easily, huh?", 2),
    (c"Hey, what is the matter? You are not quiting now, are you?", 2),
    (c"Rome was not built in one day! Quit really?", 2),
    (c"Did you really press the right key?", 2),
    (c"Hope ya did some good. Press >OK< to quit.", 1),
    (c"Quit? Only for a good reason you are allowed to press >OK<.", 1),
    (c"Are we at the end of a Fasttracker II round?", 2),
    (c"Hope you're doing the compulsory \"Exit ceremony\" before pressing >OK<.", 1),
];

/// `okBoxData_t` (ft2_sysreqs.h): an okBox() requested by another thread,
/// shown by the main loop (ft2_events.c)
#[repr(C)]
pub struct OkBoxData {
    /* volatile */ pub active: bool,
    pub r#type: i16,
    pub returnData: i16,
    pub headline: *const c_char,
    pub text: *const c_char,
    pub checkBoxCallback: Option<unsafe extern "C" fn()>,
}

#[no_mangle]
pub static mut okBoxData: OkBoxData = OkBoxData {
    active: false,
    r#type: 0,
    returnData: 0,
    headline: std::ptr::null(),
    text: std::ptr::null(),
    checkBoxCallback: None,
};

/// `SDL_Event` storage
#[repr(C, align(8))]
pub(crate) struct SdlEvent(pub(crate) [u8; SDL_EVENT_SIZE]);

impl SdlEvent {
    pub(crate) fn kind(&self) -> u32 {
        u32::from_ne_bytes(self.0[..4].try_into().unwrap())
    }
    fn key_sym(&self) -> i32 {
        let o = SDL_EVENT_KEY_SYM_OFFSET;
        i32::from_ne_bytes(self.0[o..o + 4].try_into().unwrap())
    }
    fn key_repeat(&self) -> u8 {
        self.0[SDL_EVENT_KEY_REPEAT_OFFSET]
    }
    fn button(&self) -> u8 {
        self.0[SDL_EVENT_BUTTON_OFFSET]
    }
    pub(crate) fn text(&self) -> *const c_char {
        self.0[SDL_EVENT_TEXT_OFFSET..].as_ptr() as *const c_char
    }
}

extern "C" {
    fn SDL_PollEvent(event: *mut SdlEvent) -> c_int;
    fn SDL_EventState(kind: u32, state: c_int) -> u8;
    fn SDL_StartTextInput();
    fn SDL_StopTextInput();
    fn SDL_Delay(ms: u32);
    fn rand() -> c_int;
    fn atoi(s: *const c_char) -> c_int;
    fn free(p: *mut c_void);

}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use crate::ft2_mouse::armMacGhostMouseCursorFix;
use crate::ft2_keyboard::readKeyModifiers;
use crate::ft2_events::handleWaitVblQuirk;

/// Tests: replaces SDL_PollEvent() (a scripted event queue).
#[cfg(test)]
pub(crate) static mut TEST_POLL_EVENT: Option<unsafe fn(*mut u8) -> c_int> = None;

pub(crate) unsafe fn poll_event(ev: &mut SdlEvent) -> bool {
    #[cfg(test)]
    if let Some(f) = TEST_POLL_EVENT {
        return f(ev.0.as_mut_ptr()) != 0;
    }
    SDL_PollEvent(ev) != 0
}

const SDL_ENABLE: c_int = 1;
const SDL_DISABLE: c_int = 0;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const SDL_MOUSEMOTION: u32 = 0x400;

macro_rules! vread {
    ($place:expr) => {
        std::ptr::read_volatile(std::ptr::addr_of!($place))
    };
}

macro_rules! vwrite {
    ($place:expr, $value:expr) => {
        std::ptr::write_volatile(std::ptr::addr_of_mut!($place), $value)
    };
}

/// Dialog top: higher up in the extended pattern editor.
unsafe fn dialog_y() -> u16 {
    if ui.extendedPatternEditor {
        SYSTEM_REQUEST_Y_EXT
    } else {
        SYSTEM_REQUEST_Y
    }
}

/// `(SCREEN_W - w) / 2` with the C's int arithmetic
fn centered(w: u16) -> u16 {
    ((SCREEN_W as i32 - w as i32) / 2) as u16
}

pub(crate) unsafe fn drawWindow(w: u16) {
    let h = SYSTEM_REQUEST_H;
    let x = centered(w);
    let y = dialog_y();
    let (xw, yh) = (x.wrapping_add(w), y.wrapping_add(h));

    // main fill
    fillRect(x + 1, y + 1, w.wrapping_sub(2), h - 2, PAL_BUTTONS);

    // outer border
    vLine(x, y, h - 1, PAL_BUTTON1);
    hLine(x + 1, y, w.wrapping_sub(2), PAL_BUTTON1);
    vLine(xw.wrapping_sub(1), y, h, PAL_BUTTON2);
    hLine(x, yh - 1, w.wrapping_sub(1), PAL_BUTTON2);

    // inner border
    vLine(x + 2, y + 2, h - 5, PAL_BUTTON2);
    hLine(x + 3, y + 2, w.wrapping_sub(6), PAL_BUTTON2);
    vLine(xw.wrapping_sub(3), y + 2, h - 4, PAL_BUTTON1);
    hLine(x + 2, yh - 3, w.wrapping_sub(4), PAL_BUTTON1);

    // title bottom line
    hLine(x + 3, y + 16, w.wrapping_sub(6), PAL_BUTTON2);
    hLine(x + 3, y + 17, w.wrapping_sub(6), PAL_BUTTON1);
}

/// Mouse button pressed in a dialog: should the widgets be tested?
unsafe fn mouseButtonDownLogic(mouseButton: u8) -> bool {
    // already holding one button and clicking the other: no mouse down handling
    if mouseButton == SDL_BUTTON_RIGHT && mouse.leftButtonPressed {
        mouse.rightButtonPressed = true;
        return false;
    }
    if mouseButton == SDL_BUTTON_LEFT && mouse.rightButtonPressed {
        mouse.leftButtonPressed = true;
        return false;
    }

    if mouseButton == SDL_BUTTON_LEFT {
        mouse.leftButtonPressed = true;
    } else if mouseButton == SDL_BUTTON_RIGHT {
        mouse.rightButtonPressed = true;
    }

    // no testing while an object is in use
    if mouse.lastUsedObjectType != OBJECT_NONE {
        return false;
    }
    // kludge #2 (from the C)
    if mouse.lastUsedObjectType != OBJECT_PUSHBUTTON && mouse.lastUsedObjectID != OBJECT_ID_NONE {
        return false;
    }
    // kludge #3
    if !mouse.rightButtonPressed {
        mouse.lastUsedObjectID = OBJECT_ID_NONE;
    }
    true
}

/// Mouse button released in a dialog: should the widgets be released?
unsafe fn mouseButtonUpLogic(mouseButton: u8) -> bool {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    armMacGhostMouseCursorFix();

    if mouseButton == SDL_BUTTON_LEFT {
        mouse.leftButtonPressed = false;
    } else if mouseButton == SDL_BUTTON_RIGHT {
        mouse.rightButtonPressed = false;
    }
    editor.textCursorBlinkCounter = 0;

    // both buttons were held and *one* was released: don't release the object
    mouse.leftButtonPressed == mouse.rightButtonPressed
}

/// Common start of okBox()/inputBox(): stop text editing and Disk Op
/// delete/rename mode. False if a dialog is already open.
unsafe fn begin_dialog() -> bool {
    if editor.editTextFlag {
        exitTextEditing();
        keyb.ignoreCurrKeyUp = false; // don't handle the key-up kludge here
    }
    if mouse.mode != MOUSE_MODE_NORMAL {
        setMouseMode(MOUSE_MODE_NORMAL as u8);
    }
    !ui.sysReqShown
}

/// Number of buttons of a dialog type.
fn button_count(t: usize) -> u16 {
    buttonText[t].iter().filter(|s| !s.is_empty()).count() as u16
}

/// Dialog width: content width plus margins, at least the buttons' width, at most 600.
fn dialog_width(content: u16, buttons_w: u16) -> u16 {
    let mut wlen = content;
    if buttons_w > wlen {
        wlen = buttons_w;
    }
    wlen = wlen.wrapping_add(100);
    wlen.min(600)
}

/// Common end of okBox()/inputBox().
unsafe fn end_dialog(oldID: i16, oldType: i16, wasBusy: bool) {
    mouse.lastUsedObjectID = oldID;
    mouse.lastUsedObjectType = oldType;
    unstuckLastUsedGUIElement();

    showBottomScreen();
    SDL_EventState(SDL_DROPFILE, SDL_ENABLE);

    if wasBusy {
        mouseAnimOn();
    }
}

/// A message box with buttons (`type`: one of the seven dialog types).
/// Returns the button number (1..), or 0 for Esc / already open.
/// With `checkBoxCallback` the box gets a "Don't show again" check box.
/// Only call this from the main input/video thread.
#[no_mangle]
pub unsafe extern "C" fn okBox(
    type_: i16,
    headline: *const c_char,
    text: *const c_char,
    checkBoxCallback: Option<unsafe extern "C" fn()>,
) -> i16 {
    const DEFAULT_PUSHBUTTON_WIDTH: u16 = 80;

    let wasBusy = vread!(editor.busy);
    if !begin_dialog() {
        return 0;
    }
    let Some(t) = usize::try_from(type_).ok().filter(|&t| t < NUM_SYSREQ_TYPES) else {
        return 0; // (an invalid type is undefined behaviour in the C)
    };

    SDL_EventState(SDL_DROPFILE, SDL_DISABLE);
    ui.sysReqShown = true;
    mouseAnimOff();

    let oldLastUsedObjectID = mouse.lastUsedObjectID;
    let oldLastUsedObjectType = mouse.lastUsedObjectType;

    let numButtons = button_count(t);
    let tlen = textWidth(text);
    let hlen = textWidth(headline);
    let tx = (numButtons as u32 * 100 - 20) as u16;
    let wlen = dialog_width(tlen.max(hlen), tx);

    let headlineX = centered(hlen);
    let textX = centered(tlen);
    let x = centered(wlen);
    let y = dialog_y();

    // widest button
    let mut buttonWidthHi = DEFAULT_PUSHBUTTON_WIDTH;
    for i in 0..numButtons as usize {
        buttonWidthHi = buttonWidthHi.max(textWidth(buttonText[t][i].as_ptr()).wrapping_add(10));
    }

    // buttons
    for i in 0..numButtons {
        let p = &mut pushButtons[i as usize];
        p.caption = buttonText[t][i as usize].as_ptr() as *mut c_char;
        p.x = (centered(tx) as u32 + i as u32 * 100) as u16;
        p.y = y + 42;
        p.w = buttonWidthHi;
        p.h = 16;
        p.visible = true;
    }

    // "don't show again" check box
    let hasCheckbox = checkBoxCallback.is_some();
    if hasCheckbox {
        let c = &mut checkBoxes[0];
        c.x = x + 5;
        c.y = y + 50;
        c.clickAreaWidth = 116;
        c.clickAreaHeight = 12;
        c.checked = false;
        c.callbackFunc = checkBoxCallback;
        c.visible = true;
    }

    mouse.lastUsedObjectType = OBJECT_NONE;
    mouse.lastUsedObjectID = OBJECT_ID_NONE;
    mouse.leftButtonPressed = false;
    mouse.rightButtonPressed = false;

    // input/rendering loop
    let mut returnVal: i16 = 0;
    let mut ev = SdlEvent([0; SDL_EVENT_SIZE]);
    while ui.sysReqShown {
        beginFPSCounter();
        readMouseXY();
        setSyncedReplayerVars();

        if mouse.leftButtonPressed || mouse.rightButtonPressed {
            if mouse.lastUsedObjectType == OBJECT_PUSHBUTTON {
                handlePushButtonsWhileMouseDown();
            } else if mouse.lastUsedObjectType == OBJECT_CHECKBOX {
                handleCheckBoxesWhileMouseDown();
            }
        }

        while poll_event(&mut ev) {
            handleWaitVblQuirk(&mut ev);

            match ev.kind() {
                SDL_KEYDOWN => {
                    let sym = ev.key_sym();
                    if sym == SDLK_ESCAPE {
                        // (a held-down Esc doesn't immediately close the box)
                        if ev.key_repeat() == 0 {
                            returnVal = 0;
                            ui.sysReqShown = false;
                        }
                    } else if sym == SDLK_RETURN {
                        returnVal = 1;
                        ui.sysReqShown = false;
                        keyb.ignoreCurrKeyUp = true; // no key-up handling for keys that were pressed
                        keyb.ignoreNoteEnterKey = true; // yet another kludge (prevent sample trigger)
                    }

                    if let Some(i) = (0..numButtons as usize).find(|&i| shortCut[t][i] == sym) {
                        returnVal = i as i16 + 1;
                        ui.sysReqShown = false;
                        keyb.ignoreCurrKeyUp = true;
                    }
                }
                SDL_MOUSEBUTTONUP => {
                    if mouseButtonUpLogic(ev.button()) {
                        if hasCheckbox {
                            testCheckBoxMouseRelease();
                        }
                        returnVal = testPushButtonMouseRelease(false) + 1;
                        if returnVal > 0 {
                            ui.sysReqShown = false;
                        }
                        mouse.lastUsedObjectID = OBJECT_ID_NONE;
                        mouse.lastUsedObjectType = OBJECT_NONE;
                    }
                }
                SDL_MOUSEBUTTONDOWN => {
                    if mouseButtonDownLogic(ev.button()) && (testPushButtonMouseDown() || testCheckBoxMouseDown()) {
                        continue;
                    }
                }
                #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                SDL_MOUSEMOTION => armMacGhostMouseCursorFix(),
                _ => {}
            }

            if !ui.sysReqShown {
                break;
            }
        }

        if !ui.sysReqShown {
            break;
        }
        handleRedrawing();

        // the box
        drawWindow(wlen);
        textOutShadow(headlineX, y + 4, PAL_FORGRND, PAL_BUTTON2, headline);
        textOutShadow(textX, y + 24, PAL_FORGRND, PAL_BUTTON2, text);
        for i in 0..numButtons {
            drawPushButton(i);
        }
        if hasCheckbox {
            drawCheckBox(0);
            textOutShadow(x + 21, y + 52, PAL_FORGRND, PAL_BUTTON2, c"Don't show again".as_ptr());
        }

        flipFrame();
        endFPSCounter();
    }

    for i in 0..numButtons {
        hidePushButton(i);
    }
    if hasCheckbox {
        hideCheckBox(0);
    }

    end_dialog(oldLastUsedObjectID, oldLastUsedObjectType, wasBusy);
    returnVal
}

/// A text input box editing `edText` (NUL-terminated, room for
/// `maxStrLen` characters plus the NUL). Returns the button number (1..),
/// or 0 for Esc / already open. Only call this from the main input/video thread.
#[no_mangle]
pub unsafe extern "C" fn inputBox(type_: i16, headline: *const c_char, edText: *mut c_char, maxStrLen: u16) -> i16 {
    const PUSHBUTTON_W: u16 = 80;
    const TEXTBOX_W: u16 = 250;
    let wasBusy = vread!(editor.busy);
    if !begin_dialog() {
        return 0;
    }
    let Some(ty) = usize::try_from(type_).ok().filter(|&t| t < NUM_SYSREQ_TYPES) else {
        return 0; // (an invalid type is undefined behaviour in the C)
    };

    let oldLastUsedObjectID = mouse.lastUsedObjectID;
    let oldLastUsedObjectType = mouse.lastUsedObjectType;

    // text box 0
    let t: *mut TextBox = addr_of_mut!(textBoxes[0]);
    std::ptr::write_bytes(t, 0, 1);
    (*t).w = TEXTBOX_W;
    (*t).h = 12;
    (*t).tx = 2;
    (*t).ty = 1;
    (*t).textPtr = edText;
    (*t).maxChars = maxStrLen;
    (*t).changeMouseCursor = true;
    (*t).renderBufW = (9 + 1) * maxStrLen; // 9 = widest glyph (+1 for kerning)
    (*t).renderBufH = 10; // 10 = tallest glyph
    (*t).renderW = (*t).w - (*t).tx as u16 * 2;
    let mut renderBuf = vec![0u8; (*t).renderBufW as usize * (*t).renderBufH as usize];
    (*t).renderBuf = renderBuf.as_mut_ptr();

    SDL_EventState(SDL_DROPFILE, SDL_DISABLE);
    ui.sysReqShown = true;
    mouseAnimOff();

    let hlen = textWidth(headline);
    let headlineX = centered(hlen);
    let numButtons = button_count(ty);
    let tx = (numButtons as u32 * 100 - 20) as u16;
    let wlen = dialog_width(hlen.max(TEXTBOX_W), tx);

    let y = dialog_y();
    (*t).x = centered(TEXTBOX_W);
    (*t).y = y + 24;
    (*t).visible = true;

    // buttons
    for i in 0..numButtons {
        let p = &mut pushButtons[i as usize];
        p.w = PUSHBUTTON_W;
        p.h = 16;
        p.x = (centered(tx) as u32 + i as u32 * 100) as u16;
        p.y = y + 42;
        p.caption = buttonText[ty][i as usize].as_ptr() as *mut c_char;
        p.visible = true;
    }
    keyb.leftShiftPressed = false; // kludge
    setTextCursorToEnd(t);

    mouse.lastEditBox = 0;
    editor.editTextFlag = true;
    SDL_StartTextInput();

    mouse.lastUsedObjectType = OBJECT_NONE;
    mouse.lastUsedObjectID = OBJECT_ID_NONE;
    mouse.leftButtonPressed = false;
    mouse.rightButtonPressed = false;

    // the sample editor's filter dialog previews instead of closing on its second button
    let preview = |returnVal: i16| type_ == 6 && returnVal == 2;

    // input/rendering loop
    let mut returnVal: i16 = 0;
    let mut ev = SdlEvent([0; SDL_EVENT_SIZE]);
    while ui.sysReqShown {
        beginFPSCounter();
        readMouseXY();
        readKeyModifiers();
        setSyncedReplayerVars();

        if mouse.leftButtonPressed || mouse.rightButtonPressed {
            if mouse.lastUsedObjectType == OBJECT_PUSHBUTTON {
                handlePushButtonsWhileMouseDown();
            } else if mouse.lastUsedObjectType == OBJECT_TEXTBOX {
                handleTextBoxWhileMouseDown();
            }
        }

        while poll_event(&mut ev) {
            handleWaitVblQuirk(&mut ev);

            match ev.kind() {
                SDL_TEXTINPUT => {
                    if editor.editTextFlag {
                        if keyb.ignoreTextEditKey {
                            keyb.ignoreTextEditKey = false;
                            continue;
                        }
                        let inputText = utf8ToCp850(ev.text(), false);
                        if !inputText.is_null() {
                            if *inputText != 0 {
                                handleTextEditInputChar(*inputText);
                            }
                            free(inputText as *mut c_void);
                        }
                    }
                }
                SDL_KEYDOWN => {
                    let sym = ev.key_sym();
                    if sym == SDLK_ESCAPE {
                        returnVal = 0;
                        ui.sysReqShown = false;
                    } else if sym == SDLK_RETURN {
                        returnVal = 1;
                        ui.sysReqShown = false;
                        keyb.ignoreCurrKeyUp = true; // no key-up handling for keys that were pressed
                        keyb.ignoreNoteEnterKey = true; // yet another kludge (prevent sample trigger)
                    }

                    if editor.editTextFlag {
                        handleTextEditControl(sym);
                    } else {
                        // (the C uses the OK/Cancel shortcuts for every type)
                        for i in 0..numButtons as usize {
                            if shortCut[1][i] == sym {
                                // (the C tests the return value so far, not this button)
                                if preview(returnVal) {
                                    if *edText != 0 {
                                        sfxPreviewFilter(atoi(edText) as u32);
                                    }
                                } else {
                                    returnVal = i as i16 + 1;
                                    ui.sysReqShown = false;
                                    keyb.ignoreCurrKeyUp = true;
                                    break;
                                }
                            }
                        }
                    }
                }
                SDL_MOUSEBUTTONUP => {
                    if mouseButtonUpLogic(ev.button()) {
                        returnVal = testPushButtonMouseRelease(false) + 1;
                        if returnVal > 0 {
                            if preview(returnVal) {
                                if *edText != 0 {
                                    sfxPreviewFilter(atoi(edText) as u32);
                                }
                            } else {
                                ui.sysReqShown = false;
                            }
                        }
                        mouse.lastUsedObjectID = OBJECT_ID_NONE;
                        mouse.lastUsedObjectType = OBJECT_NONE;
                    }
                }
                SDL_MOUSEBUTTONDOWN => {
                    if mouseButtonDownLogic(ev.button()) && (testTextBoxMouseDown() || testPushButtonMouseDown()) {
                        continue;
                    }
                }
                #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                SDL_MOUSEMOTION => armMacGhostMouseCursorFix(),
                _ => {}
            }

            if !ui.sysReqShown {
                break;
            }
        }

        if !ui.sysReqShown {
            break;
        }

        handleRedrawing();

        // the box
        drawWindow(wlen);
        textOutShadow(headlineX, y + 4, PAL_FORGRND, PAL_BUTTON2, headline);
        let (bx, by, bw, bh) = ((*t).x, (*t).y, (*t).w, (*t).h as u16);
        clearRect(bx, by, bw, bh);
        hLine(bx - 1, by - 1, bw + 2, PAL_BUTTON2);
        vLine(bx - 1, by, bh + 1, PAL_BUTTON2);
        hLine(bx, by + bh, bw + 1, PAL_BUTTON1);
        vLine(bx + bw, by, bh, PAL_BUTTON1);
        drawTextBox(0);
        for i in 0..numButtons {
            drawPushButton(i);
        }

        flipFrame();
        endFPSCounter();
    }

    editor.editTextFlag = false;
    SDL_StopTextInput();

    for i in 0..numButtons {
        hidePushButton(i);
    }
    hideTextBox(0);
    (*t).renderBuf = null_mut(); // (the C left a dangling pointer here)
    drop(renderBuf);

    end_dialog(oldLastUsedObjectID, oldLastUsedObjectType, wasBusy);
    returnVal
}

/// Tests: the messages okBoxThreadSafe() was asked to show before the main
/// loop runs (it shows nothing and returns 0 then), as "headline: text".
#[cfg(test)]
pub(crate) static TEST_THREADSAFE_LOG: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// okBox() for other threads: hands the box to the main loop and waits.
/// Must NOT be called from the main input/video thread.
#[no_mangle]
pub unsafe extern "C" fn okBoxThreadSafe(
    type_: i16,
    headline: *const c_char,
    text: *const c_char,
    checkBoxCallback: Option<unsafe extern "C" fn()>,
) -> i16 {
    if !vread!(editor.mainLoopOngoing) {
        #[cfg(test)]
        TEST_THREADSAFE_LOG.lock().unwrap_or_else(|e| e.into_inner()).push(format!(
            "{}: {}",
            CStr::from_ptr(headline).to_string_lossy(),
            CStr::from_ptr(text).to_string_lossy()
        ));
        return 0; // the main loop hasn't started yet
    }

    // the exact time doesn't matter; about one video frame makes sense
    let waitTime = ((1000.0 / VBLANK_HZ as f64) + 0.5) as u32;

    // one at a time
    while vread!(okBoxData.active) {
        SDL_Delay(waitTime);
    }

    okBoxData.checkBoxCallback = checkBoxCallback;
    okBoxData.r#type = type_;
    okBoxData.headline = headline;
    okBoxData.text = text;
    vwrite!(okBoxData.active, true);

    while vread!(okBoxData.active) {
        SDL_Delay(waitTime);
    }
    okBoxData.returnData
}

unsafe fn askQuit_RandomMsg() -> bool {
    let (text, type_) = quitMessage[(rand() as usize) % quitMessage.len()];
    okBox(type_, c"System request".as_ptr(), text.as_ptr(), None) == 1
}

#[no_mangle]
pub unsafe extern "C" fn askUnsavedChanges(type_: u8) -> bool {
    let text = if type_ == ASK_TYPE_QUIT {
        c"You have unsaved changes in your song. Do you still want to quit and lose ALL changes?"
    } else {
        c"You have unsaved changes in your song. Load new song and lose ALL changes?"
    };
    okBox(2, c"System request".as_ptr(), text.as_ptr(), None) == 1
}

#[no_mangle]
pub unsafe extern "C" fn quitBox(skipQuitMsg: bool) -> i16 {
    if ui.sysReqShown {
        return 0;
    }
    if !song.isModified && skipQuitMsg {
        return 1;
    }
    if song.isModified {
        return askUnsavedChanges(ASK_TYPE_QUIT) as i16;
    }
    askQuit_RandomMsg() as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_sizes() {
        assert_eq!(button_count(0), 1);
        assert_eq!(button_count(3), 4);
        assert_eq!(dialog_width(50, 180), 280);
        assert_eq!(dialog_width(550, 180), 600);
        assert_eq!(centered(600), 16);
    }
}

/* ----------------------- text-only message boxes ----------------------- */

/// An error message box outside the GUI (before the window exists, or after a
/// crash): the C's `showErrorMsgBox()`, which took a printf-style format; the
/// Rust callers format the text themselves. (Cut to 512 bytes, like the C.)
pub unsafe fn showErrorMsg(text: &CStr) {
    let t = text.to_bytes();
    let t = CString::new(&t[..t.len().min(512)]).unwrap_or_default();

    // SDL message boxes can be very buggy on Windows XP, use MessageBoxA() instead
    #[cfg(windows)]
    {
        extern "system" {
            fn MessageBoxA(hwnd: *mut c_void, text: *const c_char, caption: *const c_char, kind: u32) -> c_int;
        }
        const MB_OK: u32 = 0;
        const MB_ICONERROR: u32 = 0x10;
        MessageBoxA(std::ptr::null_mut(), t.as_ptr(), c"Error".as_ptr(), MB_OK | MB_ICONERROR);
    }
    #[cfg(not(windows))]
    {
        extern "C" {
            fn SDL_ShowSimpleMessageBox(flags: u32, title: *const c_char, message: *const c_char, window: *mut c_void) -> c_int;
        }
        const SDL_MESSAGEBOX_ERROR: u32 = 0x10;
        SDL_ShowSimpleMessageBox(SDL_MESSAGEBOX_ERROR, c"Error".as_ptr(), t.as_ptr(), std::ptr::null_mut());
    }
}

/// `showErrorMsg()` for C (the tests' variadic `showErrorMsgBox()` stand-in
/// formats its text and calls this).
#[no_mangle]
pub unsafe extern "C" fn ft2_showErrorMsg(text: *const c_char) {
    showErrorMsg(CStr::from_ptr(text));
}

/// The loaders' message box (`myLoaderMsgBox()`): "System message".
pub unsafe extern "C" fn loaderMsgBoxText(text: *const c_char) {
    okBox(0, c"System message".as_ptr(), text, None);
}

/// The loaders' message box from a loading thread (`myLoaderMsgBoxThreadSafe()`):
/// waits until the main loop has shown and closed it.
pub unsafe extern "C" fn loaderMsgBoxTextThreadSafe(text: *const c_char) {
    okBoxThreadSafe(0, c"System message".as_ptr(), text, None);
}

