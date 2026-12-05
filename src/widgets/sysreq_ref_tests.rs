//! Differential test: okBox() and inputBox() against the original C
//! (`ft2_sysreqs.c`). The dialogs run their own event loops, so a hook at
//! the end of flipFrame() drives them: every frame it records the screen,
//! then queues the next scripted input for the dialog's event polling (key
//! presses incl. repeats, mouse presses and releases at chosen positions,
//! modifier keys; not typed text, see frame_hook()). The C and the Rust get the same script; every
//! frame, the result, the edited text and the widget/mouse/keyboard state
//! afterwards must be identical. Only built when FT2_REF_DIR holds the
//! pre-port copy.

#![allow(static_mut_refs, non_upper_case_globals, non_snake_case)]

use std::ffi::{c_char, c_int, CString};

use super::checkboxes::checkBoxes;
use super::pushbuttons::pushButtons;
use super::sysreqs::*;
use super::textboxes::textBoxes;
use crate::ft2_bmp::loadBMPs;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_hpc::Hpc;
use crate::ft2_keyboard::*;
use crate::ft2_mouse::*;
use crate::ft2_structs::{editor, ui, Editor, Ui};
use crate::ft2_video::{setupSprites, video, FLIP_HOOK, PAL_NUM};

const FB_LEN: usize = SCREEN_W * SCREEN_H;

extern "C" {
    fn ref_okBox(t: i16, headline: *const c_char, text: *const c_char, cb: Option<unsafe extern "C" fn()>) -> i16;
    fn ref_inputBox(t: i16, headline: *const c_char, edText: *mut c_char, maxStrLen: u16) -> i16;

    fn SDL_Init(flags: u32) -> c_int;
    fn SDL_SetModState(modstate: u32);
}

const SDL_INIT_EVENTS: u32 = 0x4000;
const KMOD_LSHIFT: u32 = 0x0001;
const KMOD_LCTRL: u32 = 0x0040;
const KMOD_LGUI: u32 = 0x0400;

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

/// `SDL_Event`
#[repr(C, align(8))]
struct Ev([u8; SDL_EVENT_SIZE]);

impl Ev {
    fn new(kind: u32) -> Ev {
        let mut e = Ev([0; SDL_EVENT_SIZE]);
        e.0[..4].copy_from_slice(&kind.to_ne_bytes());
        e
    }
}

unsafe fn push_key(sym: i32, repeat: bool) {
    let mut e = Ev::new(SDL_KEYDOWN);
    e.0[SDL_EVENT_KEY_SYM_OFFSET..SDL_EVENT_KEY_SYM_OFFSET + 4].copy_from_slice(&sym.to_ne_bytes());
    e.0[SDL_EVENT_KEY_REPEAT_OFFSET] = repeat as u8;
    QUEUE.push_back(e.0);
}

unsafe fn push_button(down: bool, button: u8) {
    let mut e = Ev::new(if down { SDL_MOUSEBUTTONDOWN } else { SDL_MOUSEBUTTONUP });
    e.0[SDL_EVENT_BUTTON_OFFSET] = button;
    QUEUE.push_back(e.0);
}

// ---------------------------------------------------------------------------
// the per-frame script

struct Script {
    rng: Rng,
    frames: usize,
    /// framebuffer after each frame
    screens: Vec<Vec<u32>>,
    pos: (i32, i32),
    input_box: bool,
}

static mut SCRIPT: Option<Script> = None;
static mut CHECKBOX_CALLS: u32 = 0;
static mut TRACE: bool = false;

/// The scripted events (both sides poll this instead of SDL's queue: pushing
/// events into sdl2-compat without a video subsystem corrupts memory)
static mut QUEUE: std::collections::VecDeque<[u8; SDL_EVENT_SIZE]> = std::collections::VecDeque::new();

unsafe fn poll(ev: *mut u8) -> c_int {
    match QUEUE.pop_front() {
        Some(e) => {
            std::ptr::copy_nonoverlapping(e.as_ptr(), ev, SDL_EVENT_SIZE);
            1
        }
        None => 0,
    }
}

/// SDL_PollEvent() for the C reference (renamed in build.rs)
#[no_mangle]
unsafe extern "C" fn ref_SDL_PollEvent(ev: *mut u8) -> c_int {
    poll(ev)
}

unsafe extern "C" fn checkbox_callback() {
    CHECKBOX_CALLS += 1;
}

