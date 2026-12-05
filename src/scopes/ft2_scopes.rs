//! Channel scopes (port of `ft2_scopes.c`): per-channel scope state, the
//! 64 Hz scope update thread, triggering from the audio/video sync queue,
//! drawing, and mute/solo/multi-record toggling by clicking a scope.
//!
//! The scope array is shared by the scope thread (updates positions) and the
//! main thread (triggers and draws). Like the C, whole scope states are
//! copied in and out with volatile reads/writes rather than locked; the C
//! notes the rare chance of a trigger being lost to a racing update.

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::c_char;
use crate::ft2_config::config;
use std::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use std::sync::atomic::{AtomicBool, Ordering};

use super::ft2_scopedraw::draw_scope;
use crate::ft2_audio::{audio, lockAudio, unlockAudio, ChSyncData};
use crate::ft2_hpc::{hpc_ResetCounters, hpc_SetDurationInHz, hpc_Wait, Hpc};
use crate::ft2_replayer::{
    channel, get_loop_type, instr, period2ScopeDelta, period2ScopeDrawDelta, song, LastChInstr, Sample, CF_UPDATE_PERIOD,
    CS_TRIGGER_VOICE, CS_UPDATE_VOL, LOOP_DISABLED, LOOP_FORWARD, LOOP_PINGPONG, MAX_CHANNELS, SAMPLE_16BIT,
};
use crate::ft2_structs::{editor, ui};
use crate::ft2_tables::{scopeLenTab, scopeMuteBMP_Heights, scopeMuteBMP_Offs, scopeMuteBMP_Widths};
use crate::mixer::ft2_mix::MAX_LEFT_TAPS;

/// Scopes must be clocked slightly higher than the nominal vblank rate to
/// prevent update/draw racing issues. Setting it too high will cause more issues!
pub const SCOPE_HZ: i32 = 64;
pub const SCOPE_HEIGHT: u16 = 36;

pub const SCOPE_FRAC_BITS: u32 = 32;
pub const SCOPE_FRAC_SCALE: i64 = 1 << SCOPE_FRAC_BITS;
pub const SCOPE_FRAC_MASK: u64 = (SCOPE_FRAC_SCALE - 1) as u64;

/// `scope_t`
#[derive(Clone, Copy)]
pub struct Scope {
    pub active: bool,
    pub base8: *const i8,
    pub base16: *const i16,
    pub wasCleared: bool,
    pub sample16Bit: bool,
    pub samplingBackwards: bool,
    pub hasLooped: bool,
    pub loopType: u8,
    pub volume: i32,
    pub loopStart: i32,
    pub loopLength: i32,
    pub loopEnd: i32,
    pub sampleEnd: i32,
    pub position: i32,
    pub drawDelta: u64,
    pub delta: u64,
    pub positionFrac: u64,

    /// if (loopEnabled && hasLooped && samplingPos <= loopStart+MAX_LEFT_TAPS) read taps from here
    pub leftEdgeTaps8: *const i8,
    pub leftEdgeTaps16: *const i16,
}

const SCOPE_ZERO: Scope = Scope {
    active: false,
    base8: std::ptr::null(),
    base16: std::ptr::null(),
    wasCleared: false,
    sample16Bit: false,
    samplingBackwards: false,
    hasLooped: false,
    loopType: 0,
    volume: 0,
    loopStart: 0,
    loopLength: 0,
    loopEnd: 0,
    sampleEnd: 0,
    position: 0,
    drawDelta: 0,
    delta: 0,
    positionFrac: 0,
    leftEdgeTaps8: std::ptr::null(),
    leftEdgeTaps16: std::ptr::null(),
};

static SCOPES_UPDATING: AtomicBool = AtomicBool::new(false);
static SCOPES_DISPLAYING: AtomicBool = AtomicBool::new(false);
/* volatile */
static mut scope: [Scope; MAX_CHANNELS] = [SCOPE_ZERO; MAX_CHANNELS];

#[no_mangle]
pub static mut lastChInstr: [LastChInstr; MAX_CHANNELS] = [LastChInstr { smpNum: 0, instrNum: 0 }; MAX_CHANNELS];

use crate::ft2_mouse::mouse;
use crate::ft2_video::video;
use crate::widgets::sysreqs::showErrorMsg;

