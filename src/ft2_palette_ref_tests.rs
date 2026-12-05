//! Differential test: the palette (`ft2_palette.rs`) against the original
//! `ft2_palette.c` (the "palette" reference group, own statics). Both run
//! in lockstep: random steps (the palette editor, editing each color with
//! the scroll bars and arrow buttons, presets, the user-defined palette's
//! contrast, setPalette() on random palettes, with/without hardware mouse;
//! error dialogs closed with Esc) compare the statics, the palette table,
//! video.palette, the screen and the widgets. Plus every contrast value
//! for both contrast colors on random RGBs.

#![allow(static_mut_refs, non_upper_case_globals, non_snake_case)]

use std::ffi::{c_char, c_int, CStr};

use crate::ft2_bmp::loadBMPs;
use crate::ft2_config::{config, ids::*};
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_hpc::Hpc;
use crate::ft2_keyboard::SDLK_ESCAPE;
use crate::ft2_mouse::*;
use crate::ft2_palette::*;
use crate::ft2_structs::ui;
use crate::ft2_tables::{palTable, Pal16};
use crate::ft2_video::{setupSprites, video, HARDWARE_MOUSE, PAL_NUM};
use crate::widgets::checkboxes::checkBoxes;
use crate::widgets::pushbuttons::pushButtons;
use crate::widgets::radiobuttons::radioButtons;
use crate::widgets::scrollbars::scrollBars;
use crate::widgets::sysreqs::{SDL_EVENT_KEY_SYM_OFFSET, SDL_KEYDOWN, TEST_POLL_EVENT};
use crate::widgets::textboxes::textBoxes;

const FB_LEN: usize = SCREEN_W * SCREEN_H;

extern "C" {
    fn ref_paletteDump() -> *const c_char;
    fn ref_setPalette(p: *const Pal16, redraw: bool);
    fn ref_sbPalRPos(pos: u32);
    fn ref_sbPalGPos(pos: u32);
    fn ref_sbPalBPos(pos: u32);
    fn ref_sbPalContrastPos(pos: u32);
    fn ref_configPalRDown();
    fn ref_configPalRUp();
    fn ref_configPalGDown();
    fn ref_configPalGUp();
    fn ref_configPalBDown();
    fn ref_configPalBUp();
    fn ref_configPalContDown();
    fn ref_configPalContUp();
    fn ref_showPaletteEditor();
    fn ref_rbConfigPalPatternText();
    fn ref_rbConfigPalBlockMark();
    fn ref_rbConfigPalTextOnBlock();
    fn ref_rbConfigPalMouse();
    fn ref_rbConfigPalDesktop();
    fn ref_rbConfigPalButttons();
    fn ref_rbConfigPalArctic();
    fn ref_rbConfigPalLitheDark();
    fn ref_rbConfigPalAuroraBorealis();
    fn ref_rbConfigPalRose();
    fn ref_rbConfigPalBlues();
    fn ref_rbConfigPalDarkMode();
    fn ref_rbConfigPalGold();
    fn ref_rbConfigPalViolent();
    fn ref_rbConfigPalHeavyMetal();
    fn ref_rbConfigPalWhyColors();
    fn ref_rbConfigPalJungle();
    fn ref_rbConfigPalUserDefined();
    static mut ref_cfg_ColorNum: u8;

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
}

fn bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

unsafe fn copy_into<T>(dst: &mut T, src: &[u8]) {
    std::ptr::copy_nonoverlapping(src.as_ptr(), dst as *mut T as *mut u8, std::mem::size_of::<T>());
}

/// Dialogs (the error messages) are closed with Esc.
unsafe fn poll(ev: *mut u8) -> c_int {
    let mut e = [0u8; 56];
    e[..4].copy_from_slice(&SDL_KEYDOWN.to_ne_bytes());
    e[SDL_EVENT_KEY_SYM_OFFSET..SDL_EVENT_KEY_SYM_OFFSET + 4].copy_from_slice(&SDLK_ESCAPE.to_ne_bytes());
    std::ptr::copy_nonoverlapping(e.as_ptr(), ev, 56);
    1
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Show,
    Color(u8),
    Preset(u8),
    Bar(u8, u32),
    Arrow(u8),
    SetPalette(u64, bool),
}

