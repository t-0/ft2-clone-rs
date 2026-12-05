//! Differential test: the about screen (`ft2_about.rs`) against the original
//! `ft2_about.c` (the "about" reference group, own statics). Both get the
//! same random seed for the stars, open the screen on their own
//! framebuffer, and render 3,000 starfield frames; every frame's pixels and
//! the starfield state (rotation, stars) must match. The rotation matrix
//! may be one off per entry (the C's -ffast-math rounding); after each
//! frame the C's matrix is used on both sides. Then hiding and
//! exiting must leave the same screen and state.

#![allow(static_mut_refs, non_snake_case)]

use std::ffi::{c_char, CStr};

use crate::ft2_about::*;
use crate::ft2_bmp::loadBMPs;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_mouse::{mouse, OBJECT_ID_NONE};
use crate::ft2_structs::ui;
use crate::ft2_video::{setupSprites, video, PAL_NUM};
use crate::widgets::pushbuttons::pushButtons;

const FB_LEN: usize = SCREEN_W * SCREEN_H;

extern "C" {
    fn ref_aboutDump() -> *const c_char;
    fn ref_renderAboutScreenFrame();
    fn ref_initAboutScreen();
    fn ref_showAboutScreen();
    fn ref_hideAboutScreen();
    fn ref_exitAboutScreen();
    fn ref_aboutGetMatrix(m: *mut i16);
    fn updatePattFontPtrs();
}

fn bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

#[test]
fn about_screen_matches_c() {
    let _g = crate::test_support::lock_globals();
    let frames: usize = std::env::var("FT2_TEST_ABOUT_FRAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(3000);

    unsafe {
        assert!(loadBMPs());
        assert!(setupSprites());
        updatePattFontPtrs(); // (exiting redraws the top screens, as set up at startup)
        let saved = (video.frameBuffer, std::ptr::read(&ui), std::ptr::read(&pushButtons), std::ptr::read(&crate::ft2_replayer::song));
        crate::ft2_replayer::song.songLength = 1;
        crate::ft2_replayer::songPlaying = false;
        for i in 0..PAL_NUM {
            video.palette[i] = ((i as u32) << 24) | (0x10203 * i as u32);
        }
        crate::test_support::zero_ui();
        crate::scopes::ft2_scopes::stopAllScopes();
        mouse.lastUsedObjectID = OBJECT_ID_NONE;
        let base_ui = std::ptr::read(&ui);
        let base_pb = std::ptr::read(&pushButtons);

        let mut fbC = vec![0u32; FB_LEN];
        let mut fbR = vec![0u32; FB_LEN];
        let dumpC = || CStr::from_ptr(ref_aboutDump()).to_string_lossy().into_owned();

        // the same stars (shared random generator)
        crate::ft2_random::test_set_seed(0x1234_5678);
        ref_initAboutScreen();
        crate::ft2_random::test_set_seed(0x1234_5678);
        initAboutScreen();
        assert_eq!(dumpC(), test_dump(), "after initAboutScreen()");

        // open: each side on its own framebuffer, from the same ui/widgets
        video.frameBuffer = fbC.as_mut_ptr();
        ref_showAboutScreen();
        let (uiC, pbC) = (bytes(&ui).to_vec(), bytes(&pushButtons).to_vec());
        std::ptr::write(&mut ui, std::ptr::read(&base_ui));
        std::ptr::write(&mut pushButtons, std::ptr::read(&base_pb));
        video.frameBuffer = fbR.as_mut_ptr();
        showAboutScreen();
        assert!(fbC == fbR, "screen differs after showAboutScreen()");
        assert!(uiC == bytes(&ui) && pbC == bytes(&pushButtons), "ui/widgets differ after showAboutScreen()");
        assert_eq!(dumpC(), test_dump(), "after showAboutScreen()");

        let mut maxMatrixDiffs = 0usize;
        for f in 0..frames {
            video.frameBuffer = fbC.as_mut_ptr();
            ref_renderAboutScreenFrame();
            video.frameBuffer = fbR.as_mut_ptr();
            renderAboutScreenFrame();
            if fbC != fbR {
                let i = (0..FB_LEN).find(|&i| fbC[i] != fbR[i]).unwrap();
                panic!("frame {f}: pixel ({}, {}) differs: C {:08x}, Rust {:08x}", i % SCREEN_W, i / SCREEN_W, fbC[i], fbR[i]);
            }
            // the rotation matrix: within one (the C's -ffast-math rounding); then
            // the C's is used on both sides, so the stars stay comparable
            let mut mc = [0i16; 9];
            ref_aboutGetMatrix(mc.as_mut_ptr());
            let mr = test_matrix();
            for k in 0..9 {
                assert!((mc[k] as i32 - mr[k] as i32).abs() <= 1, "frame {f}: matrix entry {k}: C {} Rust {}", mc[k], mr[k]);
            }
            maxMatrixDiffs += (mc != mr) as usize;
            test_set_matrix(mc);

            if f % 50 == 0 || f == frames - 1 {
                let (c, r) = (dumpC(), test_dump());
                if c != r {
                    panic!("frame {f}: starfield state differs:\n  C:    {}\n  Rust: {}", &c[..200.min(c.len())], &r[..200.min(r.len())]);
                }
            }
        }

        // hide / exit
        for exit in [false, true] {
            let (u0, p0) = (std::ptr::read(&ui), std::ptr::read(&pushButtons));
            let f0 = fbC.clone();
            video.frameBuffer = fbC.as_mut_ptr();
            if exit { ref_exitAboutScreen() } else { ref_hideAboutScreen() }
            let (uiC, pbC) = (bytes(&ui).to_vec(), bytes(&pushButtons).to_vec());
            std::ptr::write(&mut ui, u0);
            std::ptr::write(&mut pushButtons, p0);
            fbR.copy_from_slice(&f0);
            video.frameBuffer = fbR.as_mut_ptr();
            if exit { exitAboutScreen() } else { hideAboutScreen() }
            assert!(fbC == fbR, "screen differs after {}", if exit { "exit" } else { "hide" });
            assert!(uiC == bytes(&ui) && pbC == bytes(&pushButtons), "ui/widgets differ after hide/exit");
        }
        eprintln!("about: {frames} starfield frames identical (matrix one off in {maxMatrixDiffs} of them, as allowed)");

        video.frameBuffer = saved.0;
        std::ptr::write(&mut ui, saved.1);
        std::ptr::write(&mut pushButtons, saved.2);
        std::ptr::write(&mut crate::ft2_replayer::song, saved.3);
    }
}
