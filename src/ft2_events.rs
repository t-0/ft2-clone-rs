//! Events (port of `ft2_events.c`): reading input each frame, the SDL event
//! loop (keys, text input, mouse buttons and wheel, dropped files, quitting,
//! the window events the frame timing needs, input while busy), the work
//! other threads hand to the main loop (redraws after loading, Disk Op,
//! messages, the busy pointer, the window title, MIDI rescans), and the crash
//! handler that saves a backup of the song.
//!
//! The Windows-only parts (single-instancing through shared memory and window
//! messages, the unhandled exception filter) are in `ft2_events_win32.rs`;
//! they call ft2_crashBackup() here.
//!
//! Difference from the C (see C_BUGS.md): setupCrashHandler() also called
//! `sigaction(SIGILL | SIGABRT | SIGFPE | SIGSEGV, ...)`, i.e. signal 15
//! (SIGTERM), so the first SIGTERM was caught (and ignored) instead of
//! terminating the program.

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs, dead_code, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, c_void};
use std::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};

use crate::ft2_config::CONFIG_SCREEN_MIDI_INPUT;
use crate::ft2_diskop::{
    diskOpSetFilename, diskOp_DrawDirectory, diskOp_StartDirReadThread, getDiskOpModPath, DISKOP_ITEM_INSTR,
    DISKOP_ITEM_SAMPLE,
};
use crate::ft2_hpc::hpc_ResetCounters;
use crate::ft2_inst_ed::{updateNewInstrument, updateNewSample};
use crate::ft2_keyboard::{keyDownHandler, keyUpHandler, keyb, readKeyModifiers};
use crate::ft2_midi::{drawMidiInputList, midi, recordMIDIEffect, rescanMidiInputDevices};
use crate::ft2_mouse::{
    handleLastGUIObjectDown, mouseAnimOff, mouseAnimOn, mouseButtonDownHandler, mouseButtonUpHandler, mouseWheelHandler,
    readMouseXY, setMouseBusy,
};
use crate::ft2_replayer::{setSyncedReplayerVars, song};
use crate::ft2_sample_ed_features::handleEchoToolPanic;
use crate::ft2_sampling::{handleSamplingUpdates, stopSampling};
use crate::ft2_structs::{editor, ui, Unichar};
use crate::ft2_trim::trimThreadDone;
use crate::ft2_unicode::utf8ToCp850;
use crate::ft2_video::{updateWindowTitle, video};
use crate::loaders::driver::{handleLoadMusicEvents, loadDroppedFile, removeSampleIsLoadingFlag};
use crate::savers::module::saveXM;
use crate::widgets::sysreqs::{okBox, okBoxData, poll_event, quitBox, SdlEvent};
use crate::widgets::textboxes::{exitTextEditing, handleTextEditInputChar};
use crate::widgets::sysreqs::showErrorMsg;

const CRASH_TEXT: &std::ffi::CStr = c"Oh no! The Fasttracker II clone has crashed...\nA backup of the song was hopefully \
saved to the current module directory.\n\nPlease report this bug if you can.\n\
Try to mention what you did before the crash happened.\n\
My email is on the bottom of https://16-bits.org";

// SDL2 event types and fields (SDL_events.h, SDL_video.h, SDL_scancode.h)
const SDL_QUIT: u32 = 0x100;
const SDL_WINDOWEVENT: u32 = 0x200;
const SDL_SYSWMEVENT: u32 = 0x201;
const SDL_KEYDOWN: u32 = 0x300;
const SDL_KEYUP: u32 = 0x301;
const SDL_TEXTINPUT: u32 = 0x303;
const SDL_MOUSEMOTION: u32 = 0x400;
const SDL_MOUSEBUTTONDOWN: u32 = 0x401;
const SDL_MOUSEBUTTONUP: u32 = 0x402;
const SDL_MOUSEWHEEL: u32 = 0x403;
const SDL_DROPFILE: u32 = 0x1000;
const SDL_WINDOWEVENT_SHOWN: u8 = 1;
const SDL_WINDOWEVENT_HIDDEN: u8 = 2;
const SDL_WINDOWEVENT_MINIMIZED: u8 = 7;
const SDL_WINDOWEVENT_FOCUS_LOST: u8 = 13;
const SDL_SCANCODE_ESCAPE: i32 = 41;
const SDL_SCANCODE_MUTE: i32 = 127;
const SDL_SCANCODE_VOLUMEUP: i32 = 128;
const SDL_SCANCODE_VOLUMEDOWN: i32 = 129;
const SDL_SCANCODE_AUDIOMUTE: i32 = 262;
const SDL_WINDOW_MINIMIZED: u32 = 64;
// field offsets in SDL_Event
const WINDOW_EVENT: usize = 12; // window.event
const KEY_REPEAT: usize = 13; // key.repeat
const KEY_SCANCODE: usize = 16; // key.keysym.scancode
const KEY_SYM: usize = 20; // key.keysym.sym
const WHEEL_Y: usize = 20; // wheel.y
const BUTTON_BUTTON: usize = 16; // button.button
const DROP_FILE: usize = 8; // drop.file

