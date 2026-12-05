//! Scroll bars (port of `ft2_scrollbars.c`).

use std::ptr::addr_of_mut;

use super::{clamp_c, mouse_inside, PAL_BUTTON1, PAL_BUTTON2, PAL_BUTTONS, PAL_PATTEXT};
use crate::ft2_draw::{clearRect, fillRect, hLine, vLine};
use crate::ft2_mouse::{mouse, OBJECT_ID_NONE, OBJECT_SCROLLBAR};
use crate::ft2_structs::ui;

pub const NUM_SCROLLBARS: usize = 29;

pub const SCROLLBAR_UNPRESSED: u8 = 0;
pub const SCROLLBAR_PRESSED: u8 = 1;
pub const SCROLLBAR_HORIZONTAL: u8 = 0;
#[allow(dead_code)] // (checked against the C in the layout test)
pub const SCROLLBAR_VERTICAL: u8 = 1;
pub const SCROLLBAR_FIXED_THUMB_SIZE: u8 = 0;
pub const SCROLLBAR_DYNAMIC_THUMB_SIZE: u8 = 1;

const FIXED_THUMB_SIZE: i16 = 15;
/// Smallest thumb, so it stays usable (no higher than 9)
const MIN_THUMB_SIZE: i16 = 5;
/// `DISKOP_ENTRY_NUM` (ft2_diskop.h)
pub const DISKOP_ENTRY_NUM: u32 = 15;

// scroll bar IDs (ft2_scrollbars.h; the build always has HAS_MIDI)
pub const SB_POS_ED: u16 = 3;
pub const SB_SAMPLE_LIST: u16 = 4;
pub const SB_CHAN_SCROLL: u16 = 5;
pub const SB_HELP_SCROLL: u16 = 6;
pub const SB_SAMP_SCROLL: u16 = 7;
pub const SB_INST_VOL: u16 = 8;
pub const SB_INST_PAN: u16 = 9;
pub const SB_INST_FTUNE: u16 = 10;
pub const SB_INST_FADEOUT: u16 = 11;
pub const SB_INST_VIBSPEED: u16 = 12;
pub const SB_INST_VIBDEPTH: u16 = 13;
pub const SB_INST_VIBSWEEP: u16 = 14;
pub const SB_INST_EXT_MIDI_CH: u16 = 15;
pub const SB_INST_EXT_MIDI_PRG: u16 = 16;
pub const SB_INST_EXT_MIDI_BEND: u16 = 17;
pub const SB_AUDIO_OUTPUT_SCROLL: u16 = 18;
pub const SB_AUDIO_INPUT_SCROLL: u16 = 19;
pub const SB_AMP_SCROLL: u16 = 20;
pub const SB_MASTERVOL_SCROLL: u16 = 21;
pub const SB_PAL_R: u16 = 22;
pub const SB_PAL_G: u16 = 23;
pub const SB_PAL_B: u16 = 24;
pub const SB_PAL_CONTRAST: u16 = 25;
pub const SB_MIDI_SENS: u16 = 26;
pub const SB_MIDI_INPUT_SCROLL: u16 = 27;
pub const SB_DISKOP_LIST: u16 = 28;

/// `scrollBar_t` (ft2_scrollbars.h)
#[repr(C)]
pub struct ScrollBar {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub r#type: u8,
    pub thumbType: u8,
    pub callbackFunc: Option<unsafe extern "C" fn(pos: u32)>,
    pub visible: bool,
    pub state: u8,
    pub pos: u32,
    pub page: u32,
    pub end: u32,
    pub thumbX: u16,
    pub thumbY: u16,
    pub thumbW: u16,
    pub thumbH: u16,
    pub originalThumbSize: u16,
}

pub use super::tables::scrollBars;

// dragging state
pub(crate) static mut lastMouseX: i32 = 0;
pub(crate) static mut lastMouseY: i32 = 0;
pub(crate) static mut scrollBias: i32 = 0;

unsafe fn sb(id: usize) -> Option<*mut ScrollBar> {
    (id < NUM_SCROLLBARS).then(|| addr_of_mut!(scrollBars[id]))
}

