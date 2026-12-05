//! Differential test: the mouse pointer logic against the original C
//! (`ft2_mouse.c`): pointer shapes and modes, the busy animation, switching to
//! the text-edit pointer over text boxes, centering and scaling. Only built
//! when FT2_REF_DIR holds the pre-port copy. Reading the OS mouse, the OS
//! cursors and the button/wheel dispatch to GUI objects need a running app
//! and are checked by hand.

#![allow(static_mut_refs, non_upper_case_globals, non_snake_case)]

use crate::ft2_bmp::loadBMPs;
use crate::ft2_mouse::*;
use crate::ft2_structs::{editor, ui};
use crate::widgets::textboxes::{textBoxes, NUM_TEXTBOXES};
use crate::ft2_video::{setupSprites, sprites, video, SPRITE_MOUSE_POINTER};

extern "C" {
    static mut ref_mouse: Mouse;
    fn ref_setMouseShape(shape: i16);
    fn ref_setMouseMode(mode: u8);
    fn ref_animateBusyMouse();
    fn ref_resetMouseBusyAnimation();
    fn ref_setMouseBusy(busy: bool);
    fn ref_mouseAnimOn();
    fn ref_mouseAnimOff();
    fn ref_setMousePosToCenter();
    fn ref_updateMouseScaling();
    fn ref_changeCursorIfOverTextBoxesHook();
    fn ref_getMouseStatics(out: *mut i32);
    fn ft2_testSetMouseConfig(mouseType: i16, mouseAnimType: i16, specialFlags2: u8);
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
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + self.below((hi - lo + 1) as u64) as i32
    }
}

/// Every field of a `Mouse` (padding excluded).
fn fields(m: &Mouse) -> Vec<i64> {
    vec![
        m.setPosFlag as i64, m.leftButtonPressed as i64, m.rightButtonPressed as i64, m.leftButtonReleased as i64,
        m.rightButtonReleased as i64, m.firstTimePressingButton as i64, m.mouseOverTextBox as i64,
        m.buttonCounter as i64, m.mode as i64, m.lastUsedObjectID as i64, m.lastUsedObjectType as i64,
        m.lastEditBox as i64, m.absX as i64, m.absY as i64, m.rawX as i64, m.rawY as i64, m.x as i64, m.y as i64,
        m.lastX as i64, m.lastY as i64, m.xBias as i64, m.yBias as i64, m.setPosX as i64, m.setPosY as i64,
        m.buttonState as i64,
    ]
}

unsafe fn rust_statics() -> [i32; 4] {
    [mouseBusyGfxBackwards as i32, mouseShape as i32, mouseModeGfxOffs, mouseBusyGfxFrame]
}

/// State the C and the Rust share (they write the same globals), compared
/// by running one, saving this, restoring, and running the other.
#[derive(Debug, PartialEq, Clone, Copy)]
struct Shared {
    spriteData: usize,
    busy: bool,
    setMouseBusy: bool,
    setMouseIdle: bool,
    dMouseXMul: u64,
    dMouseYMul: u64,
}

unsafe fn shared() -> Shared {
    Shared {
        spriteData: sprites[SPRITE_MOUSE_POINTER as usize].data as usize,
        busy: editor.busy,
        setMouseBusy: ui.setMouseBusy,
        setMouseIdle: ui.setMouseIdle,
        dMouseXMul: video.dMouseXMul.to_bits(),
        dMouseYMul: video.dMouseYMul.to_bits(),
    }
}

unsafe fn restore(s: Shared) {
    sprites[SPRITE_MOUSE_POINTER as usize].data = s.spriteData as *const u8;
    editor.busy = s.busy;
    ui.setMouseBusy = s.setMouseBusy;
    ui.setMouseIdle = s.setMouseIdle;
    video.dMouseXMul = f64::from_bits(s.dMouseXMul);
    video.dMouseYMul = f64::from_bits(s.dMouseYMul);
}

