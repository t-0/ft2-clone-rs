//! Differential tests: the Rust replayer against the original
//! `ft2_replayer.c`. Only built when FT2_REF_DIR holds the pre-port
//! `ft2_replayer.c` (see `build_c_reference` in build.rs and PORTING.md).
//!
//! Random songs (every effect, volume column command, envelope mode, muted
//! channels, odd instruments...) are played by both replayers tick by tick;
//! after every tick the channel states and song state must be identical.
//! Instruments and patterns are shared (same memory); each replayer has its
//! own song/channel state.

#![allow(static_mut_refs)]

use std::ffi::{c_char, c_void};
use std::ptr::addr_of_mut;

use crate::ft2_audio::audio;
use crate::ft2_replayer::*;
use crate::ft2_structs::editor;
use crate::ft2_tables::{amigaPeriodLUT, linearPeriodLUT};

extern "C" {
    static mut ref_song: Song;
    static mut ref_channel: [Channel; MAX_CHANNELS];
    static mut ref_instr: [*mut Instr; 128 + 4];
    static mut ref_pattern: [*mut Note; MAX_PATTERNS];
    static mut ref_patternNumRows: [i16; MAX_PATTERNS];
    static mut ref_playMode: i8;
    static mut ref_songPlaying: bool;
    static mut ref_note2PeriodLUT: *const u16;

    fn ref_tickReplayer();
    fn ref_calcReplayerVars(referenceFt2AudioFreq: i32, audioFreq: i32);
    fn ref_calcMiscReplayerVars();
    fn ref_playTone(chNum: u8, insNum: u8, note: u8, vol: i8, midiVibDepth: u16, midiPitch: u16);
    fn ref_getPianoKey(period: i32, finetune: i8, relativeNote: i8) -> i32;
    fn ref_period2VoiceDelta(period: u32) -> i64;
    fn ref_period2ScopeDelta(period: u32) -> i64;
    fn ref_period2ScopeDrawDelta(period: u32) -> i64;
    fn ref_getSampleC4Hz(s: *mut Sample) -> i32;
    fn ref_setSampleC4Hz(s: *mut Sample, dC4Hz: f64);
    fn ref_delta2Samp(p: *mut i8, length: i32, smpFlags: u8);
    fn ref_samp2Delta(p: *mut i8, length: i32, smpFlags: u8);
    fn ref_conv8BitSample(p: *mut i8, length: i32, stereo: bool);
    fn ref_conv16BitSample(p: *mut i8, length: i32, stereo: bool);
    fn ref_fixString(str: *mut c_char, lastChrPos: i32);
    fn ref_getUsedSamples(smpNum: i16) -> i16;
    fn ref_getRealUsedSamples(smpNum: i16) -> i16;
}

/// xorshift64*, deterministic
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
    fn u8(&mut self) -> u8 {
        self.next() as u8
    }
}

fn bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

/// Name of the channel_t field at byte `off` (for failure messages).
fn channel_field(off: usize) -> &'static str {
    macro_rules! fields {
        ($($f:ident),*) => {{
            let mut v = vec![$((std::mem::offset_of!(Channel, $f), stringify!($f))),*];
            v.sort();
            v
        }};
    }
    let f = fields!(dontRenderThisChannel, keyOff, channelOff, mute, semitonePortaMode, status, tmpStatus, relativeNote,
        finetune, smpNum, instrNum, efxData, efx, sampleOffset, tremorParam, tremorPos, globVolSlideSpeed,
        panningSlideSpeed, vibTremCtrl, portamentoDirection, vibratoPos, tremoloPos, vibratoSpeed, vibratoDepth,
        tremoloSpeed, tremoloDepth, patternLoopStartRow, patternLoopCounter, volSlideSpeed, fVolSlideUpSpeed,
        fVolSlideDownSpeed, fPitchSlideUpSpeed, fPitchSlideDownSpeed, efPitchSlideUpSpeed, efPitchSlideDownSpeed,
        pitchSlideUpSpeed, pitchSlideDownSpeed, noteRetrigSpeed, noteRetrigCounter, noteRetrigVol, volColumnVol,
        noteNum, panEnvPos, autoVibPos, volEnvPos, realVol, oldVol, outVol, oldPan, outPan, finalPan, midiPitch,
        volEnvDelta, volEnvValue, panEnvDelta, panEnvValue, outPeriod, realPeriod, finalPeriod, copyOfInstrAndNote,
        portamentoTargetPeriod, portamentoSpeed, volEnvTick, panEnvTick, autoVibAmp, autoVibSweep, midiVibDepth,
        fadeoutVol, fadeoutSpeed, smpStartPos, fFinalVol, smpPtr, instrPtr);
    f.iter().rev().find(|(o, _)| *o <= off).map(|(_, n)| *n).unwrap_or("?")
}

