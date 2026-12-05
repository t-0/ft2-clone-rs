//! Differential test: the widget definition tables (`tables.rs`) against the
//! original `ft2_widget_tables.c` (the "widget_tables" group, its tables
//! renamed `ref_*`). Every entry of every table must match byte for byte,
//! callbacks included (the C's are the same Rust functions), apart from the
//! captions, which are compared by their text.

#![allow(static_mut_refs, non_upper_case_globals)]

use std::ffi::{c_char, CStr};

use super::checkboxes::{CheckBox, NUM_CHECKBOXES};
use super::pushbuttons::{PushButton, NUM_PUSHBUTTONS};
use super::radiobuttons::{RadioButton, NUM_RADIOBUTTONS};
use super::scrollbars::{ScrollBar, NUM_SCROLLBARS};
use super::tables::*;
use super::textboxes::{TextBox, NUM_TEXTBOXES};

extern "C" {
    static ref_checkBoxes: [CheckBox; NUM_CHECKBOXES];
    static ref_radioButtons: [RadioButton; NUM_RADIOBUTTONS];
    static ref_pushButtons: [PushButton; NUM_PUSHBUTTONS];
    static ref_scrollBars: [ScrollBar; NUM_SCROLLBARS];
    static ref_textBoxes: [TextBox; NUM_TEXTBOXES];
}

fn bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

fn same<T>(what: &str, r: &[T], c: &[T]) {
    assert_eq!(r.len(), c.len(), "{what}: entry count");
    for (i, (a, b)) in r.iter().zip(c).enumerate() {
        assert!(bytes(a) == bytes(b), "{what} {i} differs");
    }
}

unsafe fn text(p: *const c_char) -> Option<Vec<u8>> {
    (!p.is_null()).then(|| CStr::from_ptr(p).to_bytes().to_vec())
}

#[test]
fn widget_tables_match_c() {
    unsafe {
        same("check box", &checkBoxes_table(), &ref_checkBoxes);
        same("radio button", &radioButtons_table(), &ref_radioButtons);
        same("scroll bar", &scrollBars_table(), &ref_scrollBars);
        same("text box", &textBoxes_table(), &ref_textBoxes);

        // push buttons: the captions by their text
        let (mut r, mut c) = (pushButtons_table(), std::ptr::read(&ref_pushButtons));
        for (i, (a, b)) in r.iter_mut().zip(c.iter_mut()).enumerate() {
            assert_eq!(text(a.caption), text(b.caption), "push button {i}: caption");
            assert_eq!(text(a.caption2), text(b.caption2), "push button {i}: caption 2");
            for p in [a, b] {
                p.caption = std::ptr::null_mut();
                p.caption2 = std::ptr::null_mut();
            }
        }
        same("push button", &r, &c);

        // (and they aren't all empty)
        let callbacks = r.iter().filter(|p| p.callbackFuncOnDown.is_some() || p.callbackFuncOnUp.is_some()).count();
        assert!(callbacks > 250, "{callbacks} push buttons with callbacks");
    }
}
