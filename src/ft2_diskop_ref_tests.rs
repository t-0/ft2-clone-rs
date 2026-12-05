//! Differential test: Disk Op. (`ft2_diskop.rs`) against the original
//! `ft2_diskop.c` (compiled as the "diskop" reference group, with its own
//! statics). Both run in lockstep on a scratch directory tree: every step
//! runs on the C, the shared state (screen, ui/editor/mouse/keyboard,
//! widget tables, current directory, the directory tree) is recorded and
//! restored, then the same step runs on the Rust. Steps: show/hide/toggle
//! the screen, item and save-as radio buttons, "All files", list
//! scrolling, mouse presses/drags/releases on the list in normal, delete
//! and rename mode, make dir, set path, save (overwrite prompts), and the
//! directory reading the main loop triggers. Dialogs get scripted keys and
//! typed text; every frame they show is recorded. Each step's frames,
//! final screen, state, Disk Op's statics (as text), the current directory
//! and the tree must match. Plus the string helpers on random input.
//!
//! The steps never leave the scratch tree (no "root", no ".." above it).

#![allow(static_mut_refs, non_upper_case_globals, non_snake_case)]

use std::collections::VecDeque;
use std::ffi::{c_char, c_int, CStr, CString};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::ft2_bmp::loadBMPs;
use crate::ft2_config::config;
use crate::ft2_diskop::*;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_hpc::Hpc;
use crate::ft2_keyboard::{keyb, SDLK_BACKSPACE, SDLK_END, SDLK_ESCAPE, SDLK_RETURN};
use crate::ft2_mouse::*;
use crate::ft2_replayer::song;
use crate::ft2_structs::{editor, ui, Unichar};
use crate::ft2_video::{setupSprites, video, FLIP_HOOK, PAL_NUM};
use crate::widgets::checkboxes::checkBoxes;
use crate::widgets::pushbuttons::pushButtons;
use crate::widgets::radiobuttons::radioButtons;
use crate::widgets::scrollbars::{initializeScrollBars, scrollBars, SB_DISKOP_LIST};
use crate::widgets::sysreqs::{SDL_EVENT_KEY_SYM_OFFSET, SDL_EVENT_TEXT_OFFSET, SDL_KEYDOWN, SDL_TEXTINPUT, TEST_POLL_EVENT, TEST_THREADSAFE_LOG};
use crate::widgets::textboxes::{textBoxes, TB_DISKOP_FILENAME};

const FB_LEN: usize = SCREEN_W * SCREEN_H;

extern "C" {
    fn ref_diskOpDump() -> *const c_char;
    fn ref_setupDiskOp() -> bool;
    fn ref_getExtOffset(s: *mut c_char, len: i32) -> i32;
    fn ref_changeFilenameExt(name: *mut c_char, ext: *mut c_char, max: i32);
    fn ref_trimEntryName(name: *mut c_char, isDir: bool);
    fn ref_createFileOverwriteText(name: *mut c_char, buf: *mut c_char);
    fn ref_sanitizeFilename(s: *const c_char);
    fn ref_getFileSize(p: *mut Unichar) -> i32;
    fn ref_fileExistsAnsi(s: *mut c_char) -> bool;
    fn ref_diskOpSetFilename(t: u8, p: *mut Unichar);
    fn ref_diskOpChangeFilenameExt(ext: *mut c_char);
    fn ref_getDiskOpFilename() -> *mut c_char;

    fn ref_showDiskOpScreen();
    fn ref_hideDiskOpScreen();
    fn ref_exitDiskOpScreen();
    fn ref_toggleDiskOpScreen();
    fn ref_sbDiskOpSetPos(pos: u32);
    fn ref_pbDiskOpListUp();
    fn ref_pbDiskOpListDown();
    fn ref_pbDiskOpParent();
    fn ref_cbDiskOpAllFiles();
    fn ref_pbDiskOpSave();
    fn ref_pbDiskOpDelete();
    fn ref_pbDiskOpRename();
    fn ref_pbDiskOpMakeDir();
    fn ref_pbDiskOpRefresh();
    fn ref_pbDiskOpSetPath();
    fn ref_rbDiskOpModule();
    fn ref_rbDiskOpInstr();
    fn ref_rbDiskOpSample();
    fn ref_rbDiskOpPattern();
    fn ref_rbDiskOpTrack();
    fn ref_rbDiskOpModSaveXm();
    fn ref_rbDiskOpModSaveMod();
    fn ref_rbDiskOpModSaveWav();
    fn ref_rbDiskOpSmpSaveWav();
    fn ref_rbDiskOpSmpSaveRaw();
    fn ref_rbDiskOpSmpSaveIff();
    fn ref_testDiskOpMouseDown(held: bool) -> bool;
    fn ref_testDiskOpMouseRelease();
    fn ref_diskOp_StartDirReadThread();
    fn ref_diskOp_DrawDirectory();

    fn SDL_Init(flags: u32) -> c_int;
    fn SDL_SetModState(modstate: u32);
    fn updatePattFontPtrs();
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
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len() as u64) as usize]
    }
}

fn bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

/* ------------------------------- events -------------------------------- */

