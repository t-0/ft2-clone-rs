//! Drawing primitives (port of the TEXT/FILL/LINE routines and
//! `drawFramework()` from `ft2_gui.c`): text in the GUI fonts, hex digits,
//! rectangles, blits, lines and frame borders, all drawn into the 632x400
//! 32-bit framebuffer with colors from the 16+3 entry FT2 palette.
//!
//! Like the C, these trust the caller to stay inside the screen: they write
//! through raw pointers without bounds checks.

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::c_char;

use crate::ft2_bmp::{bmp, PAL_TRANSPR};
use crate::ft2_tables::{font1Widths, font2Widths};

pub const SCREEN_W: usize = 632;
pub const SCREEN_H: usize = 400;

pub const FONT1_CHAR_W: usize = 8;
pub const FONT1_CHAR_H: usize = 10;
pub const FONT1_WIDTH: usize = 1024;
pub const FONT2_CHAR_W: usize = 16;
pub const FONT2_CHAR_H: usize = 20;
pub const FONT2_WIDTH: usize = 2048;
pub const FONT3_CHAR_W: usize = 4;
pub const FONT3_CHAR_H: usize = 7;
pub const FONT3_WIDTH: usize = 172;
pub const FONT6_CHAR_W: usize = 7;
pub const FONT6_CHAR_H: usize = 8;
pub const FONT6_WIDTH: usize = 112;
pub const FONT4_CHAR_W: usize = 8;
pub const FONT4_CHAR_H: usize = 8;
pub const FONT4_WIDTH: usize = 624;
pub const FONT5_CHAR_W: usize = 16;
pub const FONT5_CHAR_H: usize = 8;
pub const FONT5_WIDTH: usize = 624;
pub const FONT7_CHAR_W: usize = 6;
pub const FONT7_CHAR_H: usize = 7;
pub const FONT7_WIDTH: usize = 140;

// palette entries (ft2_palette.h)
pub const PAL_BCKGRND: u8 = 0;
pub const PAL_DESKTOP: u8 = 4;
pub const PAL_FORGRND: u8 = 5;
pub const PAL_DSKTOP2: u8 = 8;
pub const PAL_DSKTOP1: u8 = 9;

pub const FRAMEWORK_TYPE1: u8 = 0;

#[inline]
unsafe fn ft2_videoFrameBufferPtr() -> *mut u32 {
    crate::ft2_video::video.frameBuffer
}

#[inline]
unsafe fn ft2_videoPalettePtr() -> *mut u32 {
    crate::ft2_video::video.palette.as_mut_ptr()
}

#[inline(always)]
unsafe fn pixel_ptr(x: usize, y: usize) -> *mut u32 {
    ft2_videoFrameBufferPtr().wrapping_add(y * SCREEN_W + x)
}

#[inline(always)]
unsafe fn pal(index: u8) -> u32 {
    *ft2_videoPalettePtr().add(index as usize)
}

/// Iterate a NUL-terminated C string.
unsafe fn c_chars(mut p: *const c_char) -> impl Iterator<Item = c_char> {
    std::iter::from_fn(move || {
        let c = *p;
        if c == 0 {
            None
        } else {
            p = p.add(1);
            Some(c)
        }
    })
}

/// The glyph index for `chr`, or None for a space (nothing drawn): chars
/// above 127+31 become spaces, and bit 7 is dropped (that's where the font
/// keeps the Nordic glyphs).
#[inline(always)]
fn glyph(chr: c_char) -> Option<usize> {
    let mut c = chr as u8;
    if c > 127 + 31 {
        c = b' ';
    }
    c &= 0x7F;
    (c != b' ').then_some(c as usize)
}

/// Draws a 1-bit glyph: set pixels in `color`, others untouched.
#[inline(always)]
unsafe fn draw_glyph(mut src: *const u8, src_pitch: usize, mut dst: *mut u32, w: usize, h: usize, color: u32) {
    for _ in 0..h {
        for x in 0..w {
            if *src.add(x) != 0 {
                *dst.add(x) = color;
            }
        }
        src = src.add(src_pitch);
        dst = dst.wrapping_add(SCREEN_W);
    }
}

// TEXT ROUTINES

