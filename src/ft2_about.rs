//! The about screen (port of `ft2_about.c`): the FT2 logo and credits over
//! a rotating 3D starfield.

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, CStr};

use crate::ft2_pattern_ed::{exitPatternEditorExtended};
use crate::ft2_bmp::bmp;
use crate::ft2_draw::{blit32, drawFramework, textOut, textWidth, FRAMEWORK_TYPE1, PAL_FORGRND, SCREEN_W};
use crate::ft2_random::randoml;
use crate::ft2_structs::ui;
use crate::ft2_video::video;
use crate::widgets::gui::{hideTopScreen, showTopScreen, FRAMEWORK_TYPE2};
use crate::widgets::pushbuttons::{hidePushButton, showPushButton};

pub const PB_EXIT_ABOUT: u16 = 81;

const NUM_STARS: usize = 2048;
const STARSHINE_ALPHA_PERCENTAGE: u32 = 33;
const ABOUT_SCREEN_X: i32 = 3;
const ABOUT_SCREEN_Y: i32 = 3;
const ABOUT_SCREEN_W: i32 = 626;
const ABOUT_SCREEN_H: i32 = 167;
const ABOUT_LOGO_W: u16 = 541;
const ABOUT_LOGO_H: u16 = 78;
const BG_COLORKEY: u32 = 0xFF000000;
const STAR_PIXEL_ID: u32 = 0xFE000000;
const STAR_Z_SPEED: i16 = 3;
const RESTORE_SCREENS: bool = true;


#[derive(Clone, Copy)]
struct Vector {
    x: i16,
    y: i16,
    z: i16,
}

#[derive(Clone, Copy)]
struct Rotate {
    x: f32,
    y: f32,
    z: f32,
}

#[derive(Clone, Copy)]
struct Matrix {
    x: Vector,
    y: Vector,
    z: Vector,
}

const V0: Vector = Vector { x: 0, y: 0, z: 0 };

const customText0: &CStr = c"Original FT2 by Magnus \"Vogue\" H\x94gdahl & Fredrik \"Mr.H\" Huss";
const customText1: &CStr = c"Clone by Olav \"8bitbubsy\" S\x9brensen";
const customText2: &CStr = c"https://16-bits.org";
static mut customText3: [c_char; 128] = [0; 128];
static mut customText0X: i16 = 0;
static mut customText0Y: i16 = 0;
static mut customText1X: i16 = 0;
static mut customText1Y: i16 = 0;
static mut customText2X: i16 = 0;
static mut customText2Y: i16 = 0;
static mut customText3X: i16 = 0;
static mut customText3Y: i16 = 0;
static mut lastStarPos: [i32; NUM_STARS] = [0; NUM_STARS];
const starShineAlpha16: u16 = ((65535 * STARSHINE_ALPHA_PERCENTAGE) / 100) as u16;
static mut starPoints: [Vector; NUM_STARS] = [V0; NUM_STARS];
static mut starRotation: Rotate = Rotate { x: 0.0, y: 0.0, z: 0.0 };
static mut starMatrix: Matrix = Matrix { x: V0, y: V0, z: V0 };

#[inline]
unsafe fn fb(pos: usize) -> *mut u32 {
    video.frameBuffer.add(pos)
}

unsafe fn clearPixel(x: u32, y: u32) {
    if x >= (ABOUT_SCREEN_X + ABOUT_SCREEN_W) as u32 || y >= (ABOUT_SCREEN_Y + ABOUT_SCREEN_H) as u32 {
        return;
    }

    let p = fb((y as usize * SCREEN_W) + x as usize);
    if *p & 0xFF000000 == STAR_PIXEL_ID {
        *p = BG_COLORKEY;
    }
}

unsafe fn putPixel(x: u32, y: u32, color: u32) {
    if x >= (ABOUT_SCREEN_X + ABOUT_SCREEN_W) as u32 || y >= (ABOUT_SCREEN_Y + ABOUT_SCREEN_H) as u32 {
        return;
    }

    let p = fb((y as usize * SCREEN_W) + x as usize);
    if *p == BG_COLORKEY {
        *p = color | STAR_PIXEL_ID;
    }
}

unsafe fn blendPixelsXY(x: u32, y: u32, r: u32, g: u32, b: u32, alpha: u16) {
    let p = fb((y as usize * SCREEN_W) + x as usize);
    let pixelA = *p;

    let invAlpha = (alpha ^ 0xFFFF) as u32;
    let alpha = alpha as u32;
    let r = ((((pixelA >> 16) & 0xFF) * invAlpha) + (r * alpha)) >> 16;
    let g = ((((pixelA >> 8) & 0xFF) * invAlpha) + (g * alpha)) >> 16;
    let b = (((pixelA & 0xFF) * invAlpha) + (b * alpha)) >> 16;

    if *p == BG_COLORKEY {
        *p = ((r << 16) | (g << 8) | b) | STAR_PIXEL_ID;
    }
}

