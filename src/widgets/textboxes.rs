//! Text boxes (port of `ft2_textboxes.c`): drawing, the cursor, marking with
//! mouse and keyboard, editing keys, typing, and the clipboard.
//!
//! The table of text boxes (`textBoxes[]`) is in `tables.rs` (its Disk Op
//! entry is `PATH_MAX` long, per platform). The text a box edits lives elsewhere (song,
//! instrument and sample names, config paths, Disk Op file name) and is
//! reached through `textPtr`, `maxChars + 1` bytes long.

use std::ffi::{c_char, c_void};
use std::ptr::{addr_of_mut, null_mut};

use crate::ft2_bmp::{bmp, PAL_TRANSPR};
use crate::ft2_draw::{blitClipX, charWidth, fillRect, FONT1_CHAR_H, FONT1_CHAR_W, FONT1_WIDTH, PAL_FORGRND, SCREEN_W};
use crate::ft2_keyboard::*;
use crate::ft2_mouse::{mouse, OBJECT_TEXTBOX};
use crate::ft2_replayer::{instr, setSongModifiedFlag, song};
use crate::ft2_structs::{editor, ui};
use crate::ft2_unicode::{cp850ToUtf8, utf8ToCp850};
use crate::ft2_video::{hideSprite, toggleFullscreen, updateWindowTitle, video, PAL_TEXTMRK, SPRITE_TEXT_CURSOR};

/// `NUM_TEXTBOXES` (ft2_textboxes.h)
pub const NUM_TEXTBOXES: usize = 21;

// text box IDs (ft2_textboxes.h)
pub const TB_INST1: i16 = 1;
pub const TB_INST8: i16 = 8;
pub const TB_SAMP1: i16 = 9;
pub const TB_SAMP5: i16 = 13;
pub const TB_SONG_NAME: i16 = 14;
pub const TB_DISKOP_FILENAME: i16 = 15;
pub const TB_CONF_DEF_MODS_DIR: i16 = 16;
pub const TB_CONF_DEF_INSTRS_DIR: i16 = 17;
pub const TB_CONF_DEF_SAMPS_DIR: i16 = 18;
pub const TB_CONF_DEF_PATTS_DIR: i16 = 19;
pub const TB_CONF_DEF_TRACKS_DIR: i16 = 20;

pub const TEXT_SCROLL_VALUE: i32 = 30;
pub const TEXTBOX_NO_UPDATE: bool = false;
pub const TEXTBOX_UPDATE: bool = true;
/// `DISKOP_ITEM_MODULE` (ft2_diskop.h)
pub const DISKOP_ITEM_MODULE: u8 = 0;

/// `textBox_t` (ft2_textboxes.h)
#[repr(C)]
pub struct TextBox {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u8,
    pub tx: u8,
    pub ty: u8,
    pub maxChars: u16,
    pub rightMouseButton: bool,
    pub changeMouseCursor: bool,
    pub textPtr: *mut c_char,
    pub visible: bool,
    pub renderBuf: *mut u8,
    pub cursorPos: i16,
    pub renderW: u16,
    pub renderBufW: u16,
    pub renderBufH: u16,
    pub bufOffset: i32,
}

pub use super::tables::textBoxes;

extern "C" {

    fn SDL_SetClipboardText(text: *const c_char) -> i32;
    fn SDL_HasClipboardText() -> bool;
    fn SDL_GetClipboardText() -> *mut c_char;
    fn SDL_free(p: *mut c_void);
    fn SDL_StartTextInput();
    fn SDL_StopTextInput();
    fn free(p: *mut c_void);


    // not ported yet
    fn getDiskOpItem() -> u8;
    fn updateCurrSongFilename();
}

// text marking: character positions (equal: nothing marked)
pub(crate) static mut markX1: i16 = 0;
pub(crate) static mut markX2: i16 = 0;
// mouse dragging
pub(crate) static mut oldCursorPos: u16 = 0;
pub(crate) static mut oldMouseX: i32 = 0;

/// The text box, or None for an invalid ID (the C asserts).
unsafe fn tb(id: i32) -> Option<*mut TextBox> {
    (0..NUM_TEXTBOXES as i32).contains(&id).then(|| addr_of_mut!(textBoxes[id as usize]))
}

