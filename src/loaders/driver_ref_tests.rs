//! Differential test: the loader drivers (`driver.rs`) against the original
//! `ft2_module_loader.c` / `ft2_sample_loader.c`, which the "loaders"
//! reference group compiles (as `ref_loadMusic()` etc., with their own
//! `ref_` loaders and temporary globals).
//!
//! Each file is loaded the ways the app loads it: dropped on the window
//! (module on a thread + `handleLoadMusicEvents()`, or sample on a thread),
//! straight into a sample slot (`loadSample()`, normal and instrument mode),
//! and as the command line argument (`handleModuleLoadFromArg()`, unthreaded).
//! Both sides start from the same random editor/ui/playback state, and the
//! song, patterns, instruments, sample data, editor/ui/mouse state, scroll
//! bars, the framebuffer, the Disk Op module file name and the messages shown
//! must come out identical. Also: the normalization helpers and the
//! temporary pattern/instrument helpers on random data.
//!
//! Files come from FT2_TEST_MODULE_DIR / FT2_TEST_SAMPLE_DIR (at most
//! FT2_TEST_DRIVER_LIMIT of each, default 40), plus generated files that
//! exercise the "possibly STK" file name rules.

#![allow(static_mut_refs, non_upper_case_globals, non_snake_case)]

use std::ffi::{c_char, CStr, CString};
use std::ptr::addr_of_mut;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::driver::*;
use super::ref_tests::sample_view;
use crate::ft2_bmp::loadBMPs;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_mouse::{mouse, OBJECT_ID_NONE, OBJECT_NONE};
use crate::ft2_replayer::*;
use crate::ft2_structs::{editor, ui, Unichar};
use crate::ft2_video::{setupSprites, video, PAL_NUM};
use crate::widgets::checkboxes::checkBoxes;
use crate::widgets::pushbuttons::pushButtons;
use crate::widgets::radiobuttons::radioButtons;
use crate::widgets::scrollbars::{initializeScrollBars, scrollBars};
use crate::widgets::textboxes::textBoxes;
use crate::widgets::sysreqs::TEST_THREADSAFE_LOG;

const FB_LEN: usize = SCREEN_W * SCREEN_H;

extern "C" {
    fn getMaxVisibleChannels() -> u8;
    fn ref_handleLoadMusicEvents();
    fn ref_handleModuleLoadFromArg(argc: i32, argv: *mut *mut c_char) -> bool;
    fn ref_loadDroppedFile(fullPathUTF8: *mut c_char);
    fn ref_loadSample(filenameU: *mut Unichar, smpNr: u8, instrFlag: bool) -> bool;
    fn ref_removeSampleIsLoadingFlag();
    fn ref_normalizeSigned32Bit(d: *mut i32, n: u32);
    fn ref_normalize32BitFloatToSigned16Bit(d: *mut f32, n: u32);
    fn ref_normalize64BitFloatToSigned16Bit(d: *mut f64, n: u32);
    fn ref_tmpPatternEmpty(pattNum: i32) -> bool;
    fn ref_clearUnusedChannels(p: *mut Note, numRows: i16, numChannels: i32);
    fn ref_allocateTmpInstr(insNum: i32) -> bool;
    fn ref_allocateTmpPatt(pattNum: i32, numRows: u16) -> bool;
    static mut ref_patternTmp: [*mut Note; MAX_PATTERNS];
    static mut ref_patternNumRowsTmp: [i16; MAX_PATTERNS];
    static mut ref_instrTmp: [*mut Instr; 1 + 256];
    static ref_supportedModExtensions: [*const c_char; 12];
    static ref_supportedSmpExtensions: [*const c_char; 14];

    fn ref_loadBMPs() -> bool;
    fn updatePattFontPtrs();
    fn setupDiskOp() -> bool;
    fn getCurrSongFilename() -> *mut c_char;
    fn fileIsInstr(filenameU: *mut Unichar) -> bool;
    fn free(p: *mut std::ffi::c_void);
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
}

fn bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

