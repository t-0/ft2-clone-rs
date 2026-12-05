//! Mouse input and pointer (port of `ft2_mouse.c`): reading and scaling the
//! mouse position, the software pointer sprite and the hardware (OS) cursors,
//! the busy animation, text-box pointer switching, and dispatching button
//! and wheel events to the GUI objects (which are still C).

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs, clippy::missing_safety_doc)]

use crate::ft2_pattern_ed::{handlePatternDataMouseDown};
use crate::ft2_audioselector::{scrollAudInputDevListDown, scrollAudInputDevListUp, scrollAudOutputDevListDown, scrollAudOutputDevListUp, testAudioDeviceListsMouseDown};
use crate::ft2_midi::{scrollMidiInputDevListDown, scrollMidiInputDevListUp, testMidiInputDeviceListMouseDown};
use std::ffi::{c_int, c_void};
use crate::ft2_config::config;

use crate::ft2_audio::resumeAudio;
use crate::ft2_bmp::{bmp, PAL_TRANSPR};
use crate::ft2_draw::{PAL_BCKGRND, SCREEN_H, SCREEN_W};
use crate::ft2_replayer::{
    decCurIns, decCurSmp, decSongPos, incCurIns, incCurSmp, incSongPos, instr, patternNumRows, setSongModifiedFlag,
    setSongPos, songPlaying, RESET_SONG_TICK,
};
use crate::ft2_structs::{editor, ui};
use crate::ft2_keyboard::keyb;
use crate::widgets::sysreqs::quitBox;
use crate::widgets::textboxes::{handleTextBoxWhileMouseDown, testTextBoxMouseDown, textBoxes};
use crate::ft2_video::{
    changeSpriteData, hideSprite, setLeftLoopPinState, setRightLoopPinState, setSpritePos, video, HARDWARE_MOUSE,
    SDL_BLENDMODE_NONE, SPRITE_MOUSE_POINTER,
};
use crate::scopes::ft2_scopes::testScopesMouseDown;
use crate::widgets::checkboxes::{handleCheckBoxesWhileMouseDown, testCheckBoxMouseDown, testCheckBoxMouseRelease};
use crate::widgets::pushbuttons::{handlePushButtonsWhileMouseDown, testPushButtonMouseDown, testPushButtonMouseRelease};
use crate::widgets::radiobuttons::{handleRadioButtonsWhileMouseDown, testRadioButtonMouseDown, testRadioButtonMouseRelease};
use crate::widgets::scrollbars::{handleScrollBarsWhileMouseDown, testScrollBarMouseDown, testScrollBarMouseRelease};
use crate::ft2_inst_ed::{testInstrPanEnvMouseDown, testInstrSwitcherMouseDown, testInstrVolEnvMouseDown, testPianoKeysMouseDown};
use crate::ft2_sample_ed::{fixSample, handleSampleDataMouseDown, mouseZoomSampleDataIn, mouseZoomSampleDataOut, scrollSampleDataLeft, scrollSampleDataRight, testSmpEdMouseUp, writeSample};

/// `MOUSE_CURSOR_W`, `MOUSE_CURSOR_H` (ft2_mouse.h)
pub const MOUSE_CURSOR_W: u16 = 26;
pub const MOUSE_CURSOR_H: u16 = 23;
pub const MOUSE_GLASS_ANI_FRAMES: i32 = 22;
pub const MOUSE_CLOCK_ANI_FRAMES: i32 = 5;

pub const MOUSE_MODE_NORMAL: i8 = 0;
pub const MOUSE_MODE_DELETE: i8 = 1;
pub const MOUSE_MODE_RENAME: i8 = 2;

// ft2_config.h
pub const MOUSE_IDLE_SHAPE_NICE: i16 = 0;
#[allow(dead_code)] // (checked against the C in the layout test)
pub const MOUSE_IDLE_SHAPE_UGLY: i16 = 1;
#[allow(dead_code)] // (checked against the C in the layout test)
pub const MOUSE_IDLE_SHAPE_AWFUL: i16 = 2;
pub const MOUSE_IDLE_SHAPE_USABLE: i16 = 3;
pub const MOUSE_IDLE_TEXT_EDIT: i16 = 4;
pub const MOUSE_BUSY_SHAPE_CLOCK: i16 = 0;
pub const USE_OS_MOUSE_POINTER: u8 = 8;

// ft2_palette.h
pub const PAL_MOUSEPT: u8 = 12;

// ft2_gui.h
pub const OBJECT_ID_NONE: i16 = -1;
pub const OBJECT_NONE: i16 = 0;
pub const OBJECT_PUSHBUTTON: i16 = 1;
pub const OBJECT_RADIOBUTTON: i16 = 2;
pub const OBJECT_CHECKBOX: i16 = 3;
pub const OBJECT_SCROLLBAR: i16 = 4;
pub const OBJECT_TEXTBOX: i16 = 5;
pub const OBJECT_INSTRSWITCH: i16 = 6;
pub const OBJECT_PATTERNMARK: i16 = 7;
pub const OBJECT_DISKOPLIST: i16 = 8;
pub const OBJECT_SMPDATA: i16 = 9;
pub const OBJECT_PIANO: i16 = 10;
pub const OBJECT_INSVOLENV: i16 = 11;
pub const OBJECT_INSPANENV: i16 = 12;