struct TestSong {
    instruments: Vec<Box<Instr>>,
    /// separate copies for the C replayer (the replayer can write to
    /// instruments: the MIDI mod-wheel auto-vibrato rate hack)
    ref_instruments: Vec<Box<Instr>>,
    patterns: Vec<Vec<Note>>,
    _sample_data: Vec<i8>,
}

/// A random envelope: mostly increasing x, y mostly 0..64.
fn random_envelope(rng: &mut Rng, points: &mut [[i16; 2]; 12]) -> (u8, u8, u8, u8, u8) {
    let mut x = 0i16;
    for p in points.iter_mut() {
        p[0] = x;
        x = x.wrapping_add(if rng.chance(90) { rng.below(24) as i16 } else { -(rng.below(10) as i16) });
        p[1] = if rng.chance(95) { rng.below(65) as i16 } else { rng.next() as i16 };
    }
    let length = rng.below(13) as u8;
    let flags = rng.below(8) as u8;
    (length, flags, rng.below(12) as u8, rng.below(12) as u8, rng.below(12) as u8)
}

unsafe fn build_song(rng: &mut Rng) -> TestSong {
    let sample_data = vec![1i8; 64];
    let mut instruments = Vec::new();

    for _ in 0..12 {
        let mut ins: Box<Instr> = Box::new(std::mem::zeroed());
        for v in ins.note2SampleLUT.iter_mut() {
            *v = rng.below(16) as u8;
        }
        let (len, flags, sus, ls, le) = random_envelope(rng, &mut ins.volEnvPoints);
        (ins.volEnvLength, ins.volEnvFlags, ins.volEnvSustain, ins.volEnvLoopStart, ins.volEnvLoopEnd) = (len, flags, sus, ls, le);
        let (len, flags, sus, ls, le) = random_envelope(rng, &mut ins.panEnvPoints);
        (ins.panEnvLength, ins.panEnvFlags, ins.panEnvSustain, ins.panEnvLoopStart, ins.panEnvLoopEnd) = (len, flags, sus, ls, le);
        ins.fadeout = if rng.chance(30) { 0 } else { rng.below(4096) as u16 };
        ins.autoVibType = rng.below(4) as u8;
        ins.autoVibSweep = if rng.chance(50) { 0 } else { rng.u8() };
        ins.autoVibDepth = if rng.chance(40) { 0 } else { rng.below(16) as u8 };
        ins.autoVibRate = rng.below(64) as u8;
        ins.mute = rng.chance(5);
        for s in ins.smp.iter_mut() {
            s.volume = rng.below(65) as u8;
            s.panning = rng.u8();
            s.finetune = rng.u8() as i8;
            s.relativeNote = (rng.below(97) as i32 - 48) as i8;
            s.flags = rng.below(4) as u8 | if rng.chance(50) { SAMPLE_16BIT } else { 0 };
            s.length = rng.below(100_000) as i32;
            s.dataPtr = if rng.chance(90) { sample_data.as_ptr() as *mut i8 } else { std::ptr::null_mut() };
        }
        instruments.push(ins);
    }

    let num_patterns = 1 + rng.below(8) as usize;
    let mut patterns = Vec::new();
    for _ in 0..num_patterns {
        let rows = 1 + rng.below(80) as usize;
        let mut p = vec![Note { note: 0, instr: 0, vol: 0, efx: 0, efxData: 0 }; rows * MAX_CHANNELS];
        for n in p.iter_mut() {
            if rng.chance(55) {
                continue; // empty cell
            }
            n.note = match rng.below(10) {
                0 => NOTE_OFF,
                1..=2 => 0,
                _ => 1 + rng.below(96) as u8,
            };
            n.instr = match rng.below(10) {
                0..=3 => 0,
                4 => rng.u8(), // includes > MAX_INST
                _ => 1 + rng.below(14) as u8, // some unallocated
            };
            n.vol = if rng.chance(50) { 0 } else { rng.u8() };
            n.efx = if rng.chance(30) { 0 } else if rng.chance(95) { rng.below(36) as u8 } else { rng.u8() };
            n.efxData = match n.efx {
                // keep position jumps/breaks/speed from making songs trivial, but still cover them
                0x0B => rng.below(6) as u8,
                0x0F => if rng.chance(70) { 1 + rng.below(12) as u8 } else { rng.u8() },
                _ => rng.u8(),
            };
            if n.efx == 0x0F && n.efxData == 0 && rng.chance(80) {
                n.efxData = 3; // speed 0 stops the song; only sometimes
            }
        }
        patterns.push(p);
    }

    let ref_instruments = instruments.iter().map(|i| Box::new(**i)).collect();
    TestSong { instruments, ref_instruments, patterns, _sample_data: sample_data }
}

