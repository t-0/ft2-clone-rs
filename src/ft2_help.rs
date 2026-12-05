//! The help screen (port of `ft2_help.c`): FT2.HLP parsed into pages of
//! lines (with the original's quirks), and drawing/scrolling them.

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, CStr};

use crate::ft2_pattern_ed::{exitPatternEditorExtended};
use crate::ft2_bmp::bmp;
use crate::ft2_draw::{
    bigTextOut, charWidth, charWidth16, clearRect, drawFramework, textNWidth, textOut, textOutShadow, textWidth, FONT2_CHAR_H,
    FONT2_CHAR_W, FONT2_WIDTH, FRAMEWORK_TYPE1, PAL_DSKTOP2, PAL_FORGRND, SCREEN_W,
};
use crate::ft2_palette::PAL_BUTTONS;
use crate::ft2_structs::ui;
use crate::ft2_video::video;
use crate::widgets::gui::{hideTopScreen, showTopScreen, FRAMEWORK_TYPE2};
use crate::widgets::pushbuttons::{hidePushButton, showPushButton};
use crate::widgets::radiobuttons::{checkRadioButton, hideRadioButtonGroup, radioButtons, showRadioButtonGroup, uncheckRadioButtonGroup, RADIOBUTTON_CHECKED};
use crate::widgets::scrollbars::{hideScrollBar, scrollBarScrollDown, scrollBarScrollUp, setScrollBarEnd, setScrollBarPos, showScrollBar, SB_HELP_SCROLL};
use crate::widgets::sysreqs::okBox;

/// Widget IDs (ft2_pushbuttons.h, ft2_radiobuttons.h)
pub mod ids {
    pub const PB_HELP_EXIT: u16 = 82;
    pub const PB_HELP_SCROLL_UP: u16 = 83;
    pub const PB_HELP_SCROLL_DOWN: u16 = 84;
    pub const RB_GROUP_HELP: u16 = 102;
    pub const RB_HELP_FEATURES: u16 = 0;
    pub const RB_HELP_EFFECTS: u16 = 1;
    pub const RB_HELP_KEYBINDINGS: u16 = 2;
    pub const RB_HELP_HOW_TO_USE_FT2: u16 = 3;
    pub const RB_HELP_FAQ: u16 = 4;
    pub const RB_HELP_KNOWN_BUGS: u16 = 5;
}
use ids::*;

const HELP_LINES: i16 = 15;
const MAX_HELP_LINES: i16 = 768;
const MAX_SUBJ: usize = 10;
const HELP_COLUMN: u16 = 135;
const HELP_WIDTH: i32 = 596 - HELP_COLUMN as i32;
const RESTORE_SCREENS: bool = true;

extern "C" {
}

/// FT2.HLP, as the C's `helpData[]` had it: each line (LF or CRLF
/// terminated) as a length byte followed by the line.
fn help_data() -> Vec<u8> {
    let hlp: &[u8] = include_bytes!("helpdata/FT2.HLP");
    let mut out = Vec::with_capacity(hlp.len());
    let mut rest = hlp;
    while let Some(i) = rest.iter().position(|&c| c == b'\n') {
        let line = rest[..i].strip_suffix(b"\r").unwrap_or(&rest[..i]);
        out.push(line.len() as u8);
        out.extend_from_slice(line);
        rest = &rest[i + 1..];
    }
    out
}

/// One help line (`helpRec`).
#[derive(Clone, Default)]
struct HelpRec {
    bigFont: bool,
    noLine: bool,
    color: u8,
    xPos: i16,
    text: Vec<u8>, // NUL-terminated
}

static mut fHlp_Num: u8 = 0;
static mut fHlp_Line: i16 = 0;
static mut subjLen: [i16; MAX_SUBJ] = [0; MAX_SUBJ];
static mut subjPtrArr: Vec<Vec<HelpRec>> = Vec::new();