/// Full pixel width of a char/glyph.
pub fn charWidth(ch: c_char) -> u8 {
    font1Widths[(ch as u8 & 0x7F) as usize]
}

/// Full pixel width of a char/glyph (big font).
pub fn charWidth16(ch: c_char) -> u8 {
    font2Widths[(ch as u8 & 0x7F) as usize]
}

/// Full pixel width of a text string (without the spacer after the last glyph).
pub unsafe fn textWidth(textPtr: *const c_char) -> u16 {
    let w = c_chars(textPtr).fold(0u16, |w, c| w.wrapping_add(charWidth(c) as u16));
    w.saturating_sub(1)
}

pub unsafe fn textNWidth(textPtr: *const c_char, length: i32) -> u16 {
    let w = c_chars(textPtr).take(length.max(0) as usize).fold(0u16, |w, c| w.wrapping_add(charWidth(c) as u16));
    w.saturating_sub(1)
}

/// Tiny font (A..Z/a..z and 0..9; other chars leave a gap).
pub unsafe fn textOutTiny(xPos: i32, yPos: i32, str: *mut c_char, color: u32) {
    let mut dst = ft2_videoFrameBufferPtr().wrapping_offset(yPos as isize * SCREEN_W as isize + xPos as isize);
    for chr in c_chars(str) {
        let c = chr as u8;
        let index = match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'z' => c - b'a' + 10,
            b'A'..=b'Z' => c - b'A' + 10,
            _ => {
                dst = dst.wrapping_add(FONT3_CHAR_W);
                continue;
            }
        };

        draw_glyph(bmp.font3.add(index as usize * FONT3_CHAR_W), FONT3_WIDTH, dst, FONT3_CHAR_W, FONT3_CHAR_H, color);
        dst = dst.wrapping_add(FONT3_CHAR_W);
    }
}

pub unsafe fn textOutTinyOutline(xPos: i32, yPos: i32, str: *mut c_char) {
    let bg = pal(PAL_BCKGRND);
    let fg = pal(PAL_FORGRND);

    textOutTiny(xPos - 1, yPos, str, bg);
    textOutTiny(xPos, yPos - 1, str, bg);
    textOutTiny(xPos + 1, yPos, str, bg);
    textOutTiny(xPos, yPos + 1, str, bg);

    textOutTiny(xPos, yPos, str, fg);
}

pub unsafe fn charOut(xPos: u16, yPos: u16, paletteIndex: u8, chr: c_char) {
    let Some(g) = glyph(chr) else { return };
    let src = bmp.font1.add(g * FONT1_CHAR_W);
    draw_glyph(src, FONT1_WIDTH, pixel_ptr(xPos as usize, yPos as usize), FONT1_CHAR_W, FONT1_CHAR_H, pal(paletteIndex));
}

/// Opaque char (background color behind the glyph), 7 pixels wide.
pub unsafe fn charOutBg(xPos: u16, yPos: u16, fgPalette: u8, bgPalette: u8, chr: c_char) {
    let Some(g) = glyph(chr) else { return };
    let (fg, bg) = (pal(fgPalette), pal(bgPalette));
    let mut src = bmp.font1.add(g * FONT1_CHAR_W);
    let mut dst = pixel_ptr(xPos as usize, yPos as usize);

    for _ in 0..FONT1_CHAR_H {
        for x in 0..FONT1_CHAR_W - 1 {
            *dst.add(x) = if *src.add(x) != 0 { fg } else { bg };
        }
        src = src.add(FONT1_WIDTH);
        dst = dst.wrapping_add(SCREEN_W);
    }
}

pub unsafe fn charOutOutlined(x: u16, y: u16, paletteIndex: u8, chr: c_char) {
    charOut(x.wrapping_sub(1), y, PAL_BCKGRND, chr);
    charOut(x.wrapping_add(1), y, PAL_BCKGRND, chr);
    charOut(x, y.wrapping_sub(1), PAL_BCKGRND, chr);
    charOut(x, y.wrapping_add(1), PAL_BCKGRND, chr);

    charOut(x, y, paletteIndex, chr);
}

