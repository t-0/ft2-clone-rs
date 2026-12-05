//! Differential test: Nibbles (`ft2_nibbles.rs`) against the original
//! `ft2_nibbles.c` (the "nibbles" reference group, own statics). Both play
//! the same random games in lockstep: screen show/hide/exit, play, help,
//! high scores, players/difficulty/surround/grid/wrap, steering keys for
//! both players, frames of movement (deaths, food, new levels, game over and
//! high score entry), and the cheat codes. Dialogs are answered with Enter
//! or Esc (the same on both sides); C's rand() is reseeded the same way.
//! Every step's game state, screen, widgets, ui/editor and high scores must
//! match.

#![allow(static_mut_refs, non_snake_case)]

use std::ffi::{c_char, c_int, c_uint, CStr};

use crate::ft2_bmp::loadBMPs;
use crate::ft2_config::config;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_hpc::Hpc;
use crate::ft2_keyboard::{keyb, SDLK_ESCAPE, SDLK_RETURN};
use crate::ft2_mouse::{mouse, OBJECT_ID_NONE};
use crate::ft2_nibbles::*;
use crate::ft2_structs::{editor, ui};
use crate::ft2_video::{setupSprites, video, PAL_NUM};
use crate::widgets::checkboxes::checkBoxes;
use crate::widgets::pushbuttons::pushButtons;
use crate::widgets::radiobuttons::radioButtons;
use crate::widgets::scrollbars::scrollBars;
use crate::widgets::sysreqs::{SDL_EVENT_KEY_SYM_OFFSET, SDL_KEYDOWN, TEST_POLL_EVENT};
use crate::widgets::textboxes::textBoxes;

const FB_LEN: usize = SCREEN_W * SCREEN_H;

