//! Helpers shared by the sample loaders (WAV, AIFF, ...).
//!
//! Sample data is accessed through raw pointers with unaligned reads and
//! writes: `dataPtr` is `origDataPtr + SMP_DAT_OFFSET` (odd), and the C
//! loaders convert the data in place through `int16_t*`/`int32_t*`/`float*`
//! casts of it.

#![allow(non_snake_case)]

use std::ffi::{c_char, c_int};

use super::common::*;
use crate::ft2_structs::Unichar;

pub use super::driver::{normalize32BitFloatToSigned16Bit, normalize64BitFloatToSigned16Bit, normalizeSigned32Bit};

extern "C" {
    // ft2_sysreqs.c
    pub fn okBoxThreadSafe(type_: i16, headline: *const c_char, text: *const c_char, cb: Option<extern "C" fn()>) -> i16;
}

/// Set when `fread_smp` had to clip a read (where the C overflowed the heap),
/// so the differential tests know not to run the C on that input.
#[cfg(test)]
pub static mut SMP_READ_CLIPPED: bool = false;

/// Set when a loader returns sample data it never wrote (the C does the same:
/// e.g. 64-bit integer WAVs pass its checks but aren't converted), so the
/// differential tests don't compare that data.
#[cfg(test)]
pub static mut SMP_DATA_UNINIT: bool = false;

/// Bytes allocated by `allocateSmpData(s, length, sample16Bit)` (from `dataPtr` on,
/// without the padding; the C does `length <<= 1` on an int32).
#[inline]
pub fn alloc_bytes(length: i32, sample16Bit: bool) -> i64 {
    (if sample16Bit { length.wrapping_shl(1) } else { length }) as i64
}

/// `fread(dst, size, n, f)` into sample data that has `cap` bytes allocated at `dst`.
///
/// Normally `size*n == cap`. When the C's length maths wrapped (e.g. an AIFF
/// SSND chunk shorter than 8 bytes, or an IFF BODY length that wraps the
/// `bodyPtr+bodyLen` check), the C's fread wrote past the allocation (heap
/// overflow). Here the same bytes are read (same file position and return
/// value) but only what fits is stored.
pub unsafe fn fread_smp(dst: *mut i8, size: usize, n: usize, f: *mut File, cap: i64) -> usize {
    let total = size.wrapping_mul(n);
    if total as i64 <= cap {
        return fread(dst as *mut std::ffi::c_void, size, n, f);
    }

    #[cfg(test)]
    {
        SMP_READ_CLIPPED = true;
    }

    if total == 0 {
        return 0;
    }

    let cap = cap.max(0) as usize;
    let mut buf = [0u8; 65536];
    let mut got = 0usize;
    while got < total {
        let want = (total - got).min(buf.len());
        let r = read_bytes(f, &mut buf[..want]);
        if got < cap {
            let k = r.min(cap - got);
            std::ptr::copy_nonoverlapping(buf.as_ptr(), (dst as *mut u8).add(got), k);
        }
        got += r;
        if r < want {
            break;
        }
    }

    got / size
}

/// `p[i]` (unaligned)
#[inline]
pub unsafe fn rd<T: Copy>(p: *const T, i: usize) -> T {
    p.add(i).read_unaligned()
}

/// `p[i] = v` (unaligned)
#[inline]
pub unsafe fn wr<T: Copy>(p: *mut T, i: usize, v: T) {
    p.add(i).write_unaligned(v)
}

/// The loaders' in-place stereo -> mono conversion. `len` is the (already
/// halved) mono length; `silence` is written after the data when reading the
/// right channel or mixing (but not when reading the left channel, like the C).
pub unsafe fn stereo_to_mono<T: Copy>(d: *mut T, len: u32, stereo_action: i16, silence: T, mix: impl Fn(T, T) -> T) {
    let n = len as usize;
    match stereo_action {
        STEREO_SAMPLE_READ_LEFT_CHANNEL => {
            // remove right channel data
            for i in 1..n {
                wr(d, i, rd(d, (i * 2) + 0));
            }
        }

        STEREO_SAMPLE_READ_RIGHT_CHANNEL => {
            // remove left channel data
            for i in 0..n {
                wr(d, i, rd(d, (i * 2) + 1));
            }

            wr(d, n, silence);
        }

        _ => {
            // mix stereo to mono (STEREO_SAMPLE_MIX_TO_MONO and default)
            for i in 0..n {
                wr(d, i, mix(rd(d, (i * 2) + 0), rd(d, (i * 2) + 1)));
            }

            wr(d, n, silence);
        }
    }
}