/// Character `i` of the box's text.
#[inline]
unsafe fn ch(t: *const TextBox, i: i32) -> c_char {
    *(*t).textPtr.offset(i as isize)
}

#[inline]
unsafe fn set_ch(t: *mut TextBox, i: i32, c: c_char) {
    *(*t).textPtr.offset(i as isize) = c;
}

unsafe fn cw(c: c_char) -> i32 {
    charWidth(c) as i32
}

/// Pixel width of the first `n` characters, stopping at the end of the text.
unsafe fn text_width_to(t: *const TextBox, n: i32) -> i32 {
    let mut w = 0;
    for i in 0..n {
        let c = ch(t, i);
        if c == 0 {
            break;
        }
        w += cw(c);
    }
    w
}

/// Ctrl (or Cmd on macOS) held
unsafe fn ctrl_down() -> bool {
    if cfg!(target_os = "macos") {
        keyb.leftCtrlPressed || keyb.leftCommandPressed
    } else {
        keyb.leftCtrlPressed
    }
}

/// Typing into a song, instrument or sample name modifies the song.
unsafe fn setSongModifiedFlagIfNeeded() {
    let b = mouse.lastEditBox;
    if b == TB_SONG_NAME || (TB_INST1..=TB_INST8).contains(&b) || (TB_SAMP1..=TB_SAMP5).contains(&b) {
        setSongModifiedFlag();
    }
}

#[no_mangle]
pub unsafe extern "C" fn textIsMarked() -> bool {
    markX1 != markX2
}

unsafe fn removeTextMarking() {
    markX1 = 0;
    markX2 = 0;
}

fn getTextMarkStart() -> i16 {
    unsafe { markX1.min(markX2) }
}

fn getTextMarkEnd() -> i16 {
    unsafe { markX1.max(markX2) }
}

/// Length of the text from `offset`, at most `maxChars`.
unsafe fn getTextLength(t: *const TextBox, offset: u16) -> i16 {
    if (*t).textPtr.is_null() || offset >= (*t).maxChars {
        return 0;
    }
    let mut i = offset;
    while i < (*t).maxChars && ch(t, i as i32) != 0 {
        i += 1;
    }
    (i - offset) as i16
}

unsafe fn deleteMarkedText(t: *mut TextBox) {
    if !textIsMarked() {
        return;
    }
    let (start, end) = (getTextMarkStart() as i32, getTextMarkEnd() as i32);

    // pixel width of the text to delete
    let deleteTextWidth: i32 = (start..end).map(|i| cw(ch(t, i))).sum();

    // move the part after the marking to its start (with the NUL)
    let tp = (*t).textPtr;
    let length = libc_strlen(tp.offset(end as isize)) as i32;
    if length > 0 {
        std::ptr::copy(tp.offset(end as isize), tp.offset(start as isize), length as usize);
    }
    set_ch(t, start + length, 0);

    // scroll the buffer offset left if scrolled
    if (*t).bufOffset >= deleteTextWidth {
        (*t).bufOffset -= deleteTextWidth;
    } else {
        (*t).bufOffset = 0;
    }

    (*t).cursorPos = start as i16;
    setSongModifiedFlagIfNeeded();
}

unsafe fn libc_strlen(mut p: *const c_char) -> usize {
    let mut n = 0;
    while *p != 0 {
        p = p.add(1);
        n += 1;
    }
    n
}

unsafe fn setCursorToMarkStart(t: *mut TextBox) {
    if !textIsMarked() {
        return;
    }
    let start = getTextMarkStart();
    (*t).cursorPos = start;

    let startXPos = text_width_to(t, start as i32);
    if startXPos < (*t).bufOffset {
        (*t).bufOffset = startXPos;
    }
}

unsafe fn setCursorToMarkEnd(t: *mut TextBox) {
    if !textIsMarked() {
        return;
    }
    let end = getTextMarkEnd();
    (*t).cursorPos = end;

    let endXPos = text_width_to(t, end as i32);
    if endXPos > (*t).bufOffset + (*t).renderW as i32 {
        (*t).bufOffset = endXPos - (*t).renderW as i32;
    }
}

