//! Differential tests: the Rust mixer against the original C mixer.
//!
//! Only built when FT2_REF_DIR holds the pre-port C mixer sources (see
//! `build_c_reference` in build.rs and PORTING.md).

use super::ft2_mix::*;
use crate::ft2_config::config;
use super::ft2_windowed_sinc::*;

type MixFuncs = [MixFunc; 72];

extern "C" {
    static ref_mixFuncTab: MixFuncs;
    fn ref_setupWindowedSincTables() -> bool;
    fn ref_setWindowedSincIntrpTable(v: *mut Voice);
}

/// The mix buffers both mixers write to.
unsafe fn set_mix_buffers(l: *mut f32, r: *mut f32) {
    crate::ft2_audio::audio.fMixBufferL = l;
    crate::ft2_audio::audio.fMixBufferR = r;
}

fn rust_tab() -> &'static MixFuncs {
    unsafe { &*(&mixFuncTab as *const _ as *const MixFuncs) }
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
    fn f32(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

const PAD: usize = 64;
const SMP_LEN: usize = 2048;
const MAX_OUT: usize = 2048;

struct SampleData {
    s8: Vec<i8>,
    s16: Vec<i16>,
    taps8: Vec<i8>,
    taps16: Vec<i16>,
}

impl SampleData {
    fn new(rng: &mut Rng) -> Self {
        let n = SMP_LEN + 2 * PAD;
        SampleData {
            s8: (0..n).map(|_| rng.next() as i8).collect(),
            s16: (0..n).map(|_| rng.next() as i16).collect(),
            taps8: (0..PAD).map(|_| rng.next() as i8).collect(),
            taps16: (0..PAD).map(|_| rng.next() as i16).collect(),
        }
    }
}

/// A random but valid voice for table entry `idx`.
fn random_voice(rng: &mut Rng, data: &SampleData, idx: usize) -> (Voice, u8) {
    let loop_type = (idx % 3) as u8;
    let interp = ((idx / 3) % 6) as u8;
    let ramp = idx >= 36;

    let length = 1 + rng.below(SMP_LEN as u64 - 1) as i32;
    let (loop_start, loop_length) = if loop_type == 0 {
        (0, 0)
    } else {
        // include tiny loops, which wrap many times per call at high deltas
        let ll = if rng.chance(20) { 1 + rng.below(4) as i32 } else { 1 + rng.below(length as u64) as i32 };
        let ls = rng.below((length - ll + 1) as u64) as i32;
        (ls, ll)
    };
    let sample_end = if loop_type == 0 { length } else { loop_start + loop_length };

    let backwards = loop_type == 2 && rng.chance(50);
    let position = if backwards || (loop_type != 0 && rng.chance(50)) {
        loop_start + rng.below(loop_length as u64) as i32
    } else {
        rng.below(sample_end as u64) as i32
    };

    // resampling ratio: mostly 0.05x..4x, sometimes up to 32x, sometimes 0
    let delta = match rng.below(20) {
        0 => 0,
        1 => rng.below(32 << 32),
        _ => (1u64 << 28) + rng.below(4 << 32),
    };

    let base8 = unsafe { data.s8.as_ptr().add(PAD) };
    let base16 = unsafe { data.s16.as_ptr().add(PAD) };
    let rev = (loop_start + sample_end) as usize;

    let v = Voice {
        base8,
        revBase8: base8.wrapping_add(rev),
        base16,
        revBase16: base16.wrapping_add(rev),
        active: true,
        samplingBackwards: backwards,
        isFadeOutVoice: rng.chance(30),
        hasLooped: loop_type != 0 && rng.chance(50),
        mixFuncOffset: 0,
        panning: 128,
        loopType: loop_type,
        scopeVolume: 0,
        position,
        sampleEnd: sample_end,
        loopStart: loop_start,
        loopLength: loop_length,
        volumeRampLength: if rng.chance(30) { 0 } else { rng.below(1500) as u32 },
        positionFrac: rng.below(1 << 32),
        delta,
        scopeDelta: 0,
        leftEdgeTaps8: unsafe { data.taps8.as_ptr().add(PAD / 2) },
        leftEdgeTaps16: unsafe { data.taps16.as_ptr().add(PAD / 2) },
        fSincLUT: std::ptr::null(),
        fVolume: 1.0,
        fCurrVolumeL: rng.f32(),
        fCurrVolumeR: rng.f32(),
        fVolumeLDelta: if ramp { (rng.f32() - 0.5) / 1000.0 } else { 0.0 },
        fVolumeRDelta: if ramp { (rng.f32() - 0.5) / 1000.0 } else { 0.0 },
        fTargetVolumeL: 0.0,
        fTargetVolumeR: 0.0,
    };
    (v, interp)
}

fn state(v: &Voice) -> (bool, bool, bool, i32, u64, u32) {
    (v.active, v.samplingBackwards, v.hasLooped, v.position, v.positionFrac, v.volumeRampLength)
}

#[test]
fn sinc_luts_match_c() {
    let _g = crate::test_support::lock_globals();
    assert!(unsafe { ref_setupWindowedSincTables() });
    setupWindowedSincTables();

    let mut max_diff = 0.0f32;
    for (interp, taps) in [(INTERPOLATION_SINC8, SINC8_TAPS), (INTERPOLATION_SINC16, SINC16_TAPS)] {
        unsafe { config.interpolation = interp };
        for ratio in [0.5, 1.2, 1.6, 3.0] {
            let mut a: Voice = unsafe { std::mem::zeroed() };
            a.delta = (ratio * (1u64 << 32) as f64) as u64;
            let mut b = a;
            unsafe {
                setWindowedSincIntrpTable(&mut a);
                ref_setWindowedSincIntrpTable(&mut b);
            }
            let n = (SINC_OVERSAMPLING + 1) * taps;
            let ra = unsafe { std::slice::from_raw_parts(a.fSincLUT, n) };
            let rb = unsafe { std::slice::from_raw_parts(b.fSincLUT, n) };
            for (x, y) in ra.iter().zip(rb) {
                max_diff = max_diff.max((x - y).abs());
            }
        }
    }
    println!("sinc LUT max abs diff vs C: {max_diff:e}");
    assert!(max_diff < 1e-6, "{max_diff}");
}

#[test]
fn all_72_routines_match_c() {
    let _g = crate::test_support::lock_globals();
    assert!(unsafe { ref_setupWindowedSincTables() });
    setupWindowedSincTables();

    let mut rng = Rng(0x9E3779B97F4A7C15);
    let data = SampleData::new(&mut rng);
    let mut out_a = vec![0.0f32; 2 * MAX_OUT];
    let mut out_b = vec![0.0f32; 2 * MAX_OUT];

    const TRIALS: usize = 400;
    let mut worst = vec![0.0f32; 72];
    let mut worst_vol = 0.0f32;

    for idx in 0..72 {
        for trial in 0..TRIALS {
            let (mut va, interp) = random_voice(&mut rng, &data, idx);
            unsafe { config.interpolation = interp };
            let mut vb = va;
            unsafe {
                setWindowedSincIntrpTable(&mut va);
                ref_setWindowedSincIntrpTable(&mut vb);
            }

            let num = 1 + rng.below(1024) as u32;
            let pos = rng.below((MAX_OUT as u32 - num) as u64) as u32;
            for (x, y) in out_a.iter_mut().zip(out_b.iter_mut()) {
                let init = rng.f32();
                *x = init;
                *y = init;
            }

            let (la, lb) = out_a.split_at_mut(MAX_OUT);
            let (ra, rb) = out_b.split_at_mut(MAX_OUT);
            unsafe {
                set_mix_buffers(la.as_mut_ptr(), lb.as_mut_ptr());
                (rust_tab()[idx])(&mut va, pos, num);
                set_mix_buffers(ra.as_mut_ptr(), rb.as_mut_ptr());
                (ref_mixFuncTab[idx])(&mut vb, pos, num);
            }

            // Playback state must match exactly.
            assert_eq!(state(&va), state(&vb), "routine {idx}, trial {trial}");

            // Ramped volumes: same deltas, but -ffast-math lets the C sum
            // them in a different order (vectorized), so allow float noise.
            let vol_diff = (va.fCurrVolumeL - vb.fCurrVolumeL).abs().max((va.fCurrVolumeR - vb.fCurrVolumeR).abs());
            worst_vol = worst_vol.max(vol_diff);

            for (x, y) in out_a.iter().zip(&out_b) {
                worst[idx] = worst[idx].max((x - y).abs());
            }
        }
    }

    let max = worst.iter().cloned().fold(0.0f32, f32::max);
    let exact = worst.iter().filter(|&&d| d == 0.0).count();
    println!("{} routines x {TRIALS} trials: {exact} bit-exact, max abs output diff vs C {max:e}", worst.len());
    for (i, w) in worst.iter().enumerate().filter(|(_, &w)| w != 0.0) {
        println!("  routine {i:2}: {w:e}");
    }
    println!("max ramped-volume diff vs C {worst_vol:e}");
    // The C was built with -ffast-math (FMA contraction, reassociation), so allow float noise.
    assert!(max < 1e-4, "{max}");
    assert!(worst_vol < 1e-4, "{worst_vol}");
}

/// Rough speed comparison (Rust vs C) on representative routines.
#[test]
fn speed_vs_c() {
    let _g = crate::test_support::lock_globals();
    assert!(unsafe { ref_setupWindowedSincTables() });
    setupWindowedSincTables();

    let mut rng = Rng(42);
    let data = SampleData::new(&mut rng);
    let mut l = vec![0.0f32; MAX_OUT];
    let mut r = vec![0.0f32; MAX_OUT];
    unsafe { set_mix_buffers(l.as_mut_ptr(), r.as_mut_ptr()) };

    // (name, interp, table index): 16-bit forward loop, ramp on
    let cases = [
        ("none", INTERPOLATION_DISABLED, 36 + 18 + 0 * 3 + 1),
        ("linear", INTERPOLATION_LINEAR, 36 + 18 + 2 * 3 + 1),
        ("cubic", INTERPOLATION_CUBIC, 36 + 18 + 4 * 3 + 1),
        ("sinc8", INTERPOLATION_SINC8, 36 + 18 + 1 * 3 + 1),
        ("sinc16", INTERPOLATION_SINC16, 36 + 18 + 3 * 3 + 1),
    ];
    for (name, interp, idx) in cases {
        unsafe { config.interpolation = interp };
        let mut v: Voice = unsafe { std::mem::zeroed() };
        v.base16 = unsafe { data.s16.as_ptr().add(PAD) };
        v.leftEdgeTaps16 = unsafe { data.taps16.as_ptr().add(PAD / 2) };
        v.active = true;
        v.sampleEnd = SMP_LEN as i32;
        v.loopStart = 0;
        v.loopLength = SMP_LEN as i32;
        v.delta = (1.37 * (1u64 << 32) as f64) as u64;
        v.volumeRampLength = u32::MAX;
        v.fCurrVolumeL = 0.5;
        v.fCurrVolumeR = 0.5;

        let time = |f: MixFunc, set: unsafe extern "C" fn(*mut Voice)| {
            let mut v = v;
            unsafe { set(&mut v) };
            let t = std::time::Instant::now();
            for _ in 0..4000 {
                unsafe { f(&mut v, 0, 1024) };
            }
            t.elapsed()
        };
        let tr = time(rust_tab()[idx], setWindowedSincIntrpTable);
        let tc = time(unsafe { ref_mixFuncTab[idx] }, ref_setWindowedSincIntrpTable);
        println!("{name:>7}: rust {:>7.2?}  c {:>7.2?}  ({:.2}x)", tr, tc, tr.as_secs_f64() / tc.as_secs_f64());
    }
}
