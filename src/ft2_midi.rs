//! MIDI input (port of `ft2_midi.c`): recording notes, modulation wheel
//! and pitch bend from a MIDI keyboard (through `ft2_midi_backend.rs`),
//! the device list on the config screen's MIDI page, and mididev.ini.

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, c_void, CStr};
use std::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::ft2_pattern_ed::{allocatePattern};
use crate::ft2_edit::recordNote;
use crate::ft2_config::{config, ids::*, CONFIG_SCREEN_MIDI_INPUT};
use crate::ft2_draw::{clearRect, fillRect, textOut, textOutClipX, PAL_FORGRND};
use crate::ft2_midi_backend::*;
use crate::ft2_mouse::mouse;
use crate::ft2_palette::PAL_BOXSLCT;
use crate::ft2_replayer::{channel, pattern, playMode, setSongModifiedFlag, song, Note, MAX_CHANNELS, PLAYMODE_RECPATT, PLAYMODE_RECSONG};
use crate::ft2_structs::{cursor, editor, ui};
use crate::ft2_unicode::utf8ToCp850;
use crate::savers::common::{fclose, ufopen};
use crate::widgets::scrollbars::{getScrollBarPos, scrollBarScrollDown, scrollBarScrollUp, scrollBars, setScrollBarEnd, setScrollBarPos};

pub const MAX_MIDI_DEVICES: usize = 99;
const DONT_TRIGGER_CALLBACK: bool = false;

/// `midi_t` (ft2_midi.h)
#[repr(C)]
pub struct Midi {
    pub inputDeviceName: *mut c_char,
    pub inputDeviceNames: [*mut c_char; MAX_MIDI_DEVICES],
    pub initThreadDone: bool, // volatile
    pub callbackBusy: bool,   // volatile
    pub enable: bool,         // volatile
    pub rescanDevicesFlag: bool,
    pub inputDevice: u32,
    pub numInputDevices: u32,
    pub currMIDIVibDepth: i16,
    pub currMIDIPitch: i16,
    pub initMidiThread: *mut c_void, // SDL_Thread *
}

#[no_mangle]
pub static mut midi: Midi = unsafe { std::mem::zeroed() };

static midiDeviceOpened: AtomicBool = AtomicBool::new(false);
static mut recMIDIValidChn: bool = true;

extern "C" {
    fn free(p: *mut c_void);
    fn strdup(s: *const c_char) -> *mut c_char;
    fn fgets(s: *mut c_char, n: c_int, f: *mut c_void) -> *mut c_char;
    fn fputs(s: *const c_char, f: *mut c_void) -> c_int;

    // not ported yet
}

/// Tests: a fake MIDI backend (device names, `None` = a device whose name
/// can't be read; whether it's initialized; a log of the calls).
#[cfg(test)]
pub(crate) struct TestMidi {
    pub devices: Vec<Option<std::ffi::CString>>,
    pub is_init: bool,
    pub log: Vec<String>,
}

#[cfg(test)]
pub(crate) static mut TEST_MIDI: Option<TestMidi> = None;

/// The backend calls, replaceable in tests.
mod backend {
    use super::*;

    macro_rules! fake {
        (|$t:ident| $e:expr) => {
            #[cfg(test)]
            if let Some($t) = unsafe { (*addr_of_mut!(TEST_MIDI)).as_mut() } {
                return $e;
            }
        };
    }