/// The C's parser state: fixed 256-byte buffers, since it reads past the
/// end of a line's text (left-over bytes of earlier lines) in places.
struct Parser {
    data: Vec<u8>,
    pos: usize,
    text: [u8; 256],
    text2: [u8; 256], // the line being built ("s2")
    textLine: i16,
    temp: Vec<HelpRec>,
}

fn cstrlen(b: &[u8]) -> usize {
    b.iter().position(|&c| c == 0).unwrap_or(b.len())
}

fn controlCodeToNum(c: &[u8]) -> i16 {
    let d = |x: u8| ((x as i32 - b'0' as i32) % 10) as i16;
    d(c[0]) * 100 + d(c[1]) * 10 + d(c[2])
}

impl Parser {
    fn getLine(&mut self) -> bool {
        if self.pos >= self.data.len() {
            self.text[0] = 0;
            return false;
        }

        let strLen = self.data[self.pos] as usize;
        self.pos += 1;
        self.text[..strLen].copy_from_slice(&self.data[self.pos..self.pos + strLen]);
        self.text[strLen] = 0;
        self.pos += strLen;
        true
    }

    fn rec(&mut self) -> &mut HelpRec {
        let i = self.textLine as usize;
        if i >= self.temp.len() {
            self.temp.resize(i + 1, HelpRec::default());
        }
        &mut self.temp[i]
    }

    /// `addText(&tempText[textLine], xPos, color, s2)`
    fn addText(&mut self, xPos: i16, color: u8) {
        if self.text2[0] == 0 {
            return;
        }

        let n = cstrlen(&self.text2);
        let text = self.text2[..=n].to_vec();
        let t = self.rec();
        t.xPos = xPos;
        t.color = color;
        t.bigFont = false;
        t.noLine = false;
        t.text = text;
        self.text2[0] = 0; // empty old string

        self.textLine += 1;
    }

    fn at(&self, s: usize, code: &[u8; 2]) -> bool {
        self.text[s] == code[0] && self.text[s + 1] == code[1]
    }

    /// `s = ltrim(rtrim(s))`
    fn trim(&mut self, mut s: usize) -> usize {
        if self.text[s] != 0 {
            let n = cstrlen(&self.text[s..]);
            for i in (0..n).rev() {
                if self.text[s + i] != b' ' {
                    self.text[s + i + 1] = 0;
                    break;
                }
            }
        }
        if self.text[s] != 0 {
            while self.text[s] == b' ' {
                s += 1;
            }
        }
        s
    }

    fn s2_width(&self) -> i32 {
        unsafe { textWidth(self.text2.as_ptr() as *const c_char) as i32 }
    }

    fn s2_append(&mut self, src: &[u8]) {
        let n = cstrlen(&self.text2);
        self.text2[n..n + src.len()].copy_from_slice(src);
        self.text2[n + src.len()] = 0;
    }

