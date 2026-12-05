//! 32-bit floating-point audio channel mixer (port of `ft2_mix.c` and
//! `ft2_mix_macros.h`).
//!
//! - Interpolation: none, 2-tap linear, 3-tap quadratic spline, 4-tap cubic
//!   spline, 8-tap/16-tap windowed-sinc
//! - FT2-styled linear volume ramping (can be turned off)
//! - 32.32 fixed-point precision for resampling delta/position
//! - 32-bit floating-point precision for mixing and interpolation
//!
//! The C version had a hand-expanded routine for every combination of
//! sample depth × interpolation × loop type × volume ramping (72 in all);
//! here that's one generic function, instantiated 72 times into
//! [`mixFuncTab`]. Each voice gets its routine via `mixFuncOffset` on
//! sample trigger (set in `ft2_audio.c`), and the table index layout is
//! unchanged:
//! `ramp*36 + is16bit*18 + interpolationType*3 + loopType`.
//!
//! Sample pointers deliberately step outside the sample data: samples are
//! allocated with padding and fixed-up tap data so the interpolators can read
//! a few points to either side without bounds checks. That's why this module
//! works on raw pointers like the C did.

#![allow(non_snake_case, non_upper_case_globals)]

use super::ft2_windowed_sinc::{
    SINC16_TAPS, SINC16_TAPS_BITS, SINC8_TAPS, SINC8_TAPS_BITS, SINC_PHASE_MASK, SINC_PHASE_SCALE, SINC_PHASE_SHIFT,
};

// Interpolation types (don't change the order; it's the config/table order)
// (these mirror ft2_mix.h; some are only used from C so far)
#[allow(dead_code)]
pub const INTERPOLATION_DISABLED: u8 = 0;
#[allow(dead_code)]
pub const INTERPOLATION_SINC8: u8 = 1;
#[allow(dead_code)]
pub const INTERPOLATION_LINEAR: u8 = 2;
pub const INTERPOLATION_SINC16: u8 = 3;
#[allow(dead_code)]
pub const INTERPOLATION_CUBIC: u8 = 4;
#[allow(dead_code)]
pub const INTERPOLATION_QUADRATIC: u8 = 5;
pub const NUM_INTERPOLATORS: usize = 6;

pub const MAX_TAPS: usize = 16;
pub const MAX_LEFT_TAPS: usize = (MAX_TAPS / 2) - 1;
#[allow(dead_code)]
pub const MAX_RIGHT_TAPS: usize = MAX_TAPS / 2;

/// The fractional bits are hardcoded; changing these will break things!
pub const MIXER_FRAC_BITS: u32 = 32;
pub const MIXER_FRAC_SCALE: u64 = 1 << MIXER_FRAC_BITS;
pub const MIXER_FRAC_MASK: u64 = MIXER_FRAC_SCALE - 1;

/// `voice_t` (ft2_audio.h)
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Voice {
    pub base8: *const i8,
    pub revBase8: *const i8,
    pub base16: *const i16,
    pub revBase16: *const i16,
    pub active: bool,
    pub samplingBackwards: bool,
    pub isFadeOutVoice: bool,
    pub hasLooped: bool,
    pub mixFuncOffset: u8,
    pub panning: u8,
    pub loopType: u8,
    pub scopeVolume: u16,
    pub position: i32,
    pub sampleEnd: i32,
    pub loopStart: i32,
    pub loopLength: i32,
    pub volumeRampLength: u32,
    pub positionFrac: u64,
    pub delta: u64,
    pub scopeDelta: u64,

    /// if (loopEnabled && hasLooped && samplingPos <= loopStart+MAX_LEFT_TAPS) read taps from here
    pub leftEdgeTaps8: *const i8,
    pub leftEdgeTaps16: *const i16,

    pub fSincLUT: *const f32,
    pub fVolume: f32,
    pub fCurrVolumeL: f32,
    pub fCurrVolumeR: f32,
    pub fVolumeLDelta: f32,
    pub fVolumeRDelta: f32,
    pub fTargetVolumeL: f32,
    pub fTargetVolumeR: f32,
}

pub type MixFunc = unsafe extern "C" fn(v: *mut Voice, bufferPos: u32, numSamples: u32);

/* ----------------------------------------------------------------------- */
/*                              SAMPLE TYPES                               */
/* ----------------------------------------------------------------------- */

pub trait Sample: Copy {
    /// 1 / 2^(bits-1)
    const SCALE: f32;
    fn to_f32(self) -> f32;
    fn base(v: &Voice) -> *const Self;
    fn rev_base(v: &Voice) -> *const Self;
    fn left_edge_taps(v: &Voice) -> *const Self;
}