    pub fn init() -> bool {
        fake!(|t| {
            t.log.push("init".into());
            t.is_init = true;
            true
        });
        ft2rs_midi_in_init()
    }
    pub fn free() {
        fake!(|t| {
            t.log.push("free".into());
            t.is_init = false;
        });
        ft2rs_midi_in_free()
    }
    pub fn is_init() -> bool {
        fake!(|t| t.is_init);
        ft2rs_midi_in_is_init()
    }
    pub fn port_count() -> u32 {
        fake!(|t| if t.is_init { t.devices.len() as u32 } else { 0 });
        ft2rs_midi_in_port_count()
    }
    /// A malloc'd copy of the device's name; NULL if MIDI isn't initialized.
    pub fn port_name(port: u32) -> *mut c_char {
        fake!(|t| match t.devices.get(port as usize) {
            Some(Some(s)) if t.is_init => unsafe { strdup(s.as_ptr()) },
            _ => std::ptr::null_mut(),
        });
        ft2rs_midi_in_port_name(port)
    }
    pub fn open(port: u32, callback: MidiCallback) -> bool {
        fake!(|t| {
            t.log.push(format!("open {port}"));
            t.is_init && (port as usize) < t.devices.len()
        });
        ft2rs_midi_in_open(port, callback)
    }
    pub fn close() {
        fake!(|t| t.log.push("close".into()));
        ft2rs_midi_in_close()
    }
}

/// Tests: the fake backend for the original C (its calls are renamed to these).
#[cfg(test)]
mod test_exports {
    use super::*;
    #[no_mangle]
    extern "C" fn ft2_test_midi_in_init() -> bool {
        backend::init()
    }
    #[no_mangle]
    extern "C" fn ft2_test_midi_in_free() {
        backend::free()
    }
    #[no_mangle]
    extern "C" fn ft2_test_midi_in_is_init() -> bool {
        backend::is_init()
    }
    #[no_mangle]
    extern "C" fn ft2_test_midi_in_port_count() -> u32 {
        backend::port_count()
    }
    #[no_mangle]
    extern "C" fn ft2_test_midi_in_port_name(port: u32) -> *mut c_char {
        backend::port_name(port)
    }
    #[no_mangle]
    extern "C" fn ft2_test_midi_in_open(port: u32, callback: MidiCallback) -> bool {
        backend::open(port, callback)
    }
    #[no_mangle]
    extern "C" fn ft2_test_midi_in_close() {
        backend::close()
    }
}

unsafe fn getNumMidiInDevices() -> u32 {
    backend::port_count()
}

unsafe fn getMidiInDeviceName(deviceID: u32) -> *mut c_char {
    backend::port_name(deviceID)
}

unsafe fn midi_is_init() -> bool {
    backend::is_init()
}

/// `_stricmp()` (strcasecmp: ASCII only)
unsafe fn stricmp_eq(a: *const c_char, b: *const c_char) -> bool {
    CStr::from_ptr(a).to_bytes().eq_ignore_ascii_case(CStr::from_ptr(b).to_bytes())
}

#[inline]
unsafe fn midiInSetChannel(status: u8) {
    recMIDIValidChn = config.recMIDIAllChn != 0 || (status & 0xF) as i16 == config.recMIDIChn - 1;
}

#[inline]
unsafe fn midiInKeyAction(m: i8, mv: u8) {
    let mut vol = ((mv as i32 * 64 * config.recMIDIVolSens as i32) / (127 * 100)) as i16;
    if vol > 64 {
        vol = 64;
    }

    // FT2 bugfix: If velocity>0, and sensitivity made vol=0, set vol to 1 (prevent key off)
    if mv > 0 && vol == 0 {
        vol = 1;
    }

    if mv > 0 && config.recMIDIVelocity == 0 {
        vol = -1; // don't record volume (velocity)
    }

    let mut m = m.wrapping_sub(11);
    if config.recMIDITransp != 0 {
        m = m.wrapping_add(config.recMIDITranspVal as i8);
    }

    if (mv == 0 || vol != 0) && m > 0 && m < 96 && recMIDIValidChn {
        recordNote(m as u8, vol as i8);
    }
}

#[inline]
unsafe fn midiInControlChange(data1: u8, data2: u8) {
    if data1 != 1 {
        return; // 1 = modulation wheel
    }

    midi.currMIDIVibDepth = (data2 as i16) << 6;

    if recMIDIValidChn {
        // real FT2 forgot to check this here..
        for i in 0..song.numChannels as usize {
            if channel[i].midiVibDepth != 0 || editor.keyOnTab[i] != 0 {
                channel[i].midiVibDepth = midi.currMIDIVibDepth as u16;
            }
        }
    }

    let vibDepth = ((midi.currMIDIVibDepth >> 9) & 0x0F) as u8;
    if vibDepth > 0 && recMIDIValidChn {
        recordMIDIEffect(0x04, 0xA0 | vibDepth);
    }
}

