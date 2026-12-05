//! Differential test: pattern editing (`ft2_edit.rs`) against the original
//! `ft2_edit.c` (the "edit" reference group, own statics). Random steps run
//! in lockstep (state saved, C run, state restored, Rust run) on random
//! songs: edit keys (note keys, note off, hex/volume/effect keys in every
//! cursor column, Delete with modifiers, the French keyboard kludge) in idle,
//! edit and record modes; recordNote() with multi-channel record/edit/jazz,
//! quantization and key release recording, with the song playing or not;
//! macros; inserting/deleting notes and lines; every transpose (with the
//! "notes will be erased" box answered either way); cut/copy/paste of
//! tracks, patterns and blocks with the masks; remapping; volume
//! scale-fading with typed factors. Patterns, song, editor, config, ui,
//! cursor, keyboard state, the block mark, the channels, the statics (with
//! hashes of the copy buffers) and the screen must match.
//!
//! The fixed C bugs are kept out of the random steps and checked on their
//! own: the paste mask (equal to the copy mask here), key release recording
//! into an unallocated next pattern (the song's patterns are allocated
//! first), the scale-fade text overflow (factors stay small) and scale-fade
//! not marking the song as modified (the flags are set before the step).

#![allow(static_mut_refs, non_snake_case)]

use std::collections::VecDeque;
use std::ffi::{c_char, c_int, c_void, CStr};

use crate::ft2_bmp::loadBMPs;
use crate::ft2_config::config;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_edit::*;
use crate::ft2_keyboard::{keyb, Keyb, SDLK_BACKSPACE, SDLK_DELETE, SDLK_ESCAPE, SDLK_RETURN};
use crate::ft2_pattern_draw::{pattMark, updatePattFontPtrs, PattMark};
use crate::ft2_replayer::*;
use crate::ft2_structs::{cursor, editor, ui};
use crate::ft2_tables::{key2EfxTab, key2HexTab, key2VolTab};
use crate::ft2_video::{setupSprites, video, PAL_NUM};
use crate::widgets::scrollbars::initializeScrollBars;
use crate::widgets::sysreqs::{SDL_EVENT_KEY_SYM_OFFSET, SDL_EVENT_TEXT_OFFSET, SDL_KEYDOWN, SDL_TEXTINPUT, TEST_POLL_EVENT};

const FB_LEN: usize = SCREEN_W * SCREEN_H;
const SDL_EVENT_SIZE: usize = 56;
const PATT_BYTES: usize = MAX_PATT_LEN * TRACK_WIDTH;

extern "C" {
    fn ref_editDump() -> *const c_char;
    fn ref_handleEditKeys(keycode: i32, scancode: c_int) -> bool;
    fn ref_recordNote(noteNum: u8, vol: i8);
    fn ref_testNoteKeysRelease(scancode: c_int);
    fn ref_writeToMacroSlot(slot: u8);
    fn ref_writeFromMacroSlot(slot: u8);
    fn ref_insertPatternNote();
    fn ref_insertPatternLine();
    fn ref_deletePatternNote();
    fn ref_deletePatternLine();
    fn ref_scaleFadeVolumeTrack();
    fn ref_scaleFadeVolumePattern();
    fn ref_scaleFadeVolumeBlock();
    fn ref_toggleCopyMaskEnable();
    fn ref_cutTrack();
    fn ref_copyTrack();
    fn ref_pasteTrack();
    fn ref_cutPattern();
    fn ref_copyPattern();
    fn ref_pastePattern();
    fn ref_cutBlock();
    fn ref_copyBlock();
    fn ref_pasteBlock();
    fn ref_remapBlock();
    fn ref_remapTrack();
    fn ref_remapPattern();
    fn ref_remapSong();

    fn ref_trackTranspCurInsUp();
    fn ref_trackTranspCurInsDn();
    fn ref_trackTranspCurIns12Up();
    fn ref_trackTranspCurIns12Dn();
    fn ref_trackTranspAllInsUp();
    fn ref_trackTranspAllInsDn();
    fn ref_trackTranspAllIns12Up();
    fn ref_trackTranspAllIns12Dn();
    fn ref_pattTranspCurInsUp();
    fn ref_pattTranspCurInsDn();
    fn ref_pattTranspCurIns12Up();
    fn ref_pattTranspCurIns12Dn();
    fn ref_pattTranspAllInsUp();
    fn ref_pattTranspAllInsDn();
    fn ref_pattTranspAllIns12Up();
    fn ref_pattTranspAllIns12Dn();
    fn ref_songTranspCurInsUp();
    fn ref_songTranspCurInsDn();
    fn ref_songTranspCurIns12Up();
    fn ref_songTranspCurIns12Dn();
    fn ref_songTranspAllInsUp();
    fn ref_songTranspAllInsDn();
    fn ref_songTranspAllIns12Up();
    fn ref_songTranspAllIns12Dn();
    fn ref_blockTranspCurInsUp();
    fn ref_blockTranspCurInsDn();
    fn ref_blockTranspCurIns12Up();
    fn ref_blockTranspCurIns12Dn();
    fn ref_blockTranspAllInsUp();
    fn ref_blockTranspAllInsDn();
    fn ref_blockTranspAllIns12Up();
    fn ref_blockTranspAllIns12Dn();

    fn SDL_Init(flags: u32) -> c_int;
    fn malloc(size: usize) -> *mut c_void;
    fn free(p: *mut c_void);
}

