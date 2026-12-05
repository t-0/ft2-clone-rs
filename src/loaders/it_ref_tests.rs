//! Differential test of the IT loader against the original C (`ref_loadIT`).
//!
//! There are no real .it files around, so this synthesizes valid IT files
//! exercising the loader's features (sample and both instrument modes,
//! envelopes, IT214/IT215 compressed and uncompressed 8/16-bit samples,
//! all pattern mask bits, up to 64 channels, every effect/volume command)
//! plus random mutations and truncations of them, and loads each one with
//! both loaders.
//!
//! Inputs where the C reads uninitialized locals or past the end of
//! tmpBuffer (the Rust port flags these, see `it::test_hooks`) can't be
//! compared: for those only the Rust loader runs (it must not crash), then
//! the loaders' static state is resynced. If an uncompressed sample read
//! comes up short, the rest of the (malloc'd) sample data is uninitialized
//! on both sides, so only sample data differences are tolerated there.
//!
//! FT2_IT_GEN_COUNT sets the number of base files (default 300; each gets
//! 8 mutants); FT2_IT_GEN_DIR, if set, receives the unmutated files that
//! compare cleanly on their own (no short reads or leftover state), to run
//! them through `module_loaders_match_c` too.

#![allow(static_mut_refs, non_upper_case_globals)]

use std::path::{Path, PathBuf};

use super::super::common::*;
use super::super::ref_tests::*;
use super::{loadIT, test_hooks};

extern "C" {
    fn fclose(f: *mut File) -> i32;
    fn ref_loadIT(f: *mut File, filesize: u32) -> bool;
    static mut ref_tmpBuffer: [u8; 65536];
    fn ft2rs_detectModule(f: *mut File) -> i8;
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }
    fn below(&mut self, n: u32) -> u32 {
        if n == 0 { 0 } else { self.next() % n }
    }
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + self.below((hi - lo + 1) as u32) as i32
    }
    fn chance(&mut self, pct: u32) -> bool {
        self.below(100) < pct
    }
    fn byte(&mut self) -> u8 {
        self.next() as u8
    }
}

fn put16(v: &mut [u8], o: usize, x: u16) {
    v[o..o + 2].copy_from_slice(&x.to_le_bytes());
}
fn put32(v: &mut [u8], o: usize, x: u32) {
    v[o..o + 4].copy_from_slice(&x.to_le_bytes());
}

// ---- IT sample compression (IT214/IT215 bit streams) ----

struct BitWriter {
    bytes: Vec<u8>,
    pos: usize,
}
impl BitWriter {
    fn put(&mut self, val: u32, nbits: u32) {
        for k in 0..nbits {
            if self.pos / 8 >= self.bytes.len() {
                self.bytes.push(0);
            }
            if (val >> k) & 1 != 0 {
                self.bytes[self.pos / 8] |= 1 << (self.pos % 8);
            }
            self.pos += 1;
        }
    }
}

/// Can `d` be coded as a plain value at bit width `w`? (8-bit: w = 1..9, 16-bit: w = 1..17)
fn fits(is16: bool, w: i32, d: i32) -> bool {
    let top = if is16 { 17 } else { 9 };
    if w == top {
        return true;
    }
    if w <= 6 {
        let h = 1 << (w - 1);
        return d > -h && d < h;
    }
    if is16 {
        let h = 1 << (w - 1);
        d >= -h + 8 && d <= h - 9
    } else if w == 7 {
        (-60..=59).contains(&d)
    } else {
        (-124..=123).contains(&d)
    }
}

fn put_value(bw: &mut BitWriter, is16: bool, w: i32, d: i32) {
    let top = if is16 { 17 } else { 9 };
    let mask = if w == top { if is16 { 0xFFFF } else { 0xFF } } else { (1u32 << w) - 1 };
    bw.put(d as u32 & mask, w as u32);
}

