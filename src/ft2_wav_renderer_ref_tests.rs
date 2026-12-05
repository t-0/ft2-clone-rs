//! Differential test: the WAV renderer (`ft2_wav_renderer.rs`) against the
//! original `ft2_wav_renderer.c` (the "wavrender" reference group, with its
//! own statics). Both run in lockstep: random steps on the screen (show,
//! hide, every button, bit depth, rate/amp/bit depth from the audio
//! settings, reset) compare the statics, the screen and the widgets; and
//! renders of generated songs (random rate, amplification, bit depth,
//! start/stop positions, whole song or each channel to its own file, the
//! overwrite prompt) compare every WAV file byte for byte, plus the song,
//! editor and ui state afterwards.

#![allow(static_mut_refs, non_upper_case_globals, non_snake_case)]

use std::ffi::{c_char, c_int, CStr};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::ft2_bmp::loadBMPs;
use crate::ft2_config::config;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_hpc::Hpc;
use crate::ft2_keyboard::{SDLK_ESCAPE, SDLK_RETURN};
use crate::ft2_mouse::*;
use crate::ft2_replayer::*;
use crate::ft2_structs::{editor, ui};
use crate::ft2_video::{setupSprites, video, PAL_NUM};
use crate::ft2_wav_renderer::*;
use crate::widgets::checkboxes::checkBoxes;
use crate::widgets::pushbuttons::pushButtons;
use crate::widgets::radiobuttons::radioButtons;
use crate::widgets::scrollbars::scrollBars;
use crate::widgets::sysreqs::{SDL_EVENT_KEY_SYM_OFFSET, SDL_KEYDOWN, TEST_POLL_EVENT, TEST_THREADSAFE_LOG};
use crate::widgets::textboxes::textBoxes;

const FB_LEN: usize = SCREEN_W * SCREEN_H;