fn take_log() -> Vec<String> {
    std::mem::take(&mut *TEST_THREADSAFE_LOG.lock().unwrap_or_else(|e| e.into_inner()))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Drop,
    Sample { slot: u8, asInstr: bool },
    Arg,
}

/// Everything a load can change.
#[derive(PartialEq)]
struct Snap {
    ret: bool,
    log: Vec<String>,
    song: Vec<u8>,
    rows: Vec<u8>,
    patterns: Vec<Option<Vec<u8>>>,
    instrs: Vec<Option<(Vec<u8>, Vec<Option<Vec<u8>>>)>>,
    editor: Vec<u8>,
    ui: Vec<u8>,
    mouse: Vec<u8>,
    scroll: Vec<u8>,
    widgets: Vec<u8>,
    play: (i8, bool),
    fb: Vec<u32>,
    diskOpName: Option<String>,
}

unsafe fn snap(ret: bool, fb: &[u32]) -> Snap {
    let mut song_copy = std::ptr::read(&song);
    song_copy.orders = song.orders; // (all plain data)
    Snap {
        ret,
        log: take_log(),
        song: bytes(&song_copy).to_vec(),
        rows: bytes(&patternNumRows).to_vec(),
        patterns: pattern
            .iter()
            .map(|&p| {
                (!p.is_null())
                    .then(|| std::slice::from_raw_parts(p as *const u8, MAX_PATT_LEN * TRACK_WIDTH).to_vec())
            })
            .collect(),
        instrs: instr
            .iter()
            .map(|&ins| {
                (!ins.is_null()).then(|| {
                    let mut c = *ins;
                    for s in c.smp.iter_mut() {
                        s.dataPtr = std::ptr::null_mut();
                        s.origDataPtr = std::ptr::null_mut();
                        // (fixSample() backs up the samples after the loop end;
                        // past the sample end that's uninitialized padding)
                        for (i, f) in s.fixedSmp.iter_mut().enumerate() {
                            if s.fixedPos as i64 + i as i64 >= s.length as i64 {
                                *f = 0;
                            }
                        }
                    }
                    (bytes(&c).to_vec(), (*ins).smp.iter().map(|s| sample_view(s).1).collect())
                })
            })
            .collect(),
        editor: bytes(&editor).to_vec(),
        ui: bytes(&ui).to_vec(),
        mouse: bytes(&mouse).to_vec(),
        scroll: bytes(&scrollBars).to_vec(),
        widgets: {
            // (text pointers into instruments: as instrument number + offset)
            let mut t = std::ptr::read(&textBoxes);
            for tb in t.iter_mut() {
                let p = tb.textPtr as usize;
                for (i, &ins) in instr.iter().enumerate() {
                    let base = ins as usize;
                    if !ins.is_null() && p >= base && p < base + std::mem::size_of::<Instr>() {
                        tb.textPtr = ((1usize << 40) | (i << 20) | (p - base)) as *mut c_char;
                    }
                }
            }
            [bytes(&pushButtons), bytes(&radioButtons), bytes(&checkBoxes), bytes(&t)].concat()
        },
        play: (playMode, songPlaying),
        fb: fb.to_vec(),
        diskOpName: {
            let p = getCurrSongFilename();
            (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned())
        },
    }
}