extern "C" {
    fn SDL_GetWindowFlags(window: *mut c_void) -> u32;
    fn SDL_RestoreWindow(window: *mut c_void);
    fn SDL_RaiseWindow(window: *mut c_void);
    fn SDL_free(p: *mut c_void);
    fn free(p: *mut c_void);
}

impl SdlEvent {
    fn u8_at(&self, o: usize) -> u8 {
        self.0[o]
    }
    fn i32_at(&self, o: usize) -> i32 {
        i32::from_ne_bytes(self.0[o..o + 4].try_into().unwrap())
    }
    fn ptr_at(&self, o: usize) -> *mut c_char {
        usize::from_ne_bytes(self.0[o..o + std::mem::size_of::<usize>()].try_into().unwrap()) as *mut c_char
    }
}

static mut backupMadeAfterCrash: bool = false;

#[no_mangle]
pub unsafe extern "C" fn readInput() {
    readMouseXY();
    readKeyModifiers();
    setSyncedReplayerVars();
    handleSDLEvents();
}

/// An okBox() requested by another thread (okBoxThreadSafe()).
#[no_mangle]
pub unsafe extern "C" fn handleThreadEvents() {
    if read_volatile(addr_of!(okBoxData.active)) {
        okBoxData.returnData = okBox(okBoxData.r#type, okBoxData.headline, okBoxData.text, okBoxData.checkBoxCallback);
        write_volatile(addr_of_mut!(okBoxData.active), false);
    }
}

/// The work other threads leave for the main loop.
#[no_mangle]
pub unsafe extern "C" fn handleEvents() {
    // (HAS_MIDI) called after MIDI has been initialized
    if read_volatile(addr_of!(midi.rescanDevicesFlag)) {
        write_volatile(addr_of_mut!(midi.rescanDevicesFlag), false);

        rescanMidiInputDevices();
        if ui.configScreenShown && editor.currConfigScreen == CONFIG_SCREEN_MIDI_INPUT {
            drawMidiInputList();
        }
    }

    if read_volatile(addr_of!(editor.trimThreadWasDone)) {
        write_volatile(addr_of_mut!(editor.trimThreadWasDone), false);
        trimThreadDone();
    }

    if read_volatile(addr_of!(editor.updateCurSmp)) {
        write_volatile(addr_of_mut!(editor.updateCurSmp), false);

        updateNewInstrument();
        updateNewSample();

        diskOpSetFilename(DISKOP_ITEM_SAMPLE, editor.tmpFilenameU);

        removeSampleIsLoadingFlag();
        setMouseBusy(false);
    }

    if read_volatile(addr_of!(editor.updateCurInstr)) {
        write_volatile(addr_of_mut!(editor.updateCurInstr), false);

        updateNewInstrument();
        updateNewSample();

        diskOpSetFilename(DISKOP_ITEM_INSTR, editor.tmpInstrFilenameU);
        setMouseBusy(false);
    }

    // some Disk Op. stuff

    if read_volatile(addr_of!(editor.diskOpReadDir)) {
        write_volatile(addr_of_mut!(editor.diskOpReadDir), false);
        diskOp_StartDirReadThread();
    }

    if read_volatile(addr_of!(editor.diskOpReadDone)) {
        write_volatile(addr_of_mut!(editor.diskOpReadDone), false);
        if ui.diskOpShown {
            diskOp_DrawDirectory();
        }
    }

    handleLoadMusicEvents();

    if editor.samplingAudioFlag {
        handleSamplingUpdates();
    }
    if read_volatile(addr_of!(ui.setMouseBusy)) {
        mouseAnimOn();
    }
    if read_volatile(addr_of!(ui.setMouseIdle)) {
        mouseAnimOff();
    }

    if read_volatile(addr_of!(editor.updateWindowTitle)) {
        write_volatile(addr_of_mut!(editor.updateWindowTitle), false);
        updateWindowTitle(false);
    }
}

/// `UNICHAR_CHDIR(path) == 0` (in the crash handler: no allocation).
unsafe fn chdirOk(path: *const Unichar) -> bool {
    #[cfg(not(windows))]
    {
        extern "C" {
            fn chdir(path: *const c_char) -> c_int;
        }
        chdir(path as *const c_char) == 0
    }
    #[cfg(windows)]
    {
        extern "C" {
            fn _wchdir(path: *const u16) -> c_int;
        }
        _wchdir(path as *const u16) == 0
    }
}

/// After a crash: saves the song as "backupNNN.xm" (the first free name) in
/// the module directory and shows the crash message, once.
#[no_mangle]
pub unsafe extern "C" fn ft2_crashBackup() {
    const BACKUP_FILES_TO_TRY: i32 = 1000;

    if backupMadeAfterCrash {
        return;
    }

    let modPath = getDiskOpModPath();
    if !modPath.is_null() && chdirOk(modPath) {
        // find a free filename
        let mut fileName = [0 as c_char; 32];
        let mut found = false;
        for i in 1..BACKUP_FILES_TO_TRY {
            let name = format!("backup{i:03}.xm");
            if std::fs::metadata(&name).is_err() {
                for (d, &b) in fileName.iter_mut().zip(name.as_bytes()) {
                    *d = b as c_char;
                }
                found = true;
                break; // filename OK
            }
        }

        if found {
            let fileNameU = crate::ft2_diskop::cp850ToUnichar(fileName.as_ptr());
            if !fileNameU.is_null() {
                saveXM(fileNameU);
                free(fileNameU as *mut c_void);
            }
        }
    }

    backupMadeAfterCrash = true; // set this flag to prevent multiple backups from being saved at once
    showErrorMsg(CRASH_TEXT);
}

#[cfg(not(windows))]
extern "C" fn exceptionHandler(_signal: c_int) {
    unsafe { ft2_crashBackup() };
}

#[no_mangle]
pub unsafe extern "C" fn setupCrashHandler() {
    #[cfg(windows)]
    crate::ft2_events_win32::setupCrashHandlerWin32();

    #[cfg(not(windows))]
    {
        // (the C also passed SIGILL | SIGABRT | SIGFPE | SIGSEGV, i.e. 15 =
        // SIGTERM, as one more signal: SIGTERM was caught once and ignored)
        let mut act: libc::sigaction = std::mem::zeroed();
        act.sa_sigaction = exceptionHandler as *const () as usize;
        act.sa_flags = libc::SA_RESETHAND;
        let mut oldAct: libc::sigaction = std::mem::zeroed();

        for sig in [libc::SIGILL, libc::SIGABRT, libc::SIGFPE, libc::SIGSEGV] {
            libc::sigaction(sig, &act, &mut oldAct);
        }
    }
}

/// Keeps the frame timing right when the window is hidden, shown or minimized.
#[no_mangle]
pub unsafe extern "C" fn handleWaitVblQuirk(event: *mut SdlEvent) {
    let event = &*event;
    if event.kind() != SDL_WINDOWEVENT {
        return;
    }

    let we = event.u8_at(WINDOW_EVENT);
    if we == SDL_WINDOWEVENT_HIDDEN {
        video.windowHidden = true;
    } else if we == SDL_WINDOWEVENT_SHOWN {
        video.windowHidden = false;
    }

    // reset vblank end time if we minimize window
    if we == SDL_WINDOWEVENT_MINIMIZED || we == SDL_WINDOWEVENT_FOCUS_LOST {
        hpc_ResetCounters(&mut video.vblankHpc);
    }
}

/// De-minimizes and raises the window (so the user sees what happens).
unsafe fn raiseWindow() {
    if SDL_GetWindowFlags(video.window) & SDL_WINDOW_MINIMIZED != 0 {
        SDL_RestoreWindow(video.window);
    }
    SDL_RaiseWindow(video.window);
}

unsafe fn handleSDLEvents() {
    if !read_volatile(addr_of!(editor.busy)) {
        handleLastGUIObjectDown(); // this should be handled before main input poll (on next frame)
    }

    let mut event = SdlEvent([0; std::mem::size_of::<SdlEvent>()]);
    while poll_event(&mut event) {
        handleWaitVblQuirk(&mut event);

        let kind = event.kind();
        if read_volatile(addr_of!(editor.busy)) {
            let key = event.i32_at(KEY_SCANCODE);

            // The Echo tool in Smp. Ed. can take forever if abused, let
            // mouse buttons/ESC/SIGTERM force-stop it.
            if kind == SDL_MOUSEBUTTONDOWN || kind == SDL_QUIT || (kind == SDL_KEYUP && key == SDL_SCANCODE_ESCAPE) {
                handleEchoToolPanic();
            }

            // let certain mouse buttons or keyboard keys stop certain events
            if kind == SDL_MOUSEBUTTONDOWN
                || (kind == SDL_KEYDOWN
                    && key != SDL_SCANCODE_MUTE
                    && key != SDL_SCANCODE_AUDIOMUTE
                    && key != SDL_SCANCODE_VOLUMEDOWN
                    && key != SDL_SCANCODE_VOLUMEUP)
            {
                if editor.samplingAudioFlag {
                    stopSampling();
                }

                write_volatile(addr_of_mut!(editor.stopWavRender), true);
            }

            continue; // another thread is busy with something, drop input
        }

        #[cfg(windows)]
        if kind == SDL_SYSWMEVENT {
            crate::ft2_events_win32::handleSysWMEvent(&event);
        }

        match kind {
            // text input when editing texts
            SDL_TEXTINPUT => {
                if editor.editTextFlag {
                    if keyb.ignoreTextEditKey {
                        keyb.ignoreTextEditKey = false;
                        continue;
                    }

                    let inputText = utf8ToCp850(event.text(), false);
                    if !inputText.is_null() {
                        if *inputText != 0 {
                            handleTextEditInputChar(*inputText);
                        }
                        free(inputText as *mut c_void);
                    }
                }
            }
            SDL_MOUSEWHEEL => {
                let y = event.i32_at(WHEEL_Y);
                if y > 0 {
                    mouseWheelHandler(true); // MOUSE_WHEEL_UP
                } else if y < 0 {
                    mouseWheelHandler(false); // MOUSE_WHEEL_DOWN
                }
            }
            SDL_DROPFILE => {
                editor.autoPlayOnDrop = false;

                if !video.fullscreen {
                    raiseWindow();
                }

                let file = event.ptr_at(DROP_FILE);
                loadDroppedFile(file);
                SDL_free(file as *mut c_void);
            }
            SDL_QUIT => {
                if ui.sysReqShown {
                    continue;
                }

                if editor.editTextFlag {
                    exitTextEditing();
                }

                if !song.isModified {
                    editor.throwExit = true;
                } else {
                    if !video.fullscreen {
                        // de-minimize window and set focus so that the user sees the message box
                        raiseWindow();
                    }

                    if quitBox(true) == 1 {
                        editor.throwExit = true;
                    }
                }
            }
            SDL_KEYUP => keyUpHandler(event.i32_at(KEY_SCANCODE), event.i32_at(KEY_SYM)),
            SDL_KEYDOWN => keyDownHandler(event.i32_at(KEY_SCANCODE), event.i32_at(KEY_SYM), event.u8_at(KEY_REPEAT) != 0),
            SDL_MOUSEBUTTONUP => {
                mouseButtonUpHandler(event.u8_at(BUTTON_BUTTON));
                #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                crate::ft2_mouse::armMacGhostMouseCursorFix();
            }
            SDL_MOUSEBUTTONDOWN => mouseButtonDownHandler(event.u8_at(BUTTON_BUTTON)),
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            SDL_MOUSEMOTION => crate::ft2_mouse::armMacGhostMouseCursorFix(),
            _ => {}
        }

        if editor.throwExit {
            editor.programRunning = false;
        }
    }

    // (HAS_MIDI) MIDI vibrato
    let vibDepth = ((midi.currMIDIVibDepth >> 9) & 0x0F) as u8;
    if vibDepth > 0 {
        recordMIDIEffect(0x04, 0xA0 | vibDepth);
    }
}
