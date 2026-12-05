//! Code page 850 <-> UTF-8/UTF-16 conversion (port of `ft2_unicode.c`).
//!
//! FT2 text (song/instrument names, the GUI font) is CP850. The C version
//! used iconv on Unix and MultiByteToWideChar/WideCharToMultiByte on
//! Windows; this uses a built-in table on every platform, so results no
//! longer depend on the libc's iconv (glibc/musl/macOS all differed).
//!
//! All returned strings are `malloc`'d (C callers `free()` them), and like
//! the C version, NULL is returned for NULL or empty input.
//!
//! Characters with no CP850 equivalent are transliterated where obvious
//! (accents stripped, typographic quotes/dashes simplified), otherwise
//! become `?`. Input is NFC-normalized first, so macOS's decomposed
//! filenames convert correctly (the C code used iconv's "UTF-8-MAC").

#![allow(non_snake_case)]

use std::ffi::{c_char, c_void, CStr};

use unicode_normalization::UnicodeNormalization;

extern "C" {
    fn malloc(size: usize) -> *mut c_void;
}

/// Unicode code points for CP850 bytes 0x80..=0xFF. Bytes below 0x80 are ASCII
/// (0x01..=0x1F are control characters, as with iconv and Windows).
/// Checked against iconv's "850" table.
const CP850_HIGH: [char; 128] = [
    '\u{00C7}', '\u{00FC}', '\u{00E9}', '\u{00E2}', '\u{00E4}', '\u{00E0}', '\u{00E5}', '\u{00E7}',
    '\u{00EA}', '\u{00EB}', '\u{00E8}', '\u{00EF}', '\u{00EE}', '\u{00EC}', '\u{00C4}', '\u{00C5}',
    '\u{00C9}', '\u{00E6}', '\u{00C6}', '\u{00F4}', '\u{00F6}', '\u{00F2}', '\u{00FB}', '\u{00F9}',
    '\u{00FF}', '\u{00D6}', '\u{00DC}', '\u{00F8}', '\u{00A3}', '\u{00D8}', '\u{00D7}', '\u{0192}',
    '\u{00E1}', '\u{00ED}', '\u{00F3}', '\u{00FA}', '\u{00F1}', '\u{00D1}', '\u{00AA}', '\u{00BA}',
    '\u{00BF}', '\u{00AE}', '\u{00AC}', '\u{00BD}', '\u{00BC}', '\u{00A1}', '\u{00AB}', '\u{00BB}',
    '\u{2591}', '\u{2592}', '\u{2593}', '\u{2502}', '\u{2524}', '\u{00C1}', '\u{00C2}', '\u{00C0}',
    '\u{00A9}', '\u{2563}', '\u{2551}', '\u{2557}', '\u{255D}', '\u{00A2}', '\u{00A5}', '\u{2510}',
    '\u{2514}', '\u{2534}', '\u{252C}', '\u{251C}', '\u{2500}', '\u{253C}', '\u{00E3}', '\u{00C3}',
    '\u{255A}', '\u{2554}', '\u{2569}', '\u{2566}', '\u{2560}', '\u{2550}', '\u{256C}', '\u{00A4}',
    '\u{00F0}', '\u{00D0}', '\u{00CA}', '\u{00CB}', '\u{00C8}', '\u{0131}', '\u{00CD}', '\u{00CE}',
    '\u{00CF}', '\u{2518}', '\u{250C}', '\u{2588}', '\u{2584}', '\u{00A6}', '\u{00CC}', '\u{2580}',
    '\u{00D3}', '\u{00DF}', '\u{00D4}', '\u{00D2}', '\u{00F5}', '\u{00D5}', '\u{00B5}', '\u{00FE}',
    '\u{00DE}', '\u{00DA}', '\u{00DB}', '\u{00D9}', '\u{00FD}', '\u{00DD}', '\u{00AF}', '\u{00B4}',
    '\u{00AD}', '\u{00B1}', '\u{2017}', '\u{00BE}', '\u{00B6}', '\u{00A7}', '\u{00F7}', '\u{00B8}',
    '\u{00B0}', '\u{00A8}', '\u{00B7}', '\u{00B9}', '\u{00B3}', '\u{00B2}', '\u{25A0}', '\u{00A0}',
];

/// CP850 byte -> char (0 maps to NUL).
#[inline]
pub fn cp850_to_char(b: u8) -> char {
    if b < 0x80 {
        b as char
    } else {
        CP850_HIGH[(b - 0x80) as usize]
    }
}

