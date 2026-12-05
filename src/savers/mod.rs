//! Module and sample savers (port of `ft2_module_saver.c` and `ft2_sample_saver.c`).

pub mod common;
pub mod module;
pub mod sample;

#[cfg(all(test, ft2_ref_savers))]
mod ref_tests;
