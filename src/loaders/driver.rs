//! The loader drivers (port of `ft2_module_loader.c` and
//! `ft2_sample_loader.c`): they own the loaders' temporary globals, run a
//! load on a thread (or directly, for a file passed on the command line),
//! and hand the result to the replayer and the GUI.

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs)]

use std::ffi::{c_char, c_void, CStr};
use std::ptr::{addr_of, addr_of_mut, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI8, Ordering::SeqCst};

use super::common::{loaderMsgBox, loaderSysReq, File};
use super::smp_common::okBoxThreadSafe;
use super::detect::*;
use super::{aiff, bem, brr, compressed, digi, iff, it, mod_loader, raw, s3m, stk, stm, wav, xm};
use crate::ft2_pattern_ed::{clearPattMark, resetChannelOffset, resetPlaybackTime, togglePatternEditorExtended};
use crate::ft2_audio::{lockMixerCallback, setMixerBPM, unlockMixerCallback};
use crate::ft2_mouse::{mouseAnimOff, mouseAnimOn, setMouseBusy};
use crate::ft2_replayer::*;
use crate::ft2_structs::{editor, ui, Unichar};
use crate::ft2_trim::resetTrimSizes;
use crate::savers::common::{uchdir, ufopen, ustrcpy};
use crate::scopes::ft2_scopes::refreshScopes;
use crate::widgets::gui::{hideTopScreen, showBottomScreen, showTopScreen};
use crate::widgets::scrollbars::{setScrollBarEnd, setScrollBarPos, SB_POS_ED};
use crate::widgets::sysreqs::{askUnsavedChanges, loaderMsgBoxText, loaderMsgBoxTextThreadSafe, okBox};
use crate::widgets::textboxes::exitTextEditing;

// ft2_events.h
pub const EVENT_NONE: u8 = 0;
pub const EVENT_LOADMUSIC_ARGV: u8 = 1;
pub const EVENT_LOADMUSIC_DRAGNDROP: u8 = 2;
pub const EVENT_LOADMUSIC_DISKOP: u8 = 3;

const ASK_TYPE_LOAD_SONG: u8 = 1; // ft2_sysreqs.h
const DISKOP_ITEM_MODULE: u8 = 0; // ft2_diskop.h
const MAX_SPEED: u16 = 31;
const RESTORE_SCREENS: bool = true;
const DONT_TRIGGER_CALLBACK: bool = false;
#[cfg(not(windows))]
const DIR_DELIMITER: u8 = b'/';
#[cfg(windows)]
const DIR_DELIMITER: u8 = b'\\';

extern "C" {
    fn calloc(n: usize, size: usize) -> *mut c_void;
    fn free(p: *mut c_void);
    fn fseek(f: *mut File, offset: std::ffi::c_long, whence: i32) -> i32;
    fn ftell(f: *mut File) -> std::ffi::c_long;
    fn rewind(f: *mut File);
    fn fclose(f: *mut File) -> i32;
    fn strlen(s: *const c_char) -> usize;

    // ft2_sysreqs_shim.c (variadic, so in C)

    // ft2_replayer_shim.c

    // not ported yet
    fn updateChanNums();
    fn resetWavRenderer();
    fn clearSampleUndo();
    fn updateTextBoxPointers();
    fn diskOpSetFilename(type_: u8, pathU: *mut Unichar);
    fn getFileSize(fileNameU: *mut Unichar) -> i32;
    fn sanitizeFilename(src: *const c_char);
}

// (a macro for utf8ToCp850 in the C, except on Windows)
#[cfg(not(windows))]
use crate::ft2_unicode::utf8ToCp850 as unicharToCp850;
use crate::ft2_inst_ed::{drawPiano, fileIsInstr, loadInstr, sanitizeInstrument};
use crate::ft2_sample_ed::{fixSample, freeSmpData, sanitizeSample, updateSampleEditorSample};
#[cfg(windows)]
extern "C" {
    fn unicharToCp850(src: *const Unichar, removeIllegalChars: bool) -> *mut c_char;
}

/* ----------------------------------------------------------------------- */
/*                      globals for the module loaders                     */
/* ----------------------------------------------------------------------- */