fn put_change(bw: &mut BitWriter, is16: bool, w: i32, t: i32) {
    let top = if is16 { 17 } else { 9 };
    assert!(t != w && t >= 1 && t <= top);
    let v_low = if t < w { t - 1 } else { t - 2 };
    if w <= 6 {
        bw.put(1 << (w - 1), w as u32);
        bw.put(v_low as u32, if is16 { 4 } else { 3 });
    } else if w == top {
        bw.put((1 << (top - 1)) | (t - 1) as u32, top as u32);
    } else if is16 {
        let tmp16 = (1 << (w - 1)) - 9;
        let v = if t < w { t } else { t - 1 };
        bw.put((tmp16 + v) as u32, w as u32);
    } else if w == 7 {
        bw.put(0x3C + v_low as u32, 7);
    } else {
        bw.put(0x7C + v_low as u32, 8);
    }
}

/// Compresses one block of decompressor outputs (u8 or u16 values in `vals`).
fn compress_block(rng: &mut Rng, is16: bool, vals: &[u16], change_pct: u32) -> Vec<u8> {
    let top = if is16 { 17 } else { 9 };
    let mut bw = BitWriter { bytes: Vec::new(), pos: 0 };
    let mut w = top;
    let mut last: u16 = 0;
    for &v in vals {
        let d = if is16 { v.wrapping_sub(last) as i16 as i32 } else { (v as u8).wrapping_sub(last as u8) as i8 as i32 };
        last = v;
        let cands: Vec<i32> = (1..=top).filter(|&t| t != w && fits(is16, t, d)).collect();
        if !cands.is_empty() && !(fits(is16, w, d) && !rng.chance(change_pct)) {
            let min_t = cands.iter().copied().min().unwrap_or(top);
            let t = if rng.chance(60) { min_t } else { cands[rng.below(cands.len() as u32) as usize] };
            put_change(&mut bw, is16, w, t);
            w = t;
            // sometimes chain a second change
            if rng.chance(5) {
                if let Some(t2) = (1..=top).filter(|&t| t != w && fits(is16, t, d)).max() {
                    put_change(&mut bw, is16, w, t2);
                    w = t2;
                }
            }
        }
        put_value(&mut bw, is16, w, d);
    }
    bw.bytes
}

fn compress_sample(rng: &mut Rng, is16: bool, vals: &[u16]) -> Vec<u8> {
    let block = if is16 { 16384 } else { 32768 };
    let mut out = Vec::new();
    for chunk in vals.chunks(block) {
        let mut packed = compress_block(rng, is16, chunk, 10);
        if packed.len() > 65535 {
            packed = compress_block(rng, is16, chunk, 0);
        }
        if packed.len() > 65535 {
            packed.truncate(65535);
        }
        out.extend_from_slice(&(packed.len() as u16).to_le_bytes());
        out.extend_from_slice(&packed);
    }
    out
}

fn sample_values(rng: &mut Rng, n: usize, is16: bool) -> Vec<u16> {
    let mut v = Vec::with_capacity(n);
    let mut x: i32 = 0;
    let style = rng.below(4);
    for i in 0..n {
        match style {
            0 => x = rng.next() as i32,
            1 => x = x.wrapping_add(rng.range(-3, 3)),
            2 => x = ((i as f64 * 0.05).sin() * if is16 { 30000.0 } else { 120.0 }) as i32,
            _ => {
                let r = rng.below(100);
                x = x.wrapping_add(if r < 70 { rng.range(-20, 20) } else if r < 95 { rng.range(-2000, 2000) } else { rng.next() as i32 });
            }
        }
        v.push(if is16 { x as u16 } else { x as u8 as u16 });
    }
    v
}

// ---- IT file generator ----

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Samples,
    OldInstr,
    NewInstr,
}

