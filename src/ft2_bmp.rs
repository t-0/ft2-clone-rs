//! GUI bitmap unpacking (port of `ft2_bmp.c`).
//!
//! The embedded BMPs (`gfxdata`) are RLE4/RLE8 compressed. At startup each is
//! unpacked into one of three forms the drawing code uses:
//! - 1 byte per pixel, 0/1 (fonts and button glyphs),
//! - 1 byte per pixel, an FT2 palette index (`PAL_TRANSPR` = transparent),
//! - 32-bit RGB (the about-screen logo).
//!
//! `bmp` keeps its C name and layout (checked by `ft2_layout`); the buffers
//! are malloc'd since C code reads them directly.

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ffi::c_void;
use std::ptr::null_mut;

use crate::gfxdata::*;
use crate::widgets::sysreqs::showErrorMsg;

/// palette entry for transparency (`PAL_TRANSPR`)
pub const PAL_TRANSPR: u8 = 127;

const COMP_RLE8: u32 = 1;
const COMP_RLE4: u32 = 2;

/// `bmp_t`
#[repr(C)]
pub struct Bmp {
    pub buttonGfx: *mut u8,
    pub font1: *mut u8,
    pub font2: *mut u8,
    pub font3: *mut u8,
    pub font4: *mut u8,
    pub font6: *mut u8,
    pub font7: *mut u8,
    pub font8: *mut u8,
    pub ft2LogoBadges: *mut u8,
    pub ft2ByBadges: *mut u8,
    pub radiobuttonGfx: *mut u8,
    pub checkboxGfx: *mut u8,
    pub midiLogo: *mut u8,
    pub nibblesLogo: *mut u8,
    pub nibblesStages: *mut u8,
    pub loopPins: *mut u8,
    pub mouseCursors: *mut u8,
    pub mouseCursorBusyClock: *mut u8,
    pub mouseCursorBusyGlass: *mut u8,
    pub whitePianoKeys: *mut u8,
    pub blackPianoKeys: *mut u8,
    pub vibratoWaveforms: *mut u8,
    pub scopeRec: *mut u8,
    pub scopeMute: *mut u8,
    pub ft2AboutLogo: *mut u32,
}

#[no_mangle]
pub static mut bmp: Bmp = unsafe { std::mem::zeroed() };

extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(p: *mut c_void);
}

/// If a color matches this table, its position is the FT2 palette index.
/// (0xC0FFEE = spacers; the last value is the loop pin line.)
const BMP_CUSTOM_PALETTE: [u32; 17] = [
    0x000000, 0x5397FF, 0x000067, 0x4BFFFF, 0xAB7787, 0xFFFFFF, 0x7F7F7F, 0xABCDEF, 0x733747, 0xF7CBDB, 0x434343,
    0xD3D3D3, 0xFFFF00, 0xC0FFEE, 0xC0FFEE, 0xC0FFEE, 0xFF0000,
];

fn get_ft2_pal_nr_from_pixel(pixel32: u32) -> u8 {
    BMP_CUSTOM_PALETTE.iter().position(|&c| c == pixel32).map_or(PAL_TRANSPR, |i| i as u8)
}

/// The BMP header fields the decoder needs (packed `bmpHeader_t`).
struct Header {
    off_bits: usize,
    width: i32,
    height: i32,
    compression: u32,
    pal_entries: i32,
}

fn header(src: &[u8]) -> Header {
    let le32 = |o: usize| u32::from_le_bytes([src[o], src[o + 1], src[o + 2], src[o + 3]]);
    let bit_count = u16::from_le_bytes([src[28], src[29]]);
    let clr_used = le32(46) as i32;
    Header {
        off_bits: le32(10) as usize,
        width: le32(18) as i32,
        height: le32(22) as i32,
        compression: le32(30),
        pal_entries: if clr_used == 0 { 1 << bit_count } else { clr_used },
    }
}

/// The palette's colors as 0xRRGGBB.
fn palette(src: &[u8], entries: i32) -> Vec<u32> {
    (0..entries.max(0) as usize)
        .map(|i| {
            let p = &src[0x36 + i * 4..];
            ((p[2] as u32) << 16) | ((p[1] as u32) << 8) | p[0] as u32
        })
        .collect()
}