unsafe fn run_op(op: Op, rust: bool) {
    macro_rules! both {
        ($f:ident($($a:expr),*), $rf:ident) => {
            if rust { $f($($a),*) } else { $rf($($a),*) }
        };
    }
    match op {
        Op::Show => both!(showPaletteEditor(), ref_showPaletteEditor),
        Op::Color(c) => match c {
            0 => both!(rbConfigPalPatternText(), ref_rbConfigPalPatternText),
            1 => both!(rbConfigPalBlockMark(), ref_rbConfigPalBlockMark),
            2 => both!(rbConfigPalTextOnBlock(), ref_rbConfigPalTextOnBlock),
            3 => both!(rbConfigPalMouse(), ref_rbConfigPalMouse),
            4 => both!(rbConfigPalDesktop(), ref_rbConfigPalDesktop),
            _ => both!(rbConfigPalButttons(), ref_rbConfigPalButttons),
        },
        Op::Preset(p) => match p {
            0 => both!(rbConfigPalArctic(), ref_rbConfigPalArctic),
            1 => both!(rbConfigPalLitheDark(), ref_rbConfigPalLitheDark),
            2 => both!(rbConfigPalAuroraBorealis(), ref_rbConfigPalAuroraBorealis),
            3 => both!(rbConfigPalRose(), ref_rbConfigPalRose),
            4 => both!(rbConfigPalBlues(), ref_rbConfigPalBlues),
            5 => both!(rbConfigPalDarkMode(), ref_rbConfigPalDarkMode),
            6 => both!(rbConfigPalGold(), ref_rbConfigPalGold),
            7 => both!(rbConfigPalViolent(), ref_rbConfigPalViolent),
            8 => both!(rbConfigPalHeavyMetal(), ref_rbConfigPalHeavyMetal),
            9 => both!(rbConfigPalWhyColors(), ref_rbConfigPalWhyColors),
            10 => both!(rbConfigPalJungle(), ref_rbConfigPalJungle),
            _ => both!(rbConfigPalUserDefined(), ref_rbConfigPalUserDefined),
        },
        Op::Bar(b, pos) => match b {
            0 => both!(sbPalRPos(pos), ref_sbPalRPos),
            1 => both!(sbPalGPos(pos), ref_sbPalGPos),
            2 => both!(sbPalBPos(pos), ref_sbPalBPos),
            _ => both!(sbPalContrastPos(pos), ref_sbPalContrastPos),
        },
        Op::Arrow(a) => match a {
            0 => both!(configPalRDown(), ref_configPalRDown),
            1 => both!(configPalRUp(), ref_configPalRUp),
            2 => both!(configPalGDown(), ref_configPalGDown),
            3 => both!(configPalGUp(), ref_configPalGUp),
            4 => both!(configPalBDown(), ref_configPalBDown),
            5 => both!(configPalBUp(), ref_configPalBUp),
            6 => both!(configPalContDown(), ref_configPalContDown),
            _ => both!(configPalContUp(), ref_configPalContUp),
        },
        Op::SetPalette(seed, redraw) => {
            let mut r = Rng(seed | 1);
            let p: Vec<Pal16> =
                (0..16).map(|_| Pal16 { r: r.below(64) as u8, g: r.below(64) as u8, b: r.below(64) as u8 }).collect();
            both!(setPalette(p.as_ptr(), redraw), ref_setPalette)
        }
    }
}

/// The scroll bars call back into the side's own handlers.
unsafe fn set_callbacks(rust: bool) {
    let cb: [(u16, unsafe extern "C" fn(u32), unsafe extern "C" fn(u32)); 4] = [
        (SB_PAL_R, sbPalRPos, ref_sbPalRPos),
        (SB_PAL_G, sbPalGPos, ref_sbPalGPos),
        (SB_PAL_B, sbPalBPos, ref_sbPalBPos),
        (SB_PAL_CONTRAST, sbPalContrastPos, ref_sbPalContrastPos),
    ];
    for (id, r, c) in cb {
        scrollBars[id as usize].callbackFunc = Some(if rust { r } else { c });
    }
}

struct Shared {
    fb: Vec<u32>,
    ui: Vec<u8>,
    mouse: Vec<u8>,
    widgets: Vec<u8>,
    pal: Vec<u8>,
    vpal: Vec<u8>,
    config: Vec<u8>,
}

unsafe fn widgets() -> Vec<u8> {
    [bytes(&pushButtons), bytes(&radioButtons), bytes(&checkBoxes), bytes(&scrollBars), bytes(&textBoxes)].concat()
}

unsafe fn save(fb: &[u32]) -> Shared {
    Shared {
        fb: fb.to_vec(),
        ui: bytes(&ui).to_vec(),
        mouse: bytes(&mouse).to_vec(),
        widgets: widgets(),
        pal: bytes(&palTable).to_vec(),
        vpal: bytes(&video.palette).to_vec(),
        config: bytes(&config).to_vec(),
    }
}

unsafe fn restore(s: &Shared, fb: &mut [u32]) {
    fb.copy_from_slice(&s.fb);
    copy_into(&mut ui, &s.ui);
    copy_into(&mut mouse, &s.mouse);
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
    copy_into(&mut palTable, &s.pal);
    copy_into(&mut video.palette, &s.vpal);
    copy_into(&mut config, &s.config);
}