fn describe(c: &Snap, r: &Snap) -> String {
    let mut d = Vec::new();
    macro_rules! chk {
        ($f:ident) => {
            if c.$f != r.$f {
                d.push(stringify!($f).to_string());
            }
        };
    }
    chk!(ret);
    chk!(song);
    chk!(rows);
    chk!(patterns);
    chk!(editor);
    chk!(ui);
    chk!(mouse);
    chk!(scroll);
    if c.widgets != r.widgets {
        let o = (0..c.widgets.len()).find(|&o| c.widgets[o] != r.widgets[o]).unwrap();
        let sizes = [
            ("pushButtons", std::mem::size_of_val(unsafe { &pushButtons }), std::mem::size_of_val(unsafe { &pushButtons[0] })),
            ("radioButtons", std::mem::size_of_val(unsafe { &radioButtons }), std::mem::size_of_val(unsafe { &radioButtons[0] })),
            ("checkBoxes", std::mem::size_of_val(unsafe { &checkBoxes }), std::mem::size_of_val(unsafe { &checkBoxes[0] })),
            ("textBoxes", std::mem::size_of_val(unsafe { &textBoxes }), std::mem::size_of_val(unsafe { &textBoxes[0] })),
        ];
        let mut base = 0;
        for (name, total, each) in sizes {
            if o < base + total {
                d.push(format!("{name}[{}] byte {}: C {} Rust {}", (o - base) / each, (o - base) % each, c.widgets[o], r.widgets[o]));
                break;
            }
            base += total;
        }
    }
    chk!(play);
    chk!(diskOpName);
    if c.log != r.log {
        d.push(format!("log (C {:?}, Rust {:?})", c.log, r.log));
    }
    if c.instrs != r.instrs {
        let i = (0..c.instrs.len()).find(|&i| c.instrs[i] != r.instrs[i]).unwrap();
        let detail = match (&c.instrs[i], &r.instrs[i]) {
            (Some(a), Some(b)) if a.0 != b.0 => {
                let o = (0..a.0.len()).find(|&o| a.0[o] != b.0[o]).unwrap();
                let base = std::mem::offset_of!(Instr, smp);
                let ss = std::mem::size_of::<Sample>();
                let at = if o >= base { format!("smp[{}] byte {}", (o - base) / ss, (o - base) % ss) } else { format!("byte {o}") };
                format!("{at}: C {} Rust {}", a.0[o], b.0[o])
            }
            (Some(a), Some(b)) => {
                let j = (0..16).find(|&j| a.1[j] != b.1[j]).unwrap();
                match (&a.1[j], &b.1[j]) {
                    (Some(x), Some(y)) if x.len() == y.len() => {
                        let o = (0..x.len()).find(|&o| x[o] != y[o]).unwrap();
                        format!("smp {j} data byte {o}/{}: C {} Rust {}", x.len(), x[o], y[o])
                    }
                    (x, y) => format!("smp {j} data C {:?} Rust {:?}", x.as_ref().map(|v| v.len()), y.as_ref().map(|v| v.len())),
                }
            }
            (a, b) => format!("allocated: C {} Rust {}", a.is_some(), b.is_some()),
        };
        d.push(format!("instr[{i}] ({detail})"));
    }
    if c.fb != r.fb {
        let idx: Vec<usize> = (0..FB_LEN).filter(|&i| c.fb[i] != r.fb[i]).collect();
        let (x0, x1) = (idx.iter().map(|i| i % SCREEN_W).min().unwrap(), idx.iter().map(|i| i % SCREEN_W).max().unwrap());
        let (y0, y1) = (idx[0] / SCREEN_W, idx[idx.len() - 1] / SCREEN_W);
        d.push(format!("framebuffer in ({x0}, {y0})-({x1}, {y1}), {} pixels", idx.len()));
    }
    d.join(", ")
}

static mut WIDGETS: Option<(Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>)> = None;

unsafe fn save_widgets() -> (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>) {
    (
        bytes(&pushButtons).to_vec(),
        bytes(&radioButtons).to_vec(),
        bytes(&checkBoxes).to_vec(),
        bytes(&textBoxes).to_vec(),
        bytes(&scrollBars).to_vec(),
    )
}

/// After a load, the temporary arrays still point at what the replayer now
/// owns (and frees): forget them, so later tests don't free them again.
unsafe fn clear_tmp_arrays() {
    instrTmp = [std::ptr::null_mut(); 1 + 256];
    ref_instrTmp = [std::ptr::null_mut(); 1 + 256];
    patternTmp = [std::ptr::null_mut(); MAX_PATTERNS];
    ref_patternTmp = [std::ptr::null_mut(); MAX_PATTERNS];
}

