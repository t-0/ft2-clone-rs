//! Compressed audio decoding for the sample loaders (MP3, FLAC, Ogg Vorbis),
//! built on `symphonia`. Replaces the vendored minimp3/miniflac/minivorbis.
//!
//! Decoding returns interleaved `i32` PCM in the source's native bit depth
//! (16 for MP3/Vorbis; 8/16/24/… for FLAC). See `ft2_audio_decode.h`.

use std::ffi::c_void;
use std::io::Cursor;

use symphonia::core::audio::{AudioBufferRef, Signal};
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

pub const DECODE_OK: i32 = 0;
pub const DECODE_ERR_CORRUPT: i32 = 1;
pub const DECODE_ERR_MEMORY: i32 = 2;
pub const DECODE_ERR_UNSUPPORTED: i32 = 3;

const MAX_FRAMES: u64 = 0x3FFFFFFF; // MAX_SAMPLE_LEN

#[repr(C)]
pub struct Ft2rsPcm {
    /// Interleaved samples, `frames * channels` long. `malloc`'d; free with
    /// `ft2rs_pcm_free`.
    pub data: *mut i32,
    pub frames: u64,
    pub channels: u32,
    pub sample_rate: u32,
    pub bit_depth: u32,

    // Extra FLAC metadata from an "riff" APPLICATION block (FT2/FT2 clone
    // writes "xtra" and "smpl" chunks there). Flags say which are valid.
    pub has_panning: bool,
    pub panning: u8,
    pub has_volume: bool,
    pub volume: u8,
    pub has_loop: bool,
    pub loop_pingpong: bool,
    pub loop_start: u32,
    pub loop_length: u32,
}

extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(p: *mut c_void);
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Mp3,
    Flac,
    Ogg,
}

/// libvorbis/minimp3-style float -> 16-bit conversion (round to nearest, clamp).
#[inline]
fn f32_to_i16(x: f32) -> i32 {
    ((x * 32768.0).round() as i32).clamp(-32768, 32767)
}

fn decode(bytes: &[u8], kind: Kind) -> Result<(Vec<i32>, u32, u32, u32), i32> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes.to_vec())), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(match kind {
        Kind::Mp3 => "mp3",
        Kind::Flac => "flac",
        Kind::Ogg => "ogg",
    });

    let fmt_opts = FormatOptions { enable_gapless: true, ..Default::default() };
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &fmt_opts, &MetadataOptions::default())
        .map_err(|_| DECODE_ERR_CORRUPT)?;
    let mut format = probed.format;

    let track = format.default_track().ok_or(DECODE_ERR_CORRUPT)?;
    let track_id = track.id;
    let params = track.codec_params.clone();
    let mut decoder = symphonia::default::get_codecs()
        .make(&params, &DecoderOptions::default())
        .map_err(|_| DECODE_ERR_UNSUPPORTED)?;

    let mut channels = params.channels.map_or(0, |c| c.count() as u32);
    let mut sample_rate = params.sample_rate.unwrap_or(0);
    let bit_depth = match kind {
        Kind::Flac => params.bits_per_sample.unwrap_or(16),
        _ => 16,
    };

    let mut out: Vec<i32> = Vec::new();
    if let Some(n) = params.n_frames {
        if channels > 0 {
            let _ = out.try_reserve((n.min(MAX_FRAMES) * channels as u64) as usize);
        }
    }

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break, // EOF or unrecoverable: keep what we have
        };
        if packet.track_id() != track_id {
            continue;
        }
        let buf = match decoder.decode(&packet) {
            Ok(b) => b,
            Err(Error::DecodeError(_)) => continue, // skip corrupt frame
            Err(_) => break,
        };

        let spec = *buf.spec();
        let ch = spec.channels.count();
        if channels == 0 {
            channels = ch as u32;
        }
        if sample_rate == 0 {
            sample_rate = spec.rate;
        }
        if ch as u32 != channels {
            continue; // channel layout changed mid-stream; skip frame
        }

        let n = buf.frames();
        if out.try_reserve(n * ch).is_err() {
            return Err(DECODE_ERR_MEMORY);
        }

        macro_rules! push {
            ($b:expr, $conv:expr) => {{
                let b = $b;
                for i in 0..n {
                    for c in 0..ch {
                        out.push($conv(b.chan(c)[i]));
                    }
                }
            }};
        }

        match buf {
            AudioBufferRef::F32(b) => push!(b, f32_to_i16),
            AudioBufferRef::F64(b) => push!(b, |x: f64| f32_to_i16(x as f32)),
            AudioBufferRef::S32(b) => {
                // FLAC samples are normalized to the top of the 32-bit word.
                let shift = 32 - bit_depth.clamp(1, 32);
                push!(b, |x: i32| x >> shift)
            }
            AudioBufferRef::S16(b) => push!(b, |x: i16| {
                let v: i32 = x.into();
                v >> (16 - bit_depth.min(16))
            }),
            other => {
                // Uncommon formats: go via f32
                let mut tmp = other.make_equivalent::<f32>();
                other.convert(&mut tmp);
                push!(&tmp, |x: f32| f32_to_i16(x))
            }
        }

        if (out.len() / ch) as u64 >= MAX_FRAMES {
            out.truncate((MAX_FRAMES as usize) * ch);
            break;
        }
    }

    if channels == 0 || out.is_empty() {
        return Err(DECODE_ERR_CORRUPT);
    }
    Ok((out, channels, sample_rate, if kind == Kind::Flac { bit_depth } else { 16 }))
}

