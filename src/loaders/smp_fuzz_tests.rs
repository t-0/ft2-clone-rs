//! Differential fuzz tests of the sample loaders: synthesized WAV, AIFF,
//! IFF (8SVX/16SV), BRR and RAW files plus random corruptions/truncations
//! (and, if FT2_TEST_SAMPLE_DIR is set, mutated real WAV/AIFF files) are
//! loaded by both the C (`ref_load*`) and the Rust loaders, and the results
//! must be identical.
//!
//! Inputs where the C reads uninitialized memory are found by running the C
//! twice with different stack/heap garbage: if those two runs differ, the
//! case is counted as "C UB" and not compared. Inputs where the C overflows
//! the heap (the Rust clips the read instead, see `fread_smp`) are detected
//! by the Rust run and not given to the C at all. Where both sides return
//! sample data the loader never wrote (unhandled bit depths that pass the
//! checks, flagged by `SMP_DATA_UNINIT`), everything but the data is compared.
//!
//! FT2_TEST_FUZZ_CASES scales the number of synthesized files (default 3000
//! per format), FT2_TEST_FUZZ_REAL the number of real files per format
//! (default 300; 8 mutations each).

#![allow(static_mut_refs, non_upper_case_globals, non_snake_case)]

use std::collections::BTreeMap;
use std::ffi::{c_char, CString};
use std::path::{Path, PathBuf};

use super::common::*;
use super::ref_tests::{first_diff, install_msg_boxes, sample_view, take_log};
use super::smp_common::{SMP_DATA_UNINIT, SMP_READ_CLIPPED};
use crate::ft2_replayer::Sample;
use crate::ft2_structs::Unichar;

type LoadFn = unsafe extern "C" fn(*mut File, u32) -> bool;
type DetectFn = unsafe extern "C" fn(*mut File, *mut Unichar, u32) -> bool;

extern "C" {
    fn fopen(path: *const c_char, mode: *const c_char) -> *mut File;
    fn fclose(f: *mut File) -> i32;
    fn memset(p: *mut std::ffi::c_void, c: i32, n: usize) -> *mut std::ffi::c_void;

    static mut ft2_testSysReqAnswer: i16;
    static mut ref_tmpSmp: Sample;
    static mut ref_smpFilenameSet: bool;

    fn ref_loadWAV(f: *mut File, filesize: u32) -> bool;
    fn ref_loadAIFF(f: *mut File, filesize: u32) -> bool;
    fn ref_loadIFF(f: *mut File, filesize: u32) -> bool;
    fn ref_loadBRR(f: *mut File, filesize: u32) -> bool;
    fn ref_loadRAW(f: *mut File, filesize: u32) -> bool;

    fn ref_detectBRR(f: *mut File, filenameU: *mut Unichar, filenameLen: u32) -> bool;
    fn ref_detectMP3(f: *mut File, filenameU: *mut Unichar, filenameLen: u32) -> bool;
    fn ref_detectFLAC(f: *mut File, filenameU: *mut Unichar, filenameLen: u32) -> bool;
    fn ref_detectOGG(f: *mut File, filenameU: *mut Unichar, filenameLen: u32) -> bool;
}