unsafe fn install_song(rng: &mut Rng, ts: &mut TestSong, linear: bool) {
    let lut = if linear { linearPeriodLUT.as_ptr() } else { amigaPeriodLUT.as_ptr() };
    audio.linearPeriodsFlag = linear;
    note2PeriodLUT = lut;
    ref_note2PeriodLUT = lut;

    let instr_tab = addr_of_mut!(instr);
    let ref_tab = addr_of_mut!(ref_instr);
    *instr_tab = [std::ptr::null_mut(); 132];
    *ref_tab = [std::ptr::null_mut(); 132];
    (*instr_tab)[0] = &mut *ts.instruments[0];
    (*ref_tab)[0] = &mut *ts.ref_instruments[0];
    for i in 1..ts.instruments.len() {
        // leave some instrument slots unallocated
        let slot = i + rng.below(2) as usize;
        (*instr_tab)[slot] = &mut *ts.instruments[i];
        (*ref_tab)[slot] = &mut *ts.ref_instruments[i];
    }

    pattern = [std::ptr::null_mut(); MAX_PATTERNS];
    patternNumRows = [64; MAX_PATTERNS];
    for (i, p) in ts.patterns.iter_mut().enumerate() {
        pattern[i] = p.as_mut_ptr();
        patternNumRows[i] = (p.len() / MAX_CHANNELS) as i16;
    }
    ref_pattern = pattern;
    ref_patternNumRows = patternNumRows;

    let s = addr_of_mut!(song);
    *s = std::mem::zeroed();
    (*s).numChannels = 2 * (1 + rng.below(16) as i32);
    (*s).songLength = 1 + rng.below(20) as u16;
    for o in (*s).orders.iter_mut() {
        *o = rng.below(ts.patterns.len() as u64 + 1) as u8; // may point at an empty pattern
    }
    (*s).songLoopStart = rng.below((*s).songLength as u64) as u16;
    (*s).speed = 1 + rng.below(8) as u16;
    (*s).initialSpeed = (*s).speed;
    (*s).BPM = 32 + rng.below(224) as u16;
    (*s).globalVolume = 64;
    (*s).tick = 1;
    (*s).pattNum = (*s).orders[0] as i16;
    (*s).currNumRows = patternNumRows[(*s).pattNum as usize];
    ref_song = *s;

    let c = addr_of_mut!(channel);
    *c = std::mem::zeroed();
    for ch in (*c).iter_mut() {
        ch.instrPtr = instr[0];
        ch.status = CS_UPDATE_VOL;
        ch.oldPan = 128;
        ch.outPan = 128;
        ch.finalPan = 128;
        ch.channelOff = rng.chance(5);
    }
    ref_channel = *c;
    for ch in (*addr_of_mut!(ref_channel)).iter_mut() {
        ch.instrPtr = ref_instr[0];
    }

    playMode = if rng.chance(80) { PLAYMODE_SONG } else { PLAYMODE_PATT };
    ref_playMode = playMode;
    songPlaying = true;
    ref_songPlaying = true;
}

