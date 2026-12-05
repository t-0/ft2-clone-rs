//! Differential test: configuration against the original C (`ft2_config.c`).
//! The original is compiled to work on the real (Rust-owned) `config`
//! through `ref_configPtr` (see build.rs), so both sides read and write the
//! same globals: each operation runs on the C, the shared state is saved and
//! restored, then the Rust runs from the same starting point and the results
//! are compared.
//!
//! - loading 1,000 random configs (mutated defaults, extreme values) from a buffer
//! - FT2.CFG files: random sizes, IDs and contents through loadConfig(), and
//!   saveConfig() output, byte for byte
//! - the config screen: showing the audio, layout and miscellaneous screens
//!   and random widget callbacks (those that don't reopen the audio device,
//!   resize the window, create OS cursors or open a dialog); framebuffer,
//!   config, widgets, ui and audio state must match
//!
//! Only built when FT2_REF_DIR holds the pre-port copy.

#![allow(static_mut_refs, non_upper_case_globals, non_snake_case)]

use std::mem::{offset_of, size_of};

use super::*;
use crate::ft2_audio::Audio;
use crate::ft2_bmp::loadBMPs;
use crate::ft2_draw::{SCREEN_H, SCREEN_W};
use crate::ft2_structs::Ui;
use crate::ft2_video::{setupSprites, PAL_NUM};
use crate::widgets::checkboxes::checkBoxes;
use crate::widgets::pushbuttons::pushButtons;
use crate::widgets::radiobuttons::radioButtons;
use crate::widgets::scrollbars::{initializeScrollBars, scrollBars};
use crate::widgets::textboxes::{setupInitialTextBoxPointers, textBoxes};

const FB_LEN: usize = SCREEN_W * SCREEN_H;

extern "C" {
    static mut ref_configPtr: *mut Config;
    fn ref_loadConfigFromBufferHook(buf: *const u8, defaults: bool);
    fn ref_loadConfig(showErrorFlag: bool) -> bool;
    fn ref_saveConfig(showErrorFlag: bool) -> bool;
    fn ref_showConfigScreen();
    fn ref_hideConfigScreen();
    fn updatePattFontPtrs();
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

fn bytes_of<T>(v: &T) -> Vec<u8> {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, size_of::<T>()).to_vec() }
}

unsafe fn write_bytes_to<T>(v: &mut T, b: &[u8]) {
    std::ptr::copy_nonoverlapping(b.as_ptr(), v as *mut T as *mut u8, size_of::<T>());
}

/// Everything config code touches, as raw bytes.
#[derive(Clone, PartialEq)]
struct State {
    fb: Vec<u32>,
    config: Vec<u8>,
    pal: Vec<u8>,
    palette: Vec<u32>,
    ui: Vec<u8>,
    audio: Vec<u8>,
    push: Vec<u8>,
    radio: Vec<u8>,
    check: Vec<u8>,
    scroll: Vec<u8>,
    text: Vec<u8>,
    cursor_object: i8,
    midi: bool,
}

unsafe fn save(fb: &[u32]) -> State {
    State {
        fb: fb.to_vec(),
        config: config_bytes().to_vec(),
        pal: bytes_of(&palTable),
        palette: video.palette.to_vec(),
        ui: bytes_of(&ui),
        audio: bytes_of(&audio),
        push: bytes_of(&pushButtons),
        radio: bytes_of(&radioButtons),
        check: bytes_of(&checkBoxes),
        scroll: bytes_of(&scrollBars),
        text: bytes_of(&textBoxes),
        cursor_object: cursor.object,
        midi: crate::ft2_midi::midi.enable,
    }
}

unsafe fn restore(s: &State, fb: &mut [u32]) {
    fb.copy_from_slice(&s.fb);
    config_bytes().copy_from_slice(&s.config);
    write_bytes_to(&mut palTable, &s.pal);
    video.palette.copy_from_slice(&s.palette);
    write_bytes_to::<Ui>(&mut ui, &s.ui);
    write_bytes_to::<Audio>(&mut audio, &s.audio);
    write_bytes_to(&mut pushButtons, &s.push);
    write_bytes_to(&mut radioButtons, &s.radio);
    write_bytes_to(&mut checkBoxes, &s.check);
    write_bytes_to(&mut scrollBars, &s.scroll);
    write_bytes_to(&mut textBoxes, &s.text);
    cursor.object = s.cursor_object;
    if crate::ft2_midi::midi.enable != s.midi {
        crate::ft2_midi::midi.enable = s.midi;
    }
}