/// Same random starting state for both sides (frees whatever was loaded).
unsafe fn baseline(seed: u64, fb: &mut [u32]) {
    let mut r = Rng(seed);

    // the widget tables as they were at the start (visibility, positions...)
    let w = WIDGETS.as_ref().unwrap();
    std::ptr::copy_nonoverlapping(w.0.as_ptr(), addr_of_mut!(pushButtons) as *mut u8, w.0.len());
    std::ptr::copy_nonoverlapping(w.1.as_ptr(), addr_of_mut!(radioButtons) as *mut u8, w.1.len());
    std::ptr::copy_nonoverlapping(w.2.as_ptr(), addr_of_mut!(checkBoxes) as *mut u8, w.2.len());
    std::ptr::copy_nonoverlapping(w.3.as_ptr(), addr_of_mut!(textBoxes) as *mut u8, w.3.len());
    std::ptr::copy_nonoverlapping(w.4.as_ptr(), addr_of_mut!(scrollBars) as *mut u8, w.4.len());

    freeAllInstr();
    freeAllPatterns();
    clear_tmp_arrays();
    std::ptr::write_bytes(&mut song, 0, 1);
    song.songLength = 1;
    (song.BPM, song.speed, song.initialSpeed, song.globalVolume) = (125, 6, 6, 64);
    song.numChannels = 8;
    patternNumRows = [64; MAX_PATTERNS];

    playMode = [PLAYMODE_IDLE, PLAYMODE_EDIT, PLAYMODE_SONG, PLAYMODE_PATT][r.below(4) as usize];
    songPlaying = playMode >= PLAYMODE_SONG;

    editor.curInstr = 1 + r.below(128) as u8;
    editor.curSmp = r.below(16) as u8;
    editor.editPattern = r.below(256) as u16;
    editor.songPos = 0;
    editor.autoPlayOnDrop = r.below(2) == 0;
    editor.moduleSaveMode = r.below(3) as u8;
    editor.loadMusicEvent = 0;
    editor.updateCurSmp = false;
    editor.busy = false;
    editor.keyOnTab = [r.below(256) as u8; MAX_CHANNELS];

    // sometimes an instrument with a sample already in the current slot
    if r.below(2) == 0 {
        allocateInstr(editor.curInstr as i16);
        let ins = instr[editor.curInstr as usize];
        let s = &mut (*ins).smp[editor.curSmp as usize];
        s.length = 100;
        s.volume = 40;
        crate::loaders::common::allocateSmpData(s, 100, false);
        for i in 0..100 {
            *s.dataPtr.add(i) = r.next() as i8;
        }
        song.instrName[editor.curInstr as usize][..5].copy_from_slice(&[b'o' as c_char; 5]);
    }

    std::ptr::write_bytes(&mut ui, 0, 1);
    ui.patternEditorShown = r.below(2) == 0;
    ui.extendedPatternEditor = r.below(4) == 0;
    ui.scopesShown = r.below(2) == 0;
    ui.instrSwitcherShown = r.below(2) == 0;
    // the visible channels, as set up at startup and after loading
    ui.maxVisibleChannels = getMaxVisibleChannels();
    updateChanNums();
    mouse.lastUsedObjectID = OBJECT_ID_NONE;
    mouse.lastUsedObjectType = OBJECT_NONE;

    fb.fill(0);
    take_log();
}

fn unichar(path: &Path) -> Vec<Unichar> {
    let s = CString::new(path.to_str().unwrap()).unwrap();
    s.as_bytes_with_nul().iter().map(|&b| b as Unichar).collect()
}

