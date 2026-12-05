//! Program setup, the main loop and shutdown (port of `ft2_main.c`):
//! initializing the shared state, SDL, the frame timer, the window and
//! renderer, Disk Op, audio (falling back to the default device and then to
//! safe settings), the replayer, GUI and scopes, MIDI (on a thread), loading
//! a module given on the command line; then the frame loop; then saving the
//! config (if set to) and freeing everything.
//!
//! Difference from the C (see C_BUGS.md): on macOS the C changed to
//! `<binary dir>/../../../` whenever the program was started through an
//! absolute path, meant for an app bundle (`X.app/Contents/MacOS/`), but
//! also done for a plain binary started by its full path from a terminal.
//! The Rust only does it inside an app bundle.

#![allow(non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::Mutex;

use crate::ft2_audio::{audio, chSync, closeAudio, pattSync, pauseAudio, resumeAudio, setupAudio};
use crate::ft2_audioselector::{
    freeAudioDeviceSelectorBuffers, getAudioInputDeviceFromConfig, getAudioOutputDeviceFromConfig, rescanAudioDevices,
    setToDefaultAudioOutputDevice,
};
use crate::ft2_bmp::{freeBMPs, loadBMPs};
use crate::ft2_config::{
    config, loadConfigOrSetDefaults, saveConfig, BITDEPTH_16, BITDEPTH_32, BUFFSIZE_1024, BUFFSIZE_2048, BUFFSIZE_512,
    CONFIG_SHOW_ERRORS, START_IN_FULLSCR,
};
use crate::ft2_diskop::{freeDiskOp, setupDiskOp, MOD_SAVE_MODE_XM, SMP_SAVE_MODE_WAV};
use crate::ft2_events::{handleEvents, handleThreadEvents, readInput, setupCrashHandler};
use crate::ft2_help::windUpFTHelp;
use crate::ft2_hpc::{hpc_Init, hpc_ResetCounters, hpc_SetDurationInHz};
use crate::ft2_keyboard::keyb;
use crate::ft2_midi::{closeMidiInDevice, freeMidiIn, freeMidiInputDeviceList, initMidiFunc, midi};
use crate::ft2_mouse::{freeMouseCursors, mouse, OBJECT_ID_NONE};
use crate::ft2_pattern_ed::pattMark;
use crate::ft2_replayer::{calcMiscReplayerVars, closeReplayer, setupReplayer, song, NOTE_C4};
use crate::ft2_sample_ed::clearCopyBuffer;
use crate::ft2_smpfx::clearSampleUndo;
use crate::ft2_structs::{editor, ui};
use crate::ft2_video::{
    beginFPSCounter, closeVideo, endFPSCounter, enterFullscreen, flipFrame, freeSprites, handleRedrawing, setupRenderer,
    setupWindow, video, VBLANK_HZ,
};
use crate::loaders::driver::handleModuleLoadFromArg;
use crate::mixer::ft2_windowed_sinc::setupWindowedSincTables;
use crate::scopes::ft2_scopes::{initScopes, lastChInstr};
use crate::widgets::gui::setupGUI;
use crate::widgets::textboxes::freeTextBoxes;
use crate::widgets::sysreqs::showErrorMsg;

const SDL_INIT_AUDIO: u32 = 0x10;
const SDL_INIT_VIDEO: u32 = 0x20;
const SDL_DROPFILE: u32 = 0x1000;
const SDL_ENABLE: c_int = 1;
const SDL_THREAD_PRIORITY_HIGH: c_int = 2;
const CONFIG_HIDE_ERRORS: bool = false;

/// `SDL_version`
#[repr(C)]
#[derive(Default)]
struct SdlVersion {
    major: u8,
    minor: u8,
    patch: u8,
}

extern "C" {
    fn SDL_SetThreadPriority(priority: c_int) -> c_int;
    fn SDL_EnableScreenSaver();
    fn SDL_GetVersion(ver: *mut SdlVersion);
    fn SDL_SetHint(name: *const c_char, value: *const c_char) -> c_int;
    fn SDL_Init(flags: u32) -> c_int;
    fn SDL_GetError() -> *const c_char;
    fn SDL_EventState(kind: u32, state: c_int) -> u8;
    fn SDL_StopTextInput();
    fn SDL_Delay(ms: u32);
    fn SDL_Quit();
    fn srand(seed: u32);
    fn free(p: *mut c_void);
    fn setupExecutablePath() -> bool; // ft2_diskop.rs (C name)
}

