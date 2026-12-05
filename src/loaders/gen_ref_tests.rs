//! Differential tests on generated files: MOD, STK, DIGI and BEM loaders
//! against the original C loaders (there are few or no real DIGI/BEM files
//! to test with, and the generated MODs cover rare variants: FLT8, HMNT,
//! >32 channels, ...).
//!
//! Each case is a synthesized valid module, optionally corrupted (random
//! byte changes and/or truncation), loaded by both the Rust and the C
//! loader; results are compared like in `ref_tests.rs`. Where the C loader
//! would run into undefined behavior (uninitialized reads, buffer
//! overflows: the Rust DIGI/BEM loaders flag those), the C isn't run.

#![allow(static_mut_refs, non_upper_case_globals)]

use std::ops::Range;
use std::path::{Path, PathBuf};

use super::common::*;
use super::ref_tests::*;
use crate::ft2_tables::{modPeriods, ptPeriods};

extern "C" {
    fn fclose(f: *mut File) -> i32;

    static mut ref_tmpBuffer: [u8; 65536];

    fn ref_loadMOD(f: *mut File, filesize: u32) -> bool;
    fn ref_loadSTK(f: *mut File, filesize: u32) -> bool;
    fn ref_loadDIGI(f: *mut File, filesize: u32) -> bool;
    fn ref_loadBEM(f: *mut File, filesize: u32) -> bool;
    fn ref_detectBEM(f: *mut File) -> bool;
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn below(&mut self, n: u32) -> u32 {
        if n == 0 {
            0
        } else {
            ((self.next() >> 32) % n as u64) as u32
        }
    }
    fn range(&mut self, lo: u32, hi: u32) -> u32 {
        lo + self.below(hi - lo + 1)
    }
    fn byte(&mut self) -> u8 {
        (self.next() >> 40) as u8
    }
    fn chance(&mut self, pct: u32) -> bool {
        self.below(100) < pct
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.byte()).collect()
    }
    fn rtext(&mut self, max: u32) -> Vec<u8> {
        let n = self.below(max) as usize;
        self.text(n)
    }
    fn text(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| if self.chance(3) { 0 } else { self.range(32, 126) as u8 }).collect()
    }
}

/// Corrupts `data` (or not): random byte changes outside `protected`, and/or truncation.
fn mutate(rng: &mut Rng, data: &mut Vec<u8>, protected: &[Range<usize>]) {
    mutate_p(rng, data, protected, 50);
}

/// `mutate` with `trunc_pct` percent of the cases truncated.
fn mutate_p(rng: &mut Rng, data: &mut Vec<u8>, protected: &[Range<usize>], trunc_pct: u32) {
    let trunc = rng.chance(trunc_pct);
    let mode = if rng.chance(50) { 1 } else { 0 } + if trunc { 2 } else { 0 };
    if mode == 1 || mode == 3 {
        for _ in 0..rng.range(1, 4) {
            if data.is_empty() {
                break;
            }
            // bias towards the start (headers)
            let lim = if rng.chance(50) { data.len().min(400) } else { data.len() };
            let pos = rng.below(lim as u32) as usize;
            if protected.iter().any(|r| r.contains(&pos)) {
                continue;
            }
            data[pos] = match rng.below(5) {
                0 => 0,
                1 => 0xFF,
                2 => data[pos] ^ (1 << rng.below(8)),
                _ => rng.byte(),
            };
        }
    }
    if mode >= 2 {
        let n = rng.below(data.len() as u32 + 1) as usize;
        data.truncate(n);
    }
}

#[derive(Default)]
struct Stats {
    cases: usize,
    compared: usize,
    skipped_c_ub: usize,
    loaded: usize,
    failures: Vec<String>,
}