/// Which instrument slot `p` is (first match), or None for NULL/unknown.
fn instr_slot(p: *mut Instr, tab: &[*mut Instr; 132]) -> Option<usize> {
    if p.is_null() {
        return None;
    }
    tab.iter().position(|&q| q == p)
}

/// The instrument (slot, pointer) whose memory contains `addr`.
fn smp_owner(addr: usize, tab: &[*mut Instr; 132]) -> Option<(usize, *mut Instr)> {
    tab.iter().enumerate().find_map(|(i, &q)| {
        let start = q as usize;
        (!q.is_null() && addr >= start && addr < start + std::mem::size_of::<Instr>()).then_some((i, q))
    })
}

unsafe fn compare(tag: &str) {
    let n = song.numChannels as usize;
    for i in 0..n {
        // instrPtr/smpPtr point into each side's own instrument copies:
        // compare them as (instrument slot, sample offset) instead
        let mut ca = *addr_of_mut!(channel[i]);
        let mut cb = *addr_of_mut!(ref_channel[i]);
        let (ia, sa) = (instr_slot(ca.instrPtr, &*addr_of_mut!(instr)), ca.smpPtr as usize);
        let (ib, sb) = (instr_slot(cb.instrPtr, &*addr_of_mut!(ref_instr)), cb.smpPtr as usize);
        assert_eq!(ia, ib, "{tag}: channel {i} instrPtr differs");
        let smp_off = |s: usize, ins: *mut Instr| if s == 0 || ins.is_null() { None } else { Some(s.wrapping_sub(ins as usize)) };
        let owner_a = smp_owner(sa, &*addr_of_mut!(instr));
        let owner_b = smp_owner(sb, &*addr_of_mut!(ref_instr));
        assert_eq!(
            (owner_a.map(|(slot, _)| slot), owner_a.and_then(|(_, ins)| smp_off(sa, ins))),
            (owner_b.map(|(slot, _)| slot), owner_b.and_then(|(_, ins)| smp_off(sb, ins))),
            "{tag}: channel {i} smpPtr differs"
        );
        ca.instrPtr = std::ptr::null_mut();
        cb.instrPtr = std::ptr::null_mut();
        ca.smpPtr = std::ptr::null_mut();
        cb.smpPtr = std::ptr::null_mut();
        let a = bytes(&ca);
        let b = bytes(&cb);
        if let Some(off) = (0..a.len()).find(|&o| a[o] != b[o]) {
            panic!("{tag}: channel {i} differs at byte {off} ({})", channel_field(off));
        }
    }
    let a = bytes(&*addr_of_mut!(song));
    let b = bytes(&*addr_of_mut!(ref_song));
    if let Some(off) = (0..a.len()).find(|&o| a[o] != b[o]) {
        panic!("{tag}: song differs at byte {off}");
    }
}

