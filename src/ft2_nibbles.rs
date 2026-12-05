//! Nibbles (port of `ft2_nibbles.c`): FT2's snake game, one or two
//! players, with its levels, high score table and cheat codes.

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, CStr, CString};

use crate::ft2_pattern_ed::{exitPatternEditorExtended};
use crate::ft2_bmp::bmp;
use crate::ft2_config::{config, HighScore};
use crate::ft2_draw::{
    bigTextOut, bigTextOutShadow, blitFast, charOutClipX, charWidth, clearRect, drawFramework, fillRect, hLine, hexOutBg,
    hexOutShadow, textOut, textOutFixed, textOutShadow, vLine, FRAMEWORK_TYPE1, PAL_BCKGRND, PAL_DESKTOP, PAL_DSKTOP2,
    PAL_FORGRND, SCREEN_W,
};
use crate::ft2_keyboard::keyb;
use crate::ft2_palette::PAL_BUTTONS;
use crate::ft2_structs::{editor, ui};
use crate::ft2_tables::dec2StrTab;
use crate::ft2_video::{video, VBLANK_HZ};
use crate::widgets::checkboxes::{checkBoxes, hideCheckBox, showCheckBox};
use crate::widgets::gui::{hideTopScreen, showTopScreen, FRAMEWORK_TYPE2};
use crate::widgets::pushbuttons::{hidePushButton, showPushButton};
use crate::widgets::radiobuttons::{
    checkRadioButton, hideRadioButtonGroup, radioButtons, showRadioButtonGroup, uncheckRadioButtonGroup, RADIOBUTTON_CHECKED,
};
use crate::widgets::sysreqs::{inputBox, okBox};

/// Widget IDs (ft2_pushbuttons.h, ft2_checkboxes.h, ft2_radiobuttons.h)
pub mod ids {
    pub const PB_NIBBLES_PLAY: u16 = 73;
    pub const PB_NIBBLES_HELP: u16 = 74;
    pub const PB_NIBBLES_HIGHS: u16 = 75;
    pub const PB_NIBBLES_EXIT: u16 = 76;
    pub const CB_NIBBLES_SURROUND: u16 = 1;
    pub const CB_NIBBLES_GRID: u16 = 2;
    pub const CB_NIBBLES_WRAP: u16 = 3;
    pub const RB_GROUP_NIBBLES_PLAYERS: u16 = 103;
    pub const RB_GROUP_NIBBLES_DIFFICULTY: u16 = 104;
    pub const RB_NIBBLES_1PLAYER: u16 = 6;
    pub const RB_NIBBLES_2PLAYERS: u16 = 7;
    pub const RB_NIBBLES_NOVICE: u16 = 8;
    pub const RB_NIBBLES_AVERAGE: u16 = 9;
    pub const RB_NIBBLES_PRO: u16 = 10;
    pub const RB_NIBBLES_TRITON: u16 = 11;
}
use ids::*;

const STAGES_BMP_WIDTH: usize = 530;
const NI_MAXLEVEL: u8 = 30;
const FT2_VBLANK_HZ: f64 = 70.0;
const PAL_BUTTON2: u8 = 10;
const FONT8_CHAR_W: usize = 5;
const FONT8_CHAR_H: usize = 7;
const FONT8_WIDTH: usize = 80;
const RESTORE_SCREENS: bool = true;

// SDL_Scancode
const SDL_SCANCODE_A: c_int = 4;
const SDL_SCANCODE_D: c_int = 7;
const SDL_SCANCODE_S: c_int = 22;
const SDL_SCANCODE_W: c_int = 26;
const SDL_SCANCODE_ESCAPE: c_int = 41;
const SDL_SCANCODE_RIGHT: c_int = 79;
const SDL_SCANCODE_LEFT: c_int = 80;
const SDL_SCANCODE_DOWN: c_int = 81;
const SDL_SCANCODE_UP: c_int = 82;

extern "C" {
    fn rand() -> c_int;
}

const NI_HelpText: [&CStr; 12] = [
    c"Player 1 uses cursor keys to control movement.",
    c"Player 2 uses the following keys:",
    c"",
    c"                  (W=Up)",
    c"  (A=Left) (S=Down) (D=Right)",
    c"",
    c"The \"Wrap\" option controls whether it's possible to walk through",
    c"the screen edges or not. Turn it on and use your brain to get",
    c"the maximum out of this feature.",
    c"The \"Surround\" option turns Nibbles into a completely different",
    c"game. Don't change this option during play! (you'll see why)",
    c"We wish you many hours of fun playing this game.",
];

#[derive(Clone, Copy)]
struct NibblesBuffer {
    length: i16,
    data: [u8; 8],
}

#[derive(Clone, Copy, PartialEq)]
struct Coord {
    x: u8,
    y: u8,
}

const nibblesCheatCode1: &[u8] = b"skip\0";
const nibblesCheatCode2: &[u8] = b"triton\0";
static mut nibblesCheatBuffer: [u8; 16] = [0; 16];