unsafe fn copyMarkedText(t: *mut TextBox) {
    if !textIsMarked() {
        return;
    }
    let (start, end) = (getTextMarkStart() as i32, getTextMarkEnd() as i32);
    if end - start < 1 {
        return;
    }

    // Terminate at the mark's end so only the marked part is copied. There's
    // always room for a NUL after the text, so this is safe.
    let oldChar = ch(t, end);
    set_ch(t, end, 0);

    let utf8Text = cp850ToUtf8((*t).textPtr.offset(start as isize));
    if !utf8Text.is_null() {
        SDL_SetClipboardText(utf8Text);
        free(utf8Text as *mut c_void);
    }

    set_ch(t, end, oldChar);
}

unsafe fn cutMarkedText(t: *mut TextBox) {
    if !textIsMarked() {
        return;
    }
    copyMarkedText(t);
    deleteMarkedText(t);
    removeTextMarking();
    drawTextBox(mouse.lastEditBox as u16);
}

unsafe fn pasteText(t: *mut TextBox) {
    if !SDL_HasClipboardText() {
        return;
    }

    // replace marked text
    if textIsMarked() {
        deleteMarkedText(t);
        removeTextMarking();
    }

    if (*t).cursorPos as i32 >= (*t).maxChars as i32 {
        return;
    }

    let roomLeft = (*t).maxChars as i32 - getTextLength(t, 0) as i32;
    if roomLeft <= 0 {
        return; // no more room
    }

    let copiedTextUtf8 = SDL_GetClipboardText();
    let copiedText = utf8ToCp850(copiedTextUtf8, true);
    SDL_free(copiedTextUtf8 as *mut c_void); // (the C leaked this)
    if copiedText.is_null() {
        return;
    }
    let copiedTextLength = (libc_strlen(copiedText) as i32).min(roomLeft);

    // the text after the cursor
    let endOffset = (*t).cursorPos as u16;
    let endPartLength = getTextLength(t, endOffset) as usize;
    let tp = (*t).textPtr;
    let endPart: Vec<c_char> = std::slice::from_raw_parts(tp.add(endOffset as usize), endPartLength).to_vec();

    // insert the pasted text, then the end part again
    let at = tp.add(endOffset as usize);
    std::ptr::copy_nonoverlapping(copiedText, at, copiedTextLength as usize);
    free(copiedText as *mut c_void);
    let at = at.add(copiedTextLength as usize);
    std::ptr::copy_nonoverlapping(endPart.as_ptr(), at, endPartLength);
    *at.add(endPartLength) = 0;

    for _ in 0..copiedTextLength {
        moveTextCursorRight(mouse.lastEditBox, TEXTBOX_NO_UPDATE);
    }
    drawTextBox(mouse.lastEditBox as u16);
    setSongModifiedFlagIfNeeded();
}

#[no_mangle]
pub unsafe extern "C" fn exitTextEditing() {
    if !editor.editTextFlag {
        return;
    }

    if let Some(t) = tb(mouse.lastEditBox as i32) {
        (*t).bufOffset = 0;
        removeTextMarking();
        drawTextBox(mouse.lastEditBox as u16);
    }

    if mouse.lastEditBox == TB_DISKOP_FILENAME && getDiskOpItem() == DISKOP_ITEM_MODULE {
        updateCurrSongFilename(); // for the window title
        updateWindowTitle(true);
    }

    keyb.ignoreCurrKeyUp = true; // prevent a note being played (on the enter key)
    editor.editTextFlag = false;

    hideSprite(SPRITE_TEXT_CURSOR);
    SDL_StopTextInput();
}

/// Cursor x relative to the text start (one pixel before the character).
unsafe fn cursorPosToX(t: *const TextBox) -> i16 {
    let mut x: i32 = -1;
    for i in 0..(*t).cursorPos as i32 {
        x += cw(ch(t, i));
    }
    x -= (*t).bufOffset;
    x as i16
}

#[no_mangle]
pub unsafe extern "C" fn getTextCursorX(t: *mut TextBox) -> i16 {
    ((*t).x as i32 + (*t).tx as i32 + cursorPosToX(t) as i32) as i16
}

#[no_mangle]
pub unsafe extern "C" fn getTextCursorY(t: *mut TextBox) -> i16 {
    ((*t).y as i32 + (*t).ty as i32) as i16
}

