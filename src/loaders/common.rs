//! Shared plumbing for the module and sample loaders.
//!
//! The loaders read through C's stdio (`FILE*`) exactly like the C did, so
//! short reads, EOF and seeking behave identically on truncated or corrupt
//! files (the C drivers in `ft2_module_loader.c` / `ft2_sample_loader.c`
//! open the file and pass the `FILE*` in). On-disk headers are read into
//! byte arrays the size of the packed C structs and decoded with the
//! `le*`/`be*` helpers.
//!
//! Loader results go into the C-owned temporary globals (`songTmp`,
//! `instrTmp`, `patternTmp`, ... for modules; `tmpSmp` for samples), which
//! the drivers then hand to the replayer. Instruments, patterns and sample
//! data are allocated with the C helpers so C can free them.

#![allow(non_upper_case_globals, non_snake_case, dead_code)]

use std::ffi::{c_char, c_int, c_long, c_void, CString};

use crate::ft2_replayer::Sample;
pub use crate::ft2_sample_ed::{allocateSmpData, freeSmpData, reallocateSmpData};

pub type File = c_void;

// the drivers' globals and helpers (ft2_module_loader.c / ft2_sample_loader.c)
pub use super::driver::{
    allocateTmpInstr, allocateTmpPatt, clearUnusedChannels, instrTmp, patternNumRowsTmp, patternTmp,
    smpFilenameSet, songTmp, tmpBuffer, tmpLinearPeriodsFlag, tmpPatternEmpty, tmpSmp,
};

pub const SEEK_SET: c_int = 0;
pub const SEEK_CUR: c_int = 1;
pub const SEEK_END: c_int = 2;

pub const MAX_SAMPLE_LEN: i32 = 0x3FFFFFFF;
pub const SAMPLE_ADPCM: u8 = 64; // not an existing flag, but used by loader
pub const INSTR_HEADER_SIZE: usize = 263;

// stereo sample request answers (ft2_sample_loader.h)
pub const STEREO_SAMPLE_READ_LEFT_CHANNEL: i16 = 1;
pub const STEREO_SAMPLE_READ_RIGHT_CHANNEL: i16 = 2;
pub const STEREO_SAMPLE_MIX_TO_MONO: i16 = 3;

extern "C" {
    pub fn fread(ptr: *mut c_void, size: usize, n: usize, f: *mut File) -> usize;
    pub fn fseek(f: *mut File, offset: c_long, whence: c_int) -> c_int;
    pub fn ftell(f: *mut File) -> c_long;
    pub fn feof(f: *mut File) -> c_int;
    pub fn fgetc(f: *mut File) -> c_int;
    pub fn rewind(f: *mut File);

    pub fn malloc(size: usize) -> *mut c_void;
    pub fn calloc(n: usize, size: usize) -> *mut c_void;
    pub fn free(p: *mut c_void);

    // sample data (ft2_sample_ed.c)
}

/// The message box the loaders use (set by the loader driver: the
/// thread-safe variant while loading in a thread). Text only: the C's was a
/// printf-style variadic function pointer; the Rust loaders format the text.
pub static mut loaderMsgBox: Option<unsafe extern "C" fn(text: *const c_char)> = None;

/// The yes/no style request the loaders use (set by the loader driver).
#[no_mangle]
pub static mut loaderSysReq: Option<
    unsafe extern "C" fn(type_: i16, headline: *const c_char, text: *const c_char, cb: Option<extern "C" fn()>) -> i16,
> = None;

/// `loaderMsgBox(text)`
pub unsafe fn msg_box(text: &str) {
    if let Some(f) = loaderMsgBox {
        let s = CString::new(text.replace('\0', "")).unwrap_or_default();
        f(s.as_ptr());
    }
}

/// `loaderSysReq(type, headline, text, NULL)`
pub unsafe fn sys_req(type_: i16, headline: &str, text: &str) -> i16 {
    match loaderSysReq {
        Some(f) => {
            let h = CString::new(headline).unwrap_or_default();
            let t = CString::new(text).unwrap_or_default();
            f(type_, h.as_ptr(), t.as_ptr(), None)
        }
        None => 0,
    }
}

/// The stereo prompt used by several sample loaders.
pub unsafe fn ask_stereo_action() -> i16 {
    sys_req(4, "System request", "This is a stereo sample. Which channel do you want to read?")
}

/// `fread(buf, 1, len, f)`: bytes actually read.
#[inline]
pub unsafe fn read_bytes(f: *mut File, buf: &mut [u8]) -> usize {
    fread(buf.as_mut_ptr() as *mut c_void, 1, buf.len(), f)
}

/// `fread(buf, len, 1, f) == 1`: all-or-nothing (bytes are still copied on a short read, like C).
#[inline]
pub unsafe fn read_exact(f: *mut File, buf: &mut [u8]) -> bool {
    if buf.is_empty() {
        return false; // fread with size 0 returns 0
    }
    fread(buf.as_mut_ptr() as *mut c_void, buf.len(), 1, f) == 1
}

#[inline]
pub unsafe fn seek(f: *mut File, offset: i64, whence: c_int) -> c_int {
    fseek(f, offset as c_long, whence)
}

#[inline]
pub unsafe fn tell(f: *mut File) -> i64 {
    ftell(f) as i64
}

#[inline]
pub unsafe fn eof(f: *mut File) -> bool {
    feof(f) != 0
}

/// `(uint8_t)fgetc(f)` (EOF becomes 0xFF, like the C did)
#[inline]
pub unsafe fn getc_u8(f: *mut File) -> u8 {
    fgetc(f) as u8
}

/// Reads a little-endian value into `*v` (left unchanged on a short read,
/// like C's `fread(&v, sizeof v, 1, f)`); returns whether it was read.
macro_rules! read_le_impl {
    ($name:ident, $t:ty) => {
        #[inline]
        pub unsafe fn $name(f: *mut File, v: &mut $t) -> bool {
            let mut b = v.to_le_bytes();
            let ok = read_exact(f, &mut b);
            *v = <$t>::from_le_bytes(b);
            ok
        }
    };
}
read_le_impl!(read_u8, u8);
read_le_impl!(read_i8, i8);
read_le_impl!(read_u16, u16);
read_le_impl!(read_i16, i16);
read_le_impl!(read_u32, u32);
read_le_impl!(read_i32, i32);

// Field decoding from header byte arrays.
#[inline]
pub fn le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
#[inline]
pub fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
#[inline]
pub fn be16(b: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([b[o], b[o + 1]])
}
#[inline]
pub fn be32(b: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// `memcpy(dst, src, n)` for `char` name fields.
#[inline]
pub fn copy_name(dst: &mut [c_char], src: &[u8], n: usize) {
    for i in 0..n {
        dst[i] = src[i] as c_char;
    }
}

/// Sample length in bytes (`SAMPLE_LENGTH_BYTES`).
#[inline]
pub fn sample_length_bytes(s: &Sample) -> i32 {
    if s.flags & crate::ft2_replayer::SAMPLE_16BIT != 0 {
        s.length.wrapping_mul(2)
    } else {
        s.length
    }
}

/// `isdigit()` for the C locale.
#[inline]
pub fn is_digit(c: u8) -> bool {
    c.is_ascii_digit()
}