impl Sample for i8 {
    const SCALE: f32 = (1.0 / 128.0) as f32;
    #[inline(always)]
    fn to_f32(self) -> f32 {
        self as f32
    }
    fn base(v: &Voice) -> *const i8 {
        v.base8
    }
    fn rev_base(v: &Voice) -> *const i8 {
        v.revBase8
    }
    fn left_edge_taps(v: &Voice) -> *const i8 {
        v.leftEdgeTaps8
    }
}

impl Sample for i16 {
    const SCALE: f32 = (1.0 / 32768.0) as f32;
    #[inline(always)]
    fn to_f32(self) -> f32 {
        self as f32
    }
    fn base(v: &Voice) -> *const i16 {
        v.base16
    }
    fn rev_base(v: &Voice) -> *const i16 {
        v.revBase16
    }
    fn left_edge_taps(v: &Voice) -> *const i16 {
        v.leftEdgeTaps16
    }
}

/* ----------------------------------------------------------------------- */
/*                             INTERPOLATORS                               */
/* ----------------------------------------------------------------------- */
// It may look like these read out of bounds, but the correct data is stored
// at the correct places for this (see module docs).

pub trait Interpolator {
    /// Reads taps to the left of the current sample, so needs the left-edge
    /// fix-up after a looped sample has wrapped once.
    const NEEDS_LEFT_TAP_FIX: bool;

    /// Interpolated sample at `s` + `frac` (0..2^32), scaled to -1.0..1.0.
    ///
    /// # Safety
    /// The taps around `s` must be readable; for sinc, `lut` must be valid.
    unsafe fn interpolate<S: Sample>(s: *const S, frac: u64, lut: *const f32) -> f32;
}

#[inline(always)]
unsafe fn tap<S: Sample>(s: *const S, i: isize) -> f32 {
    (*s.offset(i)).to_f32()
}

/// `a * b + c`, fused where the CPU always has FMA (arm64; the C got this
/// from -ffast-math). Elsewhere a plain multiply-add: `mul_add` without
/// hardware FMA is a slow library call.
#[inline(always)]
pub fn madd(a: f32, b: f32, c: f32) -> f32 {
    #[cfg(target_arch = "aarch64")]
    {
        a.mul_add(b, c)
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        a * b + c
    }
}

/// `(a0 + a1) + (a2 + a3)`. On arm64 this is two `faddp`s; LLVM doesn't
/// find that from the scalar form.
#[inline(always)]
fn hsum4(a: [f32; 4]) -> f32 {
    #[cfg(target_arch = "aarch64")]
    {
        use std::arch::aarch64::{vaddvq_f32, vld1q_f32};
        // SAFETY: NEON is always available on aarch64; `a` is 4 floats.
        unsafe { vaddvq_f32(vld1q_f32(a.as_ptr())) }
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        (a[0] + a[1]) + (a[2] + a[3])
    }
}

/// 0.0..1.0 from the 32-bit fraction, via 31 bits (like the C)
#[inline(always)]
fn frac_to_x(frac: u64) -> f32 {
    let frac31 = ((frac as u32) >> (MIXER_FRAC_BITS - 31)) as i32;
    frac31 as f32 * (1.0 / (1u64 << 31) as f64) as f32
}

pub struct NoInterpolation;
impl Interpolator for NoInterpolation {
    const NEEDS_LEFT_TAP_FIX: bool = false;
    #[inline(always)]
    unsafe fn interpolate<S: Sample>(s: *const S, _frac: u64, _lut: *const f32) -> f32 {
        tap(s, 0) * S::SCALE
    }
}

/// 2-point linear interpolation
pub struct Linear;
impl Interpolator for Linear {
    const NEEDS_LEFT_TAP_FIX: bool = false;
    #[inline(always)]
    unsafe fn interpolate<S: Sample>(s: *const S, frac: u64, _lut: *const f32) -> f32 {
        let x = frac_to_x(frac);
        let (p1, p2) = (tap(s, 0), tap(s, 1));
        madd(p2 - p1, x, p1) * S::SCALE
    }
}

/// 3-point quadratic spline interpolation
pub struct Quadratic;
impl Interpolator for Quadratic {
    const NEEDS_LEFT_TAP_FIX: bool = true;
    #[inline(always)]
    unsafe fn interpolate<S: Sample>(s: *const S, frac: u64, _lut: *const f32) -> f32 {
        let x = frac_to_x(frac);
        let (p1, p2, p3) = (tap(s, -1), tap(s, 0), tap(s, 1));

        let a = ((p1 + p3) * 0.5) - p2;
        let b = (p3 - p1) * 0.5;
        let c = p2;

        madd(madd(a, x, b), x, c) * S::SCALE
    }
}