unsafe fn scrollTextBufferLeft(t: *mut TextBox) {
    (*t).bufOffset = ((*t).bufOffset - TEXT_SCROLL_VALUE).max(0);
}

unsafe fn scrollTextBufferRight(t: *mut TextBox, numCharsInText: u16) {
    // end of the text, minus the box width
    let mut textEnd: i32 = (0..numCharsInText as i32).map(|j| cw(ch(t, j))).sum();
    textEnd = (textEnd - (*t).renderW as i32).max(0);

    (*t).bufOffset += TEXT_SCROLL_VALUE;
    if (*t).bufOffset > textEnd {
        (*t).bufOffset = textEnd;
    }
}

/// Index of the character under the mouse (`Ok`), or `Err(x after the last
/// character)` if none; `cw` gets the width of the last character tested.
unsafe fn char_at_mouse(t: *const TextBox, numChars: i16, cw_last: &mut i32) -> Result<i16, i32> {
    let mx = (*t).bufOffset + mouse.x;
    let mut tx = ((*t).x as i32 + (*t).tx as i32) - 1;
    for i in 0..numChars {
        let w = cw(ch(t, i as i32));
        *cw_last = w;
        if mx >= tx && mx < tx + w {
            return Ok(i);
        }
        tx += w;
    }
    Err(tx)
}

unsafe fn moveTextCursorToMouseX(textBoxID: u16) {
    let t = addr_of_mut!(textBoxes[textBoxID as usize]);
    if (mouse.x == (*t).x as i32 && (*t).bufOffset == 0) || (*t).textPtr.is_null() || ch(t, 0) == 0 {
        (*t).cursorPos = 0;
        return;
    }

    let numChars = getTextLength(t, 0);

    // put the cursor on the clicked character (after the text if clicked past its end)
    let mut cw_last = -1;
    match char_at_mouse(t, numChars, &mut cw_last) {
        Ok(i) => (*t).cursorPos = i,
        Err(tx) => {
            if (*t).bufOffset + mouse.x >= tx {
                (*t).cursorPos = numChars;
            }
        }
    }

    if cw_last != -1 {
        let cursorPos = cursorPosToX(t) as i32;
        if cursorPos + cw_last > (*t).renderW as i32 {
            scrollTextBufferRight(t, numChars as u16);
        } else if cursorPos < -1 {
            scrollTextBufferLeft(t);
        }
    }

    editor.textCursorBlinkCounter = 0;
}

/// Renders text into a text box's 8-bit render buffer.
unsafe fn textOutBuf(dstBuffer: *mut u8, dstWidth: u32, paletteIndex: u8, mut text: *const c_char, maxTextLen: u32) {
    if *text == 0 {
        return;
    }

    let mut currX: u16 = 0;
    for _ in 0..maxTextLen {
        let chr = (*text as u8 & 0x7F) as c_char;
        text = text.add(1);
        if chr == 0 {
            break;
        }

        if chr != b' ' as c_char {
            let mut src = bmp.font1.add(chr as usize * FONT1_CHAR_W);
            let mut dst = dstBuffer.add(currX as usize);
            for _ in 0..FONT1_CHAR_H {
                for x in 0..FONT1_CHAR_W {
                    if *src.add(x) != 0 {
                        *dst.add(x) = paletteIndex;
                    }
                }
                src = src.add(FONT1_WIDTH);
                dst = dst.add(dstWidth as usize);
            }
        }
        currX = currX.wrapping_add(charWidth(chr) as u16);
    }
}