#[cfg(windows)]
extern "system" {
    fn MessageBoxA(hwnd: *mut c_void, text: *const c_char, caption: *const c_char, kind: u32) -> c_int;
    fn SetProcessDPIAware() -> c_int;
}
#[cfg(windows)]
extern "C" {
    fn SDL_HasSSE() -> bool;
    fn SDL_HasSSE2() -> bool;
    fn SDL_ShowWindow(window: *mut c_void);
    fn SDL_GetNumAudioDrivers() -> c_int;
    fn SDL_GetAudioDriver(index: c_int) -> *const c_char;
    fn SDL_setenv(name: *const c_char, value: *const c_char, overwrite: c_int) -> c_int;
}

/// The SDL2 version the program was built against (from pkg-config, see build.rs).
const SDL_COMPILED_VERSION: &str = env!("FT2_SDL_VERSION");

/// The MIDI initialization thread (it can take several seconds).
static MIDI_INIT_THREAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

/// Shows an error message box.
unsafe fn errorBox(text: &str) {
    let text = CString::new(text).unwrap_or_default();
    showErrorMsg(&text);
}

/// The program: setup, the main loop, shutdown. Returns the exit code.
pub fn run(args: &[CString]) -> i32 {
    let mut argv: Vec<*mut c_char> = args.iter().map(|a| a.as_ptr() as *mut c_char).collect();
    argv.push(std::ptr::null_mut());
    unsafe { ft2_main(args.len() as i32, argv.as_mut_ptr()) }
}