/// Runs one op on one side and waits for its loading thread.
unsafe fn run(op: Op, path: &Path, rust: bool) -> bool {
    let mut pathU = unichar(path);
    let mut ret = true;
    let sample_thread = match op {
        Op::Drop => {
            let c = CString::new(path.to_str().unwrap()).unwrap();
            if rust {
                loadDroppedFile(c.as_ptr() as *mut c_char);
            } else {
                ref_loadDroppedFile(c.as_ptr() as *mut c_char);
            }
            editor.loadMusicEvent == 0 // (else the module branch was taken)
        }
        Op::Sample { slot, asInstr } => {
            ret = if rust {
                loadSample(pathU.as_mut_ptr(), slot, asInstr)
            } else {
                ref_loadSample(pathU.as_mut_ptr(), slot, asInstr)
            };
            ret
        }
        Op::Arg => {
            let prog = CString::new("ft2-clone").unwrap();
            let arg = CString::new(path.to_str().unwrap()).unwrap();
            let mut argv = [prog.as_ptr() as *mut c_char, arg.as_ptr() as *mut c_char, std::ptr::null_mut()];
            ret = if rust {
                handleModuleLoadFromArg(2, argv.as_mut_ptr())
            } else {
                ref_handleModuleLoadFromArg(2, argv.as_mut_ptr())
            };
            false
        }
    };

    let start = Instant::now();
    let timeout = |what: &str| {
        assert!(start.elapsed() < Duration::from_secs(60), "{}: {what} never finished", path.display());
        std::thread::sleep(Duration::from_millis(1));
    };

    if std::env::var("FT2_TEST_TRACE").is_ok() {
        eprintln!("  started (event {}, sample thread {sample_thread})", editor.loadMusicEvent);
    }
    if editor.loadMusicEvent != 0 {
        // module thread: the main loop polls handleLoadMusicEvents()
        loop {
            if rust {
                handleLoadMusicEvents();
            } else {
                ref_handleLoadMusicEvents();
            }
            if std::ptr::read_volatile(&editor.loadMusicEvent) == 0 {
                break;
            }
            timeout("module load");
        }
    } else if sample_thread {
        // sample thread: done when it set updateCurSmp (success) or the mouse idle (error)
        while !std::ptr::read_volatile(&editor.updateCurSmp) && !std::ptr::read_volatile(&ui.setMouseIdle) {
            timeout("sample load");
        }
        std::thread::sleep(Duration::from_millis(5)); // (the error path frees tmpSmp after that)
        if std::ptr::read_volatile(&editor.updateCurSmp) {
            // (what the main loop does)
            editor.updateCurSmp = false;
            if rust {
                removeSampleIsLoadingFlag();
            } else {
                ref_removeSampleIsLoadingFlag();
            }
        }
    }
    ret
}

/// Random small files that detect as "possibly STK", under names that the
/// drop handler's file name rules accept or reject.
fn stk_files(dir: &Path) -> Vec<PathBuf> {
    let _ = std::fs::create_dir_all(dir);
    let mut r = Rng(0x57C0_FFEE);
    let names = ["mod.song1", "STK.Song2", "song3.MOD", "song4.stk", "x.mod", "mod.", "plain", "song.wav", "a.Mod"];
    names
        .iter()
        .map(|n| {
            let mut d: Vec<u8> = (0..2048 + r.below(4000) as usize).map(|_| r.next() as u8).collect();
            // no sample data (truncated data would leave uninitialized bytes
            // that fixSample() then copies: not comparable)
            for i in 0..15 {
                d[20 + i * 30 + 22] = 0;
                d[20 + i * 30 + 23] = 0;
            }
            d[470] = r.below(129) as u8;
            d[471] = r.below(221) as u8;
            let p = dir.join(n);
            std::fs::write(&p, d).unwrap();
            p
        })
        .collect()
}

fn pick(env: &str, exts: &[*const c_char], limit: usize) -> Vec<PathBuf> {
    let exts: Vec<String> =
        exts.iter().map(|&e| unsafe { CStr::from_ptr(e) }.to_string_lossy().into_owned()).filter(|e| e != "END_OF_LIST").collect();
    let Ok(dir) = std::env::var(env) else { return Vec::new() };
    let mut files = Vec::new();
    let mut dirs = vec![PathBuf::from(dir)];
    while let Some(d) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                dirs.push(p);
            } else if p
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| exts.iter().any(|e| e.eq_ignore_ascii_case(x)))
                && p.metadata().is_ok_and(|m| m.len() < 16 << 20)
                && p.to_str().is_some()
            {
                files.push(p);
            }
        }
    }
    // spread the picks over the whole collection
    files.sort();
    let step = (files.len() / limit.max(1)).max(1);
    files.into_iter().step_by(step).take(limit).collect()
}

