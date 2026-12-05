//! Polyphase windowed-sinc LUT generator (port of `ft2_windowed_sinc.c`).

#![allow(non_snake_case)]

use std::sync::OnceLock;
use crate::ft2_config::config;

use super::ft2_mix::{Voice, INTERPOLATION_SINC16, MIXER_FRAC_SCALE};

/// 256 phases + linear interpolation = near perfect (and low CPU cache usage)
pub const SINC_OVERSAMPLING: usize = 256;
pub const SINC_OVERSAMPLING_BITS: u32 = 8;
pub const SINC_KERNELS: usize = 4;
pub const SINC8_TAPS: usize = 8;
pub const SINC8_TAPS_BITS: u32 = 3;
pub const SINC16_TAPS: usize = 16;
pub const SINC16_TAPS_BITS: u32 = 4;

pub const SINC_PHASE_SHIFT: u32 = 32 - SINC_OVERSAMPLING_BITS; // MIXER_FRAC_BITS - SINC_OVERSAMPLING_BITS
pub const SINC_PHASE_SCALE: u32 = 1 << SINC_PHASE_SHIFT;
pub const SINC_PHASE_MASK: u32 = SINC_PHASE_SCALE - 1;

// What sinc kernel to use based on the resampling ratio:
const KERNEL1_RATIO_LIMIT: f64 = 1.1875; //      if ratio <= x, kernel[0]
const KERNEL2_RATIO_LIMIT: f64 = 1.5000; // else if ratio <= x, kernel[1]
const KERNEL3_RATIO_LIMIT: f64 = 2.0000; // else if ratio <= x, kernel[2], else kernel[3]

/// (Kaiser beta, sinc cutoff) per kernel
const SINC_KERNEL_CONFIG: [(f64, f64); SINC_KERNELS] = [
    (10.1326, 1.0000), // kernel #1
    (8.3378, 0.7639),  // kernel #2
    (7.1979, 0.5212),  // kernel #3
    (7.0000, 0.3333),  // kernel #4
];

pub struct SincTables {
    pub sinc8: [Vec<f32>; SINC_KERNELS],
    pub sinc16: [Vec<f32>; SINC_KERNELS],
}

static TABLES: OnceLock<SincTables> = OnceLock::new();

pub fn tables() -> &'static SincTables {
    TABLES.get_or_init(|| SincTables {
        sinc8: SINC_KERNEL_CONFIG.map(|(beta, cutoff)| calc_polyphase_sinc_lut(SINC8_TAPS, SINC_OVERSAMPLING, beta, cutoff)),
        sinc16: SINC_KERNEL_CONFIG.map(|(beta, cutoff)| calc_polyphase_sinc_lut(SINC16_TAPS, SINC_OVERSAMPLING, beta, cutoff)),
    })
}

#[no_mangle]
pub extern "C" fn setupWindowedSincTables() -> bool {
    tables();
    true
}

/// The tables live for the whole program (voices may still point into them).
#[no_mangle]
pub extern "C" fn freeWindowedSincTables() {}

extern "C" {
}

/// Pick the kernel for the voice's resampling ratio (wider anti-aliasing
/// cutoff as the ratio grows).
///
/// # Safety
/// `v` must point to a valid `voice_t`.
#[no_mangle]
pub unsafe extern "C" fn setWindowedSincIntrpTable(v: *mut Voice) {
    let t = tables();
    let luts = if config.interpolation == INTERPOLATION_SINC16 { &t.sinc16 } else { &t.sinc8 };

    let v = &mut *v;
    let k = if v.delta <= (KERNEL1_RATIO_LIMIT * MIXER_FRAC_SCALE as f64) as u64 {
        0
    } else if v.delta <= (KERNEL2_RATIO_LIMIT * MIXER_FRAC_SCALE as f64) as u64 {
        1
    } else if v.delta <= (KERNEL3_RATIO_LIMIT * MIXER_FRAC_SCALE as f64) as u64 {
        2
    } else {
        3
    };
    v.fSincLUT = luts[k].as_ptr();
}

/// Zeroth-order modified Bessel function of the first kind (series approximation)
fn bessel_i0(z: f64) -> f64 {
    let (mut s, mut ds, mut d) = (1.0, 1.0, 2.0);
    let zz = z * z;
    loop {
        ds *= zz / (d * d);
        s += ds;
        d += 2.0;
        if ds <= s * 1e-11 {
            break;
        }
    }
    s
}

fn sinc(x: f64, cutoff: f64) -> f64 {
    if x == 0.0 {
        cutoff
    } else {
        let x = x * std::f64::consts::PI;
        (cutoff * x).sin() / x
    }
}

/// Polyphase sinc LUT with Kaiser-Bessel window.
///
/// `sinc_cutoff` ranges 0.0..=1.0 (1.0 = no cutoff); `num_taps` must be even.
/// Has `num_phases + 1` phases: the extra one (an inverted copy of the first)
/// is for interpolating between phases.
pub fn calc_polyphase_sinc_lut(num_taps: usize, num_phases: usize, kaiser_beta: f64, sinc_cutoff: f64) -> Vec<f32> {
    let mut out = Vec::with_capacity((num_phases + 1) * num_taps);
    let mut taps = vec![0.0f64; num_taps];

    let center_point = (num_taps / 2) as i32 - 1;
    let bessel_i0_beta_mul = 1.0 / bessel_i0(kaiser_beta);
    let phase_mul = 1.0 / num_phases as f64;
    let kaiser_x_mul = 1.0 / (num_taps / 2) as f64;

    for i in 0..num_phases {
        let phase = i as f64 * phase_mul;

        let mut tap_sum = 0.0;
        for (j, tap) in taps.iter_mut().enumerate() {
            let x = (j as i32 - center_point) as f64 - phase;

            // Kaiser-Bessel window
            let n = x * kaiser_x_mul;
            let window = bessel_i0(kaiser_beta * (1.0 - n * n).sqrt()) * bessel_i0_beta_mul;

            let wsinc = sinc(x, sinc_cutoff) * window;
            *tap = wsinc;
            tap_sum += wsinc;
        }

        // normalize for unity gain before storing taps
        let tap_mul = 1.0 / tap_sum;
        out.extend(taps.iter().map(|&t| (t * tap_mul) as f32));
    }

    // inverted copy of the first phase after the end of the LUT (for interpolation look-up)
    for i in 0..num_taps {
        out.push(out[(num_taps - 1) - i]);
    }
    out
}
