//! The WAV renderer (port of `ft2_wav_renderer.c`): the "WAV exporting"
//! screen and rendering the song (or each channel separately) to WAV files
//! on a thread, through the replayer and mixer.

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};

use crate::ft2_pattern_ed::{drawPlaybackTime, exitPatternEditorExtended, resetPlaybackTime};
use crate::ft2_audio::{
    audio, mixReplayerTickToBuffer, pauseAudio, resetRampVolumes, resumeAudio, setAudioAmp, setBackOldAudioFreq, setMixerBPM,
    setNewAudioFreq, updateVoices, BPM_FRAC_MASK, BPM_FRAC_SCALE,
};
use crate::ft2_config::{config, BITDEPTH_32};
use crate::ft2_diskop::{createFileOverwriteText, diskOpChangeFilenameExt, fileExistsAnsi, getDiskOpFilename};
use crate::ft2_draw::{charOut, drawFramework, fillRect, hexOut, textOut, textOutFixed, textOutShadow, FRAMEWORK_TYPE1, PAL_DESKTOP, PAL_DSKTOP2, PAL_FORGRND};
use crate::ft2_mouse::{mouseAnimOn, setMouseBusy};
use crate::ft2_replayer::{
    channel, musicPaused, playMode, replayerBusy, resetChannels, setSongPos, song, songPlaying, stopPlaying, stopVoices, tickReplayer,
    MIN_BPM, PLAYMODE_SONG, RESET_SONG_TICK,
};
use crate::ft2_structs::{editor, ui, Unichar};
use crate::savers::common::{fclose, fseek, ftell, fwrite, fputc, ufopen, File};
use crate::scopes::ft2_scopes::drawScopeFramework;
use crate::widgets::checkboxes::{hideCheckBox, showCheckBox};
use crate::widgets::gui::{hideTopScreen, showTopScreen, DONT_RESTORE_SCREENS};
use crate::widgets::pushbuttons::{hidePushButton, showPushButton};
use crate::widgets::radiobuttons::{checkRadioButton, hideRadioButtonGroup, radioButtons, showRadioButtonGroup, RADIOBUTTON_CHECKED, RADIOBUTTON_UNCHECKED};
use crate::widgets::sysreqs::{okBox, okBoxThreadSafe};

pub const MIN_WAV_RENDER_FREQ: u32 = 8000;
pub const MAX_WAV_RENDER_FREQ: u32 = 384000;

const UPDATE_VISUALS_AT_TICK: u8 = 4;
const TICKS_PER_RENDER_CHUNK: u32 = 64;

const WAV_FORMAT_PCM: u16 = 0x0001;
const WAV_FORMAT_IEEE_FLOAT: u16 = 0x0003;
const WAV_HEADER_SIZE: usize = 44; // wavHeader_t

/// Widget IDs (ft2_pushbuttons.h, ft2_radiobuttons.h, ft2_checkboxes.h)
pub mod ids {
    pub const CB_WAV_RENDER_INDIVIDUAL_TRACKS: u16 = 69;
    pub const PB_WAV_RENDER: u16 = 273 + crate::widgets::pushbuttons::PB_DRIVE_SHIFT;
    pub const PB_WAV_EXIT: u16 = 274 + crate::widgets::pushbuttons::PB_DRIVE_SHIFT;
    pub const PB_WAV_FREQ_UP: u16 = 275 + crate::widgets::pushbuttons::PB_DRIVE_SHIFT;
    pub const PB_WAV_FREQ_DOWN: u16 = 276 + crate::widgets::pushbuttons::PB_DRIVE_SHIFT;
    pub const PB_WAV_AMP_UP: u16 = 277 + crate::widgets::pushbuttons::PB_DRIVE_SHIFT;
    pub const PB_WAV_AMP_DOWN: u16 = 278 + crate::widgets::pushbuttons::PB_DRIVE_SHIFT;
    pub const PB_WAV_START_UP: u16 = 279 + crate::widgets::pushbuttons::PB_DRIVE_SHIFT;
    pub const PB_WAV_START_DOWN: u16 = 280 + crate::widgets::pushbuttons::PB_DRIVE_SHIFT;
    pub const PB_WAV_END_UP: u16 = 281 + crate::widgets::pushbuttons::PB_DRIVE_SHIFT;
    pub const PB_WAV_END_DOWN: u16 = 282 + crate::widgets::pushbuttons::PB_DRIVE_SHIFT;
    pub const RB_WAV_RENDER_BITDEPTH16: u16 = 99;
    pub const RB_WAV_RENDER_BITDEPTH32: u16 = 100;
    pub const RB_GROUP_WAV_RENDER_BITDEPTH: u16 = 130;
}
use ids::*;

