//! Pattern editor drawing (port of `ft2_pattern_draw.c`): the pattern
//! framework, the rows of note/instrument/volume/effect data in the three
//! note sizes (with and without the volume column), row numbers, the cursor,
//! the block mark and the channel numbers. Also `pattTwoHexOut()`, used by
//! the position editor.

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::c_char;
use std::ptr::{addr_of, read_volatile};

use crate::ft2_bmp::bmp;
use crate::ft2_config::config;
use crate::ft2_draw::{
    charOutOutlined, drawFramework, fillRect, hLine, vLine, FONT1_CHAR_W, FONT3_CHAR_H, FONT3_CHAR_W, FONT3_WIDTH, FONT4_CHAR_H,
    FONT4_CHAR_W, FONT4_WIDTH, FONT5_CHAR_H, FONT5_CHAR_W, FONT5_WIDTH, FONT7_CHAR_H, FONT7_CHAR_W, FONT7_WIDTH, FRAMEWORK_TYPE1,
    PAL_DESKTOP, PAL_DSKTOP1, PAL_DSKTOP2, PAL_FORGRND, SCREEN_W,
};
use crate::ft2_palette::{PAL_BLCKTXT, PAL_MOUSEPT, PAL_PATTEXT};
use crate::ft2_replayer::{pattern, patternNumRows, Note, MAX_CHANNELS, NOTE_OFF};
use crate::ft2_structs::{cursor, editor, ui};
use crate::ft2_tables::{
    chanWidths, hex2Dec, markCoordTable, noteTab1, noteTab2, pattCoord2Table, pattCoordTable, pattCursorWTab, pattCursorXTab,
    PattCoord,
};
use crate::ft2_video::video;
use crate::widgets::gui::FRAMEWORK_TYPE2;
use crate::widgets::pushbuttons::{hidePushButton, showPushButton};
use crate::widgets::scrollbars::{hideScrollBar, setScrollBarPos, showScrollBar, SB_CHAN_SCROLL};

/// `pattMark_t` (ft2_pattern_ed.h)
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PattMark {
    pub markX1: i16,
    pub markX2: i16,
    pub markY1: i16,
    pub markY2: i16,
}

/// (owned by ft2_pattern_ed.rs)
pub use crate::ft2_pattern_ed::pattMark;

extern "C" {
}

const DONT_TRIGGER_CALLBACK: bool = false;

// font types (ft2_gui.h)
const FONT_TYPE3: u8 = 2;
const FONT_TYPE4: u8 = 3;
const FONT_TYPE5: u8 = 4;

/// The rows drawn for a pattern that isn't allocated (all empty).
static EMPTY_ROW: [Note; MAX_CHANNELS] = [Note { note: 0, instr: 0, vol: 0, efx: 0, efxData: 0 }; MAX_CHANNELS];

static mut font4Ptr: *const u8 = std::ptr::null();
static mut font5Ptr: *const u8 = std::ptr::null();

const vol2charTab1: [u8; 16] = [39, 0, 1, 2, 3, 4, 36, 52, 53, 54, 28, 31, 25, 58, 59, 22];
const vol2charTab2: [u8; 16] = [42, 0, 1, 2, 3, 4, 36, 37, 38, 39, 28, 31, 25, 40, 41, 22];
const columnModeTab: [u8; 12] = [0, 0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 3];
const fn mul<const N: usize>(t: [u16; N], m: u16) -> [u32; N] {
    let mut out = [0u32; N];
    let mut i = 0;
    while i < N {
        out[i] = (t[i] * m) as u32;
        i += 1;
    }
    out
}
const sharpNote1Char_small: [u32; 12] = mul([8, 8, 9, 9, 10, 11, 11, 12, 12, 13, 13, 14], 6);
const sharpNote2Char_small: [u32; 12] = mul([16, 15, 16, 15, 16, 16, 15, 16, 15, 16, 15, 16], 6);
const flatNote1Char_small: [u32; 12] = mul([8, 9, 9, 10, 10, 11, 12, 12, 13, 13, 14, 14], 6);
const flatNote2Char_small: [u32; 12] = mul([16, 17, 16, 17, 16, 16, 17, 16, 17, 16, 17, 16], 6);
const sharpNote1Char_med: [u32; 12] = mul([12, 12, 13, 13, 14, 15, 15, 16, 16, 10, 10, 11], 8);
const sharpNote2Char_med: [u32; 12] = mul([36, 37, 36, 37, 36, 36, 37, 36, 37, 36, 37, 36], 8);
const flatNote1Char_med: [u32; 12] = mul([12, 13, 13, 14, 14, 15, 16, 16, 10, 10, 11, 11], 8);
const flatNote2Char_med: [u32; 12] = mul([36, 38, 36, 38, 36, 36, 38, 36, 38, 36, 38, 36], 8);
const sharpNote1Char_big: [u32; 12] = mul([12, 12, 13, 13, 14, 15, 15, 16, 16, 10, 10, 11], 16);
const sharpNote2Char_big: [u32; 12] = mul([36, 37, 36, 37, 36, 36, 37, 36, 37, 36, 37, 36], 16);
const flatNote1Char_big: [u32; 12] = mul([12, 13, 13, 14, 14, 15, 16, 16, 10, 10, 11, 11], 16);
const flatNote2Char_big: [u32; 12] = mul([36, 38, 36, 38, 36, 36, 38, 36, 38, 36, 38, 36], 16);