/// Loads `data` with both loaders and compares. Returns Ok(false) if the C was skipped.
unsafe fn run_case(
    path: &Path,
    data: &[u8],
    name: &str,
    rust_load: LoadFn,
    c_load: LoadFn,
    ub_flag: Option<*mut bool>,
    detect: bool,
) -> Result<bool, String> {
    std::fs::write(path, data).map_err(|e| e.to_string())?;
    let (f, size) = open(path).ok_or("open")?;
    let (f2, _) = open(path).ok_or("open")?;

    let result = (|| {
        if detect {
            let (a, b) = (super::bem::detectBEM(f), ref_detectBEM(f2));
            if a != b {
                return Err(format!("{name}: detectBEM {a} vs C {b}"));
            }
            if tell(f) != tell(f2) {
                return Err(format!("{name}: position after detectBEM differs"));
            }
        }

        reset_module_state();
        ref_tmpBuffer = tmpBuffer; // (stale contents can be read; keep them in sync)
        if let Some(u) = ub_flag {
            *u = false;
        }

        let ok_rust = rust_load(f, size);
        let log_rust = take_log();
        if let Some(u) = ub_flag {
            if *u {
                return Ok(false); // the C would run into undefined behavior here
            }
        }
        let ok_c = c_load(f2, size);
        let log_c = take_log();
        let pos = (tell(f), tell(f2));

        if ok_rust != ok_c {
            Err(format!("{name}: returned {ok_rust} vs C {ok_c} (rust log {log_rust:?}, C log {log_c:?})"))
        } else if log_rust != log_c {
            Err(format!("{name}: messages differ:\n  rust: {log_rust:?}\n  C:    {log_c:?}"))
        } else if pos.0 != pos.1 {
            Err(format!("{name}: file position after loading {} vs C {}", pos.0, pos.1))
        } else {
            compare_module_state(name).map(|_| ok_rust)
        }
        .map(|loaded| {
            if loaded {
                LOADED.with(|l| l.set(l.get() + 1));
            }
            true
        })
    })();

    fclose(f);
    fclose(f2);
    free_module_state();
    result
}

thread_local! {
    static LOADED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

unsafe fn run_all(
    fmt: &str,
    n: usize,
    seed: u64,
    gen: &dyn Fn(&mut Rng) -> Option<Vec<u8>>,
    rust_load: LoadFn,
    c_load: LoadFn,
    ub_flag: Option<*mut bool>,
    detect: bool,
) -> Stats {
    let path: PathBuf = std::env::temp_dir().join(format!("ft2_gen_{}_{}.bin", fmt, std::process::id()));
    let mut st = Stats::default();
    let mut rng = Rng(seed);
    LOADED.with(|l| l.set(0));
    install_msg_boxes();
    for i in 0..n {
        let Some(data) = gen(&mut rng) else { continue };
        st.cases += 1;
        match run_case(&path, &data, &format!("{fmt} case {i}"), rust_load, c_load, ub_flag, detect) {
            Ok(true) => st.compared += 1,
            Ok(false) => st.skipped_c_ub += 1,
            Err(e) => {
                let dump = std::env::temp_dir().join(format!("ft2_gen_{fmt}_fail_{i}.bin"));
                let _ = std::fs::write(&dump, &data);
                st.failures.push(format!("{e} (file: {})", dump.display()));
            }
        }
    }
    st.loaded = LOADED.with(|l| l.get());
    let _ = std::fs::remove_file(&path);
    println!(
        "{fmt}: {} generated files, {} compared ({} loaded OK), {} identical, {} skipped (C UB)",
        st.cases,
        st.compared + st.failures.len(),
        st.loaded,
        st.compared,
        st.skipped_c_ub
    );
    for f in st.failures.iter().take(10) {
        println!("MISMATCH {f}");
    }
    st
}

fn push_be16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_be_bytes());
}

/// A 4-byte ProTracker-style pattern cell.
fn mod_cell(rng: &mut Rng, periods: &[u16]) -> [u8; 4] {
    let period: u16 = match rng.below(4) {
        0 => 0,
        1 => rng.below(4096) as u16,
        _ => periods[rng.below(periods.len() as u32) as usize],
    };
    let instr = rng.below(32) as u8;
    let efx = rng.below(16) as u8;
    let param = if rng.chance(30) { 0 } else { rng.byte() };
    [(instr & 0xF0) | (period >> 8) as u8, period as u8, ((instr & 0x0F) << 4) | efx, param]
}

