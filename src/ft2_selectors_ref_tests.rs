//! Differential tests: the audio device selectors (`ft2_audioselector.rs`),
//! MIDI input (`ft2_midi.rs`) and sampling (`ft2_sampling.rs`) against the
//! original C files (the "selectors" reference group, with their own
//! statics and, for MIDI, their own `midi` struct). SDL's device list, the
//! capture device, reopening the audio device and the MIDI backend are
//! fakes shared by both sides (the C's calls are renamed to them).
//!
//! - audio selector: random steps (device rescans with odd names, list
//!   drawing, clicks, scrolling, the default devices, reading and saving
//!   audiodev.ini with random contents) from the same state on each side;
//!   devices, screen, widgets, ui/mouse, audiodev.ini and the fakes' calls
//!   must match.
//! - MIDI: random MIDI messages (notes, modulation wheel, pitch bend, junk)
//!   recorded with random settings, plus the device list, clicks, scrolling,
//!   mididev.ini, opening/closing and the init thread function. Each side
//!   keeps its own `midi` struct and statics, which must stay equal; the
//!   shared state (pattern, channels, editor, screen...) must match after
//!   every step.
//! - sampling: whole sampling sessions (the mono/stereo prompt, opening
//!   the device with random results, random capture buffers, the preview
//!   and length display, stopping) run on each side from the same baseline;
//!   every frame, the statics, the sample(s) and the device calls must match.

#![allow(static_mut_refs, non_upper_case_globals, non_snake_case)]

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;

use crate::ft2_audio::{audio, SdlAudioSpec, MAX_AUDIO_DEVICES};
use crate::ft2_audioselector::*;
use crate::ft2_bmp::loadBMPs;
use crate::ft2_config::{config, ids::*, CONFIG_SCREEN_MIDI_INPUT};
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_hpc::Hpc;
use crate::ft2_keyboard::{SDLK_ESCAPE, SDLK_RETURN};
use crate::ft2_midi::*;
use crate::ft2_mouse::*;
use crate::ft2_replayer::*;
use crate::ft2_sampling::*;
use crate::ft2_structs::{cursor, editor, ui, Unichar};
use crate::ft2_video::{setupSprites, video, PAL_NUM};
use crate::widgets::checkboxes::checkBoxes;
use crate::widgets::pushbuttons::pushButtons;
use crate::widgets::radiobuttons::radioButtons;
use crate::widgets::scrollbars::{scrollBars, setScrollBarPos};
use crate::widgets::sysreqs::{SDL_EVENT_KEY_SYM_OFFSET, SDL_KEYDOWN, TEST_POLL_EVENT};
use crate::widgets::textboxes::textBoxes;

const FB_LEN: usize = SCREEN_W * SCREEN_H;

