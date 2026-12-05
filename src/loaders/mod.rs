//! Module and sample file loaders (port of `modloaders/` and `smploaders/`,
//! plus format detection from the C loader drivers).
//!
//! Each loader keeps its C entry point (`loadXM`, `loadWAV`, ...). The
//! drivers (`driver.rs`, from `ft2_module_loader.c` / `ft2_sample_loader.c`)
//! own the temporary globals, threading, and handing the result to the
//! replayer/GUI.

pub mod aiff;
pub mod bem;
pub mod brr;
pub mod common;
pub mod compressed;
pub mod detect;
pub mod digi;
pub mod driver;
pub mod iff;
pub mod it;
pub mod mod_loader;
pub mod raw;
pub mod s3m;
pub mod smp_common;
pub mod stk;
pub mod stm;
pub mod wav;
pub mod xm;

#[cfg(all(test, ft2_ref_loaders))]
pub(crate) mod ref_tests;
#[cfg(all(test, ft2_ref_loaders))]
mod gen_ref_tests;
#[cfg(all(test, ft2_ref_loaders))]
mod smp_fuzz_tests;
#[cfg(all(test, ft2_ref_loaders))]
mod driver_ref_tests;