/// Draws a glyph with a drop shadow one pixel down-right (shadow first, per pixel).
unsafe fn glyph_shadow(src: *const u8, src_pitch: usize, dst: *mut u32, w: usize, h: usize, c1: u32, c2: u32) {
    let (mut src, mut d1) = (src, dst);
    let mut d2 = dst.wrapping_add(SCREEN_W + 1);
    for _ in 0..h {
        for x in 0..w {
            if *src.add(x) != 0 {
                *d2.add(x) = c2;
                *d1.add(x) = c1;
            }
        }
        src = src.add(src_pitch);
        d1 = d1.wrapping_add(SCREEN_W);
        d2 = d2.wrapping_add(SCREEN_W);
    }
}

pub unsafe fn charOutShadow(xPos: u16, yPos: u16, paletteIndex: u8, shadowPaletteIndex: u8, chr: c_char) {
    let Some(g) = glyph(chr) else { return };
    glyph_shadow(
        bmp.font1.add(g * FONT1_CHAR_W),
        FONT1_WIDTH,
        pixel_ptr(xPos as usize, yPos as usize),
        FONT1_CHAR_W,
        FONT1_CHAR_H,
        pal(paletteIndex),
        pal(shadowPaletteIndex),
    );
}

pub unsafe fn charOutClipX(xPos: u16, yPos: u16, paletteIndex: u8, chr: c_char, clipX: u16) {
    if xPos > clipX {
        return;
    }
    let Some(g) = glyph(chr) else { return };

    let mut width = FONT1_CHAR_W as i32;
    if xPos as i32 + width > clipX as i32 {
        width = FONT1_CHAR_W as i32 - ((xPos as i32 + width) - clipX as i32);
    }

    let src = bmp.font1.add(g * FONT1_CHAR_W);
    draw_glyph(src, FONT1_WIDTH, pixel_ptr(xPos as usize, yPos as usize), width.max(0) as usize, FONT1_CHAR_H, pal(paletteIndex));
}

pub unsafe fn bigCharOut(xPos: u16, yPos: u16, paletteIndex: u8, chr: c_char) {
    let Some(g) = glyph(chr) else { return };
    let src = bmp.font2.add(g * FONT2_CHAR_W);
    draw_glyph(src, FONT2_WIDTH, pixel_ptr(xPos as usize, yPos as usize), FONT2_CHAR_W, FONT2_CHAR_H, pal(paletteIndex));
}

unsafe fn big_char_out_shadow(xPos: u16, yPos: u16, paletteIndex: u8, shadowPaletteIndex: u8, chr: c_char) {
    let Some(g) = glyph(chr) else { return };
    glyph_shadow(
        bmp.font2.add(g * FONT2_CHAR_W),
        FONT2_WIDTH,
        pixel_ptr(xPos as usize, yPos as usize),
        FONT2_CHAR_W,
        FONT2_CHAR_H,
        pal(paletteIndex),
        pal(shadowPaletteIndex),
    );
}

pub unsafe fn textOut(x: u16, y: u16, paletteIndex: u8, textPtr: *const c_char) {
    let mut cx = x;
    for c in c_chars(textPtr) {
        charOut(cx, y, paletteIndex, c);
        cx = cx.wrapping_add(charWidth(c) as u16);
    }
}

/// Fixed width (7 pixels per char), opaque background.
pub unsafe fn textOutFixed(x: u16, y: u16, fgPaltete: u8, bgPalette: u8, textPtr: *const c_char) {
    let mut cx = x;
    for c in c_chars(textPtr) {
        charOutBg(cx, y, fgPaltete, bgPalette, c);
        cx = cx.wrapping_add(FONT1_CHAR_W as u16 - 1);
    }
}

pub unsafe fn textOutShadow(x: u16, y: u16, paletteIndex: u8, shadowPaletteIndex: u8, textPtr: *const c_char) {
    let mut cx = x;
    for c in c_chars(textPtr) {
        charOutShadow(cx, y, paletteIndex, shadowPaletteIndex, c);
        cx = cx.wrapping_add(charWidth(c) as u16);
    }
}

pub unsafe fn bigTextOut(x: u16, y: u16, paletteIndex: u8, textPtr: *const c_char) {
    let mut cx = x;
    for c in c_chars(textPtr) {
        bigCharOut(cx, y, paletteIndex, c);
        cx = cx.wrapping_add(charWidth16(c) as u16);
    }
}