const PUSHBUTTONS: [u16; 10] = [
    PB_WAV_RENDER,
    PB_WAV_EXIT,
    PB_WAV_FREQ_UP,
    PB_WAV_FREQ_DOWN,
    PB_WAV_AMP_UP,
    PB_WAV_AMP_DOWN,
    PB_WAV_START_UP,
    PB_WAV_START_DOWN,
    PB_WAV_END_UP,
    PB_WAV_END_DOWN,
];

extern "C" {
    fn rewind(f: *mut File);
}

#[cfg(not(windows))]
unsafe fn cp850ToUnichar(src: *const c_char) -> *mut Unichar {
    crate::ft2_unicode::cp850ToUtf8(src)
}
#[cfg(windows)]
extern "C" {
    fn cp850ToUnichar(src: *const c_char) -> *mut Unichar;
}
extern "C" {
    fn free(p: *mut c_void);
}

/* ----------------------------------------------------------------------- */

static mut renderIndividualTracks: bool = false;
static mut oldMutes: [bool; crate::ft2_replayer::MAX_CHANNELS] = [false; crate::ft2_replayer::MAX_CHANNELS];
static mut WDBitDepth: u8 = 16;
static mut WDStartPos: u8 = 0;
static mut WDStopPos: u8 = 0;
static mut WDAmp: i16 = 0;
static mut WDFrequency: u32 = 44100;
/// The file name (CP850) for "render individual tracks" (taken when it starts).
static mut tmpFilename: Vec<u8> = Vec::new();

#[no_mangle]
pub unsafe extern "C" fn cbToggleWavRenderIndividualTracks() {
    renderIndividualTracks ^= true;
}

unsafe fn updateWavRenderer() {
    let s = |t: String| CString::new(t).unwrap();

    fillRect(194, 116, 56, 8, PAL_DESKTOP);
    textOut(236, 116, PAL_FORGRND, c"Hz".as_ptr());
    textOutFixed(194, 116, PAL_FORGRND, PAL_DESKTOP, s(format!("{:6}", WDFrequency)).as_ptr());

    fillRect(229, 130, 21, 8, PAL_DESKTOP);
    charOut(243, 130, PAL_FORGRND, b'x' as c_char);
    textOut(229, 130, PAL_FORGRND, s(format!("{:02}", WDAmp)).as_ptr());

    fillRect(122, 144, 13, 8, PAL_DESKTOP);
    hexOut(122, 144, PAL_FORGRND, WDStartPos as u32, 2);

    fillRect(237, 144, 13, 8, PAL_DESKTOP);
    hexOut(237, 144, PAL_FORGRND, WDStopPos as u32, 2);
}

#[no_mangle]
pub unsafe extern "C" fn setWavRenderFrequency(freq: i32) {
    WDFrequency = freq.clamp(MIN_WAV_RENDER_FREQ as i32, MAX_WAV_RENDER_FREQ as i32) as u32;
    if ui.wavRendererShown {
        updateWavRenderer();
    }
}

#[no_mangle]
pub unsafe extern "C" fn setWavRenderBitDepth(bitDepth: u8) {
    if bitDepth == 16 || bitDepth == 32 {
        WDBitDepth = bitDepth;
    }

    if ui.wavRendererShown {
        updateWavRenderer();
    }
}

/// Called when changing config.boostLevel.
#[no_mangle]
pub unsafe extern "C" fn updateWavRendererSettings() {
    WDAmp = config.boostLevel as i16;
}