/// The transposes: (Rust, C).
const TRANSPOSES: [(unsafe extern "C" fn(), unsafe extern "C" fn()); 32] = [
    (trackTranspCurInsUp, ref_trackTranspCurInsUp),
    (trackTranspCurInsDn, ref_trackTranspCurInsDn),
    (trackTranspCurIns12Up, ref_trackTranspCurIns12Up),
    (trackTranspCurIns12Dn, ref_trackTranspCurIns12Dn),
    (trackTranspAllInsUp, ref_trackTranspAllInsUp),
    (trackTranspAllInsDn, ref_trackTranspAllInsDn),
    (trackTranspAllIns12Up, ref_trackTranspAllIns12Up),
    (trackTranspAllIns12Dn, ref_trackTranspAllIns12Dn),
    (pattTranspCurInsUp, ref_pattTranspCurInsUp),
    (pattTranspCurInsDn, ref_pattTranspCurInsDn),
    (pattTranspCurIns12Up, ref_pattTranspCurIns12Up),
    (pattTranspCurIns12Dn, ref_pattTranspCurIns12Dn),
    (pattTranspAllInsUp, ref_pattTranspAllInsUp),
    (pattTranspAllInsDn, ref_pattTranspAllInsDn),
    (pattTranspAllIns12Up, ref_pattTranspAllIns12Up),
    (pattTranspAllIns12Dn, ref_pattTranspAllIns12Dn),
    (songTranspCurInsUp, ref_songTranspCurInsUp),
    (songTranspCurInsDn, ref_songTranspCurInsDn),
    (songTranspCurIns12Up, ref_songTranspCurIns12Up),
    (songTranspCurIns12Dn, ref_songTranspCurIns12Dn),
    (songTranspAllInsUp, ref_songTranspAllInsUp),
    (songTranspAllInsDn, ref_songTranspAllInsDn),
    (songTranspAllIns12Up, ref_songTranspAllIns12Up),
    (songTranspAllIns12Dn, ref_songTranspAllIns12Dn),
    (blockTranspCurInsUp, ref_blockTranspCurInsUp),
    (blockTranspCurInsDn, ref_blockTranspCurInsDn),
    (blockTranspCurIns12Up, ref_blockTranspCurIns12Up),
    (blockTranspCurIns12Dn, ref_blockTranspCurIns12Dn),
    (blockTranspAllInsUp, ref_blockTranspAllInsUp),
    (blockTranspAllInsDn, ref_blockTranspAllInsDn),
    (blockTranspAllIns12Up, ref_blockTranspAllIns12Up),
    (blockTranspAllIns12Dn, ref_blockTranspAllIns12Dn),
];

/// The other no-argument functions: (name, Rust, C).
const PLAIN: [(&str, unsafe extern "C" fn(), unsafe extern "C" fn()); 17] = [
    ("insertPatternNote", insertPatternNote, ref_insertPatternNote),
    ("insertPatternLine", insertPatternLine, ref_insertPatternLine),
    ("deletePatternNote", deletePatternNote, ref_deletePatternNote),
    ("deletePatternLine", deletePatternLine, ref_deletePatternLine),
    ("toggleCopyMaskEnable", toggleCopyMaskEnable, ref_toggleCopyMaskEnable),
    ("cutTrack", cutTrack, ref_cutTrack),
    ("copyTrack", copyTrack, ref_copyTrack),
    ("pasteTrack", pasteTrack, ref_pasteTrack),
    ("cutPattern", cutPattern, ref_cutPattern),
    ("copyPattern", copyPattern, ref_copyPattern),
    ("pastePattern", pastePattern, ref_pastePattern),
    ("cutBlock", cutBlock, ref_cutBlock),
    ("copyBlock", copyBlock, ref_copyBlock),
    ("pasteBlock", pasteBlock, ref_pasteBlock),
    ("remapBlock", remapBlock, ref_remapBlock),
    ("remapTrack", remapTrack, ref_remapTrack),
    ("remapPattern", remapPattern, ref_remapPattern),
];

