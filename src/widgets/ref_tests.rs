//! Differential test: check boxes, radio buttons, push buttons and scroll
//! bars against the original C. Both sides get the same widget tables
//! (with the callbacks replaced by recording stubs) and the same random
//! sequence of show/hide/draw/set calls and mouse presses, drags and
//! releases; framebuffer, tables, mouse state, statics and the callback log
//! must stay identical. Only built when FT2_REF_DIR holds the pre-port copies.

#![allow(static_mut_refs, non_upper_case_globals, non_snake_case)]

use std::ffi::CStr;

use super::checkboxes::*;
use super::pushbuttons::*;
use super::radiobuttons::*;
use super::scrollbars::*;
use crate::ft2_bmp::{bmp, loadBMPs};
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_mouse::*;
use crate::ft2_structs::ui;
use crate::ft2_video::{video, PAL_NUM};

const FB_LEN: usize = SCREEN_W * SCREEN_H;

extern "C" {
    static mut ref_checkBoxes: [CheckBox; NUM_CHECKBOXES];
    fn ref_drawCheckBox(id: u16);
    fn ref_showCheckBox(id: u16);
    fn ref_hideCheckBox(id: u16);
    fn ref_handleCheckBoxesWhileMouseDown();
    fn ref_testCheckBoxMouseDown() -> bool;
    fn ref_testCheckBoxMouseRelease();

    static mut ref_radioButtons: [RadioButton; NUM_RADIOBUTTONS];
    fn ref_drawRadioButton(id: u16);
    fn ref_showRadioButton(id: u16);
    fn ref_hideRadioButton(id: u16);
    fn ref_checkRadioButton(id: u16);
    fn ref_uncheckRadioButtonGroup(group: u16);
    fn ref_showRadioButtonGroup(group: u16);
    fn ref_hideRadioButtonGroup(group: u16);
    fn ref_handleRadioButtonsWhileMouseDown();
    fn ref_testRadioButtonMouseDown() -> bool;
    fn ref_testRadioButtonMouseRelease();

    static mut ref_pushButtons: [PushButton; NUM_PUSHBUTTONS];
    fn ref_drawPushButton(id: u16);
    fn ref_showPushButton(id: u16);
    fn ref_hidePushButton(id: u16);
    fn ref_handlePushButtonsWhileMouseDown();
    fn ref_testPushButtonMouseDown() -> bool;
    fn ref_testPushButtonMouseRelease(runCallback: bool) -> i16;

    static mut ref_scrollBars: [ScrollBar; NUM_SCROLLBARS];
    fn ref_drawScrollBar(id: u16);
    fn ref_showScrollBar(id: u16);
    fn ref_hideScrollBar(id: u16);
    fn ref_scrollBarScrollUp(id: u16, amount: u32);
    fn ref_scrollBarScrollDown(id: u16, amount: u32);
    fn ref_setScrollBarPos(id: u16, pos: u32, trigger: bool);
    fn ref_getScrollBarPos(id: u16) -> u32;
    fn ref_setScrollBarEnd(id: u16, end: u32);
    fn ref_setScrollBarPageLength(id: u16, page: u32);
    fn ref_testScrollBarMouseDown() -> bool;
    fn ref_testScrollBarMouseRelease();
    fn ref_handleScrollBarsWhileMouseDown();
    fn ref_initializeScrollBars();

    fn ref_getWidgetStatics(out: *mut i64);
}

/// xorshift64*, deterministic
#[derive(Clone)]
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
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + self.below((hi - lo + 1) as u64) as i32
    }
}

// ---------------------------------------------------------------------------
// callback stubs: log the call; every 7th call drops the mouse's object
// (as some real callbacks do, e.g. by opening a system request)

static mut LOG: Vec<(u8, i16, u32)> = Vec::new();
static mut CALLS: u32 = 0;

unsafe fn log_call(kind: u8, pos: u32) {
    LOG.push((kind, mouse.lastUsedObjectID, pos));
    CALLS += 1;
    if CALLS % 7 == 0 {
        mouse.lastUsedObjectID = OBJECT_ID_NONE;
    }
}
unsafe extern "C" fn cb_check() {
    log_call(0, 0)
}
unsafe extern "C" fn cb_radio() {
    log_call(1, 0)
}
unsafe extern "C" fn cb_push_down() {
    log_call(2, 0)
}
unsafe extern "C" fn cb_push_up() {
    log_call(3, 0)
}
unsafe extern "C" fn cb_scroll(pos: u32) {
    log_call(4, pos)
}

