//! Differential test: sprites and the CTRL+SHIFT+F info box against the
//! original C (`ft2_video.c`). Only built when FT2_REF_DIR holds the pre-port
//! copy (see build.rs and PORTING.md). The window/renderer code needs a real
//! display and is checked by hand.

#![allow(static_mut_refs, non_upper_case_globals)]

use crate::ft2_bmp::loadBMPs;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_mouse::mouse;
use crate::ft2_structs::editor;
use crate::ft2_video::*;

const FB_LEN: usize = SCREEN_W * SCREEN_H;

extern "C" {
    static mut ref_video: Video;
    fn ref_setupSprites() -> bool;
    fn ref_freeSprites();
    fn ref_setSpritePos(sprite: i32, x: i32, y: i32);
    fn ref_hideSprite(sprite: i32);
    fn ref_getSpritePosX(sprite: i32) -> i32;
    fn ref_getSpritePosY(sprite: i32) -> i32;
    fn ref_setLeftLoopPinState(clicked: bool);
    fn ref_setRightLoopPinState(clicked: bool);
    fn ref_renderSprites();
    fn ref_renderLoopPins();
    fn ref_eraseSprites();
    fn ref_resetFPSCounter();
    fn ref_drawFPSCounterHook();
    fn ref_setFPSState(frameDurationDiv: f64, frameDuration: u64);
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

/// A random framebuffer pixel: a palette color (with its index in the top
/// byte, as the real palette has), black, or noise.
fn random_pixel(r: &mut Rng, palette: &[u32; PAL_NUM]) -> u32 {
    match r.below(4) {
        0 => palette[r.below(PAL_NUM as u64) as usize],
        1 => (r.below(PAL_NUM as u64) as u32) << 24, // black, any palette index
        _ => r.next() as u32,
    }
}

unsafe fn set_palettes(r: &mut Rng) {
    for i in 0..PAL_NUM {
        let c = ((i as u32) << 24) | (r.next() as u32 & 0xFFFFFF);
        video.palette[i] = c;
        ref_video.palette[i] = c;
    }
}

#[test]
fn sprites_match_c() {
    let _g = crate::test_support::lock_globals();
    let mut r = Rng(0x5EED_0F_5B17E5);
    let mut fb_rust = vec![0u32; FB_LEN];
    let mut fb_c = vec![0u32; FB_LEN];
    let steps: usize = std::env::var("FT2_TEST_VIDEO_STEPS").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000);

    unsafe {
        assert!(loadBMPs());
        set_palettes(&mut r);
        for i in 0..FB_LEN {
            let p = random_pixel(&mut r, &video.palette);
            fb_rust[i] = p;
            fb_c[i] = p;
        }
        let saved = (video.frameBuffer, ref_video.frameBuffer, mouse.mouseOverTextBox);
        video.frameBuffer = fb_rust.as_mut_ptr();
        ref_video.frameBuffer = fb_c.as_mut_ptr();

        assert!(setupSprites());
        assert!(ref_setupSprites());

        let mut counts = [0usize; 9];
        for step in 0..steps {
            let op = r.below(9) as usize;
            counts[op] += 1;
            match op {
                0 | 1 => {
                    // mouse pointer or text cursor: anywhere, including off the edges
                    let s = if op == 0 { SPRITE_MOUSE_POINTER } else { SPRITE_TEXT_CURSOR };
                    let (x, y) = (r.range(-40, SCREEN_W as i32 + 20), r.range(-40, SCREEN_H as i32 + 20));
                    setSpritePos(s, x, y);
                    ref_setSpritePos(s, x, y);
                }
                2 => {
                    // loop pins: x anywhere, y inside the screen (the C has no y clipping for them)
                    let s = r.below(2) as i32;
                    let (x, y) = (r.range(-40, SCREEN_W as i32 + 20), r.range(0, SCREEN_H as i32 - 154));
                    setSpritePos(s, x, y);
                    ref_setSpritePos(s, x, y);
                }
                3 => {
                    let s = r.below(SPRITE_NUM as u64) as i32;
                    hideSprite(s);
                    ref_hideSprite(s);
                }
                4 => {
                    let clicked = r.below(2) == 0;
                    if r.below(2) == 0 {
                        setLeftLoopPinState(clicked);
                        ref_setLeftLoopPinState(clicked);
                    } else {
                        setRightLoopPinState(clicked);
                        ref_setRightLoopPinState(clicked);
                    }
                }
                5 => mouse.mouseOverTextBox = r.below(2) == 0,
                6 => {
                    // a frame: draw, then erase (as handleRedrawing() + flipFrame() do)
                    renderLoopPins();
                    ref_renderLoopPins();
                    renderSprites();
                    ref_renderSprites();
                    assert!(fb_rust == fb_c, "step {step}: framebuffer differs after drawing");
                    eraseSprites();
                    ref_eraseSprites();
                }
                7 => {
                    // something else draws into the framebuffer
                    let (x0, y0) = (r.below(SCREEN_W as u64) as usize, r.below(SCREEN_H as u64) as usize);
                    let (w, h) = (r.below(80) as usize, r.below(80) as usize);
                    for y in y0..(y0 + h).min(SCREEN_H) {
                        for x in x0..(x0 + w).min(SCREEN_W) {
                            let p = random_pixel(&mut r, &video.palette);
                            fb_rust[y * SCREEN_W + x] = p;
                            fb_c[y * SCREEN_W + x] = p;
                        }
                    }
                }
                _ => {
                    // draw without erasing (the C's order when a loop pin is drawn mid-frame)
                    renderSprites();
                    ref_renderSprites();
                }
            }

            assert!(fb_rust == fb_c, "step {step} (op {op}): framebuffer differs");
            for s in 0..SPRITE_NUM as i32 {
                assert_eq!(getSpritePosX(s), ref_getSpritePosX(s), "step {step}: sprite {s} x");
                assert_eq!(sprites[s as usize].y as i32, ref_getSpritePosY(s), "step {step}: sprite {s} y");
            }
        }
        eprintln!("video: {steps} sprite steps identical (ops {counts:?})");

        freeSprites();
        ref_freeSprites();
        (video.frameBuffer, ref_video.frameBuffer, mouse.mouseOverTextBox) = saved;
    }
}

