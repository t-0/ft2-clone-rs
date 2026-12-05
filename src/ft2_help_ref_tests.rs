//! Differential test: the help screen (`ft2_help.rs`) against the original
//! `ft2_help.c` (the "help" reference group, own statics and its own copy
//! of the help data). The help data built from FT2.HLP and the parsed pages
//! must match; then both run in lockstep through random steps (show, hide,
//! exit, subjects, scrolling with the buttons and the scroll bar), comparing
//! state, screen and widgets.

#![allow(static_mut_refs, non_snake_case)]

use std::ffi::{c_char, CStr};

use crate::ft2_bmp::loadBMPs;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_help::*;
use crate::ft2_mouse::{mouse, OBJECT_ID_NONE};
use crate::ft2_structs::ui;
use crate::ft2_video::{setupSprites, video, PAL_NUM};
use crate::widgets::checkboxes::checkBoxes;
use crate::widgets::pushbuttons::pushButtons;
use crate::widgets::radiobuttons::radioButtons;
use crate::widgets::scrollbars::{scrollBars, SB_HELP_SCROLL};
use crate::widgets::textboxes::textBoxes;

const FB_LEN: usize = SCREEN_W * SCREEN_H;

extern "C" {
    fn ref_helpDump() -> *const c_char;
    fn ref_helpData(len: *mut i32) -> *const u8;
    fn ref_helpScrollUp();
    fn ref_helpScrollDown();
    fn ref_helpScrollSetPos(pos: u32);
    fn ref_showHelpScreen();
    fn ref_hideHelpScreen();
    fn ref_exitHelpScreen();
    fn ref_initFTHelp();
    fn ref_rbHelpFeatures();
    fn ref_rbHelpEffects();
    fn ref_rbHelpKeybindings();
    fn ref_rbHelpHowToUseFT2();
    fn ref_rbHelpFAQ();
    fn ref_rbHelpKnownBugs();
    fn updatePattFontPtrs();
}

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

fn bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

unsafe fn widgets() -> Vec<u8> {
    [bytes(&pushButtons), bytes(&radioButtons), bytes(&checkBoxes), bytes(&scrollBars), bytes(&textBoxes)].concat()
}

unsafe fn set_widgets(w: &[u8]) {
    let mut o = 0;
    macro_rules! take {
        ($t:expr) => {{
            let n = std::mem::size_of_val(&$t);
            std::ptr::copy_nonoverlapping(w[o..o + n].as_ptr(), std::ptr::addr_of_mut!($t) as *mut u8, n);
            #[allow(unused_assignments)]
            {
                o += n;
            }
        }};
    }
    take!(pushButtons);
    take!(radioButtons);
    take!(checkBoxes);
    take!(scrollBars);
    take!(textBoxes);
}

unsafe fn run_op(op: u64, pos: u32, rust: bool) {
    macro_rules! both {
        ($f:ident($($a:expr),*), $rf:ident) => {
            if rust { $f($($a),*) } else { $rf($($a),*) }
        };
    }
    scrollBars[SB_HELP_SCROLL as usize].callbackFunc = Some(if rust { helpScrollSetPos } else { ref_helpScrollSetPos });
    match op {
        0 => both!(showHelpScreen(), ref_showHelpScreen),
        1 => both!(hideHelpScreen(), ref_hideHelpScreen),
        2 => both!(exitHelpScreen(), ref_exitHelpScreen),
        3 => both!(rbHelpFeatures(), ref_rbHelpFeatures),
        4 => both!(rbHelpEffects(), ref_rbHelpEffects),
        5 => both!(rbHelpKeybindings(), ref_rbHelpKeybindings),
        6 => both!(rbHelpHowToUseFT2(), ref_rbHelpHowToUseFT2),
        7 => both!(rbHelpFAQ(), ref_rbHelpFAQ),
        8 => both!(rbHelpKnownBugs(), ref_rbHelpKnownBugs),
        9..=12 => both!(helpScrollDown(), ref_helpScrollDown),
        13..=15 => both!(helpScrollUp(), ref_helpScrollUp),
        _ => both!(helpScrollSetPos(pos), ref_helpScrollSetPos),
    }
    scrollBars[SB_HELP_SCROLL as usize].callbackFunc = Some(helpScrollSetPos);
}