// SDL2
pub const SDL_BUTTON_LEFT: u8 = 1;
pub const SDL_BUTTON_RIGHT: u8 = 3;
pub const SDL_BUTTON_LMASK: u32 = 1;
pub const SDL_BUTTON_RMASK: u32 = 4;
pub const SDL_MOUSEBUTTONUP: u32 = 0x402;
pub const SDL_EVENT_SIZE: usize = 56;
pub const SDL_EVENT_BUTTON_OFFSET: usize = 16;

const NUM_CURSORS: usize = 6;
const CURSOR_SIZE: usize = MOUSE_CURSOR_W as usize * MOUSE_CURSOR_H as usize;

/// `mouse_t` (ft2_mouse.h)
#[repr(C)]
pub struct Mouse {
    /* volatile */ pub setPosFlag: bool,
    pub leftButtonPressed: bool,
    pub rightButtonPressed: bool,
    pub leftButtonReleased: bool,
    pub rightButtonReleased: bool,
    pub firstTimePressingButton: bool,
    pub mouseOverTextBox: bool,
    pub buttonCounter: i8,
    pub mode: i8,
    pub lastUsedObjectID: i16,
    pub lastUsedObjectType: i16,
    pub lastEditBox: i16,
    pub absX: i32,
    pub absY: i32,
    pub rawX: i32,
    pub rawY: i32,
    pub x: i32,
    pub y: i32,
    pub lastX: i32,
    pub lastY: i32,
    pub xBias: i32,
    pub yBias: i32,
    pub setPosX: i32,
    pub setPosY: i32,
    pub buttonState: u32,
}

#[no_mangle]
pub static mut mouse: Mouse = unsafe { std::mem::zeroed() };

/// The start of `SDL_Surface` (the fields used here; offsets checked in ft2_layout.rs)
#[repr(C)]
pub struct SdlSurfaceHead {
    pub flags: u32,
    pub format: *mut c_void,
    pub w: c_int,
    pub h: c_int,
    pub pitch: c_int,
    pub pixels: *mut c_void,
}

pub(crate) static mut mouseBusyGfxBackwards: bool = false;
pub(crate) static mut mouseShape: i16 = 0;
pub(crate) static mut mouseModeGfxOffs: i32 = 0;
pub(crate) static mut mouseBusyGfxFrame: i32 = 0;
static mut cursors: [*mut c_void; NUM_CURSORS] = [std::ptr::null_mut(); NUM_CURSORS];

extern "C" {
    fn SDL_SetCursor(cursor: *mut c_void);
    fn SDL_GetDefaultCursor() -> *mut c_void;
    fn SDL_FreeCursor(cursor: *mut c_void);
    fn SDL_CreateColorCursor(surface: *mut SdlSurfaceHead, hot_x: c_int, hot_y: c_int) -> *mut c_void;
    fn SDL_CreateRGBSurface(flags: u32, w: c_int, h: c_int, depth: c_int, r: u32, g: u32, b: u32, a: u32)
        -> *mut SdlSurfaceHead;
    fn SDL_FreeSurface(surface: *mut SdlSurfaceHead);
    fn SDL_MapRGB(format: *const c_void, r: u8, g: u8, b: u8) -> u32;
    fn SDL_SetSurfaceBlendMode(surface: *mut SdlSurfaceHead, mode: c_int) -> c_int;
    fn SDL_SetColorKey(surface: *mut SdlSurfaceHead, flag: c_int, key: u32) -> c_int;
    fn SDL_SetSurfaceRLE(surface: *mut SdlSurfaceHead, flag: c_int) -> c_int;
    fn SDL_LockSurface(surface: *mut SdlSurfaceHead) -> c_int;
    fn SDL_UnlockSurface(surface: *mut SdlSurfaceHead);
    fn SDL_ShowCursor(toggle: c_int) -> c_int;
    fn SDL_PushEvent(event: *mut u8) -> c_int;
    fn SDL_WarpMouseInWindow(window: *mut c_void, x: c_int, y: c_int);
    fn SDL_GetMouseState(x: *mut c_int, y: *mut c_int) -> u32;
    fn SDL_GetGlobalMouseState(x: *mut c_int, y: *mut c_int) -> u32;
    fn SDL_GetWindowPosition(window: *mut c_void, x: *mut c_int, y: *mut c_int);

    // ft2_mouse_shim.c / ft2_video_shim.c (config, keyboard and GUI enum values)

    // not ported yet
    fn helpScrollUp();
    fn helpScrollDown();
    fn pbDiskOpListUp();
    fn pbDiskOpListDown();
    fn testDiskOpMouseDown(mouseHeldDown: bool) -> bool;
    fn testDiskOpMouseRelease();
}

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