/// File extensions accepted by Disk Op. in module mode.
#[no_mangle]
pub static mut supportedModExtensions: [*const c_char; 12] = [
    c"xm".as_ptr(), c"ft".as_ptr(), c"nst".as_ptr(), c"stk".as_ptr(), c"mod".as_ptr(), c"s3m".as_ptr(),
    c"stm".as_ptr(), c"fst".as_ptr(), c"digi".as_ptr(), c"bem".as_ptr(), c"it".as_ptr(),
    c"END_OF_LIST".as_ptr(),
];

#[no_mangle]
pub static mut tmpLinearPeriodsFlag: bool = false; // (volatile in C)
#[no_mangle]
pub static mut tmpBuffer: [u8; 65536] = [0; 65536];
#[no_mangle]
pub static mut patternNumRowsTmp: [i16; MAX_PATTERNS] = [0; MAX_PATTERNS];
#[no_mangle]
pub static mut patternTmp: [*mut Note; MAX_PATTERNS] = [null_mut(); MAX_PATTERNS];
#[no_mangle]
pub static mut instrTmp: [*mut Instr; 1 + 256] = [null_mut(); 1 + 256];
#[no_mangle]
pub static mut songTmp: Song = unsafe { std::mem::zeroed() };

static musicIsLoading: AtomicBool = AtomicBool::new(false);
static moduleLoaded: AtomicBool = AtomicBool::new(false);
static moduleFailedToLoad: AtomicBool = AtomicBool::new(false);
static oldPlayMode: AtomicI8 = AtomicI8::new(0);

/* ----------------------------------------------------------------------- */
/*                      globals for the sample loaders                     */
/* ----------------------------------------------------------------------- */

/// File extensions accepted by Disk Op. in sample mode.
#[no_mangle]
pub static mut supportedSmpExtensions: [*const c_char; 14] = [
    c"iff".as_ptr(), c"raw".as_ptr(), c"wav".as_ptr(), c"snd".as_ptr(), c"smp".as_ptr(), c"sam".as_ptr(),
    c"aif".as_ptr(), c"pat".as_ptr(), c"aiff".as_ptr(), c"flac".as_ptr(), c"ogg".as_ptr(), c"mp3".as_ptr(),
    c"brr".as_ptr(), c"END_OF_LIST".as_ptr(),
];

#[no_mangle]
pub static mut loadAsInstrFlag: bool = false;
#[no_mangle]
pub static mut smpFilenameSet: bool = false;
#[no_mangle]
pub static mut smpFilename: *mut c_char = null_mut();
#[no_mangle]
pub static mut sampleSlot: u8 = 0;
#[no_mangle]
pub static mut tmpSmp: Sample = unsafe { std::mem::zeroed() };

static sampleIsLoading: AtomicBool = AtomicBool::new(false);

unsafe fn msg(f: unsafe extern "C" fn(*const c_char), text: &CStr) {
    f(text.as_ptr());
}

unsafe fn loader_msg(text: &CStr) {
    if let Some(f) = loaderMsgBox {
        msg(f, text);
    }
}

unsafe fn system_message(text: &CStr) {
    okBox(0, c"System message".as_ptr(), text.as_ptr(), None);
}

/// A UTF-8 string (command line, drag and drop) as a NUL-terminated `UNICHAR` string.
fn utf8_to_unichar(s: &[u8]) -> Vec<Unichar> {
    #[cfg(not(windows))]
    {
        s.iter().map(|&b| b as Unichar).chain(std::iter::once(0)).collect()
    }
    #[cfg(windows)]
    {
        // (MultiByteToWideChar(CP_UTF8, ...))
        String::from_utf8_lossy(s).encode_utf16().chain(std::iter::once(0)).collect()
    }
}

/// `_strnicmp(a, b, n) == 0` (ASCII)
fn eq_ignore_case(a: &[u8], b: &[u8]) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Index of the file name in a path, as the C finds it: after the last
/// delimiter, but a delimiter at index 0 is ignored ("/x.mod" stays whole).
fn filename_start(path: &[u8]) -> usize {
    match path.iter().rposition(|&c| c == DIR_DELIMITER) {
        Some(i) if i > 0 => i + 1,
        _ => 0,
    }
}

/* ----------------------------------------------------------------------- */
/*                              module loading                             */
/* ----------------------------------------------------------------------- */

