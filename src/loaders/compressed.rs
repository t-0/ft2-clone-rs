//! MP3, FLAC and Ogg Vorbis sample loaders (port of
//! `smploaders/ft2_load_compressed.c`).
//!
//! Decoding is done in `ft2_audio_decode.rs` (symphonia); this module does
//! format detection and converts the decoded PCM into an FT2 sample.
//!
//! Note: Vol/loop sanitation is done in the last stage of sample loading,
//! so you don't need to do that here. Do NOT close the file handle!

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ffi::c_void;
use std::ptr::addr_of_mut;

use super::common::*;
use super::smp_common::has_extension;
use crate::ft2_audio_decode::{
    ft2rs_decode_flac, ft2rs_decode_mp3, ft2rs_decode_ogg, ft2rs_pcm_free, Ft2rsPcm, DECODE_ERR_MEMORY, DECODE_OK,
};
use crate::ft2_replayer::{setSampleC4Hz, LOOP_FORWARD, LOOP_PINGPONG, SAMPLE_16BIT};
use crate::ft2_structs::Unichar;

#[inline]
fn mp3_hdr_get_layer(h: &[u8]) -> u8 {
    (h[1] >> 1) & 3
}
#[inline]
fn mp3_hdr_get_bitrate(h: &[u8]) -> u8 {
    h[2] >> 4
}
#[inline]
fn mp3_hdr_get_sample_rate(h: &[u8]) -> u8 {
    (h[2] >> 2) & 3
}

#[no_mangle]
pub unsafe extern "C" fn detectMP3(f: *mut File, filenameU: *mut Unichar, filenameLen: u32) -> bool {
    // test for .mp3 file extension (format detection is otherwise slightly poor)
    if !has_extension(filenameU, filenameLen, ".mp3") {
        return false;
    }

    let mut h = [0u8; 10];
    read_bytes(f, &mut h);

    // skip IDv3 tag, if found
    if &h[0..3] == b"ID3"
        && !((h[5] & 15) != 0 || (h[6] & 0x80) != 0 || (h[7] & 0x80) != 0 || (h[8] & 0x80) != 0 || (h[9] & 0x80) != 0)
    {
        let mut bytesToSkip: u32 = (((h[6] & 0x7F) as u32) << 21)
            | (((h[7] & 0x7F) as u32) << 14)
            | (((h[8] & 0x7F) as u32) << 7)
            | (h[9] & 0x7F) as u32;
        if h[5] & 16 != 0 {
            bytesToSkip += 10; // footer present
        }

        seek(f, 10 + bytesToSkip as i64, SEEK_SET);

        h[0..4].fill(0);
        read_bytes(f, &mut h[0..4]);
    }

    let result = h[0] == 0xFF
        && ((h[1] & 0xF0) == 0xF0 || (h[1] & 0xFE) == 0xE2)
        && mp3_hdr_get_layer(&h) != 0
        && mp3_hdr_get_bitrate(&h) != 15
        && mp3_hdr_get_sample_rate(&h) != 3;

    rewind(f);
    result
}

unsafe fn detect_magic(f: *mut File, magic: &[u8; 4]) -> bool {
    let mut h = [0u8; 4];
    read_bytes(f, &mut h);

    let result = &h == magic;

    rewind(f);
    result
}

#[no_mangle]
pub unsafe extern "C" fn detectFLAC(f: *mut File, filenameU: *mut Unichar, filenameLen: u32) -> bool {
    // test for .flac file extension (format detection is otherwise quite poor)
    has_extension(filenameU, filenameLen, ".flac") && detect_magic(f, b"fLaC")
}

#[no_mangle]
pub unsafe extern "C" fn detectOGG(f: *mut File, filenameU: *mut Unichar, filenameLen: u32) -> bool {
    // test for .ogg file extension (format detection is otherwise quite poor)
    has_extension(filenameU, filenameLen, ".ogg") && detect_magic(f, b"OggS")
}

type DecodeFn = extern "C" fn(*const u8, usize, *mut Ft2rsPcm) -> i32;

