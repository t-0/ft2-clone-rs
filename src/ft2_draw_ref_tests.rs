//! Differential test: BMP unpacking and the drawing primitives against the
//! original C (`ft2_bmp.c`, `ft2_gui.c`). Only built when FT2_REF_DIR holds
//! the pre-port copies (see build.rs and PORTING.md).

#![allow(static_mut_refs, non_upper_case_globals)]

use std::ffi::c_char;

use crate::ft2_bmp::*;
use crate::ft2_draw::*;
use crate::gfxdata::*;

const FB_LEN: usize = SCREEN_W * SCREEN_H;

extern "C" {
    static mut ref_bmp: Bmp;
    fn ref_loadBMPs() -> bool;

    fn ref_charWidth(ch: c_char) -> u8;
    fn ref_charWidth16(ch: c_char) -> u8;
    fn ref_textWidth(t: *const c_char) -> u16;
    fn ref_textNWidth(t: *const c_char, length: i32) -> u16;
    fn ref_textWidth16(t: *const c_char) -> u16;
    fn ref_textOutTiny(x: i32, y: i32, s: *mut c_char, color: u32);
    fn ref_textOutTinyOutline(x: i32, y: i32, s: *mut c_char);
    fn ref_charOut(x: u16, y: u16, p: u8, c: c_char);
    fn ref_charOutBg(x: u16, y: u16, fg: u8, bg: u8, c: c_char);
    fn ref_charOutOutlined(x: u16, y: u16, p: u8, c: c_char);
    fn ref_charOutShadow(x: u16, y: u16, p: u8, sp: u8, c: c_char);
    fn ref_charOutClipX(x: u16, y: u16, p: u8, c: c_char, clip: u16);
    fn ref_bigCharOut(x: u16, y: u16, p: u8, c: c_char);
    fn ref_textOut(x: u16, y: u16, p: u8, t: *const c_char);
    fn ref_textOutFixed(x: u16, y: u16, fg: u8, bg: u8, t: *const c_char);
    fn ref_textOutShadow(x: u16, y: u16, p: u8, sp: u8, t: *const c_char);
    fn ref_bigTextOut(x: u16, y: u16, p: u8, t: *const c_char);
    fn ref_bigTextOutShadow(x: u16, y: u16, p: u8, sp: u8, t: *const c_char);
    fn ref_textOutClipX(x: u16, y: u16, p: u8, t: *const c_char, clip: u16);
    fn ref_hexOut(x: u16, y: u16, p: u8, val: u32, digits: u8);
    fn ref_hexOutBg(x: u16, y: u16, fg: u8, bg: u8, val: u32, digits: u8);
    fn ref_hexOutShadow(x: u16, y: u16, p: u8, sp: u8, val: u32, digits: u8);
    fn ref_clearRect(x: u16, y: u16, w: u16, h: u16);
    fn ref_fillRect(x: u16, y: u16, w: u16, h: u16, p: u8);
    fn ref_blit32(x: u16, y: u16, src: *const u32, w: u16, h: u16);
    fn ref_blit(x: u16, y: u16, src: *const u8, w: u16, h: u16);
    fn ref_blitClipX(x: u16, y: u16, src: *const u8, w: u16, h: u16, clip: u16);
    fn ref_blitFast(x: u16, y: u16, src: *const u8, w: u16, h: u16);
    fn ref_blitFastClipX(x: u16, y: u16, src: *const u8, w: u16, h: u16, clip: u16);
    fn ref_hLine(x: u16, y: u16, w: u16, p: u8);
    fn ref_vLine(x: u16, y: u16, h: u16, p: u8);
    fn ref_hLineDouble(x: u16, y: u16, w: u16, p: u8);
    fn ref_vLineDouble(x: u16, y: u16, h: u16, p: u8);
    fn ref_line(x1: i16, x2: i16, y1: i16, y2: i16, p: u8);
    fn ref_drawFramework(x: u16, y: u16, w: u16, h: u16, t: u8);

    fn ft2_testSetFrameBuffer(fb: *mut u32);
    fn ft2_testSetPaletteColor(idx: u8, color: u32);
}