unsafe fn doLoadMusic(externalThreadFlag: bool) -> bool {
    // setup message box functions
    loaderMsgBox = Some(if externalThreadFlag { loaderMsgBoxTextThreadSafe } else { loaderMsgBoxText });
    loaderSysReq = Some(if externalThreadFlag { okBoxThreadSafe } else { okBox_sysreq });

    let loaded = 'load: {
        if editor.tmpFilenameU.is_null() {
            loader_msg(c"Generic memory fault during loading!");
            break 'load false;
        }

        let f = ufopen(editor.tmpFilenameU, "rb");
        if f.is_null() {
            loader_msg(c"General I/O error during loading! Is the file in use? Does it exist?");
            break 'load false;
        }

        let format = ft2rs_detectModule(f);
        fseek(f, 0, 2);
        let filesize = ftell(f) as u32;
        rewind(f);

        let wasLoaded = match format {
            FORMAT_XM => xm::loadXM(f, filesize),
            FORMAT_S3M => s3m::loadS3M(f, filesize),
            FORMAT_STM => stm::loadSTM(f, filesize),
            FORMAT_MOD => mod_loader::loadMOD(f, filesize),
            FORMAT_POSSIBLY_STK => stk::loadSTK(f, filesize),
            FORMAT_DIGI => digi::loadDIGI(f, filesize),
            FORMAT_BEM => bem::loadBEM(f, filesize),
            FORMAT_IT => it::loadIT(f, filesize),
            _ => {
                loader_msg(c"This file is not a supported module!");
                false
            }
        };
        fclose(f);
        wasLoaded
    };

    if !loaded {
        freeTmpModule();
        moduleFailedToLoad.store(true, SeqCst);
        return false;
    }

    moduleLoaded.store(true, SeqCst);
    true
}

/// `okBox` with the `loaderSysReq` signature
extern "C" fn okBox_sysreq(
    t: i16,
    headline: *const c_char,
    text: *const c_char,
    cb: Option<extern "C" fn()>,
) -> i16 {
    unsafe { okBox(t, headline, text, cb.map(|f| std::mem::transmute::<extern "C" fn(), unsafe extern "C" fn()>(f))) }
}

unsafe fn clearTmpModule() {
    patternTmp = [null_mut(); MAX_PATTERNS];
    instrTmp = [null_mut(); 1 + 256];
    std::ptr::write_bytes(addr_of_mut!(songTmp), 0, 1);
    patternNumRowsTmp = [64; MAX_PATTERNS];
}

#[no_mangle]
pub unsafe extern "C" fn loadMusic(filenameU: *mut Unichar) {
    if musicIsLoading.load(SeqCst) || filenameU.is_null() {
        return;
    }

    mouseAnimOn();

    moduleLoaded.store(false, SeqCst);
    moduleFailedToLoad.store(false, SeqCst);

    clearTmpModule(); // clear stuff from last loading session (very important)
    ustrcpy(editor.tmpFilenameU, filenameU);

    musicIsLoading.store(true, SeqCst);

    let spawned = std::thread::Builder::new().name("mod load thread".into()).spawn(|| unsafe {
        doLoadMusic(true);
    });
    if spawned.is_err() {
        editor.loadMusicEvent = EVENT_NONE;
        musicIsLoading.store(false, SeqCst);
        system_message(c"Couldn't create thread!");
    }
}

unsafe fn loadMusicUnthreaded(filenameU: *mut Unichar) -> bool {
    if filenameU.is_null() {
        return false;
    }

    clearTmpModule(); // clear stuff from last loading session (very important)
    ustrcpy(editor.tmpFilenameU, filenameU);

    editor.loadMusicEvent = EVENT_NONE;
    doLoadMusic(false);

    if moduleLoaded.load(SeqCst) {
        setupLoadedModule();
        startPlaying(PLAYMODE_SONG, 0);
        return true;
    }

    false
}

#[no_mangle]
pub unsafe extern "C" fn allocateTmpPatt(pattNum: i32, numRows: u16) -> bool {
    let p = calloc(MAX_PATT_LEN * TRACK_WIDTH + 16, 1) as *mut Note;
    patternTmp[pattNum as usize] = p;
    if p.is_null() {
        return false;
    }

    patternNumRowsTmp[pattNum as usize] = numRows as i16;
    true
}

