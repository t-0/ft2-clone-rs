//! Differential test: text boxes against the original C (`ft2_textboxes.c`).
//! Each side has its own table, text buffers and render buffers with the
//! same contents; both get the same random clicks, drags, editing keys (with
//! random modifiers), typed characters and redraws. Text, render buffers,
//! framebuffer, marking, cursor, mouse and keyboard state must stay
//! identical. The clipboard isn't reachable without a display, so pasting
//! is checked by hand. Only built when FT2_REF_DIR holds the pre-port copy.

#![allow(static_mut_refs, non_upper_case_globals, non_snake_case)]

use std::ffi::c_char;

use super::textboxes::*;
use crate::ft2_bmp::loadBMPs;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_keyboard::*;
use crate::ft2_mouse::*;
use crate::ft2_replayer::song;
use crate::ft2_structs::{editor, ui};
use crate::ft2_video::{sprites, video, PAL_NUM, SPRITE_TEXT_CURSOR};

const FB_LEN: usize = SCREEN_W * SCREEN_H;

extern "C" {
    static mut ref_textBoxes: [TextBox; NUM_TEXTBOXES];
    fn ref_textIsMarked() -> bool;
    fn ref_exitTextEditing();
    fn ref_getTextCursorX(t: *mut TextBox) -> i16;
    fn ref_getTextCursorY(t: *mut TextBox) -> i16;
    fn ref_drawTextBox(id: u16);
    fn ref_showTextBox(id: u16);
    fn ref_hideTextBox(id: u16);
    fn ref_handleTextBoxWhileMouseDown();
    fn ref_testTextBoxMouseDown() -> bool;
    fn ref_setTextCursorToEnd(t: *mut TextBox);
    fn ref_handleTextEditControl(keycode: i32);
    fn ref_handleTextEditInputChar(c: c_char);
    fn ref_getTextBoxStatics(out: *mut i32);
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

/// A random character: mostly printable ASCII, sometimes Nordic CP850
/// letters, other high characters or control characters.
fn random_char(r: &mut Rng) -> c_char {
    const NORDIC: [i8; 10] = [-124, -108, -122, -114, -103, -113, -101, -99, -111, -110];
    (match r.below(10) {
        0 => NORDIC[r.below(10) as usize],
        1 => (128 + r.below(128)) as u8 as i8,
        2 => r.below(32) as i8,
        _ => (32 + r.below(95)) as i8,
    }) as c_char
}

const KEYS: [i32; 15] = [
    SDLK_ESCAPE, SDLK_a, SDLK_x, SDLK_c, SDLK_v, SDLK_KP_ENTER, SDLK_RETURN, SDLK_LEFT, SDLK_RIGHT, SDLK_BACKSPACE,
    SDLK_DELETE, SDLK_HOME, SDLK_END, b'q' as i32, 0x4000_0052, // an unhandled key, and up
];

// ---------------------------------------------------------------------------

/// Text, render buffer and fields of every box (pointers as contents).
unsafe fn table_state(tab: &[TextBox; NUM_TEXTBOXES]) -> Vec<(Vec<i64>, Vec<u8>, Vec<u8>)> {
    tab.iter()
        .map(|t| {
            let fields = vec![
                t.x as i64, t.y as i64, t.w as i64, t.h as i64, t.tx as i64, t.ty as i64, t.maxChars as i64,
                t.rightMouseButton as i64, t.changeMouseCursor as i64, t.visible as i64, t.cursorPos as i64,
                t.renderW as i64, t.renderBufW as i64, t.renderBufH as i64, t.bufOffset as i64,
                t.textPtr.is_null() as i64,
            ];
            let text = if t.textPtr.is_null() {
                vec![]
            } else {
                std::slice::from_raw_parts(t.textPtr as *const u8, t.maxChars as usize + 1).to_vec()
            };
            let buf = if t.renderBuf.is_null() {
                vec![]
            } else {
                std::slice::from_raw_parts(t.renderBuf, t.renderBufW as usize * t.renderBufH as usize).to_vec()
            };
            (fields, text, buf)
        })
        .collect()
}

fn mouse_fields(m: &Mouse) -> Vec<i64> {
    vec![
        m.leftButtonPressed as i64, m.rightButtonPressed as i64, m.lastUsedObjectID as i64,
        m.lastUsedObjectType as i64, m.lastEditBox as i64, m.x as i64, m.y as i64,
    ]
}

unsafe fn keyb_fields() -> Vec<bool> {
    vec![
        keyb.ignoreCurrKeyUp, keyb.ignoreNoteEnterKey, keyb.leftShiftPressed, keyb.leftCtrlPressed,
        keyb.leftAltPressed, keyb.leftCommandPressed,
    ]
}

/// State both sides share (saved before the C runs, restored before the Rust).
struct Shared {
    mouse: Mouse,
    editTextFlag: bool,
    blink: u8,
    keyb: Vec<bool>,
    cursor: (i16, i16),
    modified: (bool, bool),
}

unsafe fn save_shared() -> Shared {
    let c = &sprites[SPRITE_TEXT_CURSOR as usize];
    Shared {
        mouse: std::ptr::read(&mouse),
        editTextFlag: editor.editTextFlag,
        blink: editor.textCursorBlinkCounter,
        keyb: keyb_fields(),
        cursor: (c.newX, c.newY),
        modified: (song.isModified, editor.updateWindowTitle),
    }
}

unsafe fn restore_shared(s: &Shared) {
    std::ptr::write(&mut mouse, std::ptr::read(&s.mouse));
    editor.editTextFlag = s.editTextFlag;
    editor.textCursorBlinkCounter = s.blink;
    [keyb.ignoreCurrKeyUp, keyb.ignoreNoteEnterKey, keyb.leftShiftPressed, keyb.leftCtrlPressed, keyb.leftAltPressed, keyb.leftCommandPressed] =
        [s.keyb[0], s.keyb[1], s.keyb[2], s.keyb[3], s.keyb[4], s.keyb[5]];
    let c = &mut sprites[SPRITE_TEXT_CURSOR as usize];
    (c.newX, c.newY) = s.cursor;
    (song.isModified, editor.updateWindowTitle) = s.modified;
}

unsafe fn shared_now() -> Vec<i64> {
    let c = &sprites[SPRITE_TEXT_CURSOR as usize];
    let mut v = mouse_fields(&mouse);
    v.extend([
        editor.editTextFlag as i64, editor.textCursorBlinkCounter as i64, c.newX as i64, c.newY as i64,
        song.isModified as i64, editor.updateWindowTitle as i64,
    ]);
    v.extend(keyb_fields().into_iter().map(|b| b as i64));
    v
}

// ---------------------------------------------------------------------------

/// A point inside a random visible box with text (or anywhere).
unsafe fn random_point(r: &mut Rng) -> (i32, i32) {
    if r.below(6) != 0 {
        for _ in 0..8 {
            let t = &textBoxes[r.below(NUM_TEXTBOXES as u64) as usize];
            if t.visible && !t.textPtr.is_null() {
                return (t.x as i32 + r.range(-3, t.w as i32 + 2), t.y as i32 + r.range(-1, t.h as i32));
            }
        }
    }
    (r.range(0, SCREEN_W as i32 - 1), r.range(0, SCREEN_H as i32 - 1))
}

unsafe fn editing_ok() -> bool {
    editor.editTextFlag
        && (0..NUM_TEXTBOXES as i16).contains(&mouse.lastEditBox)
        && !textBoxes[mouse.lastEditBox as usize].textPtr.is_null()
}

/// Runs one random operation on the Rust (`rust`) or C side.
unsafe fn run_op(op: usize, rust: bool, r: &mut Rng) -> i64 {
    let id = r.below(NUM_TEXTBOXES as u64) as u16;
    let mut result = 0;
    match op {
        0 => {
            if r.below(3) == 0 {
                if rust { hideTextBox(id) } else { ref_hideTextBox(id) }
            } else if rust {
                showTextBox(id)
            } else {
                ref_showTextBox(id)
            }
        }
        1 => {
            if rust { drawTextBox(id) } else { ref_drawTextBox(id) }
        }
        2 => {
            // mouse down (as mouseButtonDownHandler() does)
            let (x, y) = random_point(r);
            (mouse.x, mouse.y) = (x, y);
            mouse.rightButtonPressed = r.below(3) == 0;
            mouse.leftButtonPressed = !mouse.rightButtonPressed;
            mouse.lastUsedObjectID = OBJECT_ID_NONE;
            mouse.lastUsedObjectType = OBJECT_NONE;
            result = if rust { testTextBoxMouseDown() } else { ref_testTextBoxMouseDown() } as i64;
        }
        3 => {
            // drag (handleLastGUIObjectDown())
            mouse.x += r.range(-25, 25);
            if mouse.lastUsedObjectType == OBJECT_TEXTBOX && mouse.lastUsedObjectID != OBJECT_ID_NONE {
                if rust { handleTextBoxWhileMouseDown() } else { ref_handleTextBoxWhileMouseDown() }
            }
        }
        4 => {
            // an editing key, with random modifiers
            let key = KEYS[r.below(KEYS.len() as u64) as usize];
            keyb.leftShiftPressed = r.below(3) == 0;
            keyb.leftCtrlPressed = r.below(4) == 0;
            keyb.leftCommandPressed = r.below(6) == 0;
            // (not ALT+ENTER: that toggles fullscreen, which needs a window)
            keyb.leftAltPressed = key != SDLK_RETURN && key != SDLK_KP_ENTER && r.below(5) == 0;
            if editing_ok() {
                if rust { handleTextEditControl(key) } else { ref_handleTextEditControl(key) }
            }
        }
        5 => {
            let c = random_char(r);
            if editing_ok() {
                if rust { handleTextEditInputChar(c) } else { ref_handleTextEditInputChar(c) }
            }
        }
        6 => {
            if r.below(4) == 0 {
                if rust { exitTextEditing() } else { ref_exitTextEditing() }
            }
        }
        7 => {
            keyb.leftShiftPressed = r.below(2) == 0;
            if editing_ok() {
                let i = mouse.lastEditBox as usize;
                if rust {
                    setTextCursorToEnd(&mut textBoxes[i])
                } else {
                    ref_setTextCursorToEnd(&mut ref_textBoxes[i])
                }
            }
        }
        8 => {
            let t = if rust { &mut textBoxes[id as usize] } else { &mut ref_textBoxes[id as usize] };
            if !t.textPtr.is_null() {
                let (x, y) = if rust {
                    (getTextCursorX(t), getTextCursorY(t))
                } else {
                    (ref_getTextCursorX(t), ref_getTextCursorY(t))
                };
                result = ((x as i64) << 16) | (y as u16 as i64);
            }
        }
        _ => {
            if r.below(10) == 0 {
                ui.sysReqShown = !ui.sysReqShown;
            }
            result = if rust { textIsMarked() } else { ref_textIsMarked() } as i64;
        }
    }
    result
}

/// Both tables: same geometry (box 0 gets random geometry, as a system
/// request's input box), own text buffers with the same random text, own
/// render buffers (set up as setupGUI() does). The Disk Op file name box
/// has no text (exiting it would update the song file name).
unsafe fn setup_tables(r: &mut Rng, keep: &mut Vec<Vec<c_char>>, keep8: &mut Vec<Vec<u8>>) {
    let (x0, y0, w0, mc0) = (r.range(0, 450) as u16, r.range(0, 380) as u16, r.range(20, 170) as u16, r.range(1, 80) as u16);
    for i in 0..NUM_TEXTBOXES {
        // geometry from the C's untouched copy of the table (other tests change the real one)
        {
            let (t, c) = (&mut textBoxes[i], &ref_textBoxes[i]);
            (t.x, t.y, t.w, t.h, t.tx, t.ty, t.maxChars) = (c.x, c.y, c.w, c.h, c.tx, c.ty, c.maxChars);
            (t.rightMouseButton, t.changeMouseCursor) = (c.rightMouseButton, c.changeMouseCursor);
        }
        let len = {
            let t = &textBoxes[i];
            let mc = if i == 0 { mc0 } else { t.maxChars };
            r.below(mc as u64 + 1) as usize
        };
        let mc = if i == 0 { mc0 } else { textBoxes[i].maxChars };
        let visible = r.below(3) != 0;
        let mut text: Vec<c_char> = (0..len).map(|_| {
            let mut c = random_char(r);
            if c == 0 { c = b'0' as c_char; }
            c
        }).collect();
        text.resize(mc as usize + 1, 0);

        for t in [&mut textBoxes[i], &mut ref_textBoxes[i]] {
            if i == 0 {
                (t.x, t.y, t.w, t.h, t.tx, t.ty, t.maxChars) = (x0, y0, w0, 12, 2, 1, mc0);
                t.rightMouseButton = false;
                t.changeMouseCursor = true;
            }
            t.visible = visible;
            t.bufOffset = 0;
            t.cursorPos = 0;
            t.renderBufW = (9 + 1) * t.maxChars;
            t.renderBufH = 10;
            t.renderW = t.w - t.tx as u16 * 2;

            let mut buf = text.clone();
            let mut rb = vec![0u8; t.renderBufW as usize * t.renderBufH as usize];
            t.textPtr = if i as i16 == TB_DISKOP_FILENAME { std::ptr::null_mut() } else { buf.as_mut_ptr() };
            t.renderBuf = rb.as_mut_ptr();
            keep.push(buf);
            keep8.push(rb);
        }
    }
}

#[test]
fn text_boxes_match_c() {
    let _g = crate::test_support::lock_globals();
    let steps: usize = std::env::var("FT2_TEST_WIDGET_STEPS").ok().and_then(|v| v.parse().ok()).unwrap_or(100_000);
    let mut r = Rng(0x7E47_B0C5);
    let mut fb_r = vec![0u32; FB_LEN];
    let mut fb_c = vec![0u32; FB_LEN];

    unsafe {
        assert!(loadBMPs());
        let saved_fb = video.frameBuffer;
        let saved_mouse = std::ptr::read(&mouse);
        let saved_tables: Vec<(*mut c_char, *mut u8)> = textBoxes.iter().map(|t| (t.textPtr, t.renderBuf)).collect();

        for i in 0..PAL_NUM {
            video.palette[i] = ((i as u32) << 24) | (r.next() as u32 & 0xFFFFFF);
        }
        // background with palette indices in the top byte (drawTextBox() reads them)
        for i in 0..FB_LEN {
            let p = ((r.below(PAL_NUM as u64) as u32) << 24) | (r.next() as u32 & 0xFFFFFF);
            fb_r[i] = p;
            fb_c[i] = p;
        }

        let (mut keep, mut keep8) = (Vec::new(), Vec::new());
        setup_tables(&mut r, &mut keep, &mut keep8);
        mouse.lastEditBox = -1;
        editor.editTextFlag = false;
        ui.sysReqShown = false;
        // (the C's copies of these start at 0; other tests may have used the Rust's)
        (markX1, markX2, oldCursorPos, oldMouseX) = (0, 0, 0, 0);

        let mut counts = [0usize; 10];
        let mut edits = 0usize;
        for step in 0..steps {
            // while editing, half the steps are editing keys or typing
            let editing = editing_ok();
            let op = if editing && r.below(2) == 0 { 4 + r.below(2) as usize } else { r.below(10) as usize };
            counts[op] += 1;
            edits += editing as usize;

            let before = save_shared();
            let sysreq = ui.sysReqShown;
            let seed = r.clone();

            video.frameBuffer = fb_c.as_mut_ptr();
            let mut rc = seed.clone();
            let c_result = run_op(op, false, &mut rc);
            let c_shared = shared_now();
            let c_sysreq = ui.sysReqShown;
            let mut c_statics = [0i32; 4];
            ref_getTextBoxStatics(c_statics.as_mut_ptr());

            restore_shared(&before);
            ui.sysReqShown = sysreq;
            video.frameBuffer = fb_r.as_mut_ptr();
            let mut rr = seed;
            let r_result = run_op(op, true, &mut rr);
            r = rr;

            let ctx = format!("step {step} (op {op})");
            assert_eq!(r_result, c_result, "{ctx}: result differs");
            assert_eq!(shared_now(), c_shared, "{ctx}: mouse/editor/keyboard/cursor state differs");
            assert_eq!(ui.sysReqShown, c_sysreq);
            let r_statics = [markX1 as i32, markX2 as i32, oldCursorPos as i32, oldMouseX];
            assert_eq!(r_statics, c_statics, "{ctx}: marking/drag state differs");
            let (rs, cs) = (table_state(&textBoxes), table_state(&ref_textBoxes));
            for i in 0..NUM_TEXTBOXES {
                assert_eq!(rs[i].0, cs[i].0, "{ctx}: text box {i} fields differ");
                assert_eq!(rs[i].1, cs[i].1, "{ctx}: text box {i} text differs");
                assert_eq!(rs[i].2, cs[i].2, "{ctx}: text box {i} render buffer differs");
            }
            if fb_r != fb_c {
                let i = (0..FB_LEN).find(|&i| fb_r[i] != fb_c[i]).unwrap();
                panic!("{ctx}: framebuffer differs at ({}, {})", i % SCREEN_W, i / SCREEN_W);
            }
        }
        eprintln!("text boxes: {steps} steps identical (ops {counts:?}, {edits} while editing)");

        // restore the real tables
        for (t, (p, b)) in textBoxes.iter_mut().zip(saved_tables) {
            (t.textPtr, t.renderBuf) = (p, b);
            t.visible = false;
        }
        video.frameBuffer = saved_fb;
        std::ptr::write(&mut mouse, saved_mouse);
        editor.editTextFlag = false;
        ui.sysReqShown = false;
        drop((keep, keep8));
    }
}