#[test]
fn replayer_matches_c_tick_by_tick() {
    let _g = crate::test_support::lock_globals();
    let mut rng = Rng(0x5EED_F72);
    let mut ticks = 0usize;
    let mut rows = 0usize;
    let mut tones = 0usize;

    unsafe {
        calcMiscReplayerVars();
        ref_calcMiscReplayerVars();
        calcReplayerVars(FT2_REF_AUDIO_RATE, 48000);
        ref_calcReplayerVars(FT2_REF_AUDIO_RATE, 48000);

        for song_num in 0..300 {
            let mut ts = build_song(&mut rng);
            let linear = song_num % 2 == 0;
            install_song(&mut rng, &mut ts, linear);
            compare("initial");

            for t in 0..2000 {
                // occasionally jam a note (keyboard/MIDI path)
                if rng.chance(2) {
                    let (chn, ins, note, vol) = (
                        rng.below(song.numChannels as u64) as u8,
                        rng.below(14) as u8,
                        if rng.chance(15) { NOTE_OFF } else { rng.below(98) as u8 },
                        if rng.chance(50) { -1 } else { rng.below(65) as i8 },
                    );
                    let (vib, pitch) = if rng.chance(20) { (rng.next() as u16 & 0x3FFF, rng.next() as u16 & 0xFF) } else { (0, 0) };
                    playTone(chn, ins, note, vol, vib, pitch);
                    ref_playTone(chn, ins, note, vol, vib, pitch);
                    tones += 1;
                    compare(&format!("song {song_num} playTone"));
                }

                // some ticks with the song stopped (envelopes/vibrato only)
                let playing = !(t > 1800 && song_num % 3 == 0);
                songPlaying = playing;
                ref_songPlaying = playing;

                let row_before = song.row;
                tickReplayer();
                ref_tickReplayer();
                ticks += 1;
                rows += (song.row != row_before) as usize;

                compare(&format!("song {song_num} (linear={linear}) tick {t}"));

                // a song with speed 0 never advances; move on
                if song.speed == 0 {
                    break;
                }
            }
        }

        // don't leave dangling pointers to freed test data
        instr = [std::ptr::null_mut(); 132];
        ref_instr = [std::ptr::null_mut(); 132];
        pattern = [std::ptr::null_mut(); MAX_PATTERNS];
        ref_pattern = [std::ptr::null_mut(); MAX_PATTERNS];
        channel = std::mem::zeroed();
        ref_channel = std::mem::zeroed();
        songPlaying = false;
        ref_songPlaying = false;
        std::ptr::write_volatile(addr_of_mut!(editor.wavReachedEndFlag), false);
    }

    println!("{ticks} ticks ({rows} row changes) and {tones} playTone calls: channel and song state identical to C after every one");
}