#[test]
fn mouse_pointer_logic_matches_c() {
    let _g = crate::test_support::lock_globals();
    let mut r = Rng(0x0DD_BA11);
    let steps = 50_000;

    unsafe {
        assert!(loadBMPs());
        assert!(setupSprites());
        // both sides start from the same mouse_t (earlier tests change the Rust one)
        std::ptr::copy_nonoverlapping(std::ptr::addr_of!(mouse), std::ptr::addr_of_mut!(ref_mouse), 1);
        let saved_frames = editor.framesPassed;
        let saved_boxes: Vec<_> =
            textBoxes.iter().map(|t| (t.x, t.y, t.w, t.h, t.visible, t.changeMouseCursor)).collect();

        let mut counts = [0usize; 12];
        for step in 0..steps {
            let op = r.below(12) as usize;
            counts[op] += 1;

            // random shared inputs (hardware mouse off: the OS cursor calls need a window)
            let cfgType = r.range(-1, 5) as i16;
            let cfgAnim = [0, 2, 1][r.below(3) as usize];
            ft2_testSetMouseConfig(cfgType, cfgAnim, 0);
            editor.framesPassed = r.next() as u32;
            let (mx, my) = (r.range(-10, 640), r.range(-10, 410));
            mouse.x = mx;
            mouse.y = my;
            ref_mouse.x = mx;
            ref_mouse.y = my;

            let before = shared();
            // runs the op on one side; both sides get the same random numbers
            let once = |rust: bool, seed: u64| {
                let mut r2 = Rng(seed);
                match op {
                    0 => {
                        let shape = r2.range(-2, 6) as i16;
                        if rust { setMouseShape(shape) } else { ref_setMouseShape(shape) }
                    }
                    1 => {
                        let mode = r2.below(4) as u8;
                        if rust { setMouseMode(mode) } else { ref_setMouseMode(mode) }
                    }
                    2 | 3 => {
                        if rust { animateBusyMouse() } else { ref_animateBusyMouse() }
                    }
                    4 => {
                        if rust { resetMouseBusyAnimation() } else { ref_resetMouseBusyAnimation() }
                    }
                    5 => {
                        let b = r2.below(2) == 0;
                        if rust { setMouseBusy(b) } else { ref_setMouseBusy(b) }
                    }
                    6 => {
                        if rust { mouseAnimOn() } else { ref_mouseAnimOn() }
                    }
                    7 => {
                        if rust { mouseAnimOff() } else { ref_mouseAnimOff() }
                    }
                    8 => {
                        video.fullscreen = r2.below(2) == 0;
                        video.displayW = r2.range(-5, 6000);
                        video.displayH = r2.range(-5, 6000);
                        video.renderW = r2.range(-5, 6000);
                        video.renderH = r2.range(-5, 6000);
                        if rust { setMousePosToCenter() } else { ref_setMousePosToCenter() }
                    }
                    9 => {
                        video.renderW = r2.range(-5, 6000);
                        video.renderH = r2.range(-5, 6000);
                        if rust { updateMouseScaling() } else { ref_updateMouseScaling() }
                    }
                    _ => {
                        // the text boxes, the busy flag and the edit box state vary
                        for t in textBoxes.iter_mut() {
                            t.visible = r2.below(3) != 0;
                            t.changeMouseCursor = r2.below(4) != 0;
                            t.x = r2.below(632) as u16;
                            t.y = r2.below(400) as u16;
                            t.w = r2.below(200) as u16;
                            t.h = r2.below(30) as u8;
                        }
                        ui.sysReqShown = r2.below(5) == 0;
                        editor.editTextFlag = r2.below(2) == 0;
                        editor.busy = r2.below(6) == 0;
                        let leb = r2.range(-1, NUM_TEXTBOXES as i32) as i16;
                        if rust {
                            mouse.lastEditBox = leb;
                            changeCursorIfOverTextBoxes();
                        } else {
                            ref_mouse.lastEditBox = leb;
                            ref_changeCursorIfOverTextBoxesHook();
                        }
                    }
                }
                r2.0
            };

            once(false, r.0);
            let c_after = shared();
            restore(before);
            r.0 = once(true, r.0);
            let rust_after = shared();

            let mut c_statics = [0i32; 4];
            ref_getMouseStatics(c_statics.as_mut_ptr());
            assert_eq!(rust_after, c_after, "step {step} (op {op}): shared state differs");
            assert_eq!(rust_statics(), c_statics, "step {step} (op {op}): statics differ");
            assert_eq!(fields(&mouse), fields(&ref_mouse), "step {step} (op {op}): mouse_t differs");
        }
        eprintln!("mouse: {steps} steps identical (ops {counts:?})");

        editor.framesPassed = saved_frames;
        for (t, s) in textBoxes.iter_mut().zip(saved_boxes) {
            (t.x, t.y, t.w, t.h, t.visible, t.changeMouseCursor) = s;
        }
        editor.busy = false;
        ui.sysReqShown = false;
        editor.editTextFlag = false;
    }
}