pub unsafe fn bigTextOutShadow(x: u16, y: u16, paletteIndex: u8, shadowPaletteIndex: u8, textPtr: *const c_char) {
    let mut cx = x;
    for c in c_chars(textPtr) {
        big_char_out_shadow(cx, y, paletteIndex, shadowPaletteIndex, c);
        cx = cx.wrapping_add(charWidth16(c) as u16);
    }
}

pub unsafe fn textOutClipX(x: u16, y: u16, paletteIndex: u8, textPtr: *const c_char, clipX: u16) {
    let mut cx = x;
    for c in c_chars(textPtr) {
        charOutClipX(cx, y, paletteIndex, c, clipX);

        cx = cx.wrapping_add(charWidth(c) as u16);
        if cx >= clipX {
            break;
        }
    }
}

/// Hex digits, most significant first.
unsafe fn hex_digits(xPos: u16, yPos: u16, val: u32, numDigits: u8, mut put: impl FnMut(*mut u32, bool)) {
    let mut dst = pixel_ptr(xPos as usize, yPos as usize);
    for i in (0..numDigits as i32).rev() {
        let digit = (val.wrapping_shr((i * 4) as u32) & 15) as usize;
        let mut src = bmp.font6.add(digit * FONT6_CHAR_W);

        for _ in 0..FONT6_CHAR_H {
            for x in 0..FONT6_CHAR_W {
                put(dst.add(x), *src.add(x) != 0);
            }
            src = src.add(FONT6_WIDTH);
            dst = dst.wrapping_add(SCREEN_W);
        }

        dst = dst.wrapping_sub(SCREEN_W * FONT6_CHAR_H - FONT6_CHAR_W); // xpos += FONT6_CHAR_W
    }
}

pub unsafe fn hexOut(xPos: u16, yPos: u16, paletteIndex: u8, val: u32, numDigits: u8) {
    let c = pal(paletteIndex);
    hex_digits(xPos, yPos, val, numDigits, |p, set| {
        if set {
            *p = c;
        }
    });
}

pub unsafe fn hexOutBg(xPos: u16, yPos: u16, fgPalette: u8, bgPalette: u8, val: u32, numDigits: u8) {
    let (fg, bg) = (pal(fgPalette), pal(bgPalette));
    hex_digits(xPos, yPos, val, numDigits, |p, set| *p = if set { fg } else { bg });
}

pub unsafe fn hexOutShadow(xPos: u16, yPos: u16, paletteIndex: u8, shadowPaletteIndex: u8, val: u32, numDigits: u8) {
    hexOut(xPos.wrapping_add(1), yPos.wrapping_add(1), shadowPaletteIndex, val, numDigits);
    hexOut(xPos, yPos, paletteIndex, val, numDigits);
}

// FILL ROUTINES

pub unsafe fn clearRect(xPos: u16, yPos: u16, w: u16, h: u16) {
    let mut dst = pixel_ptr(xPos as usize, yPos as usize);
    for _ in 0..h {
        std::ptr::write_bytes(dst, 0, w as usize);
        dst = dst.wrapping_add(SCREEN_W);
    }
}

pub unsafe fn fillRect(xPos: u16, yPos: u16, w: u16, h: u16, paletteIndex: u8) {
    let c = pal(paletteIndex);
    let mut dst = pixel_ptr(xPos as usize, yPos as usize);
    for _ in 0..h {
        for x in 0..w as usize {
            *dst.add(x) = c;
        }
        dst = dst.wrapping_add(SCREEN_W);
    }
}

/// 32-bit RGB blit; 0x00FF00 is transparent.
pub unsafe fn blit32(xPos: u16, yPos: u16, srcPtr: *const u32, w: u16, h: u16) {
    let (mut src, mut dst) = (srcPtr, pixel_ptr(xPos as usize, yPos as usize));
    for _ in 0..h {
        for x in 0..w as usize {
            let p = *src.add(x);
            if p != 0x00FF00 {
                *dst.add(x) = p | 0xFF000000; // most significant 8 bits = palette number. 0xFF because no true palette
            }
        }
        src = src.add(w as usize);
        dst = dst.wrapping_add(SCREEN_W);
    }
}