    /// One subject: until a line starting with "END".
    unsafe fn subject(&mut self) {
        self.textLine = 0;
        let mut currColumn: i16 = 0;
        let mut currColor: u8 = PAL_FORGRND;

        self.getLine();
        let mut s = 0usize;
        while &self.text[s..s + 3] != b"END" {
            if self.text[s] == b';' {
                if !self.getLine() {
                    break;
                }
                s = 0;
                continue;
            }

            if self.at(s, b"@L") {
                // "big font"
                self.addText(currColumn, currColor);
                s += 2;

                if self.at(s, b"@X") {
                    // "change X position"
                    currColumn = controlCodeToNum(&self.text[s + 2..]);
                    s += 5;
                }

                if self.at(s, b"@C") {
                    // "change color"
                    let c = controlCodeToNum(&self.text[s + 2..]) as u8;
                    currColor = if c < 2 { PAL_FORGRND } else { PAL_BUTTONS };
                    s += 5;
                }

                let n = cstrlen(&self.text[s..]);
                let text = self.text[s..=s + n].to_vec();
                let t = self.rec();
                t.xPos = currColumn;
                t.color = currColor;
                t.bigFont = true;
                t.noLine = false;
                t.text = text;
                self.textLine += 1;

                self.rec().noLine = true;
                self.textLine += 1;
            } else {
                if self.text[s] == b'>' {
                    self.addText(currColumn, currColor);
                    s += 1;
                }

                if self.at(s, b"@X") {
                    // "set X position (relative to help X start)"
                    currColumn = controlCodeToNum(&self.text[s + 2..]);
                    s += 5;
                }

                if self.at(s, b"@C") {
                    // "change color"
                    let c = controlCodeToNum(&self.text[s + 2..]) as u8;
                    currColor = if c < 2 { PAL_FORGRND } else { PAL_BUTTONS };
                    s += 5;
                }

                s = self.trim(s);
                if self.text[s] == 0 {
                    self.addText(currColumn, currColor);
                    self.text2[0] = b' ';
                    self.text2[1] = 0;
                    self.addText(currColumn, currColor);
                }

                let mut sLen = cstrlen(&self.text[s..]) as i16;
                let sEnd = s + sLen as usize;
                while s < sEnd {
                    if sLen < 0 {
                        sLen = 0;
                    }

                    let mut i: i16 = 0;
                    while self.text[s + i as usize] != b' ' && i < sLen {
                        i += 1;
                    }
                    i += 1;

                    if self.at(s, b"@T") {
                        // "set absolute X position (in the middle of text)"
                        let k = controlCodeToNum(&self.text[s + 2..]) as i32;
                        s += 5;
                        sLen -= 5;

                        let col = currColumn as i32;
                        while self.s2_width() + charWidth(b' ' as c_char) as i32 + 1 < k - col {
                            self.s2_append(b" ");
                        }

                        let b = self.s2_width() + 1;
                        if b < k - col {
                            let pad = vec![127u8; (k - b - col) as usize]; // one-pixel spacer glyph
                            self.s2_append(&pad);
                        }
                    }

                    let tokenW = textNWidth(self.text.as_ptr().add(s) as *const c_char, i as i32) as i32;
                    if self.s2_width() + tokenW + 2 > HELP_WIDTH - currColumn as i32 {
                        self.addText(currColumn, currColor);
                    }

                    // strncat(s2, s, i)
                    let n = cstrlen(&self.text[s..]).min(i as usize);
                    let token = self.text[s..s + n].to_vec();
                    self.s2_append(&token);

                    s += i as usize;
                    sLen -= i;
                    if self.text[s] == 0 || s >= sEnd {
                        self.s2_append(b" ");
                    }
                }
            }

            if self.textLine >= MAX_HELP_LINES || !self.getLine() {
                break;
            }

            s = 0;
        }
    }
}

unsafe fn readHelp() {
    let mut p = Parser {
        data: help_data(),
        pos: 0,
        text: [0; 256],
        text2: [0; 256],
        textLine: 0,
        temp: vec![HelpRec::default(); MAX_HELP_LINES as usize],
    };

    subjPtrArr = Vec::new();
    for subj in 0..MAX_SUBJ {
        p.subject();
        subjPtrArr.push(p.temp[..p.textLine as usize].to_vec());
        subjLen[subj] = p.textLine;
    }
}

unsafe fn bigTextOutHalf(xPos: u16, yPos: u16, paletteIndex: u8, lowerHalf: bool, text: &[u8]) {
    let mut currX = xPos;
    for &c in text {
        let chr = c & 0x7F;
        if chr == 0 {
            break;
        }

        if chr != b' ' {
            let mut srcPtr = bmp.font2.add(chr as usize * FONT2_CHAR_W);
            if !lowerHalf {
                srcPtr = srcPtr.add((FONT2_CHAR_H / 2) * FONT2_WIDTH);
            }

            let mut dstPtr = video.frameBuffer.add((yPos as usize * SCREEN_W) + currX as usize);
            let pixVal = video.palette[paletteIndex as usize];

            for _ in 0..FONT2_CHAR_H / 2 {
                for x in 0..FONT2_CHAR_W {
                    if *srcPtr.add(x) != 0 {
                        *dstPtr.add(x) = pixVal;
                    }
                }

                srcPtr = srcPtr.add(FONT2_WIDTH);
                dstPtr = dstPtr.add(SCREEN_W);
            }
        }

        currX = currX.wrapping_add(charWidth16(chr as c_char) as u16);
    }
}