const NI_Speeds: [u8; 4] = [12, 8, 6, 4];
static mut NI_EternalLives: bool = false;
static mut NI_CheatIndex: u8 = 0;
static mut NI_CurSpeed: u8 = 0;
static mut NI_CurTick60Hz: u8 = 0;
static mut NI_CurSpeed60Hz: u8 = 0;
static mut NI_Screen: [[u8; 23]; 51] = [[0; 23]; 51];
static mut NI_Level: u8 = 0;
static mut NI_P1Dir: i16 = 0;
static mut NI_P2Dir: i16 = 0;
static mut NI_P1Len: i16 = 0;
static mut NI_P2Len: i16 = 0;
static mut NI_Number: i16 = 0;
static mut NI_NumberX: i16 = 0;
static mut NI_NumberY: i16 = 0;
static mut NI_P1NoClear: i16 = 0;
static mut NI_P2NoClear: i16 = 0;
static mut NI_P1Lives: u16 = 0;
static mut NI_P2Lives: u16 = 0;
static mut NI_P1Score: i32 = 0;
static mut NI_P2Score: i32 = 0;
static mut NI_P1: [Coord; 256] = [Coord { x: 0, y: 0 }; 256];
static mut NI_P2: [Coord; 256] = [Coord { x: 0, y: 0 }; 256];
static mut nibblesBuffer: [NibblesBuffer; 2] = [NibblesBuffer { length: 0, data: [0; 8] }; 2];

/// `SCALE_VBLANK_DELTA_REV(x)`: 70 Hz frame counts as 60 Hz ones.
fn scale_vblank_delta_rev(x: u8) -> u8 {
    ((x as f64 * (VBLANK_HZ as f64 / FT2_VBLANK_HZ)) + 0.5) as i32 as u8
}

unsafe fn message(headline: &CStr, text: &CStr) -> i16 {
    okBox(0, headline.as_ptr(), text.as_ptr(), None)
}

/* Non-FT2 feature: Check if either the Desktop or Buttons palette color
** is so close to black that the player would have troubles seeing the walls
** when playing Nibbles.
*/
fn rgb24ToLuminosity(rgb24: u32) -> u8 {
    let (r, g, b) = (((rgb24 >> 16) & 0xFF) as u8, ((rgb24 >> 8) & 0xFF) as u8, (rgb24 & 0xFF) as u8);
    let hi = r.max(g).max(b);
    let lo = r.min(g).min(b);
    ((hi as u16 + lo as u16) >> 1) as u8 // 0..255
}

unsafe fn wallColorsAreCloseToBlack() -> bool {
    const LUMINOSITY_THRESHOLD: u8 = 4;

    // (the rest of the wall colors are based on these two)
    rgb24ToLuminosity(video.palette[PAL_DESKTOP as usize]) <= LUMINOSITY_THRESHOLD
        || rgb24ToLuminosity(video.palette[PAL_BUTTONS as usize]) <= LUMINOSITY_THRESHOLD
}

unsafe fn drawNibblesFoodNumber(xOut: i32, yOut: i32, number: i32) {
    if number > 9 {
        return;
    }

    let mut dstPtr = video.frameBuffer.add((yOut as usize * SCREEN_W) + xOut as usize);
    let mut srcPtr = bmp.font8.add(number as usize * FONT8_CHAR_W);

    for _ in 0..FONT8_CHAR_H {
        for x in 0..FONT8_CHAR_W {
            if *srcPtr.add(x) != 0 {
                *dstPtr.add(x) = video.palette[PAL_FORGRND as usize];
            }
        }
        srcPtr = srcPtr.add(FONT8_WIDTH);
        dstPtr = dstPtr.add(SCREEN_W);
    }
}

/// One cell: with the grid, a PAL_BUTTON2 frame around it.
unsafe fn fill_cell(xs: u16, ys: u16, c: u8) {
    if config.NI_Grid != 0 {
        fillRect(xs, ys, 8, 7, PAL_BUTTON2);
        fillRect(xs + 1, ys + 1, 8 - 1, 7 - 1, c);
    } else {
        fillRect(xs, ys, 8, 7, c);
    }
}

unsafe fn redrawNibblesScreen() {
    if !editor.NI_Play {
        return;
    }

    for x in 0..51u16 {
        for y in 0..23u16 {
            let xs = 152 + (x * 8);
            let ys = 7 + (y * 7);

            let c = NI_Screen[x as usize][y as usize];
            if c < 16 {
                fill_cell(xs, ys, c);
            } else {
                drawNibblesFoodNumber(xs as i32 + 2, ys as i32, NI_Number as i32);
            }
        }
    }

    // fix wrongly rendered grid
    if config.NI_Grid != 0 {
        vLine(560, 7, 161, PAL_BUTTON2);
        hLine(152, 168, 409, PAL_BUTTON2);
    } else {
        // if we turned grid off, clear lines
        vLine(560, 7, 161, PAL_BCKGRND);
        hLine(152, 168, 409, PAL_BCKGRND);
    }
}