fn first_difference(a: &State, b: &State) -> String {
    let fields: [(&str, bool); 13] = [
        ("framebuffer", a.fb != b.fb),
        ("config", a.config != b.config),
        ("palTable", a.pal != b.pal),
        ("video.palette", a.palette != b.palette),
        ("ui", a.ui != b.ui),
        ("audio", a.audio != b.audio),
        ("push buttons", a.push != b.push),
        ("radio buttons", a.radio != b.radio),
        ("check boxes", a.check != b.check),
        ("scroll bars", a.scroll != b.scroll),
        ("text boxes", a.text != b.text),
        ("cursor.object", a.cursor_object != b.cursor_object),
        ("midi.enable", a.midi != b.midi),
    ];
    let mut s: Vec<&str> = fields.iter().filter(|f| f.1).map(|f| f.0).collect();
    if a.config != b.config {
        if let Some(i) = (0..a.config.len()).find(|&i| a.config[i] != b.config[i]) {
            s.push(Box::leak(format!("(config byte {i}: Rust {} C {})", a.config[i], b.config[i]).into_boxed_str()));
        }
    }
    s.join(", ")
}

/// Runs `op` on the C (`false`) and the Rust (`true`) from the same state.
unsafe fn both(ctx: &str, fb: &mut [u32], mut op: impl FnMut(bool) -> i64) {
    let before = save(fb);
    let rc = op(false);
    let c = save(fb);
    restore(&before, fb);
    let rr = op(true);
    let r = save(fb);
    assert_eq!(rr, rc, "{ctx}: result differs");
    assert!(r == c, "{ctx}: differs in {}", first_difference(&r, &c));
}

// ---------------------------------------------------------------------------

/// A random FT2.CFG body: the defaults with random bytes, sometimes extreme values.
fn random_config(r: &mut Rng) -> [u8; CONFIG_FILE_SIZE] {
    let mut b = defConfigData;
    match r.below(4) {
        0 => {
            for x in b.iter_mut() {
                *x = r.next() as u8;
            }
        }
        _ => {
            for _ in 0..r.below(60) {
                let i = r.below(CONFIG_FILE_SIZE as u64) as usize;
                b[i] = match r.below(4) {
                    0 => 0,
                    1 => 0xFF,
                    _ => r.next() as u8,
                };
            }
        }
    }
    // Keep user palette entries 1..15 in range: the C only clamps entry 0
    // (C_BUGS.md); that difference is checked separately.
    let pal = offset_of!(Config, userPal);
    for k in 3..48 {
        b[pal + k] &= 63;
    }
    b
}