#[no_mangle]
pub unsafe extern "C" fn allocateTmpInstr(insNum: i32) -> bool {
    if !instrTmp[insNum as usize].is_null() {
        return false; // already allocated
    }

    let ins = calloc(1, std::mem::size_of::<Instr>()) as *mut Instr;
    if ins.is_null() {
        return false;
    }

    for s in (*ins).smp.iter_mut() {
        s.panning = 128;
        s.volume = 64;
    }

    instrTmp[insNum as usize] = ins;
    true
}

/// Called on module load error.
unsafe fn freeTmpModule() {
    // free all patterns
    for p in patternTmp.iter_mut() {
        if !p.is_null() {
            free(*p as *mut c_void);
            *p = null_mut();
        }
    }

    // free all instruments and samples (if >128 instruments, up to 128 extra
    // are fake-loaded and discarded later)
    for ins in instrTmp[1..=256].iter_mut() {
        if ins.is_null() {
            continue;
        }

        for s in (**ins).smp.iter_mut() {
            freeSmpData(s);
        }

        free(*ins as *mut c_void);
        *ins = null_mut();
    }
}

#[no_mangle]
pub unsafe extern "C" fn tmpPatternEmpty(pattNum: i32) -> bool {
    let p = patternTmp[pattNum as usize];
    if p.is_null() {
        return true;
    }

    let scanLen = patternNumRowsTmp[pattNum as usize] as i32 * TRACK_WIDTH as i32;
    if scanLen <= 0 {
        return true;
    }

    std::slice::from_raw_parts(p as *const u8, scanLen as usize).iter().all(|&b| b == 0)
}

#[no_mangle]
pub unsafe extern "C" fn clearUnusedChannels(pattPtr: *mut Note, numRows: i16, numChannels: i32) {
    if pattPtr.is_null() || numChannels >= MAX_CHANNELS as i32 {
        return;
    }

    let width = MAX_CHANNELS as i32 - numChannels;
    let mut p = pattPtr.offset(numChannels as isize);
    for _ in 0..numRows {
        std::ptr::write_bytes(p, 0, width as usize);
        p = p.add(MAX_CHANNELS);
    }
}