fn loaders() -> [(&'static str, LoadFn, LoadFn); 5] {
    [
        ("WAV", super::wav::loadWAV, ref_loadWAV),
        ("AIFF", super::aiff::loadAIFF, ref_loadAIFF),
        ("IFF", super::iff::loadIFF, ref_loadIFF),
        ("BRR", super::brr::loadBRR, ref_loadBRR),
        ("RAW", super::raw::loadRAW, ref_loadRAW),
    ]
}

fn loader(name: &str) -> (&'static str, LoadFn, LoadFn) {
    loaders().into_iter().find(|l| l.0 == name).unwrap()
}

// ---------------------------------------------------------------------------
// random numbers

struct Rng(std::cell::Cell<u64>);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(std::cell::Cell::new(seed))
    }
    fn next(&self) -> u64 {
        // xorshift64*
        let mut x = self.0.get();
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0.set(x);
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn below(&self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
    fn chance(&self, percent: usize) -> bool {
        self.below(100) < percent
    }
    fn pick<T: Copy>(&self, v: &[T]) -> T {
        v[self.below(v.len())]
    }
    fn bytes(&self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

// ---------------------------------------------------------------------------
// file synthesis

/// A file being built, with the offsets of its chunk size fields.
struct Builder {
    b: Vec<u8>,
    sizes: Vec<usize>,
    be: bool,
}

impl Builder {
    fn new(be: bool) -> Self {
        Builder { b: Vec::new(), sizes: Vec::new(), be }
    }
    fn u32(&mut self, v: u32) {
        self.b.extend_from_slice(&if self.be { v.to_be_bytes() } else { v.to_le_bytes() });
    }
    fn size_field(&mut self, v: u32) {
        self.sizes.push(self.b.len());
        self.u32(v);
    }
    fn chunk(&mut self, id: &[u8; 4], data: &[u8], pad: bool) {
        self.b.extend_from_slice(id);
        self.size_field(data.len() as u32);
        self.b.extend_from_slice(data);
        if pad && data.len() & 1 != 0 {
            self.b.push(0);
        }
    }
}

fn le16(v: u16) -> [u8; 2] {
    v.to_le_bytes()
}
fn le32(v: u32) -> [u8; 4] {
    v.to_le_bytes()
}
fn be16(v: u16) -> [u8; 2] {
    v.to_be_bytes()
}
fn be32(v: u32) -> [u8; 4] {
    v.to_be_bytes()
}

/// Random sample data; floats (in the given byte order) when `float_bits` is 32 or 64.
fn sample_data(r: &Rng, len: usize, float_bits: u16, be: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(len + 8);
    let special = |r: &Rng| -> f64 {
        match r.below(40) {
            0 => f64::NAN,
            1 => f64::INFINITY,
            2 => f64::NEG_INFINITY,
            3 => 0.0,
            4 => 1e30,
            _ => (r.next() as i64 as f64) / (i64::MAX as f64) * r.pick(&[1.0, 1.0, 0.5, 2.0, 1e-3]),
        }
    };
    match float_bits {
        32 => {
            while out.len() < len {
                let v = special(r) as f32;
                out.extend_from_slice(&if be { v.to_be_bytes() } else { v.to_le_bytes() });
            }
        }
        64 => {
            while out.len() < len {
                let v = special(r);
                out.extend_from_slice(&if be { v.to_be_bytes() } else { v.to_le_bytes() });
            }
        }
        _ => out = r.bytes(len),
    }
    out.truncate(len);
    out
}

fn gen_wav(r: &Rng) -> Builder {
    let tag = r.pick(&[1u16, 1, 1, 3, 3, 0xFFFE, 0xFFFE, 2, 0x55]);
    let sub = r.pick(&[1u16, 3, 1, 3, 2]);
    let ch = r.pick(&[1u16, 2, 2, 1, 0, 3]);
    let bits = r.pick(&[8u16, 16, 24, 32, 64, 8, 16, 24, 32, 12, 0]);
    let rate = r.pick(&[44100u32, 22050, 8363, 96000, 0, 1, 0xFFFFFFFF, r.next() as u32]);
    let frames = r.below(300);
    let is_float = tag == 3 || (tag == 0xFFFE && sub == 3);
    let data_len = frames * ((bits as usize + 7) / 8) * ch.max(1) as usize + r.pick(&[0, 0, 0, 1, 2, 3]);
    let data = sample_data(r, data_len, if is_float { bits } else { 0 }, false);

    let mut fmt = Vec::new();
    fmt.extend_from_slice(&le16(tag));
    fmt.extend_from_slice(&le16(ch));
    fmt.extend_from_slice(&le32(rate));
    fmt.extend_from_slice(&le32(rate.wrapping_mul(ch as u32 * bits as u32 / 8)));
    fmt.extend_from_slice(&le16(ch * bits / 8));
    fmt.extend_from_slice(&le16(bits));
    if tag == 0xFFFE || r.chance(20) {
        fmt.extend_from_slice(&le16(22));
        fmt.extend_from_slice(&le16(bits));
        fmt.extend_from_slice(&le32(3));
        fmt.extend_from_slice(&le16(sub));
        fmt.extend_from_slice(&r.bytes(14));
    }
    if r.chance(5) {
        fmt.truncate(r.pick(&[2, 4, 14, 15, 16, 18, 20]));
    }

    let mut chunks: Vec<([u8; 4], Vec<u8>)> = vec![(*b"fmt ", fmt), (*b"data", data)];

    if r.chance(50) {
        // smpl
        let mut c = Vec::new();
        for _ in 0..7 {
            c.extend_from_slice(&le32(r.next() as u32 & 0xFFFF));
        }
        let num_loops = r.pick(&[0u32, 1, 1, 1, 1, 2]);
        c.extend_from_slice(&le32(num_loops));
        c.extend_from_slice(&le32(r.pick(&[0u32, 0, 4])));
        for _ in 0..num_loops.max(1) {
            let start = r.pick(&[0u32, 1, r.below(frames + 2) as u32, r.next() as u32]);
            let end = r.pick(&[start, start.wrapping_add(r.below(frames + 2) as u32), frames as u32, (frames as u32).wrapping_sub(1), 0xFFFFFFFF, r.next() as u32]);
            c.extend_from_slice(&le32(0));
            c.extend_from_slice(&le32(r.pick(&[0u32, 0, 1, 2, r.next() as u32])));
            c.extend_from_slice(&le32(start));
            c.extend_from_slice(&le32(end));
            c.extend_from_slice(&le32(0));
            c.extend_from_slice(&le32(0));
        }
        if r.chance(10) {
            c.truncate(r.below(c.len() + 1));
        }
        chunks.push((*b"smpl", c));
    }

    if r.chance(50) {
        // xtra
        let mut c = Vec::new();
        c.extend_from_slice(&le32(r.pick(&[0u32, 0x20, 0x20, 0xFFFFFFFF, r.next() as u32])));
        c.extend_from_slice(&le16(r.pick(&[0u16, 128, 255, 256, 300, 0xFFFF])));
        c.extend_from_slice(&le16(r.pick(&[0u16, 64, 128, 255, 256, 257, 0xFFFF, r.next() as u16])));
        c.extend_from_slice(&r.bytes(r.pick(&[0, 24, 24, 3])));
        if r.chance(10) {
            c.truncate(r.below(c.len() + 1));
        }
        chunks.push((*b"xtra", c));
    }

    if r.chance(50) {
        // LIST/INFO
        let mut c = Vec::new();
        c.extend_from_slice(if r.chance(90) { b"INFO" } else { b"adtl" });
        for _ in 0..r.below(4) {
            let id = r.pick(&[b"INAM", b"INAM", b"ISFT", b"ICMT"]);
            let txt: Vec<u8> = (0..r.below(40)).map(|_| b'a' + r.below(26) as u8).collect();
            c.extend_from_slice(id);
            c.extend_from_slice(&le32(txt.len() as u32));
            c.extend_from_slice(&txt);
            if txt.len() & 1 != 0 && r.chance(80) {
                c.push(0);
            }
        }
        chunks.push((*b"LIST", c));
    }

    for _ in 0..r.below(3) {
        let n = r.below(20);
        chunks.push((r.pick(&[*b"JUNK", *b"fact", *b"cue ", *b"PAD "]), r.bytes(n)));
    }

    // order: usually fmt first
    if r.chance(30) {
        for i in (1..chunks.len()).rev() {
            let j = r.below(i + 1);
            chunks.swap(i, j);
        }
    }

    let mut w = Builder::new(false);
    w.b.extend_from_slice(b"RIFF");
    w.size_field(0);
    w.b.extend_from_slice(b"WAVE");
    let pad = r.chance(90);
    for (id, data) in &chunks {
        w.chunk(id, data, pad);
    }
    let riff_size = (w.b.len() - 8) as u32;
    w.b[4..8].copy_from_slice(&le32(riff_size));
    w
}

/// 80-bit IEEE-754 extended (AIFF sample rate)
fn extended(rate: f64) -> [u8; 10] {
    let mut out = [0u8; 10];
    if rate <= 0.0 || !rate.is_finite() {
        return out;
    }
    let e = rate.log2().floor() as i32;
    let mant = (rate / 2f64.powi(e) * (1u64 << 63) as f64) as u64;
    out[0..2].copy_from_slice(&be16((e + 16383) as u16));
    out[2..10].copy_from_slice(&mant.to_be_bytes());
    out
}

fn gen_aiff(r: &Rng) -> Builder {
    let aifc = r.chance(50);
    let ch = r.pick(&[1u16, 2, 2, 1, 0, 3]);
    let comp: Option<&[u8; 4]> = if aifc || r.chance(10) {
        Some(r.pick(&[b"NONE", b"raw ", b"raw ", b"sowt", b"fl32", b"FL32", b"fl64", b"FL64", b"twos"]))
    } else {
        None
    };
    let is_float = matches!(comp, Some(b"fl32" | b"FL32" | b"fl64" | b"FL64"));
    let bits = if is_float && r.chance(85) {
        if matches!(comp, Some(b"fl32" | b"FL32")) {
            32
        } else {
            64
        }
    } else {
        r.pick(&[8u16, 16, 24, 32, 8, 16, 24, 32, 64, 12, 0])
    };
    let frames = r.below(300);
    let data_len = frames * ((bits as usize + 7) / 8) * ch.max(1) as usize + r.pick(&[0, 0, 0, 1, 2, 3]);
    let data = sample_data(r, data_len, if is_float { bits } else { 0 }, true);

    let mut comm = Vec::new();
    comm.extend_from_slice(&be16(ch));
    comm.extend_from_slice(&be32(frames as u32));
    comm.extend_from_slice(&be16(bits));
    let rate = match r.below(8) {
        0 => {
            let mut b = [0u8; 10];
            b.copy_from_slice(&r.bytes(10));
            b
        }
        1 => [0u8; 10],
        _ => extended(r.pick(&[44100.0, 22050.0, 8363.0, 96000.0, 11025.5, 1.0, 1e9])),
    };
    comm.extend_from_slice(&rate);
    if let Some(c) = comp {
        comm.extend_from_slice(c);
        let name: &[u8] = r.pick(&[b"\x0Enot compressed\x00", b"\x00\x00", b""]);
        comm.extend_from_slice(name);
    }
    if r.chance(5) {
        comm.truncate(r.pick(&[2, 8, 16, 18, 19, 20, 22]));
    }

    let mut ssnd = Vec::new();
    ssnd.extend_from_slice(&be32(if r.chance(90) { 0 } else { r.pick(&[1u32, 4, 0xFFFFFFFF]) }));
    ssnd.extend_from_slice(&be32(0));
    ssnd.extend_from_slice(&data);

    let mut chunks: Vec<([u8; 4], Vec<u8>)> = vec![(*b"COMM", comm), (*b"SSND", ssnd)];
    if aifc {
        chunks.insert(0, (*b"FVER", be32(0xA2805140).to_vec()));
    }
    for _ in 0..r.below(3) {
        let n = r.below(20);
        chunks.push((r.pick(&[*b"NAME", *b"MARK", *b"INST", *b"ANNO", *b"APPL"]), r.bytes(n)));
    }
    if r.chance(30) {
        for i in (1..chunks.len()).rev() {
            let j = r.below(i + 1);
            chunks.swap(i, j);
        }
    }

    let mut w = Builder::new(true);
    w.b.extend_from_slice(b"FORM");
    w.size_field(0);
    w.b.extend_from_slice(if aifc { b"AIFC" } else { b"AIFF" });
    let pad = r.chance(90);
    for (id, data) in &chunks {
        w.chunk(id, data, pad);
    }
    let form_size = (w.b.len() - 8) as u32;
    w.b[4..8].copy_from_slice(&be32(form_size));
    w
}

fn gen_iff(r: &Rng) -> Builder {
    let is16 = r.chance(40);
    let len = r.below(600) + if r.chance(10) { 0 } else { 1 };
    let body = r.bytes(len);

    let mut vhdr = Vec::new();
    let half = |v: usize| if is16 { v * 2 } else { v } as u32;
    let ls = r.pick(&[0u32, half(len / 2), half(len), r.next() as u32]);
    let ll = r.pick(&[0u32, 0, half(len / 2), half(len) - ls.min(half(len)), 1, r.next() as u32]);
    vhdr.extend_from_slice(&be32(ls));
    vhdr.extend_from_slice(&be32(ll));
    vhdr.extend_from_slice(&be32(r.pick(&[0u32, 32])));
    vhdr.extend_from_slice(&be16(r.pick(&[8363u16, 16726, 22050, 44100, 0, 0xFFFF, r.next() as u16])));
    vhdr.push(1); // ctOctave
    vhdr.push(if r.chance(90) { 0 } else { r.pick(&[1u8, 0xFF]) }); // sCompression
    vhdr.extend_from_slice(&be32(r.pick(&[0x10000u32, 64, 0])));
    if r.chance(5) {
        vhdr.truncate(r.pick(&[4, 12, 14, 15, 16, 19]));
    }

    let mut chunks: Vec<([u8; 4], Vec<u8>)> = vec![(*b"VHDR", vhdr), (*b"BODY", body)];
    if r.chance(60) {
        let n: Vec<u8> = (0..r.below(40)).map(|_| b'A' + r.below(26) as u8).collect();
        chunks.push((*b"NAME", n));
    }
    for _ in 0..r.below(3) {
        let n = r.below(20);
        chunks.push((r.pick(&[*b"ANNO", *b"CHAN", *b"(c) ", *b"AUTH"]), r.bytes(n)));
    }
    if r.chance(30) {
        for i in (1..chunks.len()).rev() {
            let j = r.below(i + 1);
            chunks.swap(i, j);
        }
    }

    let mut w = Builder::new(true);
    w.b.extend_from_slice(b"FORM");
    w.size_field(0);
    w.b.extend_from_slice(if is16 { b"16SV" } else { b"8SVX" });
    let pad = r.chance(90);
    for (id, data) in &chunks {
        w.chunk(id, data, pad);
    }
    let form_size = (w.b.len() - 8) as u32;
    w.b[4..8].copy_from_slice(&be32(form_size));
    w
}

fn gen_brr(r: &Rng) -> Builder {
    let mut w = Builder::new(false);
    if r.chance(50) {
        // loop start block word (offset in bytes / 9 blocks? stored as a block-ish offset)
        let v = r.pick(&[0u16, 9, 18, 90, r.next() as u16]);
        w.b.extend_from_slice(&le16(v));
    }
    let blocks = r.below(60) + 1;
    let end_at = if r.chance(70) { blocks - 1 } else { r.below(blocks + 5) };
    for i in 0..blocks {
        let shift = if r.chance(90) { r.below(13) as u8 } else { r.below(16) as u8 };
        let filter = r.below(4) as u8;
        let lp = r.chance(30) as u8;
        let end = (i == end_at) as u8;
        w.b.push((shift << 4) | (filter << 2) | (lp << 1) | end);
        let d = r.bytes(8);
        w.b.extend_from_slice(&d);
    }
    if r.chance(10) {
        let n = r.below(9);
        let d = r.bytes(n);
        w.b.extend_from_slice(&d);
    }
    w
}

fn gen_raw(r: &Rng) -> Builder {
    let mut w = Builder::new(false);
    let n = r.below(3000) + 1;
    w.b = r.bytes(n);
    w
}

/// Random corruptions: byte flips, chunk sizes set to edge values, header
/// fields overwritten, truncation, junk appended.
fn mutate(r: &Rng, w: &mut Builder) {
    let n = r.pick(&[0, 1, 1, 1, 2, 3]);
    for _ in 0..n {
        let len = w.b.len();
        if len == 0 {
            break;
        }
        match r.below(6) {
            0 => {
                let i = if r.chance(70) { r.below(len.min(128)) } else { r.below(len) };
                w.b[i] ^= 1 << r.below(8);
            }
            1 => {
                if w.sizes.is_empty() {
                    continue;
                }
                let o = r.pick(&w.sizes);
                if o + 4 > len {
                    continue;
                }
                let cur = if w.be { u32::from_be_bytes(w.b[o..o + 4].try_into().unwrap()) } else { u32::from_le_bytes(w.b[o..o + 4].try_into().unwrap()) };
                let v = r.pick(&[
                    0u32, 1, 2, 3, 4, 7, 8, 9, 15, 16, 17, 18, 19, 20, 51, 52, 53, 0x7FFFFFFF, 0x80000000, 0xFFFFFFFF,
                    0xFFFFFFF8, 0xFFFFFFFE, len as u32, (len - o) as u32, cur.wrapping_add(1), cur.wrapping_sub(1),
                    cur.wrapping_add(r.below(64) as u32), cur.wrapping_mul(2), r.next() as u32,
                ]);
                let bytes = if w.be { v.to_be_bytes() } else { v.to_le_bytes() };
                w.b[o..o + 4].copy_from_slice(&bytes);
            }
            2 => {
                let i = r.below(len.min(200));
                let v = r.pick(&[0u32, 1, 2, 3, 8, 16, 24, 32, 64, 0xFFFF, 0xFFFE, 0xFFFFFFFF, r.next() as u32]);
                let k = r.pick(&[1usize, 2, 4]).min(len - i);
                let bytes = if w.be { v.to_be_bytes() } else { v.to_le_bytes() };
                let bytes = if w.be { &bytes[4 - k..] } else { &bytes[..k] };
                w.b[i..i + k].copy_from_slice(bytes);
            }
            3 => {
                let t = if r.chance(50) { r.below(len.min(200)) } else { r.below(len) };
                w.b.truncate(t);
            }
            4 => {
                let n = r.below(40);
                let d = r.bytes(n);
                w.b.extend_from_slice(&d);
            }
            _ => {
                let i = r.below(len);
                w.b[i] = r.next() as u8;
            }
        }
    }
}

/// Chunk size field offsets of a RIFF/IFF-style file (for mutating real files).
fn find_chunk_sizes(b: &[u8], be: bool) -> Vec<usize> {
    let mut v = vec![4];
    let mut o = 12usize;
    while o + 8 <= b.len() && v.len() < 64 {
        v.push(o + 4);
        let s = b[o + 4..o + 8].try_into().unwrap();
        let s = if be { u32::from_be_bytes(s) } else { u32::from_le_bytes(s) } as usize;
        o = o.saturating_add(8).saturating_add(s).saturating_add(s & 1);
    }
    v
}

// ---------------------------------------------------------------------------
// running the loaders

#[derive(PartialEq)]
struct Outcome {
    ok: bool,
    log: String,
    pos: i64,
    name_set: bool,
    smp: Vec<u8>,
    data: Option<Vec<u8>>,
}

/// Overwrites a big chunk of stack below the caller's frame.
#[inline(never)]
fn scribble_stack(pattern: u8) {
    let mut buf = [0u8; 65536];
    for b in buf.iter_mut() {
        unsafe { std::ptr::write_volatile(b, pattern) };
    }
    std::hint::black_box(&mut buf);
}

/// Leaves freed heap blocks of many sizes filled with a pattern.
unsafe fn scribble_heap(pattern: u8) {
    let mut ptrs = Vec::with_capacity(64);
    let mut size = 16usize;
    while size <= 128 * 1024 {
        let p = malloc(size);
        if !p.is_null() {
            memset(p, pattern as i32, size);
            ptrs.push(p);
        }
        size += size / 4 + 1;
    }
    for p in ptrs.into_iter().rev() {
        free(p);
    }
}

#[inline(never)]
unsafe fn run_loader(load: LoadFn, path: &CString, size: u32, rust: bool, garbage: Option<u8>) -> Outcome {
    tmpSmp = std::mem::zeroed();
    ref_tmpSmp = std::mem::zeroed();
    smpFilenameSet = false;
    ref_smpFilenameSet = false;

    let f = fopen(path.as_ptr(), c"rb".as_ptr());
    assert!(!f.is_null());

    if let Some(p) = garbage {
        scribble_heap(p);
        scribble_stack(p);
    }
    let ok = load(f, size);

    let log = take_log();
    let pos = tell(f);
    fclose(f);

    let s = if rust { &mut tmpSmp } else { &mut ref_tmpSmp };
    // (sample data is only compared on success: on failure the driver discards it, and
    // the length may not match the allocation, e.g. IFF sets it before allocating)
    let (smp, data) = if ok {
        sample_view(s)
    } else {
        let mut c = *s;
        c.length = 0;
        let (_, data) = sample_view(&c);
        c = *s;
        c.dataPtr = std::ptr::null_mut();
        c.origDataPtr = std::ptr::null_mut();
        (sample_view(&c).0, data)
    };
    freeSmpData(s);
    let name_set = if rust { smpFilenameSet } else { ref_smpFilenameSet };

    Outcome { ok, log, pos, name_set, smp, data }
}

fn describe(a: &Outcome, b: &Outcome) -> String {
    if a.ok != b.ok {
        format!("returned {} vs C {}", a.ok, b.ok)
    } else if a.log != b.log {
        format!("messages differ:\n  rust: {:?}\n  C:    {:?}", a.log, b.log)
    } else if a.pos != b.pos {
        format!("file position after loading {} vs C {}", a.pos, b.pos)
    } else if a.name_set != b.name_set {
        "smpFilenameSet differs".into()
    } else if let Some(o) = first_diff(&a.smp, &b.smp) {
        format!("tmpSmp differs at byte {o}")
    } else if a.data.is_some() != b.data.is_some() {
        "sample data allocated differs".into()
    } else if let (Some(da), Some(db)) = (&a.data, &b.data) {
        format!("sample data differs at byte {:?}", first_diff(da, db))
    } else {
        "?".into()
    }
}

#[derive(Default)]
struct Stats {
    cases: usize,
    identical: usize,
    c_ub: usize,
    c_overflow: usize,
    uninit_data: usize,
    loaded: usize,
}

struct Fuzzer {
    dir: PathBuf,
    stats: BTreeMap<String, Stats>,
    failures: Vec<String>,
    n: usize,
}

impl Fuzzer {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ft2_smp_fuzz_{}_{}", tag, std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        unsafe { install_msg_boxes() };
        Fuzzer { dir, stats: BTreeMap::new(), failures: Vec::new(), n: 0 }
    }

    fn write(&self, data: &[u8]) -> (PathBuf, CString) {
        let p = self.dir.join("case.bin");
        std::fs::write(&p, data).unwrap();
        let c = CString::new(p.to_str().unwrap()).unwrap();
        (p, c)
    }

    /// Loads `data` with the C and the Rust loader and compares the results.
    unsafe fn check(&mut self, label: &str, data: &[u8], l: (&'static str, LoadFn, LoadFn)) {
        if data.is_empty() {
            return; // (the driver doesn't call loaders on empty files)
        }
        let (_p, path) = self.write(data);
        let size = data.len() as u32;
        self.n += 1;
        ft2_testSysReqAnswer = (self.n % 3) as i16 + 1;

        if std::env::var("FT2_TEST_FUZZ_TRACE").is_ok() {
            // (to find a case that crashes: its input is left in case.bin)
            eprintln!("case {} {label} -> load{}", self.n, l.0);
        }
        let st = self.stats.entry(format!("{label} -> load{}", l.0)).or_default();
        st.cases += 1;

        SMP_READ_CLIPPED = false;
        SMP_DATA_UNINIT = false;
        let mut r = run_loader(l.1, &path, size, true, None);
        if SMP_READ_CLIPPED {
            st.c_overflow += 1; // the C would overflow the heap here
            return;
        }
        let mut c1 = run_loader(l.2, &path, size, false, Some(0x00));
        let mut c2 = run_loader(l.2, &path, size, false, Some(0xA5));
        if SMP_DATA_UNINIT {
            // uninitialized sample data on both sides: compare everything but the data
            st.uninit_data += 1;
            for o in [&mut r, &mut c1, &mut c2] {
                o.data = o.data.as_ref().map(|_| Vec::new());
            }
        }
        if c1 != c2 {
            st.c_ub += 1;
            return;
        }
        if r == c1 {
            st.identical += 1;
            if r.ok {
                st.loaded += 1;
            }
        } else {
            let msg = format!("{label} -> load{} (case {}): {}", l.0, self.n, describe(&r, &c1));
            if self.failures.len() < 5 {
                // keep the first few failing inputs for inspection
                let keep = self.dir.join(format!("fail_{}_{}.bin", l.0, self.n));
                std::fs::write(&keep, data).unwrap();
            }
            self.failures.push(msg);
        }
    }

    /// Compares a detect function's result and file position.
    unsafe fn check_detect(&mut self, label: &str, data: &[u8], filename: &str, rust: DetectFn, c: DetectFn) {
        let (_p, path) = self.write(data);
        let name = CString::new(filename).unwrap();
        let mut res = Vec::new();
        for d in [rust, c] {
            let f = fopen(path.as_ptr(), c"rb".as_ptr());
            let ok = d(f, name.as_ptr() as *mut Unichar, filename.len() as u32);
            res.push((ok, tell(f)));
            fclose(f);
        }
        let st = self.stats.entry(format!("detect {label}")).or_default();
        st.cases += 1;
        if res[0] == res[1] {
            st.identical += 1;
            if res[0].0 {
                st.loaded += 1;
            }
        } else {
            self.failures.push(format!("detect {label} {filename:?}: {:?} vs C {:?}", res[0], res[1]));
        }
    }

    fn finish(self) {
        println!("{:<30} {:>7} {:>9} {:>7} {:>6} {:>8} {:>8}", "", "cases", "identical", "loaded", "C UB", "C ovfl", "uninit");
        for (k, s) in &self.stats {
            println!("{k:<30} {:>7} {:>9} {:>7} {:>6} {:>8} {:>8}", s.cases, s.identical, s.loaded, s.c_ub, s.c_overflow, s.uninit_data);
        }
        for f in self.failures.iter().take(20) {
            println!("MISMATCH {f}");
        }
        if self.failures.is_empty() {
            let _ = std::fs::remove_dir_all(&self.dir);
        } else {
            println!("failing inputs kept in {}", self.dir.display());
        }
        assert!(self.failures.is_empty(), "{} mismatches", self.failures.len());
    }
}

fn env_usize(name: &str, default: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

#[test]
fn sample_loaders_fuzz_generated_match_c() {
    let _g = crate::test_support::lock_globals();
    let cases = env_usize("FT2_TEST_FUZZ_CASES", 3000);
    let mut fz = Fuzzer::new("gen");
    let r = Rng::new(0x9E3779B97F4A7C15);

    type Gen = fn(&Rng) -> Builder;
    let gens: [(&str, Gen, usize); 5] = [
        ("WAV", gen_wav, cases),
        ("AIFF", gen_aiff, cases),
        ("IFF", gen_iff, cases),
        ("BRR", gen_brr, cases),
        ("RAW", gen_raw, cases / 10),
    ];

    unsafe {
        for (label, gen, n) in gens {
            for i in 0..n {
                let mut w = gen(&r);
                if i % 4 != 0 {
                    mutate(&r, &mut w);
                }
                let mine = loader(label);
                fz.check(label, &w.b, mine);
                // every 4th file also goes through the other loaders (cheap cross-format fuzzing)
                if i % 4 == 1 {
                    for l in loaders() {
                        if l.0 != label {
                            fz.check(label, &w.b, l);
                        }
                    }
                }
                if label == "BRR" || i % 8 == 0 {
                    let name = r.pick(&["s.brr", "s.BRR", "s.Brr", "brr", ".brr", "s.brrx", "s.wav"]);
                    fz.check_detect("BRR", &w.b, name, super::brr::detectBRR, ref_detectBRR);
                }
            }
        }

        // MP3/FLAC/OGG detection (decoding goes through ft2_audio_decode.rs on both sides)
        for _ in 0..cases {
            let mut b = r.bytes(r.below(64));
            match r.below(4) {
                0 if b.len() >= 10 => {
                    b[0..3].copy_from_slice(b"ID3");
                    b[5] &= if r.chance(80) { 0x10 } else { 0xFF };
                    for k in 6..10 {
                        b[k] &= if r.chance(90) { 0x00 } else { 0xFF };
                    }
                    if r.chance(50) && b.len() >= 14 {
                        b[10] = 0xFF;
                        b[11] = r.pick(&[0xFB, 0xF3, 0xE2, 0xFF]);
                    }
                }
                1 if b.len() >= 4 => {
                    b[0] = 0xFF;
                    b[1] = r.pick(&[0xFB, 0xF3, 0xE2, 0xE3, 0xF0, 0xF1]);
                }
                2 if b.len() >= 4 => b[0..4].copy_from_slice(r.pick(&[b"fLaC", b"OggS", b"fLaX"])),
                _ => {}
            }
            let name = r.pick(&["a.mp3", "a.MP3", "mp3", ".mp3", "a.flac", "a.FLAC", "a.ogg", "a.Ogg", "a.wav"]);
            fz.check_detect("MP3", &b, name, super::compressed::detectMP3, ref_detectMP3);
            fz.check_detect("FLAC", &b, name, super::compressed::detectFLAC, ref_detectFLAC);
            fz.check_detect("OGG", &b, name, super::compressed::detectOGG, ref_detectOGG);
        }
    }

    fz.finish();
}

#[test]
fn sample_loaders_fuzz_real_files_match_c() {
    let Ok(dir) = std::env::var("FT2_TEST_SAMPLE_DIR") else {
        println!("FT2_TEST_SAMPLE_DIR not set, skipping");
        return;
    };
    let _g = crate::test_support::lock_globals();
    let per_format = env_usize("FT2_TEST_FUZZ_REAL", 300);

    // collect small WAV/AIFF files
    let mut wavs: Vec<PathBuf> = Vec::new();
    let mut aiffs: Vec<PathBuf> = Vec::new();
    let mut dirs = vec![PathBuf::from(dir)];
    while let Some(d) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
                continue;
            }
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            let small = e.metadata().map(|m| m.len() > 12 && m.len() <= 256 * 1024).unwrap_or(false);
            if !small {
                continue;
            }
            match ext.as_str() {
                "wav" => wavs.push(p),
                "aif" | "aiff" | "aifc" => aiffs.push(p),
                _ => {}
            }
        }
    }
    wavs.sort();
    aiffs.sort();

    let mut fz = Fuzzer::new("real");
    let r = Rng::new(0xD1B54A32D192ED03);
    let pick_spread = |v: &[PathBuf]| -> Vec<PathBuf> {
        let step = (v.len() / per_format.max(1)).max(1);
        v.iter().step_by(step).take(per_format).cloned().collect()
    };

    unsafe {
        for (label, files, be) in [("WAV", pick_spread(&wavs), false), ("AIFF", pick_spread(&aiffs), true)] {
            let l = loader(label);
            for p in &files {
                let Ok(orig) = std::fs::read(Path::new(p)) else { continue };
                if orig.len() < 12 || (&orig[0..4] != b"RIFF" && &orig[0..4] != b"FORM") {
                    continue;
                }
                let sizes = find_chunk_sizes(&orig, be);
                fz.check(&format!("real {label}"), &orig, l);
                for _ in 0..8 {
                    let mut w = Builder { b: orig.clone(), sizes: sizes.clone(), be };
                    mutate(&r, &mut w);
                    if w.b == orig {
                        mutate(&r, &mut w);
                    }
                    fz.check(&format!("real {label} mutated"), &w.b, l);
                }
            }
        }
    }

    fz.finish();
}