/// A temp file path as a malloc'd UNICHAR string (as editor's paths are).
unsafe fn temp_path(name: &str) -> (*mut Unichar, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("ft2cfgtest-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    (malloc_unichar(&p), p)
}

unsafe fn setup(fb: &mut [u32]) {
    assert!(loadBMPs());
    assert!(setupSprites());
    video.frameBuffer = fb.as_mut_ptr();
    ref_configPtr = std::ptr::addr_of_mut!(config);
    crate::test_support::zero_ui();
    audio.dev = 0; // (no audio device: loading must not reopen one)
    audio.freq = 48000;
    ui.extendedPatternEditor = false;
    initializeScrollBars();
    setupInitialTextBoxPointers();
    configBuffer = defConfigData;
    loadConfigFromBuffer(true);
    updatePattFontPtrs();
}

#[test]
fn config_matches_c() {
    let _g = crate::test_support::lock_globals();
    let mut r = Rng(0xC0F1_6CF6);
    let mut fb = vec![0u32; FB_LEN];

    unsafe {
        let saved_fb = video.frameBuffer;
        let saved_config = config_bytes().to_vec();
        let saved_paths = (editor.configFileLocationU, editor.audioDevConfigFileLocationU, editor.midiConfigFileLocationU);
        setup(&mut fb);
        for i in 0..FB_LEN {
            fb[i] = ((r.below(PAL_NUM as u64) as u32) << 24) | (r.next() as u32 & 0xFFFFFF);
        }

        // --- loading from a buffer
        for n in 0..1000 {
            let buf = random_config(&mut r);
            let defaults = r.below(4) == 0;
            both(&format!("load {n}"), &mut fb, |rust| {
                if rust {
                    configBuffer = buf;
                    loadConfigFromBuffer(defaults);
                } else {
                    ref_loadConfigFromBufferHook(buf.as_ptr(), defaults);
                }
                0
            });
        }

        // the fixed C bug: user palette entries 1..15 are clamped too
        let mut buf = defConfigData;
        buf[offset_of!(Config, userPal) + 5 * 3] = 200;
        configBuffer = buf;
        loadConfigFromBuffer(false);
        assert_eq!({ config.userPal }[5].r, 63, "user palette entry 5 not clamped");

        // --- FT2.CFG files
        let (cfg_c, cfg_c_path) = temp_path("FT2-c.CFG");
        let (cfg_r, cfg_r_path) = temp_path("FT2-r.CFG");
        let (audiodev, _) = temp_path("audiodev.ini");
        let (mididev, _) = temp_path("mididev.ini");
        editor.audioDevConfigFileLocationU = audiodev;
        editor.midiConfigFileLocationU = mididev;
        let mut saves = 0;
        for n in 0..300 {
            // a file: mostly valid (encrypted, sizes 1732..1736), sometimes not
            let mut body = random_config(&mut r).to_vec();
            if r.below(5) != 0 {
                body[..35].copy_from_slice(CFG_ID_STR);
            }
            let mut enc: [u8; CONFIG_FILE_SIZE] = body.clone().try_into().unwrap();
            xorConfigBuffer(&mut enc);
            let len = match r.below(6) {
                0 => r.below(1800) as usize,
                1 => 1732 + r.below(4) as usize,
                _ => CONFIG_FILE_SIZE,
            };
            let mut data = enc.to_vec();
            data.resize(len, r.next() as u8);
            std::fs::write(&cfg_c_path, &data).unwrap();

            // (both sides allocate these; don't restore freed pointers)
            let reset_devices = || {
                audio.currOutputDevice = std::ptr::null_mut();
                audio.currInputDevice = std::ptr::null_mut();
            };
            both(&format!("loadConfig {n} ({len} bytes)"), &mut fb, |rust| {
                reset_devices();
                editor.configFileLocationU = cfg_c;
                let ok = if rust { loadConfig(false) } else { ref_loadConfig(false) };
                reset_devices();
                ok as i64
            });

            // save on each side to its own file: same bytes
            let before = save(&fb);
            editor.configFileLocationU = cfg_c;
            let ok_c = ref_saveConfig(false);
            let c_state = save(&fb);
            restore(&before, &mut fb);
            editor.configFileLocationU = cfg_r;
            let ok_r = saveConfig(false);
            assert_eq!(ok_r, ok_c, "save {n}: result differs");
            assert!(save(&fb) == c_state, "save {n}: state differs");
            let (fc, fr) = (std::fs::read(&cfg_c_path).unwrap(), std::fs::read(&cfg_r_path).unwrap());
            assert!(fc == fr, "save {n}: files differ");
            saves += 1;
        }

        // --- the config screen and its callbacks
        type Cb = unsafe extern "C" fn();
        extern "C" {
            fn ref_rbConfigAudio();
            fn ref_rbConfigLayout();
            fn ref_rbConfigMiscellaneous();
            fn ref_rbConfigAudioIntrpDisabled();
            fn ref_rbConfigAudioIntrpLinear();
            fn ref_rbConfigAudioIntrpQuadratic();
            fn ref_rbConfigAudioIntrpCubic();
            fn ref_rbConfigAudioIntrpSinc8();
            fn ref_rbConfigAudioIntrpSinc16();
            fn ref_rbConfigAudioInput44kHz();
            fn ref_rbConfigAudioInput48kHz();
            fn ref_rbConfigAudioInput96kHz();
            fn ref_rbConfigFreqSlidesAmiga();
            fn ref_rbConfigFreqSlidesLinear();
            fn ref_cbToggleAutoSaveConfig();
            fn ref_cbMorePreciseBPM();
            fn ref_cbConfigVolRamp();
            fn ref_cbConfigPattStretch();
            fn ref_cbConfigHexCount();
            fn ref_cbConfigAccidential();
            fn ref_cbConfigShowZeroes();
            fn ref_cbConfigFramework();
            fn ref_cbConfigLineColors();
            fn ref_cbConfigChanNums();
            fn ref_cbConfigShowVolCol();
            fn ref_rbConfigMouseBusyVogue();
            fn ref_rbConfigMouseBusyMrH();
            fn ref_rbConfigScopeStandard();
            fn ref_rbConfigScopeLined();
            fn ref_rbConfigPatt4Chans();
            fn ref_rbConfigPatt6Chans();
            fn ref_rbConfigPatt8Chans();
            fn ref_rbConfigPatt12Chans();
            fn ref_rbConfigFontCapitals();
            fn ref_rbConfigFontLowerCase();
            fn ref_rbConfigFontFuture();
            fn ref_rbConfigFontBold();
            fn ref_rbFileSortExt();
            fn ref_rbFileSortName();
            fn ref_cbSampCutToBuff();
            fn ref_cbPattCutToBuff();
            fn ref_cbKillNotesAtStop();
            fn ref_cbFileOverwriteWarn();
            fn ref_cbMultiChanRec();
            fn ref_cbMultiChanKeyJazz();
            fn ref_cbMultiChanEdit();
            fn ref_cbRecKeyOff();
            fn ref_cbQuantization();
            fn ref_cbChangePattLenInsDel();
            fn ref_cbAltPatternLayout();
            fn ref_cbMIDIEnable();
            fn ref_cbMIDIRecTransp();
            fn ref_cbMIDIRecAllChn();
            fn ref_cbMIDIRecVelocity();
            fn ref_cbMIDIRecAftert();
            fn ref_cbVsyncOff();
            fn ref_cbFullScreen();
            fn ref_configToggleImportWarning();
            fn ref_configQuantizeUp();
            fn ref_configQuantizeDown();
            fn ref_configMIDIChnUp();
            fn ref_configMIDIChnDown();
            fn ref_configMIDITransUp();
            fn ref_configMIDITransDown();
            fn ref_configMIDISensDown();
            fn ref_configMIDISensUp();
            fn ref_configAmpDown();
            fn ref_configAmpUp();
            fn ref_configMasterVolDown();
            fn ref_configMasterVolUp();
            fn ref_sbAmp(pos: u32);
            fn ref_sbMasterVol(pos: u32);
            fn ref_sbMIDISens(pos: u32);
        }
        let callbacks: [(Cb, Cb); 70] = [
            (rbConfigAudio, ref_rbConfigAudio),
            (rbConfigLayout, ref_rbConfigLayout),
            (rbConfigMiscellaneous, ref_rbConfigMiscellaneous),
            (rbConfigAudioIntrpDisabled, ref_rbConfigAudioIntrpDisabled),
            (rbConfigAudioIntrpLinear, ref_rbConfigAudioIntrpLinear),
            (rbConfigAudioIntrpQuadratic, ref_rbConfigAudioIntrpQuadratic),
            (rbConfigAudioIntrpCubic, ref_rbConfigAudioIntrpCubic),
            (rbConfigAudioIntrpSinc8, ref_rbConfigAudioIntrpSinc8),
            (rbConfigAudioIntrpSinc16, ref_rbConfigAudioIntrpSinc16),
            (rbConfigAudioInput44kHz, ref_rbConfigAudioInput44kHz),
            (rbConfigAudioInput48kHz, ref_rbConfigAudioInput48kHz),
            (rbConfigAudioInput96kHz, ref_rbConfigAudioInput96kHz),
            (rbConfigFreqSlidesAmiga, ref_rbConfigFreqSlidesAmiga),
            (rbConfigFreqSlidesLinear, ref_rbConfigFreqSlidesLinear),
            (cbToggleAutoSaveConfig, ref_cbToggleAutoSaveConfig),
            (cbMorePreciseBPM, ref_cbMorePreciseBPM),
            (cbConfigVolRamp, ref_cbConfigVolRamp),
            (cbConfigPattStretch, ref_cbConfigPattStretch),
            (cbConfigHexCount, ref_cbConfigHexCount),
            (cbConfigAccidential, ref_cbConfigAccidential),
            (cbConfigShowZeroes, ref_cbConfigShowZeroes),
            (cbConfigFramework, ref_cbConfigFramework),
            (cbConfigLineColors, ref_cbConfigLineColors),
            (cbConfigChanNums, ref_cbConfigChanNums),
            (cbConfigShowVolCol, ref_cbConfigShowVolCol),
            (rbConfigMouseBusyVogue, ref_rbConfigMouseBusyVogue),
            (rbConfigMouseBusyMrH, ref_rbConfigMouseBusyMrH),
            (rbConfigScopeStandard, ref_rbConfigScopeStandard),
            (rbConfigScopeLined, ref_rbConfigScopeLined),
            (rbConfigPatt4Chans, ref_rbConfigPatt4Chans),
            (rbConfigPatt6Chans, ref_rbConfigPatt6Chans),
            (rbConfigPatt8Chans, ref_rbConfigPatt8Chans),
            (rbConfigPatt12Chans, ref_rbConfigPatt12Chans),
            (rbConfigFontCapitals, ref_rbConfigFontCapitals),
            (rbConfigFontLowerCase, ref_rbConfigFontLowerCase),
            (rbConfigFontFuture, ref_rbConfigFontFuture),
            (rbConfigFontBold, ref_rbConfigFontBold),
            (rbFileSortExt, ref_rbFileSortExt),
            (rbFileSortName, ref_rbFileSortName),
            (cbSampCutToBuff, ref_cbSampCutToBuff),
            (cbPattCutToBuff, ref_cbPattCutToBuff),
            (cbKillNotesAtStop, ref_cbKillNotesAtStop),
            (cbFileOverwriteWarn, ref_cbFileOverwriteWarn),
            (cbMultiChanRec, ref_cbMultiChanRec),
            (cbMultiChanKeyJazz, ref_cbMultiChanKeyJazz),
            (cbMultiChanEdit, ref_cbMultiChanEdit),
            (cbRecKeyOff, ref_cbRecKeyOff),
            (cbQuantization, ref_cbQuantization),
            (cbChangePattLenInsDel, ref_cbChangePattLenInsDel),
            (cbAltPatternLayout, ref_cbAltPatternLayout),
            (cbMIDIEnable, ref_cbMIDIEnable),
            (cbMIDIRecTransp, ref_cbMIDIRecTransp),
            (cbMIDIRecAllChn, ref_cbMIDIRecAllChn),
            (cbMIDIRecVelocity, ref_cbMIDIRecVelocity),
            (cbMIDIRecAftert, ref_cbMIDIRecAftert),
            (cbVsyncOff, ref_cbVsyncOff),
            (cbFullScreen, ref_cbFullScreen),
            (configToggleImportWarning, ref_configToggleImportWarning),
            (configQuantizeUp, ref_configQuantizeUp),
            (configQuantizeDown, ref_configQuantizeDown),
            (configMIDIChnUp, ref_configMIDIChnUp),
            (configMIDIChnDown, ref_configMIDIChnDown),
            (configMIDITransUp, ref_configMIDITransUp),
            (configMIDITransDown, ref_configMIDITransDown),
            (configMIDISensDown, ref_configMIDISensDown),
            (configMIDISensUp, ref_configMIDISensUp),
            (configAmpDown, ref_configAmpDown),
            (configAmpUp, ref_configAmpUp),
            (configMasterVolDown, ref_configMasterVolDown),
            (configMasterVolUp, ref_configMasterVolUp),
        ];

        // (the "not yet applied" warning would open a modal dialog)
        config.dontShowAgainFlags |= DONT_SHOW_NOT_YET_APPLIED_WARNING_FLAG;
        editor.currConfigScreen = CONFIG_SCREEN_AUDIO;
        let mut calls = 0;
        let (mut max_visible, mut fb_changes) = (0usize, 0usize);
        for step in 0..3000 {
            let fb_before = fb.clone();
            let ctx = format!("screen step {step}");
            match r.below(10) {
                0 => {
                    editor.currConfigScreen = r.below(3) as u8;
                    both(&ctx, &mut fb, |rust| {
                        if rust { showConfigScreen() } else { ref_showConfigScreen() }
                        0
                    });
                }
                1 => both(&ctx, &mut fb, |rust| {
                    if rust { hideConfigScreen() } else { ref_hideConfigScreen() }
                    0
                }),
                2 => {
                    let pos = r.below(300) as u32;
                    let which = r.below(3);
                    both(&ctx, &mut fb, |rust| {
                        match (which, rust) {
                            (0, true) => sbAmp(pos),
                            (0, false) => ref_sbAmp(pos),
                            (1, true) => sbMasterVol(pos),
                            (1, false) => ref_sbMasterVol(pos),
                            (_, true) => sbMIDISens(pos),
                            (_, false) => ref_sbMIDISens(pos),
                        }
                        0
                    });
                }
                _ => {
                    let (rf, cf) = callbacks[r.below(callbacks.len() as u64) as usize];
                    both(&ctx, &mut fb, |rust| {
                        if rust { rf() } else { cf() }
                        0
                    });
                    calls += 1;
                }
            }
            // keep the dialog-free precondition (a callback may toggle it)
            config.dontShowAgainFlags |= DONT_SHOW_NOT_YET_APPLIED_WARNING_FLAG;
            max_visible = max_visible.max(pushButtons.iter().filter(|p| p.visible).count());
            fb_changes += (fb != fb_before) as usize;
        }
        eprintln!(
            "config: 1000 loads, 300 files ({saves} saves), 3000 screen steps ({calls} callbacks; up to \
             {max_visible} buttons visible; {fb_changes} steps changed the screen) identical"
        );

        hideConfigScreen();
        let _ = std::fs::remove_dir_all(cfg_c_path.parent().unwrap());
        (editor.configFileLocationU, editor.audioDevConfigFileLocationU, editor.midiConfigFileLocationU) = saved_paths;
        config_bytes().copy_from_slice(&saved_config);
        video.frameBuffer = saved_fb;
        crate::test_support::zero_ui();
    }
}