/// A point on a random visible dialog button (or the text box / anywhere).
unsafe fn target(r: &mut Rng, input_box: bool) -> (i32, i32) {
    match r.below(4) {
        0 | 1 => {
            let p = &pushButtons[r.below(8) as usize];
            if p.visible {
                return (p.x as i32 + r.range(-2, p.w as i32 + 1), p.y as i32 + r.range(-1, p.h as i32));
            }
        }
        2 => {
            if input_box {
                let t = &textBoxes[0];
                return (t.x as i32 + r.range(-2, t.w as i32 + 1), t.y as i32 + r.range(0, t.h as i32 - 1));
            }
            let c = &checkBoxes[0];
            if c.visible {
                return (c.x as i32 + r.range(-2, c.clickAreaWidth as i32), c.y as i32 + r.range(0, 11));
            }
        }
        _ => {}
    }
    (r.range(0, SCREEN_W as i32 - 1), r.range(0, SCREEN_H as i32 - 1))
}

/// Called at the end of every frame: record it, queue the next input.
unsafe fn frame_hook() {
    let Some(s) = SCRIPT.as_mut() else { return };
    if TRACE {
        eprintln!("  frame {}", s.frames);
    }
    s.screens.push(std::slice::from_raw_parts(video.frameBuffer, FB_LEN).to_vec());
    s.frames += 1;
    let r = &mut s.rng;

    // modifiers (inputBox() reads them every frame)
    let mut m = 0;
    if r.below(5) == 0 {
        m |= KMOD_LSHIFT;
    }
    if r.below(8) == 0 {
        m |= KMOD_LCTRL;
    }
    if r.below(12) == 0 {
        m |= KMOD_LGUI;
    }
    SDL_SetModState(m);

    // close a dialog that is still open after many frames
    if s.frames > 120 {
        push_key(SDLK_ESCAPE, false);
    } else {
        for _ in 0..r.below(3) {
            // (closing keys are rarer, so dialogs see more input before they close)
            let k = r.below(40);
            match if k >= 10 { 6 + k % 4 } else { k } {
                0 => push_key(if r.below(3) == 0 { SDLK_ESCAPE } else { SDLK_RETURN }, r.below(2) == 0),
                1 => push_key(SDLK_ESCAPE, true), // a held-down Esc (okBox ignores it)
                2 | 3 => {
                    // a dialog shortcut, an editing key, or another key
                    const KEYS: [u8; 14] = *b"ocynesilrmpqxa";
                    let sym = match r.below(3) {
                        0 => KEYS[r.below(14) as usize] as i32,
                        1 => [SDLK_LEFT, SDLK_RIGHT, SDLK_HOME, SDLK_END, SDLK_BACKSPACE, SDLK_DELETE]
                            [r.below(6) as usize],
                        _ => r.range(32, 126),
                    };
                    push_key(sym, r.below(8) == 0);
                }
                4 | 5 => {
                    // (Typed text would be an SDL_TEXTINPUT event, but pushing one crashes
                    // sdl2-compat without a video subsystem. Typing is covered by the
                    // text box test; here it's a shortcut or a printable key instead.)
                    push_key(r.range(32, 126), false);
                }
                6 => s.pos = target(r, s.input_box),
                7 => push_button(true, if r.below(4) == 0 { SDL_BUTTON_RIGHT } else { SDL_BUTTON_LEFT }),
                8 => push_button(false, if r.below(4) == 0 { SDL_BUTTON_RIGHT } else { SDL_BUTTON_LEFT }),
                _ => {}
            }
        }
    }

    // the mouse position for the next frame (readMouseXY() keeps it with setPosFlag)
    (mouse.x, mouse.y) = s.pos;
    mouse.setPosFlag = true;
}

// ---------------------------------------------------------------------------

/// Everything a dialog leaves behind.
#[derive(Debug, PartialEq)]
struct Outcome {
    result: i16,
    text: Vec<u8>,
    frames: usize,
    mouse: Vec<i64>,
    keyb: Vec<bool>,
    flags: Vec<bool>,
    buttons: Vec<Vec<i64>>,
    checkbox: Vec<i64>,
    textbox: Vec<i64>,
    checkbox_calls: u32,
}