/// Exact char -> CP850 byte, if representable.
#[inline]
pub fn char_to_cp850_exact(c: char) -> Option<u8> {
    if (c as u32) < 0x80 {
        return Some(c as u8);
    }
    CP850_HIGH.iter().position(|&x| x == c).map(|i| 0x80 + i as u8)
}

/// Append the CP850 form of `c`, transliterating when there's no exact match.
fn push_cp850(out: &mut Vec<u8>, c: char) {
    if let Some(b) = char_to_cp850_exact(c) {
        out.push(b);
        return;
    }

    let simple: Option<&[u8]> = match c {
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{2032}' => Some(b"'"),
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{2033}' => Some(b"\""),
        '\u{2010}'..='\u{2015}' | '\u{2212}' => Some(b"-"),
        '\u{2026}' => Some(b"..."),
        '\u{20AC}' => Some(b"EUR"),
        '\u{00A0}' | '\u{2000}'..='\u{200A}' => Some(b" "),
        _ => None,
    };
    if let Some(s) = simple {
        out.extend_from_slice(s);
        return;
    }

    // Strip diacritics: use the base character of the canonical decomposition.
    if let Some(base) = c.to_string().nfd().next() {
        if base != c {
            if let Some(b) = char_to_cp850_exact(base) {
                out.push(b);
                return;
            }
        }
    }

    out.push(b'?');
}

/// Unicode text -> CP850 bytes (no NUL).
pub fn str_to_cp850(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for c in s.nfc() {
        push_cp850(&mut out, c);
    }
    out
}

/// CP850 bytes -> UTF-8 string.
pub fn cp850_to_string(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| cp850_to_char(b)).collect()
}

/// "Remove illegal characters (only allow certain nordic ones)": control
/// characters and every high character except the Nordic letters become a
/// space. Applied to text that is drawn with FT2's font.
pub fn remove_illegal_chars(bytes: &mut [u8]) {
    const ALLOWED_HIGH: [u8; 10] = [
        0x84, 0x94, 0x86, 0x8E, 0x99, // ä ö å Ä Ö
        0x8F, 0x9B, 0x9D, 0x91, 0x92, // Å ø Ø æ Æ
    ];
    for b in bytes.iter_mut() {
        let illegal = (*b != 0 && *b < 32) || (*b >= 0x80 && !ALLOWED_HIGH.contains(b));
        if illegal {
            *b = b' ';
        }
    }
}

/// Copy into a `malloc`'d buffer with a terminator of `T::default()`.
fn to_malloc<T: Copy + Default>(v: &[T]) -> *mut T {
    let n = v.len() + 1;
    unsafe {
        let p = malloc(n * std::mem::size_of::<T>()) as *mut T;
        if p.is_null() {
            return p;
        }
        std::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len());
        p.add(v.len()).write(T::default());
        p
    }
}

/// Borrow a non-empty C string, or None for NULL/empty.
unsafe fn c_bytes<'a>(src: *const c_char) -> Option<&'a [u8]> {
    if src.is_null() {
        return None;
    }
    let b = CStr::from_ptr(src).to_bytes();
    (!b.is_empty()).then_some(b)
}

fn utf8_to_cp850_bytes(b: &[u8], remove_illegal: bool) -> Vec<u8> {
    // Invalid UTF-8 becomes U+FFFD -> '?' (iconv returned NULL for the whole string)
    let mut out = str_to_cp850(&String::from_utf8_lossy(b));
    if remove_illegal {
        remove_illegal_chars(&mut out);
    }
    out
}

/// # Safety
/// `src` must be NULL or a valid NUL-terminated string.
pub unsafe fn cp850ToUtf8(src: *const c_char) -> *mut c_char {
    match c_bytes(src) {
        Some(b) => to_malloc(cp850_to_string(b).as_bytes()) as *mut c_char,
        None => std::ptr::null_mut(),
    }
}

/// # Safety
/// `src` must be NULL or a valid NUL-terminated string.
pub unsafe fn utf8ToCp850(src: *const c_char, removeIllegalChars: bool) -> *mut c_char {
    match c_bytes(src) {
        Some(b) => to_malloc(&utf8_to_cp850_bytes(b, removeIllegalChars)) as *mut c_char,
        None => std::ptr::null_mut(),
    }
}