// ---------------------------------------------------------------------------
// state comparison

unsafe fn cstr(p: *const std::ffi::c_char) -> Option<Vec<u8>> {
    (!p.is_null()).then(|| CStr::from_ptr(p).to_bytes().to_vec())
}

fn check_fields(c: &CheckBox) -> (u16, u16, u16, u16, bool, u8, bool, bool) {
    (c.x, c.y, c.clickAreaWidth, c.clickAreaHeight, c.callbackFunc.is_some(), c.state, c.checked, c.visible)
}
fn radio_fields(r: &RadioButton) -> (u16, u16, u16, u16, bool, u8, bool) {
    (r.x, r.y, r.clickAreaWidth, r.group, r.callbackFunc.is_some(), r.state, r.visible)
}
#[allow(clippy::type_complexity)]
unsafe fn push_fields(
    p: &PushButton,
) -> ((u16, u16, u16, u16, u8, u8), (Option<Vec<u8>>, Option<Vec<u8>>), (bool, bool, u8, bool, bool, usize, usize)) {
    (
        (p.x, p.y, p.w, p.h, p.preDelay, p.delayFrames),
        (cstr(p.caption), cstr(p.caption2)),
        (
            p.callbackFuncOnDown.is_some(), p.callbackFuncOnUp.is_some(), p.state, p.bitmapFlag, p.visible,
            p.bitmapUnpressed as usize, p.bitmapPressed as usize,
        ),
    )
}
fn scroll_fields(s: &ScrollBar) -> [i64; 17] {
    [
        s.x as i64, s.y as i64, s.w as i64, s.h as i64, s.r#type as i64, s.thumbType as i64,
        s.callbackFunc.is_some() as i64, s.visible as i64, s.state as i64, s.pos as i64, s.page as i64,
        s.end as i64, s.thumbX as i64, s.thumbY as i64, s.thumbW as i64, s.thumbH as i64,
        s.originalThumbSize as i64,
    ]
}
fn mouse_fields(m: &Mouse) -> Vec<i64> {
    vec![
        m.leftButtonPressed as i64, m.rightButtonPressed as i64, m.firstTimePressingButton as i64,
        m.buttonCounter as i64, m.lastUsedObjectID as i64, m.lastUsedObjectType as i64, m.x as i64, m.y as i64,
        m.lastX as i64, m.lastY as i64,
    ]
}

unsafe fn compare(step: usize, op: usize, fb_r: &[u32], fb_c: &[u32]) {
    let ctx = format!("step {step} (op {op})");
    if fb_r != fb_c {
        let i = (0..FB_LEN).find(|&i| fb_r[i] != fb_c[i]).unwrap();
        panic!("{ctx}: framebuffer differs at ({}, {})", i % SCREEN_W, i / SCREEN_W);
    }
    for i in 0..NUM_CHECKBOXES {
        assert_eq!(check_fields(&checkBoxes[i]), check_fields(&ref_checkBoxes[i]), "{ctx}: check box {i}");
    }
    for i in 0..NUM_RADIOBUTTONS {
        assert_eq!(radio_fields(&radioButtons[i]), radio_fields(&ref_radioButtons[i]), "{ctx}: radio button {i}");
    }
    for i in 0..NUM_PUSHBUTTONS {
        assert_eq!(push_fields(&pushButtons[i]), push_fields(&ref_pushButtons[i]), "{ctx}: push button {i}");
    }
    for i in 0..NUM_SCROLLBARS {
        assert_eq!(scroll_fields(&scrollBars[i]), scroll_fields(&ref_scrollBars[i]), "{ctx}: scroll bar {i}");
    }
}

/// Everything both sides share (mouse, callback log): saved before the C
/// side runs and restored before the Rust side.
struct Shared {
    mouse: Mouse,
    log_len: usize,
    calls: u32,
    sys_req: bool,
}

unsafe fn save_shared() -> Shared {
    Shared { mouse: std::ptr::read(&mouse), log_len: LOG.len(), calls: CALLS, sys_req: ui.sysReqShown }
}

unsafe fn restore_shared(s: &Shared) {
    std::ptr::write(&mut mouse, std::ptr::read(&s.mouse));
    LOG.truncate(s.log_len);
    CALLS = s.calls;
    ui.sysReqShown = s.sys_req;
}

// ---------------------------------------------------------------------------