/// 4-point cubic spline ("Catmull-Rom") interpolation
pub struct Cubic;
impl Interpolator for Cubic {
    const NEEDS_LEFT_TAP_FIX: bool = true;
    #[inline(always)]
    unsafe fn interpolate<S: Sample>(s: *const S, frac: u64, _lut: *const f32) -> f32 {
        let x = frac_to_x(frac);
        let (p1, p2, p3, p4) = (tap(s, -1), tap(s, 0), tap(s, 1), tap(s, 2));

        let a = ((p4 - p1) * 0.5) + ((p2 - p3) * 1.5);
        let b = ((p1 - (p2 * 2.5)) + (p3 * 2.0)) - (p4 * 0.5);
        let c = (p3 - p1) * 0.5;
        let d = p2;

        madd(madd(madd(a, x, b), x, c), x, d) * S::SCALE
    }
}

/// Windowed-sinc interpolation. Linearly interpolates between the kernel's
/// phases for very good precision at a low pre-computed phase count (256).
pub struct WindowedSinc<const TAPS: usize, const TAPS_BITS: u32>;
impl<const TAPS: usize, const TAPS_BITS: u32> Interpolator for WindowedSinc<TAPS, TAPS_BITS> {
    const NEEDS_LEFT_TAP_FIX: bool = true;
    #[inline(always)]
    unsafe fn interpolate<S: Sample>(s: *const S, frac: u64, lut: *const f32) -> f32 {
        let frac32 = frac as u32;
        let phase_int = frac32 >> SINC_PHASE_SHIFT;
        let phase_frac = ((frac32 & SINC_PHASE_MASK) as i32) as f32 * (1.0 / SINC_PHASE_SCALE as f64) as f32;

        let sinc = lut.add((phase_int as usize) << TAPS_BITS);
        let first = s.offset(-((TAPS / 2) as isize - 1));

        // Fused per-tap products folded into lanes, then a pairwise sum. This
        // order vectorizes without -ffast-math (a sequential sum can't be
        // reordered by the compiler).
        let mut coeff = [0.0f32; TAPS];
        let mut x = [0.0f32; TAPS];
        for t in 0..TAPS {
            let y1 = *sinc.add(t);
            let y2 = *sinc.add(TAPS + t); // next phase
            coeff[t] = madd(y2 - y1, phase_frac, y1); // linear interpolation between phases
            x[t] = tap(first, t as isize);
        }
        let half = TAPS / 2;
        let mut p = [0.0f32; TAPS];
        for i in 0..half {
            p[i] = madd(x[i + half], coeff[i + half], x[i] * coeff[i]);
        }
        let mut width = half;
        while width > 4 {
            width /= 2;
            for i in 0..width {
                p[i] += p[i + width];
            }
        }
        hsum4([p[0], p[1], p[2], p[3]]) * S::SCALE
    }
}

pub type Sinc8 = WindowedSinc<SINC8_TAPS, SINC8_TAPS_BITS>;
pub type Sinc16 = WindowedSinc<SINC16_TAPS, SINC16_TAPS_BITS>;

/* ----------------------------------------------------------------------- */
/*                                 MIXER                                   */
/* ----------------------------------------------------------------------- */

pub const LOOP_NONE: u8 = 0;
pub const LOOP_FORWARD: u8 = 1;
pub const LOOP_PINGPONG: u8 = 2;

#[inline(always)]
fn ptr_diff<S>(a: *const S, b: *const S) -> isize {
    (a as isize).wrapping_sub(b as isize) / std::mem::size_of::<S>() as isize
}

/// Per-call mixing state (what the C macros kept in locals).
struct Mixer<S: Sample> {
    smp_ptr: *const S,
    position_frac: u64,
    out_l: *mut f32,
    out_r: *mut f32,
    vol_l: f32,
    vol_r: f32,
    vol_l_delta: f32,
    vol_r_delta: f32,
    // left-edge tap fix-up (looped samples)
    loop_start_ptr: *const S,
    left_edge_ptr: *const S,
    left_edge_taps: *const S,
    lut: *const f32,
}