/// Generic RLE4/RLE8 decoder, writing `T` pixels mapped from palette indices
/// by `map`. Follows the C exactly (bottom-up rows; delta, absolute and
/// encoded runs; RLE4 runs never write past the line end).
unsafe fn decode_rle<T: Copy>(src: &[u8], h: &Header, map: impl Fn(u8) -> T) -> *mut T {
    let (w, hgt) = (h.width, h.height);
    let n = (w as i64 * hgt as i64).max(0) as usize;
    let out = malloc(n * std::mem::size_of::<T>()) as *mut T;
    if out.is_null() {
        return out;
    }

    // pre-fill image with first palette color
    let fill = map(0);
    for i in 0..n {
        *out.add(i) = fill;
    }

    let rle8 = h.compression == COMP_RLE8;
    let line_end = w;
    let mut s = h.off_bits;
    let mut next = || {
        let b = src[s];
        s += 1;
        b
    };
    let row = |y: i32| out.wrapping_offset(y as isize * w as isize);
    let (mut x, mut y): (i32, i32) = (0, hgt - 1);

    loop {
        let byte = next() as i32;
        if byte == 0 {
            // escape control
            let byte = next() as i32;
            if byte == 0 {
                // end of line
                x = 0;
                y -= 1;
            } else if byte == 1 {
                break; // end of bitmap
            } else if byte == 2 {
                // add to x/y position
                x += next() as i32;
                y -= next() as i32;
            } else if rle8 {
                // absolute bytes
                let dst = row(y);
                for _ in 0..byte {
                    *dst.wrapping_offset(x as isize) = map(next());
                    x += 1;
                }
                if byte & 1 != 0 {
                    next();
                }
            } else {
                let dst = row(y);
                for _ in 0..(byte >> 1) {
                    let pal_idx = next();
                    *dst.wrapping_offset(x as isize) = map(pal_idx >> 4);
                    x += 1;
                    if x < line_end {
                        *dst.wrapping_offset(x as isize) = map(pal_idx & 0xF);
                        x += 1;
                    }
                }
                if ((byte + 1) >> 1) & 1 != 0 {
                    next();
                }
            }
        } else {
            // encoded run
            let pal_idx = next();
            let dst = row(y);
            if rle8 {
                let color = map(pal_idx);
                for _ in 0..byte {
                    *dst.wrapping_offset(x as isize) = color;
                    x += 1;
                }
            } else {
                let (c1, c2) = (map(pal_idx >> 4), map(pal_idx & 0x0F));
                for _ in 0..(byte >> 1) {
                    *dst.wrapping_offset(x as isize) = c1;
                    x += 1;
                    if x < line_end {
                        *dst.wrapping_offset(x as isize) = c2;
                        x += 1;
                    }
                }
            }
        }
    }

    out
}

/// RLE4/RLE8 -> 32-bit RGB.
unsafe fn load_bmp_to_32bit(src: &[u8]) -> *mut u32 {
    let h = header(src);
    if h.compression == 0 || h.pal_entries > 256 {
        return null_mut(); // COMP_RGB isn't supported
    }
    let mut pal = palette(src, h.pal_entries);
    pal.resize(256, 0);
    decode_rle(src, &h, |i| pal[i as usize])
}

/// RLE4 -> 1 byte per pixel, 0 (black) or 1 (anything else).
unsafe fn load_bmp_to_1bit(src: &[u8]) -> *mut u8 {
    let h = header(src);
    if h.compression != COMP_RLE4 || h.pal_entries > 16 {
        return null_mut();
    }
    let mut pal: Vec<u8> = palette(src, h.pal_entries).iter().map(|&c| (c != 0) as u8).collect();
    pal.resize(16, 0);
    decode_rle(src, &h, |i| pal[i as usize])
}

/// RLE4 -> 1 byte per pixel FT2 palette index.
unsafe fn load_bmp_to_4bit_pal(src: &[u8]) -> *mut u8 {
    let h = header(src);
    if h.compression != COMP_RLE4 || h.pal_entries > 16 {
        return null_mut();
    }
    let mut pal: Vec<u8> = palette(src, h.pal_entries).iter().map(|&c| get_ft2_pal_nr_from_pixel(c)).collect();
    pal.resize(16, get_ft2_pal_nr_from_pixel(0));
    decode_rle(src, &h, |i| pal[i as usize])
}

