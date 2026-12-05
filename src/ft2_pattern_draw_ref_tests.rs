//! Differential test: pattern drawing (`ft2_pattern_draw.rs`) against the
//! original `ft2_pattern_draw.c` (the "pattdraw" reference group, own
//! statics). Each step draws a random pattern view with both: random
//! pattern data (sometimes an unallocated pattern), row count, current row,
//! channel count/offset, cursor, block mark, the pattern font and every
//! pattern option (stretch, framework, volume column, hex, line light,
//! alternative layout, instrument zeroes, flats, channel numbers, extended
//! editor, channel scroll bar). Plus pattTwoHexOut() at random places. The
//! screen, ui, editor and the widgets must match.

#![allow(static_mut_refs, non_snake_case)]

use std::ffi::c_int;

use crate::ft2_bmp::loadBMPs;
use crate::ft2_config::config;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_pattern_draw::*;
use crate::ft2_replayer::{pattern, patternNumRows, Note, MAX_CHANNELS, MAX_PATT_LEN};
use crate::ft2_structs::{cursor, editor, ui};
use crate::ft2_tables::{maxVisibleChans1, maxVisibleChans2};
use crate::ft2_video::{setupSprites, video, PAL_NUM};
use crate::widgets::checkboxes::checkBoxes;
use crate::widgets::pushbuttons::pushButtons;
use crate::widgets::radiobuttons::radioButtons;
use crate::widgets::scrollbars::scrollBars;
use crate::widgets::textboxes::textBoxes;

const FB_LEN: usize = SCREEN_W * SCREEN_H;
const NUM_TEST_PATTERNS: usize = 4;