unsafe fn nibblesAddBuffer(bufNum: usize, value: u8) {
    let n = &mut nibblesBuffer[bufNum];
    if n.length < 8 {
        n.data[n.length as usize] = value;
        n.length += 1;
    }
}

unsafe fn nibblesBufferFull(bufNum: usize) -> bool {
    nibblesBuffer[bufNum].length > 0
}

unsafe fn nibblesGetBuffer(bufNum: usize) -> i16 {
    let n = &mut nibblesBuffer[bufNum];
    if n.length > 0 {
        let dataOut = n.data[0] as i16;
        n.data.copy_within(1..8, 0);
        n.length -= 1;
        return dataOut;
    }

    -1
}

unsafe fn nibblesGetLevel(levelNum: i16) {
    let readX = 1 + ((51 + 2) * (levelNum as usize % 10));
    let readY = 1 + ((23 + 2) * (levelNum as usize / 10));

    let mut stagePtr = bmp.nibblesStages.add((readY * STAGES_BMP_WIDTH) + readX);
    for y in 0..23 {
        for x in 0..51 {
            NI_Screen[x][y] = *stagePtr.add(x);
        }
        stagePtr = stagePtr.add(STAGES_BMP_WIDTH);
    }
}

unsafe fn nibblesCreateLevel(mut levelNum: i16) {
    if levelNum >= NI_MAXLEVEL as i16 {
        levelNum = NI_MAXLEVEL as i16 - 1;
    }

    nibblesGetLevel(levelNum);

    let (mut x1, mut x2, mut y1, mut y2) = (0, 0, 0, 0);
    for y in 0..23 {
        for x in 0..51 {
            let c = NI_Screen[x][y];
            if c == 1 || c == 3 {
                if c == 3 {
                    x1 = x;
                    y1 = y;
                }
                if c == 1 {
                    x2 = x;
                    y2 = y;
                }
                NI_Screen[x][y] = 0;
            }
        }
    }

    let readX = (51 + 2) * (levelNum as usize % 10);
    let readY = (23 + 2) * (levelNum as usize / 10);

    NI_P1Dir = *bmp.nibblesStages.add((readY * 530) + (readX + 1)) as i16;
    NI_P2Dir = *bmp.nibblesStages.add((readY * 530) + readX) as i16;

    NI_P1Len = 5;
    NI_P2Len = 5;
    NI_P1NoClear = 0;
    NI_P2NoClear = 0;
    NI_Number = 0;
    nibblesBuffer[0].length = 0;
    nibblesBuffer[1].length = 0;

    NI_P1 = [Coord { x: x1 as u8, y: y1 as u8 }; 256];
    NI_P2 = [Coord { x: x2 as u8, y: y2 as u8 }; 256];
}

unsafe fn nibbleWriteLevelSprite(xOut: i16, yOut: i16, levelNum: i16) {
    let readX = (51 + 2) * (levelNum as usize % 10);
    let readY = (23 + 2) * (levelNum as usize / 10);

    let mut src = bmp.nibblesStages.add((readY * 530) + readX);
    let base = (yOut as usize * SCREEN_W) + xOut as usize;
    let mut dst = video.frameBuffer.add(base);

    for _ in 0..23 + 2 {
        for x in 0..51 + 2 {
            *dst.add(x) = video.palette[*src.add(x) as usize];
        }
        src = src.add(530);
        dst = dst.add(SCREEN_W);
    }

    // overwrite start position pixels
    *video.frameBuffer.add(base) = video.palette[PAL_FORGRND as usize];
    *video.frameBuffer.add(base + 1) = video.palette[PAL_FORGRND as usize];
}

