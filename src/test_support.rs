//! Helpers for tests.

use std::sync::{Mutex, MutexGuard};

static GLOBALS: Mutex<()> = Mutex::new(());

/// Tests that touch C/Rust global state (audio, config, mix buffers...) hold
/// this so they don't race when cargo runs tests in parallel.
pub fn lock_globals() -> MutexGuard<'static, ()> {
    GLOBALS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Zeroes `ui`, except for the visible channel counts, which the app sets up
/// at startup and keeps in 2..12 (the pattern editor's drawing needs them):
/// 8 of at most 8, as with the default song and config.
pub unsafe fn zero_ui() {
    use crate::ft2_structs::ui;
    std::ptr::write_bytes(std::ptr::addr_of_mut!(ui), 0, 1);
    ui.maxVisibleChannels = 8;
    ui.numChannelsShown = 8;
}