const SDL_EVENT_SIZE: usize = 56;
static mut QUEUE: VecDeque<[u8; SDL_EVENT_SIZE]> = VecDeque::new();
static mut FRAMES: Vec<u64> = Vec::new();
static mut FRAME_BUFS: Vec<Vec<u32>> = Vec::new();

unsafe fn key(sym: i32) -> [u8; SDL_EVENT_SIZE] {
    let mut e = [0u8; SDL_EVENT_SIZE];
    e[..4].copy_from_slice(&SDL_KEYDOWN.to_ne_bytes());
    e[SDL_EVENT_KEY_SYM_OFFSET..SDL_EVENT_KEY_SYM_OFFSET + 4].copy_from_slice(&sym.to_ne_bytes());
    e
}

unsafe fn text(t: &str) -> [u8; SDL_EVENT_SIZE] {
    let mut e = [0u8; SDL_EVENT_SIZE];
    e[..4].copy_from_slice(&SDL_TEXTINPUT.to_ne_bytes());
    e[SDL_EVENT_TEXT_OFFSET..SDL_EVENT_TEXT_OFFSET + t.len()].copy_from_slice(t.as_bytes());
    e
}

static mut FRAME_EVENT_DONE: bool = false;

/// The dialogs' SDL_PollEvent(): one scripted event per frame, then Esc forever
unsafe fn poll(ev: *mut u8) -> c_int {
    if FRAME_EVENT_DONE {
        FRAME_EVENT_DONE = false;
        return 0; // (end of this frame's events)
    }
    FRAME_EVENT_DONE = true;
    let e = QUEUE.pop_front().unwrap_or_else(|| key(SDLK_ESCAPE));
    std::ptr::copy_nonoverlapping(e.as_ptr(), ev, SDL_EVENT_SIZE);
    1
}

/// Every frame a dialog shows (as a hash).
unsafe fn frame_hook() {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::slice::from_raw_parts(video.frameBuffer, FB_LEN).hash(&mut h);
    FRAMES.push(h.finish());
    if FRAME_BUFS.len() < 8 {
        FRAME_BUFS.push(std::slice::from_raw_parts(video.frameBuffer, FB_LEN).to_vec());
    }
    if FRAMES.len() > 500 {
        QUEUE.clear(); // (Esc from now on)
    }
}

/* ----------------------------- the tree -------------------------------- */

#[derive(PartialEq, Debug, Clone)]
struct Node {
    path: PathBuf,
    dir: bool,
    len: u64,
    data: Option<Vec<u8>>,
}

fn snapshot_tree(root: &Path) -> Vec<Node> {
    let mut v = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let m = std::fs::symlink_metadata(&p).unwrap();
            let rel = p.strip_prefix(root).unwrap().to_path_buf();
            if m.is_dir() {
                stack.push(p);
                v.push(Node { path: rel, dir: true, len: 0, data: None });
            } else {
                let data = (m.len() <= 1 << 16).then(|| std::fs::read(&p).unwrap());
                v.push(Node { path: rel, dir: false, len: m.len(), data });
            }
        }
    }
    v.sort_by(|a, b| a.path.cmp(&b.path));
    v
}

fn restore_tree(root: &Path, nodes: &[Node]) {
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root).unwrap();
    for n in nodes {
        let p = root.join(&n.path);
        if n.dir {
            std::fs::create_dir_all(&p).unwrap();
        } else {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            match &n.data {
                Some(d) => std::fs::write(&p, d).unwrap(),
                None => std::fs::File::create(&p).unwrap().set_len(n.len).unwrap(), // (sparse)
            }
        }
    }
}

fn make_tree(root: &Path) -> Vec<Node> {
    let mut v = Vec::new();
    let mut file = |p: &str, len: u64| v.push(Node { path: p.into(), dir: false, len, data: (len <= 1 << 16).then(|| vec![0; len as usize]) });
    for (p, len) in [
        ("a.xm", 0),
        ("B.MOD", 0),
        ("song.s3m", 3000),
        ("x.it", 0),
        ("a very long module file name number one.xm", 0),
        ("noext", 0),
        (".hidden.xm", 0),
        ("Readme.txt", 50_000),
        ("sample.wav", 0),
        ("s2.AIFF", 0),
        ("p1.xp", 0),
        ("t1.xt", 0),
        ("big.raw", 12_000_000),
        ("huge.txt", 3_000_000_000),
        ("café.xm", 0),
        ("dots..xm", 0),
        ("trailing.", 0),
        ("sub1/c.xm", 0),
        ("sub1/d.wav", 0),
        ("sub1/deeper/e.xm", 0),
        ("dir with spaces/f.mod", 0),
        ("ÅÄÖ dir/g.xm", 0),
    ] {
        file(p, len);
    }
    for i in 0..40 {
        file(&format!("many/f{i:02}.{}", ["xm", "XM", "mod", "wav", "s3m"][i % 5]), (i as u64) * 997);
    }
    for d in ["Sub2", "sub1/deeper", "dir with spaces", "ÅÄÖ dir", "many", "sub1"] {
        v.push(Node { path: d.into(), dir: true, len: 0, data: None });
    }
    restore_tree(root, &v);
    snapshot_tree(root)
}

/* ---------------------------- shared state ----------------------------- */