unsafe fn starfield() {
    let m = starMatrix;
    for i in 0..NUM_STARS {
        // erase previous star
        if lastStarPos[i] != -1 {
            let x = lastStarPos[i] >> 16;
            let y = lastStarPos[i] & 0xFFFF;
            lastStarPos[i] = -1;

            // center
            clearPixel(x as u32, y as u32);

            // sides
            clearPixel((x - 1) as u32, y as u32);
            clearPixel((x + 1) as u32, y as u32);
            clearPixel(x as u32, (y - 1) as u32);
            clearPixel(x as u32, (y + 1) as u32);
        }

        let star = &mut starPoints[i];
        star.z += STAR_Z_SPEED;
        if star.z > 16384 {
            star.z = (star.z as i32 - 32768) as i16;
        }
        let (sx, sy, sz) = (star.x as i32, star.y as i32, star.z as i32);

        let z = (((m.x.z as i32 * sx) + (m.y.z as i32 * sy) + (m.z.z as i32 * sz)) >> 15) + 16384;
        if z <= 0 {
            continue;
        }

        let mut y = ((((m.x.y as i32 * sx) + (m.y.y as i32 * sy) + (m.z.y as i32 * sz)) >> 15) * 400) / z;
        y += ABOUT_SCREEN_H / 2;
        if y as u32 >= ABOUT_SCREEN_H as u32 {
            continue;
        }

        let mut x = ((((m.x.x as i32 * sx) + (m.y.x as i32 * sy) + (m.z.x as i32 * sz)) >> 15) * 400) / z;
        x += ABOUT_SCREEN_W / 2;
        if x as u32 >= ABOUT_SCREEN_W as u32 {
            continue;
        }

        let outX = ABOUT_SCREEN_X + x;
        let outY = ABOUT_SCREEN_Y + y;

        // only draw star if it's not over logo and text
        if *fb((outY as usize * SCREEN_W) + outX as usize) != BG_COLORKEY {
            continue;
        }

        let intensity255 = (z >> 7).min(255) ^ 255;

        // add a tint of blue to the star pixel
        let r = (intensity255 - 96).max(0) as u32;
        let g = (intensity255 - 48).max(0) as u32;
        let b = (intensity255 + 64).min(255) as u32;

        // plot center pixel
        putPixel(outX as u32, outY as u32, (r << 16) | (g << 8) | b);

        // plot and blend sides of star (basic shine effect)
        if outX - 1 >= ABOUT_SCREEN_X {
            blendPixelsXY((outX - 1) as u32, outY as u32, r, g, b, starShineAlpha16);
        }

        if outX + 1 < ABOUT_SCREEN_X + ABOUT_SCREEN_W {
            blendPixelsXY((outX + 1) as u32, outY as u32, r, g, b, starShineAlpha16);
        }

        if outY - 1 >= ABOUT_SCREEN_Y {
            blendPixelsXY(outX as u32, (outY - 1) as u32, r, g, b, starShineAlpha16);
        }

        if outY + 1 < ABOUT_SCREEN_Y + ABOUT_SCREEN_H {
            blendPixelsXY(outX as u32, (outY + 1) as u32, r, g, b, starShineAlpha16);
        }

        lastStarPos[i] = (outX << 16) | outY;
    }
}

/* The C is built with -ffast-math, which reorders and fuses the products
** below (e.g. (SCALE*xsin)*ycos, fmadd), so its matrix entries can be one
** off from these; only the stars' positions are affected.
*/
unsafe fn rotateStarfieldMatrix() {
    const F_2PI: f32 = (2.0 * std::f64::consts::PI) as f32;
    const SCALE: f32 = 32767.0;

    let rx2p = starRotation.x * F_2PI;
    let (xsin, xcos) = (rx2p.sin(), rx2p.cos());

    let ry2p = starRotation.y * F_2PI;
    let (ysin, ycos) = (ry2p.sin(), ry2p.cos());

    let rz2p = starRotation.z * F_2PI;
    let (zsin, zcos) = (rz2p.sin(), rz2p.cos());

    let m = &mut starMatrix;

    // x
    m.x.x = (SCALE * ((xcos * zcos) + (zsin * xsin * ysin))) as i16;
    m.y.x = (SCALE * (xsin * ycos)) as i16;
    m.z.x = (SCALE * ((zcos * xsin * ysin) - (xcos * zsin))) as i16;

    // y
    m.x.y = (SCALE * ((zsin * xcos * ysin) - (xsin * zcos))) as i16;
    m.y.y = (SCALE * (xcos * ycos)) as i16;
    m.z.y = (SCALE * ((xsin * zsin) + (zcos * xcos * ysin))) as i16;

    // z
    m.x.z = (SCALE * (ycos * zsin)) as i16;
    m.y.z = (SCALE * (0.0 - ysin)) as i16;
    m.z.z = (SCALE * (ycos * zcos)) as i16;
}

#[no_mangle]
pub unsafe extern "C" fn renderAboutScreenFrame() {
    starfield();
    starRotation.x -= 0.0003;
    starRotation.y -= 0.0002;
    starRotation.z += 0.0001;
    rotateStarfieldMatrix();
}