extern "C" {
    fn ref_wavRendererDump() -> *const c_char;
    fn ref_cbToggleWavRenderIndividualTracks();
    fn ref_setWavRenderFrequency(freq: i32);
    fn ref_setWavRenderBitDepth(bitDepth: u8);
    fn ref_updateWavRendererSettings();
    fn ref_drawWavRenderer();
    fn ref_showWavRenderer();
    fn ref_hideWavRenderer();
    fn ref_exitWavRenderer();
    fn ref_pbWavRender();
    fn ref_pbWavExit();
    fn ref_pbWavFreqUp();
    fn ref_pbWavFreqDown();
    fn ref_pbWavAmpUp();
    fn ref_pbWavAmpDown();
    fn ref_pbWavSongStartUp();
    fn ref_pbWavSongStartDown();
    fn ref_pbWavSongEndUp();
    fn ref_pbWavSongEndDown();
    fn ref_resetWavRenderer();
    fn ref_rbWavRenderBitDepth16();
    fn ref_rbWavRenderBitDepth32();

    fn SDL_Init(flags: u32) -> c_int;
    fn updatePattFontPtrs();
    fn setupDiskOp() -> bool;
    fn getDiskOpFilename() -> *mut c_char;
    fn allocateSmpData(s: *mut Sample, length: i32, sample16Bit: bool) -> bool;
    fn fixSample(s: *mut Sample);
    fn allocatePattern(pattNum: u16) -> bool;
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

unsafe fn copy_into<T>(dst: &mut T, src: &[u8]) {
    std::ptr::copy_nonoverlapping(src.as_ptr(), dst as *mut T as *mut u8, std::mem::size_of::<T>());
}

/* ------------------------------- dialogs ------------------------------- */

const SDL_EVENT_SIZE: usize = 56;
static mut ANSWER: i32 = 0;

/// The overwrite prompt's SDL_PollEvent(): one key, then Esc
unsafe fn poll(ev: *mut u8) -> c_int {
    let mut e = [0u8; SDL_EVENT_SIZE];
    e[..4].copy_from_slice(&SDL_KEYDOWN.to_ne_bytes());
    let sym = if ANSWER != 0 { std::mem::replace(&mut ANSWER, 0) } else { SDLK_ESCAPE };
    e[SDL_EVENT_KEY_SYM_OFFSET..SDL_EVENT_KEY_SYM_OFFSET + 4].copy_from_slice(&sym.to_ne_bytes());
    std::ptr::copy_nonoverlapping(e.as_ptr(), ev, SDL_EVENT_SIZE);
    1
}

/* ------------------------------ the song ------------------------------- */

/// A short random song with real samples (freed with the instruments).
unsafe fn install_song(seed: u64) {
    let mut r = Rng(seed);

    freeAllInstr();
    freeAllPatterns();

    for i in 1..=4 {
        allocateInstr(i);
        let ins = instr[i as usize];
        (*ins).note2SampleLUT = [0; 96];
        let s = &mut (*ins).smp[0];
        let is16 = r.below(2) == 0;
        let len = 200 + r.below(3000) as i32;
        assert!(allocateSmpData(s, len, is16));
        let kind = r.below(3);
        for j in 0..len as usize {
            let v = match kind {
                0 => ((j as f64 * 0.07).sin() * 30000.0) as i32,
                1 => (r.next() as i16) as i32,
                _ => if j % 64 < 32 { 20000 } else { -20000 },
            };
            if is16 {
                *(s.dataPtr as *mut i16).add(j) = v as i16;
            } else {
                *s.dataPtr.add(j) = (v >> 8) as i8;
            }
        }
        s.length = len;
        s.volume = 32 + r.below(33) as u8;
        s.panning = r.below(256) as u8;
        s.relativeNote = r.below(24) as i8 - 12;
        s.finetune = r.next() as i8;
        s.flags = (if is16 { SAMPLE_16BIT } else { 0 }) | r.below(3) as u8; // loop type
        s.loopStart = r.below(len as u64 / 2) as i32;
        s.loopLength = 1 + r.below((len - s.loopStart) as u64) as i32;
        fixSample(s);
    }

    pattern = [std::ptr::null_mut(); MAX_PATTERNS];
    patternNumRows = [64; MAX_PATTERNS];
    let numPatterns = 1 + r.below(2) as usize;
    for p in 0..numPatterns {
        let rows = 4 + r.below(9) as i16;
        let n = allocatePattern(p as u16);
        assert!(n);
        patternNumRows[p] = rows;
        for row in 0..rows as usize {
            for ch in 0..MAX_CHANNELS {
                let note = &mut *pattern[p].add(row * MAX_CHANNELS + ch);
                if r.below(3) == 0 {
                    note.note = 1 + r.below(96) as u8;
                    note.instr = 1 + r.below(4) as u8;
                    note.vol = if r.below(2) == 0 { 0 } else { 0x10 + r.below(0x41) as u8 };
                }
                if r.below(8) == 0 {
                    // a few effects that keep the song short and finite
                    (note.efx, note.efxData) = match r.below(6) {
                        0 => (0x0F, 1 + r.below(4) as u8),      // speed
                        1 => (0x0F, 0x60 + r.below(0xA0) as u8), // BPM
                        2 => (0x0A, r.next() as u8),             // volume slide
                        3 => (0x08, r.next() as u8),             // panning
                        4 => (0x0E, 0xE0 | r.below(3) as u8),    // pattern delay
                        _ => (0x04, r.next() as u8),             // vibrato
                    };
                }
            }
        }
    }

    song.numChannels = 2 * (1 + r.below(4) as i32);
    song.songLength = 1 + r.below(3) as u16;
    for o in song.orders.iter_mut() {
        *o = r.below(numPatterns as u64) as u8;
    }
    song.songLoopStart = 0;
    song.speed = 1 + r.below(4) as u16;
    song.initialSpeed = song.speed;
    song.BPM = 100 + r.below(156) as u16;
    song.globalVolume = 64;
    song.isModified = false;
    for c in channel.iter_mut().take(MAX_CHANNELS) {
        c.channelOff = r.below(5) == 0;
        c.dontRenderThisChannel = false;
    }
    playMode = PLAYMODE_IDLE;
    songPlaying = false;
    setSongPos(0, 0, RESET_SONG_TICK);
}

/* ------------------------------ the steps ------------------------------ */

#[derive(Clone, Copy, Debug)]
enum Op {
    Show,
    Hide,
    Exit,
    Draw,
    Button(u8),
    Toggle,
    Depth16,
    Depth32,
    SetFreq(i32),
    SetBits(u8),
    AmpFromConfig(u8),
    Reset,
    SongLength(u16),
    /// render the song (after `buttons` presses to set it up)
    Render { individual: bool, overwrite: bool, existing: bool, yes: bool },
}

unsafe fn run_op(op: Op, rust: bool) {
    macro_rules! both {
        ($f:ident($($a:expr),*), $rf:ident) => {
            if rust { $f($($a),*) } else { $rf($($a),*) }
        };
    }
    match op {
        Op::Show => both!(showWavRenderer(), ref_showWavRenderer),
        Op::Hide => both!(hideWavRenderer(), ref_hideWavRenderer),
        Op::Exit => both!(exitWavRenderer(), ref_exitWavRenderer),
        Op::Draw => both!(drawWavRenderer(), ref_drawWavRenderer),
        Op::Button(b) => match b {
            0 => both!(pbWavFreqUp(), ref_pbWavFreqUp),
            1 => both!(pbWavFreqDown(), ref_pbWavFreqDown),
            2 => both!(pbWavAmpUp(), ref_pbWavAmpUp),
            3 => both!(pbWavAmpDown(), ref_pbWavAmpDown),
            4 => both!(pbWavSongStartUp(), ref_pbWavSongStartUp),
            5 => both!(pbWavSongStartDown(), ref_pbWavSongStartDown),
            6 => both!(pbWavSongEndUp(), ref_pbWavSongEndUp),
            7 => both!(pbWavSongEndDown(), ref_pbWavSongEndDown),
            _ => both!(pbWavExit(), ref_pbWavExit),
        },
        Op::Toggle => both!(cbToggleWavRenderIndividualTracks(), ref_cbToggleWavRenderIndividualTracks),
        Op::Depth16 => both!(rbWavRenderBitDepth16(), ref_rbWavRenderBitDepth16),
        Op::Depth32 => both!(rbWavRenderBitDepth32(), ref_rbWavRenderBitDepth32),
        Op::SetFreq(f) => both!(setWavRenderFrequency(f), ref_setWavRenderFrequency),
        Op::SetBits(b) => both!(setWavRenderBitDepth(b), ref_setWavRenderBitDepth),
        Op::AmpFromConfig(a) => {
            config.boostLevel = a as _;
            both!(updateWavRendererSettings(), ref_updateWavRendererSettings)
        }
        Op::Reset => both!(resetWavRenderer(), ref_resetWavRenderer),
        Op::SongLength(l) => song.songLength = l,
        Op::Render { individual: _, overwrite, existing: _, yes } => {
            config.cfg_OverwriteWarning = overwrite as u8;
            ANSWER = if yes { SDLK_RETURN } else { SDLK_ESCAPE };
            editor.diskOpReadOnOpen = false;
            editor.busy = false;
            both!(pbWavRender(), ref_pbWavRender);
            // the render thread is done when it set diskOpReadOnOpen (its last step)
            if editor.busy {
                let start = Instant::now();
                while !std::ptr::read_volatile(&editor.diskOpReadOnOpen) {
                    assert!(start.elapsed() < Duration::from_secs(60), "render never finished");
                    std::thread::sleep(Duration::from_millis(1));
                }
                std::thread::sleep(Duration::from_millis(5));
                mouseAnimOff();
                ui.setMouseIdle = false;
                editor.busy = false;
            }
        }
    }
}

/// Shared state saved/restored between the sides.
struct Shared {
    fb: Vec<u32>,
    ui: Vec<u8>,
    editor: Vec<u8>,
    mouse: Vec<u8>,
    widgets: Vec<u8>,
    filename: Vec<u8>,
    songLength: u16,
}

unsafe fn widgets() -> Vec<u8> {
    [bytes(&pushButtons), bytes(&radioButtons), bytes(&checkBoxes), bytes(&scrollBars), bytes(&textBoxes)].concat()
}

unsafe fn save(fb: &[u32]) -> Shared {
    Shared {
        fb: fb.to_vec(),
        ui: bytes(&ui).to_vec(),
        editor: bytes(&editor).to_vec(),
        mouse: bytes(&mouse).to_vec(),
        widgets: widgets(),
        filename: CStr::from_ptr(getDiskOpFilename()).to_bytes_with_nul().to_vec(),
        songLength: song.songLength,
    }
}

unsafe fn restore(s: &Shared, fb: &mut [u32]) {
    fb.copy_from_slice(&s.fb);
    copy_into(&mut ui, &s.ui);
    copy_into(&mut editor, &s.editor);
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
    std::ptr::copy_nonoverlapping(s.filename.as_ptr() as *const c_char, getDiskOpFilename(), s.filename.len());
    song.songLength = s.songLength;
}

#[derive(PartialEq, Debug)]
struct Outcome {
    dump: String,
    files: Vec<(String, Vec<u8>)>,
    log: Vec<String>,
    filename: Vec<u8>,
}

fn files_in(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap()))
        .collect();
    v.sort();
    v
}