extern "C" {
    fn ref_getAudioOutputDeviceFromConfig() -> *mut c_char;
    fn ref_getAudioInputDeviceFromConfig() -> *mut c_char;
    fn ref_saveAudioDevicesToConfig(o: *const c_char, i: *const c_char) -> bool;
    fn ref_drawAudioOutputList();
    fn ref_drawAudioInputList();
    fn ref_testAudioDeviceListsMouseDown() -> bool;
    fn ref_freeAudioDeviceLists();
    fn ref_freeAudioDeviceSelectorBuffers();
    fn ref_setToDefaultAudioOutputDevice();
    fn ref_setToDefaultAudioInputDevice();
    fn ref_rescanAudioDevices();
    fn ref_scrollAudInputDevListUp();
    fn ref_scrollAudInputDevListDown();
    fn ref_scrollAudOutputDevListUp();
    fn ref_scrollAudOutputDevListDown();
    fn ref_sbAudOutputSetPos(pos: u32);
    fn ref_sbAudInputSetPos(pos: u32);

    static mut ref_midi: Midi;
    fn ref_midiDump() -> *const c_char;
    fn ref_midiInCallback(message: *const u8, size: usize);
    fn ref_closeMidiInDevice();
    fn ref_freeMidiIn();
    fn ref_initMidiIn() -> bool;
    fn ref_openMidiInDevice(id: u32) -> bool;
    fn ref_recordMIDIEffect(efx: u8, efxData: u8);
    fn ref_saveMidiInputDeviceToConfig() -> bool;
    fn ref_setMidiInputDeviceFromConfig() -> bool;
    fn ref_freeMidiInputDeviceList();
    fn ref_rescanMidiInputDevices();
    fn ref_drawMidiInputList();
    fn ref_scrollMidiInputDevListUp();
    fn ref_scrollMidiInputDevListDown();
    fn ref_sbMidiInputSetPos(pos: u32);
    fn ref_testMidiInputDeviceListMouseDown() -> bool;
    fn ref_initMidiFunc(ptr: *mut c_void) -> c_int;

    fn ref_startSampling();
    fn ref_stopSampling();
    fn ref_handleSamplingUpdates();
    fn ref_samplingDump() -> *const c_char;
    fn ref_samplingClearPointers();

    fn SDL_Init(flags: u32) -> c_int;
    fn free(p: *mut c_void);
    fn strdup(s: *const c_char) -> *mut c_char;
    fn allocateSmpData(s: *mut Sample, length: i32, sample16Bit: bool) -> bool;
    fn fixSample(s: *mut Sample);
    fn updatePattFontPtrs();
    fn updateSampleEditorSample();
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

unsafe fn cstr(p: *const c_char) -> Option<CString> {
    (!p.is_null()).then(|| CStr::from_ptr(p).to_owned())
}

unsafe fn dup(s: &Option<CString>) -> *mut c_char {
    s.as_ref().map_or(std::ptr::null_mut(), |s| strdup(s.as_ptr()))
}

unsafe fn free_str(p: &mut *mut c_char) {
    if !p.is_null() {
        free(*p as *mut c_void);
        *p = std::ptr::null_mut();
    }
}

/// The key the next dialog gets (once; later ones get Esc).
static mut POLL_KEY: i32 = SDLK_ESCAPE;

unsafe fn poll(ev: *mut u8) -> c_int {
    let key = std::mem::replace(&mut POLL_KEY, SDLK_ESCAPE);
    let mut e = [0u8; 56];
    e[..4].copy_from_slice(&SDL_KEYDOWN.to_ne_bytes());
    e[SDL_EVENT_KEY_SYM_OFFSET..SDL_EVENT_KEY_SYM_OFFSET + 4].copy_from_slice(&key.to_ne_bytes());
    std::ptr::copy_nonoverlapping(e.as_ptr(), ev, 56);
    1
}

/// Device names: ASCII, non-ASCII, empty, long, unreadable.
fn random_name(r: &mut Rng) -> Option<CString> {
    let base = ["Built-in Output", "USB Audio CODEC", "Külaläinen Ääni", "日本 Device", "", "MacBook Pro Speakers", "BlackHole 2ch"];
    let s = match r.below(12) {
        0 => return None,
        1 => "x".repeat(r.below(400) as usize),
        2 => base[r.below(base.len() as u64) as usize].to_uppercase(),
        _ => format!("{} {}", base[r.below(base.len() as u64) as usize], r.below(4)),
    };
    Some(CString::new(s).unwrap())
}

/// audiodev.ini / mididev.ini contents: lines of names, spaces, empty lines.
fn random_file(r: &mut Rng, names: &[Option<CString>]) -> Option<Vec<u8>> {
    if r.chance(8) {
        return None;
    }
    let mut out = Vec::new();
    for _ in 0..r.below(4) {
        match r.below(6) {
            0 => out.push(b' '),
            1 => {}
            2 => out.extend(std::iter::repeat(b'a').take(r.below(600) as usize)),
            _ => {
                if let Some(Some(n)) = names.get(r.below(names.len() as u64 + 1) as usize) {
                    let mut b = n.as_bytes().to_vec();
                    if r.chance(3) {
                        b.make_ascii_lowercase();
                    }
                    out.extend(b);
                } else {
                    out.extend(b"No Such Device");
                }
            }
        }
        if !r.chance(4) {
            out.push(b'\n');
        }
    }
    Some(out)
}

fn read_file(p: &PathBuf) -> Option<Vec<u8>> {
    std::fs::read(p).ok()
}

fn write_file(p: &PathBuf, c: &Option<Vec<u8>>) {
    match c {
        Some(b) => std::fs::write(p, b).unwrap(),
        None => {
            let _ = std::fs::remove_file(p);
        }
    }
}

unsafe fn unichar_path(p: &PathBuf) -> *mut Unichar {
    let s = CString::new(p.as_os_str().to_str().unwrap()).unwrap();
    strdup(s.as_ptr()) as *mut Unichar
}

/// The audio device strings and lists in `audio`.
#[derive(Clone, PartialEq, Debug)]
struct AudioDevs {
    out: Option<CString>,
    inp: Option<CString>,
    last: Option<CString>,
    out_names: Vec<Option<CString>>,
    in_names: Vec<Option<CString>>,
    out_num: i32,
    in_num: i32,
}

unsafe fn audio_devs() -> AudioDevs {
    AudioDevs {
        out: cstr(audio.currOutputDevice),
        inp: cstr(audio.currInputDevice),
        last: cstr(audio.lastWorkingAudioDeviceName),
        out_names: audio.outputDeviceNames.iter().map(|&p| cstr(p)).collect(),
        in_names: audio.inputDeviceNames.iter().map(|&p| cstr(p)).collect(),
        out_num: audio.outputDeviceNum,
        in_num: audio.inputDeviceNum,
    }
}

unsafe fn set_audio_devs(d: &AudioDevs) {
    free_str(&mut audio.currOutputDevice);
    free_str(&mut audio.currInputDevice);
    free_str(&mut audio.lastWorkingAudioDeviceName);
    audio.currOutputDevice = dup(&d.out);
    audio.currInputDevice = dup(&d.inp);
    audio.lastWorkingAudioDeviceName = dup(&d.last);
    for i in 0..MAX_AUDIO_DEVICES {
        free_str(&mut audio.outputDeviceNames[i]);
        free_str(&mut audio.inputDeviceNames[i]);
        audio.outputDeviceNames[i] = dup(&d.out_names[i]);
        audio.inputDeviceNames[i] = dup(&d.in_names[i]);
    }
    audio.outputDeviceNum = d.out_num;
    audio.inputDeviceNum = d.in_num;
}

/// A `midi` struct with its strings.
#[derive(Clone, PartialEq, Debug)]
struct MidiState {
    name: Option<CString>,
    names: Vec<Option<CString>>,
    flags: (bool, bool, bool, bool),
    dev: (u32, u32),
    vib_pitch: (i16, i16),
}

unsafe fn midi_state(m: &Midi) -> MidiState {
    MidiState {
        name: cstr(m.inputDeviceName),
        names: m.inputDeviceNames.iter().map(|&p| cstr(p)).collect(),
        flags: (m.initThreadDone, m.callbackBusy, m.enable, m.rescanDevicesFlag),
        dev: (m.inputDevice, m.numInputDevices),
        vib_pitch: (m.currMIDIVibDepth, m.currMIDIPitch),
    }
}

unsafe fn clear_midi(m: &mut Midi) {
    free_str(&mut m.inputDeviceName);
    for p in m.inputDeviceNames.iter_mut() {
        free_str(p);
    }
    std::ptr::write_bytes(m as *mut Midi, 0, 1);
}

/// State shared by both sides; restored before each side runs.
#[derive(Clone)]
struct Shared {
    fb: Vec<u32>,
    ui: Vec<u8>,
    mouse: Vec<u8>,
    widgets: Vec<u8>,
    editor: Vec<u8>,
    cursor: Vec<u8>,
    song: Vec<u8>,
    channel: Vec<u8>,
    config: Vec<u8>,
    play_mode: i8,
    patt: Option<Vec<u8>>,
    devs: AudioDevs,
    files: (Option<Vec<u8>>, Option<Vec<u8>>),
    fake_midi: (Vec<Option<CString>>, bool),
}

struct Env {
    fb: Vec<u32>,
    audiodev: PathBuf,
    mididev: PathBuf,
}

const PATT_BYTES: usize = MAX_PATT_LEN * MAX_CHANNELS * std::mem::size_of::<Note>();

unsafe fn widgets() -> Vec<u8> {
    [bytes(&pushButtons), bytes(&radioButtons), bytes(&checkBoxes), bytes(&scrollBars), bytes(&textBoxes)].concat()
}

unsafe fn save(env: &Env) -> Shared {
    let p = pattern[editor.editPattern as usize];
    let fake = TEST_MIDI.as_ref().map_or((Vec::new(), false), |t| (t.devices.clone(), t.is_init));
    Shared {
        fb: env.fb.clone(),
        ui: bytes(&ui).to_vec(),
        mouse: bytes(&mouse).to_vec(),
        widgets: widgets(),
        editor: bytes(&editor).to_vec(),
        cursor: bytes(&cursor).to_vec(),
        song: bytes(&song).to_vec(),
        channel: bytes(&channel).to_vec(),
        config: bytes(&config).to_vec(),
        play_mode: playMode,
        patt: (!p.is_null()).then(|| std::slice::from_raw_parts(p as *const u8, PATT_BYTES).to_vec()),
        devs: audio_devs(),
        files: (read_file(&env.audiodev), read_file(&env.mididev)),
        fake_midi: fake,
    }
}

unsafe fn restore(s: &Shared, env: &mut Env) {
    env.fb.copy_from_slice(&s.fb);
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
    copy_into(&mut editor, &s.editor);
    copy_into(&mut cursor, &s.cursor);
    copy_into(&mut song, &s.song);
    copy_into(&mut channel, &s.channel);
    copy_into(&mut config, &s.config);
    playMode = s.play_mode;
    let pp = &mut pattern[editor.editPattern as usize];
    match &s.patt {
        Some(b) => std::ptr::copy_nonoverlapping(b.as_ptr(), *pp as *mut u8, PATT_BYTES),
        None => {
            if !pp.is_null() {
                free(*pp as *mut c_void);
                *pp = std::ptr::null_mut();
            }
        }
    }
    set_audio_devs(&s.devs);
    write_file(&env.audiodev, &s.files.0);
    write_file(&env.mididev, &s.files.1);
    if let Some(t) = TEST_MIDI.as_mut() {
        (t.devices, t.is_init) = s.fake_midi.clone();
        t.log.clear();
    }
}

/// First difference between two sides' shared state.
fn diff(c: &Shared, r: &Shared) -> Option<String> {
    if c.fb != r.fb {
        let i = (0..FB_LEN).find(|&i| c.fb[i] != r.fb[i]).unwrap();
        return Some(format!("framebuffer differs at ({}, {})", i % SCREEN_W, i / SCREEN_W));
    }
    let fields: [(&str, bool); 13] = [
        ("ui", c.ui != r.ui),
        ("mouse", c.mouse != r.mouse),
        ("widgets", c.widgets != r.widgets),
        ("editor", c.editor != r.editor),
        ("cursor", c.cursor != r.cursor),
        ("song", c.song != r.song),
        ("channel", c.channel != r.channel),
        ("config", c.config != r.config),
        ("playMode", c.play_mode != r.play_mode),
        ("pattern", c.patt != r.patt),
        ("audio devices", c.devs != r.devs),
        ("audiodev.ini / mididev.ini", c.files != r.files),
        ("fake MIDI backend", c.fake_midi != r.fake_midi),
    ];
    fields.iter().find(|f| f.1).map(|f| format!("{} differs", f.0))
}

/// Calls to the fakes (setNewAudioSettings(), the MIDI backend).
static mut FAKE_LOG: Vec<String> = Vec::new();
static mut NEW_SETTINGS_RESULT: bool = true;

unsafe fn fake_new_audio_settings() -> bool {
    FAKE_LOG.push(format!("setNewAudioSettings -> {NEW_SETTINGS_RESULT}"));
    NEW_SETTINGS_RESULT
}

/// Scroll bar callbacks go to the side's own handlers.
unsafe fn set_callbacks(rust: bool) {
    let cb: [(u16, unsafe extern "C" fn(u32), unsafe extern "C" fn(u32)); 3] = [
        (SB_AUDIO_OUTPUT_SCROLL, sbAudOutputSetPos, ref_sbAudOutputSetPos),
        (SB_AUDIO_INPUT_SCROLL, sbAudInputSetPos, ref_sbAudInputSetPos),
        (SB_MIDI_INPUT_SCROLL, sbMidiInputSetPos, ref_sbMidiInputSetPos),
    ];
    for (id, r, c) in cb {
        scrollBars[id as usize].callbackFunc = Some(if rust { r } else { c });
    }
}

/// Runs `op` on the C, then (from the same state) on the Rust; compares the
/// shared state, the fakes' calls and what `extra` returns.
unsafe fn step<T: PartialEq + std::fmt::Debug>(env: &mut Env, ctx: &str, op: &mut dyn FnMut(bool) -> T, extra: &dyn Fn(bool) -> String) {
    if std::env::var("FT2_TEST_VERBOSE").is_ok() {
        eprintln!("{ctx}");
    }
    let before = save(env);
    let mut outcome = |rust: bool, env: &mut Env| {
        restore(&before, env);
        FAKE_LOG.clear();
        set_callbacks(rust);
        let ret = op(rust);
        set_callbacks(true); // (so the scroll bars compare equal)
        let midi_log = TEST_MIDI.as_ref().map(|t| t.log.clone()).unwrap_or_default();
        (ret, save(env), FAKE_LOG.clone(), midi_log, extra(rust))
    };
    let c = outcome(false, env);
    let r = outcome(true, env);
    assert_eq!(c.0, r.0, "{ctx}: return value differs");
    if let Some(d) = diff(&c.1, &r.1) {
        panic!("{ctx}: {d}");
    }
    assert_eq!(c.2, r.2, "{ctx}: calls to setNewAudioSettings() differ");
    assert_eq!(c.3, r.3, "{ctx}: MIDI backend calls differ");
    assert_eq!(c.4, r.4, "{ctx}: side state differs");
}

/// The replayer as the app sets it up (placeholder instruments, channels
/// pointing at instrument 0), once: setupReplayer() fails, with a blocking
/// message box, if the placeholders already exist.
unsafe fn ensure_replayer() {
    if instr[0].is_null() {
        assert!(setupReplayer());
    }
    resetChannels(); // (setupReplayer() resets them before allocating instrument 0)
}

unsafe fn setup(env: &mut Env) {
    assert_eq!(SDL_Init(0x4000), 0);
    assert!(loadBMPs());
    assert!(setupSprites());
    updatePattFontPtrs();
    video.frameBuffer = env.fb.as_mut_ptr();
    for (i, px) in env.fb.iter_mut().enumerate() {
        *px = (((i % PAL_NUM) as u32) << 24) | (i as u32 & 0xFFFFFF);
    }
    video.vsync60HzPresent = false;
    video.vblankHpc = Hpc::default();
    crate::test_support::zero_ui();
    crate::scopes::ft2_scopes::stopAllScopes();
    mouse.lastUsedObjectID = OBJECT_ID_NONE;
    crate::widgets::scrollbars::initializeScrollBars();
    TEST_POLL_EVENT = Some(poll);
    POLL_KEY = SDLK_ESCAPE;
    editor.audioDevConfigFileLocationU = unichar_path(&env.audiodev);
    editor.midiConfigFileLocationU = unichar_path(&env.mididev);
}

unsafe fn teardown(env: &mut Env, saved_fb: *mut u32) {
    TEST_POLL_EVENT = None;
    video.frameBuffer = saved_fb;
    mouse.lastUsedObjectID = OBJECT_ID_NONE;
    mouse.lastUsedObjectType = OBJECT_NONE;
    crate::test_support::zero_ui();
    let _ = std::fs::remove_file(&env.audiodev);
    let _ = std::fs::remove_file(&env.mididev);
}

fn new_env(name: &str) -> Env {
    let dir = std::env::temp_dir().join(format!("ft2_{name}_ref_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    Env { fb: vec![0u32; FB_LEN], audiodev: dir.join("audiodev.ini"), mididev: dir.join("mididev.ini") }
}

fn steps(var: &str, default: usize) -> usize {
    std::env::var(var).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

/* ------------------------------------------------------------------------ */

#[derive(Clone, Debug)]
enum AOp {
    Rescan,
    DrawOut,
    DrawIn,
    Click(i32, i32, bool),
    Scroll(bool, bool),
    SbPos(bool, u32),
    DefOut,
    DefIn,
    Read(bool),
    Save(u8, u8),
    FreeLists,
    FreeBuffers,
}

unsafe fn run_aop(op: &AOp, rust: bool, env: &Env) -> Option<Option<CString>> {
    macro_rules! both {
        ($f:ident($($a:expr),*), $rf:ident) => {
            if rust { $f($($a),*) } else { $rf($($a),*) }
        };
    }
    match *op {
        AOp::Rescan => both!(rescanAudioDevices(), ref_rescanAudioDevices),
        AOp::DrawOut => both!(drawAudioOutputList(), ref_drawAudioOutputList),
        AOp::DrawIn => both!(drawAudioInputList(), ref_drawAudioInputList),
        AOp::Click(x, y, ok) => {
            mouse.x = x;
            mouse.y = y;
            NEW_SETTINGS_RESULT = ok;
            let ret = both!(testAudioDeviceListsMouseDown(), ref_testAudioDeviceListsMouseDown);
            return Some(ret.then(|| c"true".to_owned()));
        }
        AOp::Scroll(output, up) => match (output, up) {
            (true, true) => both!(scrollAudOutputDevListUp(), ref_scrollAudOutputDevListUp),
            (true, false) => both!(scrollAudOutputDevListDown(), ref_scrollAudOutputDevListDown),
            (false, true) => both!(scrollAudInputDevListUp(), ref_scrollAudInputDevListUp),
            (false, false) => both!(scrollAudInputDevListDown(), ref_scrollAudInputDevListDown),
        },
        AOp::SbPos(output, pos) => setScrollBarPos(if output { SB_AUDIO_OUTPUT_SCROLL } else { SB_AUDIO_INPUT_SCROLL }, pos, true),
        AOp::DefOut => both!(setToDefaultAudioOutputDevice(), ref_setToDefaultAudioOutputDevice),
        AOp::DefIn => both!(setToDefaultAudioInputDevice(), ref_setToDefaultAudioInputDevice),
        AOp::Read(output) => {
            let p = if output {
                both!(getAudioOutputDeviceFromConfig(), ref_getAudioOutputDeviceFromConfig)
            } else {
                both!(getAudioInputDeviceFromConfig(), ref_getAudioInputDeviceFromConfig)
            };
            let s = cstr(p);
            free(p as *mut c_void);
            return Some(s);
        }
        AOp::Save(o, i) => {
            let pick = |k: u8| -> *const c_char {
                match k {
                    0 => std::ptr::null(),
                    1 => audio.currOutputDevice,
                    2 => audio.currInputDevice,
                    _ => c"Some Other Device".as_ptr(),
                }
            };
            let ret = both!(saveAudioDevicesToConfig(pick(o), pick(i)), ref_saveAudioDevicesToConfig);
            return Some(ret.then(|| c"true".to_owned()));
        }
        AOp::FreeLists => both!(freeAudioDeviceLists(), ref_freeAudioDeviceLists),
        AOp::FreeBuffers => {
            // (frees the path; give it a copy, the saved state keeps the original)
            editor.audioDevConfigFileLocationU = unichar_path(&env.audiodev);
            both!(freeAudioDeviceSelectorBuffers(), ref_freeAudioDeviceSelectorBuffers)
        }
    }
    None
}

unsafe fn random_audio_devices(r: &mut Rng) {
    let list = |r: &mut Rng| -> Vec<Option<CString>> {
        let n = if r.chance(10) { 90 + r.below(30) } else { r.below(12) };
        (0..n).map(|_| random_name(r)).collect()
    };
    TEST_AUDIO_DEVICES = Some([list(r), list(r)]);
}

#[test]
fn audio_selector_matches_c() {
    let _g = crate::test_support::lock_globals();
    let n = steps("FT2_TEST_SELECTOR_STEPS", 3000);
    let mut r = Rng(0xA0D1_05E1);
    let mut env = new_env("audiosel");

    unsafe {
        let saved_fb = video.frameBuffer;
        let saved_paths = (editor.audioDevConfigFileLocationU, editor.midiConfigFileLocationU);
        let saved_devs = audio_devs();
        setup(&mut env);
        let path = editor.audioDevConfigFileLocationU;
        TEST_SET_NEW_AUDIO_SETTINGS = Some(fake_new_audio_settings);
        random_audio_devices(&mut r);
        rescanAudioDevices();

        for s in 0..n {
            // shared changes between steps
            if r.chance(25) {
                random_audio_devices(&mut r);
            }
            if r.chance(15) {
                ui.configScreenShown = !r.chance(5);
                editor.currConfigScreen = if r.chance(4) { r.below(4) as u8 } else { 0 };
            }
            if r.chance(12) {
                let names: Vec<Option<CString>> = TEST_AUDIO_DEVICES.as_ref().unwrap().concat();
                write_file(&env.audiodev, &random_file(&mut r, &names));
            }
            if r.chance(20) {
                // a current device that's not in the list, or none
                let which = r.below(2);
                let v = if r.chance(2) { None } else { random_name(&mut r) };
                let p = if which == 0 { &mut audio.currOutputDevice } else { &mut audio.currInputDevice };
                free_str(p);
                *p = dup(&v);
            }

            let op = match r.below(20) {
                0 | 1 => AOp::Rescan,
                2 => AOp::DrawOut,
                3 => AOp::DrawIn,
                4..=8 => AOp::Click(100 + r.below(280) as i32, 10 + r.below(150) as i32, !r.chance(3)),
                9 | 10 => AOp::Scroll(r.chance(2), r.chance(2)),
                11 => AOp::SbPos(r.chance(2), r.below(120) as u32),
                12 => AOp::DefOut,
                13 => AOp::DefIn,
                14 | 15 => AOp::Read(r.chance(2)),
                16 | 17 => AOp::Save(r.below(4) as u8, r.below(4) as u8),
                18 => AOp::FreeLists,
                _ => {
                    if r.chance(4) {
                        AOp::FreeBuffers
                    } else {
                        AOp::Rescan
                    }
                }
            };
            let env_ptr = &env as *const Env;
            step(&mut env, &format!("step {s} ({op:?})"), &mut |rust| run_aop(&op, rust, &*env_ptr), &|_| String::new());
            if matches!(op, AOp::FreeBuffers) {
                // (both sides freed their copy of the path; back to the original)
                editor.audioDevConfigFileLocationU = path;
            }
        }
        eprintln!("audio selector: {n} steps identical");

        TEST_SET_NEW_AUDIO_SETTINGS = None;
        TEST_AUDIO_DEVICES = None;
        set_audio_devs(&saved_devs);
        free(editor.audioDevConfigFileLocationU as *mut c_void);
        free(editor.midiConfigFileLocationU as *mut c_void);
        (editor.audioDevConfigFileLocationU, editor.midiConfigFileLocationU) = saved_paths;
        teardown(&mut env, saved_fb);
    }
}

/* ------------------------------------------------------------------------ */

#[derive(Clone, Debug)]
enum MOp {
    Msg(Vec<u8>),
    Effect(u8, u8),
    Rescan,
    Draw,
    Click(i32, i32),
    Scroll(bool),
    SbPos(u32),
    FromConfig,
    ToConfig,
    Init,
    Free,
    Open(u32),
    Close,
    InitFunc,
    FreeList,
}

unsafe fn run_mop(op: &MOp, rust: bool) -> i64 {
    macro_rules! both {
        ($f:ident($($a:expr),*), $rf:ident) => {
            if rust { $f($($a),*) } else { $rf($($a),*) }
        };
    }
    match op {
        MOp::Msg(m) => {
            if rust {
                crate::ft2_midi::midiInCallback(m.as_ptr(), m.len())
            } else {
                ref_midiInCallback(m.as_ptr(), m.len())
            }
        }
        &MOp::Effect(e, d) => both!(recordMIDIEffect(e, d), ref_recordMIDIEffect),
        MOp::Rescan => both!(rescanMidiInputDevices(), ref_rescanMidiInputDevices),
        MOp::Draw => both!(drawMidiInputList(), ref_drawMidiInputList),
        &MOp::Click(x, y) => {
            mouse.x = x;
            mouse.y = y;
            return both!(testMidiInputDeviceListMouseDown(), ref_testMidiInputDeviceListMouseDown) as i64;
        }
        &MOp::Scroll(up) => {
            if up {
                both!(scrollMidiInputDevListUp(), ref_scrollMidiInputDevListUp)
            } else {
                both!(scrollMidiInputDevListDown(), ref_scrollMidiInputDevListDown)
            }
        }
        &MOp::SbPos(pos) => setScrollBarPos(SB_MIDI_INPUT_SCROLL, pos, true),
        MOp::FromConfig => return both!(setMidiInputDeviceFromConfig(), ref_setMidiInputDeviceFromConfig) as i64,
        MOp::ToConfig => return both!(saveMidiInputDeviceToConfig(), ref_saveMidiInputDeviceToConfig) as i64,
        MOp::Init => return both!(initMidiIn(), ref_initMidiIn) as i64,
        MOp::Free => both!(freeMidiIn(), ref_freeMidiIn),
        &MOp::Open(id) => return both!(openMidiInDevice(id), ref_openMidiInDevice) as i64,
        MOp::Close => both!(closeMidiInDevice(), ref_closeMidiInDevice),
        MOp::InitFunc => return both!(initMidiFunc(std::ptr::null_mut()), ref_initMidiFunc) as i64,
        MOp::FreeList => both!(freeMidiInputDeviceList(), ref_freeMidiInputDeviceList),
    }
    0
}

unsafe fn random_midi_message(r: &mut Rng) -> Vec<u8> {
    let status = match r.below(10) {
        0 | 1 => 0x80 | r.below(16) as u8,
        2..=4 => 0x90 | r.below(16) as u8,
        5 => 0xB0 | r.below(16) as u8,
        6 => 0xB0 | r.below(16) as u8, // (modulation wheel below)
        7 => 0xE0 | r.below(16) as u8,
        _ => r.below(256) as u8,
    };
    let len = if r.chance(8) { r.below(5) as usize } else { 3 };
    let mut m: Vec<u8> = (0..len).map(|_| if r.chance(10) { r.below(256) as u8 } else { r.below(128) as u8 }).collect();
    if let Some(b) = m.first_mut() {
        *b = status;
    }
    if status & 0xF0 == 0xB0 && m.len() > 1 && !r.chance(4) {
        m[1] = 1; // modulation wheel
    }
    if status & 0xF0 == 0x90 && m.len() > 1 {
        m[1] = 12 + r.below(100) as u8;
    }
    m
}

/// Random recording settings (shared state, set between steps).
unsafe fn random_midi_settings(r: &mut Rng) {
    config.recMIDIAllChn = r.below(2) as u8;
    config.recMIDIChn = 1 + r.below(16) as i16;
    config.recMIDIVolSens = r.below(201) as i16;
    config.recMIDIVelocity = r.below(2) as u8;
    config.recMIDITransp = r.below(2) as u8;
    config.recMIDITranspVal = r.below(97) as i16 - 48;
    config.multiRec = r.below(2) as u8;
    config.multiEdit = r.below(2) as u8;
    config.multiKeyJazz = r.below(2) as u8;
    for c in config.multiRecChn.iter_mut() {
        *c = r.below(2) as u8;
    }
    song.numChannels = [2, 4, 8, 32][r.below(4) as usize];
    for i in 0..MAX_CHANNELS {
        editor.keyOnTab[i] = if r.chance(4) { r.below(96) as u8 } else { 0 };
        editor.channelMuted[i] = r.chance(6);
        editor.keyOffTime[i] = r.below(100) as i32;
        channel[i].midiPitch = if r.chance(3) { r.below(256) as i16 - 128 } else { 0 };
        channel[i].midiVibDepth = if r.chance(3) { r.below(8192) as u16 } else { 0 };
    }
    cursor.ch = r.below(song.numChannels as u64) as u8;
    playMode = [PLAYMODE_IDLE, PLAYMODE_EDIT, PLAYMODE_RECSONG, PLAYMODE_RECPATT][r.below(4) as usize];
    ui.patternEditorShown = r.chance(2);
    editor.editPattern = r.below(4) as u16;
    editor.row = r.below(64) as i16;
    editor.curInstr = r.below(4) as u8;
    if r.chance(3) {
        let p = &mut pattern[editor.editPattern as usize];
        if !p.is_null() {
            free(*p as *mut c_void);
            *p = std::ptr::null_mut();
        }
    }
}

#[test]
fn midi_matches_c() {
    let _g = crate::test_support::lock_globals();
    let n = steps("FT2_TEST_SELECTOR_STEPS", 3000);
    let mut r = Rng(0x0D1_1DEA);
    let mut env = new_env("midi");

    unsafe {
        let saved_fb = video.frameBuffer;
        let saved_paths = (editor.audioDevConfigFileLocationU, editor.midiConfigFileLocationU);
        let saved_state = (playMode, songPlaying, bytes(&config).to_vec(), bytes(&song).to_vec());
        setup(&mut env);
        songPlaying = false;
        ensure_replayer(); // (the placeholder instrument the channels point to)
        allocateInstr(1);
        TEST_MIDI = Some(TestMidi { devices: (0..5).map(|_| random_name(&mut r)).collect(), is_init: false, log: Vec::new() });
        clear_midi(&mut midi);
        clear_midi(&mut ref_midi);

        let side_state = |rust: bool| -> String {
            if rust {
                format!("{:?} {}", midi_state(&midi), crate::ft2_midi::test_dump())
            } else {
                format!("{:?} {}", midi_state(&ref_midi), CStr::from_ptr(ref_midiDump()).to_string_lossy())
            }
        };

        for s in 0..n {
            // shared changes between steps
            if r.chance(10) {
                random_midi_settings(&mut r);
            }
            if r.chance(30) {
                let t = TEST_MIDI.as_mut().unwrap();
                let k = if r.chance(8) { 90 + r.below(20) } else { r.below(25) };
                t.devices = (0..k).map(|_| random_name(&mut r)).collect();
            }
            if r.chance(15) {
                ui.configScreenShown = !r.chance(5);
                editor.currConfigScreen = if r.chance(4) { r.below(4) as u8 } else { CONFIG_SCREEN_MIDI_INPUT };
            }
            if r.chance(15) {
                let names = TEST_MIDI.as_ref().unwrap().devices.clone();
                write_file(&env.mididev, &random_file(&mut r, &names));
            }
            if r.chance(20) {
                let v = r.chance(3);
                midi.initThreadDone = v;
                ref_midi.initThreadDone = v;
            }
            if r.chance(20) {
                let v = !r.chance(4);
                midi.enable = v;
                ref_midi.enable = v;
            }

            let op = match r.below(24) {
                0..=8 => MOp::Msg(random_midi_message(&mut r)),
                9 => MOp::Effect(r.below(36) as u8, r.below(256) as u8),
                10 | 11 => MOp::Rescan,
                12 => MOp::Draw,
                13 | 14 => MOp::Click(100 + r.below(400) as i32, r.below(175) as i32),
                15 => MOp::Scroll(r.chance(2)),
                16 => MOp::SbPos(r.below(120) as u32),
                17 => MOp::FromConfig,
                18 => MOp::ToConfig,
                19 => [MOp::Init, MOp::Free, MOp::Close][r.below(3) as usize].clone(),
                20 => MOp::Open(r.below(8) as u32),
                21 => MOp::InitFunc,
                22 => MOp::FreeList,
                _ => MOp::Msg(random_midi_message(&mut r)),
            };
            // the C writes through NULL + offset when recording an effect
            // into an empty pattern with multichannel record (C_BUGS.md): give
            // it a pattern (the Rust's fix is checked in midi_effect_into_empty_pattern)
            if matches!(op, MOp::Msg(_) | MOp::Effect(..))
                && config.multiRec != 0
                && pattern[editor.editPattern as usize].is_null()
                && (playMode == PLAYMODE_RECSONG || playMode == PLAYMODE_RECPATT)
            {
                assert!(allocatePattern(editor.editPattern));
            }
            // the C passes NULL to strcasecmp() for a click on an unnamed
            // device's empty slot (C_BUGS.md); the Rust must ignore the click
            if let MOp::Click(x, y) = op {
                let slot = (scrollBars[SB_MIDI_INPUT_SCROLL as usize].pos + ((y - 4).max(0) / 11) as u32).min(99);
                if ui.configScreenShown
                    && editor.currConfigScreen == CONFIG_SCREEN_MIDI_INPUT
                    && (114..=479).contains(&x)
                    && (4..=166).contains(&y)
                    && ref_midi.initThreadDone
                    && slot < ref_midi.numInputDevices
                    && ref_midi.inputDeviceNames[slot as usize].is_null()
                {
                    let before = (side_state(true), save(&env).fb);
                    mouse.x = x;
                    mouse.y = y;
                    assert!(testMidiInputDeviceListMouseDown(), "step {s}: click on an empty slot");
                    assert!(before == (side_state(true), save(&env).fb), "step {s}: click on an empty slot changed something");
                    continue;
                }
            }
            step(&mut env, &format!("step {s} ({op:?})"), &mut |rust| run_mop(&op, rust), &side_state);
        }
        eprintln!("MIDI: {n} steps identical");

        clear_midi(&mut midi);
        clear_midi(&mut ref_midi);
        TEST_MIDI = None;
        for p in pattern.iter_mut().take(4) {
            if !p.is_null() {
                free(*p as *mut c_void);
                *p = std::ptr::null_mut();
            }
        }
        freeAllInstr();
        (playMode, songPlaying) = (saved_state.0, saved_state.1);
        copy_into(&mut config, &saved_state.2);
        copy_into(&mut song, &saved_state.3);
        free(editor.audioDevConfigFileLocationU as *mut c_void);
        free(editor.midiConfigFileLocationU as *mut c_void);
        (editor.audioDevConfigFileLocationU, editor.midiConfigFileLocationU) = saved_paths;
        teardown(&mut env, saved_fb);
    }
}

/// The Rust's fix of the C's NULL write: an effect recorded into an empty
/// pattern with multichannel record allocates it and lands in every
/// recorded channel.
#[test]
fn midi_effect_into_empty_pattern() {
    let _g = crate::test_support::lock_globals();
    unsafe {
        let saved = (playMode, bytes(&config).to_vec(), bytes(&song).to_vec(), bytes(&editor).to_vec(), midi.enable);
        playMode = PLAYMODE_RECPATT;
        midi.enable = true;
        config.multiRec = 1;
        config.multiRecChn = [0; 32];
        config.multiRecChn[1] = 1;
        config.multiRecChn[3] = 1;
        song.numChannels = 4;
        editor.channelMuted = [false; MAX_CHANNELS];
        editor.editPattern = 7;
        editor.row = 5;
        let p = &mut pattern[7];
        if !p.is_null() {
            free(*p as *mut c_void);
            *p = std::ptr::null_mut();
        }

        recordMIDIEffect(0x04, 0xA5);

        assert!(!pattern[7].is_null());
        let row = std::slice::from_raw_parts(pattern[7].add(5 * MAX_CHANNELS), 4);
        let got: Vec<(u8, u8)> = row.iter().map(|n| (n.efx, n.efxData)).collect();
        assert_eq!(got, [(0, 0), (4, 0xA5), (0, 0), (4, 0xA5)]);

        free(pattern[7] as *mut c_void);
        pattern[7] = std::ptr::null_mut();
        playMode = saved.0;
        copy_into(&mut config, &saved.1);
        copy_into(&mut song, &saved.2);
        copy_into(&mut editor, &saved.3);
        midi.enable = saved.4;
    }
}

/* ------------------------------------------------------------------------ */

type Callback = unsafe extern "C" fn(*mut c_void, *mut u8, c_int);

/// The fake capture device: its results, the callback it got, its calls.
static mut CAPTURE_OPEN_OK: bool = true;
static mut CAPTURE_HAVE: (c_int, u16) = (48000, 2048);
static mut CAPTURE_CALLBACK: Option<Callback> = None;
static mut CAPTURE_LOG: Vec<String> = Vec::new();

unsafe fn fake_open(device: *const c_char, want: *const SdlAudioSpec, have: *mut SdlAudioSpec) -> u32 {
    let w = &*want;
    CAPTURE_LOG.push(format!(
        "open {:?} freq={} format={:x} ch={} samples={} cb={}",
        cstr(device),
        w.freq,
        w.format,
        w.channels,
        w.samples,
        w.callback.is_some()
    ));
    CAPTURE_CALLBACK = w.callback;
    if !CAPTURE_OPEN_OK {
        return 0;
    }
    *have = std::ptr::read(want);
    (*have).freq = CAPTURE_HAVE.0;
    (*have).samples = CAPTURE_HAVE.1;
    7
}

unsafe fn fake_close(dev: u32) {
    CAPTURE_LOG.push(format!("close {dev}"));
}

unsafe fn fake_pause(dev: u32, on: c_int) {
    CAPTURE_LOG.push(format!("pause {dev} {on}"));
}

/// One sampling session's settings.
#[derive(Clone, Debug)]
struct Session {
    seed: u64,
    cur_instr: u8,
    cur_smp: u8,
    instr_exists: bool,
    key: i32,
    input_freq: u8,
    device: u8,
    open_ok: bool,
    have: (c_int, u16),
    /// capture buffers: (length in bytes, updates after it, instrument removed during it)
    chunks: Vec<(c_int, u8, bool)>,
    shown: bool,
}

fn random_session(r: &mut Rng) -> Session {
    let have_samples = [512u16, 1024, 2048, 4096][r.below(4) as usize];
    let chunks = (0..r.below(40))
        .map(|_| {
            let len = match r.below(12) {
                0 => -(r.below(100) as c_int),
                1 => (have_samples as c_int) * 4 + 4 + r.below(64) as c_int,
                2 => r.below(16) as c_int,
                _ => (r.below(have_samples as u64 + 1) as c_int) * if r.chance(2) { 4 } else { 2 } + r.below(4) as c_int,
            };
            (len, r.below(3) as u8, r.chance(25))
        })
        .collect();
    Session {
        seed: r.next(),
        cur_instr: if r.chance(15) { 0 } else { 1 + r.below(4) as u8 },
        cur_smp: if r.chance(6) { 15 } else { r.below(16) as u8 },
        instr_exists: !r.chance(5),
        key: [SDLK_ESCAPE, b'm' as i32, b's' as i32, b'c' as i32, SDLK_RETURN][r.below(5) as usize],
        input_freq: [2u8, 4, 8, 0][r.below(4) as usize],
        device: r.below(4) as u8,
        open_ok: !r.chance(6),
        have: ([44100, 48000, 96000, 22050][r.below(4) as usize], have_samples),
        chunks,
        shown: r.chance(2),
    }
}

/// What a session looks like at one point.
#[derive(PartialEq)]
struct Frame {
    dump: String,
    fb: Vec<u32>,
    editor: Vec<u8>,
    mouse: Vec<u8>,
    samples: Vec<(String, Vec<u8>)>,
}

unsafe fn sample_state(s: &Sample) -> (String, Vec<u8>) {
    // (field by field: the struct's padding isn't comparable)
    let h = format!(
        "name={:?} fixed={} ft={} rel={} vol={} flags={} pan={} len={} loop={},{} taps8={:?} taps16={:?} fixedSmp={:?} fixedPos={} data={}",
        CStr::from_ptr(s.name.as_ptr()),
        s.isFixed,
        s.finetune,
        s.relativeNote,
        s.volume,
        s.flags,
        s.panning,
        s.length,
        s.loopStart,
        s.loopLength,
        s.leftEdgeTapSamples8,
        s.leftEdgeTapSamples16,
        s.fixedSmp,
        s.fixedPos,
        !s.dataPtr.is_null()
    );
    let n = (s.length.max(0) as usize) << ((s.flags & SAMPLE_16BIT != 0) as usize);
    let data = if s.dataPtr.is_null() { Vec::new() } else { std::slice::from_raw_parts(s.dataPtr as *const u8, n).to_vec() };
    (h, data)
}

unsafe fn frame(rust: bool, fb: &[u32]) -> Frame {
    let dump = if rust { crate::ft2_sampling::test_dump() } else { CStr::from_ptr(ref_samplingDump()).to_string_lossy().into_owned() };
    let ins = instr[editor.curInstr as usize];
    let samples = if ins.is_null() { Vec::new() } else { (*ins).smp.iter().map(|s| sample_state(s)).collect() };
    Frame { dump, fb: fb.to_vec(), editor: bytes(&editor).to_vec(), mouse: bytes(&mouse).to_vec(), samples }
}

/// The same instruments, screen and settings for both sides.
unsafe fn baseline(ses: &Session, fb: &mut [u32]) {
    let mut r = Rng(ses.seed | 1);
    freeAllInstr();
    for i in 1..=4i16 {
        if i as u8 == ses.cur_instr && !ses.instr_exists {
            continue;
        }
        assert!(allocateInstr(i));
        for s in (*instr[i as usize]).smp.iter_mut().take(16) {
            if r.chance(3) {
                let is16 = r.chance(2);
                let len = 1 + r.below(3000) as i32;
                assert!(allocateSmpData(s, len, is16));
                s.length = len;
                s.flags = if is16 { SAMPLE_16BIT } else { 0 } | r.below(3) as u8;
                s.loopStart = r.below(len as u64) as i32;
                s.loopLength = r.below((len - s.loopStart) as u64 + 1) as i32;
                let n = (len as usize) << is16 as usize;
                // (fixSample() saves points past the end: no uninitialized padding)
                const MAX_TAPS: usize = crate::mixer::ft2_mix::MAX_TAPS;
                const SAMPLE_PAD_LENGTH: usize = ((MAX_TAPS / 2 - 1) * 2 + 1) + (MAX_TAPS / 2) * 2;
                std::ptr::write_bytes(s.origDataPtr, 0, n + SAMPLE_PAD_LENGTH);
                for b in std::slice::from_raw_parts_mut(s.dataPtr as *mut u8, n) {
                    *b = r.next() as u8;
                }
                fixSample(s);
            }
        }
    }
    editor.curInstr = ses.cur_instr;
    editor.curSmp = ses.cur_smp;
    editor.samplingAudioFlag = false;
    config.audioInputFreq = ses.input_freq;
    free_str(&mut audio.currInputDevice);
    audio.currInputDevice = match ses.device {
        0 => std::ptr::null_mut(),
        1 => strdup(c"(Default Audio Device)".as_ptr()),
        _ => strdup(c"USB Audio CODEC".as_ptr()),
    };
    crate::test_support::zero_ui();
    ui.sampleEditorShown = ses.shown;
    std::ptr::write_bytes(&mut mouse, 0, 1);
    mouse.lastUsedObjectID = OBJECT_ID_NONE;
    for (i, px) in fb.iter_mut().enumerate() {
        *px = (((i % PAL_NUM) as u32) << 24) | (i as u32 & 0xFFFFFF);
    }
    updateSampleEditorSample(); // (the sample editor must let go of the freed samples)
    POLL_KEY = ses.key;
    CAPTURE_OPEN_OK = ses.open_ok;
    CAPTURE_HAVE = ses.have;
    CAPTURE_CALLBACK = None;
    CAPTURE_LOG.clear();
}

/// Runs a session on one side: every frame, plus the capture device's calls.
unsafe fn run_session(ses: &Session, rust: bool, fb: &mut Vec<u32>) -> (Vec<Frame>, Vec<String>) {
    baseline(ses, fb);
    if !rust {
        ref_samplingClearPointers();
    }
    let mut frames = Vec::new();
    if rust { startSampling() } else { ref_startSampling() }
    frames.push(frame(rust, fb));

    if editor.samplingAudioFlag {
        let mut r = Rng(ses.seed ^ 0x5A5A);
        let cb = CAPTURE_CALLBACK.expect("no capture callback");
        for &(len, updates, remove) in &ses.chunks {
            let mut buf: Vec<u8> = (0..len.max(0) as usize).map(|_| r.next() as u8).collect();
            let removed = remove.then(|| std::mem::replace(&mut instr[editor.curInstr as usize], std::ptr::null_mut()));
            cb(std::ptr::null_mut(), buf.as_mut_ptr(), len);
            if let Some(p) = removed {
                instr[editor.curInstr as usize] = p;
            }
            for _ in 0..updates {
                if editor.samplingAudioFlag {
                    if rust { handleSamplingUpdates() } else { ref_handleSamplingUpdates() }
                    frames.push(frame(rust, fb));
                }
            }
        }
        if editor.samplingAudioFlag {
            if rust { stopSampling() } else { ref_stopSampling() }
            frames.push(frame(rust, fb));
        }
    }
    (frames, std::mem::take(&mut CAPTURE_LOG))
}

#[test]
fn sampling_matches_c() {
    let _g = crate::test_support::lock_globals();
    let n = steps("FT2_TEST_SAMPLING_SESSIONS", 300);
    let mut r = Rng(0x5A3B_11E5);
    let mut env = new_env("sampling");

    unsafe {
        let saved_fb = video.frameBuffer;
        let saved_paths = (editor.audioDevConfigFileLocationU, editor.midiConfigFileLocationU);
        let saved_in = cstr(audio.currInputDevice);
        setup(&mut env);
        ensure_replayer(); // (the placeholder instrument the sample editor falls back to)
        TEST_CAPTURE = Some(TestCapture { open: fake_open, close: fake_close, pause: fake_pause });

        let (mut frames, mut mono, mut stereo, mut previews) = (0, 0, 0, 0);
        for s in 0..n {
            let ses = random_session(&mut r);
            if std::env::var("FT2_TEST_VERBOSE").is_ok() {
                eprintln!("session {s}: {ses:?}");
            }
            let c = run_session(&ses, false, &mut env.fb);
            let rs = run_session(&ses, true, &mut env.fb);
            let ctx = format!("session {s} ({ses:?})");
            assert_eq!(c.1, rs.1, "{ctx}: capture device calls differ");
            assert_eq!(c.0.len(), rs.0.len(), "{ctx}: number of frames differs");
            for (i, (a, b)) in c.0.iter().zip(&rs.0).enumerate() {
                assert_eq!(a.dump, b.dump, "{ctx}, frame {i}: sampling state differs");
                if a.fb != b.fb {
                    let k = (0..FB_LEN).find(|&k| a.fb[k] != b.fb[k]).unwrap();
                    panic!("{ctx}, frame {i}: framebuffer differs at ({}, {})", k % SCREEN_W, k / SCREEN_W);
                }
                assert!(a.editor == b.editor, "{ctx}, frame {i}: editor differs");
                assert!(a.mouse == b.mouse, "{ctx}, frame {i}: mouse differs");
                assert_eq!(a.samples.len(), b.samples.len(), "{ctx}, frame {i}: instrument differs");
                for (k, (x, y)) in a.samples.iter().zip(&b.samples).enumerate() {
                    assert_eq!(x.0, y.0, "{ctx}, frame {i}: sample {k} differs");
                    assert!(x.1 == y.1, "{ctx}, frame {i}: sample {k} data differs");
                }
            }
            frames += c.0.len();
            let field = |f: &Frame, k: &str| f.dump.split(' ').find(|w| w.starts_with(k)).map(str::to_owned);
            if c.0.len() > 1 {
                if field(&c.0[0], "stereo=") == Some("stereo=1".into()) {
                    stereo += 1;
                } else {
                    mono += 1;
                }
            }
            previews += c.0.windows(2).filter(|w| field(&w[0], "curbuf=") != field(&w[1], "curbuf=")).count();
        }
        eprintln!("sampling: {n} sessions ({mono} mono and {stereo} stereo recordings, {previews} preview redraws), {frames} frames identical");

        TEST_CAPTURE = None;
        freeAllInstr();
        free_str(&mut audio.currInputDevice);
        audio.currInputDevice = dup(&saved_in);
        free(editor.audioDevConfigFileLocationU as *mut c_void);
        free(editor.midiConfigFileLocationU as *mut c_void);
        (editor.audioDevConfigFileLocationU, editor.midiConfigFileLocationU) = saved_paths;
        teardown(&mut env, saved_fb);
    }
}
