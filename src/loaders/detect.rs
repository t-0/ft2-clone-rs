//! Module and sample format detection (ported from the static
//! `detectModule()` / `detectSample()` in the C loader drivers, which now
//! call these).

#![allow(non_snake_case)]

use super::common::*;
use crate::ft2_structs::Unichar;

// module formats (ft2_module_loader.c)
pub const FORMAT_UNKNOWN: i8 = 0;
pub const FORMAT_POSSIBLY_STK: i8 = 1;
pub const FORMAT_XM: i8 = 2;
pub const FORMAT_MOD: i8 = 3;
pub const FORMAT_S3M: i8 = 4;
pub const FORMAT_STM: i8 = 5;
pub const FORMAT_DIGI: i8 = 6;
pub const FORMAT_BEM: i8 = 7;
pub const FORMAT_IT: i8 = 8;

// sample formats (ft2_sample_loader.c)
pub const SMP_FORMAT_UNKNOWN: i8 = 0;
pub const SMP_FORMAT_IFF: i8 = 1;
pub const SMP_FORMAT_WAV: i8 = 2;
pub const SMP_FORMAT_AIFF: i8 = 3;
pub const SMP_FORMAT_FLAC: i8 = 4;
pub const SMP_FORMAT_OGG: i8 = 5;
pub const SMP_FORMAT_MP3: i8 = 6;
pub const SMP_FORMAT_BRR: i8 = 7;

extern "C" {
    fn detectBEM(f: *mut File) -> bool;
    fn detectFLAC(f: *mut File, filenameU: *mut Unichar, filenameLen: u32) -> bool;
    fn detectOGG(f: *mut File, filenameU: *mut Unichar, filenameLen: u32) -> bool;
    fn detectMP3(f: *mut File, filenameU: *mut Unichar, filenameLen: u32) -> bool;
    fn detectBRR(f: *mut File, filenameU: *mut Unichar, filenameLen: u32) -> bool;
}

/// Crude module detection. These aren't always accurate detections!
#[no_mangle]
pub unsafe extern "C" fn ft2rs_detectModule(f: *mut File) -> i8 {
    let mut d = [0u8; 256];
    let mut id = [0u8; 4];

    seek(f, 0, SEEK_END);
    let file_length = tell(f) as u32;
    rewind(f);

    read_bytes(f, &mut d);
    seek(f, 1080, SEEK_SET); // MOD ID
    read_bytes(f, &mut id);
    rewind(f);

    // BEM ("UN05", from XM only, MikMod)
    if detectBEM(f) {
        return FORMAT_BEM;
    }

    // DIGI Booster (non-Pro)
    if &d[0..20] == b"DIGI Booster module\0" && (1..=8).contains(&d[0x19]) {
        return FORMAT_DIGI;
    }

    // Scream Tracker 3 S3M (and compatible trackers)
    if &d[0x2C..0x30] == b"SCRM" && d[0x1D] == 16 {
        return FORMAT_S3M;
    }

    // Scream Tracker 2 STM
    let stm_id = &d[0x14..0x1C];
    if (stm_id == b"!Scream!" || stm_id == b"BMOD2STM" || stm_id == b"WUZAMOD!" || stm_id == b"SWavePro") && d[0x1D] == 2 {
        return FORMAT_STM;
    }

    // Generic multi-channel MOD (1..9 channels): xCHN
    if is_digit(id[0]) && id[0] != b'0' && &id[1..4] == b"CHN" {
        return FORMAT_MOD;
    }

    // Digital Tracker (Atari Falcon): FA0x (x=4..8)
    if &id[0..3] == b"FA0" && (b'4'..=b'8').contains(&id[3]) {
        return FORMAT_MOD;
    }

    // Generic multi-channel MOD (10..99 channels): xxCH / xxCN
    if is_digit(id[0]) && is_digit(id[1]) && id[0] != b'0' && id[2] == b'C' && (id[3] == b'H' || id[3] == b'N') {
        return FORMAT_MOD;
    }

    // ProTracker and generic MOD formats
    const MOD_IDS: [&[u8; 4]; 16] = [
        b"M.K.", b"M!K!", b"NSMS", b"LARD", b"PATT", b"FLT4", b"FLT8", b"EXO4", b"EXO8", b"N.T.", b"M&K!", b"FEST",
        b"CD61", b"CD81", b"OKTA", b"OCTA",
    ];
    if MOD_IDS.iter().any(|m| **m == id) {
        return FORMAT_MOD;
    }

    // Impulse Tracker and compatible trackers
    if &d[0..4] == b"IMPM" && d[0x1D] == 0 {
        return FORMAT_IT;
    }

    // Fasttracker II XM and compatible trackers. Note: This test can falsely be
    // true for STK modules (and non-supported files) where the first 17 bytes
    // start with "Extended Module: ". This is unlikely to happen.
    if &d[0..17] == b"Extended Module: " {
        return FORMAT_XM;
    }

    // Lastly, we assume that the file is either a 15-sample STK or an
    // unsupported file. Let's assume it's an STK and do some sanity checks.
    // If they fail, we have an unsupported file.

    // minimum and maximum (?) possible size for a supported STK
    if !(1624..=984634).contains(&file_length) {
        return FORMAT_UNKNOWN;
    }

    // test STK numOrders+BPM for illegal values
    seek(f, 470, SEEK_SET);
    d[0] = 0;
    d[1] = 0;
    read_bytes(f, &mut d[..2]);
    rewind(f);

    if d[0] <= 128 && d[1] <= 220 {
        return FORMAT_POSSIBLY_STK;
    }

    FORMAT_UNKNOWN
}

/// Crude sample detection. These aren't always accurate detections!
#[no_mangle]
pub unsafe extern "C" fn ft2rs_detectSample(f: *mut File, filenameU: *mut Unichar, filenameLen: u32) -> i8 {
    let mut d = [0u8; 512];

    let old_pos = tell(f) as u32;
    rewind(f);
    read_bytes(f, &mut d);
    seek(f, old_pos as i64, SEEK_SET);

    if detectFLAC(f, filenameU, filenameLen) {
        return SMP_FORMAT_FLAC;
    }

    if detectOGG(f, filenameU, filenameLen) {
        return SMP_FORMAT_OGG;
    }

    if detectMP3(f, filenameU, filenameLen) {
        return SMP_FORMAT_MP3;
    }

    if &d[0..4] == b"FORM" && (&d[8..12] == b"8SVX" || &d[8..12] == b"16SV") {
        return SMP_FORMAT_IFF;
    }

    if &d[0..4] == b"RIFF" && &d[8..12] == b"WAVE" {
        return SMP_FORMAT_WAV;
    }

    if &d[0..4] == b"FORM" && (&d[8..12] == b"AIFF" || &d[8..12] == b"AIFC") {
        return SMP_FORMAT_AIFF;
    }

    if detectBRR(f, filenameU, filenameLen) {
        return SMP_FORMAT_BRR;
    }

    SMP_FORMAT_UNKNOWN
}