struct Shared {
    fb: Vec<u32>,
    ui: Vec<u8>,
    editor: Vec<u8>,
    mouse: Vec<u8>,
    keyb: Vec<u8>,
    widgets: Vec<u8>,
    cwd: PathBuf,
    songModified: bool,
    video: Vec<u8>,
    renderBufs: Vec<Vec<u8>>,
    scopes: Vec<u8>,
}

/// The text boxes' render buffers (pixels kept between redraws).
unsafe fn render_bufs() -> Vec<Vec<u8>> {
    textBoxes
        .iter()
        .map(|t| {
            if t.renderBuf.is_null() {
                Vec::new()
            } else {
                std::slice::from_raw_parts(t.renderBuf, t.renderBufW as usize * t.renderBufH as usize).to_vec()
            }
        })
        .collect()
}

unsafe fn widget_bytes(filename: *mut c_char) -> Vec<u8> {
    let mut t = std::ptr::read(&textBoxes);
    if t[TB_DISKOP_FILENAME as usize].textPtr == filename {
        t[TB_DISKOP_FILENAME as usize].textPtr = 1 as *mut c_char; // (each side's own buffer)
    }
    t[0].textPtr = std::ptr::null_mut(); // (inputBox(): the side's own FReq_NameTemp; its text is in the dump)
    [bytes(&pushButtons), bytes(&radioButtons), bytes(&checkBoxes), bytes(&scrollBars), bytes(&t)].concat()
}

unsafe fn save_shared(fb: &[u32]) -> Shared {
    Shared {
        fb: fb.to_vec(),
        ui: bytes(&ui).to_vec(),
        editor: bytes(&editor).to_vec(),
        mouse: bytes(&mouse).to_vec(),
        keyb: bytes(&keyb).to_vec(),
        widgets: [bytes(&pushButtons), bytes(&radioButtons), bytes(&checkBoxes), bytes(&scrollBars), bytes(&textBoxes)].concat(),
        cwd: std::env::current_dir().unwrap(),
        songModified: song.isModified,
        video: bytes(&video).to_vec(), // (sprites: pointer, text cursor, animated every frame)
        renderBufs: render_bufs(),
        scopes: crate::scopes::ft2_scopes::test_scope_state(), // (drawn while a dialog is open)
    }
}

unsafe fn copy_into<T>(dst: &mut T, src: &[u8]) {
    std::ptr::copy_nonoverlapping(src.as_ptr(), dst as *mut T as *mut u8, std::mem::size_of::<T>());
}

unsafe fn restore_shared(s: &Shared, fb: &mut [u32]) {
    fb.copy_from_slice(&s.fb);
    copy_into(&mut ui, &s.ui);
    copy_into(&mut editor, &s.editor);
    copy_into(&mut mouse, &s.mouse);
    copy_into(&mut keyb, &s.keyb);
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
    std::env::set_current_dir(&s.cwd).unwrap();
    song.isModified = s.songModified;
    copy_into(&mut video, &s.video);
    crate::scopes::ft2_scopes::test_set_scope_state(&s.scopes);
    for (t, b) in textBoxes.iter().zip(&s.renderBufs) {
        if !t.renderBuf.is_null() && b.len() == t.renderBufW as usize * t.renderBufH as usize {
            std::ptr::copy_nonoverlapping(b.as_ptr(), t.renderBuf, b.len());
        }
    }
}

/* -------------------------------- steps -------------------------------- */

#[derive(Clone, Copy, Debug)]
enum Op {
    Show,
    Hide,
    Exit,
    Toggle,
    Item(u8),
    ModSave(u8),
    SmpSave(u8),
    AllFiles,
    SetPos(u32),
    ListUp,
    ListDown,
    Parent,
    Refresh,
    MakeDir,
    SetPath,
    Save,
    /// mouse press (+ drags) + release on a list row, in a mouse mode
    Click { mode: i8, row: i32, x: i32, drags: u8, release: bool },
    ChangeExt,
    /// diskOpSetFilename(item, path)
    SetFilename(u8, usize),
}

const SET_FILENAME_PATHS: [&str; 9] = [
    "/x/y/song.xm", "noslash.mod", "/", "", "a/b/", "dir/å?.wav", "/z/a very long file name that goes on and on.it",
    "/q/name:with*bad|chars.s3m", "/lead",
];

