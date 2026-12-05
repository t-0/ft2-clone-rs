//! Scope waveform drawing (port of `ft2_scopedraw.c` and `ft2_scope_macros.h`).
//!
//! The C had 12 macro-expanded routines (8/16-bit x no loop/loop/ping-pong x
//! dots/lines); here it's one generic function. Drawing works on a copy of
//! the scope state (read positions advance by `drawDelta` across the scope's
//! width); changes to `active`/`hasLooped` during drawing only affect that
//! copy, like the C.
//!
//! Sample data has fixed tap samples before and after the sample/loop, so the
//! interpolators' out-of-bounds reads get the correct data; that's why this
//! reads through raw pointers like the C.

use super::ft2_scopes::{Scope, SCOPE_FRAC_BITS, SCOPE_FRAC_MASK, SCOPE_HEIGHT};
use crate::mixer::ft2_mix::{madd, INTERPOLATION_DISABLED, INTERPOLATION_LINEAR, MAX_LEFT_TAPS};
use crate::ft2_replayer::{LOOP_FORWARD, LOOP_PINGPONG};

pub const SCREEN_W: u32 = 632;

trait ScopeSample: Copy {
    /// 1 / 2^(bits-1)
    const SCALE: f32;
    fn to_f32(self) -> f32;
    fn base(s: &Scope) -> *const Self;
    fn left_edge_taps(s: &Scope) -> *const Self;
}

impl ScopeSample for i8 {
    const SCALE: f32 = (1.0 / 128.0) as f32;
    #[inline(always)]
    fn to_f32(self) -> f32 {
        self as f32
    }
    fn base(s: &Scope) -> *const i8 {
        s.base8
    }
    fn left_edge_taps(s: &Scope) -> *const i8 {
        s.leftEdgeTaps8
    }
}

impl ScopeSample for i16 {
    const SCALE: f32 = (1.0 / 32768.0) as f32;
    #[inline(always)]
    fn to_f32(self) -> f32 {
        self as f32
    }
    fn base(s: &Scope) -> *const i16 {
        s.base16
    }
    fn left_edge_taps(s: &Scope) -> *const i16 {
        s.leftEdgeTaps16
    }
}

#[inline(always)]
unsafe fn tap<S: ScopeSample>(p: *const S, i: isize) -> f32 {
    (*p.wrapping_offset(i)).to_f32()
}

#[inline(always)]
fn frac_to_x(f: u32) -> f32 {
    let frac31 = (f >> (SCOPE_FRAC_BITS - 31)) as i32;
    frac31 as f32 * (1.0 / (1u64 << 31) as f64) as f32
}

/// Interpolated sample at `pos` + `frac` (lined scopes only).
/// `tap_fix`: use the left-edge taps for cubic after a loop has wrapped.
#[inline(always)]
unsafe fn interpolate<S: ScopeSample>(s: &Scope, interpolation: u8, pos: i32, frac: u32, tap_fix: bool) -> f32 {
    let mut p = S::base(s).wrapping_offset(pos as isize);

    if interpolation == INTERPOLATION_DISABLED {
        tap(p, 0) * S::SCALE
    } else if interpolation == INTERPOLATION_LINEAR {
        let x = frac_to_x(frac);
        let (p1, p2) = (tap(p, 0), tap(p, 1));
        madd(p2 - p1, x, p1) * S::SCALE
    } else {
        // 4-point cubic B-spline (no overshoot)
        if tap_fix && s.hasLooped && pos <= s.loopStart + MAX_LEFT_TAPS as i32 {
            p = S::left_edge_taps(s).wrapping_offset((pos - s.loopStart) as isize);
        }

        let x = frac_to_x(frac);
        let (p1, p2, p3, p4) = (tap(p, -1), tap(p, 0), tap(p, 1), tap(p, 2));

        let a = ((p4 - p1) * (1.0f32 / 6.0f32)) + ((p2 - p3) * (3.0f32 / 6.0f32));
        let b = ((p1 + p3) * (3.0f32 / 6.0f32)) - p2;
        let c = (p3 - p1) * (3.0f32 / 6.0f32);
        let d = ((p1 + p3) * (1.0f32 / 6.0f32)) + (p2 * (4.0f32 / 6.0f32));

        madd(madd(madd(a, x, b), x, c), x, d) * S::SCALE
    }
}

/// Bresenham line for one scope column step (x1 -> x1+1).
unsafe fn scope_line(fb: *mut u32, x1: i32, mut y1: i32, y2: i32, color: u32) {
    let mut dst = fb.wrapping_offset((y1 as isize * SCREEN_W as isize) + x1 as isize);

    *dst = color; // set first pixel

    let dy = y2 - y1;
    if dy == 0 {
        *dst.add(1) = color;
        return;
    }

    let mut ay = dy.unsigned_abs();
    let mut d: i32 = 1 - ay as i32;

    ay <<= 1;

    let step: isize = if y1 > y2 { -(SCREEN_W as isize) } else { SCREEN_W as isize };
    while y1 != y2 {
        if d >= 0 {
            d = d.wrapping_sub(ay as i32);
            dst = dst.add(1);
        }

        d += 2;

        dst = dst.wrapping_offset(step);
        *dst = color;

        if y1 > y2 {
            y1 -= 1;
        } else {
            y1 += 1;
        }
    }
}

/// Read position state while drawing (the C macros' locals).
struct Pos {
    position: i32,
    position_frac: u64,
    sampling_backwards: bool,
}

