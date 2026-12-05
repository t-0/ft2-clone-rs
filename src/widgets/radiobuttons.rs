//! Radio buttons (port of `ft2_radiobuttons.c`).

use std::ptr::addr_of_mut;

use super::mouse_inside;
use crate::ft2_bmp::bmp;
use crate::ft2_draw::blitFast;
use crate::ft2_mouse::{mouse, OBJECT_ID_NONE, OBJECT_RADIOBUTTON};
use crate::ft2_structs::ui;

pub const NUM_RADIOBUTTONS: usize = 101;
pub const RADIOBUTTON_W: u16 = 11;
pub const RADIOBUTTON_H: u16 = 11;
pub const RADIOBUTTON_UNCHECKED: u8 = 0;
pub const RADIOBUTTON_CHECKED: u8 = 1;
pub const RADIOBUTTON_PRESSED: u8 = 2;

/// `radioButton_t` (ft2_radiobuttons.h)
#[repr(C)]
pub struct RadioButton {
    pub x: u16,
    pub y: u16,
    pub clickAreaWidth: u16,
    pub group: u16,
    pub callbackFunc: Option<unsafe extern "C" fn()>,
    pub state: u8,
    pub visible: bool,
}

pub use super::tables::radioButtons;

unsafe fn rb(id: usize) -> Option<*mut RadioButton> {
    (id < NUM_RADIOBUTTONS).then(|| addr_of_mut!(radioButtons[id]))
}

unsafe fn hit(r: *mut RadioButton) -> bool {
    mouse_inside((*r).x, (*r).y, (*r).clickAreaWidth as i32, RADIOBUTTON_H as i32 + 1)
}

#[no_mangle]
pub unsafe extern "C" fn drawRadioButton(radioButtonID: u16) {
    let Some(r) = rb(radioButtonID as usize) else { return };
    if !(*r).visible {
        return;
    }
    let size = RADIOBUTTON_W as usize * RADIOBUTTON_H as usize;
    let gfx = bmp.radiobuttonGfx.wrapping_add((*r).state as usize * size);
    blitFast((*r).x, (*r).y, gfx, RADIOBUTTON_W, RADIOBUTTON_H);
}

#[no_mangle]
pub unsafe extern "C" fn showRadioButton(radioButtonID: u16) {
    let Some(r) = rb(radioButtonID as usize) else { return };
    (*r).visible = true;
    drawRadioButton(radioButtonID);
}

#[no_mangle]
pub unsafe extern "C" fn hideRadioButton(radioButtonID: u16) {
    let Some(r) = rb(radioButtonID as usize) else { return };
    (*r).state = 0;
    (*r).visible = false;
}

#[no_mangle]
pub unsafe extern "C" fn checkRadioButton(radioButtonID: u16) {
    let Some(r) = rb(radioButtonID as usize) else { return };
    let testGroup = (*r).group;

    // uncheck the group's checked button (the first one found)
    for i in 0..NUM_RADIOBUTTONS {
        let o = addr_of_mut!(radioButtons[i]);
        if (*o).group == testGroup && (*o).state == RADIOBUTTON_CHECKED {
            (*o).state = RADIOBUTTON_UNCHECKED;
            drawRadioButton(i as u16);
            break;
        }
    }

    (*r).state = RADIOBUTTON_CHECKED;
    drawRadioButton(radioButtonID);
}

#[no_mangle]
pub unsafe extern "C" fn uncheckRadioButtonGroup(radioButtonGroup: u16) {
    for r in radioButtons.iter_mut() {
        if r.group == radioButtonGroup {
            r.state = RADIOBUTTON_UNCHECKED;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn showRadioButtonGroup(radioButtonGroup: u16) {
    for i in 0..NUM_RADIOBUTTONS {
        if radioButtons[i].group == radioButtonGroup {
            showRadioButton(i as u16);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn hideRadioButtonGroup(radioButtonGroup: u16) {
    for i in 0..NUM_RADIOBUTTONS {
        if radioButtons[i].group == radioButtonGroup {
            hideRadioButton(i as u16);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn handleRadioButtonsWhileMouseDown() {
    let id = mouse.lastUsedObjectID;
    let Some(r) = rb(id as usize) else { return };
    if !(*r).visible || (*r).state == RADIOBUTTON_CHECKED {
        return;
    }

    (*r).state = if hit(r) { RADIOBUTTON_PRESSED } else { RADIOBUTTON_UNCHECKED };

    if mouse.lastX != mouse.x || mouse.lastY != mouse.y {
        mouse.lastX = mouse.x;
        mouse.lastY = mouse.y;
        drawRadioButton(id as u16);
    }
}

#[no_mangle]
pub unsafe extern "C" fn testRadioButtonMouseDown() -> bool {
    if ui.sysReqShown {
        return false;
    }
    for i in 0..NUM_RADIOBUTTONS {
        let r = addr_of_mut!(radioButtons[i]);
        if !(*r).visible || (*r).state == RADIOBUTTON_CHECKED {
            continue;
        }
        if hit(r) {
            mouse.lastUsedObjectID = i as i16;
            mouse.lastUsedObjectType = OBJECT_RADIOBUTTON;
            return true;
        }
    }
    false
}

#[no_mangle]
pub unsafe extern "C" fn testRadioButtonMouseRelease() {
    if mouse.lastUsedObjectType != OBJECT_RADIOBUTTON || mouse.lastUsedObjectID == OBJECT_ID_NONE {
        return;
    }
    let id = mouse.lastUsedObjectID;
    let Some(r) = rb(id as usize) else { return };
    if !(*r).visible || (*r).state == RADIOBUTTON_CHECKED {
        return;
    }

    if hit(r) {
        (*r).state = RADIOBUTTON_UNCHECKED;
        drawRadioButton(id as u16);
        if let Some(f) = (*r).callbackFunc {
            f();
        }
    }
}