/// modSmpHdr_t; returns (header, sample data length in bytes)
fn mod_smp_hdr(rng: &mut Rng) -> (Vec<u8>, usize) {
    let mut v = rng.text(22);
    let len = if rng.chance(40) { 0 } else { rng.range(1, 1500) as u16 };
    push_be16(&mut v, len);
    v.push(rng.byte()); // finetune
    v.push(rng.range(0, 80) as u8); // volume
    let (ls, ll) = match rng.below(4) {
        0 => (0, rng.below(2) as u16),
        1 => (rng.below(len as u32 + 1) as u16, rng.below(len as u32 + 1) as u16),
        2 => (rng.below(2 * len as u32 + 1) as u16, rng.below(len as u32 + 10) as u16), // (STK-style byte offsets)
        _ => (rng.below(65536) as u16, rng.below(65536) as u16),
    };
    push_be16(&mut v, ls);
    push_be16(&mut v, ll);
    (v, len as usize * 2)
}

fn gen_mod(rng: &mut Rng) -> Option<Vec<u8>> {
    const IDS: [(&[u8; 4], usize); 22] = [
        (b"M.K.", 4), (b"M!K!", 4), (b"NSMS", 4), (b"FLT4", 4), (b"EXO4", 4), (b"FLT8", 8), (b"EXO8", 8),
        (b"N.T.", 4), (b"M&K!", 4), (b"FEST", 4), (b"6CHN", 6), (b"0CHN", 0), (b"12CH", 12), (b"40CH", 40),
        (b"99CN", 99), (b"32CH", 32), (b"CD81", 8), (b"CD61", 6), (b"FA06", 6), (b"OKTA", 8), (b"OCTA", 8),
        (b"XXXX", 4),
    ];
    let (id, nch) = IDS[rng.below(IDS.len() as u32) as usize];
    let flt8 = id == b"FLT8" || id == b"EXO8";

    let mut v = rng.text(20);
    let mut smp_bytes = 0;
    for _ in 0..31 {
        let (h, n) = mod_smp_hdr(rng);
        v.extend_from_slice(&h);
        smp_bytes += n;
    }
    let num_orders = match rng.below(10) {
        0 => 129,
        1 => rng.byte() as u32,
        _ => rng.range(1, 128),
    };
    v.push(num_orders as u8);
    v.push(rng.byte()); // songLoopStart
    let max_patt = rng.range(1, 6);
    let mut max_order = 0;
    for i in 0..128 {
        let o = if i < num_orders || rng.chance(5) { rng.below(max_patt) } else { 0 };
        max_order = max_order.max(if flt8 { o >> 1 } else { o });
        v.push(o as u8);
    }
    v.extend_from_slice(id);

    let cells = if flt8 { (max_order as usize + 1) * 2 * 64 * 4 } else { (max_order as usize + 1) * 64 * nch.max(1) };
    for _ in 0..cells {
        v.extend_from_slice(&mod_cell(rng, &modPeriods));
    }
    v.extend(rng.bytes(smp_bytes));

    mutate(rng, &mut v, &[]);
    Some(v)
}

fn gen_stk(rng: &mut Rng) -> Option<Vec<u8>> {
    let mut v = if rng.chance(10) {
        let mut n = b"jjk55".to_vec();
        n.extend(if rng.chance(70) { vec![0u8; 15] } else { rng.text(15) });
        n
    } else {
        rng.text(20)
    };
    let mut smp_bytes = 0;
    for _ in 0..15 {
        let (h, n) = mod_smp_hdr(rng);
        v.extend_from_slice(&h);
        smp_bytes += n;
    }
    let num_orders = if rng.chance(10) { rng.byte() as u32 } else { rng.range(1, 128) };
    v.push(num_orders as u8);
    v.push(match rng.below(4) {
        0 => 0,
        1 => 120,
        _ => rng.byte(),
    }); // CIAVal
    let max_patt = rng.range(1, 6);
    let mut max_order = 0;
    for i in 0..128 {
        let o = if i < num_orders || rng.chance(5) { rng.below(max_patt) } else { 0 };
        max_order = max_order.max(o);
        v.push(o as u8);
    }

    // late-STK effects only in some files, to cover both conversion paths
    let late = rng.chance(50);
    for _ in 0..(max_order as usize + 1) * 64 * 4 {
        let mut c = mod_cell(rng, &ptPeriods);
        if !late && (c[2] & 0x0F) >= 0xC {
            c[2] &= 0xF3;
        }
        v.extend_from_slice(&c);
    }
    v.extend(rng.bytes(smp_bytes));

    mutate(rng, &mut v, &[]);
    Some(v)
}