#[test]
fn drivers_match_c() {
    let _g = crate::test_support::lock_globals();
    let limit: usize = std::env::var("FT2_TEST_DRIVER_LIMIT").ok().and_then(|v| v.parse().ok()).unwrap_or(40);

    unsafe {
        // same extension lists
        for (a, b) in supportedModExtensions.iter().zip(ref_supportedModExtensions.iter()) {
            assert_eq!(CStr::from_ptr(*a), CStr::from_ptr(*b));
        }
        for (a, b) in supportedSmpExtensions.iter().zip(ref_supportedSmpExtensions.iter()) {
            assert_eq!(CStr::from_ptr(*a), CStr::from_ptr(*b));
        }

        helpers_match();
        let trace = std::env::var("FT2_TEST_TRACE").is_ok();
        let selfcheck = std::env::var("FT2_TEST_SELFCHECK").is_ok();
        if trace {
            eprintln!("helpers ok");
        }

        let tmpdir = std::env::temp_dir().join(format!("ft2_driver_test_{}", std::process::id()));
        let mut files = stk_files(&tmpdir);
        files.push(tmpdir.join("does_not_exist.xm"));
        let empty = tmpdir.join("empty.wav");
        std::fs::write(&empty, b"").unwrap();
        files.push(empty);
        files.extend(pick("FT2_TEST_MODULE_DIR", &supportedModExtensions, limit));
        files.extend(pick("FT2_TEST_SAMPLE_DIR", &supportedSmpExtensions, limit));

        // app state the loads need
        let oldCwd = std::env::current_dir().unwrap();
        static DISKOP: std::sync::Once = std::sync::Once::new();
        DISKOP.call_once(|| {
            assert!(setupDiskOp());
        });
        std::env::set_current_dir(&oldCwd).unwrap();
        assert!(loadBMPs());
        assert!(ref_loadBMPs());
        assert!(setupSprites());
        updatePattFontPtrs();
        if trace {
            eprintln!("setup ok");
        }

        let saved_widgets = save_widgets();

        let mut fb = vec![0u32; FB_LEN];
        let mut tmpName = vec![0 as Unichar; 4096 + 1];
        let mut binPath = unichar(&oldCwd);
        let saved = (video.frameBuffer, editor.tmpFilenameU, editor.binaryPathU, std::ptr::read(&ui), instr, pattern);
        // (earlier tests can leave freed pointers behind; the placeholder
        // instruments are allocated at startup in the app)
        instr = [std::ptr::null_mut(); 128 + 4];
        pattern = [std::ptr::null_mut(); MAX_PATTERNS];
        for i in [0, 130, 131] {
            assert!(allocateInstr(i));
        }
        (*instr[0]).smp[0].volume = 0;
        video.frameBuffer = fb.as_mut_ptr();
        // (draws the visible scroll bars: only once the framebuffer is ours)
        initializeScrollBars();
        WIDGETS = Some(save_widgets());
        editor.tmpFilenameU = tmpName.as_mut_ptr();
        editor.binaryPathU = binPath.as_mut_ptr();
        editor.mainLoopOngoing = false; // (thread-safe message boxes are logged, not shown)
        let mut r = Rng(0xD21_7E25);
        for i in 0..PAL_NUM {
            video.palette[i] = ((i as u32) << 24) | (r.next() as u32 & 0xFFFFFF);
        }

        let mut counts = [0usize; 3];
        let mut withMessages = 0;
        for path in &files {
            let mut pathU = unichar(path);
            if path.exists() && fileIsInstr(pathU.as_mut_ptr()) {
                continue; // (instruments: loadInstr() isn't ported)
            }

            let mut ops = vec![Op::Drop];
            ops.push(Op::Sample { slot: r.below(16) as u8, asInstr: r.below(2) == 0 });
            let mut dropLoadedCleanly = false;
            let mut i = 0;
            while i < ops.len() {
                let op = ops[i];
                i += 1;
                let seed = r.next();

                if trace {
                    eprintln!("{} {op:?}", path.display());
                }
                baseline(seed, &mut fb);
                if trace {
                    eprintln!(
                        "  baseline ok (ext {}, patt {}, scopes {}, switcher {}, playMode {}, curInstr {})",
                        ui.extendedPatternEditor, ui.patternEditorShown, ui.scopesShown, ui.instrSwitcherShown, playMode, editor.curInstr
                    );
                }
                let ret = run(op, path, false);
                if trace {
                    eprintln!("  C ok");
                }
                let c = snap(ret, &fb);

                baseline(seed, &mut fb);
                let ret = run(op, path, !selfcheck); // (FT2_TEST_SELFCHECK: C against C)
                let rs = snap(ret, &fb);

                let diff = describe(&c, &rs);
                assert!(diff.is_empty(), "{} ({op:?}): {diff}", path.display());

                withMessages += !c.log.is_empty() as usize;
                counts[match op {
                    Op::Drop => 0,
                    Op::Sample { .. } => 1,
                    Op::Arg => 2,
                }] += 1;

                // a module that loaded without any message can also be loaded
                // as the command line argument (whose message boxes are modal)
                if op == Op::Drop && c.log.is_empty() && c.diskOpName.is_some() && c.song.iter().any(|&b| b != 0) {
                    let loadedModule = c.patterns.iter().any(|p| p.is_some());
                    if loadedModule && !dropLoadedCleanly {
                        dropLoadedCleanly = true;
                        ops.push(Op::Arg);
                    }
                }
            }
        }
        eprintln!(
            "drivers: {} files; drop {}, sample {}, argument {} loads identical ({withMessages} showed messages)",
            files.len(),
            counts[0],
            counts[1],
            counts[2]
        );

        baseline(0, &mut fb);
        freeAllInstr();
        freeAllPatterns();
        WIDGETS = Some(saved_widgets);
        baseline(0, &mut fb); // (restores the widget tables)
        freeAllInstr();
        freeAllPatterns();
        let _ = std::fs::remove_dir_all(&tmpdir);
        video.frameBuffer = saved.0;
        editor.tmpFilenameU = saved.1;
        editor.binaryPathU = saved.2;
        std::ptr::write(&mut ui, saved.3);
        clear_tmp_arrays();
        instr = saved.4; // (the placeholders are leaked)
        pattern = saved.5;
        playMode = PLAYMODE_IDLE;
        songPlaying = false;
    }
}

