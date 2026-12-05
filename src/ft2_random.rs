//! Pseudo-random number generator (port of `ft2_random.c`).
//!
//! A 32-bit LCG (Borland-style multiplier), matching FT2.

use std::sync::atomic::{AtomicU32, Ordering};

static RAND_SEED: AtomicU32 = AtomicU32::new(0);

extern "C" {
    fn SDL_GetTicks() -> u32;
}

#[inline]
fn next() -> u32 {
    let s = RAND_SEED.load(Ordering::Relaxed).wrapping_mul(134775813).wrapping_add(1);
    RAND_SEED.store(s, Ordering::Relaxed);
    s
}

/// Seed from the current SDL tick count.
#[no_mangle]
pub extern "C" fn randomize() {
    RAND_SEED.store(unsafe { SDL_GetTicks() }, Ordering::Relaxed);
}

/// Random value in `0..limit` (for positive `limit`).
#[no_mangle]
pub extern "C" fn randoml(limit: i32) -> i32 {
    ((next() as i64 * limit as i64) >> 32) as i32
}

#[no_mangle]
pub extern "C" fn random32() -> i32 {
    next() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lcg_sequence_matches_c() {
        RAND_SEED.store(1, Ordering::Relaxed);
        // seed=1: 1*134775813+1 = 134775814
        assert_eq!(random32(), 134775814);
        // randoml uses the (unsigned) seed as an int64
        RAND_SEED.store(0xFFFF_FFFF, Ordering::Relaxed);
        let s = 0xFFFF_FFFFu32.wrapping_mul(134775813).wrapping_add(1);
        assert_eq!(randoml(32768), ((s as i64 * 32768) >> 32) as i32);
    }
}

/// Tests: set the seed.
#[cfg(test)]
pub(crate) fn test_set_seed(seed: u32) {
    RAND_SEED.store(seed, Ordering::Relaxed);
}
