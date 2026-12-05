//! Push buttons (port of `ft2_pushbuttons.c`).

use std::ffi::c_char;
use std::ptr::addr_of_mut;

use super::{mouse_inside, PAL_BTNTEXT, PAL_BUTTON1, PAL_BUTTON2, PAL_BUTTONS};
use crate::ft2_bmp::bmp;
use crate::ft2_draw::{blitFast, fillRect, hLine, textOut, textWidth, vLine, FONT1_CHAR_H, PAL_BCKGRND, SCREEN_H, SCREEN_W};
use crate::ft2_mouse::{mouse, OBJECT_ID_NONE, OBJECT_PUSHBUTTON};
use crate::ft2_structs::ui;
use crate::ft2_video::video;

/// Windows has 8 Disk Op drive buttons (PB_DISKOP_DRIVE1..8) right after
/// PB_DISKOP_PARENT, so every push button after them is this much higher there.
pub const PB_DRIVE_SHIFT: u16 = if cfg!(windows) { 8 } else { 0 };
pub const NUM_PUSHBUTTONS: usize = 283 + PB_DRIVE_SHIFT as usize;
pub const PUSHBUTTON_UNPRESSED: u8 = 0;
pub const PUSHBUTTON_PRESSED: u8 = 1;
pub const BUTTON_DOWN_DELAY: i8 = 25;
const BUTTON_GFX_BMP_WIDTH: usize = 90;

// single-character captions that select built-in button graphics
pub const ARROW_UP_GFX_CHAR: u8 = 0x01;
pub const ARROW_DOWN_GFX_CHAR: u8 = 0x02;
pub const ARROW_LEFT_GFX_CHAR: u8 = 0x03;
pub const ARROW_RIGHT_GFX_CHAR: u8 = 0x04;
pub const SMALL_1_GFX_CHAR: u8 = 0x05;
pub const SMALL_6_GFX_CHAR: u8 = 0x0A;
pub const DISKOP_PARENT_GFX_CHAR: u8 = 0x0B;

/// `pushButton_t` (ft2_pushbuttons.h)
#[repr(C)]
pub struct PushButton {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub preDelay: u8,
    pub delayFrames: u8,
    pub caption: *mut c_char,
    pub caption2: *mut c_char,
    pub callbackFuncOnDown: Option<unsafe extern "C" fn()>,
    pub callbackFuncOnUp: Option<unsafe extern "C" fn()>,
    pub state: u8,
    pub bitmapFlag: bool,
    pub visible: bool,
    pub bitmapUnpressed: *const u8,
    pub bitmapPressed: *const u8,
}

pub use super::tables::pushButtons;

/// frames the button has been held in "special" repeat mode (preDelay 2)
pub(crate) static mut tmpCounter: u32 = 0;

unsafe fn pb(id: usize) -> Option<*mut PushButton> {
    (id < NUM_PUSHBUTTONS).then(|| addr_of_mut!(pushButtons[id]))
}

unsafe fn hit(b: *mut PushButton) -> bool {
    mouse_inside((*b).x, (*b).y, (*b).w as i32, (*b).h as i32)
}

/// Draws one of the built-in 8-pixel-high button graphics (arrows etc.).
unsafe fn draw_button_gfx(ch: u8, x: u16, y: u16, w: u16, h: u16, pressed: bool) {
    let textW: u16 = match ch {
        ARROW_UP_GFX_CHAR | ARROW_DOWN_GFX_CHAR => 6,
        ARROW_LEFT_GFX_CHAR | ARROW_RIGHT_GFX_CHAR => 7,
        SMALL_1_GFX_CHAR..=SMALL_6_GFX_CHAR => 5,
        DISKOP_PARENT_GFX_CHAR => 10,
        _ => 8,
    };

    let mut textX = (x as i32 + (w as i32 - textW as i32) / 2) as u16;
    let mut textY = (y as i32 + (h as i32 - 8) / 2) as u16;
    if pressed {
        textX = textX.wrapping_add(1);
        textY = textY.wrapping_add(1);
    }

    if video.frameBuffer.is_null() {
        return;
    }
    let fb = std::slice::from_raw_parts_mut(video.frameBuffer, SCREEN_W * SCREEN_H);
    let color = video.palette[PAL_BTNTEXT as usize];
    let src = bmp.buttonGfx.wrapping_add((ch as usize - 1) * 8);
    for dy in 0..8 {
        let row = src.wrapping_add(dy * BUTTON_GFX_BMP_WIDTH);
        for dx in 0..textW as usize {
            if *row.add(dx) != 0 {
                // (the C has no clipping; buttons are always on-screen)
                if let Some(p) = fb.get_mut((textY as usize + dy) * SCREEN_W + textX as usize + dx) {
                    *p = color;
                }
            }
        }
    }
}