unsafe fn hardware_mouse() -> bool {
    config.specialFlags2 & HARDWARE_MOUSE != 0
}

// ---------------------------------------------------------------------------
// OS cursors (hardware mouse)

/// M E G A K L U D G E (from the C): the mouse cursor can sometimes change back
/// to the OS stock one (or show both) on Macs with a notch in fullscreen mode.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[no_mangle]
pub unsafe extern "C" fn armMacGhostMouseCursorFix() {
    if video.fullscreen {
        SDL_SetCursor(std::ptr::null_mut()); // forces redraw
    }
}

unsafe fn setSystemCursor(cur: *mut c_void) -> bool {
    if config.specialFlags2 & USE_OS_MOUSE_POINTER != 0 {
        SDL_SetCursor(SDL_GetDefaultCursor());
        return true;
    }
    if cur.is_null() {
        SDL_SetCursor(SDL_GetDefaultCursor());
        return false;
    }
    SDL_SetCursor(cur);
    true
}

unsafe fn set_mode_cursor() {
    match mouse.mode {
        MOUSE_MODE_NORMAL => setSystemCursor(cursors[0]),
        MOUSE_MODE_DELETE => setSystemCursor(cursors[1]),
        MOUSE_MODE_RENAME => setSystemCursor(cursors[2]),
        _ => false,
    };
}

#[no_mangle]
pub unsafe extern "C" fn freeMouseCursors() {
    SDL_SetCursor(SDL_GetDefaultCursor());
    for c in cursors.iter_mut() {
        if !c.is_null() {
            SDL_FreeCursor(*c);
            *c = std::ptr::null_mut();
        }
    }
}

/// Cursor creation failed: fall back to the OS pointer or the software mouse.
unsafe fn cursor_creation_failed() -> bool {
    freeMouseCursors();
    if config.specialFlags2 & USE_OS_MOUSE_POINTER != 0 {
        SDL_ShowCursor(1);
    } else {
        // enable software mouse
        config.specialFlags2 = config.specialFlags2 & !HARDWARE_MOUSE;
        SDL_ShowCursor(0);
    }
    false
}

/// Upscales pointer graphics `src` into `dst` (a `w`-pixel-wide surface).
/// Transparent pixels keep `colorkey`; other pixels besides the pointer and
/// border colours also become `colorkey`.
fn upscale_cursor(src: &[u8], dst: &mut [u32], w: usize, scale: usize, colorkey: u32, fg: u32, border: u32) {
    let (cw, ch) = (MOUSE_CURSOR_W as usize, MOUSE_CURSOR_H as usize);
    dst.fill(colorkey);
    for y in 0..ch {
        for ys in 0..scale {
            let row = (y * scale + ys) * w;
            for x in 0..cw {
                let p = src[y * cw + x];
                if p == PAL_TRANSPR {
                    continue;
                }
                let pixel = match p {
                    PAL_MOUSEPT => fg,
                    PAL_BCKGRND => border,
                    _ => colorkey,
                };
                dst[row + x * scale..row + (x + 1) * scale].fill(pixel);
            }
        }
    }
}

/// Creates the OS cursors, scaled for the current render size.
#[no_mangle]
pub unsafe extern "C" fn createMouseCursors() -> bool {
    freeMouseCursors();

    let shape = match config.mouseType {
        s @ MOUSE_IDLE_SHAPE_NICE..=MOUSE_IDLE_SHAPE_USABLE => s as usize,
        _ => 0,
    };
    let cursorsSrc = bmp.mouseCursors.wrapping_add(shape * CURSOR_SIZE);
    let scale = video.mouseCursorUpscaleFactor.min(8) as usize; // "just in case" cap

    for i in 0..NUM_CURSORS {
        let (w, h) = (MOUSE_CURSOR_W as usize * scale, MOUSE_CURSOR_H as usize * scale);
        let surface = SDL_CreateRGBSurface(0, w as c_int, h as c_int, 32, 0, 0, 0, 0);
        if surface.is_null() {
            return cursor_creation_failed();
        }

        let format = (*surface).format;
        let colorkey = SDL_MapRGB(format, 0x00, 0xFF, 0x00);
        let fg = SDL_MapRGB(format, 0xFF, 0xFF, 0xFF);
        let border = SDL_MapRGB(format, 0x00, 0x00, 0x00);

        SDL_SetSurfaceBlendMode(surface, SDL_BLENDMODE_NONE);
        SDL_SetColorKey(surface, 1, colorkey);
        SDL_SetSurfaceRLE(surface, 1);

        let src = match i {
            3 => bmp.mouseCursors.wrapping_add(12 * CURSOR_SIZE), // text edit cursor
            4 => bmp.mouseCursorBusyClock.wrapping_add(2 * CURSOR_SIZE), // busy (wall clock), a good still frame
            5 => bmp.mouseCursorBusyGlass.wrapping_add(2 * CURSOR_SIZE), // busy (hourglass), a good still frame
            _ => cursorsSrc.wrapping_add(i * 4 * CURSOR_SIZE), // normal idle + disk op "delete/rename" cursors
        };

        SDL_LockSurface(surface);
        // (the surface is 32-bit with no padding: pitch == w*4 for these widths)
        let pixels = std::slice::from_raw_parts_mut((*surface).pixels as *mut u32, w * h);
        if !src.is_null() {
            upscale_cursor(std::slice::from_raw_parts(src, CURSOR_SIZE), pixels, w, scale, colorkey, fg, border);
        }
        SDL_UnlockSurface(surface);

        // text edit cursor hotspot
        let (hotX, hotY) = if i == 3 {
            (2 * video.mouseCursorUpscaleFactor, 6 * video.mouseCursorUpscaleFactor)
        } else {
            (0, 0)
        };

        cursors[i] = SDL_CreateColorCursor(surface, hotX as c_int, hotY as c_int);
        SDL_FreeSurface(surface);
        if cursors[i].is_null() {
            return cursor_creation_failed();
        }
    }

    if hardware_mouse() {
        set_mode_cursor();
        SDL_ShowCursor(1);
    } else {
        SDL_ShowCursor(0);
    }
    true
}