#[inline]
unsafe fn midiInPitchBendChange(data1: u8, data2: u8) {
    let pitch = ((((data2 as i16) << 7) | data1 as i16) - 8192) >> 6; // -8192..8191 -> -128..127

    midi.currMIDIPitch = pitch;
    if recMIDIValidChn {
        for i in 0..song.numChannels as usize {
            if channel[i].midiPitch != 0 || editor.keyOnTab[i] != 0 {
                channel[i].midiPitch = midi.currMIDIPitch;
            }
        }
    }
}

pub(crate) extern "C" fn midiInCallback(message: *const u8, messageSize: usize) {
    unsafe {
        if !read_volatile(addr_of!(midi.enable)) || messageSize < 2 {
            return;
        }

        write_volatile(addr_of_mut!(midi.callbackBusy), true);

        let status = *message;
        if status > 127 && status < 240 {
            let data1 = *message.add(1) & 0x7F;
            let data2 = if messageSize >= 3 { *message.add(2) & 0x7F } else { 0 };

            midiInSetChannel(status);

            match status & 0xF0 {
                0x80 => midiInKeyAction(data1 as i8, 0),
                0x90 => midiInKeyAction(data1 as i8, data2),
                0xB0 => midiInControlChange(data1, data2),
                0xE0 => midiInPitchBendChange(data1, data2),
                _ => {}
            }
        }

        write_volatile(addr_of_mut!(midi.callbackBusy), false);
    }
}

#[no_mangle]
pub unsafe extern "C" fn closeMidiInDevice() {
    if midiDeviceOpened.load(Ordering::SeqCst) {
        backend::close();
        midiDeviceOpened.store(false, Ordering::SeqCst);
    }
}

#[no_mangle]
pub extern "C" fn freeMidiIn() {
    backend::free();
}

#[no_mangle]
pub extern "C" fn initMidiIn() -> bool {
    backend::init()
}

#[no_mangle]
pub unsafe extern "C" fn openMidiInDevice(deviceID: u32) -> bool {
    if midiDeviceOpened.load(Ordering::SeqCst) || !midi_is_init() || midi.numInputDevices == 0 {
        return false;
    }

    // ignores sysex, timing and active sensing messages
    if !backend::open(deviceID, midiInCallback) {
        return false;
    }

    midiDeviceOpened.store(true, Ordering::SeqCst);
    true
}

/// The note row being recorded into (after allocating the pattern).
unsafe fn edit_row() -> *mut Note {
    pattern[editor.editPattern as usize].add(editor.row as usize * MAX_CHANNELS)
}

#[no_mangle]
pub unsafe extern "C" fn recordMIDIEffect(efx: u8, efxData: u8) {
    // only handle this in record mode
    if !read_volatile(addr_of!(midi.enable)) || (playMode != PLAYMODE_RECSONG && playMode != PLAYMODE_RECPATT) {
        return;
    }

    if config.multiRec != 0 {
        for i in 0..song.numChannels as usize {
            if config.multiRecChn[i] != 0 && !editor.channelMuted[i] {
                if !allocatePattern(editor.editPattern) {
                    return;
                }

                // (the C takes the row pointer before allocating the pattern:
                // NULL + offset if the pattern was empty)
                let p = &mut *edit_row().add(i);
                if p.efx == 0 {
                    p.efx = efx;
                    p.efxData = efxData;
                    setSongModifiedFlag();
                }
            }
        }
    } else {
        if !allocatePattern(editor.editPattern) {
            return;
        }

        let p = &mut *edit_row().add(cursor.ch as usize);
        if p.efx != efx || p.efxData != efxData {
            setSongModifiedFlag();
        }
        p.efx = efx;
        p.efxData = efxData;
    }
}