/// Draws text centered in the button (pressed: one pixel down-right).
unsafe fn caption_out(text: *const c_char, x: u16, y: i32, w: u16, pressed: bool) {
    let textW = textWidth(text) as i32;
    let textX = (x as i32 + (w as i32 - textW) / 2) as u16;
    let textY = y as u16;
    if pressed {
        textOut(textX.wrapping_add(1), textY.wrapping_add(1), PAL_BTNTEXT, text);
    } else {
        textOut(textX, textY, PAL_BTNTEXT, text);
    }
}

#[no_mangle]
pub unsafe extern "C" fn drawPushButton(pushButtonID: u16) {
    let Some(b) = pb(pushButtonID as usize) else { return };
    if !(*b).visible {
        return;
    }

    let state = (*b).state;
    let (x, mut y, w, h) = ((*b).x, (*b).y, (*b).w, (*b).h);

    if (*b).bitmapFlag {
        let gfx = if state == PUSHBUTTON_UNPRESSED { (*b).bitmapUnpressed } else { (*b).bitmapPressed };
        blitFast(x, y, gfx, w, h);
        return;
    }

    // (u16 arithmetic as in the C; buttons are at least 4x4)
    let (x1, y1) = (x.wrapping_add(1), y.wrapping_add(1));

    // background
    fillRect(x1, y1, w.wrapping_sub(2), h.wrapping_sub(2), PAL_BUTTONS);

    // outer border
    hLine(x, y, w, PAL_BCKGRND);
    hLine(x, y.wrapping_add(h).wrapping_sub(1), w, PAL_BCKGRND);
    vLine(x, y, h, PAL_BCKGRND);
    vLine(x.wrapping_add(w).wrapping_sub(1), y, h, PAL_BCKGRND);

    // inner borders
    if state == PUSHBUTTON_UNPRESSED {
        // top left corner
        hLine(x1, y1, w.wrapping_sub(3), PAL_BUTTON1);
        vLine(x1, y.wrapping_add(2), h.wrapping_sub(4), PAL_BUTTON1);
        // bottom right corner
        hLine(x1, y.wrapping_add(h).wrapping_sub(2), w.wrapping_sub(2), PAL_BUTTON2);
        vLine(x.wrapping_add(w).wrapping_sub(2), y1, h.wrapping_sub(3), PAL_BUTTON2);
    } else {
        // top left corner
        hLine(x1, y1, w.wrapping_sub(2), PAL_BUTTON2);
        vLine(x1, y.wrapping_add(2), h.wrapping_sub(3), PAL_BUTTON2);
    }

    // caption(s)
    let caption = (*b).caption;
    if caption.is_null() || *caption == 0 {
        return;
    }
    let pressed = state == PUSHBUTTON_PRESSED;
    let first = *caption as u8;
    if first < 32 && *caption.add(1) == 0 {
        // custom button graphics
        draw_button_gfx(first, x, y, w, h, pressed);
        return;
    }

    let text_y = |y: u16| y as i32 + (h as i32 - (FONT1_CHAR_H as i32 - 2)) / 2;

    // second line (if present)
    let caption2 = (*b).caption2;
    if !caption2.is_null() && *caption2 != 0 {
        caption_out(caption2, x, text_y(y) + 6, w, pressed);
        y = y.wrapping_sub(5); // two lines: move the first (upper) line up
    }
    caption_out(caption, x, text_y(y), w, pressed);
}

