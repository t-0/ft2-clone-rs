//! Differential test: the Rust scopes against the original C scopes.
//! Only built when FT2_REF_DIR holds the pre-port scope sources (see
//! `build_c_reference` in build.rs and PORTING.md).
//!
//! Both sides get the same random channel triggers (as from the sync queue),
//! scope-thread updates, drawing (every interpolation mode, dots and lines,
//! muted/recording channels, channel numbers), mouse clicks on the scopes,
//! and position queries. After each step the scope states, `lastChInstr`,
//! the editor/config/channel state the scopes touch and every framebuffer
//! pixel must be identical.

#![allow(static_mut_refs, non_upper_case_globals, non_snake_case)]

use std::ptr::addr_of_mut;
use crate::ft2_config::config;

use super::ft2_scopes::*;
use crate::ft2_audio::{audio, ChSyncData};
use crate::ft2_replayer::*;
use crate::ft2_structs::{editor, ui};
use crate::mixer::ft2_mix::MAX_TAPS;

const FB_LEN: usize = 632 * 400;
const PAL_NUM: u8 = 21;

/// `scope_t` as the original C laid it out
#[repr(C)]
#[derive(Clone, Copy)]
struct CScope {
    active: bool,
    base8: *const i8,
    base16: *const i16,
    wasCleared: bool,
    sample16Bit: bool,
    samplingBackwards: bool,
    hasLooped: bool,
    loopType: u8,
    volume: i32,
    loopStart: i32,
    loopLength: i32,
    loopEnd: i32,
    sampleEnd: i32,
    position: i32,
    drawDelta: u64,
    delta: u64,
    positionFrac: u64,
    leftEdgeTaps8: *const i8,
    leftEdgeTaps16: *const i16,
}

extern "C" {
    fn ref_updateScopesHook();
    fn ref_scopeArray() -> *mut CScope;
    static mut ref_lastChInstr: [LastChInstr; MAX_CHANNELS];
    fn ref_getSamplePositionFromScopes(ch: u8) -> i32;
    fn ref_stopAllScopes();
    fn ref_refreshScopes();
    fn ref_testScopesMouseDown() -> bool;
    fn ref_drawScopes();
    fn ref_drawScopeFramework();
    fn ref_handleScopesFromChQueue(chSyncData: *mut ChSyncData, scopeUpdateStatus: *mut u8);

    fn loadBMPs() -> bool;
    fn ft2_testSetFrameBuffer(fb: *mut u32);
    fn ft2_testSetPaletteColor(idx: u8, color: u32);
    fn ft2_testSetMouse(x: i32, y: i32, left: bool, right: bool);
    fn ft2_testSetPtnChnNumbers(on: bool);
}

const LINED_SCOPES: u8 = 128;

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
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

fn same(a: &Scope, b: &CScope) -> bool {
    a.active == b.active
        && a.base8 == b.base8
        && a.base16 == b.base16
        && a.wasCleared == b.wasCleared
        && a.sample16Bit == b.sample16Bit
        && a.samplingBackwards == b.samplingBackwards
        && a.hasLooped == b.hasLooped
        && a.loopType == b.loopType
        && a.volume == b.volume
        && a.loopStart == b.loopStart
        && a.loopLength == b.loopLength
        && a.loopEnd == b.loopEnd
        && a.sampleEnd == b.sampleEnd
        && a.position == b.position
        && a.drawDelta == b.drawDelta
        && a.delta == b.delta
        && a.positionFrac == b.positionFrac
        && a.leftEdgeTaps8 == b.leftEdgeTaps8
        && a.leftEdgeTaps16 == b.leftEdgeTaps16
}

unsafe fn compare_state(tag: &str) {
    let ours = scope_states();
    let theirs = std::slice::from_raw_parts(ref_scopeArray(), MAX_CHANNELS);
    for i in 0..MAX_CHANNELS {
        assert!(same(&ours[i], &theirs[i]), "{tag}: scope {i} state differs");
        assert_eq!(
            (lastChInstr[i].smpNum, lastChInstr[i].instrNum),
            (ref_lastChInstr[i].smpNum, ref_lastChInstr[i].instrNum),
            "{tag}: lastChInstr[{i}] differs"
        );
    }
}

fn compare_fb(tag: &str, a: &[u32], b: &[u32]) {
    if let Some(i) = (0..a.len()).find(|&i| a[i] != b[i]) {
        panic!("{tag}: pixel ({}, {}) differs: {:#x} vs C {:#x}", i % 632, i / 632, a[i], b[i]);
    }
}

/// State the mouse handler touches.
#[derive(PartialEq, Debug)]
struct UiState {
    muted: Vec<bool>,
    multi_rec: Vec<u8>,
    channels: Vec<u8>,
}