/// The frame buffer pixel at (x, y).
#[inline]
unsafe fn fb(x: u32, y: u32) -> *mut u32 {
    video.frameBuffer.wrapping_add((y as usize * SCREEN_W) + x as usize)
}

/// Draws the set pixels of a `w`*`h` glyph at `src` (bitmap row stride
/// `stride`) in `color`.
#[inline]
unsafe fn blit(mut src: *const u8, stride: usize, mut dst: *mut u32, w: usize, h: usize, color: u32) {
    for _ in 0..h {
        for x in 0..w {
            if *src.add(x) != 0 {
                *dst.add(x) = color;
            }
        }
        src = src.add(stride);
        dst = dst.add(SCREEN_W);
    }
}

#[no_mangle]
pub unsafe extern "C" fn updatePattFontPtrs() {
    // config.ptnFont is pre-clamped and safe to use
    let font = config.ptnFont as usize;
    font4Ptr = bmp.font4.add(font * (FONT4_WIDTH * FONT4_CHAR_H));
    font5Ptr = bmp.font4.add((4 + font) * (FONT4_WIDTH * FONT4_CHAR_H));
}

#[no_mangle]
pub unsafe extern "C" fn drawPatternBorders() {
    // get heights/pos/rows depending on configuration
    let pattCoord =
        &pattCoord2Table[config.ptnStretch as usize][ui.pattChanScrollShown as usize][ui.extendedPatternEditor as usize];

    // set pattern cursor Y position
    editor.ptnCursorY = pattCoord.lower_rows_y.wrapping_sub(9);

    let mut chans = ui.numChannelsShown as i32;
    if chans > ui.maxVisibleChannels as i32 {
        chans = ui.maxVisibleChannels as i32;
    }

    // in some configurations, there will be two empty channels to the right, fix that
    if chans == 2 {
        chans = 4;
    } else if chans == 10 && config.ptnShowVolColumn == 0 {
        chans = 12;
    }

    debug_assert!((2..=12).contains(&chans));

    let chanWidth = chanWidths[((chans >> 1) - 1) as usize] + 2;

    // fill scrollbar framework (if needed)
    if ui.pattChanScrollShown {
        drawFramework(0, 383, 632, 17, FRAMEWORK_TYPE1);
    }

    if config.ptnFrmWrk != 0 {
        // pattern editor w/ framework

        let (top, h) = if ui.extendedPatternEditor { (68, 330) } else { (173, 225) };

        vLine(0, top + 1, h, PAL_DSKTOP1);
        vLine(631, top, h + 1, PAL_DSKTOP2);

        vLine(1, top + 1, h, PAL_DESKTOP);
        vLine(630, top + 1, h, PAL_DESKTOP);

        hLine(0, top, 631, PAL_DSKTOP1);
        hLine(1, top + 1, 630, PAL_DESKTOP);

        if !ui.pattChanScrollShown {
            hLine(1, 398, 630, PAL_DESKTOP);
            hLine(0, 399, 632, PAL_DSKTOP2);
        }

        // fill middle (current row)
        fillRect(2, pattCoord.lower_rows_y.wrapping_sub(9), 628, 9, PAL_DESKTOP);

        // fill row number boxes
        drawFramework(2, pattCoord.upper_rows_y, 25, pattCoord.upper_rows_h, FRAMEWORK_TYPE2); // top left
        drawFramework(604, pattCoord.upper_rows_y, 26, pattCoord.upper_rows_h, FRAMEWORK_TYPE2); // top right
        drawFramework(2, pattCoord.lower_rows_y, 25, pattCoord.lower_rows_h, FRAMEWORK_TYPE2); // bottom left
        drawFramework(604, pattCoord.lower_rows_y, 26, pattCoord.lower_rows_h, FRAMEWORK_TYPE2); // bottom right

        // draw channels
        let mut xOffs: u16 = 28;
        for _ in 0..chans {
            vLine(xOffs - 1, pattCoord.upper_rows_y, pattCoord.upper_rows_h, PAL_DESKTOP);
            vLine(xOffs - 1, pattCoord.lower_rows_y, pattCoord.lower_rows_h.wrapping_add(1), PAL_DESKTOP);

            drawFramework(xOffs, pattCoord.upper_rows_y, chanWidth, pattCoord.upper_rows_h, FRAMEWORK_TYPE2); // top part
            drawFramework(xOffs, pattCoord.lower_rows_y, chanWidth, pattCoord.lower_rows_h, FRAMEWORK_TYPE2); // bottom part

            xOffs = xOffs.wrapping_add(chanWidth + 1);
        }

        vLine(xOffs.wrapping_sub(1), pattCoord.upper_rows_y, pattCoord.upper_rows_h, PAL_DESKTOP);
        vLine(xOffs.wrapping_sub(1), pattCoord.lower_rows_y, pattCoord.lower_rows_h.wrapping_add(1), PAL_DESKTOP);
    } else {
        // pattern editor without framework

        let (top, rows) = if ui.extendedPatternEditor {
            (68, if ui.pattChanScrollShown { 315 } else { 332 })
        } else {
            (173, if ui.pattChanScrollShown { 210 } else { 227 })
        };
        std::ptr::write_bytes(video.frameBuffer.add(top * SCREEN_W), 0, rows * SCREEN_W);

        drawFramework(0, pattCoord.lower_rows_y.wrapping_sub(10), SCREEN_W as u16, 11, FRAMEWORK_TYPE1);
    }

    if ui.pattChanScrollShown {
        showScrollBar(SB_CHAN_SCROLL);
        showPushButton(crate::ft2_pattern_ed::ids::PB_CHAN_SCROLL_LEFT);
        showPushButton(crate::ft2_pattern_ed::ids::PB_CHAN_SCROLL_RIGHT);
    } else {
        hideScrollBar(SB_CHAN_SCROLL);
        hidePushButton(crate::ft2_pattern_ed::ids::PB_CHAN_SCROLL_LEFT);
        hidePushButton(crate::ft2_pattern_ed::ids::PB_CHAN_SCROLL_RIGHT);

        setScrollBarPos(SB_CHAN_SCROLL, 0, DONT_TRIGGER_CALLBACK);
    }
}

