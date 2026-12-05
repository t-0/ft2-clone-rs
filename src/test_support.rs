//! Helpers for tests.

use std::sync::{Mutex, MutexGuard};

static GLOBALS: Mutex<()> = Mutex::new(());

/// Tests that touch C/Rust global state (audio, config, mix buffers...) hold
/// this so they don't race when cargo runs tests in parallel.
pub fn lock_globals() -> MutexGuard<'static, ()> {
    GLOBALS.lock().unwrap_or_else(|e| e.into_inner())
}