unsafe fn run_op(op: Op, rust: bool) {
    macro_rules! both {
        ($f:ident($($a:expr),*), $rf:ident) => {
            if rust { $f($($a),*) } else { $rf($($a),*) }
        };
    }
    match op {
        Op::Show => both!(showDiskOpScreen(), ref_showDiskOpScreen),
        Op::Hide => both!(hideDiskOpScreen(), ref_hideDiskOpScreen),
        Op::Exit => both!(exitDiskOpScreen(), ref_exitDiskOpScreen),
        Op::Toggle => both!(toggleDiskOpScreen(), ref_toggleDiskOpScreen),
        Op::Item(i) => match i {
            0 => both!(rbDiskOpModule(), ref_rbDiskOpModule),
            1 => both!(rbDiskOpInstr(), ref_rbDiskOpInstr),
            2 => both!(rbDiskOpSample(), ref_rbDiskOpSample),
            3 => both!(rbDiskOpPattern(), ref_rbDiskOpPattern),
            _ => both!(rbDiskOpTrack(), ref_rbDiskOpTrack),
        },
        Op::ModSave(i) => match i {
            0 => both!(rbDiskOpModSaveMod(), ref_rbDiskOpModSaveMod),
            1 => both!(rbDiskOpModSaveXm(), ref_rbDiskOpModSaveXm),
            _ => both!(rbDiskOpModSaveWav(), ref_rbDiskOpModSaveWav),
        },
        Op::SmpSave(i) => match i {
            0 => both!(rbDiskOpSmpSaveRaw(), ref_rbDiskOpSmpSaveRaw),
            1 => both!(rbDiskOpSmpSaveIff(), ref_rbDiskOpSmpSaveIff),
            _ => both!(rbDiskOpSmpSaveWav(), ref_rbDiskOpSmpSaveWav),
        },
        Op::AllFiles => both!(cbDiskOpAllFiles(), ref_cbDiskOpAllFiles),
        Op::SetPos(p) => both!(sbDiskOpSetPos(p), ref_sbDiskOpSetPos),
        Op::ListUp => both!(pbDiskOpListUp(), ref_pbDiskOpListUp),
        Op::ListDown => both!(pbDiskOpListDown(), ref_pbDiskOpListDown),
        Op::Parent => {
            both!(pbDiskOpParent(), ref_pbDiskOpParent);
        }
        Op::Refresh => both!(pbDiskOpRefresh(), ref_pbDiskOpRefresh),
        Op::MakeDir => both!(pbDiskOpMakeDir(), ref_pbDiskOpMakeDir),
        Op::SetPath => both!(pbDiskOpSetPath(), ref_pbDiskOpSetPath),
        Op::Save => both!(pbDiskOpSave(), ref_pbDiskOpSave),
        Op::SetFilename(t, i) => {
            let mut u: Vec<Unichar> = SET_FILENAME_PATHS[i].bytes().map(|b| b as Unichar).chain([0]).collect();
            both!(diskOpSetFilename(t, u.as_mut_ptr()), ref_diskOpSetFilename)
        }
        Op::ChangeExt => both!(diskOpChangeFilenameExt(c".tst".as_ptr() as *mut c_char), ref_diskOpChangeFilenameExt),
        Op::Click { mode, row, x, drags, release } => {
            match mode {
                MOUSE_MODE_DELETE => both!(pbDiskOpDelete(), ref_pbDiskOpDelete),
                MOUSE_MODE_RENAME => both!(pbDiskOpRename(), ref_pbDiskOpRename),
                _ => setMouseMode(MOUSE_MODE_NORMAL as u8),
            }
            mouse.x = x;
            mouse.y = 4 + row * 11 + 5;
            mouse.lastUsedObjectType = OBJECT_NONE;
            if both!(testDiskOpMouseDown(false), ref_testDiskOpMouseDown) {
                for d in 0..drags {
                    mouse.y += [-7, 3, 11, -11, 200, -200][d as usize % 6];
                    both!(testDiskOpMouseDown(true), ref_testDiskOpMouseDown);
                }
                mouse.y = 4 + row * 11 + 5;
                if release {
                    both!(testDiskOpMouseRelease(), ref_testDiskOpMouseRelease);
                }
            }
        }
    }
}

/// What the main loop does between frames: finish loads/saves, re-read the
/// directory when asked, redraw it when read.
unsafe fn settle(rust: bool) {
    let start = Instant::now();
    let wait = |what: &str| {
        assert!(start.elapsed() < Duration::from_secs(20), "{what} never finished");
        std::thread::sleep(Duration::from_millis(1));
    };

    loop {
        // module loads
        while std::ptr::read_volatile(&editor.loadMusicEvent) != 0 {
            crate::loaders::driver::handleLoadMusicEvents();
            wait("module load");
        }

        // other threads (sample/instrument loads, saves): done when the mouse goes idle
        if std::ptr::read_volatile(&editor.busy) {
            // (an instrument save that fails shows a message and leaves the mouse busy)
            while !std::ptr::read_volatile(&ui.setMouseIdle) && !std::ptr::read_volatile(&editor.updateCurSmp)
                && !std::ptr::read_volatile(&editor.updateCurInstr)
                && TEST_THREADSAFE_LOG.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
            {
                wait("thread");
            }
            std::thread::sleep(Duration::from_millis(5));
            if editor.updateCurSmp {
                editor.updateCurSmp = false;
                crate::loaders::driver::removeSampleIsLoadingFlag();
            }
            editor.updateCurInstr = false;
            mouseAnimOff();
            ui.setMouseIdle = false;
            ui.setMouseBusy = false;
            editor.busy = false;
        }

        if !editor.diskOpReadDir {
            break;
        }

        // directory (re-)read
        editor.diskOpReadDir = false;
        if rust {
            diskOp_StartDirReadThread();
        } else {
            ref_diskOp_StartDirReadThread();
        }
        while !std::ptr::read_volatile(&editor.diskOpReadDone) {
            wait("directory read");
        }
        std::thread::sleep(Duration::from_millis(2));
        editor.diskOpReadDone = false;
        mouseAnimOff();
        ui.setMouseIdle = false;
        ui.setMouseBusy = false;
        editor.busy = false;
        if ui.diskOpShown {
            if rust {
                diskOp_DrawDirectory();
            } else {
                ref_diskOp_DrawDirectory();
            }
        }
    }
}