impl Pos {
    #[inline(always)]
    fn update(&mut self, draw_delta: u64) {
        self.position_frac = self.position_frac.wrapping_add(draw_delta);
        self.position = self.position.wrapping_add((self.position_frac >> SCOPE_FRAC_BITS) as i32);
        self.position_frac &= SCOPE_FRAC_MASK;
    }

    #[inline(always)]
    fn handle_end<const LOOP: u8>(&mut self, s: &mut Scope) {
        if self.position < s.sampleEnd {
            return;
        }

        match LOOP {
            LOOP_FORWARD => {
                self.position = if s.loopLength >= 2 {
                    s.loopStart.wrapping_add(((self.position.wrapping_sub(s.sampleEnd) as u32) % s.loopLength as u32) as i32)
                } else {
                    s.loopStart
                };
                s.hasLooped = true;
            }
            LOOP_PINGPONG => {
                if s.loopLength >= 2 {
                    let overflow = self.position.wrapping_sub(s.sampleEnd) as u32;
                    let cycles = overflow / s.loopLength as u32;
                    let phase = overflow % s.loopLength as u32;

                    self.position = s.loopStart.wrapping_add(phase as i32);
                    self.sampling_backwards ^= cycles & 1 == 0;
                } else {
                    self.position = s.loopStart;
                }
                s.hasLooped = true;
            }
            _ => s.active = false, // no loop
        }
    }

    /// Position to read from (inverted when sampling backwards in a ping-pong loop).
    #[inline(always)]
    fn actual<const LOOP: u8>(&self, s: &Scope) -> i32 {
        if LOOP == LOOP_PINGPONG && self.sampling_backwards {
            (s.sampleEnd - 1).wrapping_sub(self.position.wrapping_sub(s.loopStart))
        } else {
            self.position
        }
    }
}

/// Sample value for the current read position, in scope pixels (0 if the scope stopped).
#[inline(always)]
unsafe fn get_sample<S: ScopeSample, const LOOP: u8, const LINED: bool>(
    s: &Scope,
    pos: &Pos,
    volume: f32,
    interpolation: u8,
) -> i32 {
    if !s.active {
        return 0;
    }

    let actual = pos.actual::<LOOP>(s);
    let f_sample = if LINED {
        let mut frac = pos.position_frac as u32;
        if LOOP == LOOP_PINGPONG && pos.sampling_backwards {
            frac ^= SCOPE_FRAC_MASK as u32;
        }
        interpolate::<S>(s, interpolation, actual, frac, LOOP != 0)
    } else {
        tap(S::base(s), actual as isize) * S::SCALE
    };

    // floor() is needed for proper negative rounding, or else the scopes will not look correct
    (f_sample * volume).floor() as i32
}

unsafe fn draw<S: ScopeSample, const LOOP: u8, const LINED: bool>(
    s: &Scope,
    fb: *mut u32,
    color: u32,
    interpolation: u8,
    mut sx: u32,
    line_y: u32,
    w: u32,
) {
    let mut s = *s; // drawing modifies only a copy
    let mut width = sx.wrapping_add(w);
    let volume = s.volume as f32 * ((SCOPE_HEIGHT as f64 / 2.0) / 32768.0) as f32;
    let mut pos = Pos { position: s.position, position_frac: s.positionFrac, sampling_backwards: s.samplingBackwards };

    if LINED {
        width = width.wrapping_sub(1);

        let sample = get_sample::<S, LOOP, true>(&s, &pos, volume, interpolation);
        let mut smp_y1 = line_y.wrapping_sub(sample as u32) as i32;
        pos.update(s.drawDelta);
        pos.handle_end::<LOOP>(&mut s);

        while sx < width {
            let sample = get_sample::<S, LOOP, true>(&s, &pos, volume, interpolation);
            let smp_y2 = line_y.wrapping_sub(sample as u32) as i32;
            scope_line(fb, sx as i32, smp_y1, smp_y2, color);
            smp_y1 = smp_y2;

            pos.update(s.drawDelta);
            pos.handle_end::<LOOP>(&mut s);
            sx += 1;
        }
    } else {
        while sx < width {
            let sample = get_sample::<S, LOOP, false>(&s, &pos, volume, interpolation);
            let idx = line_y.wrapping_sub(sample as u32).wrapping_mul(SCREEN_W).wrapping_add(sx);
            *fb.add(idx as usize) = color;

            pos.update(s.drawDelta);
            pos.handle_end::<LOOP>(&mut s);
            sx += 1;
        }
    }
}

/// Draw one scope (`scopeDrawRoutineTable[(lined*6) + (16bit*3) + loopType]`).
///
/// # Safety
/// `s` must describe valid (fixed-up) sample data; the framebuffer must be
/// SCREEN_W wide with room for the scope area.
#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_scope(s: &Scope, fb: *mut u32, color: u32, interpolation: u8, lined: bool, sx: u32, line_y: u32, w: u32) {
    macro_rules! go {
        ($t:ty, $l:expr) => {
            if lined {
                draw::<$t, $l, true>(s, fb, color, interpolation, sx, line_y, w)
            } else {
                draw::<$t, $l, false>(s, fb, color, interpolation, sx, line_y, w)
            }
        };
    }
    match (s.sample16Bit, s.loopType) {
        (false, 0) => go!(i8, 0),
        (false, 1) => go!(i8, 1),
        (false, _) => go!(i8, 2),
        (true, 0) => go!(i16, 0),
        (true, 1) => go!(i16, 1),
        (true, _) => go!(i16, 2),
    }
}
