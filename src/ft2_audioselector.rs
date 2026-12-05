//! The audio device selectors (port of `ft2_audioselector.c`): the output
//! and input device lists on the config screen's audio page, scanning the
//! devices, and audiodev.ini (the selected output and input device).

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, c_void, CStr};

use crate::ft2_audio::{audio, setNewAudioSettings, MAX_AUDIO_DEVICES};
use crate::ft2_config::{ids::*, AUDIO_SELECTORS_BOX_WIDTH, CONFIG_SCREEN_AUDIO};
use crate::ft2_draw::{clearRect, fillRect, textOut, textOutClipX, PAL_FORGRND};
use crate::ft2_mouse::mouse;
use crate::ft2_palette::PAL_BOXSLCT;
use crate::ft2_structs::{editor, ui};
use crate::ft2_unicode::utf8ToCp850;
use crate::savers::common::{fclose, ufopen};
use crate::widgets::scrollbars::{drawScrollBar, getScrollBarPos, scrollBarScrollDown, scrollBarScrollUp, scrollBars, setScrollBarEnd, setScrollBarPos};
use crate::widgets::sysreqs::okBox;

pub const DEFAULT_AUDIO_DEV_STR: &CStr = c"(Default Audio Device)";

const MAX_DEV_STR_LEN: usize = 256;
const DONT_TRIGGER_CALLBACK: bool = false;

extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(p: *mut c_void);
    fn strdup(s: *const c_char) -> *mut c_char;
    fn fgets(s: *mut c_char, n: c_int, f: *mut c_void) -> *mut c_char;
    fn fputs(s: *const c_char, f: *mut c_void) -> c_int;
    fn fputc(c: c_int, f: *mut c_void) -> c_int;
    fn SDL_GetNumAudioDevices(iscapture: c_int) -> c_int;
    fn SDL_GetAudioDeviceName(index: c_int, iscapture: c_int) -> *const c_char;
}

/// Tests: replaces SDL's device list (`[output, input]`; `None` = a device
/// whose name SDL can't give).
#[cfg(test)]
pub(crate) static mut TEST_AUDIO_DEVICES: Option<[Vec<Option<std::ffi::CString>>; 2]> = None;

unsafe fn num_audio_devices(capture: bool) -> c_int {
    #[cfg(test)]
    if let Some(d) = &TEST_AUDIO_DEVICES {
        return d[capture as usize].len() as c_int;
    }
    SDL_GetNumAudioDevices(capture as c_int)
}

unsafe fn audio_device_name(index: c_int, capture: bool) -> *const c_char {
    #[cfg(test)]
    if let Some(d) = &TEST_AUDIO_DEVICES {
        return match d[capture as usize].get(index as usize) {
            Some(Some(s)) => s.as_ptr(),
            _ => std::ptr::null(),
        };
    }
    SDL_GetAudioDeviceName(index, capture as c_int)
}

/// Tests: replaces reopening the audio device after a click in the list.
#[cfg(test)]
pub(crate) static mut TEST_SET_NEW_AUDIO_SETTINGS: Option<unsafe fn() -> bool> = None;

unsafe fn new_audio_settings() -> bool {
    #[cfg(test)]
    if let Some(f) = TEST_SET_NEW_AUDIO_SETTINGS {
        return f();
    }
    setNewAudioSettings()
}

/// Tests: the fakes for the original C (its calls are renamed to these).
#[cfg(test)]
mod test_exports {
    use super::*;
    #[no_mangle]
    unsafe extern "C" fn ft2_testGetNumAudioDevices(iscapture: c_int) -> c_int {
        num_audio_devices(iscapture != 0)
    }
    #[no_mangle]
    unsafe extern "C" fn ft2_testGetAudioDeviceName(index: c_int, iscapture: c_int) -> *const c_char {
        audio_device_name(index, iscapture != 0)
    }
    #[no_mangle]
    unsafe extern "C" fn ft2_testSetNewAudioSettings() -> bool {
        new_audio_settings()
    }
}