/// Inverts the cursor's area to the cursor palette.
unsafe fn writeCursor() {
    let tabOffset = (config.ptnShowVolColumn as i32 * 32)
        + (columnModeTab[ui.numChannelsShown as usize - 1] as i32 * 8)
        + cursor.object as i32;

    let mut xPos = pattCursorXTab[tabOffset as usize] as i32;
    let width = pattCursorWTab[tabOffset as usize] as i32;

    debug_assert!(editor.ptnCursorY > 0 && xPos > 0 && width > 0);
    xPos += (cursor.ch as i32 - ui.channelOffset as i32) * ui.patternChannelWidth as i32;

    let mut dst = video.frameBuffer.wrapping_offset((editor.ptnCursorY as i32 * SCREEN_W as i32 + xPos) as isize);
    for _ in 0..9 {
        for x in 0..width as usize {
            let p = dst.add(x);
            *p = video.palette[((*p >> 24) ^ 4) as usize]; // ">> 24" to get palette, XOR 4 to change to cursor palette
        }
        dst = dst.add(SCREEN_W);
    }
}

unsafe fn writePatternBlockMark(currRow: i32, rowHeight: i32, pattCoord: &PattCoord) {
    let mark = read_volatile(addr_of!(pattMark));
    let (markX1, markX2, markY1, markY2) = (mark.markX1 as i32, mark.markX2 as i32, mark.markY1 as i32, mark.markY2 as i32);

    // this can happen (buggy FT2 code), treat like no mark
    if markY1 > markY2 {
        return;
    }

    let startCh = ui.channelOffset as i32;
    let endCh = ui.channelOffset as i32 + (ui.numChannelsShown as i32 - 1);
    let startRow = currRow - pattCoord.num_upper_rows as i32;
    let endRow = currRow + pattCoord.num_lower_rows as i32;

    // test if pattern marking is outside of visible area (don't draw)
    if markX1 > endCh || markX2 < startCh || markY1 > endRow || markY2 < startRow {
        return;
    }

    let markCoord =
        &markCoordTable[config.ptnStretch as usize][ui.pattChanScrollShown as usize][ui.extendedPatternEditor as usize];
    let pattYStart = markCoord.upper_rows_y as i32;
    let chanW = ui.patternChannelWidth as i32;

    // X1
    let x1 = (32 + ((markX1 - ui.channelOffset as i32) * chanW)).max(32);

    // X2
    let x2 = ((32 - 8) + (((markX2 + 1) - ui.channelOffset as i32) * chanW)).min(608);

    // Y1
    let mut y1 = if markY1 < currRow {
        (pattYStart + ((markY1 - startRow) * rowHeight)).max(pattYStart)
    } else if markY1 == currRow {
        markCoord.mid_row_y as i32
    } else {
        markCoord.lower_rows_y as i32 + ((markY1 - (currRow + 1)) * rowHeight)
    };

    // Y2
    let mut y2 = if markY2 - 1 < currRow {
        pattYStart + ((markY2 - startRow) * rowHeight)
    } else if markY2 - 1 == currRow {
        markCoord.mid_row_y as i32 + 11
    } else {
        let pattYEnd = markCoord.lower_rows_y as i32 + (pattCoord.num_lower_rows as i32 * rowHeight);
        (markCoord.lower_rows_y as i32 + ((markY2 - (currRow + 1)) * rowHeight)).min(pattYEnd)
    };

    // kludge! (some mark situations could overwrite illegal areas)
    if config.ptnStretch != 0 && ui.pattChanScrollShown {
        if y1 == pattCoord.upper_rows_y as i32 - 1 || y1 == pattCoord.lower_rows_y as i32 - 1 {
            y1 += 1;
        }

        if y2 == 384 {
            y2 -= 1;
        }

        // this can actually happen here, don't render in that case
        if y1 >= y2 {
            return;
        }
    }

    // pattern mark drawing

    let w = x2 - x1;
    let h = y2 - y1;

    let mut ptr = video.frameBuffer.wrapping_offset((y1 * SCREEN_W as i32 + x1) as isize);
    for _ in 0..h {
        for x in 0..w.max(0) as usize {
            let p = ptr.add(x);
            *p = video.palette[((*p >> 24) ^ 2) as usize]; // ">> 24" to get palette of pixel, XOR 2 to change to mark palette
        }
        ptr = ptr.add(SCREEN_W);
    }
}