const SCALE_FADES: [(&str, unsafe extern "C" fn(), unsafe extern "C" fn()); 3] = [
    ("scaleFadeVolumeTrack", scaleFadeVolumeTrack, ref_scaleFadeVolumeTrack),
    ("scaleFadeVolumePattern", scaleFadeVolumePattern, ref_scaleFadeVolumePattern),
    ("scaleFadeVolumeBlock", scaleFadeVolumeBlock, ref_scaleFadeVolumeBlock),
];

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
    fn chance(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
}

fn bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

unsafe fn copy_into<T>(dst: &mut T, src: &[u8]) {
    std::ptr::copy_nonoverlapping(src.as_ptr(), dst as *mut T as *mut u8, std::mem::size_of::<T>());
}

/* ------------------------------ dialogs -------------------------------- */

static mut QUEUE: VecDeque<[u8; SDL_EVENT_SIZE]> = VecDeque::new();

fn key_event(sym: i32) -> [u8; SDL_EVENT_SIZE] {
    let mut e = [0u8; SDL_EVENT_SIZE];
    e[..4].copy_from_slice(&SDL_KEYDOWN.to_ne_bytes());
    e[SDL_EVENT_KEY_SYM_OFFSET..SDL_EVENT_KEY_SYM_OFFSET + 4].copy_from_slice(&sym.to_ne_bytes());
    e
}

fn text_event(c: u8) -> [u8; SDL_EVENT_SIZE] {
    let mut e = [0u8; SDL_EVENT_SIZE];
    e[..4].copy_from_slice(&SDL_TEXTINPUT.to_ne_bytes());
    e[SDL_EVENT_TEXT_OFFSET] = c;
    e
}

/// Scripted events; Esc when empty.
unsafe fn poll(ev: *mut u8) -> c_int {
    let e = QUEUE.pop_front().unwrap_or_else(|| key_event(SDLK_ESCAPE));
    std::ptr::copy_nonoverlapping(e.as_ptr(), ev, SDL_EVENT_SIZE);
    1
}

/// The answer to a dialog: Enter/Esc, or text typed over the input box's.
#[derive(Clone, Debug)]
enum Answer {
    Yes,
    No,
    Type(String),
}

unsafe fn script(a: &Answer) {
    QUEUE.clear();
    match a {
        Answer::Yes => QUEUE.push_back(key_event(SDLK_RETURN)),
        Answer::No => QUEUE.push_back(key_event(SDLK_ESCAPE)),
        Answer::Type(t) => {
            for _ in 0..34 {
                QUEUE.push_back(key_event(SDLK_BACKSPACE));
            }
            for b in t.bytes() {
                QUEUE.push_back(text_event(b));
            }
            QUEUE.push_back(key_event(SDLK_RETURN));
        }
    }
}

/* ------------------------------- the song ------------------------------ */

unsafe fn random_note(r: &mut Rng) -> Note {
    let mut n = Note { note: 0, instr: 0, vol: 0, efx: 0, efxData: 0 };
    if r.chance(2) {
        n.note = if r.chance(10) { 97 } else { 1 + r.below(96) as u8 };
    }
    if r.chance(2) {
        n.instr = r.below(10) as u8;
    }
    if r.chance(3) {
        n.vol = if r.chance(5) { r.below(256) as u8 } else { 0x10 + r.below(0x41) as u8 };
    }
    if r.chance(3) {
        n.efx = if r.chance(3) { 0x0C } else { r.below(36) as u8 };
        n.efxData = r.below(256) as u8;
    }
    n
}

