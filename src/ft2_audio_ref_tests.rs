//! Differential test: the Rust audio module against the original
//! `ft2_audio.c`. Only built when FT2_REF_DIR holds the pre-port
//! `ft2_audio.c` (see `build_c_reference` in build.rs and PORTING.md).
//!
//! Both sides get identical channel updates from the (C) replayer state,
//! turn them into voices (`updateVoices`), mix with the shared Rust mixer and
//! dither/convert into an output stream (`mixReplayerTickToBuffer`). Each
//! side keeps its own voices, panning table and dither state, so equal
//! output means equal voice handling.

use std::ffi::c_void;
use crate::ft2_config::config;
use std::ptr::addr_of_mut;

use crate::ft2_audio::*;
use crate::ft2_replayer::*;
use crate::mixer::ft2_mix::MAX_TAPS;
use crate::mixer::ft2_windowed_sinc::setupWindowedSincTables;

extern "C" {
    static mut ref_audio: Audio;
    fn ref_updateVoices();
    fn ref_resetRampVolumes();
    fn ref_mixReplayerTickToBuffer(samplesToMix: u32, stream: *mut c_void, bitDepth: u8);
    fn ref_stopVoice(i: i32);
    fn ref_calcPanningTable();
    fn ref_setAudioAmp(amp: i16, masterVol: i16, bitDepth32Flag: bool);
    fn ref_resetAudioDither();
    fn ref_setMixerBPM(bpm: i32);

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
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
    fn f32(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

const PAD: usize = 64;
const MAX_TICK: usize = 8192;

struct TestSamples {
    samples: Vec<Sample>,
    _data8: Vec<i8>,
    _data16: Vec<i16>,
}

fn make_samples(rng: &mut Rng) -> TestSamples {
    let len = 3000usize;
    let data8: Vec<i8> = (0..len + 2 * PAD).map(|_| rng.next() as i8).collect();
    let data16: Vec<i16> = (0..len + 2 * PAD).map(|_| rng.next() as i16).collect();

    let mut samples = Vec::new();
    for is16 in [false, true] {
        for loop_type in [LOOP_DISABLED, LOOP_FORWARD, LOOP_PINGPONG] {
            for tiny_loop in [false, true] {
                let mut s: Sample = unsafe { std::mem::zeroed() };
                s.length = 1 + rng.below(len as u64 - 1) as i32;
                s.loopStart = rng.below(s.length as u64 / 2) as i32;
                s.loopLength = if tiny_loop { 1 + rng.below(3) as i32 } else { 1 + rng.below((s.length - s.loopStart) as u64) as i32 };
                s.loopLength = s.loopLength.min(s.length - s.loopStart);
                s.flags = loop_type | if is16 { SAMPLE_16BIT } else { 0 };
                s.dataPtr = if is16 {
                    unsafe { data16.as_ptr().add(PAD) as *mut i8 }
                } else {
                    unsafe { data8.as_ptr().add(PAD) as *mut i8 }
                };
                for i in 0..MAX_TAPS * 2 {
                    s.leftEdgeTapSamples8[i] = rng.next() as i8;
                    s.leftEdgeTapSamples16[i] = rng.next() as i16;
                }
                samples.push(s);
            }
        }
    }
    TestSamples { samples, _data8: data8, _data16: data16 }
}

#[test]
fn audio_module_matches_c() {
    let _g = crate::test_support::lock_globals();
    let mut rng = Rng(0xA0D10);
    let mut ts = make_samples(&mut rng);
    let mut buf_l = vec![0.0f32; MAX_TICK];
    let mut buf_r = vec![0.0f32; MAX_TICK];
    let mut out_a = vec![0u8; MAX_TICK * 8];
    let mut out_b = vec![0u8; MAX_TICK * 8];

    let mut lsb_diffs_16 = 0usize;
    let mut max_diff_f32 = 0.0f32;
    let mut frames = 0usize;
    let mut voices_triggered = 0usize;

    unsafe {
        setupWindowedSincTables();
        song.numChannels = MAX_CHANNELS as i32;

        let a = addr_of_mut!(audio);
        (*a).linearPeriodsFlag = false; // Amiga periods (linear needs the replayer's log table)
        calcReplayerVars(FT2_REF_AUDIO_RATE, 48000);
        (*a).freq = 48000;
        (*a).fMixBufferL = buf_l.as_mut_ptr();
        (*a).fMixBufferR = buf_r.as_mut_ptr();

        for interp in 0..6u8 {
            for ramp in [false, true] {
                for bits in [16u8, 32] {
                    (*a).interpolationType = interp;
                    (*a).volumeRampingFlag = ramp;
                    config.interpolation = interp;
                    *addr_of_mut!(ref_audio) = *a; // same settings, tables and mix buffers

                    let bpm = 32 + rng.below(224) as i32;
                    setMixerBPM(bpm);
                    ref_setMixerBPM(bpm);
                    calcPanningTable();
                    ref_calcPanningTable();
                    // same amp both sides
                    let amp = 1 + rng.below(32) as i16;
                    let vol = rng.below(257) as i16;
                    setAudioAmp(amp, vol, bits == 32);
                    ref_setAudioAmp(amp, vol, bits == 32);
                    resetAudioDither();
                    ref_resetAudioDither();
                    for i in 0..MAX_CHANNELS as i32 {
                        stopVoice(i);
                        ref_stopVoice(i);
                    }

                    for _tick in 0..300 {
                        // random replayer output for this tick
                        for i in 0..MAX_CHANNELS {
                            let ch = addr_of_mut!(channel[i]);
                            if !rng.chance(40) {
                                (*ch).status = 0;
                                continue;
                            }
                            let mut status = 0u8;
                            if rng.chance(60) {
                                status |= CS_UPDATE_VOL;
                                (*ch).fFinalVol = if rng.chance(20) { 0.0 } else { rng.f32() };
                            }
                            if rng.chance(40) {
                                status |= CS_UPDATE_PAN;
                                (*ch).finalPan = rng.next() as u8;
                            }
                            if rng.chance(50) {
                                status |= CF_UPDATE_PERIOD;
                                (*ch).finalPeriod = 40 + rng.below(4000) as u16;
                            }
                            if rng.chance(25) {
                                // the replayer always triggers with all of these (ft2_replayer.c)
                                status |= CS_TRIGGER_VOICE | CF_UPDATE_PERIOD | CS_UPDATE_VOL | CS_UPDATE_PAN | CS_USE_QUICK_VOLRAMP;
                                (*ch).finalPeriod = 40 + rng.below(4000) as u16;
                                (*ch).fFinalVol = rng.f32();
                                (*ch).finalPan = rng.next() as u8;
                                let n = ts.samples.len() as u64;
                                (*ch).smpPtr = addr_of_mut!(ts.samples[rng.below(n) as usize]);
                                (*ch).smpStartPos = if rng.chance(80) { 0 } else { rng.below(3500) as i32 };
                                voices_triggered += 1;
                            }
                            if rng.chance(30) {
                                status |= CS_USE_QUICK_VOLRAMP;
                            }
                            (*ch).dontRenderThisChannel = rng.chance(3);
                            (*ch).status = status;
                        }

                        let saved = *addr_of_mut!(channel);
                        if ramp {
                            resetRampVolumes();
                        }
                        updateVoices();
                        let after_rust = *addr_of_mut!(channel);

                        *addr_of_mut!(channel) = saved;
                        if ramp {
                            ref_resetRampVolumes();
                        }
                        ref_updateVoices();
                        let after_ref = *addr_of_mut!(channel);
                        for i in 0..MAX_CHANNELS {
                            assert_eq!(
                                (after_rust[i].status, after_rust[i].tmpStatus),
                                (after_ref[i].status, after_ref[i].tmpStatus)
                            );
                        }

                        let n = if rng.chance(50) {
                            (*a).samplesPerTickInt.min(MAX_TICK as u32)
                        } else {
                            1 + rng.below(MAX_TICK as u64 - 1) as u32
                        };
                        mixReplayerTickToBuffer(n, out_a.as_mut_ptr() as *mut c_void, bits);
                        ref_mixReplayerTickToBuffer(n, out_b.as_mut_ptr() as *mut c_void, bits);
                        frames += n as usize;

                        let samples = n as usize * 2;
                        if bits == 16 {
                            let sa = std::slice::from_raw_parts(out_a.as_ptr() as *const i16, samples);
                            let sb = std::slice::from_raw_parts(out_b.as_ptr() as *const i16, samples);
                            for (x, y) in sa.iter().zip(sb) {
                                let d = (*x as i32 - *y as i32).abs();
                                assert!(d <= 1, "16-bit output differs by {d} (interp {interp}, ramp {ramp})");
                                lsb_diffs_16 += (d != 0) as usize;
                            }
                        } else {
                            let sa = std::slice::from_raw_parts(out_a.as_ptr() as *const f32, samples);
                            let sb = std::slice::from_raw_parts(out_b.as_ptr() as *const f32, samples);
                            for (x, y) in sa.iter().zip(sb) {
                                max_diff_f32 = max_diff_f32.max((x - y).abs());
                            }
                        }
                    }
                }
            }
        }

        (*addr_of_mut!(audio)).fMixBufferL = std::ptr::null_mut();
        (*addr_of_mut!(audio)).fMixBufferR = std::ptr::null_mut();
    }

    println!(
        "{frames} stereo frames, {voices_triggered} triggers: 16-bit samples off by 1 LSB: {lsb_diffs_16}, max float diff {max_diff_f32:e}"
    );
    assert!(max_diff_f32 < 1e-6, "{max_diff_f32}");
}