#[test]
fn helper_functions_match_c() {
    let _g = crate::test_support::lock_globals();
    let mut rng = Rng(77);
    unsafe {
        calcMiscReplayerVars();
        ref_calcMiscReplayerVars();
        for (ref_freq, freq) in [(44000, 48000), (48000, 96000), (44000, 44100)] {
            calcReplayerVars(ref_freq, freq);
            ref_calcReplayerVars(ref_freq, freq);
            for linear in [true, false] {
                audio.linearPeriodsFlag = linear;
                for _ in 0..20000 {
                    let period = rng.below(70000) as u32;
                    assert_eq!(period2VoiceDelta(period), ref_period2VoiceDelta(period));
                    assert_eq!(period2ScopeDelta(period), ref_period2ScopeDelta(period));
                    assert_eq!(period2ScopeDrawDelta(period), ref_period2ScopeDrawDelta(period));

                    let (p, ft, rn) = (rng.below(40000) as i32 - 1000, rng.u8() as i8, rng.u8() as i8);
                    assert_eq!(getPianoKey(p, ft, rn), ref_getPianoKey(p, ft, rn), "getPianoKey({p}, {ft}, {rn})");

                    let mut s: Sample = std::mem::zeroed();
                    s.finetune = rng.u8() as i8;
                    s.relativeNote = rng.u8() as i8;
                    assert_eq!(getSampleC4Hz(&mut s), ref_getSampleC4Hz(&mut s));

                    let hz = (rng.below(2_000_000) as f64) / 7.0 - 100.0;
                    let (mut a, mut b): (Sample, Sample) = (std::mem::zeroed(), std::mem::zeroed());
                    setSampleC4Hz(&mut a, hz);
                    ref_setSampleC4Hz(&mut b, hz);
                    assert_eq!((a.finetune, a.relativeNote), (b.finetune, b.relativeNote), "setSampleC4Hz({hz})");
                }
            }
        }

        // sample conversions
        for _ in 0..200 {
            let len = rng.below(500) as i32;
            let data: Vec<i8> = (0..len * 2).map(|_| rng.u8() as i8).collect();
            let flags = rng.below(64) as u8 & (SAMPLE_16BIT | SAMPLE_STEREO);
            let stereo = rng.chance(50);

            let (mut a, mut b) = (data.clone(), data.clone());
            delta2Samp(a.as_mut_ptr(), len, flags);
            ref_delta2Samp(b.as_mut_ptr(), len, flags);
            assert_eq!(a, b, "delta2Samp");

            samp2Delta(a.as_mut_ptr(), len, flags);
            ref_samp2Delta(b.as_mut_ptr(), len, flags);
            assert_eq!(a, b, "samp2Delta");

            let (mut a, mut b) = (data.clone(), data.clone());
            conv8BitSample(a.as_mut_ptr(), len * 2, stereo);
            ref_conv8BitSample(b.as_mut_ptr(), len * 2, stereo);
            assert_eq!(a, b, "conv8BitSample");

            let (mut a, mut b) = (data.clone(), data.clone());
            conv16BitSample(a.as_mut_ptr(), len, stereo);
            ref_conv16BitSample(b.as_mut_ptr(), len, stereo);
            assert_eq!(a, b, "conv16BitSample");
        }

        // fixString
        for _ in 0..2000 {
            let mut s: Vec<c_char> = (0..24).map(|_| *b"ab \x1a\x00".get(rng.below(5) as usize).unwrap() as c_char).collect();
            let mut t = s.clone();
            fixString(s.as_mut_ptr(), 21);
            ref_fixString(t.as_mut_ptr(), 21);
            assert_eq!(s, t);
        }

        // getUsedSamples / getRealUsedSamples
        let mut ins: Box<Instr> = Box::new(std::mem::zeroed());
        let data = [0i8; 4];
        for _ in 0..500 {
            for v in ins.note2SampleLUT.iter_mut() {
                *v = if rng.chance(90) { 0 } else { rng.below(16) as u8 };
            }
            for s in ins.smp.iter_mut() {
                s.dataPtr = if rng.chance(30) { data.as_ptr() as *mut i8 } else { std::ptr::null_mut() };
                s.name[0] = if rng.chance(20) { b'x' as c_char } else { 0 };
            }
            instr[5] = &mut *ins;
            ref_instr[5] = &mut *ins;
            assert_eq!(getUsedSamples(5), ref_getUsedSamples(5));
            assert_eq!(getRealUsedSamples(5), ref_getRealUsedSamples(5));
        }
        instr[5] = std::ptr::null_mut();
        ref_instr[5] = std::ptr::null_mut();
    }
    let _ = std::ptr::null::<c_void>();
}

/* ----------------------------------------------------------------------- */
/*                        REAL MODULES (optional)                          */
/* ----------------------------------------------------------------------- */

mod real_modules {
    use super::*;
    use std::ffi::CString;

    extern "C" {
        static mut songTmp: Song;
        static mut instrTmp: [*mut Instr; 1 + 256];
        static mut patternTmp: [*mut Note; MAX_PATTERNS];
        static mut patternNumRowsTmp: [i16; MAX_PATTERNS];
        static mut tmpLinearPeriodsFlag: bool;

        fn loadXM(f: *mut c_void, filesize: u32) -> bool;
        fn loadS3M(f: *mut c_void, filesize: u32) -> bool;
        fn loadMOD(f: *mut c_void, filesize: u32) -> bool;
        fn loadIT(f: *mut c_void, filesize: u32) -> bool;
        fn sanitizeInstrument(ins: *mut Instr);
        fn sanitizeSample(s: *mut Sample);

        fn fopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
        fn fclose(f: *mut c_void) -> i32;
    }