unsafe fn drawChannelNumbering(yPos: u16) {
    let mut xPos: u16 = 30;
    let mut ch: u8 = ui.channelOffset.wrapping_add(1);

    for _ in 0..ui.numChannelsShown {
        if ch < 10 {
            charOutOutlined(xPos, yPos, PAL_MOUSEPT, (b'0' + ch) as c_char);
        } else {
            charOutOutlined(xPos, yPos, PAL_MOUSEPT, b'0'.wrapping_add(ch / 10) as c_char);
            charOutOutlined(xPos + (FONT1_CHAR_W as u16 + 1), yPos, PAL_MOUSEPT, (b'0' + (ch % 10)) as c_char);
        }

        ch = ch.wrapping_add(1);
        xPos = xPos.wrapping_add(ui.patternChannelWidth);
    }
}

unsafe fn drawRowNums(yPos: i32, mut row: u8, selectedRowFlag: bool) {
    const LEFT_ROW_XPOS: usize = 8;
    const RIGHT_ROW_XPOS: usize = 608;

    // set color based on some conditions
    let pixVal = if selectedRowFlag {
        video.palette[PAL_FORGRND as usize]
    } else if config.ptnLineLight != 0 && (row & 3) == 0 {
        video.palette[PAL_BLCKTXT as usize]
    } else {
        video.palette[PAL_PATTEXT as usize]
    };

    if config.ptnHex == 0 {
        row = hex2Dec[row as usize];
    }

    let left = fb(LEFT_ROW_XPOS as u32, yPos as u32);
    let right = left.add(RIGHT_ROW_XPOS - LEFT_ROW_XPOS);
    let src1 = font4Ptr.add((row >> 4) as usize * FONT4_CHAR_W);
    let src2 = font4Ptr.add((row & 0x0F) as usize * FONT4_CHAR_W);
    for dst in [left, right] {
        blit(src1, FONT4_WIDTH, dst, FONT4_CHAR_W, FONT4_CHAR_H, pixVal);
        blit(src2, FONT4_WIDTH, dst.add(FONT4_CHAR_W), FONT4_CHAR_W, FONT4_CHAR_H, pixVal);
    }
}