unsafe fn writeHelp() {
    let Some(ptr) = subjPtrArr.get(fHlp_Num as usize) else { return };

    let mut i: i16 = 0;
    while i < HELP_LINES {
        let k = i + fHlp_Line;
        if k >= subjLen[fHlp_Num as usize] {
            break;
        }

        let y = (5 + i * 11) as u16;
        clearRect(HELP_COLUMN, y, HELP_WIDTH as u16, 11);

        let r = &ptr[k as usize];
        if r.noLine {
            if i == 0 {
                let prev = &ptr[k as usize - 1];
                bigTextOutHalf(HELP_COLUMN.wrapping_add(prev.xPos as u16), y, PAL_FORGRND, false, &prev.text);
            }
        } else if r.bigFont {
            if i == HELP_LINES - 1 {
                bigTextOutHalf(HELP_COLUMN.wrapping_add(r.xPos as u16), y, PAL_FORGRND, true, &r.text);
                return;
            }

            clearRect(HELP_COLUMN, (5 + (i + 1) * 11) as u16, HELP_WIDTH as u16, 11);
            bigTextOut(HELP_COLUMN.wrapping_add(r.xPos as u16), y, PAL_FORGRND, r.text.as_ptr() as *const c_char);
            i += 1;
        } else {
            textOut(HELP_COLUMN.wrapping_add(r.xPos as u16), y, r.color, r.text.as_ptr() as *const c_char);
        }

        i += 1;
    }
}

#[no_mangle]
pub unsafe extern "C" fn helpScrollUp() {
    if fHlp_Line > 0 {
        scrollBarScrollUp(SB_HELP_SCROLL, 1);
        writeHelp();
    }
}

#[no_mangle]
pub unsafe extern "C" fn helpScrollDown() {
    if fHlp_Line < subjLen[fHlp_Num as usize] - 1 {
        scrollBarScrollDown(SB_HELP_SCROLL, 1);
        writeHelp();
    }
}

#[no_mangle]
pub unsafe extern "C" fn helpScrollSetPos(pos: u32) {
    if fHlp_Line != pos as i16 {
        fHlp_Line = pos as i16;
        writeHelp();
    }
}

#[no_mangle]
pub unsafe extern "C" fn showHelpScreen() {
    if ui.extendedPatternEditor {
        exitPatternEditorExtended();
    }

    hideTopScreen();
    ui.helpScreenShown = true;

    drawFramework(0, 0, 128, 173, FRAMEWORK_TYPE1);
    drawFramework(128, 0, 504, 173, FRAMEWORK_TYPE1);
    drawFramework(130, 2, 479, 169, FRAMEWORK_TYPE2);

    showPushButton(PB_HELP_EXIT);
    showPushButton(PB_HELP_SCROLL_UP);
    showPushButton(PB_HELP_SCROLL_DOWN);

    uncheckRadioButtonGroup(RB_GROUP_HELP);
    let tmpID = match fHlp_Num {
        1 => RB_HELP_EFFECTS,
        2 => RB_HELP_KEYBINDINGS,
        3 => RB_HELP_HOW_TO_USE_FT2,
        4 => RB_HELP_FAQ,
        5 => RB_HELP_KNOWN_BUGS,
        _ => RB_HELP_FEATURES,
    };
    radioButtons[tmpID as usize].state = RADIOBUTTON_CHECKED;

    showRadioButtonGroup(RB_GROUP_HELP);

    showScrollBar(SB_HELP_SCROLL);

    let shadow = |x: u16, y: u16, t: &CStr| textOutShadow(x, y, PAL_FORGRND, PAL_DSKTOP2, t.as_ptr());
    shadow(4, 4, c"Subjects:");
    shadow(21, 19, c"Features");
    shadow(21, 35, c"Effects");
    shadow(21, 51, c"Keybindings");
    shadow(21, 67, c"How to use FT2");
    shadow(21, 83, c"Problems/FAQ");
    shadow(21, 99, c"Known bugs");

    writeHelp();
}