/// The normalization and temporary pattern/instrument helpers on random data.
unsafe fn helpers_match() {
    TEST_RUST_NORMALIZE = true; // (the loads below use the C's, see driver.rs)
    let mut r = Rng(0x4E0_12A1);
    for round in 0..300 {
        let n = r.below(2000) as usize;
        let scale = [1u64, 100, 1 << 20, 1 << 31, 1 << 32][r.below(5) as usize];

        let mut a: Vec<i32> = (0..n).map(|_| (r.below(scale) as i64 - (scale / 2) as i64) as i32).collect();
        if r.below(10) == 0 && n > 0 {
            a[r.below(n as u64) as usize] = i32::MIN;
        }
        let mut b = a.clone();
        ref_normalizeSigned32Bit(a.as_mut_ptr(), n as u32);
        normalizeSigned32Bit(b.as_mut_ptr(), n as u32);
        if let Some(i) = (0..n).find(|&i| (a[i] as i64 - b[i] as i64).abs() > 1) {
            panic!("round {round}: normalizeSigned32Bit [{i}]: C {} Rust {}", a[i], b[i]);
        }

        let mut a: Vec<f32> = (0..n).map(|_| (r.next() as i64 as f64 / scale as f64 / 1e9) as f32).collect();
        if r.below(10) == 0 && n > 0 {
            a[r.below(n as u64) as usize] = f32::NAN;
        }
        let mut b = a.clone();
        ref_normalize32BitFloatToSigned16Bit(a.as_mut_ptr(), n as u32);
        normalize32BitFloatToSigned16Bit(b.as_mut_ptr(), n as u32);
        // (the C, built with -ffast-math, computes the gain as 32767/peak or as
        // (1/peak)*32767 depending on where the vectorized loop is: a few ulp apart)
        if let Some(i) = (0..n).find(|&i| (a[i].to_bits() as i64 - b[i].to_bits() as i64).abs() > 4) {
            panic!("round {round}: normalize32BitFloatToSigned16Bit [{i}]: C {:e} Rust {:e}", a[i], b[i]);
        }

        let mut a: Vec<f64> = (0..n).map(|_| r.next() as i64 as f64 / scale as f64 / 1e9).collect();
        if r.below(10) == 0 && n > 0 {
            a[r.below(n as u64) as usize] = f64::NAN;
        }
        let mut b = a.clone();
        ref_normalize64BitFloatToSigned16Bit(a.as_mut_ptr(), n as u32);
        normalize64BitFloatToSigned16Bit(b.as_mut_ptr(), n as u32);
        if let Some(i) = (0..n).find(|&i| (a[i].to_bits() as i128 - b[i].to_bits() as i128).abs() > 4) {
            panic!("round {round}: normalize64BitFloatToSigned16Bit [{i}]: C {:e} Rust {:e}", a[i], b[i]);
        }

        // temporary patterns: allocate, fill sparsely, test emptiness, clear channels
        let p = r.below(MAX_PATTERNS as u64) as usize;
        let rows = 1 + r.below(256) as u16;
        assert_eq!(ref_allocateTmpPatt(p as i32, rows), allocateTmpPatt(p as i32, rows));
        assert_eq!(ref_patternNumRowsTmp[p], patternNumRowsTmp[p]);
        let (cp, rp) = (ref_patternTmp[p], patternTmp[p]);
        let len = MAX_PATT_LEN * TRACK_WIDTH;
        let (cb, rb) = (std::slice::from_raw_parts_mut(cp as *mut u8, len), std::slice::from_raw_parts_mut(rp as *mut u8, len));
        assert!(cb.iter().all(|&x| x == 0) && rb.iter().all(|&x| x == 0));
        for _ in 0..r.below(4) {
            let i = r.below(len as u64) as usize;
            let v = r.next() as u8;
            cb[i] = v;
            rb[i] = v;
        }
        if r.below(4) == 0 {
            ref_patternNumRowsTmp[p] = r.below(257) as i16; // (negative: the C scans past the buffer)
            patternNumRowsTmp[p] = ref_patternNumRowsTmp[p];
        }
        assert_eq!(ref_tmpPatternEmpty(p as i32), tmpPatternEmpty(p as i32), "round {round}: tmpPatternEmpty");
        let q = (p + 1) % MAX_PATTERNS;
        assert_eq!(ref_tmpPatternEmpty(q as i32), tmpPatternEmpty(q as i32));
        let numCh = r.below(40) as i32;
        let numRows = r.below(257) as i16;
        ref_clearUnusedChannels(cp, numRows, numCh);
        clearUnusedChannels(rp, numRows, numCh);
        assert_eq!(cb, rb, "round {round}: clearUnusedChannels");
        free(cp as *mut _);
        free(rp as *mut _);
        ref_patternTmp[p] = std::ptr::null_mut();
        patternTmp[p] = std::ptr::null_mut();

        // temporary instruments
        let ins = 1 + r.below(256) as usize;
        assert_eq!(ref_allocateTmpInstr(ins as i32), allocateTmpInstr(ins as i32));
        assert_eq!(ref_allocateTmpInstr(ins as i32), allocateTmpInstr(ins as i32)); // (already allocated)
        assert_eq!(bytes(&*ref_instrTmp[ins]), bytes(&*instrTmp[ins]), "round {round}: allocateTmpInstr");
        free(ref_instrTmp[ins] as *mut _);
        free(instrTmp[ins] as *mut _);
        ref_instrTmp[ins] = std::ptr::null_mut();
        instrTmp[ins] = std::ptr::null_mut();
    }
    TEST_RUST_NORMALIZE = false;
}


