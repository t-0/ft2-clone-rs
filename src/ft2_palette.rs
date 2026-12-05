//! The palette (port of `ft2_palette.c`): setting the 6-bit FT2 palette
//! (plus the clone's extra entries) and the palette editor on the config
//! screen's layout page.

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, CStr};

use crate::ft2_config::{config, ids::*};
use crate::ft2_draw::{charOutShadow, clearRect, fillRect, hexOutBg, textOutShadow, PAL_DESKTOP, PAL_DSKTOP2, PAL_FORGRND, SCREEN_H, SCREEN_W};
use crate::ft2_tables::{palTable, Pal16};
use crate::ft2_video::{video, HARDWARE_MOUSE};
use crate::widgets::pushbuttons::showPushButton;
use crate::widgets::radiobuttons::{checkRadioButton, showRadioButtonGroup};
use crate::widgets::scrollbars::{scrollBarScrollLeft, scrollBarScrollRight, setScrollBarPos, showScrollBar};
use crate::widgets::sysreqs::okBox;

pub const REDRAW_SCREEN: bool = true;

// palette entries (ft2_palette.h)
pub const PAL_PATTEXT: u8 = 1;
pub const PAL_BLCKMRK: u8 = 2;
pub const PAL_BLCKTXT: u8 = 3;
pub const PAL_BUTTONS: u8 = 6;
pub const PAL_MOUSEPT: u8 = 12;
pub const PAL_LOOPPIN: u8 = 16;
pub const PAL_TEXTMRK: u8 = 17;
pub const PAL_BOXSLCT: u8 = 18;

/// The palette presets (ft2_palette.h)
pub mod presets {
    pub const PAL_ARCTIC: u8 = 0;
    pub const PAL_AURORA_BOREALIS: u8 = 1;
    pub const PAL_BLUES: u8 = 2;
    pub const PAL_GOLD: u8 = 3;
    pub const PAL_HEAVY_METAL: u8 = 4;
    pub const PAL_JUNGLE: u8 = 5;
    pub const PAL_LITHE_DARK: u8 = 6;
    pub const PAL_ROSE: u8 = 7;
    pub const PAL_DARK_MODE: u8 = 8;
    pub const PAL_VIOLENT: u8 = 9;
    pub const PAL_WHY_COLORS: u8 = 10;
    pub const PAL_USER_DEFINED: u8 = 11;
}
use presets::*;

/// Radio buttons of the color being edited (ft2_radiobuttons.h)
pub const RB_CONFIG_PAL_BLOCKMARK: u16 = 61;
pub const RB_CONFIG_PAL_TEXTONBLOCK: u16 = 62;
pub const RB_CONFIG_PAL_MOUSE: u16 = 63;
pub const RB_CONFIG_PAL_DESKTOP: u16 = 64;
pub const RB_CONFIG_PAL_BUTTONS: u16 = 65;

#[inline]
fn color_6bit_to_8bit(x: u8) -> u32 {
    ((x as u32 * 255) + (63 / 2)) / 63
}

#[inline]
fn rgb32(r: u32, g: u32, b: u32) -> u32 {
    (r << 16) | (g << 8) | b
}

/// The edited color (globalized: the config screen checks its radio button).
#[no_mangle]
pub static mut cfg_ColorNum: u8 = 0;

static mut cfg_Red: u8 = 0;
static mut cfg_Green: u8 = 0;
static mut cfg_Blue: u8 = 0;
static mut cfg_Contrast: u8 = 0;

const FTC_EditOrder: [u8; 6] = [PAL_PATTEXT, PAL_BLCKMRK, PAL_BLCKTXT, PAL_MOUSEPT, PAL_DESKTOP, PAL_BUTTONS];
const scaleOrder: [u8; 3] = [8, 4, 9];

/// Desktop/button contrasts per preset.
static mut palContrast: [[u8; 2]; 12] =
    [[59, 55], [59, 53], [56, 59], [68, 55], [57, 59], [48, 55], [66, 62], [68, 57], [58, 42], [57, 55], [62, 57], [52, 57]];