fn gen_digi(rng: &mut Rng) -> Option<Vec<u8>> {
    use super::digi::*;

    let mut h = vec![0u8; DIGI_HDR_SIZE];
    h[..20].copy_from_slice(b"DIGI Booster module\0");
    h[20..24].copy_from_slice(b"V1.6");
    h[24] = 0x16;
    let nch = if rng.chance(5) { rng.byte() } else { rng.range(1, 8) as u8 };
    h[HDR_NUM_CHANNELS] = nch;
    let packed = rng.chance(50);
    h[HDR_PACKED_PATTERNS_FLAG] = packed as u8;
    let num_patterns = rng.range(1, 6);
    h[HDR_NUM_PATTERNS] = (num_patterns - 1) as u8;
    h[HDR_NUM_ORDERS] = if rng.chance(5) { rng.byte() } else { rng.range(0, 127) as u8 };
    for i in 0..128 {
        h[HDR_ORDERS + i] = rng.below(num_patterns) as u8;
    }
    let mut smp_bytes = 0;
    for i in 0..31 {
        let len = if rng.chance(40) { 0 } else { rng.range(1, 3000) };
        smp_bytes += len as usize;
        let (ls, ll) = match rng.below(3) {
            0 => (0, rng.below(3)),
            1 => (rng.below(len + 1), rng.below(len + 1)),
            _ => (rng.next() as u32 >> rng.below(32), rng.next() as u32 >> rng.below(32)),
        };
        h[HDR_SMP_LENGTH + i * 4..][..4].copy_from_slice(&len.to_be_bytes());
        h[HDR_SMP_LOOP_START + i * 4..][..4].copy_from_slice(&ls.to_be_bytes());
        h[HDR_SMP_LOOP_LENGTH + i * 4..][..4].copy_from_slice(&ll.to_be_bytes());
        h[HDR_SMP_VOLUME + i] = rng.range(0, 70) as u8;
        h[HDR_SMP_FINETUNE + i] = rng.byte();
        h[HDR_SMP_NAME + i * 30..][..30].copy_from_slice(&rng.text(30));
    }
    h[HDR_NAME..HDR_NAME + 32].copy_from_slice(&rng.text(32));

    let mut v = h;
    let nch_data = (nch as usize).min(8);
    for _ in 0..num_patterns {
        if packed {
            let masks = rng.bytes(64);
            let mut n = 0;
            for &m in &masks {
                for ch in 0..nch_data {
                    if m & (128 >> ch) != 0 {
                        n += 1;
                    }
                }
            }
            push_be16(&mut v, (64 + n * 4) as u16);
            v.extend_from_slice(&masks);
            for _ in 0..n {
                v.extend_from_slice(&mod_cell(rng, &ptPeriods));
            }
        } else {
            for _ in 0..64 * nch_data {
                v.extend_from_slice(&mod_cell(rng, &ptPeriods));
            }
        }
    }
    v.extend(rng.bytes(smp_bytes));

    mutate(rng, &mut v, &[]);

    // (skip huge sample lengths: gigabyte allocations, slow and not interesting)
    if v.len() >= DIGI_HDR_SIZE {
        for i in 0..31 {
            let len = be32(&v, HDR_SMP_LENGTH + i * 4) as i32;
            if len > 1 << 22 {
                return None;
            }
        }
    }
    Some(v)
}