unsafe fn highScoreTextOutClipX(x: u16, y: u16, paletteIndex: u8, shadowPaletteIndex: u8, text: &[c_char], clipX: u16) {
    let mut currX = x;
    for &ch in text.iter().take(22) {
        if ch == 0 {
            break;
        }

        charOutClipX(currX + 1, y + 1, shadowPaletteIndex, ch, clipX); // shadow
        charOutClipX(currX, y, paletteIndex, ch, clipX); // foreground

        currX = currX.wrapping_add(charWidth(ch) as u16);
        if currX >= clipX {
            break;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn nibblesHighScore() {
    if editor.NI_Play {
        message(c"Nibbles message", c"The highscore table is not available during play.");
        return;
    }

    clearRect(152, 7, 409, 162);

    bigTextOut(160, 10, PAL_FORGRND, c"Fasttracker Nibbles Highscore".as_ptr());
    for i in 0..5u16 {
        for (col, n) in [(160u16, i as usize), (360, i as usize + 5)] {
            let h: HighScore = config.NI_HighScore[n];
            let name = h.name;
            highScoreTextOutClipX(col, 42 + (26 * i), PAL_FORGRND, PAL_DSKTOP2, &name, col + 70);
            hexOutShadow(col + 76, 42 + (26 * i), PAL_FORGRND, PAL_DSKTOP2, h.score as u32, 8);
            nibbleWriteLevelSprite((col + 136) as i16, ((42 - 9) + (26 * i)) as i16, h.level as i16);
        }
    }
}

unsafe fn setNibbleDot(x: u8, y: u8, c: u8) {
    let xs = 152 + (x as u16 * 8);
    let ys = 7 + (y as u16 * 7);

    fill_cell(xs, ys, c);

    NI_Screen[x as usize][y as usize] = c;
}

unsafe fn nibblesGenNewNumber() {
    loop {
        let x = (rand() % 51) as usize;
        let y = (rand() % 23) as usize;

        let blockIsSuitable = if y < 22 {
            NI_Screen[x][y] == 0 && NI_Screen[x][y + 1] == 0
        } else {
            NI_Screen[x][y] == 0 // FT2 bugfix: prevent look-up overflow
        };

        if blockIsSuitable {
            NI_Number += 1;
            NI_Screen[x][y] = (16 + NI_Number) as u8;
            NI_NumberX = x as i16;
            NI_NumberY = y as i16;

            fill_cell(152 + (x as u16 * 8), 7 + (y as u16 * 7), PAL_BCKGRND);

            drawNibblesFoodNumber((x as i32 * 8) + 154, (y as i32 * 7) + 7, NI_Number as i32);
            break;
        }
    }
}

unsafe fn newNibblesGame() {
    nibblesCreateLevel(NI_Level as i16);
    redrawNibblesScreen();

    setNibbleDot(NI_P1[0].x, NI_P1[0].y, 6);
    if config.NI_NumPlayers == 1 {
        setNibbleDot(NI_P2[0].x, NI_P2[0].y, 7);
    }

    if config.NI_Surround == 0 {
        nibblesGenNewNumber();
    }
}

unsafe fn nibblesInvalid(x: i16, y: i16, d: i16) -> bool {
    if config.NI_Wrap == 0 && ((x == 0 && d == 0) || (x == 50 && d == 2) || (y == 0 && d == 3) || (y == 22 && d == 1)) {
        return true;
    }

    let c = NI_Screen[x as usize][y as usize];
    (1..=15).contains(&c)
}

unsafe fn drawScoresLives() {
    // player 1
    hexOutBg(89, 27, PAL_FORGRND, PAL_DESKTOP, NI_P1Score as u32, 8);
    textOutFixed(131, 39, PAL_FORGRND, PAL_DESKTOP, dec2StrTab[NI_P1Lives as usize].0);

    // player 2
    hexOutBg(89, 75, PAL_FORGRND, PAL_DESKTOP, NI_P2Score as u32, 8);
    textOutFixed(131, 87, PAL_FORGRND, PAL_DESKTOP, dec2StrTab[NI_P2Lives as usize].0);
}

/// Asks a player with a new high score for a name and enters it.
unsafe fn enter_high_score(headline: &CStr, score: i32) {
    let mut name = [0 as c_char; 21 + 1];
    for (d, &b) in name.iter_mut().zip(b"Unknown\0") {
        *d = b as c_char;
    }
    inputBox(0, headline.as_ptr(), name.as_mut_ptr(), (name.len() - 1) as u16);

    let mut i = 0;
    while score <= { config.NI_HighScore[i].score } {
        i += 1;
    }

    for k in (i..=8).rev() {
        config.NI_HighScore[k + 1] = config.NI_HighScore[k];
    }

    if i == 0 {
        message(c"Nibbles message", c"You've probably cheated!");
    }

    let k = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    let h = &mut config.NI_HighScore[i];
    let mut n = [0 as c_char; 22];
    n[..k].copy_from_slice(&name[..k]);
    h.name = n;
    h.nameLen = k as u8;
    h.score = score;
    h.level = NI_Level;
}

unsafe fn nibblesDecLives(l1: i16, l2: i16) {
    if !NI_EternalLives {
        NI_P1Lives = NI_P1Lives.wrapping_sub(l1 as u16);
        NI_P2Lives = NI_P2Lives.wrapping_sub(l2 as u16);
    }

    drawScoresLives();

    if l1 + l2 == 2 {
        message(c"Nibbles message", c"Both players died!");
    } else if l2 == 0 {
        message(c"Nibbles message", c"Player 1 died!");
    } else {
        message(c"Nibbles message", c"Player 2 died!");
    }

    if NI_P1Lives == 0 || NI_P2Lives == 0 {
        editor.NI_Play = false;
        message(c"Nibbles message", c"GAME OVER");

        // prevent highscore table from showing overflowing level graphics
        if NI_Level >= NI_MAXLEVEL {
            NI_Level = NI_MAXLEVEL - 1;
        }

        if NI_P1Score > { config.NI_HighScore[9].score } {
            enter_high_score(c"Player 1 - Enter your name:", NI_P1Score);
        }

        if NI_P2Score > { config.NI_HighScore[9].score } {
            enter_high_score(c"Player 2 - Enter your name:", NI_P2Score);
        }

        nibblesHighScore();
    } else {
        editor.NI_Play = true;
        newNibblesGame();
    }
}

unsafe fn nibblesEraseNumber() {
    if config.NI_Surround == 0 {
        setNibbleDot(NI_NumberX as u8, NI_NumberY as u8, 0);
    }
}

unsafe fn nibblesNewLevel() {
    let text = CString::new(format!("Level {} finished!", NI_Level as i32 + 1)).unwrap();
    message(c"Nibbles message", &text);

    // cast to int16_t to simulate a bug in FT2
    NI_P1Score = NI_P1Score.wrapping_add(0x10000 + (((12 - NI_CurSpeed as i32) * 0x2000) as i16) as i32);
    if config.NI_NumPlayers == 1 {
        NI_P2Score = NI_P2Score.wrapping_add(0x10000);
    }

    NI_Level = NI_Level.wrapping_add(1);

    if NI_P1Lives < 99 {
        NI_P1Lives += 1;
    }

    if config.NI_NumPlayers == 1 && NI_P2Lives < 99 {
        NI_P2Lives += 1;
    }

    NI_Number = 0;
    nibblesCreateLevel(NI_Level as i16);
    redrawNibblesScreen();

    nibblesGenNewNumber();
}

/// Turns a player per the next buffered key (not back onto itself).
unsafe fn turn(dir: &mut i16, key: i16) {
    match key {
        0 if *dir != 2 => *dir = 0,
        1 if *dir != 3 => *dir = 1,
        2 if *dir != 0 => *dir = 2,
        3 if *dir != 1 => *dir = 3,
        _ => {}
    }
}

unsafe fn step_head(p: &mut Coord, dir: i16) {
    match dir {
        0 => p.x = p.x.wrapping_add(1),
        1 => p.y = p.y.wrapping_sub(1),
        2 => p.x = p.x.wrapping_sub(1),
        3 => p.y = p.y.wrapping_add(1),
        _ => {}
    }
}

/// Called every frame while playing.
#[no_mangle]
pub unsafe extern "C" fn moveNibblesPlayers() {
    if ui.sysReqShown {
        return;
    }
    NI_CurTick60Hz = NI_CurTick60Hz.wrapping_sub(1);
    if NI_CurTick60Hz != 0 {
        return;
    }

    if nibblesBufferFull(0) {
        let k = nibblesGetBuffer(0);
        turn(&mut NI_P1Dir, k);
    }

    if nibblesBufferFull(1) {
        let k = nibblesGetBuffer(1);
        turn(&mut NI_P2Dir, k);
    }

    let twoPlayers = config.NI_NumPlayers == 1;

    NI_P1.copy_within(0..255, 1);
    if twoPlayers {
        NI_P2.copy_within(0..255, 1);
    }

    step_head(&mut NI_P1[0], NI_P1Dir);
    if twoPlayers {
        step_head(&mut NI_P2[0], NI_P2Dir);
    }

    for p in [&mut NI_P1[0], &mut NI_P2[0]] {
        if p.x == 255 {
            p.x = 50;
        }
    }
    for p in [&mut NI_P1[0], &mut NI_P2[0]] {
        if p.y == 255 {
            p.y = 22;
        }
    }

    NI_P1[0].x %= 51;
    NI_P1[0].y %= 23;
    NI_P2[0].x %= 51;
    NI_P2[0].y %= 23;

    let (p1, p2) = (NI_P1[0], NI_P2[0]);
    let died = if twoPlayers {
        let inv1 = nibblesInvalid(p1.x as i16, p1.y as i16, NI_P1Dir);
        if inv1 && nibblesInvalid(p2.x as i16, p2.y as i16, NI_P2Dir) {
            Some((1, 1))
        } else if inv1 {
            Some((1, 0))
        } else if nibblesInvalid(p2.x as i16, p2.y as i16, NI_P2Dir) {
            Some((0, 1))
        } else if p1 == p2 {
            Some((1, 1))
        } else {
            None
        }
    } else if nibblesInvalid(p1.x as i16, p1.y as i16, NI_P1Dir) {
        Some((1, 0))
    } else {
        None
    };

    if let Some((l1, l2)) = died {
        nibblesDecLives(l1, l2);
    } else {
        let mut j = false;
        let i = NI_Screen[p1.x as usize][p1.y as usize] as i32;
        if i >= 16 {
            NI_P1Score = NI_P1Score.wrapping_add((i & 15) * 999 * (NI_Level as i32 + 1));
            nibblesEraseNumber();
            j = true;
            NI_P1NoClear = NI_P1Len >> 1;
        }

        if twoPlayers {
            let i = NI_Screen[NI_P2[0].x as usize][NI_P2[0].y as usize] as i32;
            if i >= 16 {
                NI_P2Score = NI_P2Score.wrapping_add((i & 15) * 999 * (NI_Level as i32 + 1));
                nibblesEraseNumber();
                j = true;
                NI_P2NoClear = NI_P2Len >> 1;
            }
        }

        NI_P1Score = NI_P1Score.wrapping_sub(17);
        if twoPlayers {
            NI_P2Score = NI_P2Score.wrapping_sub(17);
        }

        NI_P1Score = NI_P1Score.max(0);
        NI_P2Score = NI_P2Score.max(0);

        if config.NI_Surround == 0 {
            if NI_P1NoClear > 0 && NI_P1Len < 255 {
                NI_P1NoClear -= 1;
                NI_P1Len += 1;
            } else {
                let t = NI_P1[NI_P1Len as usize];
                setNibbleDot(t.x, t.y, 0);
            }

            if twoPlayers {
                if NI_P2NoClear > 0 && NI_P2Len < 255 {
                    NI_P2NoClear -= 1;
                    NI_P2Len += 1;
                } else {
                    let t = NI_P2[NI_P2Len as usize];
                    setNibbleDot(t.x, t.y, 0);
                }
            }
        }

        setNibbleDot(NI_P1[0].x, NI_P1[0].y, 6);
        if twoPlayers {
            setNibbleDot(NI_P2[0].x, NI_P2[0].y, 5);
        }

        if j && config.NI_Surround == 0 {
            if NI_Number == 9 {
                nibblesNewLevel();
                NI_CurTick60Hz = NI_CurSpeed60Hz;
                return;
            }

            nibblesGenNewNumber();
        }
    }

    // NoMove:
    NI_CurTick60Hz = NI_CurSpeed60Hz;
    drawScoresLives();
}

#[no_mangle]
pub unsafe extern "C" fn showNibblesScreen() {
    if ui.extendedPatternEditor {
        exitPatternEditorExtended();
    }

    hideTopScreen();
    ui.nibblesShown = true;

    drawFramework(0, 0, 632, 3, FRAMEWORK_TYPE1);
    drawFramework(0, 3, 148, 49, FRAMEWORK_TYPE1);
    drawFramework(0, 52, 148, 49, FRAMEWORK_TYPE1);
    drawFramework(0, 101, 148, 72, FRAMEWORK_TYPE1);
    drawFramework(148, 3, 417, 170, FRAMEWORK_TYPE1);
    drawFramework(150, 5, 413, 166, FRAMEWORK_TYPE2);
    drawFramework(565, 3, 67, 170, FRAMEWORK_TYPE1);

    bigTextOutShadow(4, 6, PAL_FORGRND, PAL_DSKTOP2, c"Player 1".as_ptr());
    bigTextOutShadow(4, 55, PAL_FORGRND, PAL_DSKTOP2, c"Player 2".as_ptr());

    let shadow = |x: u16, y: u16, t: &CStr| textOutShadow(x, y, PAL_FORGRND, PAL_DSKTOP2, t.as_ptr());
    shadow(4, 27, c"Score");
    shadow(4, 75, c"Score");
    shadow(4, 39, c"Lives");
    shadow(4, 87, c"Lives");
    shadow(18, 106, c"1 player");
    shadow(18, 120, c"2 players");
    shadow(20, 135, c"Surround");
    shadow(20, 148, c"Grid");
    shadow(20, 161, c"Wrap");
    shadow(80, 105, c"Difficulty:");
    shadow(93, 118, c"Novice");
    shadow(93, 132, c"Average");
    shadow(93, 146, c"Pro");
    shadow(93, 160, c"Triton");

    drawScoresLives();

    blitFast(569, 7, bmp.nibblesLogo, 59, 91);

    showPushButton(PB_NIBBLES_PLAY);
    showPushButton(PB_NIBBLES_HELP);
    showPushButton(PB_NIBBLES_HIGHS);
    showPushButton(PB_NIBBLES_EXIT);

    checkBoxes[CB_NIBBLES_SURROUND as usize].checked = config.NI_Surround != 0;
    checkBoxes[CB_NIBBLES_GRID as usize].checked = config.NI_Grid != 0;
    checkBoxes[CB_NIBBLES_WRAP as usize].checked = config.NI_Wrap != 0;
    showCheckBox(CB_NIBBLES_SURROUND);
    showCheckBox(CB_NIBBLES_GRID);
    showCheckBox(CB_NIBBLES_WRAP);

    uncheckRadioButtonGroup(RB_GROUP_NIBBLES_PLAYERS);
    let rb = if config.NI_NumPlayers == 0 { RB_NIBBLES_1PLAYER } else { RB_NIBBLES_2PLAYERS };
    radioButtons[rb as usize].state = RADIOBUTTON_CHECKED;
    showRadioButtonGroup(RB_GROUP_NIBBLES_PLAYERS);

    uncheckRadioButtonGroup(RB_GROUP_NIBBLES_DIFFICULTY);
    let rb = match config.NI_Speed {
        1 => RB_NIBBLES_AVERAGE,
        2 => RB_NIBBLES_PRO,
        3 => RB_NIBBLES_TRITON,
        _ => RB_NIBBLES_NOVICE,
    };
    radioButtons[rb as usize].state = RADIOBUTTON_CHECKED;
    showRadioButtonGroup(RB_GROUP_NIBBLES_DIFFICULTY);
}

#[no_mangle]
pub unsafe extern "C" fn hideNibblesScreen() {
    hidePushButton(PB_NIBBLES_PLAY);
    hidePushButton(PB_NIBBLES_HELP);
    hidePushButton(PB_NIBBLES_HIGHS);
    hidePushButton(PB_NIBBLES_EXIT);

    hideRadioButtonGroup(RB_GROUP_NIBBLES_PLAYERS);
    hideRadioButtonGroup(RB_GROUP_NIBBLES_DIFFICULTY);

    hideCheckBox(CB_NIBBLES_SURROUND);
    hideCheckBox(CB_NIBBLES_GRID);
    hideCheckBox(CB_NIBBLES_WRAP);

    ui.nibblesShown = false;
}

#[no_mangle]
pub unsafe extern "C" fn exitNibblesScreen() {
    hideNibblesScreen();
    showTopScreen(RESTORE_SCREENS);
}

// PUSH BUTTONS

#[no_mangle]
pub unsafe extern "C" fn nibblesPlay() {
    if editor.NI_Play
        && okBox(2, c"Nibbles request".as_ptr(), c"Restart current game of Nibbles?".as_ptr(), None) != 1
    {
        return;
    }

    if config.NI_Surround != 0 && config.NI_NumPlayers == 0 {
        message(c"Nibbles message", c"Surround mode is not appropriate in one-player mode.");
        return;
    }

    if wallColorsAreCloseToBlack() {
        message(c"Nibbles warning", c"The Desktop/Button colors are set to values that make the walls hard to see!");
    }

    NI_CurSpeed = NI_Speeds[config.NI_Speed as usize];

    // adjust for 70Hz -> 60Hz countdown frames (this is not exact, but we don't want fractional numbers aka. frame skipping)
    NI_CurSpeed60Hz = scale_vblank_delta_rev(NI_CurSpeed);
    NI_CurTick60Hz = scale_vblank_delta_rev(NI_Speeds[2]);

    editor.NI_Play = true;
    NI_P1Score = 0;
    NI_P2Score = 0;
    NI_P1Lives = 5;
    NI_P2Lives = 5;
    NI_Level = 0;

    newNibblesGame();
}

#[no_mangle]
pub unsafe extern "C" fn nibblesHelp() {
    if editor.NI_Play {
        message(c"System message", c"Help is not available during play.");
        return;
    }

    clearRect(152, 7, 409, 162);

    bigTextOut(160, 10, PAL_FORGRND, c"Fasttracker Nibbles Help".as_ptr());
    for (i, t) in NI_HelpText.iter().enumerate() {
        textOut(160, 36 + (11 * i as u16), PAL_BUTTONS, t.as_ptr());
    }
}

unsafe fn ask_quit() {
    if okBox(2, c"System request".as_ptr(), c"Quit current game of Nibbles?".as_ptr(), None) == 1 {
        editor.NI_Play = false;
        exitNibblesScreen();
    }
}

#[no_mangle]
pub unsafe extern "C" fn nibblesExit() {
    if editor.NI_Play {
        ask_quit();
        return;
    }

    exitNibblesScreen();
}

// RADIO BUTTONS

#[no_mangle]
pub unsafe extern "C" fn nibblesSet1Player() {
    config.NI_NumPlayers = 0;
    checkRadioButton(RB_NIBBLES_1PLAYER);
}

#[no_mangle]
pub unsafe extern "C" fn nibblesSet2Players() {
    config.NI_NumPlayers = 1;
    checkRadioButton(RB_NIBBLES_2PLAYERS);
}

#[no_mangle]
pub unsafe extern "C" fn nibblesSetNovice() {
    config.NI_Speed = 0;
    checkRadioButton(RB_NIBBLES_NOVICE);
}

#[no_mangle]
pub unsafe extern "C" fn nibblesSetAverage() {
    config.NI_Speed = 1;
    checkRadioButton(RB_NIBBLES_AVERAGE);
}

#[no_mangle]
pub unsafe extern "C" fn nibblesSetPro() {
    config.NI_Speed = 2;
    checkRadioButton(RB_NIBBLES_PRO);
}

#[no_mangle]
pub unsafe extern "C" fn nibblesSetTriton() {
    config.NI_Speed = 3;
    checkRadioButton(RB_NIBBLES_TRITON);
}

// CHECK BOXES

#[no_mangle]
pub unsafe extern "C" fn nibblesToggleSurround() {
    config.NI_Surround ^= 1;
    checkBoxes[CB_NIBBLES_SURROUND as usize].checked = config.NI_Surround != 0;
    showCheckBox(CB_NIBBLES_SURROUND);
}

#[no_mangle]
pub unsafe extern "C" fn nibblesToggleGrid() {
    config.NI_Grid ^= 1;
    checkBoxes[CB_NIBBLES_GRID as usize].checked = config.NI_Grid != 0;
    showCheckBox(CB_NIBBLES_GRID);

    if editor.NI_Play {
        redrawNibblesScreen();
    }
}

#[no_mangle]
pub unsafe extern "C" fn nibblesToggleWrap() {
    config.NI_Wrap ^= 1;
    checkBoxes[CB_NIBBLES_WRAP as usize].checked = config.NI_Wrap != 0;
    showCheckBox(CB_NIBBLES_WRAP);
}

// GLOBAL FUNCTIONS

#[no_mangle]
pub unsafe extern "C" fn nibblesKeyAdministrator(scancode: c_int) {
    match scancode {
        SDL_SCANCODE_ESCAPE => ask_quit(),

        // player 1
        SDL_SCANCODE_RIGHT => nibblesAddBuffer(0, 0),
        SDL_SCANCODE_UP => nibblesAddBuffer(0, 1),
        SDL_SCANCODE_LEFT => nibblesAddBuffer(0, 2),
        SDL_SCANCODE_DOWN => nibblesAddBuffer(0, 3),

        // player 2
        SDL_SCANCODE_D => nibblesAddBuffer(1, 0),
        SDL_SCANCODE_W => nibblesAddBuffer(1, 1),
        SDL_SCANCODE_A => nibblesAddBuffer(1, 2),
        SDL_SCANCODE_S => nibblesAddBuffer(1, 3),

        _ => {}
    }
}

/// The cheat codes, typed while holding left Shift+Ctrl+Alt: "skip" during
/// a game (next level), "triton" otherwise (eternal lives on/off). Returns
/// true while those are held (no other key handling).
#[no_mangle]
pub unsafe extern "C" fn testNibblesCheatCodes(keycode: i32) -> bool {
    if !(keyb.leftShiftPressed && keyb.leftCtrlPressed && keyb.leftAltPressed) {
        return false; // SHIFT+CTRL+ALT not held down, test other keys
    }

    let code = if editor.NI_Play { nibblesCheatCode1 } else { nibblesCheatCode2 };
    let codeLen = code.len() - 1;

    // (the index can be past the end of the shorter code when switching
    // between playing and not; the C then read past it; this reads 0)
    let idx = NI_CheatIndex as usize;
    nibblesCheatBuffer[idx & 15] = keycode as u8;
    if nibblesCheatBuffer[idx & 15] != code.get(idx).copied().unwrap_or(0) {
        NI_CheatIndex = 0; // start over again, one letter didn't match
        return true;
    }

    NI_CheatIndex += 1;
    if NI_CheatIndex as usize == codeLen {
        // cheat code was successfully entered
        NI_CheatIndex = 0;

        if editor.NI_Play {
            nibblesNewLevel();
        } else {
            NI_EternalLives ^= true;
            let text = if NI_EternalLives { c"Eternal lives activated!" } else { c"Eternal lives deactivated!" };
            message(c"Triton productions declares:", text);
        }
    }

    true // SHIFT+CTRL+ALT held down, don't test other keys
}

#[no_mangle]
pub unsafe extern "C" fn pbNibbles() {
    showNibblesScreen();
}

/// Tests: the game state as text (same format as the reference's
/// `ref_nibblesDump()` hook in build.rs).
#[cfg(all(test, ft2_ref_nibbles))]
pub(crate) unsafe fn test_dump() -> String {
    let mut s = format!(
        "eternal={} cheat={} speed={} tick={} speed60={} level={} dir={},{} len={},{} num={} at={},{} noclear={},{} lives={},{} score={},{} buf={}:{:?},{}:{:?}\n",
        NI_EternalLives as i32, NI_CheatIndex, NI_CurSpeed, NI_CurTick60Hz, NI_CurSpeed60Hz, NI_Level, NI_P1Dir, NI_P2Dir,
        NI_P1Len, NI_P2Len, NI_Number, NI_NumberX, NI_NumberY, NI_P1NoClear, NI_P2NoClear, NI_P1Lives, NI_P2Lives,
        NI_P1Score, NI_P2Score, nibblesBuffer[0].length, nibblesBuffer[0].data, nibblesBuffer[1].length, nibblesBuffer[1].data
    );
    for x in 0..51 {
        for y in 0..23 {
            s += &format!("{:02x}", NI_Screen[x][y]);
        }
    }
    s += "\n";
    for i in 0..256 {
        s += &format!("{},{} {},{};", NI_P1[i].x, NI_P1[i].y, NI_P2[i].x, NI_P2[i].y);
    }
    s
}
