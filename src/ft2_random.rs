//! Pseudo-random number generator (port of `ft2_random.c`).
//!
//! A 32-bit LCG (Borland-style multiplier), matching FT2.

use std::sync::atomic::{AtomicU32, Ordering};

static RAND_SEED: AtomicU32 = AtomicU32::new(0);

#[inline]
fn next() -> u32 {
    let s = RAND_SEED.load(Ordering::Relaxed).wrapping_mul(134775813).wrapping_add(1);
    RAND_SEED.store(s, Ordering::Relaxed);
    s
}

/// Random value in `0..limit` (for positive `limit`).
pub fn randoml(limit: i32) -> i32 {
    ((next() as i64 * limit as i64) >> 32) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lcg_sequence_matches_c() {
        RAND_SEED.store(1, Ordering::Relaxed);
        // seed=1: 1*134775813+1 = 134775814
        assert_eq!(next(), 134775814);
        // randoml uses the (unsigned) seed as an int64
        RAND_SEED.store(0xFFFF_FFFF, Ordering::Relaxed);
        let s = 0xFFFF_FFFFu32.wrapping_mul(134775813).wrapping_add(1);
        assert_eq!(randoml(32768), ((s as i64 * 32768) >> 32) as i32);
    }
}