unsafe fn call_back(s: *mut ScrollBar) {
    if let Some(f) = (*s).callbackFunc {
        f((*s).pos);
    }
}

#[no_mangle]
pub unsafe extern "C" fn drawScrollBar(scrollBarID: u16) {
    let Some(s) = sb(scrollBarID as usize) else { return };
    if !(*s).visible {
        return;
    }
    let s = &*s;
    let (tx, ty, tw, th) = (s.thumbX, s.thumbY, s.thumbW, s.thumbH);

    // clear the background (lazy, but sometimes even faster than filling the gaps)
    clearRect(s.x, s.y, s.w, s.h);

    if s.thumbType == SCROLLBAR_DYNAMIC_THUMB_SIZE {
        fillRect(tx, ty, tw, th, PAL_PATTEXT);
        return;
    }

    // fixed thumb size: a small button
    fillRect(tx, ty, tw, th, PAL_BUTTONS);
    if s.state == SCROLLBAR_UNPRESSED {
        // top left corner inner border
        hLine(tx, ty, tw.wrapping_sub(1), PAL_BUTTON1);
        vLine(tx, ty.wrapping_add(1), th.wrapping_sub(2), PAL_BUTTON1);
        // bottom right corner inner border
        hLine(tx, ty.wrapping_add(th).wrapping_sub(1), tw.wrapping_sub(1), PAL_BUTTON2);
        vLine(tx.wrapping_add(tw).wrapping_sub(1), ty, th, PAL_BUTTON2);
    } else {
        // top left corner inner border
        hLine(tx, ty, tw, PAL_BUTTON2);
        vLine(tx, ty.wrapping_add(1), th.wrapping_sub(1), PAL_BUTTON2);
    }
}

#[no_mangle]
pub unsafe extern "C" fn showScrollBar(scrollBarID: u16) {
    let Some(s) = sb(scrollBarID as usize) else { return };
    (*s).visible = true;
    drawScrollBar(scrollBarID);
}

#[no_mangle]
pub unsafe extern "C" fn hideScrollBar(scrollBarID: u16) {
    let Some(s) = sb(scrollBarID as usize) else { return };
    (*s).state = 0;
    (*s).visible = false;
}

/// `(int32_t)(d + 0.5)`
fn round_c(d: f64) -> i32 {
    (d + 0.5) as i32
}

/// Thumb size for a dynamic thumb along a bar of `len` pixels.
fn dynamic_thumb_size(len: u16, end: u32, page: u32) -> i16 {
    if end > 0 {
        let size = round_c((len as f64 / end as f64) * page as f64);
        clamp_c(size, 1, len as i32) as i16
    } else {
        1
    }
}

/// Thumb position (start) along the bar: `pos` scaled from `0..=divisor` to
/// `0..=length`, plus `start`.
fn thumb_start(start: u16, length: i32, divisor: f64, pos: u32) -> i16 {
    let offset = round_c((length as f64 / divisor) * pos as f64);
    (start as i32).wrapping_add(offset) as i16
}