/// A point inside a random visible widget (or anywhere).
unsafe fn random_point(r: &mut Rng) -> (i32, i32) {
    let rect = |r: &mut Rng| -> Option<(i32, i32, i32, i32)> {
        match r.below(4) {
            0 => {
                let c = &checkBoxes[r.below(NUM_CHECKBOXES as u64) as usize];
                c.visible.then_some((c.x as i32, c.y as i32, c.clickAreaWidth as i32, c.clickAreaHeight as i32))
            }
            1 => {
                let b = &radioButtons[r.below(NUM_RADIOBUTTONS as u64) as usize];
                b.visible.then_some((b.x as i32, b.y as i32, b.clickAreaWidth as i32, 12))
            }
            2 => {
                let p = &pushButtons[r.below(NUM_PUSHBUTTONS as u64) as usize];
                p.visible.then_some((p.x as i32, p.y as i32, p.w as i32, p.h as i32))
            }
            _ => {
                let s = &scrollBars[r.below(NUM_SCROLLBARS as u64) as usize];
                s.visible.then_some((s.x as i32, s.y as i32, s.w as i32, s.h as i32))
            }
        }
    };
    if r.below(5) != 0 {
        for _ in 0..8 {
            if let Some((x, y, w, h)) = rect(r) {
                // mostly inside, sometimes just outside the edges
                return (x + r.range(-2, w + 1), y + r.range(-2, h + 1));
            }
        }
    }
    (r.range(-5, SCREEN_W as i32 + 5), r.range(-5, SCREEN_H as i32 + 5))
}