struct Result {
    dump: String,
    frames: Vec<u64>,
    frameBufs: Vec<Vec<u32>>,
    log: Vec<String>,
    fb: Vec<u32>,
    ui: Vec<u8>,
    editor: Vec<u8>,
    mouse: Vec<u8>,
    widgets: Vec<u8>,
    cwd: PathBuf,
    tree: Vec<Node>,
    songModified: bool,
}

unsafe fn result(rust: bool, fb: &[u32], root: &Path) -> Result {
    let dump = if rust { test_dump() } else { CStr::from_ptr(ref_diskOpDump()).to_string_lossy().into_owned() };
    let filename = if rust { test_filename_ptr() } else { ref_getDiskOpFilename() };
    Result {
        dump,
        frames: std::mem::take(&mut FRAMES),
        frameBufs: std::mem::take(&mut FRAME_BUFS),
        log: std::mem::take(&mut *TEST_THREADSAFE_LOG.lock().unwrap_or_else(|e| e.into_inner())),
        fb: fb.to_vec(),
        ui: bytes(&ui).to_vec(),
        editor: bytes(&editor).to_vec(),
        mouse: bytes(&mouse).to_vec(),
        widgets: widget_bytes(filename),
        cwd: std::env::current_dir().unwrap(),
        tree: snapshot_tree(root),
        songModified: song.isModified,
    }
}

fn compare(step: usize, op: Op, c: &Result, r: &Result) {
    let ctx = format!("step {step} ({op:?})");
    if c.dump != r.dump {
        let (cl, rl): (Vec<&str>, Vec<&str>) = (c.dump.lines().collect(), r.dump.lines().collect());
        let i = (0..cl.len().max(rl.len())).find(|&i| cl.get(i) != rl.get(i)).unwrap();
        panic!("{ctx}: Disk Op state differs at line {i}:\n  C:    {:?}\n  Rust: {:?}", cl.get(i), rl.get(i));
    }
    assert_eq!(c.log, r.log, "{ctx}: messages differ");
    assert_eq!(c.cwd, r.cwd, "{ctx}: current directory differs");
    if c.tree != r.tree {
        let i = (0..c.tree.len().max(r.tree.len())).find(|&i| c.tree.get(i) != r.tree.get(i)).unwrap();
        panic!("{ctx}: directory tree differs: C {:?}, Rust {:?}", c.tree.get(i).map(|n| &n.path), r.tree.get(i).map(|n| &n.path));
    }
    if c.frames != r.frames {
        let i = (0..c.frames.len().max(r.frames.len())).find(|&i| c.frames.get(i) != r.frames.get(i)).unwrap();
        let mut at = String::new();
        if let (Some(a), Some(b)) = (c.frameBufs.get(i), r.frameBufs.get(i)) {
            let idx: Vec<usize> = (0..FB_LEN).filter(|&j| a[j] != b[j]).collect();
            if !idx.is_empty() {
                let (x0, x1) = (idx.iter().map(|j| j % SCREEN_W).min().unwrap(), idx.iter().map(|j| j % SCREEN_W).max().unwrap());
                at = format!(" in ({x0}, {})-({x1}, {}), {} pixels", idx[0] / SCREEN_W, idx[idx.len() - 1] / SCREEN_W, idx.len());
                if std::env::var("FT2_TEST_TRACE").is_ok() {
                    let S = std::env::var("FT2_TEST_DUMP_DIR").unwrap_or("/tmp".into());
                    for (n, f) in [("c", a), ("rust", b)] {
                        let mut out = format!("P6 {} {} 255\n", SCREEN_W, SCREEN_H).into_bytes();
                        for &px in f.iter() {
                            out.extend_from_slice(&[(px >> 16) as u8, (px >> 8) as u8, px as u8]);
                        }
                        let _ = std::fs::write(format!("{S}/frame_{n}.ppm"), out);
                    }
                }
            }
        }
        panic!("{ctx}: dialog frame {i} differs{at} ({} frames in C, {} in Rust)", c.frames.len(), r.frames.len());
    }
    if c.fb != r.fb {
        let idx: Vec<usize> = (0..FB_LEN).filter(|&i| c.fb[i] != r.fb[i]).collect();
        let (x0, x1) = (idx.iter().map(|i| i % SCREEN_W).min().unwrap(), idx.iter().map(|i| i % SCREEN_W).max().unwrap());
        panic!("{ctx}: framebuffer differs in ({x0}, {})-({x1}, {}), {} pixels", idx[0] / SCREEN_W, idx[idx.len() - 1] / SCREEN_W, idx.len());
    }
    assert!(c.ui == r.ui, "{ctx}: ui differs");
    assert!(c.editor == r.editor, "{ctx}: editor differs");
    assert!(c.mouse == r.mouse, "{ctx}: mouse differs");
    if c.widgets != r.widgets {
        let o = (0..c.widgets.len()).find(|&o| c.widgets[o] != r.widgets[o]).unwrap();
        let sizes = unsafe {
            [
                ("pushButtons", std::mem::size_of_val(&pushButtons), std::mem::size_of_val(&pushButtons[0])),
                ("radioButtons", std::mem::size_of_val(&radioButtons), std::mem::size_of_val(&radioButtons[0])),
                ("checkBoxes", std::mem::size_of_val(&checkBoxes), std::mem::size_of_val(&checkBoxes[0])),
                ("scrollBars", std::mem::size_of_val(&scrollBars), std::mem::size_of_val(&scrollBars[0])),
                ("textBoxes", std::mem::size_of_val(&textBoxes), std::mem::size_of_val(&textBoxes[0])),
            ]
        };
        let mut base = 0;
        for (name, total, each) in sizes {
            if o < base + total {
                panic!("{ctx}: {name}[{}] byte {} differs: C {} Rust {}", (o - base) / each, (o - base) % each, c.widgets[o], r.widgets[o]);
            }
            base += total;
        }
    }
    assert_eq!(c.songModified, r.songModified, "{ctx}: song.isModified differs");
}