/// Returns the file and whether it only references its own sample headers.
fn gen_it(rng: &mut Rng) -> (Vec<u8>, bool) {
    let mode = match rng.below(3) {
        0 => Mode::Samples,
        1 => Mode::OldInstr,
        _ => Mode::NewInstr,
    };

    let big = rng.chance(8);
    let smp_num = if big { rng.range(100, 256) } else { rng.range(0, 24) } as usize;
    let ins_num = if mode == Mode::Samples { rng.range(0, 3) as usize } else if big { rng.range(100, 256) as usize } else { rng.range(0, 20) as usize };
    let pat_num = if rng.chance(5) { rng.range(100, 256) } else { rng.range(0, 12) } as usize;
    let ord_num = if rng.chance(5) { rng.range(200, 257) } else { rng.range(0, 40) } as usize;

    let mut hdr = vec![0u8; 192];
    hdr[0..4].copy_from_slice(b"IMPM");
    for i in 0..25 {
        hdr[4 + i] = if rng.chance(80) { b'a' + rng.below(26) as u8 } else { rng.byte() };
    }
    hdr[29] = 0;
    put16(&mut hdr, 30, 0x1004);
    put16(&mut hdr, 32, ord_num as u16);
    put16(&mut hdr, 34, ins_num as u16);
    put16(&mut hdr, 36, smp_num as u16);
    put16(&mut hdr, 38, pat_num as u16);
    put16(&mut hdr, 40, 0x0214);
    let cmwt: u16 = match mode {
        Mode::OldInstr => if rng.chance(50) { 0x100 } else { rng.range(0, 0x1FF) as u16 },
        _ => if rng.chance(70) { 0x214 } else { rng.range(0x200, 0xFFFF) as u16 },
    };
    put16(&mut hdr, 42, cmwt);
    let mut flags = rng.next() as u16 & !4;
    if mode != Mode::Samples {
        flags |= 4;
    }
    put16(&mut hdr, 44, flags);
    hdr[48] = 128;
    hdr[49] = 48;
    hdr[50] = rng.byte();
    hdr[51] = rng.byte();
    for i in 64..192 {
        hdr[i] = rng.byte();
    }

    // orders
    let mut orders = Vec::with_capacity(ord_num);
    for i in 0..ord_num {
        let r = rng.below(100);
        orders.push(if r < 80 {
            rng.below(pat_num.max(1) as u32) as u8
        } else if r < 90 {
            254
        } else if r < 93 || i + 1 == ord_num {
            255
        } else {
            rng.byte()
        });
    }
    if rng.chance(20) {
        orders.retain(|&o| o != 255);
    }
    let ord_num = orders.len();
    put16(&mut hdr, 32, ord_num as u16);

    let mut self_contained = true;
    let mut file = hdr;
    file.extend_from_slice(&orders);
    let tables_pos = file.len();
    file.resize(tables_pos + (ins_num + smp_num + pat_num) * 4, 0);
    let ins_tab = tables_pos;
    let smp_tab = ins_tab + ins_num * 4;
    let pat_tab = smp_tab + smp_num * 4;

    // instruments
    for i in 0..ins_num {
        let pos = file.len();
        put32(&mut file, ins_tab + i * 4, pos as u32);
        let mut ins = vec![0u8; 554];
        ins[0..4].copy_from_slice(b"IMPI");
        for k in 4..64 {
            ins[k] = rng.byte();
        }
        for k in 32..58 {
            if rng.chance(85) {
                ins[k] = b'A' + rng.below(26) as u8;
            }
        }
        if mode == Mode::OldInstr {
            ins[17] = rng.byte() & if rng.chance(70) { 7 } else { 0xFF };
            for k in 18..22 {
                ins[k] = if rng.chance(80) { rng.below(14) as u8 } else { rng.byte() };
            }
            put16(&mut ins, 24, if rng.chance(80) { rng.below(80) as u16 } else { rng.next() as u16 });
        } else {
            put16(&mut ins, 20, if rng.chance(80) { rng.below(200) as u16 } else { rng.next() as u16 });
        }

        // note -> sample table
        let n_used = rng.range(0, 20) as u32;
        let max_smp = if rng.chance(10) { 255 } else { smp_num as u32 + 2 };
        let used: Vec<u8> = (0..n_used.max(1)).map(|_| rng.below(max_smp + 1) as u8).collect();
        if used.iter().any(|&u| u as usize > smp_num) {
            self_contained = false; // (uses sample headers left over from earlier files)
        }
        let fill = rng.below(3);
        for j in 0..120 {
            let note = if rng.chance(90) { j as u8 } else { rng.byte() };
            let smp = match fill {
                0 => used[(j * used.len()) / 120],
                1 => used[rng.below(used.len() as u32) as usize],
                _ => if rng.chance(50) { 0 } else { used[0] },
            };
            put16(&mut ins, 64 + j * 2, note as u16 | (smp as u16) << 8);
        }

        if mode == Mode::OldInstr {
            for k in 304..504 {
                ins[k] = rng.byte();
            }
            let n_pts = rng.range(0, 25) as usize;
            let mut tick = 0u16;
            for j in 0..25 {
                let v = if j < n_pts {
                    tick = tick.wrapping_add(rng.range(0, 20) as u16);
                    let lim = if rng.chance(95) { 65 } else { 255 };
                    (tick & 0xFF) | ((rng.below(lim) as u16) << 8)
                } else if j == n_pts || rng.chance(50) {
                    0xFFFF
                } else {
                    rng.next() as u16
                };
                put16(&mut ins, 504 + j * 2, v);
            }
        } else {
            for e in 0..3 {
                let o = 304 + e * 82;
                ins[o] = if rng.chance(80) { rng.below(8) as u8 } else { rng.byte() };
                ins[o + 1] = if rng.chance(85) { rng.range(0, 25) as u8 } else { rng.byte() };
                for k in 2..6 {
                    ins[o + k] = if rng.chance(80) { rng.below(25) as u8 } else { rng.byte() };
                }
                let mut tick = 0u16;
                for j in 0..25 {
                    let mag = if e == 1 { rng.range(-32, 32) as i8 } else { rng.range(0, 64) as i8 };
                    ins[o + 6 + j * 3] = if rng.chance(95) { mag as u8 } else { rng.byte() };
                    tick = if rng.chance(95) { tick.wrapping_add(rng.range(0, 40) as u16) } else { rng.next() as u16 };
                    put16(&mut ins, o + 6 + j * 3 + 1, tick);
                }
                ins[o + 81] = rng.byte();
            }
        }
        file.extend_from_slice(&ins);
    }

    // sample headers (data is appended later)
    struct SmpData {
        hdr_pos: usize,
        data: Vec<u8>,
        zero_offset: bool,
    }
    let mut smp_data = Vec::new();
    for i in 0..smp_num {
        let pos = file.len();
        put32(&mut file, smp_tab + i * 4, pos as u32);
        let mut h = vec![0u8; 80];
        h[0..4].copy_from_slice(b"IMPS");
        for k in 4..80 {
            h[k] = rng.byte();
        }
        for k in 20..46 {
            if rng.chance(85) {
                h[k] = b'a' + rng.below(26) as u8;
            }
        }
        let is16 = rng.chance(45);
        let compressed = rng.chance(45);
        let mut fl = 1u8;
        if is16 {
            fl |= 2;
        }
        if compressed {
            fl |= 8;
        }
        if rng.chance(40) {
            fl |= 16;
        }
        if rng.chance(30) {
            fl |= 64;
        }
        if rng.chance(10) {
            fl |= rng.byte() & !(2 | 8);
        }
        h[18] = fl;
        h[19] = if rng.chance(90) { rng.below(65) as u8 } else { rng.byte() };
        h[46] = if rng.chance(90) { rng.below(8) as u8 } else { rng.byte() }; // cvt (1 = signed, 4 = IT215 delta)
        h[47] = rng.byte(); // defPan
        let len: u32 = match rng.below(20) {
            0 => 0,
            1 => rng.range(32768, 70000) as u32,
            2 => rng.range(1, 3) as u32,
            _ => rng.range(1, 3000) as u32,
        };
        put32(&mut h, 48, len);
        let lb = if rng.chance(80) { rng.below(len + 1) } else { rng.next() };
        let le = if rng.chance(80) { lb + rng.below(len.saturating_sub(lb) + 1) } else { rng.next() };
        put32(&mut h, 52, lb);
        put32(&mut h, 56, le);
        let c5 = match rng.below(5) {
            0 => 0,
            1 => 8363,
            2 => 44100,
            3 => rng.below(200000),
            _ => rng.next(),
        };
        put32(&mut h, 60, c5);
        h[76] = if rng.chance(70) { rng.below(70) as u8 } else { rng.byte() };
        h[77] = if rng.chance(70) { rng.below(20) as u8 } else { rng.byte() };
        h[78] = if rng.chance(20) { 0 } else { rng.byte() };
        h[79] = if rng.chance(80) { rng.below(5) as u8 } else { rng.byte() };

        let vals = sample_values(rng, len as usize, is16);
        let data = if compressed {
            if rng.chance(3) {
                // garbage compressed data
                (0..rng.range(0, 3000)).map(|_| rng.byte()).collect()
            } else {
                compress_sample(rng, is16, &vals)
            }
        } else {
            let mut d = Vec::new();
            for v in &vals {
                if is16 {
                    d.extend_from_slice(&v.to_le_bytes());
                } else {
                    d.push(*v as u8);
                }
            }
            d
        };
        smp_data.push(SmpData { hdr_pos: pos, data, zero_offset: rng.chance(5) });
        file.extend_from_slice(&h);
    }

    // patterns
    for i in 0..pat_num {
        if rng.chance(10) {
            continue; // patOffs = 0
        }
        let pos = file.len();
        put32(&mut file, pat_tab + i * 4, pos as u32);
        let rows = match rng.below(20) {
            0 => 0,
            1 => rng.range(257, 400),
            _ => rng.range(1, 200),
        } as u16;
        let max_ch = if rng.chance(20) { 64 } else { rng.range(1, 40) };
        let density = rng.range(5, 90) as u32;
        let mut d = Vec::new();
        let mut last_mask = [0u8; 64];
        for _ in 0..rows {
            for c in 0..max_ch as usize {
                if !rng.chance(density) {
                    continue;
                }
                let mask = if last_mask[c] != 0 && rng.chance(30) { None } else { Some(rng.byte()) };
                if let Some(m) = mask {
                    d.push((c as u8 + 1) | 128);
                    d.push(m);
                    last_mask[c] = m;
                } else {
                    d.push(c as u8 + 1);
                }
                let m = last_mask[c];
                if m & 1 != 0 {
                    let r = rng.below(100);
                    d.push(if r < 80 { rng.below(120) as u8 } else if r < 88 { 254 } else if r < 94 { 255 } else { rng.byte() });
                }
                if m & 2 != 0 {
                    d.push(if rng.chance(90) { rng.below(ins_num.max(smp_num).max(1) as u32 + 2) as u8 } else { rng.byte() });
                }
                if m & 4 != 0 {
                    d.push(if rng.chance(95) { rng.below(213) as u8 } else { rng.byte() });
                }
                if m & 8 != 0 {
                    d.push(if rng.chance(90) { rng.range(0, 26) as u8 } else { rng.byte() });
                    let r = rng.below(100);
                    d.push(if r < 15 { 0 } else if r < 25 { 0xF0 | rng.below(16) as u8 } else if r < 35 { (rng.below(16) as u8) << 4 | 0xF } else if r < 45 { 0xE0 | rng.below(16) as u8 } else { rng.byte() });
                }
            }
            d.push(0);
        }
        if rng.chance(10) {
            d.truncate(rng.below(d.len() as u32 + 1) as usize); // length shorter than the data
        }
        let mut ph = vec![0u8; 8];
        let len = if d.len() > 65535 { 65535 } else { d.len() };
        d.truncate(len);
        put16(&mut ph, 0, len as u16);
        put16(&mut ph, 2, rows);
        file.extend_from_slice(&ph);
        file.extend_from_slice(&d);
    }

    // sample data
    for s in smp_data {
        let pos = file.len();
        put32(&mut file, s.hdr_pos + 72, if s.zero_offset { 0 } else { pos as u32 });
        file.extend_from_slice(&s.data);
    }

    (file, self_contained)
}