/// Runs one random operation on the Rust (`rust`) or C side.
unsafe fn run_op(op: usize, rust: bool, r: &mut Rng) {
    macro_rules! call {
        ($f:ident($($a:expr),*)) => {
            if rust { $f($($a),*) } else { paste_ref!($f($($a),*)) }
        };
    }
    macro_rules! paste_ref {
        (drawCheckBox($($a:expr),*)) => { ref_drawCheckBox($($a),*) };
        (showCheckBox($($a:expr),*)) => { ref_showCheckBox($($a),*) };
        (hideCheckBox($($a:expr),*)) => { ref_hideCheckBox($($a),*) };
        (drawRadioButton($($a:expr),*)) => { ref_drawRadioButton($($a),*) };
        (showRadioButton($($a:expr),*)) => { ref_showRadioButton($($a),*) };
        (hideRadioButton($($a:expr),*)) => { ref_hideRadioButton($($a),*) };
        (checkRadioButton($($a:expr),*)) => { ref_checkRadioButton($($a),*) };
        (uncheckRadioButtonGroup($($a:expr),*)) => { ref_uncheckRadioButtonGroup($($a),*) };
        (showRadioButtonGroup($($a:expr),*)) => { ref_showRadioButtonGroup($($a),*) };
        (hideRadioButtonGroup($($a:expr),*)) => { ref_hideRadioButtonGroup($($a),*) };
        (drawPushButton($($a:expr),*)) => { ref_drawPushButton($($a),*) };
        (showPushButton($($a:expr),*)) => { ref_showPushButton($($a),*) };
        (hidePushButton($($a:expr),*)) => { ref_hidePushButton($($a),*) };
        (drawScrollBar($($a:expr),*)) => { ref_drawScrollBar($($a),*) };
        (showScrollBar($($a:expr),*)) => { ref_showScrollBar($($a),*) };
        (hideScrollBar($($a:expr),*)) => { ref_hideScrollBar($($a),*) };
        (scrollBarScrollUp($($a:expr),*)) => { ref_scrollBarScrollUp($($a),*) };
        (scrollBarScrollDown($($a:expr),*)) => { ref_scrollBarScrollDown($($a),*) };
        (setScrollBarPos($($a:expr),*)) => { ref_setScrollBarPos($($a),*) };
        (getScrollBarPos($($a:expr),*)) => { ref_getScrollBarPos($($a),*) };
        (setScrollBarEnd($($a:expr),*)) => { ref_setScrollBarEnd($($a),*) };
        (setScrollBarPageLength($($a:expr),*)) => { ref_setScrollBarPageLength($($a),*) };
        (initializeScrollBars()) => { ref_initializeScrollBars() };
        (testCheckBoxMouseDown()) => { ref_testCheckBoxMouseDown() };
        (testRadioButtonMouseDown()) => { ref_testRadioButtonMouseDown() };
        (testPushButtonMouseDown()) => { ref_testPushButtonMouseDown() };
        (testScrollBarMouseDown()) => { ref_testScrollBarMouseDown() };
        (handleCheckBoxesWhileMouseDown()) => { ref_handleCheckBoxesWhileMouseDown() };
        (handleRadioButtonsWhileMouseDown()) => { ref_handleRadioButtonsWhileMouseDown() };
        (handlePushButtonsWhileMouseDown()) => { ref_handlePushButtonsWhileMouseDown() };
        (handleScrollBarsWhileMouseDown()) => { ref_handleScrollBarsWhileMouseDown() };
        (testCheckBoxMouseRelease()) => { ref_testCheckBoxMouseRelease() };
        (testRadioButtonMouseRelease()) => { ref_testRadioButtonMouseRelease() };
        (testPushButtonMouseRelease($($a:expr),*)) => { ref_testPushButtonMouseRelease($($a),*) };
        (testScrollBarMouseRelease()) => { ref_testScrollBarMouseRelease() };
    }

    // IDs slightly out of range too (the Rust ignores them; the C asserts, so skip those on both sides)
    let cb = r.below(NUM_CHECKBOXES as u64) as u16;
    let rb = r.below(NUM_RADIOBUTTONS as u64) as u16;
    let pb = r.below(NUM_PUSHBUTTONS as u64) as u16;
    let sb = r.below(NUM_SCROLLBARS as u64) as u16;
    let group = radioButtons[r.below(NUM_RADIOBUTTONS as u64) as usize].group;
    let big = r.below(4) == 0;
    let val = if big { r.next() as u32 } else { r.below(300) as u32 };

    match op {
        0 => match r.below(4) {
            0 => call!(showCheckBox(cb)),
            1 => call!(showRadioButton(rb)),
            2 => call!(showPushButton(pb)),
            _ => call!(showScrollBar(sb)),
        },
        1 => match r.below(4) {
            0 => call!(hideCheckBox(cb)),
            1 => call!(hideRadioButton(rb)),
            2 => call!(hidePushButton(pb)),
            _ => call!(hideScrollBar(sb)),
        },
        2 => match r.below(4) {
            0 => call!(drawCheckBox(cb)),
            1 => call!(drawRadioButton(rb)),
            2 => call!(drawPushButton(pb)),
            _ => call!(drawScrollBar(sb)),
        },
        3 => match r.below(4) {
            0 => call!(checkRadioButton(rb)),
            1 => call!(uncheckRadioButtonGroup(group)),
            2 => call!(showRadioButtonGroup(group)),
            _ => call!(hideRadioButtonGroup(group)),
        },
        4 => match r.below(7) {
            0 => {
                let t = r.below(2) == 0;
                call!(setScrollBarPos(sb, val, t))
            }
            1 => call!(setScrollBarEnd(sb, val)),
            2 => call!(setScrollBarPageLength(sb, val)),
            3 => {
                if scrollBars[sb as usize].page > 0 && scrollBars[sb as usize].end > 0 {
                    call!(scrollBarScrollUp(sb, val))
                }
            }
            4 => {
                if scrollBars[sb as usize].page > 0 && scrollBars[sb as usize].end > 0 {
                    call!(scrollBarScrollDown(sb, val))
                }
            }
            5 => {
                let p = call!(getScrollBarPos(sb));
                LOG.push((9, sb as i16, p));
            }
            _ => {
                if r.below(20) == 0 {
                    call!(initializeScrollBars())
                }
            }
        },
        5 => {
            // mouse down: the widget tests in mouseButtonDownHandler()'s order
            let (x, y) = random_point(r);
            mouse.x = x;
            mouse.y = y;
            mouse.rightButtonPressed = r.below(4) == 0;
            mouse.leftButtonPressed = !mouse.rightButtonPressed;
            mouse.lastUsedObjectID = OBJECT_ID_NONE;
            mouse.lastUsedObjectType = OBJECT_NONE;
            let hit = call!(testPushButtonMouseDown())
                || call!(testCheckBoxMouseDown())
                || call!(testScrollBarMouseDown())
                || call!(testRadioButtonMouseDown());
            LOG.push((8, hit as i16, 0));
        }
        6 => {
            // mouse held (and maybe moved): handleLastGUIObjectDown()
            if r.below(2) == 0 {
                mouse.x += r.range(-6, 6);
                mouse.y += r.range(-6, 6);
            }
            if mouse.lastUsedObjectID != OBJECT_ID_NONE {
                match mouse.lastUsedObjectType {
                    OBJECT_PUSHBUTTON => call!(handlePushButtonsWhileMouseDown()),
                    OBJECT_RADIOBUTTON => call!(handleRadioButtonsWhileMouseDown()),
                    OBJECT_CHECKBOX => call!(handleCheckBoxesWhileMouseDown()),
                    OBJECT_SCROLLBAR => call!(handleScrollBarsWhileMouseDown()),
                    _ => {}
                }
            }
        }
        7 => {
            // mouse up: mouseButtonUpHandler()'s release tests
            if r.below(3) == 0 {
                mouse.x += r.range(-6, 6);
                mouse.y += r.range(-6, 6);
            }
            let run = r.below(4) != 0;
            let released = call!(testPushButtonMouseRelease(run));
            LOG.push((7, released, 0));
            call!(testCheckBoxMouseRelease());
            call!(testScrollBarMouseRelease());
            call!(testRadioButtonMouseRelease());
            mouse.lastUsedObjectID = OBJECT_ID_NONE;
            mouse.lastUsedObjectType = OBJECT_NONE;
            mouse.leftButtonPressed = false;
            mouse.rightButtonPressed = false;
        }
        _ => {
            ui.sysReqShown = r.below(6) == 0;
        }
    }
}