/// Called from the input/video thread after the module was done loading.
unsafe fn setupLoadedModule() {
    lockMixerCallback();

    freeAllInstr();
    freeAllPatterns();

    oldPlayMode.store(playMode, SeqCst);
    playMode = PLAYMODE_IDLE;
    songPlaying = false;

    crate::ft2_midi::midi.currMIDIVibDepth = 0;
    crate::ft2_midi::midi.currMIDIPitch = 0;

    editor.keyOnTab = [0; MAX_CHANNELS];

    // copy over new pattern pointers and lengths
    pattern = patternTmp;
    patternNumRows = patternNumRowsTmp;

    // copy over song struct
    std::ptr::copy_nonoverlapping(addr_of!(songTmp), addr_of_mut!(song), 1);
    fixSongName();

    // copy over new instruments (includes sample pointers)
    for i in 1..=MAX_INST {
        instr[i] = instrTmp[i];
        fixInstrAndSampleNames(i as i16);

        if !instr[i].is_null() {
            sanitizeInstrument(instr[i]);
            for s in (*instr[i]).smp.iter_mut() {
                sanitizeSample(s);
                if !s.dataPtr.is_null() {
                    fixSample(s); // prepare sample for branchless linear interpolation
                }
            }
        }
    }

    // we are the owners of the allocated memory ptrs set by the loader thread now

    // support non-even channel numbers
    if song.numChannels & 1 != 0 {
        song.numChannels += 1;
        if song.numChannels > MAX_CHANNELS as i32 {
            song.numChannels = MAX_CHANNELS as i32;
        }
    }

    song.numChannels = song.numChannels.clamp(2, MAX_CHANNELS as i32);
    song.songLength = song.songLength.clamp(1, MAX_ORDERS as u16);
    song.BPM = song.BPM.clamp(MIN_BPM as u16, MAX_BPM as u16);
    song.speed = song.speed.clamp(1, MAX_SPEED);
    song.initialSpeed = song.speed;

    if song.songLoopStart >= song.songLength {
        song.songLoopStart = 0;
    }

    song.globalVolume = 64;

    // remove overflown stuff in pattern data (FT2 doesn't do this)
    for i in 0..MAX_PATTERNS {
        if patternNumRows[i] <= 0 {
            patternNumRows[i] = 64;
        }

        if patternNumRows[i] > MAX_PATT_LEN as i16 {
            patternNumRows[i] = MAX_PATT_LEN as i16;
        }

        if pattern[i].is_null() {
            continue;
        }

        for p in std::slice::from_raw_parts_mut(pattern[i], MAX_PATT_LEN * MAX_CHANNELS) {
            if p.note > 97 {
                p.note = 0;
            }

            if p.instr > 128 {
                p.instr = 0;
            }

            if p.efx > 35 {
                p.efx = 0;
                p.efxData = 0;
            }
        }
    }

    setScrollBarEnd(SB_POS_ED, (song.songLength as u32 - 1) + 5);
    setScrollBarPos(SB_POS_ED, 0, DONT_TRIGGER_CALLBACK);

    resetChannels();
    setSongPos(0, 0, RESET_SONG_TICK);
    setMixerBPM(song.BPM as i32);

    editor.tmpPattern = editor.editPattern; // set kludge variable
    editor.BPM = song.BPM;
    editor.speed = song.speed;
    editor.tick = song.tick;
    editor.globalVolume = song.globalVolume as i16;

    setLinearPeriods(std::ptr::read_volatile(addr_of!(tmpLinearPeriodsFlag)));

    unlockMixerCallback();

    editor.currVolEnvPoint = 0;
    editor.currPanEnvPoint = 0;

    refreshScopes();
    exitTextEditing();
    updateTextBoxPointers();
    resetChannelOffset();
    updateChanNums();
    resetWavRenderer();
    clearPattMark();
    clearSampleUndo();
    resetTrimSizes();
    resetPlaybackTime();

    diskOpSetFilename(DISKOP_ITEM_MODULE, editor.tmpFilenameU);

    // redraw top part of screen
    if ui.extendedPatternEditor {
        togglePatternEditorExtended(); // exit
        togglePatternEditorExtended(); // re-enter (force redrawing)
    } else {
        // redraw top screen
        hideTopScreen();
        showTopScreen(RESTORE_SCREENS);
    }

    updateSampleEditorSample();
    showBottomScreen(); // redraw bottom screen (also redraws pattern editor)

    if ui.instEditorShown {
        drawPiano(null_mut()); // redraw piano now (since if playing = wait for next tick update)
    }

    removeSongModifiedFlag();

    moduleFailedToLoad.store(false, SeqCst);
    moduleLoaded.store(false, SeqCst);
    editor.loadMusicEvent = EVENT_NONE;
}

/// Loads the module given as the only command line argument (if any).
#[no_mangle]
pub unsafe extern "C" fn handleModuleLoadFromArg(argc: i32, argv: *mut *mut c_char) -> bool {
    // we always expect only one parameter, and that it is the module

    if argc != 2 || (*argv.add(1)).is_null() || **argv.add(1) == 0 {
        return false;
    }

    let arg = CStr::from_ptr(*argv.add(1)).to_bytes();

    #[cfg(target_os = "macos")]
    if arg.starts_with(b"-psn_") {
        return false; // OS X < 10.9 passes a -psn_x_xxxxx parameter on double-click launch
    }

    let mut filenameU = utf8_to_unichar(arg);

    // store old path, set path to where the main executable is
    let oldPath = std::env::current_dir().ok();
    uchdir(editor.binaryPathU);

    let restore = || {
        if let Some(p) = &oldPath {
            let _ = std::env::set_current_dir(p); // set old path back
        }
    };

    let filesize = getFileSize(filenameU.as_mut_ptr());
    if filesize == -1 || filesize >= 512 * 1024 * 1024 {
        // 1) >=2GB   2) >=512MB
        restore();
        system_message(c"Error: The module is too big to be loaded!");
        return false;
    }

    let result = loadMusicUnthreaded(filenameU.as_mut_ptr());
    restore();
    result
}

unsafe fn fileIsModule(pathU: *mut Unichar) -> bool {
    let f = ufopen(pathU, "rb");
    if f.is_null() {
        return false;
    }

    let modFormat = ft2rs_detectModule(f);
    fclose(f);

    /* If the module was not identified (possibly STK type),
    ** check the file extension and handle it as a module only
    ** if it starts with "mod."/"stk." or ends with ".mod"/".stk" (case insensitive).
    */
    if modFormat == FORMAT_POSSIBLY_STK {
        let path = unicharToCp850(pathU, false);
        if path.is_null() {
            return false;
        }

        let bytes = std::slice::from_raw_parts(path as *const u8, strlen(path));
        let filename = &bytes[filename_start(bytes)..];
        let n = filename.len();

        let isModule = n > 5
            && (eq_ignore_case(&filename[..4], b"mod.")
                || eq_ignore_case(&filename[..4], b"stk.")
                || eq_ignore_case(&filename[n - 4..], b".mod")
                || eq_ignore_case(&filename[n - 4..], b".stk"));

        free(path as *mut c_void);
        return isModule;
    }

    modFormat != FORMAT_UNKNOWN
}