unsafe fn load_compressed(f: *mut File, filesize: u32, decode_func: DecodeFn, format_name: &str) -> bool {
    let s = addr_of_mut!(tmpSmp);

    let fileBuffer = malloc(filesize as usize) as *mut u8;
    if fileBuffer.is_null() {
        msg_box("Not enough memory!");
        return false;
    }

    if fread(fileBuffer as *mut c_void, 1, filesize as usize, f) != filesize as usize {
        free(fileBuffer as *mut c_void);
        msg_box("General I/O error during loading! Is the file in use?");
        return false;
    }

    let mut pcm: Ft2rsPcm = std::mem::zeroed();
    let result = decode_func(fileBuffer, filesize as usize, &mut pcm);
    free(fileBuffer as *mut c_void);

    if result != DECODE_OK {
        if result == DECODE_ERR_MEMORY {
            msg_box("Not enough memory!");
        } else {
            msg_box("Error loading sample: The sample is empty or corrupt!");
        }

        return false;
    }

    if pcm.channels != 1 && pcm.channels != 2 {
        ft2rs_pcm_free(&mut pcm);
        msg_box(&format!("Error loading sample: Only mono/stereo {format_name}s are supported!"));
        return false;
    }

    if pcm.bit_depth != 8 && pcm.bit_depth != 16 && pcm.bit_depth != 24 {
        ft2rs_pcm_free(&mut pcm);
        msg_box(&format!("Error loading sample: Only {format_name}s with a bitdepth of 8/16/24 are supported!"));
        return false;
    }

    let mut stereoAction: i16 = -1;
    if pcm.channels == 2 {
        stereoAction = ask_stereo_action();
    }

    let frames = pcm.frames.min(MAX_SAMPLE_LEN as u64);

    let length = frames as u32;
    let sample16Bit = pcm.bit_depth >= 16;

    if !allocateSmpData(s, length as i32, sample16Bit) {
        ft2rs_pcm_free(&mut pcm);
        msg_box("Not enough memory!");
        return false;
    }

    let shift: i32 = if sample16Bit { pcm.bit_depth as i32 - 16 } else { 0 };
    let mut src = pcm.data as *const i32;

    // (the decoder returns frames*channels samples, and length <= frames)
    if pcm.channels == 2 && stereoAction == STEREO_SAMPLE_MIX_TO_MONO {
        if sample16Bit {
            let dst16 = (*s).dataPtr as *mut i16;
            for i in 0..length as usize {
                dst16.add(i).write_unaligned(((*src).wrapping_add(*src.add(1)) >> (shift + 1)) as i16);
                src = src.add(2);
            }
        } else {
            let dst8 = (*s).dataPtr;
            for i in 0..length as usize {
                *dst8.add(i) = ((*src).wrapping_add(*src.add(1)) >> 1) as i8;
                src = src.add(2);
            }
        }
    } else {
        let step = pcm.channels as usize;
        if pcm.channels == 2 && stereoAction == STEREO_SAMPLE_READ_RIGHT_CHANNEL {
            src = src.add(1);
        }

        if sample16Bit {
            let dst16 = (*s).dataPtr as *mut i16;
            for i in 0..length as usize {
                dst16.add(i).write_unaligned((*src >> shift) as i16);
                src = src.add(step);
            }
        } else {
            let dst8 = (*s).dataPtr;
            for i in 0..length as usize {
                *dst8.add(i) = *src as i8;
                src = src.add(step);
            }
        }
    }

    (*s).length = length as i32;
    (*s).volume = if pcm.has_volume { pcm.volume } else { 64 };
    (*s).panning = if pcm.has_panning { pcm.panning } else { 128 };
    if sample16Bit {
        (*s).flags |= SAMPLE_16BIT;
    }

    if pcm.has_loop {
        (*s).loopStart = pcm.loop_start as i32;
        (*s).loopLength = pcm.loop_length as i32;
        (*s).flags |= if pcm.loop_pingpong { LOOP_PINGPONG } else { LOOP_FORWARD };
    }

    setSampleC4Hz(s, pcm.sample_rate as f64);

    ft2rs_pcm_free(&mut pcm);
    true
}

#[no_mangle]
pub unsafe extern "C" fn loadMP3(f: *mut File, filesize: u32) -> bool {
    load_compressed(f, filesize, ft2rs_decode_mp3, "MP3")
}

#[no_mangle]
pub unsafe extern "C" fn loadFLAC(f: *mut File, filesize: u32) -> bool {
    load_compressed(f, filesize, ft2rs_decode_flac, "FLAC")
}

#[no_mangle]
pub unsafe extern "C" fn loadOGG(f: *mut File, filesize: u32) -> bool {
    load_compressed(f, filesize, ft2rs_decode_ogg, "OGG")
}
