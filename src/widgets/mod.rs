//! GUI widgets: check boxes, radio buttons, push buttons and scroll bars
//! (ports of `ft2_checkboxes.c`, `ft2_radiobuttons.c`, `ft2_pushbuttons.c`,
//! `ft2_scrollbars.c`), text boxes (`ft2_textboxes.c`) and system requests
//! (`ft2_sysreqs.c`), and the screen composition left in `ft2_gui.c` (`gui.rs`).
//!
//! The widget definition tables (`checkBoxes[]` etc.) are in `tables.rs`
//! (port of `ft2_widget_tables.c`).

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs, clippy::missing_safety_doc)]

pub mod checkboxes;
pub mod gui;
pub mod pushbuttons;
pub mod radiobuttons;
pub mod scrollbars;
pub mod sysreqs;
pub mod tables;
pub mod textboxes;

#[cfg(all(test, ft2_ref_widgets))]
mod ref_tests;
#[cfg(all(test, ft2_ref_widget_tables))]
mod tables_ref_tests;
#[cfg(all(test, ft2_ref_textboxes))]
mod textbox_ref_tests;
#[cfg(all(test, ft2_ref_sysreqs))]
mod sysreq_ref_tests;
#[cfg(all(test, ft2_ref_draw))]
mod gui_ref_tests;

use crate::ft2_mouse::mouse;

// palette entries (ft2_palette.h)
pub const PAL_PATTEXT: u8 = 1;
pub const PAL_BUTTONS: u8 = 6;
pub const PAL_BTNTEXT: u8 = 7;
pub const PAL_BUTTON2: u8 = 10;
pub const PAL_BUTTON1: u8 = 11;

/// `CLAMP()` from ft2_header.h (tests `high` first)
#[inline]
pub(crate) fn clamp_c(x: i32, low: i32, high: i32) -> i32 {
    if x > high {
        high
    } else if x < low {
        low
    } else {
        x
    }
}

/// Is the mouse inside `x..x+w`, `y..y+h`?
#[inline]
pub(crate) unsafe fn mouse_inside(x: u16, y: u16, w: i32, h: i32) -> bool {
    let (mx, my, x, y) = (mouse.x, mouse.y, x as i32, y as i32);
    mx >= x && mx < x + w && my >= y && my < y + h
}