/// A file that fully overwrites the loader's static tables (insOffs,
/// smpOffs, patOffs, smpHdrs), to bring the Rust and C copies back in sync.
fn resync_file() -> Vec<u8> {
    let mut hdr = vec![0u8; 192];
    hdr[0..4].copy_from_slice(b"IMPM");
    put16(&mut hdr, 34, 256);
    put16(&mut hdr, 36, 256);
    put16(&mut hdr, 38, 256);
    put16(&mut hdr, 42, 0x214);
    let mut file = hdr;
    let smp_hdr_pos = 192 + 3 * 1024;
    for i in 0..768 {
        let v = if (256..512).contains(&i) { smp_hdr_pos as u32 } else { 0 };
        file.extend_from_slice(&v.to_le_bytes());
    }
    let mut h = vec![0u8; 80];
    h[0..4].copy_from_slice(b"IMPS");
    file.extend_from_slice(&h);
    file
}

fn mutate(rng: &mut Rng, base: &[u8]) -> Vec<u8> {
    let mut v = base.to_vec();
    match rng.below(4) {
        0 => {
            // truncate
            let n = rng.below(v.len() as u32 + 1) as usize;
            v.truncate(n);
        }
        1 => {
            // a few random bytes in the header/table area
            let lim = v.len().min(1200) as u32;
            for _ in 0..rng.range(1, 6) {
                let p = rng.below(lim) as usize;
                v[p] = rng.byte();
            }
        }
        2 => {
            // random bytes anywhere
            for _ in 0..rng.range(1, 30) {
                let p = rng.below(v.len() as u32) as usize;
                v[p] = rng.byte();
            }
        }
        _ => {
            for _ in 0..rng.range(1, 10) {
                let p = rng.below(v.len() as u32) as usize;
                v[p] = rng.byte();
            }
            let n = rng.range(v.len() as i32 / 2, v.len() as i32) as usize;
            v.truncate(n);
        }
    }
    v
}