/// A lot of filling here, but text boxes are small, so no problem.
#[no_mangle]
pub unsafe extern "C" fn drawTextBox(textBoxID: u16) {
    let Some(t) = tb(textBoxID as i32) else { return };
    if !(*t).visible || (*t).renderBuf.is_null() {
        return;
    }

    let (bufW, bufH) = ((*t).renderBufW as usize, (*t).renderBufH as usize);
    std::ptr::write_bytes((*t).renderBuf, PAL_TRANSPR, bufW * bufH);

    if (*t).textPtr.is_null() {
        return;
    }

    // text marking background (in the text box last interacted with)
    if mouse.lastEditBox as i32 == textBoxID as i32 && textIsMarked() {
        hideSprite(SPRITE_TEXT_CURSOR);

        let (start, end) = (getTextMarkStart() as i32, getTextMarkEnd() as i32);

        // pixel start and end of the marking
        let (mut x1, mut x2) = (0i32, 0i32);
        for i in 0..end {
            let c = ch(t, i);
            if c == 0 {
                break;
            }
            let w = charWidth(c) as i8 as i32;
            if i < start {
                x1 += w;
            }
            x2 += w;
        }

        if x1 != x2 {
            let length = (x2 - x1) as usize;
            for y in 0..bufH {
                std::ptr::write_bytes((*t).renderBuf.add(y * bufW + x1 as usize), PAL_TEXTMRK, length);
            }
        }
    }

    textOutBuf((*t).renderBuf, bufW as u32, PAL_FORGRND, (*t).textPtr, (*t).maxChars as u32);

    // background (the palette index is stored in the top byte of each pixel)
    if video.frameBuffer.is_null() {
        return;
    }
    let (x, y) = ((*t).x as usize, (*t).y as usize);
    let pal = (*video.frameBuffer.add(y * SCREEN_W + x) >> 24) as u8;
    let (dx, dy) = ((x + (*t).tx as usize) as u16, (y + (*t).ty as usize) as u16);
    fillRect(dx, dy, (*t).renderW, 10, pal); // 10 = tallest glyph

    // the visible part of the render buffer
    let src = (*t).renderBuf.wrapping_offset((*t).bufOffset as isize);
    blitClipX(dx, dy, src, (*t).renderBufW, (*t).renderBufH, (*t).renderW);
}

#[no_mangle]
pub unsafe extern "C" fn showTextBox(textBoxID: u16) {
    if let Some(t) = tb(textBoxID as i32) {
        (*t).visible = true;
    }
}

#[no_mangle]
pub unsafe extern "C" fn hideTextBox(textBoxID: u16) {
    if let Some(t) = tb(textBoxID as i32) {
        hideSprite(SPRITE_TEXT_CURSOR);
        (*t).visible = false;
    }
}

unsafe fn setMarkX2ToMouseX(t: *mut TextBox) {
    if (*t).textPtr.is_null() || ch(t, 0) == 0 {
        removeTextMarking();
        return;
    }

    let textX = (*t).x as i32 + (*t).tx as i32;
    if markX2 < markX1 && mouse.x < textX {
        markX2 = 0;
        return;
    }

    let numChars = getTextLength(t, 0);

    // mark up to the character under the mouse (or to the end if past it)
    let mut cw_last = -1;
    match char_at_mouse(t, numChars, &mut cw_last) {
        Ok(i) => markX2 = i,
        Err(tx) => {
            if (*t).bufOffset + mouse.x >= tx {
                markX2 = numChars;
            }
        }
    }

    // dragging at the edges scrolls
    if mouse.x >= (*t).x as i32 + (*t).w as i32 - 3 {
        scrollTextBufferRight(t, numChars as u16);
        markX2 = markX2.wrapping_add(1);
        if markX2 > numChars {
            markX2 = numChars;
        }
    } else if mouse.x <= textX + 3 && (*t).bufOffset > 0 {
        scrollTextBufferLeft(t);
        markX2 = markX2.wrapping_sub(1);
        if markX2 < 0 {
            markX2 = 0;
        }
    }

    (*t).cursorPos = markX2;
    editor.textCursorBlinkCounter = 0;
}

#[no_mangle]
pub unsafe extern "C" fn handleTextBoxWhileMouseDown() {
    let id = mouse.lastUsedObjectID;
    let Some(t) = tb(id as i32) else { return };
    if !(*t).visible {
        return;
    }

    if mouse.x != oldMouseX {
        oldMouseX = mouse.x;
        markX1 = oldCursorPos as i16;
        setMarkX2ToMouseX(t);
        drawTextBox(id as u16);
    }
}