/// Walk FLAC metadata blocks and pick up FT2's "riff" APPLICATION block
/// ("xtra" = panning/volume, "smpl" = loop).
fn parse_flac_riff_meta(bytes: &[u8], pcm: &mut Ft2rsPcm) {
    let rd32 = |b: &[u8], o: usize| -> Option<u32> {
        b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    };
    let rd16 = |b: &[u8], o: usize| -> Option<u16> { b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]])) };

    if bytes.len() < 4 || &bytes[..4] != b"fLaC" {
        return;
    }
    let mut pos = 4usize;
    while pos + 4 <= bytes.len() {
        let hdr = bytes[pos];
        let last = hdr & 0x80 != 0;
        let typ = hdr & 0x7F;
        let len = ((bytes[pos + 1] as usize) << 16) | ((bytes[pos + 2] as usize) << 8) | bytes[pos + 3] as usize;
        pos += 4;
        let Some(block) = bytes.get(pos..pos + len) else { break };
        pos += len;

        if typ == 2 && block.len() >= 4 && &block[..4] == b"riff" {
            let d = &block[4..];
            let (Some(chunk_id), Some(chunk_len)) = (rd32(d, 0), rd32(d, 4)) else { continue };
            let d = &d[8..];

            if chunk_id == 0x61727478 && chunk_len >= 8 {
                // "xtra"
                if let (Some(flags), Some(pan), Some(vol)) = (rd32(d, 0), rd16(d, 4), rd16(d, 6)) {
                    if flags & 0x20 != 0 {
                        pcm.has_panning = true;
                        pcm.panning = pan.min(255) as u8;
                    }
                    pcm.has_volume = true;
                    pcm.volume = ((vol.min(256) + 2) / 4) as u8; // 0..256 -> 0..64 (rounded)
                }
            }

            if chunk_id == 0x6C706D73 && chunk_len > 52 {
                // "smpl"
                if rd32(d, 28) == Some(1) {
                    if let (Some(typ), Some(start), Some(end)) = (rd32(d, 40), rd32(d, 44), rd32(d, 48)) {
                        pcm.has_loop = true;
                        pcm.loop_pingpong = typ != 0;
                        pcm.loop_start = start;
                        pcm.loop_length = end.wrapping_add(1).wrapping_sub(start);
                    }
                }
            }
        }

        if last {
            break;
        }
    }
}