extern "C" {
    // GUI
    fn charOut(xPos: u16, yPos: u16, paletteIndex: u8, chr: c_char);
    fn charOutOutlined(x: u16, y: u16, paletteIndex: u8, chr: c_char);
    fn drawFramework(x: u16, y: u16, w: u16, h: u16, type_: u8);
    fn blit(xPos: u16, yPos: u16, srcPtr: *const u8, w: u16, h: u16);
    fn blitFastClipX(xPos: u16, yPos: u16, srcPtr: *const u8, w: u16, h: u16, clipX: u16);
    fn clearRect(xPos: u16, yPos: u16, w: u16, h: u16);
    fn hLine(x: u16, y: u16, width: u16, paletteIndex: u8);

    fn SDL_SetThreadPriority(priority: i32) -> i32;
}

const SDL_THREAD_PRIORITY_HIGH: i32 = 2;

#[inline]
unsafe fn load(ch: usize) -> Scope {
    read_volatile(addr_of!(scope[ch]))
}

#[inline]
unsafe fn store(ch: usize, s: Scope) {
    write_volatile(addr_of_mut!(scope[ch]), s);
}

#[inline]
unsafe fn num_channels() -> usize {
    song.numChannels.clamp(0, MAX_CHANNELS as i32) as usize
}

#[no_mangle]
pub unsafe extern "C" fn getSamplePositionFromScopes(ch: u8) -> i32 {
    if ch as i32 >= song.numChannels {
        return -1;
    }

    let sc = load(ch as usize); // cache it

    if !sc.active || sc.sampleEnd == 0 {
        return -1;
    }

    if sc.position >= 0 && sc.position < sc.sampleEnd {
        if sc.samplingBackwards {
            // get actual pos when in backwards mode (pingpong loop)
            return (sc.sampleEnd - 1) - (sc.position - sc.loopStart);
        }
        return sc.position;
    }

    -1 // not active or overflown
}

#[no_mangle]
pub unsafe extern "C" fn stopAllScopes() {
    // wait for scopes to finish updating
    while SCOPES_UPDATING.load(Ordering::Acquire) {
        std::hint::spin_loop();
    }

    for i in 0..MAX_CHANNELS {
        write_volatile(addr_of_mut!(scope[i].active), false);
    }

    // wait for scope displaying to be done (safety)
    while SCOPES_DISPLAYING.load(Ordering::Acquire) {
        std::hint::spin_loop();
    }
}

/// Toggle mute.
unsafe fn set_channel_mute(ch_nr: usize, off: bool) {
    let ch = addr_of_mut!(channel[ch_nr]);

    if !read_volatile(addr_of!(audio.locked)) {
        lockAudio();
    }

    (*ch).channelOff = off;
    if off {
        (*ch).efx = 0;
        (*ch).efxData = 0;
        (*ch).realVol = 0;
        (*ch).outVol = 0;
        (*ch).oldVol = 0;
        (*ch).fFinalVol = 0.0;
        (*ch).outPan = 128;
        (*ch).oldPan = 128;
        (*ch).finalPan = 128;
        write_volatile(addr_of_mut!((*ch).status), CS_UPDATE_VOL);

        (*ch).keyOff = true; // non-FT2 bug fix for stuck piano keys
    }

    // (sic: unlocks even if the audio was locked before we got here)
    if read_volatile(addr_of!(audio.locked)) {
        unlockAudio();
    }

    write_volatile(addr_of_mut!(scope[ch_nr].wasCleared), false);
}

unsafe fn draw_scope_number(x: u16, y: u16, ch_nr: u8, outline: bool) {
    let (x, y, n) = (x + 1, y + 1, ch_nr as u16 + 1);
    let put = |x: u16, c: u16| {
        let chr = (b'0' as u16 + c) as u8 as c_char;
        if outline {
            charOutOutlined(x, y, crate::ft2_palette::PAL_MOUSEPT, chr);
        } else {
            charOut(x, y, crate::ft2_palette::PAL_MOUSEPT, chr);
        }
    };

    if n < 10 {
        // one digit?
        put(x, n);
    } else {
        put(x, n / 10);
        put(x + 7, n % 10);
    }
}