unsafe fn install_song(r: &mut Rng) {
    freeAllPatterns();
    patternNumRows = [64; MAX_PATTERNS];
    song.numChannels = 2 * (1 + r.below(16) as i32);
    let numPatterns = 1 + r.below(8) as usize;
    for p in 0..numPatterns {
        patternNumRows[p] = match r.below(4) {
            0 => 1 + r.below(256) as i16,
            1 => 1 + r.below(8) as i16,
            _ => 64,
        };
        if r.chance(4) {
            continue; // (unallocated)
        }
        pattern[p] = malloc(PATT_BYTES) as *mut Note;
        std::ptr::write_bytes(pattern[p] as *mut u8, 0, PATT_BYTES);
        let density = r.below(4);
        for row in 0..MAX_PATT_LEN {
            for ch in 0..MAX_CHANNELS {
                if (r.below(4) < density && row < patternNumRows[p] as usize && (ch as i32) < song.numChannels) || r.chance(500) {
                    *pattern[p].add(row * MAX_CHANNELS + ch) = random_note(r);
                }
            }
        }
    }
    song.songLength = 1 + r.below(10) as u16;
    for (i, o) in song.orders.iter_mut().enumerate() {
        *o = if i < song.songLength as usize { r.below(numPatterns as u64 + 2) as u8 } else { 0 };
    }
    song.songLoopStart = r.below(song.songLength as u64) as u16;
    song.songPos = r.below(song.songLength as u64) as i16;

    // instruments (volumes only: no sample data, so notes aren't played)
    freeAllInstr();
    for i in 1..=8 {
        if !r.chance(3) {
            assert!(allocateInstr(i));
            (*instr[i as usize]).smp[0].volume = r.below(65) as u8;
        }
    }
}

/// Random editing state.
unsafe fn random_state(r: &mut Rng) {
    let numPatterns = 10u64;
    editor.editPattern = r.below(numPatterns) as u16;
    let rows = patternNumRows[editor.editPattern as usize] as u64;
    editor.row = r.below(rows) as i16;
    song.row = editor.row;
    editor.songPos = song.songPos;
    editor.speed = [1, 3, 6, 6, 8, 16, 31][r.below(7) as usize];
    editor.tick = r.below(editor.speed as u64 + 1) as u16;
    editor.curInstr = r.below(10) as u8;
    editor.srcInstr = r.below(10) as u8;
    editor.curOctave = r.below(7) as u8;
    editor.editRowSkip = r.below(17) as u8;
    editor.copyMaskEnable = r.chance(2);
    for i in 0..5 {
        editor.copyMask[i] = r.below(2) as u8;
        editor.pasteMask[i] = editor.copyMask[i]; // (the C pastes with the copy mask)
        editor.transpMask[i] = r.below(2) as u8;
    }
    for i in 0..MAX_CHANNELS {
        editor.keyOnTab[i] = if r.chance(6) { 1 + r.below(96) as u8 } else { 0 };
        editor.keyOffTime[i] = r.below(100) as i32;
        editor.channelMuted[i] = r.chance(8);
    }
    editor.keyOffNr = 100 + r.below(100) as i32;

    cursor.ch = r.below(song.numChannels as u64) as u8;
    cursor.object = r.below(8) as i8;

    let mut x = [r.below(song.numChannels as u64 + 2) as i16, r.below(song.numChannels as u64 + 2) as i16];
    x.sort();
    let mut y = [r.below(rows + 3) as i16, r.below(rows + 3) as i16];
    y.sort();
    if r.chance(10) {
        y.reverse();
    }
    pattMark = if r.chance(5) { PattMark::default() } else { PattMark { markX1: x[0], markX2: x[1], markY1: y[0], markY2: y[1] } };

    playMode = [PLAYMODE_IDLE, PLAYMODE_EDIT, PLAYMODE_SONG, PLAYMODE_PATT, PLAYMODE_RECSONG, PLAYMODE_RECPATT][r.below(6) as usize];
    songPlaying = r.chance(2);
    ui.patternEditorShown = !r.chance(4);

    config.multiEdit = r.below(2) as u8;
    config.multiRec = r.below(2) as u8;
    config.multiKeyJazz = r.below(2) as u8;
    for i in 0..32 {
        config.multiRecChn[i] = r.below(2) as u8;
    }
    config.recRelease = r.below(2) as u8;
    config.recQuant = r.below(2) as u8;
    config.recQuantRes = [1, 2, 4, 8, 16][r.below(5) as usize];
    config.recTrueInsert = r.below(2) as u8;
    config.ptnCutToBuffer = r.below(2) as u8;
    for i in 0..10 {
        config.volMacro[i] = r.below(256) as u16;
        config.comMacro[i] = r.below(0x2800) as u16;
    }

    keyb.leftShiftPressed = r.chance(4);
    keyb.leftCtrlPressed = r.chance(5);
    keyb.leftAltPressed = r.chance(5);
    keyb.keyModifierDown = keyb.leftShiftPressed || keyb.leftCtrlPressed || keyb.leftAltPressed || r.chance(10);
    keyb.ignoreNoteEnterKey = r.chance(4);
}

