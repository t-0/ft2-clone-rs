//! Differential test: screen composition (`gui.rs`) against the original C.
//! The pre-port `ft2_gui.c` is already compiled for the "draw" reference
//! group (as `ref_showTopScreen()` etc.); its screen functions are identical
//! to the ones ported here. Random sequences of showing/hiding the main
//! screens (incl. the top left extension screens) and releasing stuck
//! widgets run on both; each op starts from the same saved state, and the
//! framebuffer, ui flags, widget tables and mouse state must match.
//! Disk Op, about, config, help, nibbles and the top left extension screens
//! (sample/instrument editor extension, transpose, advanced edit, WAV
//! renderer, trim) need their own setup and are left out. Only built when FT2_REF_DIR holds the pre-port copies.

#![allow(static_mut_refs, non_upper_case_globals, non_snake_case)]

use super::checkboxes::*;
use super::gui::*;
use super::pushbuttons::*;
use super::radiobuttons::*;
use super::scrollbars::*;
use super::textboxes::*;
use crate::ft2_bmp::loadBMPs;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_mouse::*;
use crate::ft2_replayer::{instr, pattern, song, songPlaying};
use crate::ft2_structs::{editor, ui, Ui};
use crate::ft2_video::{setupSprites, video, PAL_NUM};

const FB_LEN: usize = SCREEN_W * SCREEN_H;