unsafe fn redraw_scope(ch: usize) {
    let chans_per_row = (song.numChannels as u32 >> 1) as i32;
    let chan_lookup = (chans_per_row - 1) as usize;
    let scope_lens = &scopeLenTab[chan_lookup];

    // get x,y,len for scope according to channel (we must do it this way since 'len' can differ!)

    let (mut x, mut y): (u16, u16) = (2, 94);

    let mut scope_len: u16 = 0;
    let mut i = 0usize;
    while (i as i32) < song.numChannels {
        scope_len = scope_lens[i];

        if i as i32 == chans_per_row {
            // reached end of row: go one row down
            x = 2;
            y += 39;
        }

        if i == ch {
            break;
        }

        // adjust position to next channel
        x = x.wrapping_add(scope_len + 3);
        i += 1;
    }

    drawFramework(x, y, scope_len + 2, 38, crate::widgets::gui::FRAMEWORK_TYPE2);

    // draw mute graphics if channel is muted
    if editor.channelMuted[i.min(MAX_CHANNELS - 1)] {
        let mute_gfx_len = scopeMuteBMP_Widths[chan_lookup] as u16;
        let mute_gfx_x = x.wrapping_add(scope_len.wrapping_sub(mute_gfx_len) >> 1);

        blitFastClipX(
            mute_gfx_x,
            y + 6,
            crate::ft2_bmp::bmp.scopeMute.add(scopeMuteBMP_Offs[chan_lookup] as usize),
            162,
            scopeMuteBMP_Heights[chan_lookup] as u16,
            mute_gfx_len,
        );

        if config.ptnChnNumbers != 0 {
            draw_scope_number(x + 1, y + 1, i as u8, true);
        }
    }

    write_volatile(addr_of_mut!(scope[ch].wasCleared), false);
}

#[no_mangle]
pub unsafe extern "C" fn refreshScopes() {
    for i in 0..MAX_CHANNELS {
        write_volatile(addr_of_mut!(scope[i].wasCleared), false);
    }
}

/// Left click: mute toggle; right click: multi-record toggle;
/// left+right: solo/unsolo.
unsafe fn channel_mode(chn: usize) {
    let n = num_channels();
    let left = mouse.leftButtonPressed;
    let right = mouse.rightButtonPressed;
    let both = left && right;

    if both {
        let others_muted = (0..n).any(|i| i != chn && editor.channelMuted[i]);
        for i in 0..n {
            editor.channelMuted[i] = if others_muted { false } else { i != chn };
        }
    } else if left {
        editor.channelMuted[chn] ^= true;
    } else if !editor.channelMuted[chn] {
        config.multiRecChn[(chn as i32) as usize] = config.multiRecChn[(chn as i32) as usize] ^ 1;
    } else {
        config.multiRecChn[(chn as i32) as usize] = 1;
        editor.channelMuted[chn] = false;
    }

    for i in 0..n {
        set_channel_mute(i, editor.channelMuted[i]);
    }

    if both {
        for i in 0..n {
            redraw_scope(i);
        }
    } else {
        redraw_scope(chn);
    }
}

#[no_mangle]
pub unsafe extern "C" fn testScopesMouseDown() -> bool {
    if !ui.scopesShown {
        return false;
    }

    let (mx, my) = (mouse.x, mouse.y);
    if !((95..=169).contains(&my) && (3..=288).contains(&mx)) {
        return false;
    }

    if my > 130 && my < 134 {
        return true;
    }

    let chans_per_row = (song.numChannels as u32 >> 1) as usize;
    let scope_lens = &scopeLenTab[chans_per_row - 1];

    // find out if we clicked inside a scope
    let mut x: u16 = 3;
    let mut i = 0usize;
    while i < chans_per_row {
        if mx >= x as i32 && mx < (x + scope_lens[i]) as i32 {
            break;
        }
        x += scope_lens[i] + 3;
        i += 1;
    }

    if i == chans_per_row {
        return true; // scope framework was clicked instead
    }

    let mut chan_to_toggle = i;
    if my >= 134 {
        chan_to_toggle += chans_per_row; // second row of scopes
    }

    channel_mode(chan_to_toggle);
    true
}

unsafe fn scope_trigger(ch: usize, s: *const Sample, play_offset: i32) {
    let s = &*s;

    let length = s.length;
    let loop_start = s.loopStart;
    let loop_length = s.loopLength;
    let loop_end = s.loopStart.wrapping_add(s.loopLength);
    let mut loop_type = get_loop_type(s.flags);
    let sample_16bit = s.flags & SAMPLE_16BIT != 0;

    if s.dataPtr.is_null() || length < 1 {
        write_volatile(addr_of_mut!(scope[ch].active), false); // shut down scope (illegal parameters)
        return;
    }

    let mut t = load(ch); // get copy of current scope state

    if loop_length < 1 {
        loop_type = 0; // disable loop if loopLength is below 1
    }

    if sample_16bit {
        t.base16 = s.dataPtr as *const i16;
        t.leftEdgeTaps16 = s.leftEdgeTapSamples16.as_ptr().wrapping_add(MAX_LEFT_TAPS);
    } else {
        t.base8 = s.dataPtr;
        t.leftEdgeTaps8 = s.leftEdgeTapSamples8.as_ptr().wrapping_add(MAX_LEFT_TAPS);
    }

    t.sample16Bit = sample_16bit;
    t.loopType = loop_type;
    t.hasLooped = false;
    t.samplingBackwards = false;
    t.sampleEnd = if loop_type == LOOP_DISABLED { length } else { loop_end };
    t.loopStart = loop_start;
    t.loopLength = loop_length;
    t.loopEnd = loop_end;
    t.position = play_offset;
    t.positionFrac = 0;

    // if position overflows (f.ex. through 9xx command), shut down scopes
    if t.position >= t.sampleEnd {
        write_volatile(addr_of_mut!(scope[ch].active), false);
        return;
    }

    t.active = true;

    // Update live scope now. In theory it -can- be written to in the middle of
    // a cached read, then the update thread writes its own non-updated cached
    // copy back and the trigger never happens. Very rare.
    store(ch, t);
}