/// Sets the palette from 16 6-bit FT2 colors (plus the clone's extra
/// entries); optionally recolors the framebuffer.
#[no_mangle]
pub unsafe extern "C" fn setPalette(p: *const Pal16, redrawScreen: bool) {
    const LOOP_PIN_COL_SUB: i16 = 96;
    const TEXT_MARK_COLOR: u32 = 0x0078D7;
    const BOX_SELECT_COLOR: u32 = 0x7F7F7F;

    // set main palette (w/ 6-bit -> 8-bit conversion)
    for i in 0..16 {
        let c = *p.add(i);
        let (r8, g8, b8) = (color_6bit_to_8bit(c.r), color_6bit_to_8bit(c.g), color_6bit_to_8bit(c.b));

        // MSB (0xXX000000) is used for palette number
        video.palette[i] = ((i as u32) << 24) | rgb32(r8, g8, b8);
    }

    // set custom FT2 clone palette entries
    video.palette[PAL_TEXTMRK as usize] = ((PAL_TEXTMRK as u32) << 24) | TEXT_MARK_COLOR;
    video.palette[PAL_BOXSLCT as usize] = ((PAL_BOXSLCT as u32) << 24) | BOX_SELECT_COLOR;

    let pt = video.palette[PAL_PATTEXT as usize];
    let sub = |c: u32| (c as i16 - LOOP_PIN_COL_SUB).max(0) as u32;
    let (r8, g8, b8) = (sub((pt >> 16) & 0xFF), sub((pt >> 8) & 0xFF), sub(pt & 0xFF));
    video.palette[PAL_LOOPPIN as usize] = ((PAL_LOOPPIN as u32) << 24) | rgb32(r8, g8, b8);

    // update framebuffer pixels with new palette
    if redrawScreen && !video.frameBuffer.is_null() {
        let fb = std::slice::from_raw_parts_mut(video.frameBuffer, SCREEN_W * SCREEN_H);
        for px in fb {
            // ARGB alpha channel = palette index (only 0..15: the clone's
            // extra entries get recolored as 0..2, as in the C)
            *px = video.palette[((*px >> 24) & 15) as usize];
        }
    }
}

unsafe fn message(text: &CStr) {
    okBox(0, c"System message".as_ptr(), text.as_ptr(), None);
}

unsafe fn showColorErrorMsg() {
    message(c"Default colors cannot be modified.");
}

unsafe fn showMouseColorErrorMsg() {
    message(c"Mouse color can only be changed when \"Software mouse\" is enabled.");
}

unsafe fn drawCurrentPaletteColor() {
    let palIndex = FTC_EditOrder[cfg_ColorNum as usize];

    // (uint8_t in the C: values above 63, from a scroll bar callback, wrap)
    let to8 = |c: u8| color_6bit_to_8bit(c) as u8 as u32;
    let (r8, g8, b8) = (to8(cfg_Red), to8(cfg_Green), to8(cfg_Blue));

    textOutShadow(516, 3, PAL_FORGRND, PAL_DSKTOP2, c"Palette:".as_ptr());
    hexOutBg(573, 3, PAL_FORGRND, PAL_DESKTOP, rgb32(r8, g8, b8) & 0xFFFFFF, 6);
    clearRect(616, 2, 12, 10);
    fillRect(617, 3, 10, 8, palIndex);
}

unsafe fn updatePaletteEditor() {
    let colorNum = FTC_EditOrder[cfg_ColorNum as usize] as usize;
    let pal = config.cfg_StdPalNum as usize;

    cfg_Red = palTable[pal][colorNum].r;
    cfg_Green = palTable[pal][colorNum].g;
    cfg_Blue = palTable[pal][colorNum].b;

    cfg_Contrast = if cfg_ColorNum == 4 || cfg_ColorNum == 5 { palContrast[pal][cfg_ColorNum as usize - 4] } else { 0 };

    setScrollBarPos(SB_PAL_R, cfg_Red as u32, false);
    setScrollBarPos(SB_PAL_G, cfg_Green as u32, false);
    setScrollBarPos(SB_PAL_B, cfg_Blue as u32, false);
    setScrollBarPos(SB_PAL_CONTRAST, cfg_Contrast as u32, false);

    drawCurrentPaletteColor();
}

fn fPalPow(x: f32, mut y: f32) -> f32 {
    if y == 1.0 {
        return x;
    }

    y *= x.abs().ln();
    y = y.clamp(-86.0, 86.0);

    y.exp()
}