unsafe fn outcome(rust: bool, dir: &Path) -> Outcome {
    Outcome {
        dump: if rust { test_dump() } else { CStr::from_ptr(ref_wavRendererDump()).to_string_lossy().into_owned() },
        files: files_in(dir),
        log: std::mem::take(&mut *TEST_THREADSAFE_LOG.lock().unwrap_or_else(|e| e.into_inner())),
        filename: CStr::from_ptr(getDiskOpFilename()).to_bytes().to_vec(),
    }
}

unsafe fn random_op(r: &mut Rng) -> Op {
    match r.below(24) {
        0 => Op::Show,
        1 => Op::Hide,
        2 => Op::Exit,
        3 => Op::Draw,
        4..=11 => Op::Button(r.below(9) as u8),
        12 => Op::Toggle,
        13 => Op::Depth16,
        14 => Op::Depth32,
        15 => Op::SetFreq([7999, 8000, 22050, 44100, 48000, 96000, 384000, 500000, -5][r.below(9) as usize]),
        16 => Op::SetBits([8, 16, 24, 32][r.below(4) as usize]),
        17 => Op::AmpFromConfig(r.below(33) as u8),
        18 => Op::Reset,
        19 => Op::SongLength([1, 2, 5, 200, 256, 0][r.below(6) as usize]),
        _ => Op::Render { individual: false, overwrite: r.below(2) == 0, existing: r.below(2) == 0, yes: r.below(3) != 0 },
    }
}