/// The generator's compressor must produce streams that decompress to the input.
#[test]
fn it_compressor_roundtrip() {
    let _g = crate::test_support::lock_globals(); // (uses the test hooks)
    let mut rng = Rng(0xDEAD_BEEF_1234_5678);
    for n in 0..300 {
        let is16 = n % 2 == 1;
        let len = rng.range(1, if n % 10 == 0 { 40000 } else { 3000 }) as usize;
        let vals = sample_values(&mut rng, len, is16);
        let packed = compress_sample(&mut rng, is16, &vals);
        let block = if is16 { 16384 } else { 32768 };
        let mut pos = 0;
        for chunk in vals.chunks(block) {
            let plen = u16::from_le_bytes([packed[pos], packed[pos + 1]]) as usize;
            let mut buf = Box::new([0u8; 65536]);
            buf[..plen].copy_from_slice(&packed[pos + 2..pos + 2 + plen]);
            pos += 2 + plen;
            let mut out = vec![0i16; chunk.len()];
            unsafe {
                test_hooks::C_UB = false;
                if is16 {
                    super::decompress_16bit_data(out.as_mut_ptr(), &buf, chunk.len() as u32 * 2);
                } else {
                    super::decompress_8bit_data(out.as_mut_ptr() as *mut i8, &buf, chunk.len() as u32);
                }
                assert!(!test_hooks::C_UB);
            }
            for (k, &v) in chunk.iter().enumerate() {
                let got = if is16 { out[k] as u16 } else { (unsafe { *(out.as_ptr() as *const u8).add(k) }) as u16 };
                assert_eq!(got, v, "case {n} sample {k} (16-bit: {is16})");
            }
        }
    }
}