#[inline]
unsafe fn audio_screen_shown() -> bool {
    ui.configScreenShown && editor.currConfigScreen == CONFIG_SCREEN_AUDIO
}

/// Reads line `lineNum` (0 = output, 1 = input) of audiodev.ini; the
/// default device if it's missing or a lone space. NULL for an empty line.
unsafe fn device_from_config(lineNum: usize) -> *mut c_char {
    let mut audioDeviceRead = false;
    let mut devString: *mut c_char = std::ptr::null_mut();

    let f = if editor.audioDevConfigFileLocationU.is_null() {
        std::ptr::null_mut()
    } else {
        ufopen(editor.audioDevConfigFileLocationU, "r")
    };
    if !f.is_null() {
        devString = malloc(MAX_DEV_STR_LEN + 1) as *mut c_char;
        if devString.is_null() {
            fclose(f);
            return std::ptr::null_mut(); // out of memory
        }

        *devString = 0;
        // (a missing line leaves the previous one in the buffer, as in the C)
        for _ in 0..=lineNum {
            fgets(devString, MAX_DEV_STR_LEN as c_int, f);
        }
        fclose(f);

        let len = CStr::from_ptr(devString).to_bytes().len();
        if len > 0 {
            if *devString.add(len - 1) == b'\n' as c_char {
                *devString.add(len - 1) = 0;
            }

            // space only = no device (the length is from before the newline
            // was removed, as in the C)
            if !(len == 1 && *devString == b' ' as c_char) {
                audioDeviceRead = true;
            }
        }
    }

    if !audioDeviceRead {
        if !devString.is_null() {
            free(devString as *mut c_void);
        }
        devString = strdup(DEFAULT_AUDIO_DEV_STR.as_ptr());
    }

    // SDL_OpenAudioDevice() doesn't seem to like an empty audio device string
    if !devString.is_null() && *devString == 0 {
        free(devString as *mut c_void);
        return std::ptr::null_mut();
    }

    devString
}

#[no_mangle]
pub unsafe extern "C" fn getAudioOutputDeviceFromConfig() -> *mut c_char {
    device_from_config(0)
}

#[no_mangle]
pub unsafe extern "C" fn getAudioInputDeviceFromConfig() -> *mut c_char {
    device_from_config(1)
}

#[no_mangle]
pub unsafe extern "C" fn saveAudioDevicesToConfig(outputDevice: *const c_char, inputDevice: *const c_char) -> bool {
    if editor.audioDevConfigFileLocationU.is_null() {
        return false;
    }
    let f = ufopen(editor.audioDevConfigFileLocationU, "w");
    if f.is_null() {
        return false;
    }

    for (i, dev) in [outputDevice, inputDevice].into_iter().enumerate() {
        if i > 0 {
            fputc(b'\n' as c_int, f);
        }
        if dev.is_null() {
            fputc(b' ' as c_int, f);
        } else {
            fputs(dev, f);
        }
    }

    fclose(f);
    true
}