/// Generator for BEM files. Kept within what the C handled without
/// undefined behavior (every track fits every pattern, tracks < patterns),
/// except for a few variants that the Rust loader flags (and the C is
/// then skipped). Corruption avoids the fields that would shift parsing of
/// the instrument section (it would read gigabyte sample lengths).
fn gen_bem(rng: &mut Rng) -> Option<Vec<u8>> {
    let mut protected: Vec<Range<usize>> = Vec::new();
    let mut v: Vec<u8> = Vec::new();

    fn le16(v: &mut Vec<u8>, x: u16) {
        v.extend_from_slice(&x.to_le_bytes());
    }
    fn string(v: &mut Vec<u8>, p: &mut Vec<Range<usize>>, s: &[u8]) {
        p.push(v.len()..v.len() + 2);
        v.extend_from_slice(&(s.len() as u16).to_le_bytes());
        v.extend_from_slice(s);
    }

    let numchn = rng.range(1, 8) as u8;
    let numpat = rng.range(1, 6) as u16;
    let numtrk = if rng.chance(5) { 0 } else { rng.range(1, numpat as u32) as u16 };
    let numins = if rng.chance(5) { rng.range(129, 140) as u16 } else { rng.range(0, 6) as u16 };
    let rows: u16 = [1, 16, 64, 100, 256][rng.below(5) as usize];
    let vary_rows = rng.chance(10);

    v.extend_from_slice(b"UN05");
    v.push(if rng.chance(3) { 40 } else { numchn });
    let numpos = if rng.chance(3) { 300 } else { rng.range(1, 30) as u16 };
    le16(&mut v, numpos);
    le16(&mut v, rng.below(30) as u16);
    le16(&mut v, numpat);
    le16(&mut v, numtrk);
    protected.push(v.len()..v.len() + 2);
    le16(&mut v, numins);
    v.push(rng.byte()); // initspeed
    v.push(rng.byte()); // inittempo
    for _ in 0..256 {
        v.push(rng.below(numpat as u32) as u8);
    }
    v.extend(rng.bytes(32)); // panning
    v.push(if rng.chance(5) { 0 } else { 1 | (rng.byte() & 2) }); // flags

    // song name (long ones overflow into the instrument names in the C), tracker, comment
    let name_len = if rng.chance(5) { rng.range(21, 3000) } else { rng.range(0, 20) } as usize;
    let name = rng.text(name_len);
    string(&mut v, &mut protected, &name);
    let mut tracker = b"FastTracker v2.00".to_vec();
    if rng.chance(5) {
        tracker[3] = b'x';
    }
    tracker.extend(rng.rtext(20));
    string(&mut v, &mut protected, &tracker);
    let comment = rng.rtext(60);
    string(&mut v, &mut protected, &comment);

    let mut smp_bytes = 0;
    for _ in 0..numins {
        let num_samples = if rng.chance(1) { rng.range(17, 20) } else { rng.range(0, 4) } as u8;
        protected.push(v.len()..v.len() + 1);
        v.push(num_samples);
        for _ in 0..96 {
            v.push(rng.below(num_samples as u32 + 1) as u8);
        }
        v.extend(rng.bytes(5)); // vol env flags, length, sustain, loop start/end
        v.extend(rng.bytes(48)); // vol env points
        v.extend(rng.bytes(5)); // pan env
        v.extend(rng.bytes(48));
        v.extend(rng.bytes(4)); // auto-vibrato
        v.extend(rng.bytes(2)); // fadeout
        let n = rng.rtext(30);
        string(&mut v, &mut protected, &n);

        for _ in 0..num_samples {
            v.extend(rng.bytes(5)); // finetune, (skipped), relativeNote, volume, panning
            let len = if rng.chance(20) { 0 } else { rng.range(1, 2000) };
            protected.push(v.len()..v.len() + 4);
            v.extend_from_slice(&len.to_le_bytes());
            let ls = rng.below(len + 1);
            v.extend_from_slice(&ls.to_le_bytes());
            let le = if rng.chance(80) { rng.range(ls, len.max(ls)) } else { rng.next() as u32 };
            v.extend_from_slice(&le.to_le_bytes());
            let flags = match rng.below(3) {
                0 => 0,
                1 => [1u16, 16, 32, 17, 33, 48, 49][rng.below(7) as usize],
                _ => rng.below(65536) as u16,
            };
            protected.push(v.len()..v.len() + 2);
            v.extend_from_slice(&flags.to_le_bytes());
            let n = rng.rtext(30);
            string(&mut v, &mut protected, &n);
            smp_bytes += len as usize * if flags & 1 != 0 { 2 } else { 1 };
        }
    }

    // rows per pattern, track list
    for _ in 0..numpat {
        le16(&mut v, if vary_rows { rng.range(0, 300) as u16 } else { rows });
    }
    for _ in 0..numpat as usize * numchn as usize {
        le16(&mut v, rng.below(numtrk as u32).min(numtrk.saturating_sub(1) as u32) as u16);
    }

    // tracks
    let illegal_pct = if rng.chance(10) { 10 } else { 0 };
    for _ in 0..numtrk {
        let mut t: Vec<u8> = Vec::new();
        let mut r = 0u32;
        while r < rows as u32 && !rng.chance(5) {
            let rep = rng.below(8.min(rows as u32 - r));
            let mut ops: Vec<u8> = Vec::new();
            for _ in 0..rng.below(5) {
                let op = match rng.below(20) {
                    0..=4 => 1,                        // note
                    5..=7 => 2,                        // instrument
                    8..=12 => rng.range(3, 18) as u8,  // PT effect
                    13..=15 => rng.range(26, 29) as u8, // XM effect
                    16..=18 => rng.range(19, 25) as u8, // unsupported (S3M)
                    _ => {
                        if rng.chance(illegal_pct) {
                            rng.range(30, 255) as u8 // illegal
                        } else if rng.chance(10) {
                            0 // (ends the row early; desyncs the rest of the track)
                        } else {
                            1
                        }
                    }
                };
                ops.push(op);
                if op != 0 {
                    ops.push(rng.byte());
                }
            }
            ops.truncate(30);
            t.push(((rep as u8) << 5) | (ops.len() as u8 + 1));
            t.extend_from_slice(&ops);
            r += rep + 1;
        }
        if rng.chance(50) {
            t.push(0);
        }
        if t.is_empty() {
            t.push(0);
        }
        protected.push(v.len()..v.len() + 2);
        le16(&mut v, t.len() as u16);
        v.extend_from_slice(&t);
    }

    v.extend(rng.bytes(smp_bytes));

    mutate_p(rng, &mut v, &protected, 20);
    Some(v)
}