/// A random dialog script: what the user types/presses in okBox()/inputBox().
unsafe fn script(r: &mut Rng, asciiOnly: bool) -> Vec<[u8; SDL_EVENT_SIZE]> {
    let mut v = Vec::new();
    match r.below(6) {
        0 => v.push(key(SDLK_ESCAPE)),
        1 | 2 => v.push(key(SDLK_RETURN)),
        3 => {
            // rename: shorten the name, add a character
            v.push(key(SDLK_END));
            for _ in 0..r.below(4) {
                v.push(key(SDLK_BACKSPACE));
            }
            v.push(text(if asciiOnly { r.pick(&["Z", "q", "_"]) } else { r.pick(&["Z", "q", "å", "_"]) }));
            v.push(key(SDLK_RETURN));
        }
        _ => {
            // a name or a path inside the tree
            // (non-ASCII names for make dir / set path: the C used the CP850 bytes
            // as the name, which the file system rejects; see C_BUGS.md)
            let names: &[&str] = if asciiOnly {
                &["new", "sub1", "Sub2", "many", "nope", "dir with spaces", "sub1/deeper", "x.xm", "a.xm", "Ny"]
            } else {
                &["new", "sub1", "Sub2", "many", "nope", "ÅÄÖ dir", "dir with spaces", "x.xm", "a.xm", "Ny"]
            };
            v.push(text(r.pick(names)));
            if r.below(3) == 0 {
                v.push(text(if asciiOnly { r.pick(&["2", ".mod", " "]) } else { r.pick(&["2", "ö", ".mod", " "]) }));
            }
            v.push(key(SDLK_RETURN));
        }
    }
    // a second dialog (e.g. the overwrite prompt after a name) gets a key too
    v.push(key(if r.below(2) == 0 { SDLK_RETURN } else { SDLK_ESCAPE }));
    v
}

unsafe fn random_op(r: &mut Rng, root: &Path) -> Op {
    let inRoot = std::env::current_dir().unwrap() == root;
    loop {
        let op = match r.below(30) {
            0 => Op::Show,
            1 => Op::Hide,
            2 => Op::Exit,
            3 | 4 => Op::Toggle,
            5 | 6 => Op::Item(r.below(5) as u8),
            7 => Op::ModSave(r.below(3) as u8),
            8 => Op::SmpSave(r.below(3) as u8),
            9 => Op::AllFiles,
            10 => Op::SetPos(r.below(50) as u32),
            11 => Op::ListUp,
            12 => Op::ListDown,
            13 if !inRoot => Op::Parent,
            14 => Op::Refresh,
            15 => Op::MakeDir,
            16 => Op::SetPath,
            17 => Op::Save,
            18 => Op::ChangeExt,
            19 => Op::SetFilename(r.below(5) as u8, r.below(SET_FILENAME_PATHS.len() as u64) as usize),
            _ => {
                let mode = *r.pick(&[MOUSE_MODE_NORMAL, MOUSE_MODE_NORMAL, MOUSE_MODE_DELETE, MOUSE_MODE_RENAME]);
                let row = r.below(16) as i32 - (r.below(8) == 0) as i32;
                Op::Click {
                    mode,
                    row,
                    x: *r.pick(&[200, 250, 330, 168, 340]),
                    drags: r.below(4) as u8,
                    release: r.below(6) != 0,
                }
            }
        };
        if let Op::Click { mode, row, .. } = op {
            // never leave the tree: no ".." click (normal mode) in its root
            if mode == MOUSE_MODE_NORMAL && inRoot && test_row_is_parent(row) == Some(true) {
                continue;
            }
            // (renaming "..": the C tried it, the Rust doesn't; see C_BUGS.md)
            if mode == MOUSE_MODE_RENAME && test_row_is_parent(row) == Some(true) {
                continue;
            }
        }
        return op;
    }
}