/// The sizes of a column's characters: font type, character width and the
/// x offset/step of the alternative layout's dots.
#[derive(Clone, Copy)]
struct ColumnFont {
    fontType: u8,
    charW: u32,
    xStart: u32,
    xDelta: u32,
}

const BIG_FONT: ColumnFont = ColumnFont { fontType: FONT_TYPE5, charW: FONT5_CHAR_W as u32, xStart: 7, xDelta: 16 };
const MEDIUM_FONT: ColumnFont = ColumnFont { fontType: FONT_TYPE4, charW: FONT4_CHAR_W as u32, xStart: 4, xDelta: 8 };
const SMALL_FONT: ColumnFont = ColumnFont { fontType: FONT_TYPE3, charW: FONT3_CHAR_W as u32, xStart: 1, xDelta: 4 };

/// Draws `n` dots (the alternative layout's empty field).
unsafe fn drawDots(mut xPos: u32, yPos: u32, f: ColumnFont, n: u32, color: u32) {
    xPos += f.xStart;
    for _ in 0..n {
        *fb(xPos, yPos + 3) = color;
        xPos += f.xDelta;
    }
}

/// Note sizes: big (font 5), medium (font 4), small (font 7).
#[derive(Clone, Copy, PartialEq)]
enum NoteSize {
    Big,
    Medium,
    Small,
}

unsafe fn drawNote(xPos: u32, yPos: u32, note: u8, size: NoteSize, color: u32) {
    let xPos = xPos + 3;
    if note == 0 || note > 97 {
        match size {
            NoteSize::Big => drawEmptyNoteBig(xPos, yPos, color),
            NoteSize::Medium => drawEmptyNoteMedium(xPos, yPos, color),
            NoteSize::Small => drawEmptyNoteSmall(xPos, yPos, color),
        }
    } else if note == NOTE_OFF {
        match size {
            NoteSize::Big => drawKeyOffBig(xPos, yPos, color),
            NoteSize::Medium => drawKeyOffMedium(xPos, yPos, color),
            NoteSize::Small => drawKeyOffSmall(xPos, yPos, color),
        }
    } else {
        match size {
            NoteSize::Big => drawNoteBig(xPos, yPos, note as i32, color),
            NoteSize::Medium => drawNoteMedium(xPos, yPos, note as i32, color),
            NoteSize::Small => drawNoteSmall(xPos, yPos, note as i32, color),
        }
    }
}

unsafe fn drawInstr(xPos: u32, yPos: u32, ins: u8, f: ColumnFont, color: u32) {
    if config.ptnAlternativeLayout != 0 && ins == 0 {
        drawDots(xPos, yPos, f, 2, color);
    } else if config.ptnAlternativeLayout != 0 || config.ptnInstrZero != 0 {
        pattCharOut(xPos, yPos, ins >> 4, f.fontType, color);
        pattCharOut(xPos + f.charW, yPos, ins & 0x0F, f.fontType, color);
    } else {
        let chr1 = ins >> 4;
        let chr2 = ins & 0x0F;

        if chr1 > 0 {
            pattCharOut(xPos, yPos, chr1, f.fontType, color);
        }

        if chr1 > 0 || chr2 > 0 {
            pattCharOut(xPos + f.charW, yPos, chr2, f.fontType, color);
        }
    }
}

unsafe fn drawEfx(xPos: u32, yPos: u32, efx: u8, efxData: u8, f: ColumnFont, color: u32) {
    if config.ptnAlternativeLayout != 0 && efx == 0 && efxData == 0 {
        drawDots(xPos, yPos, f, 3, color);
    } else {
        pattCharOut(xPos, yPos, efx, f.fontType, color);
        pattCharOut(xPos + f.charW, yPos, efxData >> 4, f.fontType, color);
        pattCharOut(xPos + (f.charW * 2), yPos, efxData & 0x0F, f.fontType, color);
    }
}