unsafe fn paletteDragMoved() {
    if config.cfg_StdPalNum != PAL_USER_DEFINED as _ {
        updatePaletteEditor(); // resets colors/contrast vars
        showColorErrorMsg();
        return;
    }

    if config.specialFlags2 & HARDWARE_MOUSE != 0 && cfg_ColorNum == 3 {
        updatePaletteEditor(); // resets colors/contrast vars
        showMouseColorErrorMsg();
        return;
    }

    let colorNum = FTC_EditOrder[cfg_ColorNum as usize] as usize;
    let layout = config.cfg_StdPalNum as u8 as usize;

    palTable[layout][colorNum].r = cfg_Red;
    palTable[layout][colorNum].g = cfg_Green;
    palTable[layout][colorNum].b = cfg_Blue;

    if cfg_ColorNum == 4 || cfg_ColorNum == 5 {
        let contrast = (cfg_Contrast as i32).max(1);

        let fR = cfg_Red as f32;
        let fG = cfg_Green as f32;
        let fB = cfg_Blue as f32;
        let fContrast = contrast as f32 * (1.0 / 40.0);

        for i in 0..3 {
            let pal = scaleOrder[i] as usize + (cfg_ColorNum as usize - 4) * 2;
            let fMul = fPalPow((i + 1) as f32 * 0.5, fContrast);

            let r6 = ((fR * fMul) + 0.5) as i32;
            let g6 = ((fG * fMul) + 0.5) as i32;
            let b6 = ((fB * fMul) + 0.5) as i32;

            palTable[layout][pal].r = r6.clamp(0, 63) as u8;
            palTable[layout][pal].g = g6.clamp(0, 63) as u8;
            palTable[layout][pal].b = b6.clamp(0, 63) as u8;
        }

        palContrast[layout][cfg_ColorNum as usize - 4] = cfg_Contrast;
    } else {
        cfg_Contrast = 0;

        setScrollBarPos(SB_PAL_R, cfg_Red as u32, false);
        setScrollBarPos(SB_PAL_G, cfg_Green as u32, false);
        setScrollBarPos(SB_PAL_B, cfg_Blue as u32, false);
    }

    setScrollBarPos(SB_PAL_CONTRAST, cfg_Contrast as u32, false);
    drawCurrentPaletteColor();

    setPalette(palTable[config.cfg_StdPalNum as usize].as_ptr(), REDRAW_SCREEN);
}

unsafe fn set_component(c: *mut u8, pos: u32) {
    if *c != pos as u8 {
        *c = pos as u8;
        paletteDragMoved();
    }
}

#[no_mangle]
pub unsafe extern "C" fn sbPalRPos(pos: u32) {
    set_component(std::ptr::addr_of_mut!(cfg_Red), pos);
}

#[no_mangle]
pub unsafe extern "C" fn sbPalGPos(pos: u32) {
    set_component(std::ptr::addr_of_mut!(cfg_Green), pos);
}

#[no_mangle]
pub unsafe extern "C" fn sbPalBPos(pos: u32) {
    set_component(std::ptr::addr_of_mut!(cfg_Blue), pos);
}

#[no_mangle]
pub unsafe extern "C" fn sbPalContrastPos(pos: u32) {
    set_component(std::ptr::addr_of_mut!(cfg_Contrast), pos);
}

/// The palette arrow buttons: scroll the bar if this color may be edited.
unsafe fn arrow(scrollBarID: u16, right: bool) {
    if config.cfg_StdPalNum != PAL_USER_DEFINED as _ {
        showColorErrorMsg();
    } else if config.specialFlags2 & HARDWARE_MOUSE != 0 && cfg_ColorNum == 3 {
        showMouseColorErrorMsg();
    } else if right {
        scrollBarScrollRight(scrollBarID, 1);
    } else {
        scrollBarScrollLeft(scrollBarID, 1);
    }
}

#[no_mangle]
pub unsafe extern "C" fn configPalRDown() {
    arrow(SB_PAL_R, false);
}

#[no_mangle]
pub unsafe extern "C" fn configPalRUp() {
    arrow(SB_PAL_R, true);
}

#[no_mangle]
pub unsafe extern "C" fn configPalGDown() {
    arrow(SB_PAL_G, false);
}

#[no_mangle]
pub unsafe extern "C" fn configPalGUp() {
    arrow(SB_PAL_G, true);
}

#[no_mangle]
pub unsafe extern "C" fn configPalBDown() {
    arrow(SB_PAL_B, false);
}

#[no_mangle]
pub unsafe extern "C" fn configPalBUp() {
    arrow(SB_PAL_B, true);
}

#[no_mangle]
pub unsafe extern "C" fn configPalContDown() {
    arrow(SB_PAL_CONTRAST, false);
}