/// xorshift64*, deterministic
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

/// (name, rust buffer, C buffer, bytes)
unsafe fn decoded() -> Vec<(&'static str, *const u8, *const u8, usize)> {
    macro_rules! img {
        ($f:ident, $src:ident) => {
            (stringify!($f), bmp.$f as *const u8, ref_bmp.$f as *const u8, image_size(&$src))
        };
    }
    vec![
        img!(buttonGfx, buttonGfxBMP),
        img!(font1, font1BMP),
        img!(font2, font2BMP),
        img!(font3, font3BMP),
        img!(font4, font4BMP),
        img!(font6, font6BMP),
        img!(font7, font7BMP),
        img!(font8, font8BMP),
        img!(ft2LogoBadges, ft2LogoBadgesBMP),
        img!(ft2ByBadges, ft2ByBadgesBMP),
        img!(radiobuttonGfx, radiobuttonGfxBMP),
        img!(checkboxGfx, checkboxGfxBMP),
        img!(midiLogo, midiLogoBMP),
        img!(nibblesLogo, nibblesLogoBMP),
        img!(nibblesStages, nibblesStagesBMP),
        img!(loopPins, loopPinsBMP),
        img!(mouseCursors, mouseCursorsBMP),
        img!(mouseCursorBusyClock, mouseCursorBusyClockBMP),
        img!(mouseCursorBusyGlass, mouseCursorBusyGlassBMP),
        img!(whitePianoKeys, whitePianoKeysBMP),
        img!(blackPianoKeys, blackPianoKeysBMP),
        img!(vibratoWaveforms, vibratoWaveformsBMP),
        img!(scopeRec, scopeRecBMP),
        img!(scopeMute, scopeMuteBMP),
        ("ft2AboutLogo", bmp.ft2AboutLogo as *const u8, ref_bmp.ft2AboutLogo as *const u8, image_size(&ft2AboutLogoBMP) * 4),
    ]
}

#[test]
fn bmp_decoding_matches_c() {
    let _g = crate::test_support::lock_globals();
    unsafe {
        assert!(loadBMPs());
        assert!(ref_loadBMPs());
        for (name, a, b, n) in decoded() {
            let (a, b) = (std::slice::from_raw_parts(a, n), std::slice::from_raw_parts(b, n));
            assert!(a == b, "{name}: decoded image differs");
        }
    }
}