/// Called once when the about screen is opened.
#[no_mangle]
pub unsafe extern "C" fn showAboutScreen() {
    lastStarPos = [-1; NUM_STARS];

    if ui.extendedPatternEditor {
        exitPatternEditorExtended();
    }

    hideTopScreen();

    drawFramework(0, 0, 632, 173, FRAMEWORK_TYPE1);
    drawFramework(2, 2, 628, 169, FRAMEWORK_TYPE2);

    for y in ABOUT_SCREEN_Y..ABOUT_SCREEN_Y + ABOUT_SCREEN_H {
        for x in ABOUT_SCREEN_X..ABOUT_SCREEN_X + ABOUT_SCREEN_W {
            *fb((y as usize * SCREEN_W) + x as usize) = BG_COLORKEY;
        }
    }

    // FT2 logo
    blit32((SCREEN_W as u16 - ABOUT_LOGO_W) / 2, 30, bmp.ft2AboutLogo, ABOUT_LOGO_W, ABOUT_LOGO_H);

    // render static texts
    textOut(customText0X as u16, customText0Y as u16, PAL_FORGRND, customText0.as_ptr());
    textOut(customText1X as u16, customText1Y as u16, PAL_FORGRND, customText1.as_ptr());
    textOut(customText2X as u16, customText2Y as u16, PAL_FORGRND, customText2.as_ptr());
    textOut(customText3X as u16, customText3Y as u16, PAL_FORGRND, customText3.as_ptr());

    showPushButton(PB_EXIT_ABOUT);
    ui.aboutScreenShown = true;
}

#[no_mangle]
pub unsafe extern "C" fn initAboutScreen() {
    for s in starPoints.iter_mut() {
        s.x = (randoml(32768) - 16384) as i16;
        s.y = (randoml(32768) - 16384) as i16;
        s.z = (randoml(32768) - 16384) as i16;
    }

    // "v<version> (<build date>)"
    let version = crate::ft2_video::PROG_VER_STR.to_bytes();
    let mut t = b"v".to_vec();
    t.extend_from_slice(version);
    t.extend_from_slice(format!(" ({})", env!("FT2_BUILD_DATE")).as_bytes());
    t.truncate(127);
    customText3 = [0; 128];
    for (d, &b) in customText3.iter_mut().zip(&t) {
        *d = b as c_char;
    }

    customText0X = ((SCREEN_W as i32 - textWidth(customText0.as_ptr()) as i32) / 2) as i16;
    customText1X = ((SCREEN_W as i32 - textWidth(customText1.as_ptr()) as i32) / 2) as i16;
    customText2X = ((SCREEN_W as i32 - 8) - textWidth(customText2.as_ptr()) as i32) as i16;
    customText3X = ((SCREEN_W as i32 - 8) - textWidth(customText3.as_ptr()) as i32) as i16;
    customText0Y = 157 - 34;
    customText1Y = 157 - 12;
    customText2Y = 157 - 12;
    customText3Y = 157;
}

#[no_mangle]
pub unsafe extern "C" fn hideAboutScreen() {
    hidePushButton(PB_EXIT_ABOUT);
    ui.aboutScreenShown = false;
}

#[no_mangle]
pub unsafe extern "C" fn exitAboutScreen() {
    hideAboutScreen();
    showTopScreen(RESTORE_SCREENS);
}

/// Tests: the starfield state as text (same format as the reference's
/// `ref_aboutDump()` hook in build.rs).
#[cfg(all(test, ft2_ref_about))]
pub(crate) unsafe fn test_dump() -> String {
    let m = starMatrix;
    let mut s = format!(
        "rot={:08x} {:08x} {:08x} m={} {} {} {} {} {} {} {} {} text3={}",
        starRotation.x.to_bits(),
        starRotation.y.to_bits(),
        starRotation.z.to_bits(),
        m.x.x,
        m.x.y,
        m.x.z,
        m.y.x,
        m.y.y,
        m.y.z,
        m.z.x,
        m.z.y,
        m.z.z,
        CStr::from_ptr(customText3.as_ptr()).to_string_lossy()
    );
    for (p, l) in starPoints.iter().zip(lastStarPos.iter()) {
        s += &format!(" {},{},{},{}", p.x, p.y, p.z, l);
    }
    s
}

/// Tests: the rotation matrix (x.x, x.y, x.z, y.x, ... as in the C struct), and setting it.
#[cfg(all(test, ft2_ref_about))]
pub(crate) unsafe fn test_matrix() -> [i16; 9] {
    let m = starMatrix;
    [m.x.x, m.x.y, m.x.z, m.y.x, m.y.y, m.y.z, m.z.x, m.z.y, m.z.z]
}

#[cfg(all(test, ft2_ref_about))]
pub(crate) unsafe fn test_set_matrix(v: [i16; 9]) {
    let m = &mut starMatrix;
    (m.x.x, m.x.y, m.x.z, m.y.x, m.y.y, m.y.z, m.z.x, m.z.y, m.z.z) = (v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8]);
}