/// 24-bit (packed, 3 bytes per sample, read to `&dataPtr[length]`) to 32-bit,
/// in place. `msb_first` is AIFF byte order, else WAV.
pub unsafe fn unpack_24bit(data: *mut i8, length: u32, msb_first: bool) {
    let out = data as *mut i32;
    let mut src = (data as *const u8).add(length as usize);
    for i in 0..length as usize {
        let (b0, b1, b2) = (*src, *src.add(1), *src.add(2));
        let v = if msb_first {
            ((b0 as u32) << 24) | ((b1 as u32) << 16) | ((b2 as u32) << 8)
        } else {
            ((b2 as u32) << 24) | ((b1 as u32) << 16) | ((b0 as u32) << 8)
        };
        wr(out, i, v as i32);
        src = src.add(3);
    }
}

/// Stereo -> mono for 32-bit integer data (mixing through 64-bit).
pub unsafe fn stereo_to_mono_s32(d: *mut i32, len: u32, stereo_action: i16) {
    stereo_to_mono(d, len, stereo_action, 0, |a, b| {
        let mut smp64 = a as i64;
        smp64 += b as i64;
        smp64 >>= 1;
        smp64 as i32
    });
}

/// Normalizes 32-bit integer data and converts it to 16-bit, in place.
pub unsafe fn s32_to_s16(data: *mut i8, length: u32) {
    let s32 = data as *mut i32;
    normalizeSigned32Bit(s32, length);

    let ptr16 = data as *mut i16;
    for i in 0..length as usize {
        wr(ptr16, i, (rd(s32, i) >> 16) as i16);
    }
}

/// Normalizes 32-bit float data and converts it to 16-bit, in place.
pub unsafe fn f32_to_s16(data: *mut i8, length: u32) {
    let f = data as *mut f32;
    normalize32BitFloatToSigned16Bit(f, length);

    let ptr16 = data as *mut i16;
    for i in 0..length as usize {
        let smp32 = rd(f, i) as i32; // (normalized: in range, NaN -> 0 like arm64's fcvtzs)
        wr(ptr16, i, smp32 as i16);
    }
}

/// Normalizes 64-bit float data and converts it to 16-bit, in place.
pub unsafe fn f64_to_s16(data: *mut i8, length: u32) {
    let d = data as *mut f64;
    normalize64BitFloatToSigned16Bit(d, length);

    let ptr16 = data as *mut i16;
    for i in 0..length as usize {
        let smp32 = rd(d, i) as i32; // (normalized: in range, NaN -> 0 like arm64's fcvtzs)
        wr(ptr16, i, smp32 as i16);
    }
}

#[cfg(not(windows))]
extern "C" {
    fn strcasecmp(a: *const c_char, b: *const c_char) -> c_int;
}
#[cfg(windows)]
extern "C" {
    fn _wcsicmp(a: *const u16, b: *const u16) -> c_int;
}

/// Case-insensitive test of the filename's extension (`ext` includes the
/// dot): `UNICHAR_STRICMP(&filenameU[filenameLen-extLen], ext) == 0`.
pub unsafe fn has_extension(filenameU: *const Unichar, filenameLen: u32, ext: &str) -> bool {
    let ext_len = ext.len() as u32;
    if filenameLen <= ext_len {
        return false;
    }

    let tail = filenameU.add((filenameLen - ext_len) as usize);

    #[cfg(windows)]
    {
        let mut ext_w = [0u16; 8];
        for (i, b) in ext.bytes().take(7).enumerate() {
            ext_w[i] = b as u16;
        }
        _wcsicmp(tail, ext_w.as_ptr()) == 0
    }
    #[cfg(not(windows))]
    {
        let ext_c = std::ffi::CString::new(ext).unwrap_or_default();
        strcasecmp(tail, ext_c.as_ptr()) == 0
    }
}