#[test]
fn diskop_matches_c() {
    let _g = crate::test_support::lock_globals();
    let steps: usize = std::env::var("FT2_TEST_DISKOP_STEPS").ok().and_then(|v| v.parse().ok()).unwrap_or(3000);
    let trace = std::env::var("FT2_TEST_TRACE").is_ok();
    let mut r = Rng(0xD15C_0123);

    unsafe {
        helpers_match(&mut r);

        // a scratch tree (short path: it's stored in the config's 80-char module path)
        let root = PathBuf::from(format!("/tmp/ft2do{}", std::process::id()));
        let root = {
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            std::fs::canonicalize(&root).unwrap()
        };
        let initial = make_tree(&root);
        let oldCwd = std::env::current_dir().unwrap();
        std::env::set_current_dir(&root).unwrap();

        // the app's state for the screens and dialogs
        assert_eq!(SDL_Init(0x4000), 0);
        assert!(loadBMPs());
        assert!(setupSprites());
        updatePattFontPtrs();
        let mut fb = vec![0u32; FB_LEN];
        let saved = (video.frameBuffer, std::ptr::read(&ui), editor.tmpFilenameU, editor.tmpInstrFilenameU, config.modulesPath);
        let saved_widgets = save_shared(&fb).widgets;
        video.frameBuffer = fb.as_mut_ptr();
        for i in 0..PAL_NUM {
            video.palette[i] = ((i as u32) << 24) | (r.next() as u32 & 0xFFFFFF);
        }
        video.vsync60HzPresent = false;
        video.vblankHpc = Hpc::default();
        crate::test_support::zero_ui();
        crate::ft2_replayer::songPlaying = false;
        crate::ft2_audio::resetSyncQueues();
        crate::scopes::ft2_scopes::stopAllScopes(); // (earlier tests leave scopes running; drawing them changes them)
        let mut tmpName = vec![0 as Unichar; 4097];
        let mut tmpInstrName = vec![0 as Unichar; 4097];
        editor.tmpFilenameU = tmpName.as_mut_ptr();
        editor.tmpInstrFilenameU = tmpInstrName.as_mut_ptr();
        editor.mainLoopOngoing = false;
        editor.curInstr = 1;
        editor.curSmp = 0;
        editor.moduleSaveMode = MOD_SAVE_MODE_XM;
        editor.sampleSaveMode = SMP_SAVE_MODE_WAV;
        initializeScrollBars();
        mouse.lastUsedObjectID = OBJECT_ID_NONE;
        song.isModified = false;
        // start in the tree: the module path comes from the config
        let rootStr = root.to_str().unwrap().as_bytes();
        assert!(rootStr.len() < 80);
        let mut mp = [0 as c_char; 80];
        for (i, &b) in rootStr.iter().enumerate() {
            mp[i] = b as c_char;
        }
        config.modulesPath = mp;
        config.instrPath = [0; 80];
        config.samplesPath = [0; 80];
        config.patternsPath = [0; 80];
        config.tracksPath = [0; 80];
        config.cfg_SortPriority = 0;
        config.cfg_OverwriteWarning = 1;
        FLIP_HOOK = Some(frame_hook);
        TEST_POLL_EVENT = Some(poll);
        SDL_SetModState(0);

        // set up both (each its own statics; the shared state like in the app)
        let base = save_shared(&fb);
        assert!(ref_setupDiskOp());
        let c = result(false, &fb, &root);
        restore_shared(&base, &mut fb);
        assert!(setupDiskOp());
        let rs = result(true, &fb, &root);
        compare(0, Op::Refresh, &c, &rs);

        let sbCallback = scrollBars[SB_DISKOP_LIST as usize].callbackFunc;
        let mut counts = std::collections::BTreeMap::<String, usize>::new();
        let (mut treeChanges, mut cwdChanges, mut dialogs, mut messages) = (0, 0, 0, 0);
        let mut dirs = std::collections::BTreeSet::new();
        for step in 1..=steps {
            let op = random_op(&mut r, &root);
            let dialog = script(&mut r, matches!(op, Op::MakeDir | Op::SetPath));
            config.cfg_OverwriteWarning = (r.below(4) != 0) as u8;
            config.cfg_SortPriority = (r.below(5) == 0) as i16;
            if trace {
                eprintln!("step {step}: {op:?} in {}", std::env::current_dir().unwrap().display());
            }

            let before = save_shared(&fb);
            let tree = snapshot_tree(&root);

            // C (the list scroll bar calls back into the side's own handler)
            scrollBars[SB_DISKOP_LIST as usize].callbackFunc = Some(ref_sbDiskOpSetPos);
            // (the file name text box edits the side's own name buffer)
            if textBoxes[TB_DISKOP_FILENAME as usize].textPtr == test_filename_ptr() {
                textBoxes[TB_DISKOP_FILENAME as usize].textPtr = ref_getDiskOpFilename();
            }
            QUEUE = dialog.iter().copied().collect();
            FRAME_EVENT_DONE = false;
            run_op(op, false);
            settle(false);
            scrollBars[SB_DISKOP_LIST as usize].callbackFunc = sbCallback;
            let c = result(false, &fb, &root);

            restore_shared(&before, &mut fb);
            if c.tree != tree {
                restore_tree(&root, &tree);
                std::env::set_current_dir(&before.cwd).unwrap();
            }

            // Rust
            QUEUE = dialog.iter().copied().collect();
            FRAME_EVENT_DONE = false;
            run_op(op, true);
            settle(true);
            let rs = result(true, &fb, &root);

            compare(step, op, &c, &rs);
            treeChanges += (c.tree != tree) as usize;
            cwdChanges += (c.cwd != before.cwd) as usize;
            dialogs += !c.frames.is_empty() as usize;
            messages += c.log.len();
            dirs.insert(c.cwd.clone());
            let name = format!("{op:?}");
            *counts.entry(name.split(['(', ' ']).next().unwrap().to_string()).or_default() += 1;

            // keep the tree from growing without bound (saves, new dirs)
            if step % 200 == 0 {
                let cwd = std::env::current_dir().unwrap();
                restore_tree(&root, &initial);
                if std::env::set_current_dir(&cwd).is_err() {
                    std::env::set_current_dir(&root).unwrap();
                }
            }
        }
        eprintln!("diskop: {steps} steps identical {counts:?}");
        eprintln!(
            "  {treeChanges} changed the tree, {cwdChanges} the directory ({} directories visited), {dialogs} showed dialogs, {messages} thread messages",
            dirs.len()
        );

        FLIP_HOOK = None;
        TEST_POLL_EVENT = None;
        std::env::set_current_dir(&oldCwd).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        video.frameBuffer = saved.0;
        std::ptr::write(&mut ui, saved.1);
        editor.tmpFilenameU = saved.2;
        editor.tmpInstrFilenameU = saved.3;
        config.modulesPath = saved.4;
        let mut fb2 = vec![0u32; FB_LEN];
        let mut s = save_shared(&fb2);
        s.widgets = saved_widgets;
        s.cwd = oldCwd;
        restore_shared(&s, &mut fb2);
        mouse.lastUsedObjectID = OBJECT_ID_NONE;
        mouse.lastUsedObjectType = OBJECT_NONE;
        mouse.mode = MOUSE_MODE_NORMAL;
    }
}