#[test]
fn generated_modules_match_c() {
    let _g = crate::test_support::lock_globals();
    let n: usize = std::env::var("FT2_TEST_GEN_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(2000);
    let mut bad = 0;
    unsafe {
        let digi_ub = std::ptr::addr_of_mut!(super::digi::c_ub_hit);
        let bem_ub = std::ptr::addr_of_mut!(super::bem::c_ub_hit);
        for st in [
            run_all("MOD", n, 0x1234_5678_9ABC_DEF1, &gen_mod, super::mod_loader::loadMOD, ref_loadMOD, None, false),
            run_all("STK", n, 0x0FED_CBA9_8765_4321, &gen_stk, super::stk::loadSTK, ref_loadSTK, None, false),
            run_all("DIGI", n, 0x1357_9BDF_2468_ACE0, &gen_digi, super::digi::loadDIGI, ref_loadDIGI, Some(digi_ub), false),
            run_all("BEM", n, 0x0246_8ACE_1357_9BDF, &gen_bem, super::bem::loadBEM, ref_loadBEM, Some(bem_ub), true),
        ] {
            bad += st.failures.len();
            // most cases must actually be compared
            assert!(st.compared * 2 > st.cases, "too few cases compared");
        }
    }
    assert_eq!(bad, 0, "{bad} mismatches");
}