unsafe fn setScrollBarThumbCoords(scrollBarID: u16) {
    let Some(s) = sb(scrollBarID as usize) else { return };
    let s = &mut *s;

    // uninitialized scroll bar: full thumb length/height
    if s.end == 0 {
        s.thumbX = s.x.wrapping_add(1);
        s.thumbY = s.y.wrapping_add(1);
        s.thumbW = s.w.wrapping_sub(2);
        s.thumbH = s.h.wrapping_sub(2);
        return;
    }

    let (thumbX, thumbY, thumbW, thumbH, originalThumbSize): (i16, i16, i16, i16, i16);
    if s.r#type == SCROLLBAR_HORIZONTAL {
        thumbY = s.y.wrapping_add(1) as i16;
        thumbH = s.h.wrapping_sub(2) as i16;
        let scrollEnd = (s.x as i32 + s.w as i32) as i16;

        let mut x: i16;
        let mut w: i16;
        if s.thumbType == SCROLLBAR_FIXED_THUMB_SIZE {
            originalThumbSize = FIXED_THUMB_SIZE;
            w = FIXED_THUMB_SIZE;
            x = thumb_start(s.x, s.w as i32 - FIXED_THUMB_SIZE as i32, s.end as f64, s.pos);
        } else {
            originalThumbSize = dynamic_thumb_size(s.w, s.end, s.page);
            w = originalThumbSize.max(MIN_THUMB_SIZE);
            x = if s.end > s.page {
                thumb_start(s.x, s.w as i32 - w as i32, s.end.wrapping_sub(s.page) as i32 as f64, s.pos)
            } else {
                s.x as i16
            };
        }

        // keep the thumb inside the bar
        x = clamp_c(x as i32, s.x as i32, scrollEnd as i32 - 1) as i16;
        if x as i32 + w as i32 > scrollEnd as i32 {
            w = (scrollEnd as i32 - x as i32) as i16;
        }
        thumbX = x;
        thumbW = w;
    } else {
        thumbX = s.x.wrapping_add(1) as i16;
        thumbW = s.w.wrapping_sub(2) as i16;
        let scrollEnd = (s.y as i32 + s.h as i32) as i16;

        originalThumbSize = dynamic_thumb_size(s.h, s.end, s.page);
        let mut h = originalThumbSize.max(MIN_THUMB_SIZE);
        let mut y = if s.end > s.page {
            thumb_start(s.y, s.h as i32 - h as i32, s.end.wrapping_sub(s.page) as i32 as f64, s.pos)
        } else {
            s.y as i16
        };

        // keep the thumb inside the bar
        y = clamp_c(y as i32, s.y as i32, scrollEnd as i32 - 1) as i16;
        if y as i32 + h as i32 > scrollEnd as i32 {
            h = (scrollEnd as i32 - y as i32) as i16;
        }
        thumbY = y;
        thumbH = h;
    }

    s.originalThumbSize = originalThumbSize as u16;
    s.thumbX = thumbX as u16;
    s.thumbY = thumbY as u16;
    s.thumbW = thumbW as u16;
    s.thumbH = thumbH as u16;
}

/// Last scroll position: `end`, or `end - page` for a dynamic thumb.
fn end_pos(s: &ScrollBar) -> u32 {
    if s.thumbType == SCROLLBAR_DYNAMIC_THUMB_SIZE {
        s.end.saturating_sub(s.page)
    } else {
        s.end
    }
}

#[no_mangle]
pub unsafe extern "C" fn scrollBarScrollUp(scrollBarID: u16, amount: u32) {
    let Some(s) = sb(scrollBarID as usize) else { return };
    if (*s).end < (*s).page || (*s).pos == 0 {
        return;
    }
    (*s).pos = (*s).pos.saturating_sub(amount);

    setScrollBarThumbCoords(scrollBarID);
    drawScrollBar(scrollBarID);
    call_back(s);
}

#[no_mangle]
pub unsafe extern "C" fn scrollBarScrollDown(scrollBarID: u16, amount: u32) {
    let Some(s) = sb(scrollBarID as usize) else { return };
    if (*s).end < (*s).page {
        return;
    }
    let endPos = end_pos(&*s);
    if (*s).pos == endPos {
        return; // already at the end
    }
    (*s).pos = (*s).pos.wrapping_add(amount);
    if (*s).pos > endPos {
        (*s).pos = endPos;
    }

    setScrollBarThumbCoords(scrollBarID);
    drawScrollBar(scrollBarID);
    call_back(s);
}

#[no_mangle]
pub unsafe extern "C" fn scrollBarScrollLeft(scrollBarID: u16, amount: u32) {
    scrollBarScrollUp(scrollBarID, amount);
}

#[no_mangle]
pub unsafe extern "C" fn scrollBarScrollRight(scrollBarID: u16, amount: u32) {
    scrollBarScrollDown(scrollBarID, amount);
}