#[no_mangle]
pub unsafe extern "C" fn saveMidiInputDeviceToConfig() -> bool {
    if !read_volatile(addr_of!(midi.initThreadDone)) || !midi_is_init() || !midiDeviceOpened.load(Ordering::SeqCst) {
        return false;
    }

    if getNumMidiInDevices() == 0 {
        return false;
    }

    let midiInStr = getMidiInDeviceName(midi.inputDevice);
    if midiInStr.is_null() {
        return false;
    }

    let f = if editor.midiConfigFileLocationU.is_null() {
        std::ptr::null_mut()
    } else {
        ufopen(editor.midiConfigFileLocationU, "w")
    };
    if f.is_null() {
        free(midiInStr as *mut c_void);
        return false;
    }

    fputs(midiInStr, f);
    free(midiInStr as *mut c_void);

    fclose(f);
    true
}

/// The device named in mididev.ini (its first line, newline included, as
/// in the C), as (index, malloc'd name).
unsafe fn device_from_config(numDevices: u32) -> Option<(u32, *mut c_char)> {
    let f = ufopen(editor.midiConfigFileLocationU, "r");
    if f.is_null() {
        return None;
    }

    let mut devString = [0 as c_char; 1024 + 2];
    let read = !fgets(devString.as_mut_ptr(), 1024, f).is_null();
    fclose(f);
    if !read {
        return None;
    }

    // scan for device in list
    for i in 0..numDevices {
        let midiInStr = getMidiInDeviceName(i);
        if midiInStr.is_null() {
            continue;
        }
        if stricmp_eq(devString.as_ptr(), midiInStr) {
            return Some((i, midiInStr)); // device matched
        }
        free(midiInStr as *mut c_void);
    }
    None
}