unsafe fn outcome(result: i16, text: &[c_char], s: &Script) -> Outcome {
    let m = &mouse;
    let c = &checkBoxes[0];
    let t = &textBoxes[0];
    Outcome {
        result,
        text: text.iter().map(|&c| c as u8).collect(),
        frames: s.frames,
        mouse: vec![
            m.leftButtonPressed as i64, m.rightButtonPressed as i64, m.lastUsedObjectID as i64,
            m.lastUsedObjectType as i64, m.lastEditBox as i64, m.mode as i64, m.xBias as i64,
        ],
        keyb: vec![
            keyb.ignoreCurrKeyUp, keyb.ignoreNoteEnterKey, keyb.ignoreTextEditKey, keyb.leftShiftPressed,
            keyb.leftCtrlPressed,
        ],
        flags: vec![ui.sysReqShown, editor.editTextFlag, editor.busy],
        buttons: pushButtons[..8]
            .iter()
            .map(|p| vec![p.x as i64, p.y as i64, p.w as i64, p.h as i64, p.state as i64, p.visible as i64])
            .collect(),
        checkbox: vec![c.x as i64, c.y as i64, c.checked as i64, c.visible as i64, c.state as i64],
        textbox: vec![
            t.x as i64, t.y as i64, t.w as i64, t.maxChars as i64, t.cursorPos as i64, t.bufOffset as i64,
            t.visible as i64,
        ],
        checkbox_calls: CHECKBOX_CALLS,
    }
}

/// Runs one dialog on one side with the script from `seed`.
unsafe fn run_dialog(
    start: &(Ui, Editor),
    rust: bool,
    seed: u64,
    input: bool,
    type_: i16,
    headline: &CString,
    text: &CString,
    with_checkbox: bool,
    edText: &[c_char],
    maxLen: u16,
    fb: &mut [u32],
) -> (Outcome, Vec<Vec<u32>>) {
    // the same starting point for both sides (closing a dialog can show
    // the pattern editor, which changes ui/editor state)
    std::ptr::copy_nonoverlapping(&start.0, &mut ui, 1);
    std::ptr::copy_nonoverlapping(&start.1, &mut editor, 1);
    fb.fill(0);
    for i in 0..FB_LEN {
        fb[i] = ((((i / SCREEN_W) % PAL_NUM) as u32) << 24) | 0x10101 * ((i % 7) as u32);
    }
    video.frameBuffer = fb.as_mut_ptr();
    QUEUE.clear();
    SDL_SetModState(0);
    std::ptr::write_bytes(&mut mouse, 0, 1);
    mouse.lastUsedObjectID = OBJECT_ID_NONE;
    mouse.lastEditBox = -1;
    for p in pushButtons[..8].iter_mut() {
        (p.x, p.y, p.w, p.h, p.state, p.visible) = (0, 0, 0, 0, 0, false);
    }
    checkBoxes[0].visible = false;
    checkBoxes[0].checked = false;
    checkBoxes[0].state = 0;
    keyb.ignoreCurrKeyUp = false;
    keyb.ignoreNoteEnterKey = false;
    keyb.ignoreTextEditKey = false;
    ui.sysReqShown = false;
    editor.editTextFlag = false;
    CHECKBOX_CALLS = 0;
    SCRIPT = Some(Script { rng: Rng(seed), frames: 0, screens: Vec::new(), pos: (0, 0), input_box: input });

    let mut buf = edText.to_vec();
    let cb = with_checkbox.then_some(checkbox_callback as unsafe extern "C" fn());
    if TRACE {
        eprintln!("dialog: rust={rust} inputBox={input} type={type_}");
    }
    let result = match (input, rust) {
        (false, true) => okBox(type_, headline.as_ptr(), text.as_ptr(), cb),
        (false, false) => ref_okBox(type_, headline.as_ptr(), text.as_ptr(), cb),
        (true, true) => inputBox(type_, headline.as_ptr(), buf.as_mut_ptr(), maxLen),
        (true, false) => ref_inputBox(type_, headline.as_ptr(), buf.as_mut_ptr(), maxLen),
    };

    let s = SCRIPT.take().unwrap();
    (outcome(result, &buf, &s), s.screens)
}

fn random_text(r: &mut Rng, max: usize) -> String {
    let n = r.below(max as u64 + 1) as usize;
    (0..n).map(|_| (r.range(32, 126) as u8) as char).collect()
}