#[test]
fn fps_box_matches_c() {
    let _g = crate::test_support::lock_globals();
    let mut r = Rng(0xF95_B0C5);
    let mut fb_rust = vec![0u32; FB_LEN];
    let mut fb_c = vec![0u32; FB_LEN];

    unsafe {
        assert!(loadBMPs());
        set_palettes(&mut r);
        let saved_fb = video.frameBuffer;
        let saved_mouse = (mouse.x, mouse.y, mouse.absX, mouse.absY);
        let saved_frames = editor.framesPassed;
        resetFPSCounter();
        ref_resetFPSCounter();

        for call in 0..2_000 {
            // what the box shows
            let refresh = match r.below(4) {
                0 => -(r.below(100) as f64),
                1 => 1e6 + r.below(1000) as f64,
                _ => 30.0 + r.below(20_000) as f64 / 100.0,
            };
            let dims = [
                r.range(0, 10_000), r.range(0, 10_000), r.range(-500, 500), r.range(-500, 500),
                r.range(0, 10_000), r.range(0, 10_000), r.range(0, 10_000), r.range(0, 10_000),
            ];
            let muls = [0.5 + r.below(400) as f64 / 100.0, r.below(400) as f64 / 37.0, r.next() as f64 / 3e18, 1.0];
            for v in [&mut video, &mut ref_video] {
                v.dMonitorRefreshRate = refresh;
                v.vsync60HzPresent = r.below(2) == 0;
                [v.renderW, v.renderH, v.renderX, v.renderY, v.displayW, v.displayH, v.windowW, v.windowH] = dims;
                [v.dDpiZoomFactorX, v.dDpiZoomFactorY, v.dMouseXMul, v.dMouseYMul] = muls;
            }
            // (the same random values for both: vsync was drawn twice, so copy it over)
            ref_video.vsync60HzPresent = video.vsync60HzPresent;
            (mouse.x, mouse.y, mouse.absX, mouse.absY) =
                (r.range(-100, 700), r.range(-100, 500), r.range(0, 5000), r.range(0, 5000));
            editor.framesPassed = r.next() as u32;

            // frame timing: occasionally 0 (division by zero) or huge
            let div = match r.below(10) {
                0 => 0.0,
                _ => r.next() as f64 / 1e6,
            };
            let duration = match r.below(10) {
                0 => 0,
                1 => u64::MAX,
                _ => r.below(1 << 40),
            };
            dFrameDurationDiv = div;
            runningFrameDuration = duration;
            ref_setFPSState(div, duration);

            fb_rust.fill(0x12345678);
            fb_c.fill(0x12345678);
            video.frameBuffer = fb_c.as_mut_ptr(); // the C draws through the (Rust) drawing routines
            ref_drawFPSCounterHook();
            video.frameBuffer = fb_rust.as_mut_ptr();
            drawFPSCounter();

            if fb_rust != fb_c {
                let i = (0..FB_LEN).find(|&i| fb_rust[i] != fb_c[i]).unwrap();
                panic!("call {call}: FPS box differs at ({}, {})", i % SCREEN_W, i / SCREEN_W);
            }
        }

        video.frameBuffer = saved_fb;
        (mouse.x, mouse.y, mouse.absX, mouse.absY) = saved_mouse;
        editor.framesPassed = saved_frames;
    }
}