extern "C" {
    fn ref_updatePattFontPtrs();
    fn ref_writePattern(currRow: i32, currPattern: i32);
    fn ref_pattTwoHexOut(xPos: u32, yPos: u32, val: u8, color: u32);

    fn SDL_Init(flags: u32) -> c_int;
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
    fn chance(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
}

fn bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

unsafe fn copy_into<T>(dst: &mut T, src: &[u8]) {
    std::ptr::copy_nonoverlapping(src.as_ptr(), dst as *mut T as *mut u8, std::mem::size_of::<T>());
}

struct Shared {
    fb: Vec<u32>,
    ui: Vec<u8>,
    editor: Vec<u8>,
    widgets: Vec<u8>,
}

unsafe fn widgets() -> Vec<u8> {
    [bytes(&pushButtons), bytes(&radioButtons), bytes(&checkBoxes), bytes(&scrollBars), bytes(&textBoxes)].concat()
}

unsafe fn save(fb: &[u32]) -> Shared {
    Shared { fb: fb.to_vec(), ui: bytes(&ui).to_vec(), editor: bytes(&editor).to_vec(), widgets: widgets() }
}

unsafe fn restore(s: &Shared, fb: &mut [u32]) {
    fb.copy_from_slice(&s.fb);
    copy_into(&mut ui, &s.ui);
    copy_into(&mut editor, &s.editor);
    let mut o = 0;
    let mut take = |n: usize| {
        let r = &s.widgets[o..o + n];
        o += n;
        r
    };
    copy_into(&mut pushButtons, take(std::mem::size_of_val(&pushButtons)));
    copy_into(&mut radioButtons, take(std::mem::size_of_val(&radioButtons)));
    copy_into(&mut checkBoxes, take(std::mem::size_of_val(&checkBoxes)));
    copy_into(&mut scrollBars, take(std::mem::size_of_val(&scrollBars)));
    copy_into(&mut textBoxes, take(std::mem::size_of_val(&textBoxes)));
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Pattern { row: i32, patt: i32 },
    TwoHex { x: u32, y: u32, val: u8, color: u32 },
}

unsafe fn run_op(op: Op, rust: bool) {
    match op {
        Op::Pattern { row, patt } => {
            if rust {
                updatePattFontPtrs();
                writePattern(row, patt);
            } else {
                ref_updatePattFontPtrs();
                ref_writePattern(row, patt);
            }
        }
        Op::TwoHex { x, y, val, color } => {
            if rust {
                updatePattFontPtrs();
                pattTwoHexOut(x, y, val, color);
            } else {
                ref_updatePattFontPtrs();
                ref_pattTwoHexOut(x, y, val, color);
            }
        }
    }
}

unsafe fn step(op: Op, fb: &mut [u32], ctx: &dyn Fn() -> String) {
    let before = save(fb);
    run_op(op, false);
    let c = save(fb);
    restore(&before, fb);
    run_op(op, true);
    let r = save(fb);

    if c.fb != r.fb {
        let i = (0..FB_LEN).find(|&i| c.fb[i] != r.fb[i]).unwrap();
        panic!("{}: framebuffer differs at ({}, {})", ctx(), i % SCREEN_W, i / SCREEN_W);
    }
    assert!(c.ui == r.ui, "{}: ui differs", ctx());
    assert!(c.editor == r.editor, "{}: editor differs", ctx());
    assert!(c.widgets == r.widgets, "{}: widgets differ", ctx());
}

fn random_note(r: &mut Rng) -> Note {
    if r.chance(3) {
        return Note { note: 0, instr: 0, vol: 0, efx: 0, efxData: 0 };
    }
    let note = match r.below(20) {
        0 => 0,
        1 | 2 => 97,                    // key off
        3 => 98 + r.below(158) as u8, // (invalid: drawn as empty)
        _ => 1 + r.below(96) as u8,
    };
    let instr = if r.chance(3) { 0 } else { r.below(256) as u8 };
    let vol = if r.chance(3) { 0 } else { r.below(256) as u8 };
    let (efx, efxData) = if r.chance(3) { (0, 0) } else { (r.below(36) as u8, r.below(256) as u8) };
    Note { note, instr, vol, efx, efxData }
}

fn random_pattern(r: &mut Rng, data: &mut [Note]) {
    let density = 1 + r.below(4);
    for n in data.iter_mut() {
        *n = if r.below(4) < density { random_note(r) } else { Note { note: 0, instr: 0, vol: 0, efx: 0, efxData: 0 } };
    }
}

#[test]
fn pattern_draw_matches_c() {
    let _g = crate::test_support::lock_globals();
    let steps: usize = std::env::var("FT2_TEST_PATTDRAW_STEPS").ok().and_then(|v| v.parse().ok()).unwrap_or(20000);
    let verbose = std::env::var_os("FT2_TEST_VERBOSE").is_some();
    let mut r = Rng(0x9A77_D2A3);

    unsafe {
        assert_eq!(SDL_Init(0x4000), 0);
        assert!(loadBMPs());
        assert!(setupSprites());
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved = save(&fb);
        let saved_palette = video.palette;
        let saved_config = bytes(&config).to_vec();
        let saved_cursor = bytes(&cursor).to_vec();
        let saved_mark = pattMark;
        let saved_patterns: Vec<(*mut Note, i16)> =
            (0..NUM_TEST_PATTERNS).map(|i| (pattern[i], patternNumRows[i])).collect();

        video.frameBuffer = fb.as_mut_ptr();
        // palette index in the top byte, as setPalette() makes them
        for i in 0..PAL_NUM {
            video.palette[i] = ((i as u32) << 24) | (r.next() as u32 & 0xFFFFFF);
        }
        crate::widgets::scrollbars::initializeScrollBars();

        let mut data: Vec<Vec<Note>> = (0..NUM_TEST_PATTERNS)
            .map(|_| vec![Note { note: 0, instr: 0, vol: 0, efx: 0, efxData: 0 }; MAX_PATT_LEN * MAX_CHANNELS])
            .collect();
        for (i, d) in data.iter_mut().enumerate() {
            random_pattern(&mut r, d);
            // pattern 3 stays unallocated
            pattern[i] = if i == 3 { std::ptr::null_mut() } else { d.as_mut_ptr() };
        }

        let mut counts = [0usize; 4];
        for s in 0..steps {
            // the screen under the pattern (palette indices 0..15, as drawn by the GUI)
            if s % 50 == 0 {
                for px in fb.iter_mut() {
                    let v = r.next();
                    *px = ((v as u32 >> 8) & 0xF) << 24 | (v >> 32) as u32 & 0xFFFFFF;
                }
            }
            if r.chance(200) {
                let i = r.below(3) as usize;
                random_pattern(&mut r, &mut data[i]);
            }

            // options
            config.ptnStretch = r.below(2) as u8;
            config.ptnFrmWrk = r.below(2) as u8;
            config.ptnShowVolColumn = r.below(2) as u8;
            config.ptnLineLight = r.below(2) as u8;
            config.ptnHex = r.below(2) as u8;
            config.ptnAlternativeLayout = r.below(2) as u8;
            config.ptnInstrZero = r.below(2) as u8;
            config.ptnChnNumbers = r.below(2) as u8;
            config.ptnAcc = r.below(2) as i16;
            config.ptnFont = r.below(4) as i16;
            config.ptnMaxChannels = r.below(4) as _;
            ui.extendedPatternEditor = r.chance(2);

            // channels (as the pattern editor sets them up)
            ui.maxVisibleChannels = if config.ptnShowVolColumn != 0 {
                maxVisibleChans1[config.ptnMaxChannels as usize]
            } else {
                maxVisibleChans2[config.ptnMaxChannels as usize]
            } as u8;
            let numChannels = 2 + 2 * r.below(16) as u8;
            ui.numChannelsShown = numChannels.min(ui.maxVisibleChannels);
            ui.pattChanScrollShown = if r.chance(20) { r.chance(2) } else { numChannels > ui.maxVisibleChannels };
            ui.channelOffset = r.below((numChannels - ui.numChannelsShown) as u64 + 1) as u8;
            cursor.ch = ui.channelOffset + r.below(ui.numChannelsShown as u64) as u8;
            cursor.object = loop {
                let o = r.below(8) as i8;
                if config.ptnShowVolColumn != 0 || !(3..=4).contains(&o) {
                    break o;
                }
            };

            // pattern, rows
            let patt = r.below(NUM_TEST_PATTERNS as u64) as i32;
            let numRows: i32 = match r.below(5) {
                0 => 1 + r.below(8) as i32,
                1 => 256,
                2 => 64,
                _ => 1 + r.below(256) as i32,
            };
            patternNumRows[patt as usize] = numRows as i16;
            let row = r.below(numRows as u64) as i32;

            // block mark
            pattMark = if r.chance(3) {
                PattMark::default()
            } else {
                let mut x = [r.below(numChannels as u64) as i16, r.below(numChannels as u64) as i16];
                x.sort();
                let mut y = [r.below(numRows as u64 + 1) as i16, r.below(numRows as u64 + 1) as i16];
                y.sort();
                if r.chance(15) {
                    y.reverse(); // (the "buggy FT2 code" case)
                }
                PattMark { markX1: x[0], markX2: x[1], markY1: y[0], markY2: y[1] }
            };
            if pattMark.markY1 != pattMark.markY2 {
                counts[1] += 1;
            }
            if pattern[patt as usize].is_null() {
                counts[2] += 1;
            }

            let op = if r.chance(10) {
                counts[3] += 1;
                Op::TwoHex {
                    x: r.below((SCREEN_W - 16) as u64) as u32,
                    y: r.below((SCREEN_H - 8) as u64) as u32,
                    val: r.below(256) as u8,
                    color: video.palette[r.below(PAL_NUM as u64) as usize],
                }
            } else {
                counts[0] += 1;
                Op::Pattern { row, patt }
            };
            let ctx = || {
                format!(
                    "step {s} ({op:?}, rows {numRows}, chans {}/{} offs {} max {}, cursor {}/{}, mark {:?}, stretch {} frm {} vol {} alt {} ext {} scroll {} font {})",
                    ui.numChannelsShown, numChannels, ui.channelOffset, ui.maxVisibleChannels, cursor.ch, cursor.object,
                    pattMark, config.ptnStretch, config.ptnFrmWrk, config.ptnShowVolColumn, config.ptnAlternativeLayout,
                    ui.extendedPatternEditor, ui.pattChanScrollShown, { config.ptnFont }
                )
            };
            if verbose {
                eprintln!("{}", ctx());
            }
            step(op, &mut fb, &ctx);
        }
        eprintln!(
            "pattern draw: {steps} steps identical ({} pattern views, {} with a block mark, {} of an unallocated pattern; {} pattTwoHexOut)",
            counts[0], counts[1], counts[2], counts[3]
        );

        for (i, (p, n)) in saved_patterns.into_iter().enumerate() {
            pattern[i] = p;
            patternNumRows[i] = n;
        }
        pattMark = saved_mark;
        copy_into(&mut cursor, &saved_cursor);
        copy_into(&mut config, &saved_config);
        video.palette = saved_palette;
        restore(&saved, &mut fb);
        video.frameBuffer = saved_fb;
        updatePattFontPtrs();
    }
}