/// `UNICHAR` is `wchar_t` (UTF-16) on Windows.
// `Unichar` text (UTF-16 on Windows, UTF-8 elsewhere) to and from CP850
#[cfg(not(windows))]
pub use self::{cp850ToUtf8 as cp850ToUnichar, utf8ToCp850 as unicharToCp850};
#[cfg(windows)]
pub use wide::{cp850ToUnichar, unicharToCp850};
#[cfg(windows)]
mod wide {
    use super::*;

    /// # Safety
    /// `src` must be NULL or a valid NUL-terminated string.
    pub unsafe fn cp850ToUnichar(src: *const c_char) -> *mut u16 {
        match c_bytes(src) {
            Some(b) => {
                let w: Vec<u16> = cp850_to_string(b).encode_utf16().collect();
                to_malloc(&w)
            }
            None => std::ptr::null_mut(),
        }
    }

    /// # Safety
    /// `src` must be NULL or a valid NUL-terminated wide string.
    pub unsafe fn unicharToCp850(src: *const u16, removeIllegalChars: bool) -> *mut c_char {
        if src.is_null() {
            return std::ptr::null_mut();
        }
        let mut len = 0;
        while *src.add(len) != 0 {
            len += 1;
        }
        if len == 0 {
            return std::ptr::null_mut();
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(src, len));
        let mut out = str_to_cp850(&s);
        if removeIllegalChars {
            remove_illegal_chars(&mut out);
        }
        to_malloc(&out) as *mut c_char
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    extern "C" {
        fn free(p: *mut c_void);
    }

    fn c_utf8_to_cp850(s: &[u8], remove: bool) -> Option<Vec<u8>> {
        let c = CString::new(s).unwrap();
        let p = unsafe { utf8ToCp850(c.as_ptr(), remove) };
        if p.is_null() {
            return None;
        }
        let v = unsafe { CStr::from_ptr(p) }.to_bytes().to_vec();
        unsafe { free(p as *mut c_void) };
        Some(v)
    }

    fn c_cp850_to_utf8(s: &[u8]) -> Option<String> {
        let c = CString::new(s).unwrap();
        let p = unsafe { cp850ToUtf8(c.as_ptr()) };
        if p.is_null() {
            return None;
        }
        let v = unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_owned();
        unsafe { free(p as *mut c_void) };
        Some(v)
    }

    #[test]
    fn round_trips_every_byte() {
        let all: Vec<u8> = (1..=255).collect();
        let utf8 = c_cp850_to_utf8(&all).unwrap();
        assert_eq!(c_utf8_to_cp850(utf8.as_bytes(), false).unwrap(), all);
    }

    #[test]
    fn box_drawing_is_not_truncated() {
        // The C version NUL-terminated at the wrong offset (remaining iconv
        // space), which cut 3-byte UTF-8 output short: "███" became "█".
        assert_eq!(c_cp850_to_utf8(&[0xDB, 0xDB, 0xDB]).unwrap(), "███");
    }

    #[test]
    fn empty_and_null_give_null() {
        assert!(c_cp850_to_utf8(b"").is_none());
        assert!(c_utf8_to_cp850(b"", true).is_none());
        assert!(unsafe { cp850ToUtf8(std::ptr::null()) }.is_null());
    }

    #[test]
    fn decomposed_input_is_composed() {
        // macOS filenames: "a" + COMBINING DIAERESIS -> ä (0x84)
        assert_eq!(c_utf8_to_cp850("Ba\u{0308}r".as_bytes(), false).unwrap(), b"B\x84r");
    }

    #[test]
    fn transliteration() {
        assert_eq!(c_utf8_to_cp850("őű".as_bytes(), false).unwrap(), b"ou");
        assert_eq!(c_utf8_to_cp850("“x”—…".as_bytes(), false).unwrap(), b"\"x\"-...");
        assert_eq!(c_utf8_to_cp850("日本".as_bytes(), false).unwrap(), b"??");
        assert_eq!(c_utf8_to_cp850(b"a\xFFb", false).unwrap(), b"a?b");
    }

    #[test]
    fn illegal_chars_become_spaces_except_nordic() {
        assert_eq!(c_utf8_to_cp850("äöåÄÖÅøØæÆ".as_bytes(), true).unwrap(), b"\x84\x94\x86\x8E\x99\x8F\x9B\x9D\x91\x92");
        assert_eq!(c_utf8_to_cp850("é\tx█".as_bytes(), true).unwrap(), b"  x ");
    }
}