unsafe fn dump(rust: bool) -> String {
    if rust {
        test_dump()
    } else {
        CStr::from_ptr(ref_paletteDump()).to_string_lossy().into_owned()
    }
}

unsafe fn step(op: Op, fb: &mut Vec<u32>, ctx: &str) {
    let before = save(fb);
    set_callbacks(false);
    run_op(op, false);
    set_callbacks(true);
    let c = (dump(false), save(fb), ref_cfg_ColorNum);
    restore(&before, fb);
    run_op(op, true);
    let r = (dump(true), save(fb), cfg_ColorNum);

    assert_eq!(c.0, r.0, "{ctx}: palette editor state differs");
    assert_eq!(c.2, r.2, "{ctx}: cfg_ColorNum differs");
    assert!(c.1.pal == r.1.pal, "{ctx}: palette table differs");
    assert!(c.1.vpal == r.1.vpal, "{ctx}: video.palette differs");
    assert!(c.1.config == r.1.config, "{ctx}: config differs");
    if c.1.fb != r.1.fb {
        let i = (0..FB_LEN).find(|&i| c.1.fb[i] != r.1.fb[i]).unwrap();
        panic!("{ctx}: framebuffer differs at ({}, {})", i % SCREEN_W, i / SCREEN_W);
    }
    assert!(c.1.ui == r.1.ui, "{ctx}: ui differs");
    assert!(c.1.mouse == r.1.mouse, "{ctx}: mouse differs");
    assert!(c.1.widgets == r.1.widgets, "{ctx}: widgets differ");
}

#[test]
fn palette_matches_c() {
    let _g = crate::test_support::lock_globals();
    let steps: usize = std::env::var("FT2_TEST_PALETTE_STEPS").ok().and_then(|v| v.parse().ok()).unwrap_or(3000);
    let mut r = Rng(0x9A1E_77E5);

    unsafe {
        assert_eq!(SDL_Init(0x4000), 0);
        assert!(loadBMPs());
        assert!(setupSprites());
        let mut fb = vec![0u32; FB_LEN];
        let saved = (video.frameBuffer, save(&fb));
        video.frameBuffer = fb.as_mut_ptr();
        for (i, px) in fb.iter_mut().enumerate() {
            *px = (((i % PAL_NUM) as u32) << 24) | (i as u32 & 0xFFFFFF);
        }
        video.vsync60HzPresent = false;
        video.vblankHpc = Hpc::default();
        crate::test_support::zero_ui();
        crate::scopes::ft2_scopes::stopAllScopes();
        mouse.lastUsedObjectID = OBJECT_ID_NONE;
        crate::widgets::scrollbars::initializeScrollBars(); // (sizes the palette bars, as at startup)
        TEST_POLL_EVENT = Some(poll);
        config.cfg_StdPalNum = 11; // user defined
        ref_cfg_ColorNum = cfg_ColorNum;
        // both editors start from the same color values
        step(Op::Show, &mut fb, "setup");

        // every contrast for both contrast colors
        for color in [4u8, 5] {
            step(Op::Color(color), &mut fb, "contrast setup");
            for contrast in 0..=100u32 {
                for _ in 0..3 {
                    for (bar, v) in [(0u8, r.below(64) as u32), (1, r.below(64) as u32), (2, r.below(64) as u32)] {
                        step(Op::Bar(bar, v), &mut fb, &format!("color {color} rgb"));
                    }
                    step(Op::Bar(3, contrast), &mut fb, &format!("color {color} contrast {contrast}"));
                }
            }
        }

        // random steps
        for s in 0..steps {
            if r.below(10) == 0 {
                config.specialFlags2 ^= HARDWARE_MOUSE;
            }
            let op = match r.below(12) {
                0 => Op::Show,
                1 | 2 => Op::Color(r.below(6) as u8),
                3 => Op::Preset(if r.below(3) == 0 { r.below(12) as u8 } else { 11 }),
                4..=7 => Op::Bar(r.below(4) as u8, r.below(110) as u32),
                8..=10 => Op::Arrow(r.below(8) as u8),
                _ => Op::SetPalette(r.next(), r.below(2) == 0),
            };
            step(op, &mut fb, &format!("step {s} ({op:?})"));
        }
        eprintln!("palette: {steps} steps and 606 contrast settings identical");

        TEST_POLL_EVENT = None;
        restore(&saved.1, &mut fb);
        video.frameBuffer = saved.0;
        mouse.lastUsedObjectID = OBJECT_ID_NONE;
        mouse.lastUsedObjectType = OBJECT_NONE;
    }
}