extern "C" {
    fn ref_nibblesDump() -> *const c_char;
    fn ref_nibblesKeyAdministrator(scancode: c_int);
    fn ref_moveNibblesPlayers();
    fn ref_showNibblesScreen();
    fn ref_hideNibblesScreen();
    fn ref_exitNibblesScreen();
    fn ref_nibblesPlay();
    fn ref_nibblesHelp();
    fn ref_nibblesHighScore();
    fn ref_nibblesExit();
    fn ref_nibblesSet1Player();
    fn ref_nibblesSet2Players();
    fn ref_nibblesSetNovice();
    fn ref_nibblesSetAverage();
    fn ref_nibblesSetPro();
    fn ref_nibblesSetTriton();
    fn ref_nibblesToggleSurround();
    fn ref_nibblesToggleGrid();
    fn ref_nibblesToggleWrap();
    fn ref_testNibblesCheatCodes(keycode: i32) -> bool;

    fn srand(seed: c_uint);
    fn SDL_Init(flags: u32) -> c_int;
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

unsafe fn copy_into<T>(dst: &mut T, src: &[u8]) {
    std::ptr::copy_nonoverlapping(src.as_ptr(), dst as *mut T as *mut u8, std::mem::size_of::<T>());
}

static mut ANSWER: i32 = 0;
static mut DIALOGS: usize = 0;

/// Every dialog key: Enter or Esc (the step's choice).
unsafe fn poll(ev: *mut u8) -> c_int {
    let mut e = [0u8; 56];
    e[..4].copy_from_slice(&SDL_KEYDOWN.to_ne_bytes());
    e[SDL_EVENT_KEY_SYM_OFFSET..SDL_EVENT_KEY_SYM_OFFSET + 4].copy_from_slice(&ANSWER.to_ne_bytes());
    std::ptr::copy_nonoverlapping(e.as_ptr(), ev, 56);
    DIALOGS += 1;
    1
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Show,
    Hide,
    Exit,
    Play,
    Help,
    HighScore,
    ExitButton,
    Players(bool),
    Speed(u8),
    Surround,
    Grid,
    Wrap,
    Key(c_int),
    Frames(u16),
    Cheat(i32, bool),
    /// a whole cheat code: "skip" (true) or "triton"
    CheatCode(bool),
}

unsafe fn run_op(op: Op, rust: bool) {
    macro_rules! both {
        ($f:ident($($a:expr),*), $rf:ident) => {
            if rust { $f($($a),*) } else { $rf($($a),*) }
        };
    }
    match op {
        Op::Show => both!(showNibblesScreen(), ref_showNibblesScreen),
        Op::Hide => both!(hideNibblesScreen(), ref_hideNibblesScreen),
        Op::Exit => both!(exitNibblesScreen(), ref_exitNibblesScreen),
        Op::Play => both!(nibblesPlay(), ref_nibblesPlay),
        Op::Help => both!(nibblesHelp(), ref_nibblesHelp),
        Op::HighScore => both!(nibblesHighScore(), ref_nibblesHighScore),
        Op::ExitButton => both!(nibblesExit(), ref_nibblesExit),
        Op::Players(two) => {
            if two {
                both!(nibblesSet2Players(), ref_nibblesSet2Players)
            } else {
                both!(nibblesSet1Player(), ref_nibblesSet1Player)
            }
        }
        Op::Speed(s) => match s {
            0 => both!(nibblesSetNovice(), ref_nibblesSetNovice),
            1 => both!(nibblesSetAverage(), ref_nibblesSetAverage),
            2 => both!(nibblesSetPro(), ref_nibblesSetPro),
            _ => both!(nibblesSetTriton(), ref_nibblesSetTriton),
        },
        Op::Surround => both!(nibblesToggleSurround(), ref_nibblesToggleSurround),
        Op::Grid => both!(nibblesToggleGrid(), ref_nibblesToggleGrid),
        Op::Wrap => both!(nibblesToggleWrap(), ref_nibblesToggleWrap),
        Op::Key(k) => both!(nibblesKeyAdministrator(k), ref_nibblesKeyAdministrator),
        Op::Frames(n) => {
            for _ in 0..n {
                if editor.NI_Play {
                    both!(moveNibblesPlayers(), ref_moveNibblesPlayers);
                }
            }
        }
        Op::CheatCode(skip) => {
            keyb.leftShiftPressed = true;
            keyb.leftCtrlPressed = true;
            keyb.leftAltPressed = true;
            for &k in if skip { b"skip".as_slice() } else { b"triton".as_slice() } {
                let _ = both!(testNibblesCheatCodes(k as i32), ref_testNibblesCheatCodes);
            }
        }
        Op::Cheat(k, held) => {
            keyb.leftShiftPressed = held;
            keyb.leftCtrlPressed = held;
            keyb.leftAltPressed = held;
            let _ = both!(testNibblesCheatCodes(k), ref_testNibblesCheatCodes);
        }
    }
}

struct Shared {
    fb: Vec<u32>,
    ui: Vec<u8>,
    editor: Vec<u8>,
    mouse: Vec<u8>,
    keyb: Vec<u8>,
    config: Vec<u8>,
    widgets: Vec<u8>,
    video: Vec<u8>,
}

unsafe fn widgets() -> Vec<u8> {
    [bytes(&pushButtons), bytes(&radioButtons), bytes(&checkBoxes), bytes(&scrollBars), bytes(&textBoxes)].concat()
}

/// For comparing: without the dialog text box's pointer (the high score
/// name buffer is a local on each side).
unsafe fn widgets_cmp(w: &[u8]) -> Vec<u8> {
    let mut w = w.to_vec();
    let o = std::mem::size_of_val(&pushButtons)
        + std::mem::size_of_val(&radioButtons)
        + std::mem::size_of_val(&checkBoxes)
        + std::mem::size_of_val(&scrollBars)
        + std::mem::offset_of!(crate::widgets::textboxes::TextBox, textPtr);
    w[o..o + 8].fill(0);
    w
}

unsafe fn save(fb: &[u32]) -> Shared {
    Shared {
        fb: fb.to_vec(),
        ui: bytes(&ui).to_vec(),
        editor: bytes(&editor).to_vec(),
        mouse: bytes(&mouse).to_vec(),
        keyb: bytes(&keyb).to_vec(),
        config: bytes(&config).to_vec(),
        widgets: widgets(),
        video: bytes(&video).to_vec(),
    }
}

unsafe fn restore(s: &Shared, fb: &mut [u32]) {
    fb.copy_from_slice(&s.fb);
    copy_into(&mut ui, &s.ui);
    copy_into(&mut editor, &s.editor);
    copy_into(&mut mouse, &s.mouse);
    copy_into(&mut keyb, &s.keyb);
    copy_into(&mut config, &s.config);
    copy_into(&mut video, &s.video);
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

fn random_op(r: &mut Rng) -> Op {
    const KEYS: [c_int; 9] = [79, 80, 81, 82, 4, 7, 22, 26, 41]; // arrows, A D S W, Esc
    const CHEAT: &[u8] = b"skiptronx";
    match r.below(40) {
        0 => Op::Show,
        1 => Op::Hide,
        2 => Op::Exit,
        3 => Op::Play,
        4 => Op::Frames(1 + r.below(40) as u16),
        5 => Op::Help,
        6 => Op::HighScore,
        7 => Op::ExitButton,
        8 => Op::Players(r.below(2) == 0),
        9 => Op::Speed(r.below(4) as u8),
        10 => Op::Surround,
        11 => Op::Grid,
        12 => Op::Wrap,
        13..=22 => {
            let n = if r.below(30) == 0 { 9 } else { 8 };
            let k = KEYS[r.below(n) as usize];
            Op::Key(k)
        }
        23..=34 => Op::Frames(1 + r.below(40) as u16),
        35 | 36 => Op::CheatCode(r.below(12) != 0),
        _ => Op::Cheat(CHEAT[r.below(CHEAT.len() as u64) as usize] as i32, r.below(8) != 0),
    }
}

#[test]
fn nibbles_matches_c() {
    let _g = crate::test_support::lock_globals();
    let steps: usize = std::env::var("FT2_TEST_NIBBLES_STEPS").ok().and_then(|v| v.parse().ok()).unwrap_or(20000);
    let mut r = Rng(0x41BB_1E50);

    unsafe {
        assert_eq!(SDL_Init(0x4000), 0);
        assert!(loadBMPs());
        assert!(setupSprites());
        updatePattFontPtrs();
        let mut fb = vec![0u32; FB_LEN];
        let saved = (video.frameBuffer, save(&fb), std::ptr::read(&crate::ft2_replayer::song));
        video.frameBuffer = fb.as_mut_ptr();
        for i in 0..PAL_NUM {
            video.palette[i] = ((i as u32) << 24) | (0x1F2F3F * (i as u32 + 1) & 0xFFFFFF);
        }
        video.vsync60HzPresent = false;
        video.vblankHpc = Hpc::default();
        crate::test_support::zero_ui();
        crate::scopes::ft2_scopes::stopAllScopes();
        crate::ft2_replayer::songPlaying = false;
        crate::ft2_replayer::song.songLength = 1;
        crate::widgets::scrollbars::initializeScrollBars();
        mouse.lastUsedObjectID = OBJECT_ID_NONE;
        editor.NI_Play = false;
        (config.NI_NumPlayers, config.NI_Speed, config.NI_Surround, config.NI_Grid, config.NI_Wrap) = (0, 3, 0, 1, 0);
        for (i, h) in config.NI_HighScore.iter_mut().enumerate() {
            h.score = 2000 - 200 * i as i32; // (low, so game overs reach the table)
            h.level = i as u8;
            h.nameLen = 3;
            h.name = [0; 22];
            h.name[..3].copy_from_slice(&[b'A' as c_char + i as c_char, b'b' as c_char, b'c' as c_char]);
        }
        TEST_POLL_EVENT = Some(poll);

        let dump = |rust: bool| if rust { test_dump() } else { CStr::from_ptr(ref_nibblesDump()).to_string_lossy().into_owned() };
        let (mut levels, mut deaths, mut games, mut highs) = (0usize, 0usize, 0usize, 0usize);
        for step in 0..steps {
            let op = random_op(&mut r);
            let answer = if r.below(4) == 0 { SDLK_ESCAPE } else { SDLK_RETURN };
            let seed = r.next() as c_uint;

            let before = save(&fb);
            let d0 = dump(true);
            ANSWER = answer;
            srand(seed);
            run_op(op, false);
            let (c, cd) = (save(&fb), dump(false));
            restore(&before, &mut fb);
            ANSWER = answer;
            srand(seed);
            run_op(op, true);
            let rd = dump(true);

            let ctx = format!("step {step} ({op:?})");
            if cd != rd {
                let (cl, rl): (Vec<&str>, Vec<&str>) = (cd.lines().collect(), rd.lines().collect());
                let i = (0..3).find(|&i| cl.get(i) != rl.get(i)).unwrap();
                panic!("{ctx}: game state line {i} differs:\n  C:    {:.300}\n  Rust: {:.300}", cl[i], rl[i]);
            }
            if c.fb != fb {
                let i = (0..FB_LEN).find(|&i| c.fb[i] != fb[i]).unwrap();
                panic!("{ctx}: framebuffer differs at ({}, {})", i % SCREEN_W, i / SCREEN_W);
            }
            assert!(c.config == bytes(&config), "{ctx}: config (settings/high scores) differs");
            assert!(c.ui == bytes(&ui), "{ctx}: ui differs");
            assert!(c.editor == bytes(&editor), "{ctx}: editor differs");
            assert!(widgets_cmp(&c.widgets) == widgets_cmp(&widgets()), "{ctx}: widgets differ");
            assert!(c.keyb == bytes(&keyb), "{ctx}: keyboard state differs");

            let lvl = |d: &str| d.split("level=").nth(1).and_then(|s| s.split(' ').next()).map(String::from);
            levels += (lvl(&d0) != lvl(&rd)) as usize;
            let lives = |d: &str| d.split("lives=").nth(1).and_then(|s| s.split(' ').next()).map(String::from);
            deaths += (lives(&d0) != lives(&rd)) as usize;
            games += matches!(op, Op::Play) as usize;
            highs += (bytes(&config.NI_HighScore) != &before.config[std::mem::offset_of!(crate::ft2_config::Config, NI_HighScore)..][..std::mem::size_of_val(&config.NI_HighScore)]) as usize;
        }
        eprintln!(
            "nibbles: {steps} steps identical ({games} play presses, {deaths} lives changes, {levels} level changes, {highs} high score entries, {} dialog keys)",
            DIALOGS / 2
        );

        TEST_POLL_EVENT = None;
        restore(&saved.1, &mut fb);
        video.frameBuffer = saved.0;
        std::ptr::write(&mut crate::ft2_replayer::song, saved.2);
        editor.NI_Play = false;
        keyb.leftShiftPressed = false;
        keyb.leftCtrlPressed = false;
        keyb.leftAltPressed = false;
    }
}