/* ------------------------------ snapshots ------------------------------ */

#[derive(PartialEq)]
struct Snap {
    dump: String,
    patterns: Vec<Option<Vec<u8>>>,
    rows: Vec<u8>,
    song: Vec<u8>,
    editor: Vec<u8>,
    config: Vec<u8>,
    ui: Vec<u8>,
    cursor: Vec<u8>,
    keyb: Vec<u8>,
    mark: PattMark,
    channels: Vec<u8>,
    play: (i8, bool),
    fb: Vec<u32>,
}

unsafe fn snap(rust: bool, fb: &[u32]) -> Snap {
    let dump = if rust { test_dump() } else { CStr::from_ptr(ref_editDump()).to_string_lossy().into_owned() };
    Snap {
        dump,
        patterns: pattern
            .iter()
            .map(|&p| (!p.is_null()).then(|| std::slice::from_raw_parts(p as *const u8, PATT_BYTES).to_vec()))
            .collect(),
        rows: bytes(&patternNumRows).to_vec(),
        song: bytes(&song).to_vec(),
        editor: bytes(&editor).to_vec(),
        config: bytes(&config).to_vec(),
        ui: bytes(&ui).to_vec(),
        cursor: bytes(&cursor).to_vec(),
        keyb: bytes(&keyb).to_vec(),
        mark: pattMark,
        channels: bytes(&channel).to_vec(),
        play: (playMode, songPlaying),
        fb: fb.to_vec(),
    }
}

fn describe(c: &Snap, r: &Snap) -> String {
    let mut d = Vec::new();
    if c.dump != r.dump {
        d.push(format!("statics: C {} / Rust {}", c.dump, r.dump));
    }
    if let Some(p) = (0..MAX_PATTERNS).find(|&p| c.patterns[p] != r.patterns[p]) {
        let what = match (&c.patterns[p], &r.patterns[p]) {
            (Some(a), Some(b)) => {
                let i = (0..a.len()).find(|&i| a[i] != b[i]).unwrap() / 5;
                format!("row {} channel {}", i / MAX_CHANNELS, i % MAX_CHANNELS)
            }
            (a, b) => format!("allocated: C {} / Rust {}", a.is_some(), b.is_some()),
        };
        d.push(format!("pattern {p} ({what})"));
    }
    macro_rules! chk {
        ($($f:ident),*) => {
            $(
                if c.$f != r.$f {
                    d.push(stringify!($f).to_string());
                }
            )*
        };
    }
    chk!(rows, song, editor, config, ui, cursor, keyb, channels, play);
    if c.mark != r.mark {
        d.push(format!("mark: C {:?} / Rust {:?}", c.mark, r.mark));
    }
    if c.fb != r.fb {
        let i = (0..FB_LEN).find(|&i| c.fb[i] != r.fb[i]).unwrap();
        d.push(format!("framebuffer at ({}, {})", i % SCREEN_W, i / SCREEN_W));
    }
    d.join(", ")
}

/* ------------------------------- state --------------------------------- */

struct State {
    patterns: Vec<Option<Vec<u8>>>,
    rows: Vec<u8>,
    song: Vec<u8>,
    editor: Vec<u8>,
    config: Vec<u8>,
    ui: Vec<u8>,
    cursor: Vec<u8>,
    keyb: Vec<u8>,
    mark: PattMark,
    channels: Vec<u8>,
    play: (i8, bool),
    fb: Vec<u32>,
}

unsafe fn save_state(fb: &[u32]) -> State {
    let s = snap(true, fb);
    State {
        patterns: s.patterns,
        rows: s.rows,
        song: s.song,
        editor: s.editor,
        config: s.config,
        ui: s.ui,
        cursor: s.cursor,
        keyb: s.keyb,
        mark: s.mark,
        channels: s.channels,
        play: s.play,
        fb: s.fb,
    }
}

unsafe fn restore_state(st: &State, fb: &mut [u32]) {
    for (i, saved) in st.patterns.iter().enumerate() {
        if !pattern[i].is_null() {
            free(pattern[i] as *mut c_void);
            pattern[i] = std::ptr::null_mut();
        }
        if let Some(b) = saved {
            pattern[i] = malloc(PATT_BYTES) as *mut Note;
            std::ptr::copy_nonoverlapping(b.as_ptr(), pattern[i] as *mut u8, PATT_BYTES);
        }
    }
    copy_into(&mut patternNumRows, &st.rows);
    copy_into(&mut song, &st.song);
    copy_into(&mut editor, &st.editor);
    copy_into(&mut config, &st.config);
    copy_into(&mut ui, &st.ui);
    copy_into(&mut cursor, &st.cursor);
    copy_into::<Keyb>(&mut keyb, &st.keyb);
    pattMark = st.mark;
    copy_into(&mut channel, &st.channels);
    (playMode, songPlaying) = st.play;
    fb.copy_from_slice(&st.fb);
}