#[test]
fn dialogs_match_c() {
    let _g = crate::test_support::lock_globals();
    let dialogs: usize = std::env::var("FT2_TEST_DIALOGS").ok().and_then(|v| v.parse().ok()).unwrap_or(400);
    let mut r = Rng(0xD1A1_0605);
    let mut fb_r = vec![0u32; FB_LEN];
    let mut fb_c = vec![0u32; FB_LEN];

    unsafe {
        assert_eq!(SDL_Init(SDL_INIT_EVENTS), 0);
        assert!(loadBMPs());
        assert!(setupSprites());
        let saved_fb = video.frameBuffer;
        for i in 0..PAL_NUM {
            video.palette[i] = ((i as u32) << 24) | (r.next() as u32 & 0xFFFFFF);
        }
        // no frame-rate waiting in flipFrame()
        video.vsync60HzPresent = false;
        video.vblankHpc = Hpc::default();
        // no screens shown (other tests set ui flags, e.g. the scopes, which animate)
        let saved_ui = std::ptr::read(&ui);
        crate::test_support::zero_ui();
        // no song playing and no instrument selected: earlier tests leave the replayer
        // running, sync queues filled and instr[] pointing at freed memory
        // (the filter dialog's preview reads the current sample)
        crate::ft2_replayer::songPlaying = false;
        crate::ft2_audio::resetSyncQueues();
        let saved_instr = editor.curInstr;
        editor.curInstr = 0;
        // (a song's channel count, for the pattern editor drawn when a dialog closes:
        // 0 when no earlier test loaded one)
        let saved_channels = crate::ft2_replayer::song.numChannels;
        if saved_channels == 0 {
            crate::ft2_replayer::song.numChannels = 8;
        }
        // the reserved dialog widgets as in the app (other tests change them)
        for p in pushButtons[..8].iter_mut() {
            std::ptr::write_bytes(p, 0, 1);
        }
        std::ptr::write_bytes(&mut checkBoxes[0], 0, 1);
        std::ptr::write_bytes(&mut textBoxes[0], 0, 1);
        FLIP_HOOK = Some(frame_hook);
        TEST_POLL_EVENT = Some(poll);
        TRACE = std::env::var("FT2_TEST_TRACE").is_ok();

        // every dialog starts with no screens shown (closing a dialog can show
        // the pattern editor, whose data other tests have freed)
        let base_ui: Ui = std::ptr::read(&ui);
        let (mut frames, mut results) = (0usize, [0usize; 6]);
        for d in 0..dialogs {
            let input = r.below(2) == 0;
            let type_ = r.below(7) as i16;
            std::ptr::copy_nonoverlapping(&base_ui, &mut ui, 1);
            ui.extendedPatternEditor = r.below(4) == 0;
            let headline = CString::new(random_text(&mut r, 40)).unwrap();
            let text = CString::new(random_text(&mut r, 90)).unwrap();
            let with_checkbox = r.below(3) == 0;
            let maxLen = r.range(1, 40) as u16;
            let mut edText: Vec<c_char> =
                random_text(&mut r, maxLen as usize).bytes().map(|b| b as c_char).collect();
            edText.resize(maxLen as usize + 1, 0);
            let seed = r.next();
            let start: (Ui, Editor) = (std::ptr::read(&ui), std::ptr::read(&editor));

            let (c, c_screens) =
                run_dialog(&start, false, seed, input, type_, &headline, &text, with_checkbox, &edText, maxLen, &mut fb_c);
            let (rs, r_screens) =
                run_dialog(&start, true, seed, input, type_, &headline, &text, with_checkbox, &edText, maxLen, &mut fb_r);

            let ctx = format!("dialog {d} ({} type {type_})", if input { "inputBox" } else { "okBox" });
            assert_eq!(r_screens.len(), c_screens.len(), "{ctx}: frame count differs");
            for (f, (a, b)) in r_screens.iter().zip(&c_screens).enumerate() {
                if a != b {
                    let diff: Vec<usize> = (0..FB_LEN).filter(|&i| a[i] != b[i]).collect();
                    let (x0, x1) = (diff.iter().map(|i| i % SCREEN_W).min().unwrap(), diff.iter().map(|i| i % SCREEN_W).max().unwrap());
                    let (y0, y1) = (diff.iter().map(|i| i / SCREEN_W).min().unwrap(), diff.iter().map(|i| i / SCREEN_W).max().unwrap());
                    let i = diff[0];
                    panic!(
                        "{ctx}: frame {f}: {} pixels differ in ({x0},{y0})..=({x1},{y1}); first ({}, {}): Rust {:08x}, C {:08x}",
                        diff.len(), i % SCREEN_W, i / SCREEN_W, a[i], b[i]
                    );
                }
            }
            assert_eq!(rs, c, "{ctx}: outcome differs");
            assert!(fb_r == fb_c, "{ctx}: final screen differs");

            frames += rs.frames;
            results[(rs.result.clamp(0, 5)) as usize] += 1;
        }
        eprintln!("dialogs: {dialogs} identical ({frames} frames; results 0..5: {results:?})");

        FLIP_HOOK = None;
        TEST_POLL_EVENT = None;
        video.frameBuffer = saved_fb;
        std::ptr::write(&mut ui, saved_ui);
        editor.curInstr = saved_instr;
        crate::ft2_replayer::song.numChannels = saved_channels;
        ui.sysReqShown = false;
        editor.editTextFlag = false;
        std::ptr::write_bytes(&mut mouse, 0, 1);
    }
}