#[derive(Default)]
struct Counts {
    compared: usize,
    loaded_ok: usize,
    ub_skipped: usize,
    short_smp: usize,
}

/// Loads `path` with both loaders and compares (only the Rust one if the C would hit UB).
unsafe fn compare_file(path: &Path, counts: &mut Counts) -> Result<(), String> {
    let name = path.display().to_string();
    let (f, size) = open(path).ok_or("open")?;

    test_hooks::C_UB = false;
    test_hooks::SHORT_SAMPLE_READ = false;
    reset_module_state();

    let ok_rust = loadIT(f, size);
    let log_rust = take_log();
    let pos_rust = tell(f);
    fclose(f);

    if test_hooks::C_UB {
        counts.ub_skipped += 1;
        free_module_state();
        resync()?;
        return Ok(());
    }

    let (f2, _) = open(path).ok_or("open")?;
    let ok_c = ref_loadIT(f2, size);
    let log_c = take_log();
    let pos_c = tell(f2);
    fclose(f2);

    counts.compared += 1;
    if ok_rust {
        counts.loaded_ok += 1;
    }
    let result = if ok_rust != ok_c {
        Err(format!("{name}: returned {ok_rust} vs C {ok_c}"))
    } else if log_rust != log_c {
        Err(format!("{name}: messages differ:\n  rust: {log_rust:?}\n  C:    {log_c:?}"))
    } else if pos_rust != pos_c {
        Err(format!("{name}: file position after loading {pos_rust} vs C {pos_c}"))
    } else {
        match compare_module_state(&name) {
            Err(e) if test_hooks::SHORT_SAMPLE_READ && e.contains(" data differs at byte ") => {
                counts.short_smp += 1;
                Ok(()) // uninitialized sample data past EOF
            }
            r => {
                if test_hooks::SHORT_SAMPLE_READ {
                    counts.short_smp += 1;
                }
                r
            }
        }
    };
    free_module_state();
    result
}