// DRAWING ROUTINES (WITH VOLUME COLUMN)

unsafe fn drawCellVolColumn(xPos: u32, yPos: u32, p: &Note, color: u32) {
    // note size, font of the other columns, and the instrument/volume/effect x offsets
    let (size, f, insX, volX, efxX, vol2char, emptyVolChar) = match ui.numChannelsShown {
        0..=4 => (NoteSize::Big, MEDIUM_FONT, 67, 91, 115, &vol2charTab1, 39),
        5..=6 => (NoteSize::Medium, MEDIUM_FONT, 27, 51, 67, &vol2charTab1, 39),
        _ => (NoteSize::Medium, SMALL_FONT, 31, 43, 55, &vol2charTab2, 42),
    };

    drawNote(xPos, yPos, p.note, size, color);
    drawInstr(xPos + insX, yPos, p.instr, f, color);

    // volume column
    let vol = p.vol;
    if config.ptnAlternativeLayout != 0 && vol == 0 {
        drawDots(xPos + volX, yPos, f, 2, color);
    } else {
        let char1 = vol2char[(vol >> 4) as usize];
        let char2 = if vol < 0x10 { emptyVolChar } else { vol & 0x0F };
        pattCharOut(xPos + volX, yPos, char1, f.fontType, color);
        pattCharOut(xPos + volX + f.charW, yPos, char2, f.fontType, color);
    }

    drawEfx(xPos + efxX, yPos, p.efx, p.efxData, f, color);
}

// DRAWING ROUTINES (WITHOUT VOLUME COLUMN)

unsafe fn drawCellNoVolColumn(xPos: u32, yPos: u32, p: &Note, color: u32) {
    let (size, f, insX, efxX) = match ui.numChannelsShown {
        0..=4 => (NoteSize::Big, BIG_FONT, 59, 91),
        5..=6 => (NoteSize::Big, MEDIUM_FONT, 51, 67),
        7..=8 => (NoteSize::Medium, MEDIUM_FONT, 27, 43),
        _ => (NoteSize::Small, SMALL_FONT, 23, 31),
    };

    drawNote(xPos, yPos, p.note, size, color);
    drawInstr(xPos + insX, yPos, p.instr, f, color);
    drawEfx(xPos + efxX, yPos, p.efx, p.efxData, f, color);
}

#[no_mangle]
pub unsafe extern "C" fn writePattern(currRow: i32, currPattern: i32) {
    /* Draw pattern framework every time (erasing existing content).
    ** FT2 doesn't do this. This is quite lazy and consumes more CPU
    ** time than needed (overlapped drawing), but it makes the pattern
    ** mark/cursor drawing MUCH simpler to implement...
    */
    drawPatternBorders();

    // setup variables

    let mut chans = ui.numChannelsShown as u32;
    if chans > ui.maxVisibleChannels as u32 {
        chans = ui.maxVisibleChannels as u32;
    }

    debug_assert!((2..=12).contains(&chans));

    // get channel width
    let chanWidth = chanWidths[((chans / 2) - 1) as usize] as u32;
    ui.patternChannelWidth = (chanWidth + 3) as u16;

    // get heights/pos/rows depending on configuration
    let rowHeight: i32 = if config.ptnStretch != 0 { 11 } else { 8 };
    let idx = (config.ptnStretch as usize, ui.pattChanScrollShown as usize, ui.extendedPatternEditor as usize);
    let pattCoord = &pattCoordTable[idx.0][idx.1][idx.2];
    let pattCoord2 = &pattCoord2Table[idx.0][idx.1][idx.2];
    let midRowTextY = pattCoord.mid_row_text_y as i32;
    let lowerRowsTextY = pattCoord.lower_rows_text_y as i32;
    let mut row = currRow - pattCoord.num_upper_rows as i32;
    let rowsOnScreen = pattCoord.num_upper_rows as i32 + 1 + pattCoord.num_lower_rows as i32;
    let mut textY = pattCoord.upper_rows_text_y as i32;
    let afterCurrRow = currRow + 1;
    let numChannels = ui.numChannelsShown as usize;
    let pattPtr = pattern[currPattern as usize];
    let numRows = patternNumRows[currPattern as usize] as i32;

    let drawCell = if config.ptnShowVolColumn != 0 { drawCellVolColumn } else { drawCellNoVolColumn };

    let noteTextColors = [
        video.palette[PAL_PATTEXT as usize], // not selected
        video.palette[PAL_FORGRND as usize], // selected
    ];

    // draw pattern data
    for _ in 0..rowsOnScreen {
        if row >= 0 {
            let selectedRowFlag = row == currRow;

            drawRowNums(textY, row as u8, selectedRowFlag);

            // (offset by the horizontal scrollbar's channel)
            let rowPtr: *const Note = if pattPtr.is_null() {
                EMPTY_ROW.as_ptr()
            } else {
                pattPtr.add(row as usize * MAX_CHANNELS + ui.channelOffset as usize)
            };
            let xWidth = ui.patternChannelWidth as u32;
            let color = noteTextColors[selectedRowFlag as usize];

            let mut xPos: u32 = 29;
            for j in 0..numChannels {
                drawCell(xPos, textY as u32, &*rowPtr.add(j), color);
                xPos += xWidth;
            }
        }

        // next row
        row += 1;
        if row >= numRows {
            break;
        }

        // adjust textY position
        if row == currRow {
            textY = midRowTextY;
        } else if row == afterCurrRow {
            textY = lowerRowsTextY;
        } else {
            textY += rowHeight;
        }
    }

    writeCursor();

    // draw pattern marking (if anything is marked)
    let mark = read_volatile(addr_of!(pattMark));
    if mark.markY1 != mark.markY2 {
        writePatternBlockMark(currRow, rowHeight, pattCoord);
    }

    // channel numbers must be drawn lastly
    if config.ptnChnNumbers != 0 {
        drawChannelNumbering(pattCoord2.upper_rows_y.wrapping_add(2));
    }
}