#[no_mangle]
pub unsafe extern "C" fn setScrollBarPos(scrollBarID: u16, pos: u32, triggerCallBack: bool) {
    let Some(s) = sb(scrollBarID as usize) else { return };
    if (*s).page == 0 {
        (*s).pos = 0;
        return;
    }

    if (*s).end < (*s).page || (*s).pos == pos {
        setScrollBarThumbCoords(scrollBarID);
        drawScrollBar(scrollBarID);
        return;
    }

    let endPos = end_pos(&*s);
    (*s).pos = pos.min(endPos);

    setScrollBarThumbCoords(scrollBarID);
    drawScrollBar(scrollBarID);
    if triggerCallBack {
        call_back(s);
    }
}

#[no_mangle]
pub unsafe extern "C" fn getScrollBarPos(scrollBarID: u16) -> u32 {
    sb(scrollBarID as usize).map_or(0, |s| (*s).pos)
}

#[no_mangle]
pub unsafe extern "C" fn setScrollBarEnd(scrollBarID: u16, end: u32) {
    let Some(s) = sb(scrollBarID as usize) else { return };
    let end = end.max(1);
    (*s).end = end;

    let mut setPos = false;
    if (*s).pos >= end {
        (*s).pos = end - 1;
        setPos = true;
    }

    if (*s).page > 0 {
        if setPos {
            // (also sets the thumb and draws)
            setScrollBarPos(scrollBarID, (*s).pos, false);
        } else {
            setScrollBarThumbCoords(scrollBarID);
            drawScrollBar(scrollBarID);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn setScrollBarPageLength(scrollBarID: u16, pageLength: u32) {
    let Some(s) = sb(scrollBarID as usize) else { return };
    (*s).page = pageLength.max(1);
    if (*s).end > 0 {
        setScrollBarPos(scrollBarID, (*s).pos, false);
        setScrollBarThumbCoords(scrollBarID);
        drawScrollBar(scrollBarID);
    }
}

/// Scroll position for a mouse coordinate `m` along the bar (dragging the
/// thumb with `scrollBias`, or clicking beside it).
unsafe fn pos_from_mouse(s: *mut ScrollBar, m: i32) -> u32 {
    let s = &*s;
    let (start, len, thumb_len) = if s.r#type == SCROLLBAR_HORIZONTAL {
        (s.x, s.w, s.thumbW)
    } else {
        (s.y, s.h, s.thumbH)
    };

    let scrollPos = clamp_c(m - scrollBias - start as i32, 0, len as i32);
    let mut length = if s.r#type == SCROLLBAR_HORIZONTAL && s.thumbType == SCROLLBAR_FIXED_THUMB_SIZE {
        len as i32 - thumb_len as i32
    } else {
        len as i32 + (s.originalThumbSize as i32 - thumb_len as i32)
    };
    if length < 1 {
        length = 1;
    }
    round_c((scrollPos as f64 * s.end as f64) / length as f64) as u32
}

#[no_mangle]
pub unsafe extern "C" fn testScrollBarMouseDown() -> bool {
    // if a system request is open, only test the first three (reserved) scroll bars
    let range = if ui.sysReqShown { 0..3 } else { 3..NUM_SCROLLBARS };
    for i in range {
        let s = addr_of_mut!(scrollBars[i]);
        if !(*s).visible || !mouse_inside((*s).x, (*s).y, (*s).w as i32, (*s).h as i32) {
            continue;
        }

        mouse.lastUsedObjectID = i as i16;
        mouse.lastUsedObjectType = OBJECT_SCROLLBAR;

        // kludge for when a system request is about to open
        (*s).state = SCROLLBAR_PRESSED;
        if (*s).thumbType == SCROLLBAR_FIXED_THUMB_SIZE {
            // C bug, kept: draws scroll bar #OBJECT_SCROLLBAR (4) instead of this one
            drawScrollBar(mouse.lastUsedObjectType as u16);
        }

        let horizontal = (*s).r#type == SCROLLBAR_HORIZONTAL;
        let (m, thumb_start, thumb_len) = if horizontal {
            lastMouseX = mouse.x;
            (mouse.x, (*s).thumbX as i32, (*s).thumbW as i32)
        } else {
            lastMouseY = mouse.y;
            (mouse.y, (*s).thumbY as i32, (*s).thumbH as i32)
        };

        if m >= thumb_start && m < thumb_start + thumb_len {
            scrollBias = m - thumb_start; // clicked on the thumb
        } else {
            // clicked beside the thumb: center it on the mouse
            scrollBias = thumb_len >> 1;
            let pos = pos_from_mouse(s, m);
            setScrollBarPos(mouse.lastUsedObjectID as u16, pos, true);
        }

        // the scroll bar's callback in setScrollBarPos() can set the object ID to none
        if mouse.lastUsedObjectID == OBJECT_ID_NONE {
            return true;
        }

        (*s).state = SCROLLBAR_PRESSED;
        if (*s).thumbType == SCROLLBAR_FIXED_THUMB_SIZE {
            drawScrollBar(mouse.lastUsedObjectID as u16);
        }
        return true;
    }
    false
}

#[no_mangle]
pub unsafe extern "C" fn testScrollBarMouseRelease() {
    if mouse.lastUsedObjectType != OBJECT_SCROLLBAR || mouse.lastUsedObjectID == OBJECT_ID_NONE {
        return;
    }
    let id = mouse.lastUsedObjectID;
    let Some(s) = sb(id as usize) else { return };
    if (*s).visible {
        (*s).state = SCROLLBAR_UNPRESSED;
        drawScrollBar(id as u16);
    }
}

#[no_mangle]
pub unsafe extern "C" fn handleScrollBarsWhileMouseDown() {
    let id = mouse.lastUsedObjectID;
    let Some(s) = sb(id as usize) else { return };
    if !(*s).visible {
        return;
    }

    let m = if (*s).r#type == SCROLLBAR_HORIZONTAL {
        if mouse.x == lastMouseX {
            return;
        }
        lastMouseX = mouse.x;
        mouse.x
    } else {
        if mouse.y == lastMouseY {
            return;
        }
        lastMouseY = mouse.y;
        mouse.y
    };

    let pos = pos_from_mouse(s, m);
    setScrollBarPos(id as u16, pos, true);

    // (the callback in setScrollBarPos() can change this)
    if mouse.lastUsedObjectID != OBJECT_ID_NONE {
        drawScrollBar(mouse.lastUsedObjectID as u16);
    }
}