    // Stand-ins for the GUI message boxes the loaders may call.
    unsafe extern "C" fn msg_box(_text: *const c_char) {}
    unsafe extern "C" fn sys_req(_t: i16, _h: *const c_char, _x: *const c_char, _cb: Option<extern "C" fn()>) -> i16 {
        1
    }

    /// Load a module the way `loadMusicUnthreaded()` + `setupLoadedModule()`
    /// do, minus the GUI. Returns false if the format isn't handled.
    unsafe fn load(path: &std::path::Path) -> bool {
        let loader: unsafe extern "C" fn(*mut c_void, u32) -> bool =
            match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
                Some("xm") => loadXM,
                Some("s3m") => loadS3M,
                Some("mod") => loadMOD,
                Some("it") => loadIT,
                // Amiga-style "mod.name"
                _ if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.to_ascii_lowercase().starts_with("mod.")) => loadMOD,
                _ => return false,
            };

        crate::loaders::common::loaderMsgBox = Some(msg_box);
        crate::loaders::common::loaderSysReq = Some(sys_req);

        songTmp = std::mem::zeroed();
        instrTmp = [std::ptr::null_mut(); 257];
        patternTmp = [std::ptr::null_mut(); MAX_PATTERNS];
        patternNumRowsTmp = [64; MAX_PATTERNS];
        tmpLinearPeriodsFlag = true;

        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0) as u32;
        let cpath = CString::new(path.to_str().unwrap()).unwrap();
        let f = fopen(cpath.as_ptr(), c"rb".as_ptr());
        if f.is_null() {
            return false;
        }
        let ok = loader(f, size);
        fclose(f);
        if !ok {
            return false;
        }

        // (setupLoadedModule)
        for i in 0..MAX_PATTERNS {
            pattern[i] = patternTmp[i];
            patternNumRows[i] = patternNumRowsTmp[i];
        }
        song = songTmp;
        for i in 1..=MAX_INST {
            instr[i] = instrTmp[i];
            if !instr[i].is_null() {
                sanitizeInstrument(instr[i]);
                for s in (*instr[i]).smp.iter_mut() {
                    sanitizeSample(s);
                }
            }
        }
        if song.numChannels & 1 != 0 {
            song.numChannels = (song.numChannels + 1).min(MAX_CHANNELS as i32);
        }
        song.numChannels = song.numChannels.clamp(2, MAX_CHANNELS as i32);
        song.songLength = song.songLength.clamp(1, MAX_ORDERS as u16);
        song.BPM = song.BPM.clamp(MIN_BPM as u16, MAX_BPM as u16);
        song.speed = song.speed.clamp(1, 31);
        song.initialSpeed = song.speed;
        if song.songLoopStart >= song.songLength {
            song.songLoopStart = 0;
        }
        song.globalVolume = 64;
        for i in 0..MAX_PATTERNS {
            if patternNumRows[i] <= 0 {
                patternNumRows[i] = 64;
            }
            if patternNumRows[i] as usize > MAX_PATT_LEN {
                patternNumRows[i] = MAX_PATT_LEN as i16;
            }
            if pattern[i].is_null() {
                continue;
            }
            for n in std::slice::from_raw_parts_mut(pattern[i], MAX_PATT_LEN * MAX_CHANNELS) {
                if n.note > 97 {
                    n.note = 0;
                }
                if n.instr > 128 {
                    n.instr = 0;
                }
                if n.efx > 35 {
                    n.efx = 0;
                    n.efxData = 0;
                }
            }
        }
        true
    }

    #[test]
    fn real_modules_match_c() {
        let Ok(dir) = std::env::var("FT2_TEST_MODULE_DIR") else {
            println!("FT2_TEST_MODULE_DIR not set, skipping");
            return;
        };
        let _g = crate::test_support::lock_globals();

        let mut files: Vec<std::path::PathBuf> = Vec::new();
        let mut dirs = vec![std::path::PathBuf::from(dir)];
        while let Some(d) = dirs.pop() {
            let Ok(entries) = std::fs::read_dir(&d) else { continue }; // skip unreadable dirs
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    dirs.push(p);
                } else {
                    files.push(p);
                }
            }
        }
        files.sort();

        let mut played = 0;
        unsafe {
            calcMiscReplayerVars();
            ref_calcMiscReplayerVars();
            calcReplayerVars(FT2_REF_AUDIO_RATE, 48000);
            ref_calcReplayerVars(FT2_REF_AUDIO_RATE, 48000);

            // placeholder instrument 0 (as setupReplayer)
            let mut ins0: Box<Instr> = Box::new(std::mem::zeroed());
            for s in ins0.smp.iter_mut() {
                s.panning = 128;
                s.volume = 64;
            }
            ins0.smp[0].volume = 0;
            let mut ref_ins0 = Box::new(*ins0);

            for path in &files {
                instr = [std::ptr::null_mut(); 132];
                if !load(path) {
                    continue;
                }

                // C side: own copies of the instruments (sample data shared)
                let mut copies: Vec<Box<Instr>> = Vec::new();
                ref_instr = [std::ptr::null_mut(); 132];
                for i in 1..=MAX_INST {
                    if !instr[i].is_null() {
                        copies.push(Box::new(*instr[i]));
                        ref_instr[i] = &mut **copies.last_mut().unwrap();
                    }
                }
                instr[0] = &mut *ins0;
                ref_instr[0] = &mut *ref_ins0;
                ref_pattern = pattern;
                ref_patternNumRows = patternNumRows;

                let linear = tmpLinearPeriodsFlag;
                audio.linearPeriodsFlag = linear;
                note2PeriodLUT = if linear { linearPeriodLUT.as_ptr() } else { amigaPeriodLUT.as_ptr() };
                ref_note2PeriodLUT = note2PeriodLUT;

                // resetChannels() + setSongPos(0, 0, RESET_SONG_TICK)
                channel = std::mem::zeroed();
                for ch in (*addr_of_mut!(channel)).iter_mut() {
                    ch.instrPtr = instr[0];
                    ch.status = CS_UPDATE_VOL;
                    ch.oldPan = 128;
                    ch.outPan = 128;
                    ch.finalPan = 128;
                }
                ref_channel = channel;
                for ch in (*addr_of_mut!(ref_channel)).iter_mut() {
                    ch.instrPtr = ref_instr[0];
                }
                song.songPos = 0;
                song.pattNum = song.orders[0] as i16;
                song.currNumRows = patternNumRows[song.pattNum as usize];
                song.row = 0;
                song.tick = 1;
                ref_song = song;
                playMode = PLAYMODE_SONG;
                ref_playMode = PLAYMODE_SONG;
                songPlaying = true;
                ref_songPlaying = true;
                std::ptr::write_volatile(addr_of_mut!(editor.wavReachedEndFlag), false);

                let name = path.file_name().unwrap().to_string_lossy().to_string();
                let mut ticks = 0;
                // until the song ends/loops (or ~30 minutes of ticks)
                while ticks < 30 * 60 * 50 && !std::ptr::read_volatile(addr_of_mut!(editor.wavReachedEndFlag)) {
                    tickReplayer();
                    ref_tickReplayer();
                    ticks += 1;
                    compare(&format!("{name} tick {ticks}"));
                    if song.speed == 0 {
                        break;
                    }
                }
                println!("{name}: {ticks} ticks identical (linear={linear}, {} channels)", song.numChannels);
                played += 1;
            }

            instr = [std::ptr::null_mut(); 132];
            ref_instr = [std::ptr::null_mut(); 132];
            pattern = [std::ptr::null_mut(); MAX_PATTERNS];
            ref_pattern = [std::ptr::null_mut(); MAX_PATTERNS];
            channel = std::mem::zeroed();
            ref_channel = std::mem::zeroed();
            songPlaying = false;
            ref_songPlaying = false;
        }
        println!("{played} modules played");
    }
}