/* ------------------------------ the steps ------------------------------ */

#[derive(Clone, Debug)]
enum Op {
    Key(i32, c_int),
    Release(c_int),
    Record(u8, i8),
    MacroTo(u8),
    MacroFrom(u8),
    Plain(usize, Answer),
    Transpose(usize, Answer),
    ScaleFade(usize, Answer),
    RemapSong,
    Mask(u8, u8),
}

unsafe fn run_op(op: &Op, rust: bool) {
    match op {
        Op::Key(k, s) => {
            if rust {
                handleEditKeys(*k, *s);
            } else {
                ref_handleEditKeys(*k, *s);
            }
        }
        Op::Release(s) => {
            if rust {
                testNoteKeysRelease(*s)
            } else {
                ref_testNoteKeysRelease(*s)
            }
        }
        Op::Record(n, v) => {
            if rust {
                recordNote(*n, *v)
            } else {
                ref_recordNote(*n, *v)
            }
        }
        Op::MacroTo(s) => {
            if rust {
                writeToMacroSlot(*s)
            } else {
                ref_writeToMacroSlot(*s)
            }
        }
        Op::MacroFrom(s) => {
            if rust {
                writeFromMacroSlot(*s)
            } else {
                ref_writeFromMacroSlot(*s)
            }
        }
        Op::Plain(i, a) => {
            script(a);
            if rust { PLAIN[*i].1() } else { PLAIN[*i].2() }
        }
        Op::Transpose(i, a) => {
            script(a);
            if rust { TRANSPOSES[*i].0() } else { TRANSPOSES[*i].1() }
        }
        Op::ScaleFade(i, a) => {
            script(a);
            if rust { SCALE_FADES[*i].1() } else { SCALE_FADES[*i].2() }
        }
        Op::RemapSong => {
            if rust {
                remapSong()
            } else {
                ref_remapSong()
            }
        }
        Op::Mask(kind, i) => {
            // (the copy and paste masks together, see above)
            let f = |rust: bool| unsafe {
                match (kind, rust) {
                    (0, _) => {
                        editor.copyMask[*i as usize] ^= 1;
                        editor.pasteMask[*i as usize] ^= 1;
                    }
                    (_, true) => {
                        [toggleTranspMask0, toggleTranspMask1, toggleTranspMask2, toggleTranspMask3, toggleTranspMask4][*i as usize]()
                    }
                    (_, false) => editor.transpMask[*i as usize] ^= 1,
                }
            };
            f(rust);
        }
    }
    QUEUE.clear();
}

/// A note key, note off key or other scancode.
fn random_scancode(r: &mut Rng) -> c_int {
    match r.below(10) {
        0 => 57,  // caps lock (note off)
        1 => 100, // non-US backslash (note off)
        2 => 40,  // return
        3 => [45, 46][r.below(2) as usize],
        4 => 30 + r.below(10) as c_int, // 1..0
        _ => 5 + r.below(52) as c_int,  // B..slash
    }
}

fn random_keycode(r: &mut Rng) -> i32 {
    match r.below(6) {
        0 => key2VolTab[r.below(16) as usize],
        1 => key2EfxTab[r.below(36) as usize],
        2 => key2HexTab[r.below(16) as usize],
        3 => SDLK_DELETE,
        _ => 32 + r.below(95) as i32,
    }
}

fn random_factors(r: &mut Rng) -> Answer {
    let f = |r: &mut Rng| match r.below(6) {
        0 => "0".to_string(),
        1 => "1".to_string(),
        2 => format!("{:.2}", r.below(400) as f64 / 100.0),
        3 => format!("-{}", r.below(3)),
        4 => format!("{}e{}", 1 + r.below(9), r.below(4)),
        _ => format!("{}.{}", r.below(3), r.below(1000)),
    };
    match r.below(10) {
        0 => Answer::No,
        1 => Answer::Yes, // (the last factors)
        2 => Answer::Type(["", "1", "x", "1,", ",5", "ab,cd"][r.below(6) as usize].into()),
        _ => Answer::Type(format!("{},{}", f(r), f(r))),
    }
}

