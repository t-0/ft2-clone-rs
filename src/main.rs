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
#[cfg(all(test, ft2_ref_about))]
mod ft2_about_ref_tests;
mod ft2_audio;
mod ft2_audioselector;
mod ft2_audio_decode;
mod ft2_bmp;
mod ft2_draw;
#[cfg(all(test, ft2_ref_draw))]
mod ft2_draw_ref_tests;
#[cfg(all(test, ft2_ref_audio))]
mod ft2_audio_ref_tests;
mod ft2_config;
mod ft2_diskop;
#[cfg(all(test, ft2_ref_diskop))]
mod ft2_diskop_ref_tests;
mod ft2_help;
mod ft2_inst_ed;
#[cfg(all(test, ft2_ref_inst_ed))]
mod ft2_inst_ed_ref_tests;
#[cfg(all(test, ft2_ref_help))]
mod ft2_help_ref_tests;
mod ft2_edit;
mod ft2_events;
#[cfg(windows)]
mod ft2_events_win32;
#[cfg(all(test, ft2_ref_events))]
mod ft2_events_ref_tests;
#[cfg(all(test, ft2_ref_edit))]
mod ft2_edit_ref_tests;
mod ft2_hpc;
mod ft2_keyboard;
#[cfg(all(test, ft2_ref_keyboard))]
mod ft2_keyboard_ref_tests;
#[cfg(all(test, any(ft2_ref_keyboard, ft2_ref_events)))]
mod fork_test_support;
#[cfg(all(test, ft2_ref_layout))]
mod ft2_layout;
mod ft2_main;
#[cfg(all(test, ft2_ref_main))]
mod ft2_main_ref_tests;
mod ft2_midi;
mod ft2_midi_backend;
mod ft2_mouse;
mod ft2_nibbles;
#[cfg(all(test, ft2_ref_nibbles))]
mod ft2_nibbles_ref_tests;
mod ft2_palette;
mod ft2_pattern_draw;
mod ft2_pattern_ed;
#[cfg(all(test, ft2_ref_pattern_ed))]
mod ft2_pattern_ed_ref_tests;
#[cfg(all(test, ft2_ref_pattdraw))]
mod ft2_pattern_draw_ref_tests;
#[cfg(all(test, ft2_ref_palette))]
mod ft2_palette_ref_tests;
#[cfg(all(test, ft2_ref_mouse))]
mod ft2_mouse_ref_tests;
mod ft2_random;
mod ft2_replayer;
#[cfg(all(test, ft2_ref_replayer))]
mod ft2_replayer_ref_tests;
mod ft2_sampling;
#[cfg(all(test, ft2_ref_selectors))]
mod ft2_selectors_ref_tests;
mod ft2_sample_ed;
#[cfg(all(test, ft2_ref_sample_ed))]
mod ft2_sample_ed_ref_tests;
mod ft2_sample_ed_features;
#[cfg(all(test, ft2_ref_features))]
mod ft2_sample_ed_features_ref_tests;
mod ft2_smpfx;
#[cfg(all(test, ft2_ref_smpfx))]
mod ft2_smpfx_ref_tests;
mod ft2_structs;
mod ft2_tables;
mod ft2_trim;
#[cfg(all(test, ft2_ref_trim))]
mod ft2_trim_ref_tests;
mod ft2_unicode;
mod ft2_video;
mod ft2_wav_renderer;
#[cfg(all(test, ft2_ref_wavrender))]
mod ft2_wav_renderer_ref_tests;
#[cfg(all(test, ft2_ref_video))]
mod ft2_video_ref_tests;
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