impl<S: Sample> Mixer<S> {
    /// Render `n` output samples. `STEP_PINGPONG` uses the split delta.
    #[inline(always)]
    unsafe fn render<I: Interpolator, const RAMP: bool, const TAP_FIX: bool, const STEP_PINGPONG: bool>(
        &mut self,
        n: u32,
        delta: u64,
        delta_hi: i32,
        delta_lo: u32,
    ) {
        for _ in 0..n {
            let s = if TAP_FIX && (self.smp_ptr as usize) <= (self.left_edge_ptr as usize) {
                let i = ptr_diff(self.smp_ptr, self.loop_start_ptr) as i32;
                self.left_edge_taps.wrapping_offset(i as isize)
            } else {
                self.smp_ptr
            };

            let sample = I::interpolate(s, self.position_frac, self.lut);
            *self.out_l = madd(sample, self.vol_l, *self.out_l);
            *self.out_r = madd(sample, self.vol_r, *self.out_r);
            self.out_l = self.out_l.add(1);
            self.out_r = self.out_r.add(1);

            if RAMP {
                self.vol_l += self.vol_l_delta;
                self.vol_r += self.vol_r_delta;
            }

            if STEP_PINGPONG {
                self.position_frac += delta_lo as u64;
                self.smp_ptr = self.smp_ptr.wrapping_offset((self.position_frac >> MIXER_FRAC_BITS) as isize);
                self.smp_ptr = self.smp_ptr.wrapping_offset(delta_hi as isize);
            } else {
                self.position_frac = self.position_frac.wrapping_add(delta);
                self.smp_ptr = self.smp_ptr.wrapping_offset((self.position_frac >> MIXER_FRAC_BITS) as isize);
            }
            self.position_frac &= MIXER_FRAC_MASK;
        }
    }

    #[inline(always)]
    unsafe fn render_chunk<I: Interpolator, const RAMP: bool, const PINGPONG: bool>(
        &mut self,
        n: u32,
        tap_fix: bool,
        delta: u64,
        delta_hi: i32,
        delta_lo: u32,
    ) {
        // the negative interpolation taps need a special case after the sample has looped once
        if tap_fix {
            self.render::<I, RAMP, true, PINGPONG>(n, delta, delta_hi, delta_lo)
        } else {
            self.render::<I, RAMP, false, PINGPONG>(n, delta, delta_hi, delta_lo)
        }
    }
}