#[no_mangle]
pub unsafe extern "C" fn setMidiInputDeviceFromConfig() -> bool {
    let found = if !midi_is_init() || editor.midiConfigFileLocationU.is_null() {
        None
    } else {
        match getNumMidiInDevices() {
            0 => None,
            n => device_from_config(n).map(|(i, name)| (i, name, n)),
        }
    };

    if !midi.inputDeviceName.is_null() {
        free(midi.inputDeviceName as *mut c_void);
        midi.inputDeviceName = std::ptr::null_mut();
    }

    match found {
        Some((i, name, numDevices)) => {
            midi.inputDevice = i;
            midi.inputDeviceName = name;
            midi.numInputDevices = numDevices;
            true
        }
        None => {
            // couldn't load device, set default
            midi.inputDevice = 0;
            midi.inputDeviceName = strdup(c"Error configuring MIDI...".as_ptr());
            midi.numInputDevices = 1;
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn freeMidiInputDeviceList() {
    for name in midi.inputDeviceNames.iter_mut() {
        if !name.is_null() {
            free(*name as *mut c_void);
            *name = std::ptr::null_mut();
        }
    }
    midi.numInputDevices = 0;
}

#[no_mangle]
pub unsafe extern "C" fn rescanMidiInputDevices() {
    freeMidiInputDeviceList();

    midi.numInputDevices = getNumMidiInDevices().min(MAX_MIDI_DEVICES as u32);

    // (a device without a name shrinks the count but keeps its slot, as in the C)
    let mut i = 0;
    while i < midi.numInputDevices {
        let deviceName = getMidiInDeviceName(i);
        if deviceName.is_null() {
            if midi.numInputDevices > 0 {
                midi.numInputDevices -= 1; // hide device
            }
        } else {
            midi.inputDeviceNames[i as usize] = deviceName;
        }
        i += 1;
    }

    setScrollBarEnd(SB_MIDI_INPUT_SCROLL, midi.numInputDevices);
    setScrollBarPos(SB_MIDI_INPUT_SCROLL, 0, DONT_TRIGGER_CALLBACK);
}

#[no_mangle]
pub unsafe extern "C" fn drawMidiInputList() {
    clearRect(114, 4, 365, 165);

    if !read_volatile(addr_of!(midi.initThreadDone)) || !midi_is_init() || midi.numInputDevices == 0 {
        textOut(114, 4, PAL_FORGRND, c"No MIDI input devices found!".as_ptr());
        textOut(114, 4 + 11, PAL_FORGRND, c"Either wait a few seconds for MIDI to initialize, or restart the".as_ptr());
        textOut(114, 4 + 2 * 11, PAL_FORGRND, c"tracker if you recently plugged in a MIDI device.".as_ptr());
        return;
    }

    for i in 0..15u16 {
        let deviceEntry = (getScrollBarPos(SB_MIDI_INPUT_SCROLL) + i as u32).min(MAX_MIDI_DEVICES as u32);
        if deviceEntry >= midi.numInputDevices {
            continue;
        }
        let name = midi.inputDeviceNames[deviceEntry as usize];
        if name.is_null() {
            continue;
        }

        let y = 4 + i * 11;

        if !midi.inputDeviceName.is_null() && stricmp_eq(midi.inputDeviceName, name) {
            fillRect(114, y, 365, 10, PAL_BOXSLCT); // selection background color
        }

        let tmpString = utf8ToCp850(name, true);
        if !tmpString.is_null() {
            textOutClipX(114, y, PAL_FORGRND, tmpString, 479);
            free(tmpString as *mut c_void);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn scrollMidiInputDevListUp() {
    scrollBarScrollUp(SB_MIDI_INPUT_SCROLL, 1);
}

#[no_mangle]
pub unsafe extern "C" fn scrollMidiInputDevListDown() {
    scrollBarScrollDown(SB_MIDI_INPUT_SCROLL, 1);
}

#[no_mangle]
pub unsafe extern "C" fn sbMidiInputSetPos(_pos: u32) {
    if ui.configScreenShown && editor.currConfigScreen == CONFIG_SCREEN_MIDI_INPUT {
        drawMidiInputList();
    }
}

#[no_mangle]
pub unsafe extern "C" fn testMidiInputDeviceListMouseDown() -> bool {
    if !ui.configScreenShown || editor.currConfigScreen != CONFIG_SCREEN_MIDI_INPUT {
        return false;
    }

    if mouse.x < 114 || mouse.x > 479 || mouse.y < 4 || mouse.y > 166 {
        return false; // we didn't click inside the list area
    }

    if !read_volatile(addr_of!(midi.initThreadDone)) {
        return true;
    }

    let deviceNum = (scrollBars[SB_MIDI_INPUT_SCROLL as usize].pos + ((mouse.y - 4) / 11) as u32).min(MAX_MIDI_DEVICES as u32);
    if midi.numInputDevices == 0 || deviceNum >= midi.numInputDevices {
        return true;
    }

    // (an unnamed device's empty slot: the C passes NULL to strcasecmp())
    let name = midi.inputDeviceNames[deviceNum as usize];
    if name.is_null() {
        return true;
    }

    if !midi.inputDeviceName.is_null() {
        if stricmp_eq(midi.inputDeviceName, name) {
            return true; // we clicked the currently selected device, do nothing
        }
        free(midi.inputDeviceName as *mut c_void);
        midi.inputDeviceName = std::ptr::null_mut();
    }

    midi.inputDeviceName = strdup(name);
    midi.inputDevice = deviceNum;

    closeMidiInDevice();
    freeMidiIn();
    initMidiIn();
    openMidiInDevice(midi.inputDevice);

    drawMidiInputList();
    true
}

/// Tests: the module's statics as text (same format as the reference
/// group's `ref_midiDump()`).
#[cfg(test)]
pub(crate) unsafe fn test_dump() -> String {
    format!("opened={} valid={}", midiDeviceOpened.load(Ordering::SeqCst) as i32, recMIDIValidChn as i32)
}

/// The MIDI init thread (SDL thread function).
#[no_mangle]
pub unsafe extern "C" fn initMidiFunc(_ptr: *mut c_void) -> c_int {
    initMidiIn();
    setMidiInputDeviceFromConfig();
    openMidiInDevice(midi.inputDevice);
    midi.rescanDevicesFlag = true;
    write_volatile(addr_of_mut!(midi.initThreadDone), true);
    1
}