/// Palette-indexed blit of the first `clip_w` columns; `transparent`: skip PAL_TRANSPR.
#[inline(always)]
unsafe fn blit_pal(xPos: u16, yPos: u16, srcPtr: *const u8, w: u16, h: u16, clip_w: u16, transparent: bool) {
    let palette = ft2_videoPalettePtr();
    let (mut src, mut dst) = (srcPtr, pixel_ptr(xPos as usize, yPos as usize));
    for _ in 0..h {
        for x in 0..clip_w as usize {
            let p = *src.add(x);
            if !transparent || p != PAL_TRANSPR {
                *dst.add(x) = *palette.add(p as usize);
            }
        }
        src = src.add(w as usize);
        dst = dst.wrapping_add(SCREEN_W);
    }
}

pub unsafe fn blit(xPos: u16, yPos: u16, srcPtr: *const u8, w: u16, h: u16) {
    blit_pal(xPos, yPos, srcPtr, w, h, w, true);
}

pub unsafe fn blitClipX(xPos: u16, yPos: u16, srcPtr: *const u8, w: u16, h: u16, clipX: u16) {
    blit_pal(xPos, yPos, srcPtr, w, h, clipX.min(w), true);
}

/// No transparency/colorkey.
pub unsafe fn blitFast(xPos: u16, yPos: u16, srcPtr: *const u8, w: u16, h: u16) {
    blit_pal(xPos, yPos, srcPtr, w, h, w, false);
}

/// No transparency/colorkey.
pub unsafe fn blitFastClipX(xPos: u16, yPos: u16, srcPtr: *const u8, w: u16, h: u16, clipX: u16) {
    blit_pal(xPos, yPos, srcPtr, w, h, clipX.min(w), false);
}

// LINE ROUTINES

pub unsafe fn hLine(x: u16, y: u16, w: u16, paletteIndex: u8) {
    let c = pal(paletteIndex);
    let dst = pixel_ptr(x as usize, y as usize);
    for i in 0..w as usize {
        *dst.add(i) = c;
    }
}

pub unsafe fn vLine(x: u16, y: u16, h: u16, paletteIndex: u8) {
    let c = pal(paletteIndex);
    let mut dst = pixel_ptr(x as usize, y as usize);
    for _ in 0..h {
        *dst = c;
        dst = dst.wrapping_add(SCREEN_W);
    }
}

pub unsafe fn hLineDouble(x: u16, y: u16, w: u16, paletteIndex: u8) {
    hLine(x, y, w, paletteIndex);
    hLine(x, y.wrapping_add(1), w, paletteIndex);
}

pub unsafe fn vLineDouble(x: u16, y: u16, h: u16, paletteIndex: u8) {
    vLine(x, y, h, paletteIndex);
    vLine(x.wrapping_add(1), y, h, paletteIndex);
}

/// FT2's 3D frames: type 1 raised (desktop color fill), type 2 sunken (cleared).
pub unsafe fn drawFramework(x: u16, y: u16, w: u16, h: u16, type_: u8) {
    let (w, h) = (w.wrapping_sub(1), h.wrapping_sub(1));

    if type_ == FRAMEWORK_TYPE1 {
        // top left corner
        hLine(x, y, w, PAL_DSKTOP1);
        vLine(x, y.wrapping_add(1), h.wrapping_sub(1), PAL_DSKTOP1);

        // bottom right corner
        hLine(x, y.wrapping_add(h), w, PAL_DSKTOP2);
        vLine(x.wrapping_add(w), y, h.wrapping_add(1), PAL_DSKTOP2);

        // fill background
        fillRect(x.wrapping_add(1), y.wrapping_add(1), w.wrapping_sub(1), h.wrapping_sub(1), PAL_DESKTOP);
    } else {
        // top left corner
        hLine(x, y, w.wrapping_add(1), PAL_DSKTOP2);
        vLine(x, y.wrapping_add(1), h, PAL_DSKTOP2);

        // bottom right corner
        hLine(x.wrapping_add(1), y.wrapping_add(h), w, PAL_DSKTOP1);
        vLine(x.wrapping_add(w), y.wrapping_add(1), h.wrapping_sub(1), PAL_DSKTOP1);

        // clear background
        clearRect(x.wrapping_add(1), y.wrapping_add(1), w.wrapping_sub(1), h.wrapping_sub(1));
    }
}