fn random_op(r: &mut Rng) -> Op {
    let yes_no = |r: &mut Rng| if r.chance(3) { Answer::No } else { Answer::Yes };
    match r.below(30) {
        0..=7 => Op::Key(random_keycode(r), random_scancode(r)),
        8 | 9 => Op::Release(random_scancode(r)),
        10 | 11 => Op::Record(if r.chance(8) { 97 } else { 1 + r.below(96) as u8 }, [-1, 0, 0, 20, 64][r.below(5) as usize]),
        12 => Op::MacroTo(r.below(10) as u8),
        13 => Op::MacroFrom(r.below(10) as u8),
        14..=19 => Op::Plain(r.below(PLAIN.len() as u64) as usize, yes_no(r)),
        20..=23 => Op::Transpose(r.below(32) as usize, yes_no(r)),
        24 | 25 => Op::ScaleFade(r.below(3) as usize, random_factors(r)),
        26 => Op::RemapSong,
        _ => Op::Mask(r.below(2) as u8, r.below(5) as u8),
    }
}

unsafe fn setup(fb: &mut [u32]) {
    assert_eq!(SDL_Init(0x4000), 0);
    assert!(loadBMPs());
    assert!(setupSprites());
    updatePattFontPtrs();
    video.frameBuffer = fb.as_mut_ptr();
    for i in 0..PAL_NUM {
        video.palette[i] = ((i as u32) << 24) | (0x10101 * i as u32);
    }
    if instr[0].is_null() {
        assert!(setupReplayer());
    }
    resetChannels();
    initializeScrollBars();
    TEST_POLL_EVENT = Some(poll);
}

#[test]
fn edit_matches_c() {
    let _g = crate::test_support::lock_globals();
    let sessions: usize = std::env::var("FT2_TEST_EDIT_SESSIONS").ok().and_then(|v| v.parse().ok()).unwrap_or(1500);
    let verbose = std::env::var_os("FT2_TEST_VERBOSE").is_some();
    let mut r = Rng(0xED17_5EED);

    unsafe {
        let mut fb = vec![0u32; FB_LEN];
        let saved_fb = video.frameBuffer;
        let saved_ui = std::ptr::read(&ui);
        let saved_editor = std::ptr::read(&editor);
        let saved_config = std::ptr::read(&config);
        setup(&mut fb);
        crate::test_support::zero_ui();

        // (the Rust-only tests below change the Rust statics; the C's are only used here)
        test_reset();
        assert_eq!(test_dump(), CStr::from_ptr(ref_editDump()).to_string_lossy());

        let mut steps = 0usize;
        let mut changed = 0usize;
        for session in 0..sessions {
            install_song(&mut r);
            random_state(&mut r);

            for step in 0..1 + r.below(12) {
                if r.chance(4) {
                    random_state(&mut r);
                }
                let op = random_op(&mut r);

                // (keep the fixed C bugs out, see above)
                if config.recRelease != 0 && songPlaying {
                    for i in 0..song.songLength as usize {
                        let p = song.orders[i] as usize;
                        if pattern[p].is_null() {
                            pattern[p] = malloc(PATT_BYTES) as *mut Note;
                            std::ptr::write_bytes(pattern[p] as *mut u8, 0, PATT_BYTES);
                        }
                    }
                }
                if matches!(op, Op::ScaleFade(..)) {
                    ui.updatePatternEditor = true;
                    song.isModified = true;
                    editor.updateWindowTitle = true;
                }

                if verbose {
                    eprintln!("session {session} step {step}: {op:?}");
                }

                let pre = save_state(&fb);
                let pre_patterns = pre.patterns.clone();
                run_op(&op, false);
                let c = snap(false, &fb);
                restore_state(&pre, &mut fb);
                run_op(&op, true);
                let rs = snap(true, &fb);

                if c != rs {
                    panic!("session {session} step {step} ({op:?}): {}", describe(&c, &rs));
                }
                steps += 1;
                if rs.patterns != pre_patterns {
                    changed += 1;
                }
            }
        }
        eprintln!("edit: {sessions} sessions, {steps} steps identical ({changed} changed the patterns)");

        freeAllPatterns();
        freeAllInstr();
        QUEUE.clear();
        TEST_POLL_EVENT = None;
        std::ptr::write(&mut ui, saved_ui);
        std::ptr::write(&mut editor, saved_editor);
        std::ptr::write(&mut config, saved_config);
        playMode = PLAYMODE_IDLE;
        songPlaying = false;
        video.frameBuffer = saved_fb;
    }
}