/// Draws one device list: `rows` entries from the scroll bar's position.
unsafe fn draw_list(y0: u16, rows: i32, scrollBarID: u16, num: i32, names: &[*mut c_char; MAX_AUDIO_DEVICES], curr: *const c_char, noneText: &CStr) {
    let w = AUDIO_SELECTORS_BOX_WIDTH as u16;
    clearRect(114, y0, w, (rows * 11) as u16);

    if num == 0 {
        textOut(114, y0, PAL_FORGRND, noneText.as_ptr());
        return;
    }

    for i in 0..rows {
        let deviceEntry = getScrollBarPos(scrollBarID) as i32 + i;
        if deviceEntry >= num {
            continue;
        }
        let name = names[deviceEntry as usize];
        if name.is_null() {
            continue;
        }

        let y = y0 + (i * 11) as u16;

        if !curr.is_null() {
            if CStr::from_ptr(curr) == CStr::from_ptr(name) {
                fillRect(114, y, w, 10, PAL_BOXSLCT); // selection background color
            }
        } else if i == 0 {
            // default audio device (always on top)
            fillRect(114, y, w, 10, PAL_BOXSLCT);
        }

        let tmpString = utf8ToCp850(name, true);
        if !tmpString.is_null() {
            textOutClipX(114, y, PAL_FORGRND, tmpString, 114 + w);
            free(tmpString as *mut c_void);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn drawAudioOutputList() {
    draw_list(18, 6, SB_AUDIO_OUTPUT_SCROLL, audio.outputDeviceNum, &audio.outputDeviceNames, audio.currOutputDevice, c"No audio output devices found!");
}

#[no_mangle]
pub unsafe extern "C" fn drawAudioInputList() {
    // (the C's clear height is 44: four rows)
    draw_list(105, 4, SB_AUDIO_INPUT_SCROLL, audio.inputDeviceNum, &audio.inputDeviceNames, audio.currInputDevice, c"No audio input devices found!");
}

/// Selects `devString` as `*curr` (a malloc'd copy) unless it already is;
/// false if nothing changed.
unsafe fn select_device(curr: &mut *mut c_char, devString: *mut c_char) -> bool {
    if devString.is_null() || (!curr.is_null() && CStr::from_ptr(*curr) == CStr::from_ptr(devString)) {
        return false;
    }
    if !curr.is_null() {
        free(*curr as *mut c_void);
    }
    *curr = strdup(devString);
    !curr.is_null()
}

#[no_mangle]
pub unsafe extern "C" fn testAudioDeviceListsMouseDown() -> bool {
    if !audio_screen_shown() {
        return false;
    }

    let mx = mouse.x;
    let my = mouse.y;

    if !(18..=149).contains(&my) || mx < 114 || mx >= 114 + AUDIO_SELECTORS_BOX_WIDTH as i32 {
        return false;
    }

    if my < 84 {
        // output device list
        let deviceNum = scrollBars[SB_AUDIO_OUTPUT_SCROLL as usize].pos as i32 + (my - 18) / 11;
        if audio.outputDeviceNum <= 0 || deviceNum >= audio.outputDeviceNum {
            return true;
        }

        if select_device(&mut audio.currOutputDevice, audio.outputDeviceNames[deviceNum as usize]) {
            if !new_audio_settings() {
                okBox(0, c"System message".as_ptr(), c"Couldn't open audio output device!".as_ptr(), None);
            } else {
                drawAudioOutputList();
            }
        }
        true
    } else if my >= 105 {
        // input device list
        let deviceNum = scrollBars[SB_AUDIO_INPUT_SCROLL as usize].pos as i32 + (my - 105) / 11;
        if audio.inputDeviceNum <= 0 || deviceNum >= audio.inputDeviceNum {
            return true;
        }

        if select_device(&mut audio.currInputDevice, audio.inputDeviceNames[deviceNum as usize]) {
            drawAudioInputList();
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn freeAudioDeviceLists() {
    for i in 0..MAX_AUDIO_DEVICES {
        for names in [&mut audio.outputDeviceNames, &mut audio.inputDeviceNames] {
            if !names[i].is_null() {
                free(names[i] as *mut c_void);
                names[i] = std::ptr::null_mut();
            }
        }
    }
    audio.outputDeviceNum = 0;
    audio.inputDeviceNum = 0;
}

unsafe fn free_str(p: &mut *mut c_char) {
    if !p.is_null() {
        free(*p as *mut c_void);
        *p = std::ptr::null_mut();
    }
}

#[no_mangle]
pub unsafe extern "C" fn freeAudioDeviceSelectorBuffers() {
    if !editor.audioDevConfigFileLocationU.is_null() {
        free(editor.audioDevConfigFileLocationU as *mut c_void);
        editor.audioDevConfigFileLocationU = std::ptr::null_mut();
    }
    free_str(&mut audio.currOutputDevice);
    free_str(&mut audio.currInputDevice);
    free_str(&mut audio.lastWorkingAudioDeviceName);
    freeAudioDeviceLists();
}

#[no_mangle]
pub unsafe extern "C" fn setToDefaultAudioOutputDevice() {
    free_str(&mut audio.currOutputDevice);
    audio.currOutputDevice = strdup(DEFAULT_AUDIO_DEV_STR.as_ptr());
}

#[no_mangle]
pub unsafe extern "C" fn setToDefaultAudioInputDevice() {
    free_str(&mut audio.currInputDevice);
    audio.currInputDevice = strdup(DEFAULT_AUDIO_DEV_STR.as_ptr());
}

/// Fills one device list: the default device first, then SDL's devices.
unsafe fn scan(capture: bool, num: &mut i32, names: &mut [*mut c_char; MAX_AUDIO_DEVICES]) {
    *num = (1 + num_audio_devices(capture)).min(MAX_AUDIO_DEVICES as i32);
    names[0] = strdup(DEFAULT_AUDIO_DEV_STR.as_ptr());

    // (a device without a name shrinks the count but keeps its slot, so the
    // last device is dropped instead, as in the C)
    let mut i = 1;
    while i < *num {
        let deviceName = audio_device_name(i - 1, capture);
        if deviceName.is_null() {
            *num -= 1; // hide device
        } else {
            names[i as usize] = strdup(deviceName);
            if names[i as usize].is_null() {
                break;
            }
        }
        i += 1;
    }
}

#[no_mangle]
pub unsafe extern "C" fn rescanAudioDevices() {
    let listShown = audio_screen_shown();

    freeAudioDeviceLists();

    scan(false, &mut audio.outputDeviceNum, &mut audio.outputDeviceNames);
    scan(true, &mut audio.inputDeviceNum, &mut audio.inputDeviceNames);

    setScrollBarEnd(SB_AUDIO_OUTPUT_SCROLL, audio.outputDeviceNum as u32);
    setScrollBarPos(SB_AUDIO_OUTPUT_SCROLL, 0, DONT_TRIGGER_CALLBACK);

    setScrollBarEnd(SB_AUDIO_INPUT_SCROLL, audio.inputDeviceNum as u32);
    setScrollBarPos(SB_AUDIO_INPUT_SCROLL, 0, DONT_TRIGGER_CALLBACK);

    if listShown {
        drawAudioOutputList();
        drawAudioInputList();
        drawScrollBar(SB_AUDIO_OUTPUT_SCROLL);
        drawScrollBar(SB_AUDIO_INPUT_SCROLL);
    }
}

#[no_mangle]
pub unsafe extern "C" fn scrollAudInputDevListUp() {
    scrollBarScrollUp(SB_AUDIO_INPUT_SCROLL, 1);
}

#[no_mangle]
pub unsafe extern "C" fn scrollAudInputDevListDown() {
    scrollBarScrollDown(SB_AUDIO_INPUT_SCROLL, 1);
}

#[no_mangle]
pub unsafe extern "C" fn scrollAudOutputDevListUp() {
    scrollBarScrollUp(SB_AUDIO_OUTPUT_SCROLL, 1);
}

#[no_mangle]
pub unsafe extern "C" fn scrollAudOutputDevListDown() {
    scrollBarScrollDown(SB_AUDIO_OUTPUT_SCROLL, 1);
}

#[no_mangle]
pub unsafe extern "C" fn sbAudOutputSetPos(_pos: u32) {
    if audio_screen_shown() {
        drawAudioOutputList();
    }
}

#[no_mangle]
pub unsafe extern "C" fn sbAudInputSetPos(_pos: u32) {
    if audio_screen_shown() {
        drawAudioInputList();
    }
}