// ========== CHARACTER DRAWING ROUTINES FOR PATTERN EDITOR ==========

#[no_mangle]
pub unsafe extern "C" fn pattTwoHexOut(xPos: u32, yPos: u32, val: u8, color: u32) {
    let dst = fb(xPos, yPos);
    blit(font4Ptr.add((val >> 4) as usize * FONT4_CHAR_W), FONT4_WIDTH, dst, FONT4_CHAR_W, FONT4_CHAR_H, color);
    blit(font4Ptr.add((val & 0x0F) as usize * FONT4_CHAR_W), FONT4_WIDTH, dst.add(FONT4_CHAR_W), FONT4_CHAR_W, FONT4_CHAR_H, color);
}

unsafe fn pattCharOut(xPos: u32, yPos: u32, chr: u8, fontType: u8, color: u32) {
    let dst = fb(xPos, yPos);
    let chr = chr as usize;
    match fontType {
        FONT_TYPE3 => blit(bmp.font3.add(chr * FONT3_CHAR_W), FONT3_WIDTH, dst, FONT3_CHAR_W, FONT3_CHAR_H, color),
        FONT_TYPE4 => blit(font4Ptr.add(chr * FONT4_CHAR_W), FONT4_WIDTH, dst, FONT4_CHAR_W, FONT4_CHAR_H, color),
        FONT_TYPE5 => blit(font5Ptr.add(chr * FONT5_CHAR_W), FONT5_WIDTH, dst, FONT5_CHAR_W, FONT5_CHAR_H, color),
        _ => blit(bmp.font7.add(chr * FONT7_CHAR_W), FONT7_WIDTH, dst, FONT7_CHAR_W, FONT7_CHAR_H, color),
    }
}

/// The alternative layout's three dots of an empty note (`xStart`/`xDelta`
/// as given), else the empty-note glyph (`w` pixels wide) from `src`.
unsafe fn drawEmptyNote(xPos: u32, yPos: u32, color: u32, dots: (u32, u32), glyph: (*const u8, usize, usize, usize)) {
    if config.ptnAlternativeLayout != 0 {
        let (xStart, xDelta) = dots;
        for i in 0..3 {
            *fb(xPos + xStart + i * xDelta, yPos + 3) = color;
        }
    } else {
        let (src, stride, w, h) = glyph;
        blit(src, stride, fb(xPos, yPos), w, h, color);
    }
}

/// A note's three characters: the note letter (`char1`), the #/b or -
/// (`char2`) and the octave digit (`char3`), as offsets into the font.
fn noteChars(noteNum: i32, charW: usize, sharp: (&[u32; 12], &[u32; 12]), flat: (&[u32; 12], &[u32; 12])) -> [usize; 3] {
    let noteNum = (noteNum - 1) as usize;
    let note = noteTab1[noteNum] as usize;
    let char3 = noteTab2[noteNum] as usize * charW;
    let (t1, t2) = if unsafe { config.ptnAcc } == 0 { sharp } else { flat };
    [t1[note] as usize, t2[note] as usize, char3]
}