/// The string helpers on random names.
unsafe fn helpers_match(r: &mut Rng) {
    let parts = ["a", "song", ".", "..", "xm", "MOD", "very long name part ", "å", "/", "x", " ", "?", ":", "\\", "wav", ""];
    let mk = |r: &mut Rng| -> String { (0..r.below(8)).map(|_| *r.pick(&parts)).collect() };
    let bufs = |s: &str| -> (Vec<c_char>, Vec<c_char>) {
        let cp = crate::ft2_unicode::str_to_cp850(s);
        let mut v: Vec<c_char> = cp.iter().map(|&b| b as c_char).collect();
        v.resize(4200, 0);
        (v.clone(), v)
    };

    // (both need their name buffers for diskOpSetFilename; set up separately later,
    // so these only use the pure helpers)
    for round in 0..3000 {
        let s = mk(r);
        let (mut a, mut b) = bufs(&s);
        let len = a.iter().position(|&c| c == 0).unwrap() as i32;
        assert_eq!(ref_getExtOffset(a.as_mut_ptr(), len), getExtOffset(b.as_mut_ptr(), len), "round {round}: getExtOffset({s:?})");

        let isDir = r.below(2) == 0;
        ref_trimEntryName(a.as_mut_ptr(), isDir);
        trimEntryName(b.as_mut_ptr(), isDir);
        assert_eq!(a, b, "round {round}: trimEntryName({s:?}, {isDir})");

        let (mut a, mut b) = bufs(&s);
        let ext = CString::new(*r.pick(&[".xm", ".mod", "", ".longext"])).unwrap();
        let max = *r.pick(&[4096, 10, 5, 3]);
        ui.diskOpShown = false;
        ref_changeFilenameExt(a.as_mut_ptr(), ext.as_ptr() as *mut c_char, max);
        changeFilenameExt(b.as_mut_ptr(), ext.as_ptr() as *mut c_char, max);
        assert_eq!(a, b, "round {round}: changeFilenameExt({s:?}, {ext:?}, {max})");

        let (mut a, mut b) = bufs(&s);
        let (mut ta, mut tb) = (vec![0 as c_char; 256], vec![0 as c_char; 256]);
        ref_createFileOverwriteText(a.as_mut_ptr(), ta.as_mut_ptr());
        createFileOverwriteText(b.as_mut_ptr(), tb.as_mut_ptr());
        assert_eq!(ta, tb, "round {round}: createFileOverwriteText({s:?})");

        let (a, b) = bufs(&s);
        ref_sanitizeFilename(a.as_ptr());
        sanitizeFilename(b.as_ptr());
        assert_eq!(a, b, "round {round}: sanitizeFilename({s:?})");
    }

    // sizes and existence, on real files
    let dir = std::env::temp_dir().join(format!("ft2do_sizes{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    for (i, len) in [0u64, 1, 5000, 3_000_000_000, 4_294_967_296].iter().enumerate() {
        let p = dir.join(format!("f{i}"));
        std::fs::File::create(&p).unwrap().set_len(*len).unwrap();
        for q in [p.clone(), dir.join("missing")] {
            let mut u: Vec<Unichar> = q.to_str().unwrap().bytes().map(|b| b as Unichar).chain([0]).collect();
            assert_eq!(ref_getFileSize(u.as_mut_ptr()), getFileSize(u.as_mut_ptr()), "getFileSize({q:?})");
            let mut c: Vec<c_char> = q.to_str().unwrap().bytes().map(|b| b as c_char).chain([0]).collect();
            assert_eq!(ref_fileExistsAnsi(c.as_mut_ptr()), fileExistsAnsi(c.as_mut_ptr()), "fileExistsAnsi({q:?})");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