#[no_mangle]
pub unsafe extern "C" fn testTextBoxMouseDown() -> bool {
    oldMouseX = mouse.x;
    oldCursorPos = 0;

    // if a system request is open, only test the first (reserved) text box
    let range = if ui.sysReqShown { 0..1 } else { 1..NUM_TEXTBOXES };
    let (mx, my) = (mouse.x, mouse.y);
    for i in range {
        let t = addr_of_mut!(textBoxes[i]);
        if !(*t).visible || (*t).textPtr.is_null() {
            continue;
        }

        let (x, y) = ((*t).x as i32, (*t).y as i32);
        if my >= y && my < y + (*t).h as i32 && mx >= x && mx < x + (*t).w as i32 {
            if !mouse.rightButtonPressed && (*t).rightMouseButton {
                break; // this box is edited with the right button
            }

            // clicked another text box while editing: end that properly
            if editor.editTextFlag && i as i16 != mouse.lastEditBox {
                exitTextEditing();
            }

            mouse.lastEditBox = i as i16;
            moveTextCursorToMouseX(i as u16);

            oldCursorPos = (*t).cursorPos as u16;
            removeTextMarking();
            drawTextBox(i as u16);

            editor.textCursorBlinkCounter = 0;
            mouse.lastUsedObjectType = OBJECT_TEXTBOX;
            mouse.lastUsedObjectID = i as i16;
            editor.editTextFlag = true;

            SDL_StartTextInput();
            return true;
        }
    }

    // clicked outside the text box being edited: stop editing
    if editor.editTextFlag {
        exitTextEditing();
        keyb.ignoreCurrKeyUp = false; // exited with the mouse: no key-up kludge
    }
    false
}

#[no_mangle]
pub unsafe extern "C" fn updateTextBoxPointers() {
    let curIns = instr[editor.curInstr as usize];

    // instrument names
    for i in 0..8 {
        let n = 1 + editor.instrBankOffset as usize + i;
        textBoxes[TB_INST1 as usize + i].textPtr =
            song.instrName.get_mut(n).map_or(null_mut(), |s| s.as_mut_ptr());
    }

    // sample names
    for i in 0..5 {
        textBoxes[TB_SAMP1 as usize + i].textPtr = if editor.curInstr == 0 || curIns.is_null() {
            null_mut()
        } else {
            (*curIns).smp.get_mut(editor.sampleBankOffset as usize + i).map_or(null_mut(), |s| s.name.as_mut_ptr())
        };
    }

    textBoxes[TB_SONG_NAME as usize].textPtr = song.name.as_mut_ptr();
}

#[no_mangle]
pub unsafe extern "C" fn setupInitialTextBoxPointers() {
    for (i, id) in [
        TB_CONF_DEF_MODS_DIR,
        TB_CONF_DEF_INSTRS_DIR,
        TB_CONF_DEF_SAMPS_DIR,
        TB_CONF_DEF_PATTS_DIR,
        TB_CONF_DEF_TRACKS_DIR,
    ]
    .into_iter()
    .enumerate()
    {
        let c = &mut crate::ft2_config::config;
        let path = match i {
            0 => std::ptr::addr_of_mut!(c.modulesPath),
            1 => std::ptr::addr_of_mut!(c.instrPath),
            2 => std::ptr::addr_of_mut!(c.samplesPath),
            3 => std::ptr::addr_of_mut!(c.patternsPath),
            _ => std::ptr::addr_of_mut!(c.tracksPath),
        };
        textBoxes[id as usize].textPtr = path as *mut c_char;
    }
}

#[no_mangle]
pub unsafe extern "C" fn setTextCursorToEnd(t: *mut TextBox) {
    // number of characters and the full text width
    let mut numChars: u16 = 0;
    let mut textWidth: u32 = 0;
    while numChars < (*t).maxChars {
        let c = ch(t, numChars as i32);
        if c == 0 {
            break;
        }
        textWidth += charWidth(c) as u32;
        numChars += 1;
    }

    // cursor not at the end: shift extends the marking, otherwise it's removed
    if ((*t).cursorPos as i32) < numChars as i32 {
        if keyb.leftShiftPressed {
            if !textIsMarked() {
                markX1 = (*t).cursorPos;
            }
            markX2 = numChars as i16;
        } else {
            removeTextMarking();
        }
    }

    (*t).cursorPos = numChars as i16;
    (*t).bufOffset = 0;
    if textWidth > (*t).renderW as u32 {
        (*t).bufOffset = (textWidth - (*t).renderW as u32) as i32;
    }

    drawTextBox(mouse.lastEditBox as u16);
    editor.textCursorBlinkCounter = 0;
}