/// Loads a file dropped on the window (or opened from the OS): an
/// instrument, a module, or else a sample.
#[no_mangle]
pub unsafe extern "C" fn loadDroppedFile(fullPathUTF8: *mut c_char) {
    if ui.sysReqShown || fullPathUTF8.is_null() {
        return;
    }

    let utf8 = CStr::from_ptr(fullPathUTF8).to_bytes();
    if utf8.is_empty() {
        return;
    }

    let mut fullPathU = utf8_to_unichar(utf8);
    let fullPathU = fullPathU.as_mut_ptr();

    let filesize = getFileSize(fullPathU);

    if filesize == -1 {
        // >2GB
        system_message(c"The file is too big and can't be loaded (over 2GB).");
        return;
    }

    if filesize >= 128 * 1024 * 1024 {
        // 128MB
        if okBox(2, c"System request".as_ptr(), c"Are you sure you want to load such a big file?".as_ptr(), None) != 1 {
            return;
        }
    }

    exitTextEditing();

    if fileIsInstr(fullPathU) {
        loadInstr(fullPathU);
    } else if fileIsModule(fullPathU) {
        if song.isModified && !askUnsavedChanges(ASK_TYPE_LOAD_SONG) {
            return;
        }

        editor.loadMusicEvent = EVENT_LOADMUSIC_DRAGNDROP;
        loadMusic(fullPathU);
    } else {
        loadSample(fullPathU, editor.curSmp, false);
    }
}

unsafe fn handleOldPlayMode() {
    let old = oldPlayMode.load(SeqCst);
    playMode = old;
    if old != PLAYMODE_IDLE && old != PLAYMODE_EDIT {
        startPlaying(old, 0);
    }

    songPlaying = playMode >= PLAYMODE_SONG;
}

/// Called from the input/video thread: finishes a load the loading thread is done with.
#[no_mangle]
pub unsafe extern "C" fn handleLoadMusicEvents() {
    if !moduleLoaded.load(SeqCst) && !moduleFailedToLoad.load(SeqCst) {
        return; // no event to handle
    }

    if moduleFailedToLoad.load(SeqCst) {
        // module failed to load from loading thread
        musicIsLoading.store(false, SeqCst);
        moduleFailedToLoad.store(false, SeqCst);
        moduleLoaded.store(false, SeqCst);
        editor.loadMusicEvent = EVENT_NONE;
        setMouseBusy(false);
        return;
    }

    // module was successfully loaded from loading thread
    match editor.loadMusicEvent {
        // module dragged and dropped *OR* user double clicked a file associated with FT2 clone
        EVENT_LOADMUSIC_DRAGNDROP => {
            setupLoadedModule();
            if editor.autoPlayOnDrop {
                startPlaying(PLAYMODE_SONG, 0);
            } else {
                handleOldPlayMode();
            }
        }

        // filename passed as an exe argument *OR* user double clicked a file associated with FT2 clone
        EVENT_LOADMUSIC_ARGV => {
            setupLoadedModule();
            startPlaying(PLAYMODE_SONG, 0);
        }

        // module filename pressed in Disk Op.
        EVENT_LOADMUSIC_DISKOP => {
            setupLoadedModule();
            handleOldPlayMode();
        }

        _ => {}
    }

    moduleLoaded.store(false, SeqCst);
    editor.loadMusicEvent = EVENT_NONE;
    musicIsLoading.store(false, SeqCst);
    mouseAnimOff();
}

/* ----------------------------------------------------------------------- */
/*                              sample loading                             */
/* ----------------------------------------------------------------------- */