/// Advance all scope positions by one scope tick (scope thread).
pub(crate) unsafe fn update_scopes() {
    SCOPES_UPDATING.store(true, Ordering::Release);

    for i in 0..num_channels() {
        let mut s = load(i);
        if !s.active {
            continue;
        }

        s.positionFrac = s.positionFrac.wrapping_add(s.delta);
        s.position = s.position.wrapping_add((s.positionFrac >> SCOPE_FRAC_BITS) as i32);
        s.positionFrac &= SCOPE_FRAC_MASK;

        if s.position >= s.sampleEnd {
            if s.loopType == LOOP_PINGPONG {
                if s.loopLength >= 2 {
                    // wrap as forward loop (position is inverted if sampling backwards, when needed)
                    let overflow = s.position.wrapping_sub(s.sampleEnd) as u32;
                    let cycles = overflow / s.loopLength as u32;
                    let phase = overflow % s.loopLength as u32;

                    s.position = s.loopStart.wrapping_add(phase as i32);
                    s.samplingBackwards ^= cycles & 1 == 0;
                } else {
                    s.position = s.loopStart;
                }
                s.hasLooped = true;
            } else if s.loopType == LOOP_FORWARD {
                s.position = if s.loopLength >= 2 {
                    s.loopStart.wrapping_add(s.position.wrapping_sub(s.sampleEnd) % s.loopLength)
                } else {
                    s.loopStart
                };
                s.hasLooped = true;
            } else {
                s.active = false; // no loop
            }
        }

        store(i, s);
    }

    SCOPES_UPDATING.store(false, Ordering::Release);
}

#[no_mangle]
pub unsafe extern "C" fn drawScopes() {
    SCOPES_DISPLAYING.store(true, Ordering::Release);

    let chans_per_row = (song.numChannels as u32 >> 1) as usize;
    let scope_lens = &scopeLenTab[chans_per_row.max(1) - 1];
    let (mut x, mut y): (u16, u16) = (3, 95);
    let mut line_y: u16 = 112;

    let fb = video.frameBuffer;
    let color = video.palette[crate::ft2_palette::PAL_PATTEXT as usize];
    let interpolation = config.interpolation;
    let lined = config.specialFlags & crate::ft2_config::LINED_SCOPES != 0;
    let chn_numbers = config.ptnChnNumbers != 0;

    for i in 0..num_channels() {
        // if we reached the last scope on the row, go to first scope on the next row
        if i == chans_per_row {
            x = 3;
            y = 134;
            line_y = 151;
        }

        let draw_len = scope_lens[i];
        if editor.channelMuted[i] {
            // scope muted (mute graphics blit()'ed elsewhere)
            x += draw_len + 3;
            continue;
        }

        let s = load(i); // cache scope to lower thread race condition issues
        if s.active && s.volume > 0 && !read_volatile(addr_of!(audio.locked)) {
            // scope is active
            write_volatile(addr_of_mut!(scope[i].wasCleared), false);

            clearRect(x, y, draw_len, SCOPE_HEIGHT);
            draw_scope(&s, fb, color, interpolation, lined, x as u32, line_y as u32, draw_len as u32);
        } else if !read_volatile(addr_of!(scope[i].wasCleared)) {
            // scope is inactive: clear it and draw an empty line once
            clearRect(x, y, draw_len, SCOPE_HEIGHT);
            hLine(x, line_y, draw_len, crate::ft2_palette::PAL_PATTEXT);
            write_volatile(addr_of_mut!(scope[i].wasCleared), true);
        }

        // draw channel numbering (if enabled)
        if chn_numbers {
            draw_scope_number(x, y, i as u8, false);
        }

        // draw rec. symbol (if enabled)
        if config.multiRecChn[(i as i32) as usize] != 0 {
            blit(x + 1, y + 31, crate::ft2_bmp::bmp.scopeRec, 13, 4);
        }

        x += draw_len + 3; // align x to next scope
    }

    SCOPES_DISPLAYING.store(false, Ordering::Release);
}