unsafe fn drawEmptyNoteSmall(xPos: u32, yPos: u32, color: u32) {
    drawEmptyNote(xPos, yPos, color, (2, 5), (bmp.font7.add(18 * FONT7_CHAR_W), FONT7_WIDTH, FONT7_CHAR_W * 3, FONT7_CHAR_H));
}

unsafe fn drawKeyOffSmall(xPos: u32, yPos: u32, color: u32) {
    blit(bmp.font7.add(21 * FONT7_CHAR_W), FONT7_WIDTH, fb(xPos + 2, yPos), FONT7_CHAR_W * 2, FONT7_CHAR_H, color);
}

unsafe fn drawNoteSmall(xPos: u32, yPos: u32, noteNum: i32, color: u32) {
    let [c1, c2, c3] = noteChars(
        noteNum,
        FONT7_CHAR_W,
        (&sharpNote1Char_small, &sharpNote2Char_small),
        (&flatNote1Char_small, &flatNote2Char_small),
    );
    let dst = fb(xPos, yPos);
    let font = bmp.font7;
    let (w, h, s) = (FONT7_CHAR_W, FONT7_CHAR_H, FONT7_WIDTH);
    blit(font.add(c1), s, dst, w, h, color);
    blit(font.add(c2), s, dst.add(w), w, h, color);
    blit(font.add(c3), s, dst.add((w * 2) - 2), w, h, color);
}

unsafe fn drawEmptyNoteMedium(xPos: u32, yPos: u32, color: u32) {
    drawEmptyNote(xPos, yPos, color, (3, 8), (font4Ptr.add(43 * FONT4_CHAR_W), FONT4_WIDTH, FONT4_CHAR_W * 3, FONT4_CHAR_H));
}

unsafe fn drawKeyOffMedium(xPos: u32, yPos: u32, color: u32) {
    blit(font4Ptr.add(40 * FONT4_CHAR_W), FONT4_WIDTH, fb(xPos, yPos), FONT4_CHAR_W * 3, FONT4_CHAR_H, color);
}

unsafe fn drawNoteMedium(xPos: u32, yPos: u32, noteNum: i32, color: u32) {
    let [c1, c2, c3] = noteChars(
        noteNum,
        FONT4_CHAR_W,
        (&sharpNote1Char_med, &sharpNote2Char_med),
        (&flatNote1Char_med, &flatNote2Char_med),
    );
    let dst = fb(xPos, yPos);
    let (w, h, s) = (FONT4_CHAR_W, FONT4_CHAR_H, FONT4_WIDTH);
    blit(font4Ptr.add(c1), s, dst, w, h, color);
    blit(font4Ptr.add(c2), s, dst.add(w), w, h, color);
    blit(font4Ptr.add(c3), s, dst.add(w * 2), w, h, color);
}

unsafe fn drawEmptyNoteBig(xPos: u32, yPos: u32, color: u32) {
    drawEmptyNote(xPos, yPos, color, (7, 16), (font4Ptr.add(67 * FONT4_CHAR_W), FONT4_WIDTH, FONT4_CHAR_W * 6, FONT4_CHAR_H));
}

unsafe fn drawKeyOffBig(xPos: u32, yPos: u32, color: u32) {
    // (from the first font set, whatever the pattern font: this glyph is the same in all four)
    blit(bmp.font4.add(61 * FONT4_CHAR_W), FONT4_WIDTH, fb(xPos, yPos), FONT4_CHAR_W * 6, FONT4_CHAR_H, color);
}

unsafe fn drawNoteBig(xPos: u32, yPos: u32, noteNum: i32, color: u32) {
    let [c1, c2, c3] = noteChars(
        noteNum,
        FONT5_CHAR_W,
        (&sharpNote1Char_big, &sharpNote2Char_big),
        (&flatNote1Char_big, &flatNote2Char_big),
    );
    let dst = fb(xPos, yPos);
    let (w, h, s) = (FONT5_CHAR_W, FONT5_CHAR_H, FONT5_WIDTH);
    blit(font5Ptr.add(c1), s, dst, w, h, color);
    blit(font5Ptr.add(c2), s, dst.add(w), w, h, color);
    blit(font5Ptr.add(c3), s, dst.add(w * 2), w, h, color);
}