unsafe fn loadSampleThread() -> bool {
    let loaded = 'load: {
        if editor.tmpFilenameU.is_null() {
            loader_msg(c"General I/O error during loading!");
            break 'load false;
        }

        let f = ufopen(editor.tmpFilenameU, "rb");
        if f.is_null() {
            loader_msg(c"General I/O error during loading! Is the file in use?");
            break 'load false;
        }

        let filenameLen = ustrlen(editor.tmpFilenameU);
        let format = ft2rs_detectSample(f, editor.tmpFilenameU, filenameLen as u32);
        fseek(f, 0, 2);
        let filesize = ftell(f) as u32;

        if filesize == 0 {
            fclose(f);
            loader_msg(c"Error loading sample: The file is empty!");
            break 'load false;
        }

        rewind(f);
        let sampleLoaded = match format {
            SMP_FORMAT_IFF => iff::loadIFF(f, filesize),
            SMP_FORMAT_WAV => wav::loadWAV(f, filesize),
            SMP_FORMAT_AIFF => aiff::loadAIFF(f, filesize),
            SMP_FORMAT_FLAC => compressed::loadFLAC(f, filesize),
            SMP_FORMAT_OGG => compressed::loadOGG(f, filesize),
            SMP_FORMAT_MP3 => compressed::loadMP3(f, filesize),
            SMP_FORMAT_BRR => brr::loadBRR(f, filesize),
            _ => raw::loadRAW(f, filesize),
        };
        fclose(f);

        if !sampleLoaded {
            break 'load false;
        }

        // sample loaded successfully!

        if !smpFilenameSet {
            // if we didn't set a custom sample name in the loader, set it to its filename
            let tmpFilename = unicharToCp850(editor.tmpFilenameU, true);
            if !tmpFilename.is_null() {
                let bytes = std::slice::from_raw_parts(tmpFilename as *const u8, strlen(tmpFilename));
                let tmpPtr = tmpFilename.add(filename_start(bytes));

                sanitizeFilename(tmpPtr);

                let name = std::slice::from_raw_parts(tmpPtr as *const u8, strlen(tmpPtr));
                for i in 0..22 {
                    tmpSmp.name[i] = name.get(i).copied().unwrap_or(0) as c_char;
                }

                free(tmpFilename as *mut c_void);
            }
        }

        fixString(tmpSmp.name.as_mut_ptr(), 21); // remove leading spaces from sample filename

        lockMixerCallback();
        if loadAsInstrFlag {
            // if loaded in instrument mode
            freeInstr(editor.curInstr as i32);
            song.instrName[editor.curInstr as usize] = [0; 23];
        }

        if instr[editor.curInstr as usize].is_null() {
            allocateInstr(editor.curInstr as i16);
        }

        if instr[editor.curInstr as usize].is_null() {
            // (the C forgot to unlock the mixer here; see C_BUGS.md)
            unlockMixerCallback();
            loader_msg(c"Not enough memory!");
            break 'load false;
        }

        let s: *mut Sample = &mut (*instr[editor.curInstr as usize]).smp[sampleSlot as usize];

        freeSample(editor.curInstr as i16, sampleSlot as i16);
        std::ptr::copy_nonoverlapping(addr_of!(tmpSmp), s, 1);

        sanitizeSample(s);

        fixSample(s); // prepares sample for branchless resampling interpolation
        fixInstrAndSampleNames(editor.curInstr as i16);

        unlockMixerCallback();

        setSongModifiedFlag();

        // when caught in main/video thread, it disables busy mouse and sets sampleIsLoading to true
        std::ptr::write_volatile(addr_of_mut!(editor.updateCurSmp), true);
        true
    };

    if !loaded {
        setMouseBusy(false);
        freeSmpData(addr_of_mut!(tmpSmp));
        sampleIsLoading.store(false, SeqCst);
    }

    loaded
}

unsafe fn ustrlen(s: *const Unichar) -> usize {
    let mut n = 0;
    while *s.add(n) != 0 {
        n += 1;
    }
    n
}

#[no_mangle]
pub unsafe extern "C" fn removeSampleIsLoadingFlag() {
    sampleIsLoading.store(false, SeqCst);
}