fn decode_into(buf: *const u8, len: usize, out: *mut Ft2rsPcm, kind: Kind) -> i32 {
    if buf.is_null() || out.is_null() {
        return DECODE_ERR_CORRUPT;
    }
    let bytes = unsafe { std::slice::from_raw_parts(buf, len) };
    let out = unsafe { &mut *out };
    *out = Ft2rsPcm {
        data: std::ptr::null_mut(),
        frames: 0,
        channels: 0,
        sample_rate: 0,
        bit_depth: 0,
        has_panning: false,
        panning: 128,
        has_volume: false,
        volume: 64,
        has_loop: false,
        loop_pingpong: false,
        loop_start: 0,
        loop_length: 0,
    };

    if kind == Kind::Flac {
        parse_flac_riff_meta(bytes, out);
    }

    let (samples, channels, rate, bits) =
        match std::panic::catch_unwind(|| decode(bytes, kind)).unwrap_or(Err(DECODE_ERR_CORRUPT)) {
            Ok(v) => v,
            Err(e) => return e,
        };

    let n = samples.len();
    let p = unsafe { malloc(n * std::mem::size_of::<i32>()) } as *mut i32;
    if p.is_null() {
        return DECODE_ERR_MEMORY;
    }
    unsafe { std::ptr::copy_nonoverlapping(samples.as_ptr(), p, n) };

    out.data = p;
    out.frames = (n / channels as usize) as u64;
    out.channels = channels;
    out.sample_rate = rate;
    out.bit_depth = bits;
    DECODE_OK
}

#[no_mangle]
pub extern "C" fn ft2rs_decode_mp3(buf: *const u8, len: usize, out: *mut Ft2rsPcm) -> i32 {
    decode_into(buf, len, out, Kind::Mp3)
}

#[no_mangle]
pub extern "C" fn ft2rs_decode_flac(buf: *const u8, len: usize, out: *mut Ft2rsPcm) -> i32 {
    decode_into(buf, len, out, Kind::Flac)
}

#[no_mangle]
pub extern "C" fn ft2rs_decode_ogg(buf: *const u8, len: usize, out: *mut Ft2rsPcm) -> i32 {
    decode_into(buf, len, out, Kind::Ogg)
}

#[no_mangle]
pub extern "C" fn ft2rs_pcm_free(pcm: *mut Ft2rsPcm) {
    if let Some(p) = unsafe { pcm.as_mut() } {
        if !p.data.is_null() {
            unsafe { free(p.data as *mut c_void) };
            p.data = std::ptr::null_mut();
        }
        p.frames = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decodes every .mp3/.flac/.ogg in $FT2_DECODE_TEST_DIR and compares it
    /// against a reference `<name>.s32` (raw interleaved little-endian i32 in
    /// the file's native bit depth, e.g. from ffmpeg). Run with
    /// `FT2_DECODE_TEST_DIR=... cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn decode_matches_reference() {
        let dir = std::env::var("FT2_DECODE_TEST_DIR").expect("FT2_DECODE_TEST_DIR");
        for e in std::fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            let kind = match p.extension().and_then(|x| x.to_str()) {
                Some("mp3") => Kind::Mp3,
                Some("flac") => Kind::Flac,
                Some("ogg") => Kind::Ogg,
                _ => continue,
            };
            let bytes = std::fs::read(&p).unwrap();
            let (pcm, ch, rate, bits) = decode(&bytes, kind).unwrap();
            let r = std::fs::read(p.with_extension("s32")).unwrap();
            let reference: Vec<i32> =
                r.chunks_exact(4).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            let n = pcm.len().min(reference.len());
            let max_diff = (0..n).map(|i| (pcm[i] - reference[i]).abs()).max().unwrap_or(0);
            println!(
                "{}: ch={ch} rate={rate} bits={bits} frames={} ref_frames={} max_diff={max_diff}",
                p.display(),
                pcm.len() / ch as usize,
                reference.len() / ch as usize
            );
            if kind == Kind::Flac {
                assert_eq!(pcm, reference, "lossless decode mismatch");
            }
        }
    }
}
