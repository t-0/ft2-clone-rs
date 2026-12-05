//! Audio channel mixer (port of `src/mixer/*.c`).

pub mod ft2_mix;
pub mod ft2_windowed_sinc;

#[cfg(all(test, ft2_ref_mix))]
mod ref_tests;