#[no_mangle]
pub unsafe extern "C" fn loadSample(filenameU: *mut Unichar, smpNr: u8, instrFlag: bool) -> bool {
    if sampleIsLoading.load(SeqCst) || filenameU.is_null() {
        return false;
    }

    // setup message box functions
    loaderMsgBox = Some(loaderMsgBoxTextThreadSafe);
    loaderSysReq = Some(okBoxThreadSafe);

    if editor.curInstr == 0 {
        // (the C showed this through the thread-safe box, which waits for the
        // main loop: called from the main loop, that hung; see C_BUGS.md)
        msg(loaderMsgBoxText, c"The zero-instrument cannot hold instrument data!");
        return false;
    }

    sampleSlot = smpNr;
    loadAsInstrFlag = instrFlag;
    sampleIsLoading.store(true, SeqCst);
    smpFilenameSet = false;

    std::ptr::write_bytes(addr_of_mut!(tmpSmp), 0, 1);
    ustrcpy(editor.tmpFilenameU, filenameU);

    mouseAnimOn();
    let spawned = std::thread::Builder::new().name("sample load thread".into()).spawn(|| unsafe {
        loadSampleThread();
    });
    if spawned.is_err() {
        sampleIsLoading.store(false, SeqCst);
        msg(loaderMsgBoxText, c"Couldn't create thread!"); // (same hang as above in the C)
        return false;
    }

    true
}

/* Sample normalization. The C was built with -ffast-math, which made its
** results depend on how the compiler vectorized the loops: blocks of samples
** got the gain as K/peak, others as (1/peak)*K, a few ulp apart (so a 16-bit
** result can be off by one now and then). This computes K/peak for all of
** them, as written. In the differential tests the C versions are used
** instead, so the loaders stay comparable bit for bit (see C_BUGS.md).
*/

#[cfg(all(test, ft2_ref_loaders))]
pub(crate) static mut TEST_RUST_NORMALIZE: bool = false;

#[cfg(all(test, ft2_ref_loaders))]
extern "C" {
    fn ref_normalizeSigned32Bit(d: *mut i32, n: u32);
    fn ref_normalize32BitFloatToSigned16Bit(d: *mut f32, n: u32);
    fn ref_normalize64BitFloatToSigned16Bit(d: *mut f64, n: u32);
}

#[no_mangle]
pub unsafe extern "C" fn normalizeSigned32Bit(sampleData: *mut i32, sampleLength: u32) {
    #[cfg(all(test, ft2_ref_loaders))]
    if !TEST_RUST_NORMALIZE {
        return ref_normalizeSigned32Bit(sampleData, sampleLength);
    }

    let d = std::slice::from_raw_parts_mut(sampleData, sampleLength as usize);

    let sampleVolPeak = d.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    if sampleVolPeak == 0 {
        return;
    }

    let dGain = i32::MAX as f64 / sampleVolPeak as f64;
    for s in d {
        *s = (*s as f64 * dGain) as i32;
    }
}

#[no_mangle]
pub unsafe extern "C" fn normalize32BitFloatToSigned16Bit(fSampleData: *mut f32, sampleLength: u32) {
    #[cfg(all(test, ft2_ref_loaders))]
    if !TEST_RUST_NORMALIZE {
        return ref_normalize32BitFloatToSigned16Bit(fSampleData, sampleLength);
    }

    let d = std::slice::from_raw_parts_mut(fSampleData, sampleLength as usize);

    let mut fSampleVolPeak = 0.0f32;
    for s in d.iter() {
        let fSample = s.abs();
        if fSampleVolPeak < fSample {
            fSampleVolPeak = fSample;
        }
    }

    if fSampleVolPeak <= 0.0 {
        return;
    }

    let fGain = i16::MAX as f32 / fSampleVolPeak;
    for s in d {
        *s *= fGain;
    }
}

#[no_mangle]
pub unsafe extern "C" fn normalize64BitFloatToSigned16Bit(dSampleData: *mut f64, sampleLength: u32) {
    #[cfg(all(test, ft2_ref_loaders))]
    if !TEST_RUST_NORMALIZE {
        return ref_normalize64BitFloatToSigned16Bit(dSampleData, sampleLength);
    }

    let d = std::slice::from_raw_parts_mut(dSampleData, sampleLength as usize);

    let mut dSampleVolPeak = 0.0f64;
    for s in d.iter() {
        let dSample = s.abs();
        if dSampleVolPeak < dSample {
            dSampleVolPeak = dSample;
        }
    }

    if dSampleVolPeak <= 0.0 {
        return;
    }

    let dGain = i16::MAX as f64 / dSampleVolPeak;
    for s in d {
        *s *= dGain;
    }
}