#[no_mangle]
pub unsafe extern "C" fn loadBMPs() -> bool {
    bmp = std::mem::zeroed();

    bmp.ft2AboutLogo = load_bmp_to_32bit(&ft2AboutLogoBMP);
    bmp.buttonGfx = load_bmp_to_1bit(&buttonGfxBMP);
    bmp.font1 = load_bmp_to_1bit(&font1BMP);
    bmp.font2 = load_bmp_to_1bit(&font2BMP);
    bmp.font3 = load_bmp_to_1bit(&font3BMP);
    bmp.font4 = load_bmp_to_1bit(&font4BMP);
    bmp.font6 = load_bmp_to_1bit(&font6BMP);
    bmp.font7 = load_bmp_to_1bit(&font7BMP);
    bmp.font8 = load_bmp_to_1bit(&font8BMP);
    bmp.ft2LogoBadges = load_bmp_to_4bit_pal(&ft2LogoBadgesBMP);
    bmp.ft2ByBadges = load_bmp_to_4bit_pal(&ft2ByBadgesBMP);
    bmp.midiLogo = load_bmp_to_4bit_pal(&midiLogoBMP);
    bmp.nibblesLogo = load_bmp_to_4bit_pal(&nibblesLogoBMP);
    bmp.nibblesStages = load_bmp_to_4bit_pal(&nibblesStagesBMP);
    bmp.loopPins = load_bmp_to_4bit_pal(&loopPinsBMP);
    bmp.mouseCursors = load_bmp_to_4bit_pal(&mouseCursorsBMP);
    bmp.mouseCursorBusyClock = load_bmp_to_4bit_pal(&mouseCursorBusyClockBMP);
    bmp.mouseCursorBusyGlass = load_bmp_to_4bit_pal(&mouseCursorBusyGlassBMP);
    bmp.whitePianoKeys = load_bmp_to_4bit_pal(&whitePianoKeysBMP);
    bmp.blackPianoKeys = load_bmp_to_4bit_pal(&blackPianoKeysBMP);
    bmp.vibratoWaveforms = load_bmp_to_4bit_pal(&vibratoWaveformsBMP);
    bmp.scopeRec = load_bmp_to_4bit_pal(&scopeRecBMP);
    bmp.scopeMute = load_bmp_to_4bit_pal(&scopeMuteBMP);
    bmp.radiobuttonGfx = load_bmp_to_4bit_pal(&radiobuttonGfxBMP);
    bmp.checkboxGfx = load_bmp_to_4bit_pal(&checkboxGfxBMP);

    let u8_ptrs = [
        bmp.buttonGfx, bmp.font1, bmp.font2, bmp.font3, bmp.font4, bmp.font6, bmp.font7, bmp.font8, bmp.ft2LogoBadges,
        bmp.ft2ByBadges, bmp.midiLogo, bmp.nibblesLogo, bmp.nibblesStages, bmp.loopPins, bmp.mouseCursors,
        bmp.mouseCursorBusyClock, bmp.mouseCursorBusyGlass, bmp.whitePianoKeys, bmp.blackPianoKeys,
        bmp.vibratoWaveforms, bmp.scopeRec, bmp.scopeMute, bmp.radiobuttonGfx, bmp.checkboxGfx,
    ];
    if bmp.ft2AboutLogo.is_null() || u8_ptrs.iter().any(|p| p.is_null()) {
        showErrorMsg(c"Not enough memory!");
        return false;
    }

    true
}

#[no_mangle]
pub unsafe extern "C" fn freeBMPs() {
    let free_ptr = |p: &mut *mut u8| {
        if !p.is_null() {
            free(*p as *mut c_void);
            *p = null_mut();
        }
    };
    free_ptr(&mut bmp.buttonGfx);
    free_ptr(&mut bmp.font1);
    free_ptr(&mut bmp.font2);
    free_ptr(&mut bmp.font3);
    free_ptr(&mut bmp.font4);
    free_ptr(&mut bmp.font6);
    free_ptr(&mut bmp.font7);
    free_ptr(&mut bmp.font8);
    free_ptr(&mut bmp.ft2LogoBadges);
    free_ptr(&mut bmp.ft2ByBadges);
    free_ptr(&mut bmp.midiLogo);
    free_ptr(&mut bmp.nibblesLogo);
    free_ptr(&mut bmp.nibblesStages);
    free_ptr(&mut bmp.loopPins);
    free_ptr(&mut bmp.mouseCursors);
    free_ptr(&mut bmp.mouseCursorBusyClock);
    free_ptr(&mut bmp.mouseCursorBusyGlass);
    free_ptr(&mut bmp.whitePianoKeys);
    free_ptr(&mut bmp.blackPianoKeys);
    free_ptr(&mut bmp.vibratoWaveforms);
    free_ptr(&mut bmp.scopeRec);
    free_ptr(&mut bmp.scopeMute);
    free_ptr(&mut bmp.radiobuttonGfx);
    free_ptr(&mut bmp.checkboxGfx);
    if !bmp.ft2AboutLogo.is_null() {
        free(bmp.ft2AboutLogo as *mut c_void);
        bmp.ft2AboutLogo = null_mut();
    }
}

/// Decoded buffer sizes in pixels (for tests).
#[cfg(all(test, ft2_ref_draw))]
pub(crate) fn image_size(src: &[u8]) -> usize {
    let h = header(src);
    (h.width as i64 * h.height as i64) as usize
}