#[no_mangle]
pub unsafe extern "C" fn drawWavRenderer() {
    drawFramework(0, 92, 291, 17, FRAMEWORK_TYPE1);
    drawFramework(0, 109, 59, 64, FRAMEWORK_TYPE1);
    drawFramework(59, 109, 232, 64, FRAMEWORK_TYPE1);

    let shadow = |x: u16, y: u16, t: &CStr| textOutShadow(x, y, PAL_FORGRND, PAL_DSKTOP2, t.as_ptr());
    shadow(4, 96, c"WAV exporting:");
    shadow(146, 96, c"16-bit");
    shadow(211, 96, c"32-bit (float)");

    shadow(63, 116, c"Audio output rate");
    shadow(63, 130, c"Amplification");
    shadow(63, 144, c"Start pos");
    shadow(181, 144, c"Stop pos");
    shadow(79, 159, c"Render individual tracks");

    for pb in PUSHBUTTONS {
        showPushButton(pb);
    }
    showCheckBox(CB_WAV_RENDER_INDIVIDUAL_TRACKS);

    // bitdepth radiobuttons
    radioButtons[RB_WAV_RENDER_BITDEPTH16 as usize].state = RADIOBUTTON_UNCHECKED;
    radioButtons[RB_WAV_RENDER_BITDEPTH32 as usize].state = RADIOBUTTON_UNCHECKED;

    if WDBitDepth == 16 {
        radioButtons[RB_WAV_RENDER_BITDEPTH16 as usize].state = RADIOBUTTON_CHECKED;
    } else {
        radioButtons[RB_WAV_RENDER_BITDEPTH32 as usize].state = RADIOBUTTON_CHECKED;
    }

    showRadioButtonGroup(RB_GROUP_WAV_RENDER_BITDEPTH);

    updateWavRenderer();
}

#[no_mangle]
pub unsafe extern "C" fn resetWavRenderer() {
    WDStartPos = 0;
    WDStopPos = (song.songLength as u8).wrapping_sub(1);

    if ui.wavRendererShown {
        updateWavRenderer();
    }
}

#[no_mangle]
pub unsafe extern "C" fn showWavRenderer() {
    if ui.extendedPatternEditor {
        exitPatternEditorExtended();
    }

    hideTopScreen();
    showTopScreen(DONT_RESTORE_SCREENS);

    ui.wavRendererShown = true;
    ui.scopesShown = false;

    WDStartPos = 0;
    WDStopPos = (song.songLength as u8).wrapping_sub(1);

    drawWavRenderer();
}

#[no_mangle]
pub unsafe extern "C" fn hideWavRenderer() {
    ui.wavRendererShown = false;

    for pb in PUSHBUTTONS {
        hidePushButton(pb);
    }
    hideRadioButtonGroup(RB_GROUP_WAV_RENDER_BITDEPTH);
    hideCheckBox(CB_WAV_RENDER_INDIVIDUAL_TRACKS);

    ui.scopesShown = true;
    drawScopeFramework();
}

#[no_mangle]
pub unsafe extern "C" fn exitWavRenderer() {
    hideWavRenderer();
}

/* ----------------------------------------------------------------------- */
/*                                RENDERING                                */
/* ----------------------------------------------------------------------- */

/// The render buffer: TICKS_PER_RENDER_CHUNK ticks of stereo samples.
fn render_buffer() -> Vec<u8> {
    let bytesPerSample = unsafe { (WDBitDepth as usize / 8) * 2 }; // 2 channels
    let maxSamplesPerTick = (unsafe { WDFrequency } as f64 / (MIN_BPM as f64 / 2.5)).ceil() as usize + 2; // +2 needed
    vec![0u8; TICKS_PER_RENDER_CHUNK as usize * maxSamplesPerTick * bytesPerSample]
}

