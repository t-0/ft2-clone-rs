//! Channel scopes (port of `src/scopes/*.c`).

pub mod ft2_scopedraw;
pub mod ft2_scopes;

#[cfg(all(test, ft2_ref_scopes))]
mod ref_tests;