#[no_mangle]
pub unsafe extern "C" fn drawScopeFramework() {
    drawFramework(0, 92, 291, 81, crate::ft2_draw::FRAMEWORK_TYPE1);
    for i in 0..num_channels() {
        redraw_scope(i);
    }
}

/// Main thread: apply the channel changes from the audio/video sync queue.
#[no_mangle]
pub unsafe extern "C" fn handleScopesFromChQueue(chSyncData: *mut ChSyncData, scopeUpdateStatus: *mut u8) {
    for i in 0..num_channels() {
        let ch = std::ptr::read_unaligned(addr_of!((*chSyncData).channels[i]));
        let status = *scopeUpdateStatus.add(i);
        let sc = addr_of_mut!(scope[i]);

        if status & CS_UPDATE_VOL != 0 {
            write_volatile(addr_of_mut!((*sc).volume), ch.scopeVolume as i32);
        }

        if status & CF_UPDATE_PERIOD != 0 {
            write_volatile(addr_of_mut!((*sc).delta), period2ScopeDelta(ch.period as u32) as u64);
            write_volatile(addr_of_mut!((*sc).drawDelta), period2ScopeDrawDelta(ch.period as u32) as u64);
        }

        if status & CS_TRIGGER_VOICE != 0 {
            let ins = instr[ch.instrNum as usize];
            if !ins.is_null() {
                scope_trigger(i, addr_of!((*ins).smp[(ch.smpNum & 15) as usize]), ch.smpStartPos);

                // set some stuff used by Smp. Ed. for sampling position line
                if ch.instrNum == 130 || (ch.instrNum == editor.curInstr && ch.smpNum == editor.curSmp) {
                    editor.curSmpChannel = i as u8;
                }

                lastChInstr[i].instrNum = ch.instrNum;
                lastChInstr[i].smpNum = ch.smpNum;
            } else {
                // empty instrument, shut down scope
                write_volatile(addr_of_mut!((*sc).active), false);
                lastChInstr[i].instrNum = 255;
                lastChInstr[i].smpNum = 255;
            }
        }
    }
}

fn scope_thread() {
    // this is confirmed to be needed for scope stability
    unsafe { SDL_SetThreadPriority(SDL_THREAD_PRIORITY_HIGH) };

    let mut hpc = Hpc::default();
    unsafe {
        hpc_SetDurationInHz(&mut hpc, SCOPE_HZ as f64);
        hpc_ResetCounters(&mut hpc);

        while read_volatile(addr_of!(editor.programRunning)) {
            write_volatile(addr_of_mut!(editor.scopeThreadBusy), true);
            update_scopes();
            write_volatile(addr_of_mut!(editor.scopeThreadBusy), false);

            hpc_Wait(&mut hpc);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn initScopes() -> bool {
    // (detached: runs until editor.programRunning goes false)
    match std::thread::Builder::new().name("scope thread".into()).spawn(scope_thread) {
        Ok(_) => true,
        Err(_) => {
            showErrorMsg(c"Couldn't create channel scope thread!");
            false
        }
    }
}

/// Test access to the scope states.
#[cfg(all(test, ft2_ref_scopes))]
pub(crate) unsafe fn scope_states() -> [Scope; MAX_CHANNELS] {
    std::array::from_fn(|i| load(i))
}

#[cfg(all(test, ft2_ref_scopes))]
pub(crate) unsafe fn set_scope_states(s: &[Scope; MAX_CHANNELS]) {
    for (i, v) in s.iter().enumerate() {
        store(i, *v);
    }
}

/// Tests: the scopes' state as bytes (drawing them changes it), and back.
#[cfg(test)]
pub(crate) unsafe fn test_scope_state() -> Vec<u8> {
    std::slice::from_raw_parts(addr_of!(scope) as *const u8, std::mem::size_of_val(&*addr_of!(scope))).to_vec()
}

#[cfg(test)]
pub(crate) unsafe fn test_set_scope_state(b: &[u8]) {
    std::ptr::copy_nonoverlapping(b.as_ptr(), addr_of_mut!(scope) as *mut u8, b.len());
}