#[no_mangle]
pub unsafe extern "C" fn configPalContUp() {
    arrow(SB_PAL_CONTRAST, true);
}

#[no_mangle]
pub unsafe extern "C" fn showPaletteEditor() {
    charOutShadow(503, 17, PAL_FORGRND, PAL_DSKTOP2, b'R' as c_char);
    charOutShadow(503, 31, PAL_FORGRND, PAL_DSKTOP2, b'G' as c_char);
    charOutShadow(503, 45, PAL_FORGRND, PAL_DSKTOP2, b'B' as c_char);

    showScrollBar(SB_PAL_R);
    showScrollBar(SB_PAL_G);
    showScrollBar(SB_PAL_B);
    showPushButton(PB_CONFIG_PAL_R_DOWN);
    showPushButton(PB_CONFIG_PAL_R_UP);
    showPushButton(PB_CONFIG_PAL_G_DOWN);
    showPushButton(PB_CONFIG_PAL_G_UP);
    showPushButton(PB_CONFIG_PAL_B_DOWN);
    showPushButton(PB_CONFIG_PAL_B_UP);

    showRadioButtonGroup(RB_GROUP_CONFIG_PAL_ENTRIES);

    textOutShadow(516, 59, PAL_FORGRND, PAL_DSKTOP2, c"Contrast:".as_ptr());
    showScrollBar(SB_PAL_CONTRAST);
    showPushButton(PB_CONFIG_PAL_CONT_DOWN);
    showPushButton(PB_CONFIG_PAL_CONT_UP);

    updatePaletteEditor();
}

unsafe fn edit_color(n: u8, rb: u16) {
    cfg_ColorNum = n;
    checkRadioButton(rb);
    updatePaletteEditor();
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalPatternText() {
    edit_color(0, RB_CONFIG_PAL_PATTERNTEXT);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalBlockMark() {
    edit_color(1, RB_CONFIG_PAL_BLOCKMARK);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalTextOnBlock() {
    edit_color(2, RB_CONFIG_PAL_TEXTONBLOCK);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalMouse() {
    edit_color(3, RB_CONFIG_PAL_MOUSE);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalDesktop() {
    edit_color(4, RB_CONFIG_PAL_DESKTOP);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalButttons() {
    edit_color(5, RB_CONFIG_PAL_BUTTONS);
}

unsafe fn preset(p: u8, rb: u16) {
    config.cfg_StdPalNum = p as _;
    updatePaletteEditor();
    setPalette(palTable[config.cfg_StdPalNum as usize].as_ptr(), REDRAW_SCREEN);
    checkRadioButton(rb);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalArctic() {
    preset(PAL_ARCTIC, RB_CONFIG_PAL_ARCTIC);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalLitheDark() {
    preset(PAL_LITHE_DARK, RB_CONFIG_PAL_LITHE_DARK);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalAuroraBorealis() {
    preset(PAL_AURORA_BOREALIS, RB_CONFIG_PAL_AURORA_BOREALIS);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalRose() {
    preset(PAL_ROSE, RB_CONFIG_PAL_ROSE);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalBlues() {
    preset(PAL_BLUES, RB_CONFIG_PAL_BLUES);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalDarkMode() {
    preset(PAL_DARK_MODE, RB_CONFIG_PAL_DARK_MODE);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalGold() {
    preset(PAL_GOLD, RB_CONFIG_PAL_GOLD);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalViolent() {
    preset(PAL_VIOLENT, RB_CONFIG_PAL_VIOLENT);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalHeavyMetal() {
    preset(PAL_HEAVY_METAL, RB_CONFIG_PAL_HEAVY_METAL);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalWhyColors() {
    preset(PAL_WHY_COLORS, RB_CONFIG_PAL_WHY_COLORS);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalJungle() {
    preset(PAL_JUNGLE, RB_CONFIG_PAL_JUNGLE);
}

#[no_mangle]
pub unsafe extern "C" fn rbConfigPalUserDefined() {
    preset(PAL_USER_DEFINED, RB_CONFIG_PAL_USER_DEFINED);
}

/// Tests: the editor's statics as text (same format as the reference's
/// `ref_paletteDump()` hook in build.rs).
#[cfg(all(test, ft2_ref_palette))]
pub(crate) unsafe fn test_dump() -> String {
    format!(
        "num={} r={} g={} b={} c={} contrast={:?}",
        cfg_ColorNum, cfg_Red, cfg_Green, cfg_Blue, cfg_Contrast, palContrast
    )
}