#[no_mangle]
pub unsafe extern "C" fn handleTextEditControl(keycode: i32) {
    let id = mouse.lastEditBox;
    let Some(t) = tb(id as i32) else { return };
    let draw = || drawTextBox(id as u16);

    match keycode {
        SDLK_ESCAPE => {
            removeTextMarking();
            exitTextEditing();
        }

        // CTRL+A: mark all text
        SDLK_a if ctrl_down() => {
            let mut textWidth: u32 = 0;
            let mut numChars: u16 = 0;
            while numChars < (*t).maxChars && ch(t, numChars as i32) != 0 {
                textWidth += charWidth(ch(t, numChars as i32)) as u32;
                numChars += 1;
            }

            markX1 = 0;
            markX2 = numChars as i16;
            (*t).cursorPos = markX2;

            (*t).bufOffset = 0;
            if textWidth > (*t).renderW as u32 {
                (*t).bufOffset = (textWidth - (*t).renderW as u32) as i32;
            }
            draw();
        }

        SDLK_x if ctrl_down() => cutMarkedText(t),
        SDLK_c if ctrl_down() => copyMarkedText(t),
        SDLK_v if ctrl_down() => pasteText(t),

        SDLK_KP_ENTER | SDLK_RETURN => {
            // ALT+ENTER toggles fullscreen, even while editing text
            if keyb.leftAltPressed {
                toggleFullscreen();
            } else {
                exitTextEditing();
                keyb.ignoreNoteEnterKey = true; // kludge: prevent sample trigger
            }
        }

        SDLK_LEFT => {
            if keyb.leftShiftPressed {
                if !textIsMarked() {
                    // mark the character left of the cursor
                    if (*t).cursorPos > 0 {
                        markX1 = (*t).cursorPos;
                        moveTextCursorLeft(id, TEXTBOX_NO_UPDATE);
                        markX2 = (*t).cursorPos;
                        draw();
                    }
                } else if markX2 > 0 {
                    // extend/shrink the marking
                    (*t).cursorPos = markX2;
                    markX2 -= 1;
                    moveTextCursorLeft(id, TEXTBOX_NO_UPDATE);
                    draw();
                }
            } else {
                if textIsMarked() {
                    setCursorToMarkStart(t);
                    removeTextMarking();
                } else {
                    removeTextMarking();
                    moveTextCursorLeft(id, TEXTBOX_NO_UPDATE);
                }
                draw();
            }
        }

        SDLK_RIGHT => {
            if keyb.leftShiftPressed {
                let textLength = getTextLength(t, 0);
                if !textIsMarked() {
                    if (*t).cursorPos < textLength {
                        markX1 = (*t).cursorPos;
                        moveTextCursorRight(id, TEXTBOX_NO_UPDATE);
                        markX2 = (*t).cursorPos;
                        draw();
                    }
                } else if markX2 < textLength {
                    // extend/shrink the marking
                    (*t).cursorPos = markX2;
                    markX2 += 1;
                    moveTextCursorRight(id, TEXTBOX_NO_UPDATE);
                    draw();
                }
            } else {
                if textIsMarked() {
                    setCursorToMarkEnd(t);
                    removeTextMarking();
                } else {
                    removeTextMarking();
                    moveTextCursorRight(id, TEXTBOX_NO_UPDATE);
                }
                draw();
            }
        }

        SDLK_BACKSPACE => {
            if textIsMarked() {
                deleteMarkedText(t);
                removeTextMarking();
                draw();
                return;
            }
            removeTextMarking();

            if (*t).cursorPos > 0 && ch(t, 0) != 0 {
                // scroll the buffer offset if scrolled
                if (*t).bufOffset > 0 {
                    (*t).bufOffset = ((*t).bufOffset - cw(ch(t, (*t).cursorPos as i32 - 1))).max(0);
                }

                moveTextCursorLeft(id, TEXTBOX_UPDATE);

                // remove the character at the cursor
                let mut i = (*t).cursorPos as i32;
                while i < (*t).maxChars as i32 {
                    set_ch(t, i, ch(t, i + 1));
                    if ch(t, i) == 0 {
                        break;
                    }
                    i += 1;
                }

                draw();
                setSongModifiedFlagIfNeeded();
            }
        }

        SDLK_DELETE => {
            if textIsMarked() {
                deleteMarkedText(t);
                removeTextMarking();
                draw();
                return;
            }

            let pos = (*t).cursorPos as i32;
            if ch(t, pos) != 0 && ch(t, 0) != 0 && pos < (*t).maxChars as i32 {
                // scroll the buffer offset if scrolled
                if (*t).bufOffset > 0 {
                    (*t).bufOffset = ((*t).bufOffset - cw(ch(t, pos))).max(0);
                }

                // remove the character at the cursor
                let mut i = pos;
                while i < (*t).maxChars as i32 && ch(t, i) != 0 {
                    set_ch(t, i, ch(t, i + 1));
                    i += 1;
                }

                draw();
                setSongModifiedFlagIfNeeded();
            }
        }

        SDLK_HOME => {
            if keyb.leftShiftPressed {
                if !textIsMarked() {
                    markX1 = (*t).cursorPos;
                }
                markX2 = 0;
                (*t).bufOffset = 0;
                (*t).cursorPos = 0;
            } else {
                removeTextMarking();
                if (*t).cursorPos > 0 {
                    (*t).cursorPos = 0;
                    (*t).bufOffset = 0;
                    editor.textCursorBlinkCounter = 0;
                }
            }
            draw();
        }

        SDLK_END => setTextCursorToEnd(t),

        _ => {}
    }
}