/// Runs `f` with a fresh song: two 64-row patterns, 0 allocated.
unsafe fn with_song(f: impl FnOnce()) {
    let _g = crate::test_support::lock_globals();
    let mut fb = vec![0u32; FB_LEN];
    let saved_fb = video.frameBuffer;
    let saved_ui = std::ptr::read(&ui);
    let saved_editor = std::ptr::read(&editor);
    let saved_config = std::ptr::read(&config);
    setup(&mut fb);
    crate::test_support::zero_ui();
    freeAllPatterns();
    freeAllInstr();
    patternNumRows = [64; MAX_PATTERNS];
    pattern[0] = malloc(PATT_BYTES) as *mut Note;
    std::ptr::write_bytes(pattern[0] as *mut u8, 0, PATT_BYTES);
    song.numChannels = 8;
    song.songLength = 2;
    song.orders[..2].copy_from_slice(&[0, 1]);
    song.songLoopStart = 0;
    editor.editPattern = 0;
    editor.songPos = 0;
    editor.row = 0;

    f();

    test_reset();
    freeAllPatterns();
    QUEUE.clear();
    TEST_POLL_EVENT = None;
    std::ptr::write(&mut ui, saved_ui);
    std::ptr::write(&mut editor, saved_editor);
    std::ptr::write(&mut config, saved_config);
    playMode = PLAYMODE_IDLE;
    songPlaying = false;
    video.frameBuffer = saved_fb;
}

/// Pasting with masking uses the paste mask (the C used the copy mask, so the
/// paste mask did nothing).
#[test]
fn paste_uses_the_paste_mask() {
    unsafe {
        with_song(|| {
            let src = Note { note: 49, instr: 3, vol: 0x30, efx: 0x0C, efxData: 0x20 };
            *pattern[0] = src;
            pattMark = PattMark { markX1: 0, markX2: 0, markY1: 0, markY2: 1 };
            editor.copyMaskEnable = true;
            editor.copyMask = [1; 5];
            editor.transpMask = [0; 5];
            copyBlock();

            // paste note and effect only, at row 5
            editor.pasteMask = [1, 0, 0, 1, 0];
            editor.row = 5;
            cursor.ch = 0;
            pasteBlock();
            let dst = *pattern[0].add(5 * MAX_CHANNELS);
            assert_eq!((dst.note, dst.instr, dst.vol, dst.efx, dst.efxData), (49, 0, 0, 0x0C, 0));
        });
    }
}

/// Recording a key release at the end of a pattern while the song plays
/// writes the note off into the next pattern, allocating it (the C wrote
/// into the unallocated pattern: a crash).
#[test]
fn key_release_into_next_pattern() {
    unsafe {
        with_song(|| {
            assert!(allocateInstr(1));
            editor.curInstr = 1;
            playMode = PLAYMODE_RECSONG;
            songPlaying = true;
            config.recRelease = 1;
            config.recQuant = 0;
            config.multiRec = 0;
            cursor.ch = 2;
            editor.row = 63;
            editor.speed = 6;
            editor.tick = 6;
            editor.keyOnTab[2] = 49;
            // a note at the last row, so the release goes to the next row
            (*pattern[0].add(63 * MAX_CHANNELS + 2)).note = 49;
            assert!(pattern[1].is_null());

            recordNote(49, 0);

            assert!(!pattern[1].is_null(), "the next pattern was allocated");
            assert_eq!((*pattern[1].add(2)).note, NOTE_OFF);
            freeAllInstr();
        });
    }
}

/// The scale-fade dialog with huge factors (the C's sprintf() overflowed its
/// 33-byte buffer the next time), and scale-fade marking the song as modified.
#[test]
fn scale_fade_text_and_flags() {
    unsafe {
        with_song(|| {
            *pattern[0] = Note { note: 49, instr: 0, vol: 0x30, efx: 0, efxData: 0 };
            cursor.ch = 0;
            ui.updatePatternEditor = false;
            song.isModified = false;

            script(&Answer::Type("1e300,2.0".into())); // (the C wants 2+ characters after the comma)
            scaleFadeVolumeTrack();
            assert_eq!((*pattern[0]).vol, 0x50, "volume 32 at a huge factor: 64");
            assert!(ui.updatePatternEditor && song.isModified);

            // the dialog again, with the huge factor's text (cut to the box)
            script(&Answer::Yes);
            scaleFadeVolumeTrack();
            assert!(test_dump().contains("fk=1"));
        });
    }
}