unsafe fn ui_state() -> UiState {
    UiState {
        muted: editor.channelMuted.to_vec(),
        multi_rec: (0..MAX_CHANNELS as i32).map(|i| config.multiRecChn[(i) as usize]).collect(),
        channels: std::slice::from_raw_parts(addr_of_mut!(channel) as *const u8, std::mem::size_of::<[Channel; MAX_CHANNELS]>()).to_vec(),
    }
}

unsafe fn set_ui_state(s: &UiState) {
    editor.channelMuted.copy_from_slice(&s.muted);
    for (i, v) in s.multi_rec.iter().enumerate() {
        config.multiRecChn[(i as i32) as usize] = *v;
    }
    std::ptr::copy_nonoverlapping(s.channels.as_ptr(), addr_of_mut!(channel) as *mut u8, s.channels.len());
}

#[test]
fn scopes_match_c() {
    let _g = crate::test_support::lock_globals();
    let mut rng = Rng(0x5C0BE5);

    // sample data with padding on both sides (interpolation taps)
    let data8: Vec<i8> = (0..20000).map(|_| rng.next() as i8).collect();
    let data16: Vec<i16> = (0..20000).map(|_| rng.next() as i16).collect();
    let mut instruments: Vec<Box<Instr>> = Vec::new();

    let mut fb_a = vec![0u32; FB_LEN];
    let mut fb_b = vec![0u32; FB_LEN];
    let mut steps = 0;
    let mut clicks = 0;
    let mut drawn = [[0usize; 6]; 2];

    unsafe {
        assert!(loadBMPs());
        for i in 0..PAL_NUM {
            ft2_testSetPaletteColor(i, 0x10_0000 * (i as u32 + 1) + 0x1234);
        }
        calcMiscReplayerVars();
        calcReplayerVars(FT2_REF_AUDIO_RATE, 48000);
        audio.locked = false;
        ui.scopesShown = true;
        // the same start for both (other tests leave the Rust copy changed)
        std::ptr::copy_nonoverlapping(std::ptr::addr_of!(ref_lastChInstr), std::ptr::addr_of_mut!(lastChInstr), 1);

        for i in 1..=8 {
            let mut ins: Box<Instr> = Box::new(std::mem::zeroed());
            for s in ins.smp.iter_mut() {
                let is16 = rng.chance(50);
                s.length = 1 + rng.below(15000) as i32;
                s.loopStart = rng.below(s.length as u64) as i32;
                s.loopLength = if rng.chance(15) { 1 + rng.below(2) as i32 } else { rng.below((s.length - s.loopStart) as u64 + 1) as i32 };
                s.flags = rng.below(3) as u8 | if is16 { SAMPLE_16BIT } else { 0 };
                s.dataPtr = if is16 { data16.as_ptr().add(64) as *mut i8 } else { data8.as_ptr().add(64) as *mut i8 };
                if rng.chance(5) {
                    s.dataPtr = std::ptr::null_mut();
                }
                for t in 0..MAX_TAPS * 2 {
                    s.leftEdgeTapSamples8[t] = rng.next() as i8;
                    s.leftEdgeTapSamples16[t] = rng.next() as i16;
                }
            }
            instr[i] = &mut *ins;
            instruments.push(ins);
        }

        for round in 0..400 {
            song.numChannels = 2 * (1 + rng.below(16) as i32);
            audio.linearPeriodsFlag = rng.chance(50);
            calcReplayerVars(FT2_REF_AUDIO_RATE, 48000);

            for _ in 0..25 {
                steps += 1;
                let tag = format!("round {round}");

                // channel updates from the sync queue
                let mut ch: ChSyncData = std::mem::zeroed();
                let mut status = [0u8; MAX_CHANNELS];
                for i in 0..MAX_CHANNELS {
                    if rng.chance(30) {
                        status[i] = rng.below(32) as u8;
                    }
                    let c = &mut ch.channels[i];
                    c.scopeVolume = if rng.chance(10) { 0 } else { rng.below(32769) as u16 };
                    c.period = rng.below(8000) as u16;
                    c.instrNum = if rng.chance(10) { 9 + rng.below(3) as u8 } else { rng.below(9) as u8 };
                    c.smpNum = rng.below(16) as u8;
                    c.smpStartPos = if rng.chance(80) { 0 } else { rng.below(16000) as i32 };
                }
                editor.curInstr = rng.below(9) as u8;
                editor.curSmp = rng.below(16) as u8;

                editor.curSmpChannel = 200;
                handleScopesFromChQueue(&mut ch, status.as_mut_ptr());
                let cur_rust = editor.curSmpChannel;
                editor.curSmpChannel = 200;
                ref_handleScopesFromChQueue(&mut ch, status.as_mut_ptr());
                assert_eq!(cur_rust, editor.curSmpChannel, "{tag}: curSmpChannel");
                compare_state(&format!("{tag} trigger"));

                // scope thread ticks
                for _ in 0..rng.below(4) {
                    super::ft2_scopes::update_scopes();
                    ref_updateScopesHook();
                }
                compare_state(&format!("{tag} update"));

                // positions (sample editor line)
                for c in 0..MAX_CHANNELS as u8 {
                    assert_eq!(getSamplePositionFromScopes(c), ref_getSamplePositionFromScopes(c), "{tag}: position ch {c}");
                }

                // draw with random settings
                let interp = rng.below(6) as u8;
                config.interpolation = interp;
                let flags = config.specialFlags & !LINED_SCOPES;
                config.specialFlags = flags | if rng.chance(50) { LINED_SCOPES } else { 0 };
                ft2_testSetPtnChnNumbers(rng.chance(30));
                for i in 0..MAX_CHANNELS {
                    editor.channelMuted[i] = rng.chance(10);
                    config.multiRecChn[(i as i32) as usize] = rng.chance(20) as u8;
                }
                if rng.chance(10) {
                    refreshScopes();
                    ref_refreshScopes();
                }

                let saved = scope_states();
                fb_a.fill(0);
                fb_b.fill(0);
                ft2_testSetFrameBuffer(fb_a.as_mut_ptr());
                drawScopes();
                ft2_testSetFrameBuffer(fb_b.as_mut_ptr());
                ref_drawScopes();
                compare_fb(&format!("{tag} drawScopes"), &fb_a, &fb_b);
                // waveform pixels (PAL_PATTEXT color) drawn, by (lined, interpolation)
                let wave = 0x10_0000 * 2 + 0x1234;
                let lined = config.specialFlags & LINED_SCOPES != 0;
                drawn[lined as usize][interp as usize] += fb_a.iter().filter(|&&p| p == wave).count();
                compare_state(&format!("{tag} after draw"));
                let _ = saved;

                if rng.chance(10) {
                    fb_a.fill(0);
                    fb_b.fill(0);
                    ft2_testSetFrameBuffer(fb_a.as_mut_ptr());
                    drawScopeFramework();
                    ft2_testSetFrameBuffer(fb_b.as_mut_ptr());
                    ref_drawScopeFramework();
                    compare_fb(&format!("{tag} drawScopeFramework"), &fb_a, &fb_b);
                    compare_state(&format!("{tag} after framework"));
                }

                // click somewhere around the scopes
                if rng.chance(30) {
                    clicks += 1;
                    let (x, y) = (rng.below(300) as i32, 90 + rng.below(85) as i32);
                    let (l, r) = match rng.below(3) {
                        0 => (true, false),
                        1 => (false, true),
                        _ => (true, true),
                    };
                    ft2_testSetMouse(x, y, l, r);

                    let before = ui_state();
                    let scopes_before = scope_states();
                    fb_a.fill(0);
                    fb_b.fill(0);

                    ft2_testSetFrameBuffer(fb_a.as_mut_ptr());
                    let ret_rust = testScopesMouseDown();
                    let after_rust = ui_state();
                    let scopes_rust = scope_states();

                    set_ui_state(&before);
                    set_scope_states(&scopes_before);
                    ft2_testSetFrameBuffer(fb_b.as_mut_ptr());
                    let ret_c = ref_testScopesMouseDown();
                    let after_c = ui_state();

                    assert_eq!(ret_rust, ret_c, "{tag}: click ({x},{y}) return");
                    assert!(after_rust == after_c, "{tag}: click ({x},{y}) {l}/{r}: state differs");
                    compare_fb(&format!("{tag} click"), &fb_a, &fb_b);
                    // (Rust scope wasCleared flags vs C's)
                    let theirs = std::slice::from_raw_parts(ref_scopeArray(), MAX_CHANNELS);
                    for i in 0..MAX_CHANNELS {
                        assert_eq!(scopes_rust[i].wasCleared, theirs[i].wasCleared, "{tag}: click wasCleared {i}");
                    }
                    set_scope_states(&scopes_rust);
                    audio.locked = false;
                }

                if rng.chance(3) {
                    stopAllScopes();
                    ref_stopAllScopes();
                    compare_state(&format!("{tag} stop"));
                }
            }
        }

        ft2_testSetFrameBuffer(std::ptr::null_mut());
        for i in 1..=8 {
            instr[i] = std::ptr::null_mut();
        }
        stopAllScopes();
        ref_stopAllScopes();
        channel = std::mem::zeroed();
        editor.channelMuted = [false; MAX_CHANNELS];
    }
    drop(instruments);
    println!("waveform pixels drawn [dots, lines] x interpolation 0..5: {drawn:?}");
    assert!(drawn.iter().flatten().all(|&n| n > 10_000), "every mode should have drawn waveforms");
    println!("scopes: {steps} steps ({clicks} clicks): scope state and framebuffer identical to C after every one");
}