#[no_mangle]
pub unsafe extern "C" fn hideHelpScreen() {
    hidePushButton(PB_HELP_EXIT);
    hidePushButton(PB_HELP_SCROLL_UP);
    hidePushButton(PB_HELP_SCROLL_DOWN);

    hideRadioButtonGroup(RB_GROUP_HELP);
    hideScrollBar(SB_HELP_SCROLL);

    ui.helpScreenShown = false;
}

#[no_mangle]
pub unsafe extern "C" fn exitHelpScreen() {
    hideHelpScreen();
    showTopScreen(RESTORE_SCREENS);
}

unsafe fn setHelpSubject(nr: u8) {
    fHlp_Num = nr;
    fHlp_Line = 0;

    setScrollBarEnd(SB_HELP_SCROLL, subjLen[fHlp_Num as usize] as u32);
    setScrollBarPos(SB_HELP_SCROLL, 0, false);
}

unsafe fn subject(rb: u16, nr: u8) {
    checkRadioButton(rb);
    setHelpSubject(nr);
    writeHelp();
}

#[no_mangle]
pub unsafe extern "C" fn rbHelpFeatures() {
    subject(RB_HELP_FEATURES, 0);
}

#[no_mangle]
pub unsafe extern "C" fn rbHelpEffects() {
    subject(RB_HELP_EFFECTS, 1);
}

#[no_mangle]
pub unsafe extern "C" fn rbHelpKeybindings() {
    subject(RB_HELP_KEYBINDINGS, 2);
}

#[no_mangle]
pub unsafe extern "C" fn rbHelpHowToUseFT2() {
    subject(RB_HELP_HOW_TO_USE_FT2, 3);
}

#[no_mangle]
pub unsafe extern "C" fn rbHelpFAQ() {
    subject(RB_HELP_FAQ, 4);
}

#[no_mangle]
pub unsafe extern "C" fn rbHelpKnownBugs() {
    subject(RB_HELP_KNOWN_BUGS, 5);
}

#[no_mangle]
pub unsafe extern "C" fn initFTHelp() {
    readHelp();
    setHelpSubject(0);
}

#[no_mangle]
pub unsafe extern "C" fn windUpFTHelp() {
    subjPtrArr = Vec::new();
}

/// (kept for the C's "Not enough memory!" path, which can't happen here)
#[allow(dead_code)]
unsafe fn out_of_memory() {
    okBox(0, c"System message".as_ptr(), c"Not enough memory!".as_ptr(), None);
}

/// Tests: the parsed pages and state as text (same format as the
/// reference's `ref_helpDump()` hook in build.rs; for "no line" records,
/// whose other fields the C leaves uninitialized, only the flag).
#[cfg(all(test, ft2_ref_help))]
pub(crate) unsafe fn test_dump() -> String {
    let mut s = format!("num={} line={} lens={:?}\n", fHlp_Num, fHlp_Line, subjLen);
    for (n, subj) in subjPtrArr.iter().enumerate() {
        for (i, r) in subj.iter().enumerate() {
            if r.noLine {
                s += &format!("{n}.{i} noline\n");
            } else {
                s += &format!(
                    "{n}.{i} big={} col={} x={} {}\n",
                    r.bigFont as i32,
                    r.color,
                    r.xPos,
                    String::from_utf8_lossy(&r.text[..cstrlen(&r.text)])
                );
            }
        }
    }
    s
}

/// Tests: the help data built from FT2.HLP.
#[cfg(all(test, ft2_ref_help))]
pub(crate) fn test_help_data() -> Vec<u8> {
    help_data()
}