// ---------------------------------------------------------------------------
// pointer shape and busy animation

#[no_mangle]
pub unsafe extern "C" fn setMousePosToCenter() {
    if video.fullscreen {
        mouse.setPosX = video.displayW >> 1;
        mouse.setPosY = video.displayH >> 1;
    } else {
        mouse.setPosX = video.renderW >> 1;
        mouse.setPosY = video.renderH >> 1;
    }
    vwrite!(mouse.setPosFlag, true);
}

#[no_mangle]
pub unsafe extern "C" fn animateBusyMouse() {
    if config.mouseAnimType == MOUSE_BUSY_SHAPE_CLOCK {
        if hardware_mouse() {
            setSystemCursor(cursors[4]);
            return;
        }

        if editor.framesPassed % 7 == 6 {
            if mouseBusyGfxBackwards {
                mouseBusyGfxFrame -= 1;
                if mouseBusyGfxFrame <= 0 {
                    mouseBusyGfxFrame = 0;
                    mouseBusyGfxBackwards = false;
                }
            } else {
                mouseBusyGfxFrame += 1;
                if mouseBusyGfxFrame >= MOUSE_CLOCK_ANI_FRAMES - 1 {
                    mouseBusyGfxFrame = MOUSE_CLOCK_ANI_FRAMES - 1;
                    mouseBusyGfxBackwards = true;
                }
            }
            let frame = (mouseBusyGfxFrame % MOUSE_CLOCK_ANI_FRAMES) as isize;
            changeSpriteData(SPRITE_MOUSE_POINTER, bmp.mouseCursorBusyClock.wrapping_offset(frame * CURSOR_SIZE as isize));
        }
    } else {
        if hardware_mouse() {
            setSystemCursor(cursors[5]);
            return;
        }

        if editor.framesPassed % 5 == 4 {
            mouseBusyGfxFrame = (mouseBusyGfxFrame + 1) % MOUSE_GLASS_ANI_FRAMES;
            let frame = mouseBusyGfxFrame as isize;
            changeSpriteData(SPRITE_MOUSE_POINTER, bmp.mouseCursorBusyGlass.wrapping_offset(frame * CURSOR_SIZE as isize));
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn setMouseShape(shape: i16) {
    let gfxPtr = if vread!(editor.busy) {
        // The C swaps the frame counts here (clock % 22, hourglass % 5); kept.
        // Only the first busy frame can differ, until animateBusyMouse() runs.
        if config.mouseAnimType == MOUSE_BUSY_SHAPE_CLOCK {
            let frame = (mouseBusyGfxFrame % MOUSE_GLASS_ANI_FRAMES) as isize;
            bmp.mouseCursorBusyClock.wrapping_offset(frame * CURSOR_SIZE as isize)
        } else {
            let frame = (mouseBusyGfxFrame % MOUSE_CLOCK_ANI_FRAMES) as isize;
            bmp.mouseCursorBusyGlass.wrapping_offset(frame * CURSOR_SIZE as isize)
        }
    } else {
        let offset = match shape {
            MOUSE_IDLE_SHAPE_NICE..=MOUSE_IDLE_SHAPE_USABLE => shape as isize,
            MOUSE_IDLE_TEXT_EDIT => 12,
            _ => return,
        };
        bmp.mouseCursors.wrapping_offset(mouseModeGfxOffs as isize + offset * CURSOR_SIZE as isize)
    };

    mouseShape = shape;
    changeSpriteData(SPRITE_MOUSE_POINTER, gfxPtr);

    if hardware_mouse() {
        set_mode_cursor();
    }
}

unsafe fn setTextEditMouse() {
    setMouseShape(MOUSE_IDLE_TEXT_EDIT);
    mouse.xBias = -2;
    mouse.yBias = -6;
    if hardware_mouse() {
        setSystemCursor(cursors[3]);
    }
}

unsafe fn clearTextEditMouse() {
    setMouseShape(config.mouseType);
    mouse.xBias = 0;
    mouse.yBias = 0;
    if hardware_mouse() {
        setSystemCursor(cursors[0]);
    }
}

pub(crate) unsafe fn changeCursorIfOverTextBoxes() {
    mouse.mouseOverTextBox = false;
    if vread!(editor.busy) || mouse.mode != MOUSE_MODE_NORMAL {
        return;
    }

    let (mx, my) = (mouse.x, mouse.y);
    for (i, t) in textBoxes.iter().enumerate() {
        if ui.sysReqShown && i != 0 {
            continue; // a system request can only have one (special) text box
        }
        if !t.visible {
            continue;
        }
        if !t.changeMouseCursor && (!editor.editTextFlag || i as i32 != mouse.lastEditBox as i32) {
            continue; // some kludge of sorts (from the C)
        }

        let (x, y, w, h) = (t.x as i32, t.y as i32, t.w as i32, t.h as i32);
        if my >= y && my < y + h && mx >= x && mx < x + w {
            mouse.mouseOverTextBox = true;
            if mouseShape != MOUSE_IDLE_TEXT_EDIT {
                setTextEditMouse();
            }
            return;
        }
    }

    // not inside a text edit box: set the mouse cursor back
    if mouseShape == MOUSE_IDLE_TEXT_EDIT {
        clearTextEditMouse();
    }
}

#[no_mangle]
pub unsafe extern "C" fn setMouseMode(mode: u8) {
    let offs = match mode as i8 {
        MOUSE_MODE_NORMAL => 0,
        MOUSE_MODE_DELETE => 4,
        MOUSE_MODE_RENAME => 8,
        _ => return,
    };
    mouse.mode = mode as i8;
    mouseModeGfxOffs = offs * CURSOR_SIZE as i32;
    setMouseShape(config.mouseType);
}

#[no_mangle]
pub unsafe extern "C" fn resetMouseBusyAnimation() {
    mouseBusyGfxBackwards = false;
    mouseBusyGfxFrame = 0;
}

/// Can be called from other threads.
#[no_mangle]
pub unsafe extern "C" fn setMouseBusy(busy: bool) {
    if busy {
        vwrite!(ui.setMouseIdle, false);
        vwrite!(ui.setMouseBusy, true);
    } else {
        vwrite!(ui.setMouseBusy, false);
        vwrite!(ui.setMouseIdle, true);
    }
}

#[no_mangle]
pub unsafe extern "C" fn mouseAnimOn() {
    vwrite!(ui.setMouseBusy, false);
    vwrite!(ui.setMouseIdle, false);
    vwrite!(editor.busy, true);
    setMouseShape(config.mouseAnimType);
}

#[no_mangle]
pub unsafe extern "C" fn mouseAnimOff() {
    vwrite!(ui.setMouseBusy, false);
    vwrite!(ui.setMouseIdle, false);
    vwrite!(editor.busy, false);
    setMouseShape(config.mouseType);
}

// ---------------------------------------------------------------------------
// wheel and buttons

unsafe fn mouseWheelDecRow() {
    if songPlaying {
        return;
    }
    let mut row = editor.row.wrapping_sub(1);
    if row < 0 {
        row = patternNumRows[editor.editPattern as usize] - 1;
    }
    setSongPos(-1, row, RESET_SONG_TICK);
}

unsafe fn mouseWheelIncRow() {
    if songPlaying {
        return;
    }
    let mut row = editor.row.wrapping_add(1);
    if row >= patternNumRows[editor.editPattern as usize] {
        row = 0;
    }
    setSongPos(-1, row, RESET_SONG_TICK);
}

/// `up ? a() : b()`
unsafe fn either(up: bool, a: unsafe extern "C" fn(), b: unsafe extern "C" fn()) {
    if up {
        a()
    } else {
        b()
    }
}

#[no_mangle]
pub unsafe extern "C" fn mouseWheelHandler(directionUp: bool) {
    if ui.sysReqShown || editor.editTextFlag {
        return;
    }
    let up = directionUp;
    let (mx, my) = (mouse.x, mouse.y);

    if ui.extendedPatternEditor {
        if my <= 52 {
            if mx <= 111 {
                either(up, decSongPos, incSongPos);
            } else if mx >= 386 {
                either(up, decCurIns, incCurIns);
            }
        } else if up {
            mouseWheelDecRow();
        } else {
            mouseWheelIncRow();
        }
        return;
    }

    if my < 173 {
        // top screens
        if ui.helpScreenShown {
            either(up, helpScrollUp, helpScrollDown);
            either(up, helpScrollUp, helpScrollDown);
        } else if ui.diskOpShown {
            // disk op: 3x speed
            if mx <= 355 {
                for _ in 0..3 {
                    either(up, pbDiskOpListUp, pbDiskOpListDown);
                }
            }
        } else if ui.configScreenShown {
            if editor.currConfigScreen == crate::ft2_config::CONFIG_SCREEN_AUDIO {
                // audio device selectors
                if (110..=355).contains(&mx) && my <= 173 {
                    if my < 87 {
                        either(up, scrollAudOutputDevListUp, scrollAudOutputDevListDown);
                    } else {
                        either(up, scrollAudInputDevListUp, scrollAudInputDevListDown);
                    }
                }
            } else if editor.currConfigScreen == crate::ft2_config::CONFIG_SCREEN_MIDI_INPUT {
                // MIDI input device selector
                if (110..=503).contains(&mx) && my <= 173 {
                    either(up, scrollMidiInputDevListUp, scrollMidiInputDevListDown);
                }
            }
        }

        if !ui.aboutScreenShown && !ui.helpScreenShown && !ui.configScreenShown && !ui.nibblesShown {
            if mx >= 421 && my <= 173 {
                if my <= 93 {
                    either(up, decCurIns, incCurIns);
                } else {
                    either(up, decCurSmp, incCurSmp);
                }
            } else if !ui.diskOpShown && mx <= 111 && my <= 76 {
                either(up, decSongPos, incSongPos);
            }
        }
    } else {
        // bottom screens
        if ui.sampleEditorShown {
            if (174..=328).contains(&my) {
                if keyb.leftShiftPressed {
                    either(up, scrollSampleDataLeft, scrollSampleDataRight);
                } else {
                    either(up, mouseZoomSampleDataIn, mouseZoomSampleDataOut);
                }
            }
        } else if ui.patternEditorShown {
            if up {
                mouseWheelDecRow();
            } else {
                mouseWheelIncRow();
            }
        }
    }
}

unsafe fn testSamplerDataMouseDown() -> bool {
    if ui.sampleEditorShown && (174..=327).contains(&mouse.y) && ui.sampleDataOrLoopDrag == -1 {
        handleSampleDataMouseDown(false);
        return true;
    }
    false
}

unsafe fn testPatternDataMouseDown() -> bool {
    if ui.patternEditorShown {
        let y1 = if ui.extendedPatternEditor { 71 } else { 176 };
        let y2 = if ui.pattChanScrollShown { 382 } else { 396 };
        if (y1..=y2).contains(&mouse.y) && (29..=602).contains(&mouse.x) {
            handlePatternDataMouseDown(false);
            return true;
        }
    }
    false
}

#[no_mangle]
pub unsafe extern "C" fn mouseButtonUpHandler(mouseButton: u8) {
    if mouseButton == SDL_BUTTON_LEFT {
        mouse.leftButtonPressed = false;
        mouse.leftButtonReleased = true;

        if ui.leftLoopPinMoving {
            setLeftLoopPinState(false);
            ui.leftLoopPinMoving = false;
        }
        if ui.rightLoopPinMoving {
            setRightLoopPinState(false);
            ui.rightLoopPinMoving = false;
        }
    } else if mouseButton == SDL_BUTTON_RIGHT {
        mouse.rightButtonPressed = false;
        mouse.rightButtonReleased = true;

        if editor.editSampleFlag {
            // right mouse button released after hand-editing sample data
            let ins = instr[editor.curInstr as usize];
            if !ins.is_null() {
                fixSample(&mut (*ins).smp[editor.curSmp as usize & 15]);
            }
            resumeAudio();
            if ui.sampleEditorShown {
                writeSample(true); // FORCE_SAMPLE_REDRAW
            }
            setSongModifiedFlag();
            editor.editSampleFlag = false;
        }
    }

    mouse.firstTimePressingButton = false;
    mouse.buttonCounter = 0;
    editor.textCursorBlinkCounter = 0;

    // if both buttons were used at the same time and *one* was released, don't release the GUI object
    if mouse.leftButtonPressed != mouse.rightButtonPressed {
        return;
    }

    if ui.sampleEditorShown {
        testSmpEdMouseUp();
    }

    mouse.lastX = 0;
    mouse.lastY = 0;
    ui.sampleDataOrLoopDrag = -1;

    // check if a GUI object was released
    testDiskOpMouseRelease();
    testPushButtonMouseRelease(true);
    testCheckBoxMouseRelease();
    testScrollBarMouseRelease();
    testRadioButtonMouseRelease();

    // revert the "delete/rename" mouse modes (disk op.)
    if mouse.mode != MOUSE_MODE_NORMAL
        && mouse.lastUsedObjectID != (crate::ft2_diskop::ids::PB_DISKOP_DELETE as i16)
        && mouse.lastUsedObjectID != (crate::ft2_diskop::ids::PB_DISKOP_RENAME as i16)
    {
        setMouseMode(MOUSE_MODE_NORMAL as u8);
    }

    mouse.lastUsedObjectID = OBJECT_ID_NONE;
    mouse.lastUsedObjectType = OBJECT_NONE;
}

#[no_mangle]
pub unsafe extern "C" fn mouseButtonDownHandler(mouseButton: u8) {
    // already holding one button and clicking the other: no mouse down handling
    let other_held = (mouseButton == SDL_BUTTON_RIGHT && mouse.leftButtonPressed)
        || (mouseButton == SDL_BUTTON_LEFT && mouse.rightButtonPressed);
    if other_held {
        if ui.sampleDataOrLoopDrag == -1 {
            if mouseButton == SDL_BUTTON_RIGHT {
                mouse.rightButtonPressed = true;
                mouse.rightButtonReleased = false;
            } else {
                mouse.leftButtonPressed = true;
                mouse.leftButtonReleased = false;
            }
        }

        // kludge: scope solo/unmute all must be done here
        if !ui.sysReqShown {
            testScopesMouseDown();
        }
        return;
    }

    // mouse 0,0 = open the exit dialog (also make sure the test always works in fullscreen mode)
    if (mouse.x == 0 && mouse.y == 0)
        || (video.fullscreen && (video.renderX > 0 || video.renderY > 0) && (mouse.rawX == 0 && mouse.rawY == 0))
    {
        if quitBox(false) == 1 {
            editor.throwExit = true;
        }

        // release button presses from okBox()
        mouse.leftButtonPressed = false;
        mouse.rightButtonPressed = false;
        mouse.leftButtonReleased = false;
        mouse.rightButtonReleased = false;
        return;
    }

    if mouseButton == SDL_BUTTON_LEFT {
        mouse.leftButtonPressed = true;
    } else if mouseButton == SDL_BUTTON_RIGHT {
        mouse.rightButtonPressed = true;
    }
    mouse.leftButtonReleased = false;
    mouse.rightButtonReleased = false;

    // no mouse down testing if an object is already in use
    if mouse.lastUsedObjectType != OBJECT_NONE {
        return;
    }

    // kludge #2 (lastUsedObjectType is OBJECT_NONE here, so this tests the ID only)
    if mouse.lastUsedObjectType != OBJECT_PUSHBUTTON && mouse.lastUsedObjectID != OBJECT_ID_NONE {
        return;
    }

    // kludge #3 :(
    if !mouse.rightButtonPressed {
        mouse.lastUsedObjectID = OBJECT_ID_NONE;
    }

    // Test the GUI objects. Clickable things never overlap, so stop at the first hit.

    testInstrSwitcherMouseDown(); // kludge: allow right click to both change instrument and edit text

    if testTextBoxMouseDown()
        || testPushButtonMouseDown()
        || testCheckBoxMouseDown()
        || testScrollBarMouseDown()
        || testRadioButtonMouseDown()
    {
        return;
    }

    // no need to test more widgets if a system request is shown
    if ui.sysReqShown {
        return;
    }

    let held = false;
    let _ = testInstrVolEnvMouseDown(held)
        || testInstrPanEnvMouseDown(held)
        || testDiskOpMouseDown(held)
        || testPianoKeysMouseDown(held)
        || testSamplerDataMouseDown()
        || testPatternDataMouseDown()
        || testScopesMouseDown()
        || testAudioDeviceListsMouseDown()
        || testMidiInputDeviceListMouseDown();
}

unsafe fn sendMouseButtonUpEvent(button: u8) {
    let mut event = [0u8; SDL_EVENT_SIZE];
    event[..4].copy_from_slice(&SDL_MOUSEBUTTONUP.to_ne_bytes());
    event[SDL_EVENT_BUTTON_OFFSET] = button;
    SDL_PushEvent(event.as_mut_ptr());
}

#[no_mangle]
pub unsafe extern "C" fn handleLastGUIObjectDown() {
    if mouse.lastUsedObjectType == OBJECT_NONE {
        return;
    }
    if !(mouse.leftButtonPressed || mouse.rightButtonPressed) {
        return;
    }

    if mouse.lastUsedObjectID != OBJECT_ID_NONE {
        match mouse.lastUsedObjectType {
            OBJECT_PUSHBUTTON => handlePushButtonsWhileMouseDown(),
            OBJECT_RADIOBUTTON => handleRadioButtonsWhileMouseDown(),
            OBJECT_CHECKBOX => handleCheckBoxesWhileMouseDown(),
            OBJECT_SCROLLBAR => handleScrollBarsWhileMouseDown(),
            OBJECT_TEXTBOX => handleTextBoxWhileMouseDown(),
            _ => {}
        }
    } else {
        // non-standard GUI elements
        let held = true;
        match mouse.lastUsedObjectType {
            OBJECT_INSTRSWITCH => {
                testInstrSwitcherMouseDown();
            }
            OBJECT_PATTERNMARK => handlePatternDataMouseDown(held),
            OBJECT_DISKOPLIST => {
                testDiskOpMouseDown(held);
            }
            OBJECT_SMPDATA => handleSampleDataMouseDown(held),
            OBJECT_PIANO => {
                testPianoKeysMouseDown(held);
            }
            OBJECT_INSVOLENV => {
                testInstrVolEnvMouseDown(held);
            }
            OBJECT_INSPANENV => {
                testInstrPanEnvMouseDown(held);
            }
            _ => {}
        }
    }

    // hack: send "mouse button up" events if the button(s) were released outside of the window
    if mouse.x < 0 || mouse.x >= SCREEN_W as i32 || mouse.y < 0 || mouse.y >= SCREEN_H as i32 {
        if mouse.leftButtonPressed && mouse.buttonState & SDL_BUTTON_LMASK == 0 {
            sendMouseButtonUpEvent(SDL_BUTTON_LEFT);
        }
        if mouse.rightButtonPressed && mouse.buttonState & SDL_BUTTON_RMASK == 0 {
            sendMouseButtonUpEvent(SDL_BUTTON_RIGHT);
        }
    }
}

// ---------------------------------------------------------------------------
// position

#[no_mangle]
pub unsafe extern "C" fn updateMouseScaling() {
    if video.renderW > 0 {
        video.dMouseXMul = SCREEN_W as f64 / video.renderW as f64;
    }
    if video.renderH > 0 {
        video.dMouseYMul = SCREEN_H as f64 / video.renderH as f64;
    }
}

#[no_mangle]
pub unsafe extern "C" fn readMouseXY() {
    if vread!(mouse.setPosFlag) {
        if !video.windowHidden {
            SDL_WarpMouseInWindow(video.window, mouse.setPosX, mouse.setPosY);
        }
        vwrite!(mouse.setPosFlag, false);
        return;
    }

    let (mut mx, mut my): (c_int, c_int) = (0, 0);
    if video.fullscreen {
        mouse.buttonState = SDL_GetMouseState(&mut mx, &mut my);
        mouse.absX = mx;
        mouse.absY = my;
    } else {
        mouse.buttonState = SDL_GetGlobalMouseState(&mut mx, &mut my);
        mouse.absX = mx;
        mouse.absY = my;

        // desktop coords to window coords
        let (mut windowX, mut windowY): (c_int, c_int) = (0, 0);
        SDL_GetWindowPosition(video.window, &mut windowX, &mut windowY);
        mx = mx.wrapping_sub(windowX);
        my = my.wrapping_sub(windowY);
    }

    mouse.rawX = mx;
    mouse.rawY = my;

    if video.fullscreen {
        // software mouse: keep the mouse inside the render area
        if !hardware_mouse() {
            let (x0, x1) = (video.renderX, video.renderX + video.renderW);
            let (y0, y1) = (video.renderY, video.renderY + video.renderH);
            let mut warpMouse = false;

            if mx < x0 {
                mx = x0;
                warpMouse = true;
            } else if mx >= x1 {
                mx = x1 - 1;
                warpMouse = true;
            }
            if my < y0 {
                my = y0;
                warpMouse = true;
            } else if my >= y1 {
                my = y1 - 1;
                warpMouse = true;
            }

            if warpMouse {
                SDL_WarpMouseInWindow(video.window, mx, my);
            }
        }

        // fullscreen coords to (centered image) window coords
        mx -= video.renderX;
        my -= video.renderY;
    }

    // kludge: this can happen and prevent buttons from pressing on the very first row of pixels
    if mx == -1 {
        mx = 0;
    }
    if my == -1 {
        my = 0;
    }

    // scale to the 632x400 screen
    mouse.x = (mx as f64 * video.dMouseXMul).floor() as i32;
    mouse.y = (my as f64 * video.dMouseYMul).floor() as i32;

    if hardware_mouse() {
        hideSprite(SPRITE_MOUSE_POINTER); // hardware mouse mode (OS)
    } else {
        // software mouse mode (FT2 mouse)
        setSpritePos(SPRITE_MOUSE_POINTER, mouse.x + mouse.xBias, mouse.y + mouse.yBias);
    }

    changeCursorIfOverTextBoxes();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_upscale() {
        let mut src = [PAL_TRANSPR; CURSOR_SIZE];
        src[0] = PAL_MOUSEPT;
        src[1] = PAL_BCKGRND;
        src[2] = 3; // another colour: colorkey
        let w = MOUSE_CURSOR_W as usize * 2;
        let mut dst = vec![0u32; w * MOUSE_CURSOR_H as usize * 2];
        upscale_cursor(&src, &mut dst, w, 2, 7, 8, 9);
        assert_eq!(&dst[..8], &[8, 8, 9, 9, 7, 7, 7, 7]);
        assert_eq!(&dst[w..w + 8], &[8, 8, 9, 9, 7, 7, 7, 7]);
        assert!(dst[2 * w..].iter().all(|&p| p == 7));
    }
}