unsafe fn ft2_main(argc: i32, argv: *mut *mut c_char) -> i32 {
    #[cfg(windows)]
    {
        // test for SSE/SSE2 presence very first, to make sure no SSE/SSE2 code is attempted to be ran
        const MB_ICONEXCLAMATION: u32 = 0x30;
        for (has, text) in [
            (SDL_HasSSE(), c"Your computer's processor doesn't have the SSE instruction set which is needed for this program to run. Sorry!"),
            (SDL_HasSSE2(), c"Your computer's processor doesn't have the SSE2 instruction set which is needed for this program to run. Sorry!"),
        ] {
            if !has {
                MessageBoxA(std::ptr::null_mut(), text.as_ptr(), c"Error".as_ptr(), MB_ICONEXCLAMATION);
                return 0;
            }
        }
    }

    SDL_SetThreadPriority(SDL_THREAD_PRIORITY_HIGH);
    SDL_EnableScreenSaver(); // allow screensaver to activate

    initializeVars();
    setupCrashHandler();

    // on Windows and macOS, test what version SDL2 is (against library version used in compilation)
    if cfg!(any(windows, target_os = "macos")) {
        let mut v = SdlVersion::default();
        SDL_GetVersion(&mut v);
        let loaded = format!("{}.{}.{}", v.major, v.minor, v.patch);
        if loaded != SDL_COMPILED_VERSION {
            let what = if cfg!(windows) { ("SDL2.dll", "dll") } else { ("The loaded SDL2 library", "library") };
            let text = if cfg!(windows) {
                format!(
                    "{} is not the expected version, the program will terminate.\n\nLoaded {} version: {loaded}\nRequired (compiled with) version: {SDL_COMPILED_VERSION}\n\n",
                    what.0, what.1
                )
            } else {
                format!(
                    "{} is not the expected version, the program will terminate.\n\nLoaded {} version: {loaded}\nRequired (compiled with) version: {SDL_COMPILED_VERSION}",
                    what.0, what.1
                )
            };
            errorBox(&text);
            return 0;
        }
    }

    hpc_Init();

    // ALT+F4 is used in FT2, but is "close program" in some cases...
    SDL_SetHint(c"SDL_WINDOWS_NO_CLOSE_ON_ALT_F4".as_ptr(), c"1".as_ptr());

    #[cfg(windows)]
    {
        // (the manifest in ft2-clone.rc already makes the program per-monitor
        // DPI aware, and then this does nothing; it's for builds made without
        // the resources, like the C's non-Visual Studio builds)
        SetProcessDPIAware();
        // disable problematic WASAPI SDL2 audio driver on Windows (causes clicks/pops sometimes...)
        disableWasapi();
    }

    // SDL 2.0.9 for Windows has a serious bug where you need to initialize the
    // joystick subsystem (even if you don't use it) or else weird things happen
    // like random stutters, keyboard (rarely) being reinitialized in Windows
    // and what not. Ref.: https://bugzilla.libsdl.org/show_bug.cgi?id=4391
    const SDL_INIT_JOYSTICK: u32 = 0x200;
    let joystick = if cfg!(windows) && SDL_COMPILED_VERSION == "2.0.9" { SDL_INIT_JOYSTICK } else { 0 };
    if SDL_Init(SDL_INIT_AUDIO | SDL_INIT_VIDEO | joystick) != 0 {
        errorBox(&format!("Couldn't initialize SDL:\n{}", CStr::from_ptr(SDL_GetError()).to_string_lossy()));
        return 1;
    }

    SDL_SetHint(c"SDL_MOUSE_FOCUS_CLICKTHROUGH".as_ptr(), c"1".as_ptr());
    SDL_EventState(SDL_DROPFILE, SDL_ENABLE);

    // Text input is started by default in SDL2, turn it off to remove ~2ms
    // spikes per key press. We manually start it again when a text edit box
    // is activated, and stop it when done.
    // Ref.: https://bugzilla.libsdl.org/show_bug.cgi?id=4166
    SDL_StopTextInput();

    hpc_SetDurationInHz(&mut video.vblankHpc, VBLANK_HZ as f64);

    #[cfg(target_os = "macos")]
    osxSetDirToProgramDirFromArgs(argv);

    if !setupExecutablePath() || !loadBMPs() || !setupWindowedSincTables() {
        cleanUpAndExit();
        return 1;
    }

    loadConfigOrSetDefaults(); // config must be loaded at this exact point

    if !setupWindow() || !setupRenderer() {
        // error message was shown in the functions above
        cleanUpAndExit();
        return 1;
    }

    // allow only one instance, and send arguments to it (what song to play)
    #[cfg(windows)]
    if crate::ft2_events_win32::handleSingleInstancing(argc, argv) {
        cleanUpAndExit();
        return 0; // close current instance, the main instance got a message now
    }

    if !setupDiskOp() {
        cleanUpAndExit();
        return 1;
    }

    audio.currOutputDevice = getAudioOutputDeviceFromConfig();
    audio.currInputDevice = getAudioInputDeviceFromConfig();

    if !setupAudio(CONFIG_HIDE_ERRORS) {
        // can't open the audio device: try with the default audio device
        setToDefaultAudioOutputDevice();

        if !setupAudio(CONFIG_HIDE_ERRORS) {
            // nope, try safe values (44.1kHz 16-bit @ 1024 samples)
            config.audioFreq = 44100;
            config.specialFlags &= !(BITDEPTH_32 + BUFFSIZE_512 + BUFFSIZE_2048);
            config.specialFlags |= BITDEPTH_16 + BUFFSIZE_1024;

            if !setupAudio(CONFIG_SHOW_ERRORS) {
                cleanUpAndExit(); // well, nope!
                return 1;
            }
        }
    }

    if !setupReplayer() || !setupGUI() || !initScopes() {
        cleanUpAndExit();
        return 1;
    }

    pauseAudio();
    resumeAudio();
    rescanAudioDevices();

    #[cfg(windows)]
    SDL_ShowWindow(video.window); // on Windows we show the window at this point

    if config.windowFlags & START_IN_FULLSCR != 0 {
        video.fullscreen = true;
        enterFullscreen();
    }

    // (HAS_MIDI) MIDI init can take several seconds, use thread
    match std::thread::Builder::new().name("MIDI init thread".into()).spawn(|| unsafe {
        initMidiFunc(std::ptr::null_mut());
    }) {
        Ok(h) => *MIDI_INIT_THREAD.lock().unwrap_or_else(|e| e.into_inner()) = Some(h),
        Err(_) => {
            errorBox("Couldn't create MIDI initialization thread!");
            cleanUpAndExit();
            return 1;
        }
    }

    hpc_ResetCounters(&mut video.vblankHpc); // quirk: this is needed for potential okBox() calls in handleModuleLoadFromArg()
    handleModuleLoadFromArg(argc, argv);

    editor.mainLoopOngoing = true;
    hpc_ResetCounters(&mut video.vblankHpc); // this must be the last thing we do before entering the main loop

    while std::ptr::read_volatile(&editor.programRunning) {
        beginFPSCounter();
        handleThreadEvents();
        readInput();
        handleEvents();
        handleRedrawing();
        flipFrame();
        endFPSCounter();
    }

    if config.cfg_AutoSave != 0 {
        saveConfig(CONFIG_HIDE_ERRORS);
    }

    cleanUpAndExit();
    0
}