/// The mixing routine for one combination. `LOOP` is `LOOP_NONE`,
/// `LOOP_FORWARD` or `LOOP_PINGPONG`.
///
/// # Safety
/// `v` must be a valid, active voice whose sample pointers and sinc LUT are
/// set up by `ft2_audio.c`, and the mix buffers must hold
/// `bufferPos + numSamples` samples.
pub unsafe fn mix<S: Sample, I: Interpolator, const LOOP: u8, const RAMP: bool>(
    v: &mut Voice,
    buffer_pos: u32,
    num_samples: u32,
) {
    let (buf_l, buf_r) = (crate::ft2_audio::audio.fMixBufferL, crate::ft2_audio::audio.fMixBufferR);

    let delta = v.delta;
    let base = S::base(v);
    let rev_base = S::rev_base(v);
    let loop_start_ptr = base.wrapping_offset(v.loopStart as isize);

    let mut m = Mixer::<S> {
        smp_ptr: base.wrapping_offset(v.position as isize),
        position_frac: v.positionFrac,
        out_l: buf_l.add(buffer_pos as usize),
        out_r: buf_r.add(buffer_pos as usize),
        vol_l: v.fCurrVolumeL,
        vol_r: v.fCurrVolumeR,
        vol_l_delta: if RAMP { v.fVolumeLDelta } else { 0.0 },
        vol_r_delta: if RAMP { v.fVolumeRDelta } else { 0.0 },
        loop_start_ptr,
        left_edge_ptr: loop_start_ptr.wrapping_add(MAX_LEFT_TAPS),
        left_edge_taps: S::left_edge_taps(v),
        lut: v.fSincLUT,
    };
    let mut position = v.position;

    let mut samples_left = num_samples;
    while samples_left > 0 {
        // limit to the samples left until the sample end (or loop end)
        let mut samples_to_mix: u32 = i32::MAX as u32;
        if v.delta != 0 {
            let i = (v.sampleEnd - 1).wrapping_sub(position) as u32;
            let dividend = ((i as u64) << MIXER_FRAC_BITS) | (((m.position_frac as u32) as u64) ^ MIXER_FRAC_MASK);
            samples_to_mix = ((dividend / v.delta) as u32).wrapping_add(1);
        }
        if samples_to_mix > samples_left {
            samples_to_mix = samples_left;
        }

        if RAMP {
            if v.volumeRampLength == 0 {
                m.vol_l_delta = 0.0;
                m.vol_r_delta = 0.0;
                if v.isFadeOutVoice {
                    v.active = false;
                    return;
                }
            } else {
                if samples_to_mix > v.volumeRampLength {
                    samples_to_mix = v.volumeRampLength;
                }
                v.volumeRampLength -= samples_to_mix;
            }
        }

        samples_left -= samples_to_mix;

        let tap_fix = LOOP != LOOP_NONE && I::NEEDS_LEFT_TAP_FIX && v.hasLooped;

        match LOOP {
            LOOP_NONE => {
                m.render_chunk::<I, RAMP, false>(samples_to_mix, false, delta, 0, 0);

                position = ptr_diff(m.smp_ptr, base) as i32;
                if position >= v.sampleEnd {
                    v.active = false;
                    return;
                }
            }
            LOOP_FORWARD => {
                m.render_chunk::<I, RAMP, false>(samples_to_mix, tap_fix, delta, 0, 0);

                position = ptr_diff(m.smp_ptr, base) as i32;
                if position >= v.sampleEnd {
                    loop {
                        position -= v.loopLength;
                        if position < v.sampleEnd {
                            break;
                        }
                    }
                    m.smp_ptr = base.wrapping_offset(position as isize);
                    v.hasLooped = true;
                }
            }
            _ => {
                // ping-pong: backwards playback runs forwards over the reversed view
                let tmp_delta;
                if v.samplingBackwards {
                    tmp_delta = 0u64.wrapping_sub(delta);
                    position = !position;
                    m.smp_ptr = rev_base.wrapping_offset(position as isize);
                    m.position_frac ^= MIXER_FRAC_MASK;
                } else {
                    tmp_delta = delta;
                    m.smp_ptr = base.wrapping_offset(position as isize);
                }
                let delta_hi = ((tmp_delta as i64) >> MIXER_FRAC_BITS) as i32;
                let delta_lo = (tmp_delta & MIXER_FRAC_MASK) as u32;

                m.render_chunk::<I, RAMP, true>(samples_to_mix, tap_fix, delta, delta_hi, delta_lo);

                if v.samplingBackwards {
                    m.position_frac ^= MIXER_FRAC_MASK;
                    position = !(ptr_diff(m.smp_ptr, rev_base) as i32);
                } else {
                    position = ptr_diff(m.smp_ptr, base) as i32;
                }

                if position >= v.sampleEnd {
                    loop {
                        position -= v.loopLength;
                        v.samplingBackwards = !v.samplingBackwards;
                        if position < v.sampleEnd {
                            break;
                        }
                    }
                    v.hasLooped = true;
                }
            }
        }
    }

    if RAMP {
        v.fCurrVolumeL = m.vol_l;
        v.fCurrVolumeR = m.vol_r;
    }
    v.positionFrac = m.position_frac;
    v.position = position;
}

unsafe extern "C" fn mix_entry<S: Sample, I: Interpolator, const LOOP: u8, const RAMP: bool>(
    v: *mut Voice,
    buffer_pos: u32,
    num_samples: u32,
) {
    mix::<S, I, LOOP, RAMP>(&mut *v, buffer_pos, num_samples)
}

/// One row of the table: the three loop types for a (depth, interpolator, ramp).
macro_rules! loops {
    ($s:ty, $i:ty, $ramp:expr) => {
        [
            mix_entry::<$s, $i, LOOP_NONE, $ramp> as MixFunc,
            mix_entry::<$s, $i, LOOP_FORWARD, $ramp> as MixFunc,
            mix_entry::<$s, $i, LOOP_PINGPONG, $ramp> as MixFunc,
        ]
    };
}

/// All interpolators, in `INTERPOLATION_*` order.
macro_rules! interpolators {
    ($s:ty, $ramp:expr) => {
        [
            loops!($s, NoInterpolation, $ramp),
            loops!($s, Sinc8, $ramp),
            loops!($s, Linear, $ramp),
            loops!($s, Sinc16, $ramp),
            loops!($s, Cubic, $ramp),
            loops!($s, Quadratic, $ramp),
        ]
    };
}

/// `mixFuncTab[ramp][is16bit][interpolation][loopType]`, read by C as a flat
/// `mixFunc[72]`.
#[no_mangle]
pub static mixFuncTab: [[[[MixFunc; 3]; NUM_INTERPOLATORS]; 2]; 2] = [
    [interpolators!(i8, false), interpolators!(i16, false)],
    [interpolators!(i8, true), interpolators!(i16, true)],
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_has_72_entries() {
        assert_eq!(std::mem::size_of_val(&mixFuncTab) / std::mem::size_of::<MixFunc>(), 72);
    }
}