#[test]
fn help_matches_c() {
    let _g = crate::test_support::lock_globals();
    let steps: usize = std::env::var("FT2_TEST_HELP_STEPS").ok().and_then(|v| v.parse().ok()).unwrap_or(4000);
    let mut r = Rng(0x4E1F_0042);

    unsafe {
        // the help data built from FT2.HLP = the C's helpData[]
        let mut len = 0;
        let p = ref_helpData(&mut len);
        assert!(std::slice::from_raw_parts(p, len as usize) == test_help_data().as_slice(), "help data differs");

        assert!(loadBMPs());
        assert!(setupSprites());
        updatePattFontPtrs();
        let mut fb = vec![0u32; FB_LEN];
        let saved = (video.frameBuffer, std::ptr::read(&ui), widgets(), std::ptr::read(&crate::ft2_replayer::song));
        video.frameBuffer = fb.as_mut_ptr();
        for i in 0..PAL_NUM {
            video.palette[i] = ((i as u32) << 24) | (0x30507 * i as u32 & 0xFFFFFF);
        }
        crate::test_support::zero_ui();
        crate::scopes::ft2_scopes::stopAllScopes();
        crate::ft2_replayer::songPlaying = false;
        crate::ft2_replayer::song.songLength = 1;
        crate::widgets::scrollbars::initializeScrollBars();
        mouse.lastUsedObjectID = OBJECT_ID_NONE;

        let dumpC = || CStr::from_ptr(ref_helpDump()).to_string_lossy().into_owned();
        ref_initFTHelp();
        initFTHelp();
        let (c, rs) = (dumpC(), test_dump());
        if c != rs {
            let (cl, rl): (Vec<&str>, Vec<&str>) = (c.lines().collect(), rs.lines().collect());
            let i = (0..cl.len().max(rl.len())).find(|&i| cl.get(i) != rl.get(i)).unwrap();
            panic!("parsed help differs at line {i}:\n  C:    {:?}\n  Rust: {:?}", cl.get(i), rl.get(i));
        }
        let pages = c.lines().count() - 1;

        let mut counts = [0usize; 17];
        for step in 0..steps {
            let op = r.below(17);
            let pos = r.below(400) as u32;
            counts[op as usize] += 1;

            let (fb0, ui0, w0) = (fb.clone(), std::ptr::read(&ui), widgets());
            run_op(op, pos, false);
            let (fbC, uiC, wC, dC) = (fb.clone(), bytes(&ui).to_vec(), widgets(), dumpC());
            fb.copy_from_slice(&fb0);
            std::ptr::write(&mut ui, ui0);
            set_widgets(&w0);
            run_op(op, pos, true);

            let ctx = format!("step {step} (op {op}, pos {pos})");
            assert_eq!(dC.lines().next(), test_dump().lines().next(), "{ctx}: state differs");
            if fb != fbC {
                let i = (0..FB_LEN).find(|&i| fb[i] != fbC[i]).unwrap();
                panic!("{ctx}: framebuffer differs at ({}, {})", i % SCREEN_W, i / SCREEN_W);
            }
            assert!(uiC == bytes(&ui), "{ctx}: ui differs");
            assert!(wC == widgets(), "{ctx}: widgets differ");
        }
        eprintln!("help: {pages} parsed lines and {steps} steps identical (ops {counts:?})");

        video.frameBuffer = saved.0;
        std::ptr::write(&mut ui, saved.1);
        set_widgets(&saved.2);
        std::ptr::write(&mut crate::ft2_replayer::song, saved.3);
    }
}