unsafe fn resync() -> Result<(), String> {
    let path = test_dir().join("resync.it");
    std::fs::write(&path, resync_file()).map_err(|e| e.to_string())?;
    ref_tmpBuffer = tmpBuffer;
    let mut c = Counts::default();
    compare_file(&path, &mut c)?;
    assert_eq!(c.compared, 1, "resync file must be comparable");
    Ok(())
}

fn test_dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("ft2_it_test_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    d
}

#[test]
fn it_loader_matches_c_on_generated_files() {
    let _g = crate::test_support::lock_globals();
    let count: usize = std::env::var("FT2_IT_GEN_COUNT").ok().and_then(|v| v.parse().ok()).unwrap_or(300);
    let keep_dir = std::env::var("FT2_IT_GEN_DIR").ok().map(PathBuf::from);
    if let Some(d) = &keep_dir {
        let _ = std::fs::create_dir_all(d);
    }
    let dir = test_dir();
    let mut rng = Rng(0x1234_5678_9ABC_DEF1);
    let mut counts = Counts::default();
    let mut mutants = 0;
    let mut base_skipped = 0;
    let mut exported = 0;
    let mut failures = Vec::new();

    unsafe {
        install_msg_boxes();
        test_hooks::MAX_TEST_SAMPLE_LEN = 1 << 20;
        resync().unwrap();

        for n in 0..count {
            let (base, self_contained) = gen_it(&mut rng);
            let mut files = vec![(format!("gen{n:04}.it"), base.clone())];
            for m in 0..8 {
                files.push((format!("gen{n:04}_m{m}.it"), mutate(&mut rng, &base)));
            }
            for (k, (fname, data)) in files.iter().enumerate() {
                let path = dir.join(fname);
                std::fs::write(&path, data).unwrap();
                if k == 0 {
                    // the unmutated files must be detected as IT
                    if let Some((f, _)) = open(&path) {
                        assert_eq!(ft2rs_detectModule(f), super::super::detect::FORMAT_IT, "{fname} not detected as IT");
                        fclose(f);
                    }
                } else {
                    mutants += 1;
                }
                let skipped = counts.ub_skipped;
                if let Err(e) = compare_file(&path, &mut counts) {
                    failures.push(e);
                }
                if k == 0 && counts.ub_skipped != skipped {
                    base_skipped += 1;
                }
                if k == 0 && self_contained && !test_hooks::SHORT_SAMPLE_READ && counts.ub_skipped == skipped {
                    // (exported files must compare cleanly on their own, in any order)
                    if let Some(d) = &keep_dir {
                        std::fs::write(d.join(fname), data).unwrap();
                        exported += 1;
                    }
                }
                let _ = std::fs::remove_file(&path);
            }
        }
        test_hooks::MAX_TEST_SAMPLE_LEN = 0;
    }
    let _ = std::fs::remove_dir_all(&dir);

    println!(
        "IT generated: {} base files + {mutants} mutants; {} compared with C ({} loaded OK, {} with short sample reads), {} skipped (C UB/oversized; {base_skipped} of them unmutated), {} mismatches",
        count,
        counts.compared,
        counts.loaded_ok,
        counts.short_smp,
        counts.ub_skipped,
        failures.len()
    );
    if keep_dir.is_some() {
        println!("IT generated: {exported} self-contained unmutated files written to FT2_IT_GEN_DIR");
    }
    for f in failures.iter().take(20) {
        println!("MISMATCH {f}");
    }
    assert!(failures.is_empty(), "{} mismatches", failures.len());
}
