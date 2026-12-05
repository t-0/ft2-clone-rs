//! Fasttracker II clone — Rust entry point.
//!
//! Every module of the C program is ported, and the program has no C in it on
//! any platform. The C left in `src/` is for the differential tests only (see
//! `build.rs`). Ported modules live where
//! the C files they replaced were (e.g. `src/ft2_random.rs` replaced
//! `src/ft2_random.c`) and keep the same `extern "C"` symbols.

// (Windows: a GUI program, no console window, like the C's Visual Studio build)
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::ffi::CString;

mod ft2_about;
mod ft2_audio;
mod ft2_audioselector;
mod ft2_audio_decode;
mod ft2_bmp;
mod ft2_draw;
mod ft2_config;
mod ft2_diskop;
mod ft2_help;
mod ft2_inst_ed;
mod ft2_edit;
mod ft2_events;
#[cfg(windows)]
mod ft2_events_win32;
mod ft2_hpc;
mod ft2_keyboard;
mod ft2_main;
mod ft2_midi;
mod ft2_midi_backend;
mod ft2_mouse;
mod ft2_nibbles;
mod ft2_palette;
mod ft2_pattern_draw;
mod ft2_pattern_ed;
mod ft2_random;
mod ft2_replayer;
mod ft2_sampling;
mod ft2_sample_ed;
mod ft2_sample_ed_features;
mod ft2_smpfx;
mod ft2_structs;
mod ft2_tables;
mod ft2_trim;
mod ft2_unicode;
mod ft2_video;
mod ft2_wav_renderer;
mod gfxdata;
mod loaders;
mod mixer;
mod savers;
mod scopes;
mod widgets;
#[cfg(test)]
mod test_support;

fn main() {
    let args: Vec<CString> = std::env::args_os()
        .map(|a| {
            #[cfg(unix)]
            {
                use std::os::unix::ffi::OsStrExt;
                CString::new(a.as_bytes()).unwrap_or_default()
            }
            #[cfg(not(unix))]
            {
                CString::new(a.to_string_lossy().into_owned()).unwrap_or_default()
            }
        })
        .collect();
    let code = ft2_main::run(&args);
    std::process::exit(code);
}