#[test]
fn wav_renderer_matches_c() {
    let _g = crate::test_support::lock_globals();
    let steps: usize = std::env::var("FT2_TEST_WAV_STEPS").ok().and_then(|v| v.parse().ok()).unwrap_or(1500);
    let trace = std::env::var("FT2_TEST_TRACE").is_ok();
    let mut r = Rng(0x0A7E_0123);

    unsafe {
        let oldCwd = std::env::current_dir().unwrap();
        let root = std::env::temp_dir().join(format!("ft2wav{}", std::process::id()));
        let (cdir, rdir) = (root.join("c"), root.join("rust"));
        std::fs::create_dir_all(&cdir).unwrap();
        std::fs::create_dir_all(&rdir).unwrap();

        assert_eq!(SDL_Init(0x4000), 0);
        assert!(loadBMPs());
        assert!(setupSprites());
        updatePattFontPtrs();
        let mut fb = vec![0u32; FB_LEN];
        let saved = (video.frameBuffer, std::ptr::read(&ui), instr, pattern, std::ptr::read(&song));
        let saved_widgets = widgets();
        video.frameBuffer = fb.as_mut_ptr();
        for i in 0..PAL_NUM {
            video.palette[i] = ((i as u32) << 24) | (r.next() as u32 & 0xFFFFFF);
        }
        video.vsync60HzPresent = false;
        video.vblankHpc = Hpc::default();
        crate::test_support::zero_ui();
        crate::ft2_audio::resetSyncQueues();
        crate::scopes::ft2_scopes::stopAllScopes();
        editor.mainLoopOngoing = false;
        mouse.lastUsedObjectID = OBJECT_ID_NONE;
        instr = [std::ptr::null_mut(); 128 + 4];
        pattern = [std::ptr::null_mut(); MAX_PATTERNS];
        // the replayer and mixer as the app sets them up
        crate::mixer::ft2_windowed_sinc::setupWindowedSincTables();
        calcMiscReplayerVars();
        let a = std::ptr::addr_of_mut!(crate::ft2_audio::audio);
        (*a).freq = 48000;
        assert!(setupReplayer()); // (allocates the placeholder instruments)
        calcReplayerVars(FT2_REF_AUDIO_RATE, 48000);
        let mut mixL = vec![0f32; 1 << 16];
        let mut mixR = vec![0f32; 1 << 16];
        let savedMix = ((*a).fMixBufferL, (*a).fMixBufferR);
        (*a).fMixBufferL = mixL.as_mut_ptr();
        (*a).fMixBufferR = mixR.as_mut_ptr();
        static DISKOP: std::sync::Once = std::sync::Once::new();
        DISKOP.call_once(|| {
            assert!(setupDiskOp());
        });
        std::env::set_current_dir(&oldCwd).unwrap();
        TEST_POLL_EVENT = Some(poll);
        config.masterVol = 256;
        config.boostLevel = 8;

        // both start with the same settings (the app sets them from the audio setup)
        for rust in [false, true] {
            run_op(Op::SetFreq(44100), rust);
            run_op(Op::SetBits(16), rust);
            run_op(Op::AmpFromConfig(8), rust);
        }

        let mut counts = std::collections::BTreeMap::<String, usize>::new();
        let mut rendered = 0usize;
        for step in 0..steps {
            let mut op = random_op(&mut r);
            // (keep renders small: not above 48 kHz)
            if let Op::Render { .. } = op {
                let freq: u32 = test_dump().rsplit("freq=").next().unwrap().parse().unwrap();
                if freq > 48000 {
                    op = Op::Button(1); // (rate down instead)
                }
            }
            let songSeed = r.next();
            if let Op::Render { ref mut individual, existing, .. } = op {
                // the toggle state decides "individual": read it from the dump
                *individual = test_dump().starts_with("individual=1");
                for d in [&cdir, &rdir] {
                    let _ = std::fs::remove_dir_all(d);
                    std::fs::create_dir_all(d).unwrap();
                    if existing {
                        std::fs::write(d.join("render.wav"), b"old").unwrap();
                    }
                }
                let name = b"render.xm\0";
                std::ptr::copy_nonoverlapping(name.as_ptr() as *const c_char, getDiskOpFilename(), name.len());
            }
            if trace {
                eprintln!("step {step}: {op:?}");
            }

            let before = save(&fb);

            // C
            if let Op::Render { .. } = op {
                install_song(songSeed);
                std::env::set_current_dir(&cdir).unwrap();
            }
            run_op(op, false);
            let c = (outcome(false, &cdir), save(&fb), bytes(&song).to_vec());
            restore(&before, &mut fb);

            // Rust
            if let Op::Render { .. } = op {
                install_song(songSeed);
                std::env::set_current_dir(&rdir).unwrap();
            }
            run_op(op, true);
            let rs = (outcome(true, &rdir), save(&fb), bytes(&song).to_vec());
            std::env::set_current_dir(&oldCwd).unwrap();

            let ctx = format!("step {step} ({op:?})");
            assert_eq!(c.0.dump, rs.0.dump, "{ctx}: renderer state differs");
            assert_eq!(c.0.log, rs.0.log, "{ctx}: messages differ");
            assert_eq!(c.0.filename, rs.0.filename, "{ctx}: Disk Op file name differs");
            let (cn, rn): (Vec<&String>, Vec<&String>) = (c.0.files.iter().map(|f| &f.0).collect(), rs.0.files.iter().map(|f| &f.0).collect());
            assert_eq!(cn, rn, "{ctx}: files differ");
            for ((name, a), (_, b)) in c.0.files.iter().zip(&rs.0.files) {
                if a != b {
                    let i = (0..a.len().min(b.len())).find(|&i| a[i] != b[i]).unwrap_or(a.len().min(b.len()));
                    panic!("{ctx}: {name} differs at byte {i} (C {} bytes, Rust {})", a.len(), b.len());
                }
            }
            if c.1.fb != rs.1.fb {
                let idx: Vec<usize> = (0..FB_LEN).filter(|&i| c.1.fb[i] != rs.1.fb[i]).collect();
                panic!("{ctx}: framebuffer differs ({} pixels, first at ({}, {}))", idx.len(), idx[0] % SCREEN_W, idx[0] / SCREEN_W);
            }
            assert!(c.1.ui == rs.1.ui, "{ctx}: ui differs");
            assert!(c.1.editor == rs.1.editor, "{ctx}: editor differs");
            assert!(c.1.mouse == rs.1.mouse, "{ctx}: mouse differs");
            assert!(c.1.widgets == rs.1.widgets, "{ctx}: widgets differ");
            assert!(c.2 == rs.2, "{ctx}: song differs");

            if let Op::Render { .. } = op {
                rendered += c.0.files.iter().filter(|f| f.1.len() > 44).count();
            }
            *counts.entry(format!("{op:?}").split(['(', ' ']).next().unwrap().to_string()).or_default() += 1;
        }
        eprintln!("wav renderer: {steps} steps identical, {rendered} WAV files rendered {counts:?}");

        TEST_POLL_EVENT = None;
        ((*a).fMixBufferL, (*a).fMixBufferR) = savedMix;
        let _ = std::fs::remove_dir_all(&root);
        freeAllInstr();
        freeAllPatterns();
        video.frameBuffer = saved.0;
        std::ptr::write(&mut ui, saved.1);
        instr = saved.2;
        pattern = saved.3;
        std::ptr::write(&mut song, saved.4);
        let mut fb2 = vec![0u32; FB_LEN];
        let mut s = save(&fb2);
        s.widgets = saved_widgets;
        restore(&s, &mut fb2);
        playMode = PLAYMODE_IDLE;
        songPlaying = false;
    }
}