#[no_mangle]
pub unsafe extern "C" fn initializeScrollBars() {
    let init: &[(u16, u32, u32)] = &[
        // (scroll bar, page length, end)
        (SB_CHAN_SCROLL, 8, 8),     // pattern editor
        (SB_POS_ED, 5, 5),          // position editor
        (SB_SAMPLE_LIST, 5, 16),    // instrument switcher
        (SB_HELP_SCROLL, 15, 1),    // help screen
        (SB_AMP_SCROLL, 1, 31),     // config screen
        (SB_MASTERVOL_SCROLL, 1, 256),
        (SB_PAL_R, 1, 63),
        (SB_PAL_G, 1, 63),
        (SB_PAL_B, 1, 63),
        (SB_PAL_CONTRAST, 1, 100),
        (SB_MIDI_SENS, 1, 200),
        (SB_AUDIO_OUTPUT_SCROLL, 6, 1),
        (SB_AUDIO_INPUT_SCROLL, 4, 1),
        (SB_MIDI_INPUT_SCROLL, 15, 1),
        (SB_DISKOP_LIST, DISKOP_ENTRY_NUM, 1), // disk op.
        (SB_INST_VOL, 1, 64),                  // instrument editor
        (SB_INST_PAN, 1, 255),
        (SB_INST_FTUNE, 1, 255),
        (SB_INST_FADEOUT, 1, 0xFFF),
        (SB_INST_VIBSPEED, 1, 0x3F),
        (SB_INST_VIBDEPTH, 1, 0xF),
        (SB_INST_VIBSWEEP, 1, 0xFF),
        (SB_INST_EXT_MIDI_CH, 1, 15), // instrument editor extension
        (SB_INST_EXT_MIDI_PRG, 1, 127),
        (SB_INST_EXT_MIDI_BEND, 1, 36),
    ];
    for &(id, page, end) in init {
        setScrollBarPageLength(id, page);
        setScrollBarEnd(id, end);
    }
}