/// Waits for the audio callback to see the render flag.
unsafe fn start_rendering() {
    write_volatile(addr_of_mut!(editor.wavIsRendering), true);
    while read_volatile(addr_of!(audio.callbackOngoing)) {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Starts the song at `songPos` for rendering.
unsafe fn start_song(songPos: i16) {
    resetChannels();
    setSongPos(songPos, 0, RESET_SONG_TICK);
    playMode = PLAYMODE_SONG;
    songPlaying = true;
    stopVoices();
    song.globalVolume = 64;
    setMixerBPM(song.BPM as i32);
    resetPlaybackTime();
}

extern "C" {
}

unsafe fn dump_Init(frq: u32, amp: i16, songPos: i16) {
    // wait for main audio callback to catch WAV render flag
    start_rendering();

    setSongPos(songPos, 0, RESET_SONG_TICK);
    playMode = PLAYMODE_SONG;
    songPlaying = true;

    resetChannels();
    setNewAudioFreq(frq);
    setAudioAmp(amp, config.masterVol, WDBitDepth == 32);

    stopVoices();
    song.globalVolume = 64;
    setMixerBPM(song.BPM as i32);

    resetPlaybackTime();
}

/// Writes the pad byte and the header; closes the file.
unsafe fn write_header_and_close(f: *mut File, totalSamples: u32) {
    let totalBytes = if WDBitDepth == 16 { totalSamples.wrapping_mul(2) } else { totalSamples.wrapping_mul(4) };

    if totalBytes & 1 != 0 {
        fputc(0, f); // write pad byte
    }

    let tmpLen = (ftell(f) as u32).wrapping_sub(8);

    // go back and fill in WAV header
    rewind(f);

    let mut h = [0u8; WAV_HEADER_SIZE];
    let mut put32 = |o: usize, v: u32| h[o..o + 4].copy_from_slice(&v.to_le_bytes());
    put32(0, 0x46464952); // "RIFF"
    put32(4, tmpLen);
    put32(8, 0x45564157); // "WAVE"
    put32(12, 0x20746D66); // "fmt "
    put32(16, 16);
    put32(24, WDFrequency); // sampleRate
    put32(28, (WDFrequency.wrapping_mul(2).wrapping_mul(WDBitDepth as u32)) / 8); // byteRate
    put32(36, 0x61746164); // "data"
    put32(40, totalBytes);
    let audioFormat = if WDBitDepth == 16 { WAV_FORMAT_PCM } else { WAV_FORMAT_IEEE_FLOAT };
    h[20..22].copy_from_slice(&audioFormat.to_le_bytes());
    h[22..24].copy_from_slice(&2u16.to_le_bytes()); // numChannels
    h[32..34].copy_from_slice(&((2 * WDBitDepth as u16) / 8).to_le_bytes()); // blockAlign
    h[34..36].copy_from_slice(&(WDBitDepth as u16).to_le_bytes()); // bitsPerSample

    // write main header
    fwrite(h.as_ptr() as *const c_void, 1, WAV_HEADER_SIZE, f);
    fclose(f);
}

/// Restores playback and audio after rendering.
unsafe fn restore_audio() {
    setBackOldAudioFreq();
    setMixerBPM(song.BPM as i32);
    setAudioAmp(config.boostLevel as i16, config.masterVol, config.specialFlags & BITDEPTH_32 != 0);
    write_volatile(addr_of_mut!(editor.wavIsRendering), false);
}

unsafe fn dump_Close(f: *mut File, totalSamples: u32) {
    write_header_and_close(f, totalSamples);

    stopPlaying();

    // kludge: set speed to 6 if speed was set to 0
    if song.speed == 0 {
        song.speed = 6;
    }

    restore_audio();

    setMouseBusy(false);
}

unsafe fn dump_EndOfTune(endSongPos: i16) -> bool {
    let mut returnValue = (editor.wavReachedEndFlag && song.row == 0 && song.tick == 1) || song.speed == 0;

    // FT2 bugfix for EEx (pattern delay) on first row of a pattern
    if song.pattDelTime2 > 0 {
        returnValue = false;
    }

    if song.songPos == endSongPos && song.row == 0 && song.tick == 1 {
        editor.wavReachedEndFlag = true;
    }

    returnValue
}

#[no_mangle]
pub unsafe extern "C" fn dump_TickReplayer() {
    write_volatile(addr_of_mut!(replayerBusy), true);
    if !musicPaused {
        if read_volatile(addr_of!(audio.volumeRampingFlag)) {
            resetRampVolumes();
        }

        tickReplayer();
        updateVoices();
    }
    write_volatile(addr_of_mut!(replayerBusy), false);
}

unsafe fn updateVisuals() {
    editor.editPattern = song.pattNum as u8 as u16;
    editor.row = song.row;
    editor.songPos = song.songPos;
    editor.BPM = song.BPM;
    editor.speed = song.speed;
    editor.globalVolume = song.globalVolume as i16;

    ui.drawPosEdFlag = true;
    ui.drawPattNumLenFlag = true;
    ui.drawReplayerPianoFlag = true;
    ui.drawBPMFlag = true;
    ui.drawSpeedFlag = true;
    ui.drawGlobVolFlag = true;
    ui.updatePatternEditor = true;
}

/// Renders the song from its current position until the end (or a stop)
/// into `f`. Returns (stereo samples written, file would exceed 2GB).
unsafe fn render_song(f: *mut File, buf: &mut [u8], stopResetsFlag: bool) -> (u32, bool) {
    let mut sampleCounter: u32 = 0;
    let mut overflow = false;
    let mut renderDone = false;
    let mut tickCounter = UPDATE_VISUALS_AT_TICK;
    let mut tickSamplesFrac: u64 = 0;
    let mut bytesInFile = WAV_HEADER_SIZE as u64;
    let sampleSize: u64 = if WDBitDepth == 16 { 2 } else { 4 };

    editor.wavReachedEndFlag = false;
    while !renderDone {
        let mut samplesInChunk: u32 = 0;

        // render several ticks at once to prevent frequent disk I/O (speeds up the process)
        let mut offset = 0usize;
        for _ in 0..TICKS_PER_RENDER_CHUNK {
            if read_volatile(addr_of!(editor.stopWavRender)) || !read_volatile(addr_of!(editor.wavIsRendering)) || dump_EndOfTune(WDStopPos as i16) {
                if stopResetsFlag {
                    write_volatile(addr_of_mut!(editor.stopWavRender), false);
                }
                renderDone = true;
                break;
            }

            dump_TickReplayer();
            let mut tickSamples = audio.samplesPerTickInt;

            tickSamplesFrac += audio.samplesPerTickFrac;
            if tickSamplesFrac >= BPM_FRAC_SCALE {
                tickSamplesFrac &= BPM_FRAC_MASK;
                tickSamples += 1;
            }

            mixReplayerTickToBuffer(tickSamples, buf.as_mut_ptr().add(offset) as *mut c_void, WDBitDepth);

            tickSamples *= 2; // stereo
            samplesInChunk += tickSamples;
            sampleCounter = sampleCounter.wrapping_add(tickSamples);

            // increase buffer pointer
            offset += (tickSamples as u64 * sampleSize) as usize;
            bytesInFile += tickSamples as u64 * sampleSize;

            if bytesInFile >= i32::MAX as u64 {
                renderDone = true;
                overflow = true;
                break;
            }

            tickCounter += 1;
            if tickCounter >= UPDATE_VISUALS_AT_TICK {
                tickCounter = 0;
                updateVisuals();
            }
        }

        // write buffer to disk
        if samplesInChunk > 0 {
            fwrite(buf.as_ptr() as *const c_void, sampleSize as usize, samplesInChunk as usize, f);
        }
    }

    (sampleCounter, overflow)
}

unsafe fn renderWavThread(f: *mut File) {
    fseek(f, WAV_HEADER_SIZE as _, 0);

    pauseAudio();

    let mut buf = render_buffer();
    dump_Init(WDFrequency, WDAmp, WDStartPos as i16);

    let (sampleCounter, overflow) = render_song(f, &mut buf, true);

    updateVisuals();
    drawPlaybackTime(); // this is needed after the song stopped

    dump_Close(f, sampleCounter);
    resumeAudio();

    if overflow {
        okBoxThreadSafe(0, c"System message".as_ptr(), c"Rendering stopped, file exceeded 2GB!".as_ptr(), None);
    }

    editor.diskOpReadOnOpen = true;
}

/// Opens a file named by CP850 bytes for writing.
unsafe fn open_cp850(name: &[u8]) -> *mut File {
    let c = CString::new(name.to_vec()).unwrap_or_default();
    let u = cp850ToUnichar(c.as_ptr());
    if u.is_null() {
        return std::ptr::null_mut();
    }
    let f = ufopen(u, "wb");
    free(u as *mut c_void);
    f
}

unsafe fn finish_individual_tracks() {
    editor.stopWavRender = false;
    for i in 0..song.numChannels as usize {
        channel[i].channelOff = oldMutes[i];
        channel[i].dontRenderThisChannel = false;
    }

    restore_audio();
    setMouseBusy(false);
    updateVisuals();
    drawPlaybackTime(); // this is needed after the song stopped
    resumeAudio();

    diskOpChangeFilenameExt(c".wav".as_ptr() as *mut c_char);
    editor.diskOpReadOnOpen = true;
}

unsafe fn renderWavIndividualTracksThread() {
    let mut buf = render_buffer();
    let mut overflow = false;

    // unmute all channels
    for i in 0..song.numChannels as usize {
        oldMutes[i] = channel[i].channelOff;
        channel[i].channelOff = false;
    }

    pauseAudio();

    // wait for main audio callback to catch WAV render flag
    start_rendering();

    setNewAudioFreq(WDFrequency);
    setAudioAmp(WDAmp, config.masterVol, WDBitDepth == 32);

    for j in 0..song.numChannels {
        if editor.stopWavRender || overflow {
            editor.stopWavRender = false;
            break;
        }

        let mut newFilename = tmpFilename.clone();
        newFilename.extend_from_slice(format!(" (ch {:02} of {:02}).wav", j + 1, song.numChannels).as_bytes());
        // (the C passed the CP850 name to fopen() as is)
        let f = open_cp850(&newFilename);
        if f.is_null() {
            finish_individual_tracks();
            okBoxThreadSafe(
                0,
                c"System message".as_ptr(),
                c"General I/O error while writing to WAV (is the file in use)?".as_ptr(),
                None,
            );
            return;
        }

        fseek(f, WAV_HEADER_SIZE as _, 0);

        start_song(WDStartPos as i16);

        for k in 0..song.numChannels {
            channel[k as usize].dontRenderThisChannel = j != k;
        }

        let (sampleCounter, o) = render_song(f, &mut buf, false);
        overflow = o;

        stopPlaying();

        // kludge: set speed to 6 if speed was set to 0
        if song.speed == 0 {
            song.speed = 6;
        }

        write_header_and_close(f, sampleCounter);
    }

    finish_individual_tracks();

    if overflow {
        okBoxThreadSafe(0, c"System message".as_ptr(), c"Rendering stopped, file exceeded 2GB!".as_ptr(), None);
    }
}

unsafe fn wavRender(checkOverwrite: bool) {
    WDStartPos = (WDStartPos as i32).min(song.songLength as i32 - 1).max(0) as u8;
    WDStopPos = (WDStartPos.max(WDStopPos) as i32).min(song.songLength as i32 - 1).max(0) as u8;

    updateWavRenderer();

    let individual = renderIndividualTracks;
    if !individual {
        diskOpChangeFilenameExt(c".wav".as_ptr() as *mut c_char);

        let filename = getDiskOpFilename();
        if checkOverwrite && fileExistsAnsi(filename) {
            let mut buf = [0 as c_char; 256];
            createFileOverwriteText(filename, buf.as_mut_ptr());
            if okBox(2, c"System request".as_ptr(), buf.as_ptr(), None) != 1 {
                return;
            }
        }

        // (the C passed the CP850 name to fopen() as is)
        let f = open_cp850(CStr::from_ptr(filename).to_bytes());
        editor.wavRendererFileHandle = f as *mut c_void;
        if f.is_null() {
            okBox(
                0,
                c"System message".as_ptr(),
                c"General I/O error while writing to WAV (is the file in use)?".as_ptr(),
                None,
            );
            return;
        }
    } else {
        diskOpChangeFilenameExt(c"".as_ptr() as *mut c_char);
        tmpFilename = CStr::from_ptr(getDiskOpFilename()).to_bytes().to_vec();
    }

    mouseAnimOn();
    let f = editor.wavRendererFileHandle as usize;
    let spawned = std::thread::Builder::new().name("WAV render thread".into()).spawn(move || unsafe {
        if individual {
            renderWavIndividualTracksThread();
        } else {
            renderWavThread(f as *mut File);
        }
    });
    if spawned.is_err() {
        if !individual {
            fclose(editor.wavRendererFileHandle as *mut File);
        }
        okBox(0, c"System message".as_ptr(), c"Couldn't create thread!".as_ptr(), None);
    }
}

#[no_mangle]
pub unsafe extern "C" fn pbWavRender() {
    wavRender(config.cfg_OverwriteWarning != 0);
}

#[no_mangle]
pub unsafe extern "C" fn pbWavExit() {
    exitWavRenderer();
}

const FREQS: [u32; 10] = [8000, 11025, 16000, 22050, 32000, 44100, 48000, 96000, 192000, 384000];

#[no_mangle]
pub unsafe extern "C" fn pbWavFreqUp() {
    if WDFrequency < MAX_WAV_RENDER_FREQ {
        if let Some(i) = FREQS.iter().position(|&f| f == WDFrequency) {
            WDFrequency = FREQS[i + 1];
        }
        updateWavRenderer();
    }
}

#[no_mangle]
pub unsafe extern "C" fn pbWavFreqDown() {
    if WDFrequency > MIN_WAV_RENDER_FREQ {
        if let Some(i) = FREQS.iter().position(|&f| f == WDFrequency) {
            WDFrequency = FREQS[i - 1];
        }
        updateWavRenderer();
    }
}

#[no_mangle]
pub unsafe extern "C" fn pbWavAmpUp() {
    if WDAmp >= 32 {
        return;
    }

    WDAmp += 1;
    updateWavRenderer();
}

#[no_mangle]
pub unsafe extern "C" fn pbWavAmpDown() {
    if WDAmp <= 1 {
        return;
    }

    WDAmp -= 1;
    updateWavRenderer();
}

/// `MIN(MAX(WDStartPos, WDStopPos), song.songLength - 1)` as uint8_t
unsafe fn clamp_stop() -> u8 {
    (WDStartPos.max(WDStopPos) as i32).min(song.songLength as i32 - 1) as u8
}

#[no_mangle]
pub unsafe extern "C" fn pbWavSongStartUp() {
    if WDStartPos as i32 >= song.songLength as i32 - 1 {
        return;
    }

    WDStartPos += 1;
    WDStopPos = clamp_stop();
    updateWavRenderer();
}

#[no_mangle]
pub unsafe extern "C" fn pbWavSongStartDown() {
    if WDStartPos == 0 {
        return;
    }

    WDStartPos -= 1;
    updateWavRenderer();
}

#[no_mangle]
pub unsafe extern "C" fn pbWavSongEndUp() {
    if WDStopPos >= 255 {
        return;
    }

    WDStopPos += 1;
    WDStopPos = clamp_stop();
    updateWavRenderer();
}

#[no_mangle]
pub unsafe extern "C" fn pbWavSongEndDown() {
    if WDStopPos == 0 {
        return;
    }

    WDStopPos -= 1;
    WDStopPos = clamp_stop();
    updateWavRenderer();
}

#[no_mangle]
pub unsafe extern "C" fn rbWavRenderBitDepth16() {
    checkRadioButton(RB_WAV_RENDER_BITDEPTH16);
    WDBitDepth = 16;
}

#[no_mangle]
pub unsafe extern "C" fn rbWavRenderBitDepth32() {
    checkRadioButton(RB_WAV_RENDER_BITDEPTH32);
    WDBitDepth = 32;
}

/// Tests: the module's statics as text (same format as the C reference's
/// `ref_wavRendererDump()` hook in build.rs).
#[cfg(all(test, ft2_ref_wavrender))]
pub(crate) unsafe fn test_dump() -> String {
    format!(
        "individual={} bits={} start={} stop={} amp={} freq={}",
        renderIndividualTracks as i32, WDBitDepth, WDStartPos, WDStopPos, WDAmp, WDFrequency
    )
}