extern "C" {
    fn ref_unstuckLastUsedGUIElement();
    fn ref_showTopLeftMainScreen(restoreScreens: bool);
    fn ref_hideTopLeftMainScreen();
    fn ref_showTopRightMainScreen();
    fn ref_hideTopRightMainScreen();
    fn ref_setOldTopLeftScreenFlag();
    fn ref_hideTopLeftScreen();
    fn ref_hideTopScreen();
    fn ref_showTopScreen(restoreScreens: bool);
    fn ref_showBottomScreen();
    fn ref_drawGUIOnRunTime();
    fn ref_loadBMPs() -> bool;
    fn updatePattFontPtrs();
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

fn bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

/// Everything the screen functions change (raw copies; restored between sides).
struct State {
    fb: Vec<u32>,
    ui: Ui,
    mouse: Mouse,
    push: [PushButton; NUM_PUSHBUTTONS],
    radio: [RadioButton; NUM_RADIOBUTTONS],
    check: [CheckBox; NUM_CHECKBOXES],
    scroll: [ScrollBar; NUM_SCROLLBARS],
    text: [TextBox; NUM_TEXTBOXES],
}

unsafe fn save(fb: &[u32]) -> State {
    State {
        fb: fb.to_vec(),
        ui: std::ptr::read(&ui),
        mouse: std::ptr::read(&mouse),
        push: std::ptr::read(&pushButtons),
        radio: std::ptr::read(&radioButtons),
        check: std::ptr::read(&checkBoxes),
        scroll: std::ptr::read(&scrollBars),
        text: std::ptr::read(&textBoxes),
    }
}

unsafe fn restore(s: &State, fb: &mut [u32]) {
    fb.copy_from_slice(&s.fb);
    std::ptr::copy_nonoverlapping(&s.ui, &mut ui, 1);
    std::ptr::copy_nonoverlapping(&s.mouse, &mut mouse, 1);
    std::ptr::copy_nonoverlapping(&s.push, &mut pushButtons, 1);
    std::ptr::copy_nonoverlapping(&s.radio, &mut radioButtons, 1);
    std::ptr::copy_nonoverlapping(&s.check, &mut checkBoxes, 1);
    std::ptr::copy_nonoverlapping(&s.scroll, &mut scrollBars, 1);
    std::ptr::copy_nonoverlapping(&s.text, &mut textBoxes, 1);
}

/// Random ui flags for the screens this test can show.
unsafe fn random_flags(r: &mut Rng) {
    // (no top left extension screens: they are C and need a loaded instrument,
    // sample etc.; the Rust only picks which one to draw)
    ui.oldTopLeftScreen = 0;
    ui.patternEditorShown = r.below(2) == 0;
    ui.extendedPatternEditor = r.below(4) == 0;
    ui.scopesShown = r.below(2) == 0;
    ui.instrSwitcherShown = r.below(2) == 0;
    ui.leftLoopPinMoving = r.below(3) == 0;
    ui.rightLoopPinMoving = r.below(3) == 0;
}

unsafe fn random_mouse(r: &mut Rng) {
    mouse.lastUsedObjectType = [OBJECT_NONE, OBJECT_PUSHBUTTON, OBJECT_RADIOBUTTON, OBJECT_CHECKBOX, OBJECT_SCROLLBAR, OBJECT_TEXTBOX]
        [r.below(6) as usize];
    let max = match mouse.lastUsedObjectType {
        OBJECT_PUSHBUTTON => NUM_PUSHBUTTONS,
        OBJECT_RADIOBUTTON => NUM_RADIOBUTTONS,
        OBJECT_CHECKBOX => NUM_CHECKBOXES,
        OBJECT_SCROLLBAR => NUM_SCROLLBARS,
        _ => 1,
    };
    mouse.lastUsedObjectID = if r.below(4) == 0 { OBJECT_ID_NONE } else { r.below(max as u64) as i16 };
    mouse.leftButtonPressed = r.below(2) == 0;
    mouse.buttonCounter = r.below(30) as i8;
    mouse.lastX = r.below(600) as i32;
    // the object being held is pressed (sometimes)
    let id = mouse.lastUsedObjectID as usize;
    if mouse.lastUsedObjectID != OBJECT_ID_NONE && r.below(2) == 0 {
        match mouse.lastUsedObjectType {
            OBJECT_PUSHBUTTON => pushButtons[id].state = PUSHBUTTON_PRESSED,
            OBJECT_RADIOBUTTON => radioButtons[id].state = RADIOBUTTON_PRESSED,
            OBJECT_CHECKBOX => checkBoxes[id].state = CHECKBOX_PRESSED,
            OBJECT_SCROLLBAR => scrollBars[id].state = SCROLLBAR_PRESSED,
            _ => {}
        }
    }
}

unsafe fn run_op(op: u64, restoreScreens: bool, rust: bool) {
    macro_rules! both {
        ($f:ident($($a:expr),*), $rf:ident) => {
            if rust { $f($($a),*) } else { $rf($($a),*) }
        };
    }
    match op {
        0 => both!(unstuckLastUsedGUIElement(), ref_unstuckLastUsedGUIElement),
        1 => both!(showTopLeftMainScreen(restoreScreens), ref_showTopLeftMainScreen),
        2 => both!(hideTopLeftMainScreen(), ref_hideTopLeftMainScreen),
        3 => both!(showTopRightMainScreen(), ref_showTopRightMainScreen),
        4 => both!(hideTopRightMainScreen(), ref_hideTopRightMainScreen),
        5 => both!(setOldTopLeftScreenFlag(), ref_setOldTopLeftScreenFlag),
        6 => both!(hideTopLeftScreen(), ref_hideTopLeftScreen),
        7 => both!(hideTopScreen(), ref_hideTopScreen),
        8 => both!(showTopScreen(restoreScreens), ref_showTopScreen),
        9 => both!(showBottomScreen(), ref_showBottomScreen),
        _ => both!(drawGUIOnRunTime(), ref_drawGUIOnRunTime),
    }
}

#[test]
fn screens_match_c() {
    let _g = crate::test_support::lock_globals();
    let steps: usize = std::env::var("FT2_TEST_WIDGET_STEPS").ok().and_then(|v| v.parse().ok()).unwrap_or(3000);
    let mut r = Rng(0x5C2E_E115);
    let mut fb = vec![0u32; FB_LEN];

    unsafe {
        assert!(loadBMPs());
        assert!(ref_loadBMPs()); // (the reference drawing routines use their own bitmaps)
        assert!(setupSprites());
        updatePattFontPtrs(); // (the C's pattern number font, set at startup in the app)
        let saved_fb = video.frameBuffer;
        let saved_ui = std::ptr::read(&ui);
        let saved_widgets = save(&fb);
        video.frameBuffer = fb.as_mut_ptr();
        for i in 0..PAL_NUM {
            video.palette[i] = ((i as u32) << 24) | (r.next() as u32 & 0xFFFFFF);
        }

        // no song, patterns or instruments (earlier tests leave freed pointers behind)
        songPlaying = false;
        let saved_patterns = pattern;
        let saved_instr = instr;
        pattern = [std::ptr::null_mut(); crate::ft2_replayer::MAX_PATTERNS];
        instr = [std::ptr::null_mut(); 128 + 4];
        editor.curInstr = 0;
        editor.editPattern = 0;
        // a valid song (the C's position editor needs songLength >= 1, as in the app)
        let saved_song = std::ptr::read(&song);
        song.songLength = 1 + r.below(255) as u16;
        song.songPos = r.below(song.songLength as u64) as i16;
        song.songLoopStart = r.below(song.songLength as u64) as u16;
        for o in song.orders.iter_mut() {
            *o = r.below(256) as u8;
        }
        (song.BPM, song.speed, song.globalVolume) = (125, 6, 64);
        std::ptr::write_bytes(&mut ui, 0, 1);
        // the visible channels, as set up at startup (the pattern editor needs 2..12)
        song.numChannels = 2 + 2 * r.below(16) as i32;
        ui.maxVisibleChannels = 2 + (r.below(4) as u8 + 1) * 2;
        ui.numChannelsShown = (song.numChannels as u8).min(ui.maxVisibleChannels);
        initializeScrollBars();
        mouse.lastUsedObjectID = OBJECT_ID_NONE;

        let mut counts = [0usize; 11];
        for step in 0..steps {
            if r.below(3) == 0 {
                random_flags(&mut r);
            }
            if r.below(3) == 0 {
                random_mouse(&mut r);
            }
            let op = r.below(11);
            let restoreScreens = r.below(2) == 0;
            counts[op as usize] += 1;

            let before = save(&fb);
            run_op(op, restoreScreens, false);
            let c = save(&fb);
            restore(&before, &mut fb);
            run_op(op, restoreScreens, true);

            let ctx = format!("step {step} (op {op})");
            if fb != c.fb {
                let i = (0..FB_LEN).find(|&i| fb[i] != c.fb[i]).unwrap();
                panic!("{ctx}: framebuffer differs at ({}, {})", i % SCREEN_W, i / SCREEN_W);
            }
            assert!(bytes(&ui) == bytes(&c.ui), "{ctx}: ui flags differ");
            assert!(bytes(&mouse) == bytes(&c.mouse), "{ctx}: mouse state differs");
            assert!(bytes(&pushButtons) == bytes(&c.push), "{ctx}: push buttons differ");
            assert!(bytes(&radioButtons) == bytes(&c.radio), "{ctx}: radio buttons differ");
            assert!(bytes(&checkBoxes) == bytes(&c.check), "{ctx}: check boxes differ");
            assert!(bytes(&scrollBars) == bytes(&c.scroll), "{ctx}: scroll bars differ");
            assert!(bytes(&textBoxes) == bytes(&c.text), "{ctx}: text boxes differ");
        }
        let shown = pushButtons.iter().filter(|p| p.visible).count();
        eprintln!("screens: {steps} steps identical (ops {counts:?}; {shown} push buttons visible at the end)");

        std::ptr::write(&mut song, saved_song);
        pattern = saved_patterns;
        instr = saved_instr;
        restore(&saved_widgets, &mut fb);
        video.frameBuffer = saved_fb;
        std::ptr::write(&mut ui, saved_ui);
        mouse.lastUsedObjectID = OBJECT_ID_NONE;
        mouse.lastUsedObjectType = OBJECT_NONE;
    }
}