#[test]
fn drawing_matches_c() {
    let _g = crate::test_support::lock_globals();
    let mut rng = Rng(0xD8A3);
    let mut fa = vec![0u32; FB_LEN];
    let mut fb = vec![0u32; FB_LEN];
    let mut ops = 0;

    unsafe {
        assert!(loadBMPs());
        assert!(ref_loadBMPs());
        for i in 0..19u8 {
            ft2_testSetPaletteColor(i, (rng.next() as u32) | 0x0101_0101);
        }

        // a sprite of each kind to blit: (rust ptr, C ptr, w, h)
        let sprites = [
            (bmp.scopeMute, ref_bmp.scopeMute, 162u16, 27u16),
            (bmp.loopPins, ref_bmp.loopPins, 16, 40),
            (bmp.whitePianoKeys, ref_bmp.whitePianoKeys, 11, 46),
            (bmp.nibblesLogo, ref_bmp.nibblesLogo, 59, 51),
        ];

        for round in 0..20000 {
            // random C string (any byte value but NUL)
            let len = rng.below(14) as usize;
            let mut s: Vec<c_char> = (0..len).map(|_| (1 + rng.below(255)) as u8 as c_char).collect();
            s.push(0);
            let sp = s.as_mut_ptr();

            let x = rng.below(SCREEN_W as u64 - 260) as u16 + 2;
            let y = rng.below(SCREEN_H as u64 - 60) as u16 + 2;
            let (p1, p2) = (rng.below(19) as u8, rng.below(19) as u8);
            let ch = (1 + rng.below(255)) as u8 as c_char;
            let clip = x + rng.below(120) as u16;
            let (w, h) = (2 + rng.below(250) as u16, 2 + rng.below(55) as u16);
            let val = rng.next() as u32;
            let digits = 1 + rng.below(8) as u8;
            let op = rng.below(31);

            // width functions return values
            assert_eq!(charWidth(ch), ref_charWidth(ch));
            assert_eq!(charWidth16(ch), ref_charWidth16(ch));
            assert_eq!(textWidth(sp), ref_textWidth(sp));
            assert_eq!(textWidth16(sp), ref_textWidth16(sp));
            let n = rng.below(16) as i32 - 1;
            assert_eq!(textNWidth(sp, n), ref_textNWidth(sp, n));

            let (spr, rspr, sw, sh) = sprites[rng.below(4) as usize];
            let (logo_w, logo_h) = (541u16, 78u16); // ft2AboutLogo

            for (fbuf, rust) in [(&mut fa, true), (&mut fb, false)] {
                ft2_testSetFrameBuffer(fbuf.as_mut_ptr());
                macro_rules! call {
                    ($f:ident($($a:expr),*)) => {
                        if rust { $f($($a),*) } else { paste_ref!($f($($a),*)) }
                    };
                }
                macro_rules! paste_ref {
                    (charOut($($a:expr),*)) => { ref_charOut($($a),*) };
                    (charOutBg($($a:expr),*)) => { ref_charOutBg($($a),*) };
                    (charOutOutlined($($a:expr),*)) => { ref_charOutOutlined($($a),*) };
                    (charOutShadow($($a:expr),*)) => { ref_charOutShadow($($a),*) };
                    (charOutClipX($($a:expr),*)) => { ref_charOutClipX($($a),*) };
                    (bigCharOut($($a:expr),*)) => { ref_bigCharOut($($a),*) };
                    (textOut($($a:expr),*)) => { ref_textOut($($a),*) };
                    (textOutFixed($($a:expr),*)) => { ref_textOutFixed($($a),*) };
                    (textOutShadow($($a:expr),*)) => { ref_textOutShadow($($a),*) };
                    (bigTextOut($($a:expr),*)) => { ref_bigTextOut($($a),*) };
                    (bigTextOutShadow($($a:expr),*)) => { ref_bigTextOutShadow($($a),*) };
                    (textOutClipX($($a:expr),*)) => { ref_textOutClipX($($a),*) };
                    (textOutTiny($($a:expr),*)) => { ref_textOutTiny($($a),*) };
                    (textOutTinyOutline($($a:expr),*)) => { ref_textOutTinyOutline($($a),*) };
                    (hexOut($($a:expr),*)) => { ref_hexOut($($a),*) };
                    (hexOutBg($($a:expr),*)) => { ref_hexOutBg($($a),*) };
                    (hexOutShadow($($a:expr),*)) => { ref_hexOutShadow($($a),*) };
                    (clearRect($($a:expr),*)) => { ref_clearRect($($a),*) };
                    (fillRect($($a:expr),*)) => { ref_fillRect($($a),*) };
                    (hLine($($a:expr),*)) => { ref_hLine($($a),*) };
                    (vLine($($a:expr),*)) => { ref_vLine($($a),*) };
                    (hLineDouble($($a:expr),*)) => { ref_hLineDouble($($a),*) };
                    (vLineDouble($($a:expr),*)) => { ref_vLineDouble($($a),*) };
                    (line($($a:expr),*)) => { ref_line($($a),*) };
                    (drawFramework($($a:expr),*)) => { ref_drawFramework($($a),*) };
                }
                let (sprite, logo) = if rust { (spr, bmp.ft2AboutLogo) } else { (rspr, ref_bmp.ft2AboutLogo) };

                match op {
                    0 => call!(charOut(x, y, p1, ch)),
                    1 => call!(charOutBg(x, y, p1, p2, ch)),
                    2 => call!(charOutOutlined(x, y, p1, ch)),
                    3 => call!(charOutShadow(x, y, p1, p2, ch)),
                    4 => call!(charOutClipX(x, y, p1, ch, clip)),
                    5 => call!(bigCharOut(x, y, p1, ch)),
                    6 => call!(textOut(x, y, p1, sp)),
                    7 => call!(textOutFixed(x, y, p1, p2, sp)),
                    8 => call!(textOutShadow(x, y, p1, p2, sp)),
                    9 => call!(bigTextOut(x, y, p1, sp)),
                    10 => call!(bigTextOutShadow(x, y, p1, p2, sp)),
                    11 => call!(textOutClipX(x, y, p1, sp, clip)),
                    12 => call!(textOutTiny(x as i32, y as i32, sp, val)),
                    13 => call!(textOutTinyOutline(x as i32, y as i32, sp)),
                    14 => call!(hexOut(x, y, p1, val, digits)),
                    15 => call!(hexOutBg(x, y, p1, p2, val, digits)),
                    16 => call!(hexOutShadow(x, y, p1, p2, val, digits)),
                    17 => call!(clearRect(x, y, w, h)),
                    18 => call!(fillRect(x, y, w, h, p1)),
                    19 => call!(hLine(x, y, w, p1)),
                    20 => call!(vLine(x, y, h, p1)),
                    21 => call!(hLineDouble(x, y, w, p1)),
                    22 => call!(vLineDouble(x, y, h, p1)),
                    23 => {
                        let x2 = rng_x2(round, x);
                        let y2 = rng_y2(round, y);
                        call!(line(x as i16, x2, y as i16, y2, p1))
                    }
                    24 => call!(drawFramework(x, y, w, h, (round & 1) as u8)),
                    25 => if rust { blit(x, y, sprite, sw, sh) } else { ref_blit(x, y, sprite, sw, sh) },
                    26 => if rust { blitClipX(x, y, sprite, sw, sh, clip - x) } else { ref_blitClipX(x, y, sprite, sw, sh, clip - x) },
                    27 => if rust { blitFast(x, y, sprite, sw, sh) } else { ref_blitFast(x, y, sprite, sw, sh) },
                    28 => if rust { blitFastClipX(x, y, sprite, sw, sh, clip - x) } else { ref_blitFastClipX(x, y, sprite, sw, sh, clip - x) },
                    29 => {
                        let (lx, ly) = (x % 80 + 2, y % 300 + 2);
                        if rust { blit32(lx, ly, logo, logo_w, logo_h) } else { ref_blit32(lx, ly, logo, logo_w, logo_h) }
                    }
                    _ => call!(textOut(x, y, p1, sp)),
                }
            }
            ops += 1;

            if let Some(i) = (0..FB_LEN).find(|&i| fa[i] != fb[i]) {
                panic!("op {op} (round {round}): pixel ({}, {}) differs: {:#x} vs C {:#x}", i % SCREEN_W, i / SCREEN_W, fa[i], fb[i]);
            }
        }
        ft2_testSetFrameBuffer(std::ptr::null_mut());
    }
    let nonzero = fa.iter().filter(|&&p| p != 0).count();
    println!("drawing: {ops} random calls, framebuffers identical after each ({nonzero} pixels set at the end)");
    assert!(nonzero > 10_000);
}

/// Deterministic second line endpoints (inside the screen).
fn rng_x2(round: usize, x: u16) -> i16 {
    ((x as usize * 7 + round * 13) % (SCREEN_W - 4)) as i16 + 2
}
fn rng_y2(round: usize, y: u16) -> i16 {
    ((y as usize * 11 + round * 5) % (SCREEN_H - 4)) as i16 + 2
}
