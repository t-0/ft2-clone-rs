//! RAW (header-less) sample loader (port of `smploaders/ft2_load_raw.c`).
//!
//! Note: Do NOT close the file handle!

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ptr::addr_of_mut;

use super::common::*;
use super::smp_common::{alloc_bytes, fread_smp};
use crate::widgets::sysreqs::okBoxThreadSafe;

pub unsafe fn loadRAW(f: *mut File, filesize: u32) -> bool {
    let s = addr_of_mut!(tmpSmp);

    if !allocateSmpData(s, filesize as i32, false) {
        msg_box("Not enough memory!");
        return false;
    }

    if fread_smp((*s).dataPtr, filesize as usize, 1, f, alloc_bytes(filesize as i32, false)) != 1 {
        okBoxThreadSafe(0, c"System message".as_ptr(), c"General I/O error during loading! Is the file in use?".as_ptr(), None);
        return false;
    }

    (*s).length = filesize as i32;
    (*s).volume = 64;
    (*s).panning = 128;

    true
}