pub(crate) unsafe fn initializeVars() {
    srand(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as u32));

    // clear common structs
    midi = std::mem::zeroed();
    video = std::mem::zeroed();
    keyb = std::mem::zeroed();
    mouse = std::mem::zeroed();
    editor = std::mem::zeroed();
    pattMark = std::mem::zeroed();
    pattSync = std::mem::zeroed();
    chSync = std::mem::zeroed();
    song = std::mem::zeroed();

    calcMiscReplayerVars();

    // used for scopes and sampling position line (sampler screen)
    for c in lastChInstr.iter_mut() {
        c.instrNum = 255;
        c.smpNum = 255;
    }

    // now set data that must be initialized to non-zero values...

    audio.locked = true; // XXX: Why..?
    audio.rescanAudioDevicesSupported = true;

    // set non-zero values

    editor.moduleSaveMode = MOD_SAVE_MODE_XM;
    editor.sampleSaveMode = SMP_SAVE_MODE_WAV;

    ui.sampleDataOrLoopDrag = -1;

    mouse.lastUsedObjectID = OBJECT_ID_NONE;

    editor.editRowSkip = 1;
    editor.srcInstr = 1;
    editor.curInstr = 1;
    editor.curOctave = 4;
    editor.smpEd_NoteNr = (1 + NOTE_C4) as u8;

    editor.ptnJumpPos = [0x00, 0x10, 0x20, 0x30];

    editor.copyMaskEnable = true;
    editor.copyMask = [1; 5];
    editor.pasteMask = [1; 5];

    editor.diskOpReadOnOpen = true;

    audio.linearPeriodsFlag = true;

    midi.enable = true; // (HAS_MIDI)

    editor.programRunning = true;
}

/// Frees everything (never call this inside the main loop).
unsafe fn cleanUpAndExit() {
    // (HAS_MIDI) we used a thread to init MIDI (as it could take several seconds)
    if let Some(h) = MIDI_INIT_THREAD.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = h.join();
    }

    std::ptr::write_volatile(&mut midi.enable, false); // stop MIDI callback from doing things
    while std::ptr::read_volatile(&midi.callbackBusy) {
        SDL_Delay(10); // wait for MIDI callback to finish
    }

    closeMidiInDevice();
    freeMidiIn();
    freeMidiInputDeviceList();

    freeAndClear(&mut midi.inputDeviceName);
    freeAndClear(&mut editor.midiConfigFileLocationU);

    closeAudio();
    closeReplayer();
    closeVideo();
    freeSprites();
    freeDiskOp();
    clearCopyBuffer();
    clearSampleUndo();
    freeAudioDeviceSelectorBuffers();
    windUpFTHelp();
    freeTextBoxes();
    freeMouseCursors();
    freeBMPs();

    freeAndClear(&mut editor.audioDevConfigFileLocationU);
    freeAndClear(&mut editor.configFileLocationU);
    freeAndClear(&mut editor.binaryPathU);

    #[cfg(windows)]
    crate::ft2_events_win32::closeSingleInstancing();

    SDL_Quit();
}

/// `free()`s a malloc'd buffer and clears the pointer.
unsafe fn freeAndClear<T>(p: &mut *mut T) {
    if !p.is_null() {
        free(*p as *mut c_void);
        *p = std::ptr::null_mut();
    }
}

/// macOS: when started from an app bundle (`X.app/Contents/MacOS/binary`),
/// sets the current directory to the bundle's folder (where FT2.CFG can be).
#[cfg(target_os = "macos")]
pub(crate) unsafe fn osxSetDirToProgramDirFromArgs(argv: *mut *mut c_char) {
    let arg0 = *argv;
    if arg0.is_null() || *arg0 as u8 != b'/' {
        return; // started from a terminal through a relative path or $PATH
    }

    let path = std::path::Path::new(std::str::from_utf8(CStr::from_ptr(arg0).to_bytes()).unwrap_or(""));
    let Some(dir) = path.parent() else { return };

    // (the C did this for every absolute path, so a plain binary started by
    // its full path from a terminal ended up three directories up)
    if !dir.ends_with("Contents/MacOS") {
        return;
    }

    let _ = std::env::set_current_dir(dir); // path to binary
    let _ = std::env::set_current_dir("../../../"); // we should now be in the directory where the config can be
}

/// Windows: disables the problematic WASAPI SDL2 audio driver (causes
/// clicks/pops sometimes...): directsound if there, else winmm.
#[cfg(windows)]
unsafe fn disableWasapi() {
    let numAudioDrivers = SDL_GetNumAudioDrivers();
    if numAudioDrivers <= 1 {
        return;
    }

    for wanted in [c"directsound", c"winmm"] {
        for i in 0..numAudioDrivers {
            let audioDriver = SDL_GetAudioDriver(i);
            if !audioDriver.is_null() && CStr::from_ptr(audioDriver) == wanted {
                SDL_setenv(c"SDL_AUDIODRIVER".as_ptr(), wanted.as_ptr(), 1);
                audio.rescanAudioDevicesSupported = false;
                return;
            }
        }
    }

    // we didn't find directsound or winmm, let's use wasapi after all...
}