/// Same table setup on both sides: stub callbacks, random geometry for the
/// reserved (system request) entries, bitmaps on a few push buttons.
unsafe fn setup_tables(r: &mut Rng) {
    // start from the C's untouched tables (other tests change the real ones)
    std::ptr::copy_nonoverlapping(&ref_checkBoxes, &mut checkBoxes, 1);
    std::ptr::copy_nonoverlapping(&ref_radioButtons, &mut radioButtons, 1);
    std::ptr::copy_nonoverlapping(&ref_pushButtons, &mut pushButtons, 1);
    std::ptr::copy_nonoverlapping(&ref_scrollBars, &mut scrollBars, 1);
    for (a, b) in checkBoxes.iter_mut().zip(ref_checkBoxes.iter_mut()) {
        for c in [&mut *a, &mut *b] {
            c.callbackFunc = c.callbackFunc.map(|_| cb_check as unsafe extern "C" fn());
        }
    }
    for (a, b) in radioButtons.iter_mut().zip(ref_radioButtons.iter_mut()) {
        for c in [&mut *a, &mut *b] {
            c.callbackFunc = c.callbackFunc.map(|_| cb_radio as unsafe extern "C" fn());
        }
    }
    for (i, (a, b)) in pushButtons.iter_mut().zip(ref_pushButtons.iter_mut()).enumerate() {
        let bitmap = i % 37 == 20;
        let reserved = i < 8;
        let (x, y, w, h) = (r.range(0, 500) as u16, r.range(0, 350) as u16, r.range(4, 120) as u16, r.range(4, 40) as u16);
        let delay = (r.range(0, 2) as u8, r.range(1, 10) as u8);
        for c in [&mut *a, &mut *b] {
            c.callbackFuncOnDown = c.callbackFuncOnDown.map(|_| cb_push_down as unsafe extern "C" fn());
            c.callbackFuncOnUp = c.callbackFuncOnUp.map(|_| cb_push_up as unsafe extern "C" fn());
            if reserved {
                (c.x, c.y, c.w, c.h) = (x, y, w, h);
                (c.preDelay, c.delayFrames) = delay;
                c.callbackFuncOnDown = Some(cb_push_down);
                c.callbackFuncOnUp = Some(cb_push_up);
            }
            if bitmap {
                c.bitmapFlag = true;
                c.w = c.w.min(30);
                c.h = c.h.min(30);
                c.bitmapUnpressed = bmp.ft2LogoBadges;
                c.bitmapPressed = bmp.ft2ByBadges;
            }
        }
    }
    for (i, (a, b)) in scrollBars.iter_mut().zip(ref_scrollBars.iter_mut()).enumerate() {
        // (at least 13 pixels each way, like the real bars: thinner fixed-thumb
        // bars make the C draw 65535-pixel lines)
        let (x, y, w, h) = (r.range(0, 470) as u16, r.range(0, 300) as u16, r.range(13, 150) as u16, r.range(13, 90) as u16);
        // (vertical bars always have a dynamic thumb: with a fixed one the C can
        // squeeze the thumb to 1 pixel and draw a 65535-pixel line)
        let t = r.below(2) as u8;
        let tt = if t == SCROLLBAR_VERTICAL { SCROLLBAR_DYNAMIC_THUMB_SIZE } else { r.below(2) as u8 };
        for c in [&mut *a, &mut *b] {
            c.callbackFunc = c.callbackFunc.map(|_| cb_scroll as unsafe extern "C" fn(u32));
            if i < 3 {
                (c.x, c.y, c.w, c.h, c.r#type, c.thumbType) = (x, y, w, h, t, tt);
                c.callbackFunc = Some(cb_scroll);
            }
        }
    }
    for i in 0..1 {
        let (x, y) = (r.range(0, 500) as u16, r.range(0, 350) as u16);
        for c in [&mut checkBoxes[i], &mut ref_checkBoxes[i]] {
            (c.x, c.y, c.clickAreaWidth, c.clickAreaHeight) = (x, y, 60, 12);
            c.callbackFunc = Some(cb_check);
        }
    }
}

#[test]
fn widgets_match_c() {
    let _g = crate::test_support::lock_globals();
    let steps: usize = std::env::var("FT2_TEST_WIDGET_STEPS").ok().and_then(|v| v.parse().ok()).unwrap_or(100_000);
    let mut r = Rng(0xB077_0115);
    let mut fb_r = vec![0u32; FB_LEN];
    let mut fb_c = vec![0u32; FB_LEN];

    unsafe {
        assert!(loadBMPs());
        let saved_fb = video.frameBuffer;
        let saved_mouse = std::ptr::read(&mouse);
        for i in 0..PAL_NUM {
            video.palette[i] = ((i as u32) << 24) | (r.next() as u32 & 0xFFFFFF);
        }
        setup_tables(&mut r);
        // the Rust statics as at startup, like the reference C's own copies (earlier
        // tests that hold widgets down leave them set)
        tmpCounter = 0;
        lastMouseX = 0;
        lastMouseY = 0;
        scrollBias = 0;

        // as at startup: size every scroll bar before anything is drawn (showing a
        // fixed-thumb bar whose thumb was never sized draws a 65535-pixel line, in both)
        video.frameBuffer = fb_c.as_mut_ptr();
        ref_initializeScrollBars();
        video.frameBuffer = fb_r.as_mut_ptr();
        initializeScrollBars();
        for i in 0..3u16 {
            let (page, end) = (r.range(1, 20) as u32, r.range(1, 300) as u32);
            ref_setScrollBarPageLength(i, page);
            ref_setScrollBarEnd(i, end);
            setScrollBarPageLength(i, page);
            setScrollBarEnd(i, end);
        }
        LOG.clear();
        CALLS = 0;


        let mut counts = [0usize; 9];
        for step in 0..steps {
            let op = r.below(9) as usize;
            counts[op] += 1;

            let before = save_shared();
            let seed = r.clone();

            // the C first, on its framebuffer
            video.frameBuffer = fb_c.as_mut_ptr();
            let mut rc = seed.clone();
            run_op(op, false, &mut rc);

            let c_mouse = mouse_fields(&mouse);
            let c_log = LOG.clone();
            let c_sysreq = ui.sysReqShown;
            let mut c_statics = [0i64; 4];
            ref_getWidgetStatics(c_statics.as_mut_ptr());

            // then the Rust, from the same starting point
            restore_shared(&before);
            video.frameBuffer = fb_r.as_mut_ptr();
            let mut rr = seed;
            run_op(op, true, &mut rr);
            r = rr;

            let r_statics = [tmpCounter as i64, lastMouseX as i64, lastMouseY as i64, scrollBias as i64];
            assert_eq!(mouse_fields(&mouse), c_mouse, "step {step} (op {op}): mouse differs");
            assert_eq!(LOG, c_log, "step {step} (op {op}): callbacks/results differ");
            assert_eq!(ui.sysReqShown, c_sysreq);
            assert_eq!(r_statics, c_statics, "step {step} (op {op}): statics differ");
            compare(step, op, &fb_r, &fb_c);
        }
        let shown = pushButtons.iter().filter(|p| p.visible).count();
        eprintln!(
            "widgets: {steps} steps identical (ops {counts:?}, {} callback calls, {shown} push buttons visible at the end)",
            LOG.len()
        );

        video.frameBuffer = saved_fb;
        std::ptr::write(&mut mouse, saved_mouse);
        ui.sysReqShown = false;
    }
}