#[no_mangle]
pub unsafe extern "C" fn showPushButton(pushButtonID: u16) {
    let Some(b) = pb(pushButtonID as usize) else { return };
    (*b).visible = true;
    drawPushButton(pushButtonID);
}

#[no_mangle]
pub unsafe extern "C" fn hidePushButton(pushButtonID: u16) {
    let Some(b) = pb(pushButtonID as usize) else { return };
    (*b).state = 0;
    (*b).visible = false;
}

#[no_mangle]
pub unsafe extern "C" fn handlePushButtonsWhileMouseDown() {
    let id = mouse.lastUsedObjectID;
    let Some(b) = pb(id as usize) else { return };
    if !(*b).visible {
        return;
    }

    (*b).state = if hit(b) { PUSHBUTTON_PRESSED } else { PUSHBUTTON_UNPRESSED };

    if mouse.lastX != mouse.x || mouse.lastY != mouse.y {
        mouse.lastX = mouse.x;
        mouse.lastY = mouse.y;
        drawPushButton(id as u16);
    }

    // long delay before repeat
    if (*b).preDelay != 0 && mouse.firstTimePressingButton {
        tmpCounter = 0;
        mouse.buttonCounter = mouse.buttonCounter.wrapping_add(1);
        if mouse.buttonCounter >= BUTTON_DOWN_DELAY {
            mouse.buttonCounter = 0;
            mouse.firstTimePressingButton = false;
        } else {
            return; // delaying
        }
    }

    if (*b).state == PUSHBUTTON_PRESSED {
        let buttonDelay: i8 = if mouse.rightButtonPressed {
            ((*b).delayFrames >> 1) as i8
        } else if (*b).preDelay == 2 && !mouse.firstTimePressingButton && {
            tmpCounter = tmpCounter.wrapping_add(1);
            tmpCounter >= 50
        } {
            0 // special mode: full speed after a while
        } else {
            (*b).delayFrames as i8
        };

        // main repeat delay
        mouse.buttonCounter = mouse.buttonCounter.wrapping_add(1);
        if mouse.buttonCounter >= buttonDelay {
            mouse.buttonCounter = 0;
            if let Some(f) = (*b).callbackFuncOnDown {
                f();
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn testPushButtonMouseDown() -> bool {
    // if a system request is open, only test the first eight (reserved) push buttons
    let range = if ui.sysReqShown { 0..8 } else { 8..NUM_PUSHBUTTONS };
    for i in range {
        let b = addr_of_mut!(pushButtons[i]);
        if !(*b).visible || !hit(b) {
            continue;
        }

        mouse.lastUsedObjectID = i as i16;
        mouse.lastUsedObjectType = OBJECT_PUSHBUTTON;

        if !mouse.rightButtonPressed {
            mouse.firstTimePressingButton = true;
            mouse.buttonCounter = 0;

            (*b).state = PUSHBUTTON_PRESSED;
            drawPushButton(i as u16);

            if let Some(f) = (*b).callbackFuncOnDown {
                f();
            }
        }
        return true;
    }
    false
}

#[no_mangle]
pub unsafe extern "C" fn testPushButtonMouseRelease(runCallback: bool) -> i16 {
    if mouse.lastUsedObjectType != OBJECT_PUSHBUTTON || mouse.lastUsedObjectID == OBJECT_ID_NONE {
        return -1;
    }
    let id = mouse.lastUsedObjectID;
    let Some(b) = pb(id as usize) else { return -1 };
    if !(*b).visible || !hit(b) {
        return -1;
    }

    (*b).state = PUSHBUTTON_UNPRESSED;
    drawPushButton(id as u16);

    if runCallback {
        if let Some(f) = (*b).callbackFuncOnUp {
            f();
        }
    }
    // (the C returns mouse.lastUsedObjectID, which the callback may have changed)
    mouse.lastUsedObjectID
}