/// The CP850 Nordic letters allowed besides 32..=127 (as signed chars):
/// ä Ä å Å ö Ö æ Æ ø Ø
const NORDIC_CHARS: [i8; 10] = [-124, -108, -122, -114, -103, -113, -101, -99, -111, -110];

#[no_mangle]
pub unsafe extern "C" fn handleTextEditInputChar(textChar: c_char) {
    let id = mouse.lastEditBox;
    let Some(t) = tb(id as i32) else { return };
    if (*t).textPtr.is_null() {
        return;
    }

    let c = textChar as i8;
    if c < 32 && !NORDIC_CHARS.contains(&c) {
        return; // only some codepage 850 Nordic characters are allowed above 127
    }

    if textIsMarked() {
        deleteMarkedText(t);
        removeTextMarking();
    }

    let pos = (*t).cursorPos as i32;
    if pos >= 0 && pos < (*t).maxChars as i32 {
        let mut i = getTextLength(t, 0) as i32;
        if i < (*t).maxChars as i32 {
            // room for one more: shift the rest right and insert
            set_ch(t, i + 1, 0);
            while i > pos {
                set_ch(t, i, ch(t, i - 1));
                i -= 1;
            }
            set_ch(t, pos, textChar);

            moveTextCursorRight(id, TEXTBOX_UPDATE); // also redraws
            setSongModifiedFlagIfNeeded();
        }
    }
}

unsafe fn moveTextCursorLeft(i: i16, updateTextBox: bool) {
    let Some(t) = tb(i as i32) else { return };
    if (*t).cursorPos == 0 {
        return;
    }
    (*t).cursorPos -= 1;

    if (cursorPosToX(t) as i32) < -1 {
        scrollTextBufferLeft(t);
    }
    if updateTextBox {
        drawTextBox(i as u16);
    }
    editor.textCursorBlinkCounter = 0;
}

unsafe fn moveTextCursorRight(i: i16, updateTextBox: bool) {
    let Some(t) = tb(i as i32) else { return };
    let numChars = getTextLength(t, 0) as u16;
    if (*t).cursorPos as i32 >= numChars as i32 {
        return;
    }
    (*t).cursorPos += 1;

    if cursorPosToX(t) as i32 >= (*t).renderW as i32 {
        scrollTextBufferRight(t, numChars);
    }
    if updateTextBox {
        drawTextBox(i as u16);
    }
    editor.textCursorBlinkCounter = 0;
}

/// Frees the render buffers (entry 0 belongs to the system request's inputBox()).
#[no_mangle]
pub unsafe extern "C" fn freeTextBoxes() {
    for t in textBoxes.iter_mut().skip(1) {
        if !t.renderBuf.is_null() {
            free(t.renderBuf as *mut c_void);
            t.renderBuf = null_mut();
        }
    }
}
