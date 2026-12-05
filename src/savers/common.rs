//! Shared plumbing for the module and sample savers: C stdio writing (so
//! files come out byte-identical to the C savers'), `UNICHAR` file names,
//! and the thread-safe message box.

#![allow(non_upper_case_globals, non_snake_case, dead_code)]

use std::ffi::{c_char, c_int, c_long, c_void, CString};

use crate::ft2_structs::Unichar;

pub type File = c_void;
pub const SEEK_SET: c_int = 0;

extern "C" {
    pub fn fwrite(ptr: *const c_void, size: usize, n: usize, f: *mut File) -> usize;
    pub fn fputc(c: c_int, f: *mut File) -> c_int;
    pub fn fseek(f: *mut File, offset: c_long, whence: c_int) -> c_int;
    pub fn ftell(f: *mut File) -> c_long;
    pub fn fclose(f: *mut File) -> c_int;

    fn okBoxThreadSafe(type_: i16, headline: *const c_char, text: *const c_char, cb: Option<extern "C" fn()>) -> i16;
}

#[cfg(not(windows))]
extern "C" {
    fn fopen(path: *const c_char, mode: *const c_char) -> *mut File;
    fn chdir(path: *const c_char) -> c_int;
    fn strcpy(dst: *mut c_char, src: *const c_char) -> *mut c_char;
}

#[cfg(windows)]
extern "C" {
    fn _wfopen(path: *const u16, mode: *const u16) -> *mut File;
    fn _wchdir(path: *const u16) -> c_int;
    fn wcscpy(dst: *mut u16, src: *const u16) -> *mut u16;
}

/// `UNICHAR_FOPEN(path, mode)`
pub unsafe fn ufopen(path: *const Unichar, mode: &str) -> *mut File {
    #[cfg(not(windows))]
    {
        let m = CString::new(mode).unwrap();
        fopen(path, m.as_ptr())
    }
    #[cfg(windows)]
    {
        let m: Vec<u16> = mode.encode_utf16().chain(std::iter::once(0)).collect();
        _wfopen(path, m.as_ptr())
    }
}

/// `UNICHAR_CHDIR(path)`
pub unsafe fn uchdir(path: *const Unichar) {
    #[cfg(not(windows))]
    chdir(path);
    #[cfg(windows)]
    _wchdir(path);
}

/// `UNICHAR_STRCPY(dst, src)`
pub unsafe fn ustrcpy(dst: *mut Unichar, src: *const Unichar) {
    #[cfg(not(windows))]
    strcpy(dst, src);
    #[cfg(windows)]
    wcscpy(dst, src);
}

pub type OkBoxFn = unsafe extern "C" fn(i16, *const c_char, *const c_char, Option<extern "C" fn()>) -> i16;

/// The message box the savers use (tests swap in a recorder: the real one
/// waits for the GUI thread).
pub static mut OK_BOX: OkBoxFn = okBoxThreadSafe;

/// `okBoxThreadSafe(0, "System message", text, NULL)`
pub unsafe fn system_message(text: &str) {
    let t = CString::new(text).unwrap_or_default();
    OK_BOX(0, c"System message".as_ptr(), t.as_ptr(), None);
}

/// `fwrite(buf, 1, len, f)`: bytes written.
#[inline]
pub unsafe fn write_bytes(f: *mut File, buf: &[u8]) -> usize {
    fwrite(buf.as_ptr() as *const c_void, 1, buf.len(), f)
}

/// `fwrite(buf, len, 1, f) == 1`
#[inline]
pub unsafe fn write_all(f: *mut File, buf: &[u8]) -> bool {
    !buf.is_empty() && fwrite(buf.as_ptr() as *const c_void, buf.len(), 1, f) == 1
}

#[inline]
pub unsafe fn put_u8(f: *mut File, v: u8) {
    fputc(v as c_int, f);
}

#[inline]
pub fn put_le16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}
#[inline]
pub fn put_le32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
#[inline]
pub fn put_be16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_be_bytes());
}

/// Length of a NUL-terminated `char` field, at most `max`.
pub fn c_strlen(s: &[c_char], max: usize) -> usize {
    s.iter().take(max).position(|&c| c == 0).unwrap_or(max.min(s.len()))
}
