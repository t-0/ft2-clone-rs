//! Check boxes (port of `ft2_checkboxes.c`).

use std::ptr::addr_of_mut;

use super::mouse_inside;
use crate::ft2_bmp::bmp;
use crate::ft2_draw::blitFast;
use crate::ft2_mouse::{mouse, OBJECT_CHECKBOX, OBJECT_ID_NONE};
use crate::ft2_structs::ui;

pub const NUM_CHECKBOXES: usize = 70;
pub const CB_CONF_ACCIDENTAL: u16 = 40;
pub const CHECKBOX_W: u16 = 13;
pub const CHECKBOX_H: u16 = 12;
pub const CHECKBOX_UNPRESSED: u8 = 0;
pub const CHECKBOX_PRESSED: u8 = 1;

/// `checkBox_t` (ft2_checkboxes.h)
#[repr(C)]
pub struct CheckBox {
    pub x: u16,
    pub y: u16,
    pub clickAreaWidth: u16,
    pub clickAreaHeight: u16,
    pub callbackFunc: Option<unsafe extern "C" fn()>,
    pub state: u8,
    pub checked: bool,
    pub visible: bool,
}

pub use super::tables::checkBoxes;

/// The check box, or None for an invalid ID (the C asserts).
unsafe fn cb(id: usize) -> Option<*mut CheckBox> {
    (id < NUM_CHECKBOXES).then(|| addr_of_mut!(checkBoxes[id]))
}

unsafe fn hit(c: *mut CheckBox) -> bool {
    mouse_inside((*c).x, (*c).y, (*c).clickAreaWidth as i32, (*c).clickAreaHeight as i32)
}

#[no_mangle]
pub unsafe extern "C" fn drawCheckBox(checkBoxID: u16) {
    let Some(c) = cb(checkBoxID as usize) else { return };
    if !(*c).visible {
        return;
    }

    const SIZE: usize = CHECKBOX_W as usize * CHECKBOX_H as usize;
    // the special "Accidental" check button in Config Layout has its own graphics
    let mut frame = if checkBoxID == CB_CONF_ACCIDENTAL { 4 } else { 0 };
    if (*c).checked {
        frame += 2;
    }
    if (*c).state == CHECKBOX_PRESSED {
        frame += 1;
    }
    blitFast((*c).x, (*c).y, bmp.checkboxGfx.wrapping_add(frame * SIZE), CHECKBOX_W, CHECKBOX_H);
}

#[no_mangle]
pub unsafe extern "C" fn showCheckBox(checkBoxID: u16) {
    let Some(c) = cb(checkBoxID as usize) else { return };
    (*c).visible = true;
    drawCheckBox(checkBoxID);
}

#[no_mangle]
pub unsafe extern "C" fn hideCheckBox(checkBoxID: u16) {
    let Some(c) = cb(checkBoxID as usize) else { return };
    (*c).state = 0;
    (*c).visible = false;
}

#[no_mangle]
pub unsafe extern "C" fn handleCheckBoxesWhileMouseDown() {
    let id = mouse.lastUsedObjectID;
    let Some(c) = cb(id as usize) else { return };
    if !(*c).visible {
        return;
    }

    (*c).state = if hit(c) { CHECKBOX_PRESSED } else { CHECKBOX_UNPRESSED };

    if mouse.lastX != mouse.x || mouse.lastY != mouse.y {
        mouse.lastX = mouse.x;
        mouse.lastY = mouse.y;
        drawCheckBox(id as u16);
    }
}

#[no_mangle]
pub unsafe extern "C" fn testCheckBoxMouseDown() -> bool {
    // if a system request is open, only test the first (reserved) check box
    let range = if ui.sysReqShown { 0..1 } else { 1..NUM_CHECKBOXES };
    for i in range {
        let c = addr_of_mut!(checkBoxes[i]);
        if (*c).visible && hit(c) {
            mouse.lastUsedObjectID = i as i16;
            mouse.lastUsedObjectType = OBJECT_CHECKBOX;
            (*c).state = CHECKBOX_PRESSED;
            drawCheckBox(i as u16);
            return true;
        }
    }
    false
}

#[no_mangle]
pub unsafe extern "C" fn testCheckBoxMouseRelease() {
    if mouse.lastUsedObjectType != OBJECT_CHECKBOX || mouse.lastUsedObjectID == OBJECT_ID_NONE {
        return;
    }
    let id = mouse.lastUsedObjectID;
    let Some(c) = cb(id as usize) else { return };
    if !(*c).visible {
        return;
    }

    if hit(c) {
        (*c).checked = !(*c).checked;
        (*c).state = CHECKBOX_UNPRESSED;
        drawCheckBox(id as u16);

        if let Some(f) = (*c).callbackFunc {
            f();
        }
    }
}
