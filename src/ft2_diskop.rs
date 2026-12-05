//! Disk Op. (port of `ft2_diskop.c`): the file requester screen. Directory
//! listing (read on a thread, filtered and sorted), loading/saving through
//! the loaders and savers, delete/rename/make dir, the per-item paths and
//! file names, and helpers other modules use (file sizes, file name
//! extensions, the window title's song file name).

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::{addr_of, addr_of_mut, null_mut};

use crate::ft2_pattern_ed::{exitPatternEditorExtended, loadPattern, loadTrack, savePattern, saveTrack};
use crate::ft2_config::config;
use crate::ft2_draw::{
    charOut, clearRect, drawFramework, fillRect, textOut, textOutClipX, textOutShadow, textWidth, FONT1_CHAR_H, FONT1_CHAR_W,
    FRAMEWORK_TYPE1, PAL_DESKTOP, PAL_DSKTOP2, PAL_FORGRND,
};
use crate::ft2_mouse::{mouse, mouseAnimOn, setMouseBusy, setMouseMode, MOUSE_MODE_DELETE, MOUSE_MODE_NORMAL, MOUSE_MODE_RENAME, OBJECT_DISKOPLIST};
use crate::ft2_replayer::song;
use crate::ft2_structs::{editor, ui, Unichar};
use crate::ft2_video::updateWindowTitle;
use crate::loaders::driver::{loadMusic, loadSample, supportedModExtensions, supportedSmpExtensions, EVENT_LOADMUSIC_DISKOP};
use crate::savers::module::saveMusic;
use crate::savers::sample::saveSample;
use crate::widgets::checkboxes::{hideCheckBox, showCheckBox};
use crate::widgets::gui::{hideTopScreen, showTopRightMainScreen, showTopScreen, FRAMEWORK_TYPE2};
use crate::widgets::pushbuttons::{hidePushButton, showPushButton};
use crate::widgets::radiobuttons::{
    checkRadioButton, hideRadioButtonGroup, radioButtons, showRadioButtonGroup, uncheckRadioButtonGroup, RADIOBUTTON_CHECKED,
};
use crate::widgets::scrollbars::{scrollBarScrollDown, scrollBarScrollUp, setScrollBarEnd, setScrollBarPos, DISKOP_ENTRY_NUM, SB_DISKOP_LIST};
use crate::widgets::sysreqs::{inputBox, okBox, okBoxThreadSafe};
use crate::widgets::textboxes::{drawTextBox, hideTextBox, showTextBox, textBoxes, TB_DISKOP_FILENAME};

pub const DISKOP_ITEM_MODULE: u8 = 0;
pub const DISKOP_ITEM_INSTR: u8 = 1;
pub const DISKOP_ITEM_SAMPLE: u8 = 2;
pub const DISKOP_ITEM_PATTERN: u8 = 3;
pub const DISKOP_ITEM_TRACK: u8 = 4;

pub const MOD_SAVE_MODE_MOD: u8 = 0;
pub const MOD_SAVE_MODE_XM: u8 = 1;
pub const MOD_SAVE_MODE_WAV: u8 = 2;
pub const SMP_SAVE_MODE_RAW: u8 = 0;
pub const SMP_SAVE_MODE_IFF: u8 = 1;
pub const SMP_SAVE_MODE_WAV: u8 = 2;

/// Widget IDs (ft2_pushbuttons.h, ft2_radiobuttons.h, ft2_checkboxes.h)
pub mod ids {
    pub const CB_DISKOP_SHOW_ALL: u16 = 68;
    pub const PB_DISKOP_SAVE: u16 = 262;
    pub const PB_DISKOP_DELETE: u16 = 263;
    pub const PB_DISKOP_RENAME: u16 = 264;
    pub const PB_DISKOP_MAKEDIR: u16 = 265;
    pub const PB_DISKOP_REFRESH: u16 = 266;
    pub const PB_DISKOP_SET_PATH: u16 = 267;
    pub const PB_DISKOP_EXIT: u16 = 268;
    pub const PB_DISKOP_ROOT: u16 = 269;
    pub const PB_DISKOP_PARENT: u16 = 270;
    pub const PB_DISKOP_LIST_UP: u16 = 271 + crate::widgets::pushbuttons::PB_DRIVE_SHIFT;
    pub const PB_DISKOP_LIST_DOWN: u16 = 272 + crate::widgets::pushbuttons::PB_DRIVE_SHIFT;
    pub const RB_DISKOP_MODULE: u16 = 85;
    pub const RB_DISKOP_INSTR: u16 = 86;
    pub const RB_DISKOP_SAMPLE: u16 = 87;
    pub const RB_DISKOP_PATTERN: u16 = 88;
    pub const RB_DISKOP_TRACK: u16 = 89;
    pub const RB_DISKOP_MOD_SAVEAS_MOD: u16 = 90;
    pub const RB_DISKOP_MOD_SAVEAS_XM: u16 = 91;
    pub const RB_DISKOP_MOD_SAVEAS_WAV: u16 = 92;
    pub const RB_DISKOP_INS_SAVEAS_XI: u16 = 93;
    pub const RB_DISKOP_SMP_SAVEAS_RAW: u16 = 94;
    pub const RB_DISKOP_SMP_SAVEAS_IFF: u16 = 95;
    pub const RB_DISKOP_SMP_SAVEAS_WAV: u16 = 96;
    pub const RB_DISKOP_PAT_SAVEAS_XP: u16 = 97;
    pub const RB_DISKOP_TRK_SAVEAS_XT: u16 = 98;
    pub const RB_GROUP_DISKOP_ITEM: u16 = 124;
    pub const RB_GROUP_DISKOP_MOD_SAVEAS: u16 = 125;
    pub const RB_GROUP_DISKOP_INS_SAVEAS: u16 = 126;
    pub const RB_GROUP_DISKOP_SMP_SAVEAS: u16 = 127;
    pub const RB_GROUP_DISKOP_PAT_SAVEAS: u16 = 128;
    pub const RB_GROUP_DISKOP_TRK_SAVEAS: u16 = 129;
}
use ids::*;

const FILENAME_TEXT_X: u16 = 170;
const FILESIZE_TEXT_X: u16 = 295;
pub const PAL_BLCKTXT: u8 = 3;
const PAL_PATTEXT: u8 = crate::widgets::PAL_PATTEXT;
const DONT_TRIGGER_CALLBACK: bool = false;
const RESTORE_SCREENS: bool = true;
const SAVE_NORMAL: bool = false;

#[cfg(not(windows))]
const DIR_DELIMITER: u8 = b'/';
#[cfg(windows)]
const DIR_DELIMITER: u8 = b'\\';

// "look for file" flags
const LFF_DONE: i8 = 0;
const LFF_SKIP: i8 = 1;
const LFF_OK: i8 = 2;

/// `PATH_MAX` (limits.h; `MAX_PATH` on Windows)
#[cfg(unix)]
pub const PATH_MAX: usize = libc::PATH_MAX as usize;
#[cfg(windows)]
pub const PATH_MAX: usize = 260;

extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(p: *mut c_void);
    fn strlen(s: *const c_char) -> usize;

    // not ported yet
    fn showWavRenderer();
}

use crate::ft2_unicode::cp850ToUtf8;
#[cfg(not(windows))]
use crate::ft2_unicode::utf8ToCp850 as unicharToCp850;
use crate::ft2_inst_ed::{loadInstr, saveInstr};
use crate::widgets::sysreqs::showErrorMsg;
#[cfg(windows)]
extern "C" {
    fn unicharToCp850(src: *const Unichar, removeIllegalChars: bool) -> *mut c_char;
    pub(crate) fn cp850ToUnichar(src: *const c_char) -> *mut Unichar;
}
/// `cp850ToUnichar()` (a macro for cp850ToUtf8 in the C, except on Windows)
#[cfg(not(windows))]
pub(crate) unsafe fn cp850ToUnichar(src: *const c_char) -> *mut Unichar {
    cp850ToUtf8(src)
}

/// One directory entry.
struct DirRec {
    nameU: Vec<Unichar>, // (NUL-terminated)
    isDir: bool,
    filesize: i32,
}

/* ----------------------------------------------------------------------- */
/*                                  STATE                                  */
/* ----------------------------------------------------------------------- */

static mut FReq_SysReqText: [c_char; 256] = [0; 256];
static mut FReq_FileName: *mut c_char = null_mut();
static mut FReq_NameTemp: *mut c_char = null_mut();
static mut modTmpFName: *mut c_char = null_mut();
static mut insTmpFName: *mut c_char = null_mut();
static mut smpTmpFName: *mut c_char = null_mut();
static mut patTmpFName: *mut c_char = null_mut();
static mut trkTmpFName: *mut c_char = null_mut();
static mut modTmpFNameUTF8: *mut c_char = null_mut(); // for window title
static mut FReq_Item: u8 = 0;
static mut FReq_ShowAllFiles: bool = false;
static mut insPathSet: bool = false;
static mut smpPathSet: bool = false;
static mut patPathSet: bool = false;
static mut trkPathSet: bool = false;
static mut firstTimeOpeningDiskOp: bool = true;
static mut FReq_EntrySelected: i32 = -1;
static mut FReq_DirPos: i32 = 0;
static mut lastMouseY: i32 = 0;
static mut FReq_CurPathU: *mut Unichar = null_mut();
static mut FReq_ModCurPathU: *mut Unichar = null_mut();
static mut FReq_InsCurPathU: *mut Unichar = null_mut();
static mut FReq_SmpCurPathU: *mut Unichar = null_mut();
static mut FReq_PatCurPathU: *mut Unichar = null_mut();
static mut FReq_TrkCurPathU: *mut Unichar = null_mut();
/// The directory listing (written by the reading thread, read once
/// `editor.diskOpReadDone` is set; `FReq_FileCount` is its length).
static mut FReq_Buffer: Vec<DirRec> = Vec::new();

#[inline]
unsafe fn FReq_FileCount() -> i32 {
    FReq_Buffer.len() as i32
}

#[inline]
unsafe fn path_max() -> usize {
    PATH_MAX
}

/* ----------------------------------------------------------------------- */
/*                        UNICHAR strings and paths                        */
/* ----------------------------------------------------------------------- */

unsafe fn ustrlen(s: *const Unichar) -> usize {
    let mut n = 0;
    while *s.add(n) != 0 {
        n += 1;
    }
    n
}

unsafe fn ustr<'a>(s: *const Unichar) -> &'a [Unichar] {
    std::slice::from_raw_parts(s, ustrlen(s))
}

/// `UNICHAR_STRCPY`
unsafe fn ustrcpy(dst: *mut Unichar, src: &[Unichar]) {
    std::ptr::copy_nonoverlapping(src.as_ptr(), dst, src.len());
    *dst.add(src.len()) = 0;
}

/// A UNICHAR string as an OS path.
fn upath(s: &[Unichar]) -> std::path::PathBuf {
    #[cfg(not(windows))]
    {
        use std::os::unix::ffi::OsStrExt;
        let b: Vec<u8> = s.iter().map(|&c| c as u8).collect();
        std::ffi::OsStr::from_bytes(&b).into()
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        std::ffi::OsString::from_wide(s).into()
    }
}

/// An OS path as UNICHARs (no terminator).
fn path_units(p: &std::path::Path) -> Vec<Unichar> {
    #[cfg(not(windows))]
    {
        use std::os::unix::ffi::OsStrExt;
        p.as_os_str().as_bytes().iter().map(|&b| b as Unichar).collect()
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        p.as_os_str().encode_wide().collect()
    }
}

/// `UNICHAR_CHDIR(path) == 0`
unsafe fn uchdir(s: *const Unichar) -> bool {
    chdir_units(ustr(s))
}

/// Changes the current directory. (Windows: `_wchdir`, like the C, which also
/// keeps the per-drive current directories that "D:" goes back to.)
fn chdir_units(u: &[Unichar]) -> bool {
    #[cfg(not(windows))]
    {
        std::env::set_current_dir(upath(u)).is_ok()
    }
    #[cfg(windows)]
    {
        extern "C" {
            fn _wchdir(dir: *const u16) -> i32;
        }
        let z: Vec<u16> = u.iter().copied().chain(std::iter::once(0)).collect();
        unsafe { _wchdir(z.as_ptr()) == 0 }
    }
}

/// `UNICHAR_GETCWD(buf, PATH_MAX)`: leaves `buf` alone if it fails.
unsafe fn ugetcwd(buf: *mut Unichar) {
    if let Ok(p) = std::env::current_dir() {
        let u = path_units(&p);
        if u.len() < path_max() {
            ustrcpy(buf, &u);
        }
    }
}

unsafe fn malloc_str(n: usize) -> *mut c_char {
    malloc(n) as *mut c_char
}

unsafe fn cstr<'a>(s: *const c_char) -> &'a [u8] {
    CStr::from_ptr(s).to_bytes()
}

/// `strcpy(dst, src)` from bytes
unsafe fn set_cstr(dst: *mut c_char, src: &[u8]) {
    std::ptr::copy_nonoverlapping(src.as_ptr() as *const c_char, dst, src.len());
    *dst.add(src.len()) = 0;
}

/// `_stricmp(a, b)` (ASCII case folding, as unsigned bytes)
fn stricmp(a: &[u8], b: &[u8]) -> i32 {
    let n = a.len().min(b.len());
    for i in 0..n {
        let (x, y) = (a[i].to_ascii_lowercase() as i32, b[i].to_ascii_lowercase() as i32);
        if x != y {
            return x - y;
        }
    }
    a.len() as i32 - b.len() as i32
}

unsafe fn message(text: &CStr) {
    okBox(0, c"System message".as_ptr(), text.as_ptr(), None);
}

/* ----------------------------------------------------------------------- */
/*                                 HELPERS                                 */
/* ----------------------------------------------------------------------- */

#[no_mangle]
pub unsafe extern "C" fn setupExecutablePath() -> bool {
    editor.binaryPathU = malloc((path_max() + 1) * std::mem::size_of::<Unichar>()) as *mut Unichar;
    if editor.binaryPathU.is_null() {
        showErrorMsg(c"Not enough memory!");
        return false;
    }

    *editor.binaryPathU = 0;
    ugetcwd(editor.binaryPathU);
    true
}

/// File size, 0 if it can't be read, or -1 if over 2GB.
#[no_mangle]
pub unsafe extern "C" fn getFileSize(fileNameU: *mut Unichar) -> i32 {
    let Ok(m) = std::fs::metadata(upath(ustr(fileNameU))) else { return 0 };
    let fSize = m.len() as i64;
    if fSize > i32::MAX as i64 {
        -1 // -1 = ">2GB" flag
    } else {
        fSize.max(0) as i32
    }
}

#[no_mangle]
pub unsafe extern "C" fn getDiskOpItem() -> u8 {
    FReq_Item
}

/// The song's file name in UTF-8, for the window title.
#[no_mangle]
pub unsafe extern "C" fn getCurrSongFilename() -> *mut c_char {
    modTmpFNameUTF8
}

#[no_mangle]
pub unsafe extern "C" fn getDiskOpFilename() -> *mut c_char {
    FReq_FileName
}

#[no_mangle]
pub unsafe extern "C" fn getDiskOpCurPath() -> *const Unichar {
    FReq_CurPathU
}

#[no_mangle]
pub unsafe extern "C" fn getDiskOpModPath() -> *const Unichar {
    FReq_ModCurPathU
}

#[no_mangle]
pub unsafe extern "C" fn getDiskOpSmpPath() -> *const Unichar {
    FReq_SmpCurPathU
}

#[no_mangle]
pub unsafe extern "C" fn updateCurrSongFilename() {
    if !modTmpFNameUTF8.is_null() {
        free(modTmpFNameUTF8 as *mut c_void);
        modTmpFNameUTF8 = null_mut();
    }

    if modTmpFName.is_null() {
        return;
    }

    modTmpFNameUTF8 = cp850ToUtf8(modTmpFName);
}

/// The configured default path for an item (at most 80 characters).
unsafe fn setup_initial_path(dst: *mut Unichar, src: *const [c_char; 80]) -> bool {
    let src = &*src;
    if src[0] == 0 {
        return false;
    }

    #[cfg(not(windows))]
    {
        // strncpy(dst, src, 80); dst[80] = 0
        let n = src.iter().position(|&c| c == 0).unwrap_or(80);
        std::ptr::copy_nonoverlapping(src.as_ptr(), dst, n);
        std::ptr::write_bytes(dst.add(n), 0, 81 - n);
    }
    #[cfg(windows)]
    {
        // MultiByteToWideChar(CP_ACP, ...): the ANSI code page, like the C
        extern "system" {
            fn MultiByteToWideChar(cp: u32, flags: u32, src: *const c_char, srcLen: i32, dst: *mut u16, dstLen: i32) -> i32;
        }
        const CP_ACP: u32 = 0;
        let n = src.iter().position(|&c| c == 0).unwrap_or(80);
        let written = MultiByteToWideChar(CP_ACP, 1 /* MB_PRECOMPOSED */, src.as_ptr(), n as i32, dst, 80).clamp(0, 80);
        *dst.add(written as usize) = 0;
        *dst.add(80) = 0;
    }
    true
}

unsafe fn setupInitialPaths() {
    // the UNICHAR paths are already zeroed out
    setup_initial_path(FReq_ModCurPathU, addr_of!(config.modulesPath));
    insPathSet |= setup_initial_path(FReq_InsCurPathU, addr_of!(config.instrPath));
    smpPathSet |= setup_initial_path(FReq_SmpCurPathU, addr_of!(config.samplesPath));
    patPathSet |= setup_initial_path(FReq_PatCurPathU, addr_of!(config.patternsPath));
    trkPathSet |= setup_initial_path(FReq_TrkCurPathU, addr_of!(config.tracksPath));
}

unsafe fn freeDirRecBuffer() {
    FReq_Buffer = Vec::new();
}

unsafe fn free_and_null<T>(p: &mut *mut T) {
    if !p.is_null() {
        free(*p as *mut c_void);
        *p = null_mut();
    }
}

#[no_mangle]
pub unsafe extern "C" fn freeDiskOp() {
    free_and_null(&mut editor.tmpFilenameU);
    free_and_null(&mut editor.tmpInstrFilenameU);
    free_and_null(&mut modTmpFName);
    free_and_null(&mut insTmpFName);
    free_and_null(&mut smpTmpFName);
    free_and_null(&mut patTmpFName);
    free_and_null(&mut trkTmpFName);
    free_and_null(&mut FReq_NameTemp);
    free_and_null(&mut FReq_ModCurPathU);
    free_and_null(&mut FReq_InsCurPathU);
    free_and_null(&mut FReq_SmpCurPathU);
    free_and_null(&mut FReq_PatCurPathU);
    free_and_null(&mut FReq_TrkCurPathU);
    free_and_null(&mut modTmpFNameUTF8);

    freeDirRecBuffer();
}

#[no_mangle]
pub unsafe extern "C" fn resetDiskOpModuleFilename() {
    set_cstr(modTmpFName, b"untitled.xm");
    updateCurrSongFilename(); // for window title
    updateWindowTitle(true);
}

#[no_mangle]
pub unsafe extern "C" fn setupDiskOp() -> bool {
    let n = path_max() + 1;
    modTmpFName = malloc_str(n);
    insTmpFName = malloc_str(n);
    smpTmpFName = malloc_str(n);
    patTmpFName = malloc_str(n);
    trkTmpFName = malloc_str(n);
    FReq_NameTemp = malloc_str(n);
    let un = n * std::mem::size_of::<Unichar>();
    FReq_ModCurPathU = malloc(un) as *mut Unichar;
    FReq_InsCurPathU = malloc(un) as *mut Unichar;
    FReq_SmpCurPathU = malloc(un) as *mut Unichar;
    FReq_PatCurPathU = malloc(un) as *mut Unichar;
    FReq_TrkCurPathU = malloc(un) as *mut Unichar;

    if modTmpFName.is_null()
        || insTmpFName.is_null()
        || smpTmpFName.is_null()
        || patTmpFName.is_null()
        || trkTmpFName.is_null()
        || FReq_NameTemp.is_null()
        || FReq_ModCurPathU.is_null()
        || FReq_InsCurPathU.is_null()
        || FReq_SmpCurPathU.is_null()
        || FReq_PatCurPathU.is_null()
        || FReq_TrkCurPathU.is_null()
    {
        // allocated memory is free'd lateron
        showErrorMsg(c"Not enough memory!");
        return false;
    }

    // clear first entry of strings
    *insTmpFName = 0;
    *smpTmpFName = 0;
    *patTmpFName = 0;
    *trkTmpFName = 0;
    *FReq_NameTemp = 0;
    *FReq_ModCurPathU = 0;
    *FReq_InsCurPathU = 0;
    *FReq_SmpCurPathU = 0;
    *FReq_PatCurPathU = 0;
    *FReq_TrkCurPathU = 0;

    resetDiskOpModuleFilename();
    set_cstr(insTmpFName, b"untitled.xi");
    set_cstr(smpTmpFName, b"untitled.wav");
    set_cstr(patTmpFName, b"untitled.xp");
    set_cstr(trkTmpFName, b"untitled.xt");

    setupInitialPaths();
    setDiskOpItem(0);

    true
}

/// Byte offset of the file extension (the last '.', not at index 0), or -1.
#[no_mangle]
pub unsafe extern "C" fn getExtOffset(s: *mut c_char, stringLen: i32) -> i32 {
    if s.is_null() || stringLen < 1 {
        return -1;
    }

    for i in (1..stringLen).rev() {
        if *s.add(i as usize) == b'.' as c_char {
            return i;
        }
    }

    -1
}

unsafe fn removeQuestionmarksFromString(s: *mut c_char) {
    if s.is_null() || *s == 0 {
        return;
    }

    let len = strlen(s);
    for i in 0..len {
        if *s.add(i) == b'?' as c_char {
            *s.add(i) = b' ' as c_char;
        }
    }
}

/* ----------------------------------------------------------------------- */
/*                            FILE OPERATIONS                              */
/* ----------------------------------------------------------------------- */

/// Does the file (CP850 name, relative to the current directory) exist?
#[no_mangle]
pub unsafe extern "C" fn fileExistsAnsi(str: *mut c_char) -> bool {
    let strU = cp850ToUnichar(str);
    if strU.is_null() {
        return false;
    }

    let path = upath(ustr(strU));
    free(strU as *mut c_void);

    #[cfg(not(windows))]
    {
        // access(F_OK)
        let c = CString::new(path_units(&path).iter().map(|&b| b as u8).collect::<Vec<u8>>()).unwrap_or_default();
        libc::access(c.as_ptr(), libc::F_OK) != -1
    }
    #[cfg(windows)]
    {
        path.exists() // (PathFileExistsW)
    }
}

/// Deletes a directory and everything in it. Windows: SHFileOperationW, like
/// the C (with the double NUL its list of names needs: the C passed a single
/// one).
#[cfg(windows)]
unsafe fn deleteDirRecursive(strU: &[Unichar]) -> bool {
    #[cfg_attr(target_pointer_width = "32", repr(C, packed))] // (shellapi.h: pshpack1 on 32-bit)
    #[cfg_attr(target_pointer_width = "64", repr(C))]
    struct ShFileOpStructW {
        hwnd: *mut c_void,
        wFunc: u32,
        pFrom: *const u16,
        pTo: *const u16,
        fFlags: u16,
        fAnyOperationsAborted: i32,
        hNameMappings: *mut c_void,
        lpszProgressTitle: *const u16,
    }
    extern "system" {
        fn SHFileOperationW(op: *mut ShFileOpStructW) -> i32;
    }
    const FO_DELETE: u32 = 3;
    const FOF_SILENT: u16 = 0x0004;
    const FOF_NOCONFIRMATION: u16 = 0x0010;
    const FOF_NOERRORUI: u16 = 0x0400;

    let from: Vec<u16> = strU.iter().copied().chain([0, 0]).collect();
    let mut op = ShFileOpStructW {
        hwnd: null_mut(),
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: FOF_SILENT | FOF_NOERRORUI | FOF_NOCONFIRMATION,
        fAnyOperationsAborted: 0,
        hNameMappings: null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };
    SHFileOperationW(&mut op) == 0
}

/// Deletes a directory and everything in it, like the C's fts walk (no
/// following symlinks, not crossing into other file systems). Keeps going
/// after errors; false if anything couldn't be removed.
#[cfg(not(windows))]
unsafe fn deleteDirRecursive(strU: &[Unichar]) -> bool {
    fn walk(p: &std::path::Path, dev: Option<u64>) -> bool {
        let Ok(m) = std::fs::symlink_metadata(p) else { return false };
        if !m.is_dir() {
            return std::fs::remove_file(p).is_ok();
        }

        let mut ok = true;
        #[cfg(unix)]
        let sameDev = {
            use std::os::unix::fs::MetadataExt;
            dev.is_none_or(|d| d == m.dev())
        };
        #[cfg(not(unix))]
        let sameDev = dev.is_none();
        if sameDev {
            #[cfg(unix)]
            let d = {
                use std::os::unix::fs::MetadataExt;
                Some(m.dev())
            };
            #[cfg(not(unix))]
            let d = None;
            match std::fs::read_dir(p) {
                Ok(entries) => {
                    for e in entries {
                        match e {
                            Ok(e) => ok &= walk(&e.path(), d),
                            Err(_) => ok = false,
                        }
                    }
                }
                Err(_) => ok = false,
            }
        }
        std::fs::remove_dir(p).is_ok() && ok
    }

    walk(&upath(strU), None)
}

/// Makes a directory (CP850 name).
unsafe fn makeDirAnsi(str: *mut c_char) -> bool {
    let strU = cp850ToUnichar(str);
    if strU.is_null() {
        return false;
    }

    // (the C created it from the CP850 bytes instead of the converted name)
    let path = upath(ustr(strU));
    free(strU as *mut c_void);

    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o775); // S_IRWXU | S_IRWXG | S_IROTH | S_IXOTH
    }
    b.create(path).is_ok()
}

/// Renames a file or directory (new name in CP850).
unsafe fn renameAnsi(oldNameU: &[Unichar], newName: *mut c_char) -> bool {
    let newNameU = cp850ToUnichar(newName);
    if newNameU.is_null() {
        return false;
    }

    #[cfg(not(windows))]
    let ok = std::fs::rename(upath(oldNameU), upath(ustr(newNameU))).is_ok();
    #[cfg(windows)]
    let ok = {
        // _wrename, like the C: it fails if the new name exists (std's
        // rename would replace that file)
        extern "C" {
            fn _wrename(old: *const u16, new: *const u16) -> i32;
        }
        let old: Vec<u16> = oldNameU.iter().copied().chain(std::iter::once(0)).collect();
        _wrename(old.as_ptr(), newNameU) == 0
    };
    free(newNameU as *mut c_void);
    ok
}

#[cfg(windows)]
mod drives {
    use super::*;

    extern "system" {
        fn GetLogicalDrives() -> u32;
    }
    extern "C" {
        fn _chdir(dir: *const c_char) -> i32;
    }

    pub const DISKOP_MAX_DRIVE_BUTTONS: u16 = 8;

    static mut logicalDriveNames: [[c_char; 3]; 26] = {
        let mut n = [[0 as c_char; 3]; 26];
        let mut i = 0;
        while i < 26 {
            n[i][0] = (b'A' + i as u8) as c_char;
            n[i][1] = b':' as c_char;
            i += 1;
        }
        n
    };
    static mut numLogicalDrives: u32 = 0;
    static mut driveIndexes: [u32; DISKOP_MAX_DRIVE_BUTTONS as usize] = [0; DISKOP_MAX_DRIVE_BUTTONS as usize];

    /// (PB_DISKOP_DRIVE1: right after PB_DISKOP_PARENT on Windows)
    pub unsafe fn pb_drive1() -> u16 {
        super::ids::PB_DISKOP_PARENT + 1
    }

    pub unsafe fn setupDiskOpDrives() {
        fillRect(134, 29, 31, 111, PAL_DESKTOP);
        numLogicalDrives = 0;

        // get number of drives and drive names
        let drivesBitmask = GetLogicalDrives();
        for i in 0..32 {
            if drivesBitmask & (1 << i) != 0 {
                driveIndexes[numLogicalDrives as usize] = i;
                numLogicalDrives += 1;
                if numLogicalDrives == DISKOP_MAX_DRIVE_BUTTONS as u32 {
                    break;
                }
            }
        }

        // hide all buttons
        for i in 0..DISKOP_MAX_DRIVE_BUTTONS {
            hidePushButton(pb_drive1() + i);
        }

        // set button names and show buttons
        for i in 0..numLogicalDrives as u16 {
            let pb = &mut crate::widgets::pushbuttons::pushButtons[(pb_drive1() + i) as usize];
            pb.caption = logicalDriveNames[driveIndexes[i as usize] as usize].as_mut_ptr();
            showPushButton(pb_drive1() + i);
        }
    }

    pub unsafe fn openDrive(n: usize) {
        let str = logicalDriveNames[driveIndexes[n] as usize].as_ptr();

        if mouse.mode == MOUSE_MODE_DELETE {
            okBox(0, c"System message".as_ptr(), c"Drive deletion is not implemented!".as_ptr(), None);
            return;
        }

        if *str == 0 {
            message(c"Couldn't open drive!");
            return;
        }

        if _chdir(str) != 0 {
            message(c"Couldn't open drive! Please make sure there's a disk in it.");
        } else {
            editor.diskOpReadDir = true;
        }
    }
}

#[cfg(windows)]
macro_rules! drive_buttons {
    ($($name:ident = $n:expr),*) => {
        $(
            #[no_mangle]
            pub unsafe extern "C" fn $name() {
                drives::openDrive($n);
            }
        )*
    };
}
#[cfg(windows)]
drive_buttons!(
    pbDiskOpDrive1 = 0, pbDiskOpDrive2 = 1, pbDiskOpDrive3 = 2, pbDiskOpDrive4 = 3, pbDiskOpDrive5 = 4,
    pbDiskOpDrive6 = 5, pbDiskOpDrive7 = 6, pbDiskOpDrive8 = 7
);

unsafe fn openDirectory(strU: &[Unichar]) {
    if strU.is_empty() || !chdir_units(strU) {
        message(c"Couldn't open directory! No permission or in use?");
    } else {
        editor.diskOpReadDir = true;
    }
}

#[no_mangle]
pub unsafe extern "C" fn diskOpGoParent() -> bool {
    if chdir_units(&[b'.' as Unichar, b'.' as Unichar]) {
        editor.diskOpReadDir = true;
        FReq_EntrySelected = -1;
        return true;
    }

    false
}

/// The file name part of a path (a path ending in a delimiter, or with its
/// only delimiter at index 0, is returned whole).
unsafe fn getFilenameFromPath(p: *mut c_char) -> *mut c_char {
    if p.is_null() || *p == 0 {
        return p;
    }

    let s = cstr(p);
    let len = s.len();
    if len < 2 || s[len - 1] == DIR_DELIMITER {
        return p;
    }

    // search for last directory delimiter
    match s.iter().rposition(|&c| c == DIR_DELIMITER) {
        Some(i) if i != 0 => p.add(i + 1), // we found a directory delimiter - skip to the last one
        Some(_) => p,
        None => p, // (the C's i ends at -1, and p += 0)
    }
}

/// Turns characters the OS might not accept in a file name into spaces (in place).
#[no_mangle]
pub unsafe extern "C" fn sanitizeFilename(src: *const c_char) {
    // some of these are legal on GNU/Linux and macOS, but whatever...
    if src.is_null() || *src == 0 {
        return;
    }

    let p = src as *mut c_char;
    let len = strlen(p);
    for i in 0..len {
        if b"\\/:*?\"<>|".contains(&(*p.add(i) as u8)) {
            *p.add(i) = b' ' as c_char;
        }
    }
}

/// Sets an item's file name from a path (e.g. after loading something).
#[no_mangle]
pub unsafe extern "C" fn diskOpSetFilename(type_: u8, pathU: *mut Unichar) {
    let ansiPath = unicharToCp850(pathU, true);
    if ansiPath.is_null() {
        return;
    }

    let filename = getFilenameFromPath(ansiPath);
    let filenameLen = strlen(filename);

    if filenameLen > path_max() {
        free(ansiPath as *mut c_void);
        return; // filename is too long, don't bother to copy it over
    }

    sanitizeFilename(filename);

    let pm = path_max() as i32;
    match type_ {
        DISKOP_ITEM_INSTR => set_cstr(insTmpFName, cstr(filename)),
        DISKOP_ITEM_SAMPLE => {
            set_cstr(smpTmpFName, cstr(filename));

            match editor.sampleSaveMode {
                SMP_SAVE_MODE_RAW => changeFilenameExt(smpTmpFName, c".raw".as_ptr() as *mut c_char, pm),
                SMP_SAVE_MODE_IFF => changeFilenameExt(smpTmpFName, c".iff".as_ptr() as *mut c_char, pm),
                SMP_SAVE_MODE_WAV => changeFilenameExt(smpTmpFName, c".wav".as_ptr() as *mut c_char, pm),
                _ => {}
            }
        }
        DISKOP_ITEM_PATTERN => set_cstr(patTmpFName, cstr(filename)),
        DISKOP_ITEM_TRACK => set_cstr(trkTmpFName, cstr(filename)),
        _ => {
            // DISKOP_ITEM_MODULE
            set_cstr(modTmpFName, cstr(filename));
            updateCurrSongFilename(); // for window title

            match editor.moduleSaveMode {
                MOD_SAVE_MODE_MOD => changeFilenameExt(modTmpFName, c".mod".as_ptr() as *mut c_char, pm),
                MOD_SAVE_MODE_XM => changeFilenameExt(modTmpFName, c".xm".as_ptr() as *mut c_char, pm),
                MOD_SAVE_MODE_WAV => changeFilenameExt(modTmpFName, c".wav".as_ptr() as *mut c_char, pm),
                _ => {}
            }

            updateWindowTitle(true);
        }
    }

    free(ansiPath as *mut c_void);

    if ui.diskOpShown {
        drawTextBox(TB_DISKOP_FILENAME as u16);
    }
}

unsafe fn openFile(filenameU: &mut [Unichar]) {
    // first check if we can actually open the requested file
    if std::fs::File::open(upath(&filenameU[..filenameU.len() - 1])).is_err() {
        message(c"Couldn't open file/directory! No permission or in use?");
        return;
    }

    let filenameU = filenameU.as_mut_ptr();
    let filesize = getFileSize(filenameU);
    if filesize == -1 {
        // >2GB
        message(c"The file is too big and can't be loaded (over 2GB).");
        return;
    }

    if filesize >= 128 * 1024 * 1024 {
        // 128MB
        if okBox(2, c"System request".as_ptr(), c"Are you sure you want to load such a big file?".as_ptr(), None) != 1 {
            return;
        }
    }

    // file is readable, handle file...
    match FReq_Item {
        DISKOP_ITEM_INSTR => loadInstr(filenameU),
        DISKOP_ITEM_SAMPLE => {
            loadSample(filenameU, editor.curSmp, false);
        }
        DISKOP_ITEM_PATTERN => {
            loadPattern(filenameU);
        }
        DISKOP_ITEM_TRACK => {
            loadTrack(filenameU);
        }
        _ => {
            if song.isModified {
                // remove file selection before okBox() opens up
                FReq_EntrySelected = -1;
                diskOp_DrawFilelist();

                if okBox(
                    2,
                    c"System request".as_ptr(),
                    c"You have unsaved changes in your song. Load new song and lose all changes?".as_ptr(),
                    None,
                ) != 1
                {
                    return;
                }
            }

            editor.loadMusicEvent = EVENT_LOADMUSIC_DISKOP;
            loadMusic(filenameU);
        }
    }
}

unsafe fn removeFilenameExt(name: *mut c_char) {
    if name.is_null() || *name == 0 {
        return;
    }

    let len = strlen(name) as i32;
    let extOffset = getExtOffset(name, len);
    if extOffset != -1 {
        *name.add(extOffset as usize) = 0;
    }
}

/// Replaces the file name's extension (`ext` includes the dot).
#[no_mangle]
pub unsafe extern "C" fn changeFilenameExt(name: *mut c_char, ext: *mut c_char, nameMaxLen: i32) {
    if name.is_null() || *name == 0 || ext.is_null() {
        return;
    }

    removeFilenameExt(name);

    let len = strlen(name) as i32;
    let mut extLen = strlen(ext) as i32;

    if len + extLen > nameMaxLen {
        extLen = nameMaxLen - len;
    }

    // strncat(name, ext, extLen) (a negative extLen is a huge size_t: all of ext)
    let full = cstr(ext);
    let e = if extLen < 0 { full } else { &full[..(extLen as usize).min(full.len())] };
    set_cstr(name.add(len as usize), e);

    if ui.diskOpShown {
        diskOp_DrawDirectory();
    }
}

#[no_mangle]
pub unsafe extern "C" fn diskOpChangeFilenameExt(ext: *mut c_char) {
    changeFilenameExt(FReq_FileName, ext, path_max() as i32);
}

/// Shortens an entry name in place with ".." so it fits the file list.
#[no_mangle]
pub unsafe extern "C" fn trimEntryName(name: *mut c_char, isDir: bool) {
    let mut j = strlen(name) as i32;
    let extOffset = getExtOffset(name, j);
    j -= 1;

    let put = |i: i32, c: u8| *name.offset(i as isize) = c as c_char;

    if isDir {
        // directory
        while textWidth(name) > 160 - 8 && j >= 2 {
            put(j - 2, b'.');
            put(j - 1, b'.');
            put(j, 0);
            j -= 1;
        }
        return;
    }

    // (the C took strlen(&name[extOffset]) before checking for -1)
    let extLen = if extOffset != -1 { strlen(name.add(extOffset as usize)) as i32 } else { 0 };
    let w = (FILESIZE_TEXT_X - FILENAME_TEXT_X) as u16;

    if extOffset != -1 && extLen <= 4 {
        // has extension: "testtestte... .xm"
        let mut extBuffer = b".. ".to_vec();
        extBuffer.extend_from_slice(cstr(name.add(extOffset as usize)));
        extBuffer.push(0);

        let extLen = extBuffer.len() as i32 - 1;
        while textWidth(name) >= w && j >= extLen + 1 {
            std::ptr::copy_nonoverlapping(extBuffer.as_ptr() as *const c_char, name.offset((j - extLen) as isize), extBuffer.len());
            j -= 1;
        }
    } else {
        // no extension
        while textWidth(name) >= w && j >= 2 {
            put(j - 2, b'.');
            put(j - 1, b'.');
            put(j, 0);
            j -= 1;
        }
    }
}

/// `Overwrite file "<name>"?` into `buffer` (name shortened to fit).
#[no_mangle]
pub unsafe extern "C" fn createFileOverwriteText(filename: *mut c_char, buffer: *mut c_char) {
    let mut nameTmp = [0 as c_char; 128];

    // read entry name to a small buffer
    let nameLen = strlen(filename);
    let n = if nameLen >= nameTmp.len() { nameTmp.len() } else { nameLen + 1 };
    std::ptr::copy_nonoverlapping(filename, nameTmp.as_mut_ptr(), n);
    nameTmp[127] = 0;

    trimEntryName(nameTmp.as_mut_ptr(), false);

    let mut text = b"Overwrite file \"".to_vec();
    text.extend_from_slice(cstr(nameTmp.as_ptr()));
    text.extend_from_slice(b"\"?");
    set_cstr(buffer, &text);
}

/// Saves through `save` after the overwrite check; false if cancelled or
/// the name couldn't be converted.
unsafe fn save_checked(checkOverwrite: bool, save: impl FnOnce(*mut Unichar)) {
    if checkOverwrite && fileExistsAnsi(FReq_FileName) {
        createFileOverwriteText(FReq_FileName, FReq_SysReqText.as_mut_ptr());
        if okBox(2, c"System request".as_ptr(), FReq_SysReqText.as_ptr(), None) != 1 {
            return;
        }
    }

    let fileNameU = cp850ToUnichar(FReq_FileName);
    if fileNameU.is_null() {
        message(c"General I/O error during saving! Is the file in use?");
        return;
    }

    save(fileNameU);
    free(fileNameU as *mut c_void);
}

unsafe fn ext(e: &CStr) {
    diskOpChangeFilenameExt(e.as_ptr() as *mut c_char);
}

unsafe fn diskOpSave(checkOverwrite: bool) {
    if *FReq_FileName == 0 {
        message(c"Filename can't be empty!");
        return;
    }

    // test if the very first character has a dot...
    if *FReq_FileName == b'.' as c_char {
        message(c"The very first character in the filename can't be '.' (dot)!");
        return;
    }

    // test for illegal file name
    if cstr(FReq_FileName).iter().any(|c| b"\\/:*?\"<>|".contains(c)) {
        message(c"The filename can't contain the following characters: \\ / : * ? \" < > |");
        return;
    }

    match FReq_Item {
        DISKOP_ITEM_INSTR => {
            ext(c".xi");
            save_checked(checkOverwrite, |f| saveInstr(f, editor.curInstr as i16));
            // editor.diskOpReadDir is set after thread is done
        }
        DISKOP_ITEM_SAMPLE => {
            match editor.sampleSaveMode {
                SMP_SAVE_MODE_RAW => ext(c".raw"),
                SMP_SAVE_MODE_IFF => ext(c".iff"),
                _ => ext(c".wav"),
            }
            save_checked(checkOverwrite, |f| saveSample(f, SAVE_NORMAL));
            // editor.diskOpReadDir is set after thread is done
        }
        DISKOP_ITEM_PATTERN => {
            ext(c".xp");
            save_checked(checkOverwrite, |f| editor.diskOpReadDir = savePattern(f));
        }
        DISKOP_ITEM_TRACK => {
            ext(c".xt");
            save_checked(checkOverwrite, |f| editor.diskOpReadDir = saveTrack(f));
        }
        _ => {
            match editor.moduleSaveMode {
                MOD_SAVE_MODE_MOD => ext(c".mod"),
                MOD_SAVE_MODE_WAV => ext(c".wav"),
                _ => ext(c".xm"),
            }

            // enter WAV renderer if needed
            if editor.moduleSaveMode == MOD_SAVE_MODE_WAV {
                exitDiskOpScreen();
                showWavRenderer();
                return;
            }

            save_checked(checkOverwrite, |f| saveMusic(f));
            // sets editor.diskOpReadDir after thread is done
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn pbDiskOpSave() {
    diskOpSave(config.cfg_OverwriteWarning != 0); // check if about to overwrite
}

unsafe fn fileListPressed(index: i32) {
    let entryIndex = FReq_DirPos + index;
    if entryIndex >= FReq_FileCount() || FReq_FileCount() == 0 {
        return; // illegal entry
    }

    let mode = mouse.mode;

    // set normal mouse cursor
    if mouse.mode != MOUSE_MODE_NORMAL {
        setMouseMode(MOUSE_MODE_NORMAL as u8);
    }

    // remove file selection
    FReq_EntrySelected = -1;
    diskOp_DrawFilelist();

    // (a copy: the listing can be re-read while a dialog is open)
    let mut nameU = FReq_Buffer[entryIndex as usize].nameU.clone();
    let isDir = FReq_Buffer[entryIndex as usize].isDir;
    let name = &nameU[..nameU.len() - 1];
    let isParent = name.len() == 2 && name[0] == b'.' as Unichar && name[1] == b'.' as Unichar;

    match mode {
        // delete file/folder
        MOUSE_MODE_DELETE => {
            if !isDir || !isParent {
                // don't handle ".." dir
                let nameTmp = unicharToCp850(nameU.as_ptr(), true);
                if nameTmp.is_null() {
                    return;
                }

                trimEntryName(nameTmp, isDir);

                let mut text = if isDir { b"Delete directory \"".to_vec() } else { b"Delete file \"".to_vec() };
                text.extend_from_slice(cstr(nameTmp));
                text.extend_from_slice(b"\"?");
                set_cstr(FReq_SysReqText.as_mut_ptr(), &text[..text.len().min(255)]);

                free(nameTmp as *mut c_void);

                if okBox(2, c"System request".as_ptr(), FReq_SysReqText.as_ptr(), None) == 1 {
                    if isDir {
                        if !deleteDirRecursive(name) {
                            message(c"Couldn't delete folder: Access denied!");
                        } else {
                            editor.diskOpReadDir = true;
                        }
                    } else if std::fs::remove_file(upath(name)).is_err() {
                        message(c"Couldn't delete file: Access denied!");
                    } else {
                        editor.diskOpReadDir = true;
                    }
                }
            }
        }

        // rename file/folder
        MOUSE_MODE_RENAME => {
            // don't handle ".." dir (the C's test let it through: `isDir || not ".."`)
            if !isParent {
                let nameTmp = unicharToCp850(nameU.as_ptr(), true);
                if nameTmp.is_null() {
                    return;
                }

                // strncpy(FReq_NameTemp, nameTmp, PATH_MAX)
                let n = strlen(nameTmp).min(path_max());
                std::ptr::copy_nonoverlapping(nameTmp, FReq_NameTemp, n);
                std::ptr::write_bytes(FReq_NameTemp.add(n), 0, path_max() + 1 - n);
                free(nameTmp as *mut c_void);

                // in case of UTF8 -> CP437 encoding failure, there can be question marks. Remove them...
                removeQuestionmarksFromString(FReq_NameTemp);

                let headline = if isDir { c"Enter new directory name:" } else { c"Enter new filename:" };
                if inputBox(1, headline.as_ptr(), FReq_NameTemp, path_max() as u16) == 1 {
                    if *FReq_NameTemp == 0 {
                        message(c"New name can't be empty!");
                        return;
                    }

                    if !renameAnsi(name, FReq_NameTemp) {
                        if isDir {
                            message(c"Couldn't rename directory: Access denied, or dir already exists!");
                        } else {
                            message(c"Couldn't rename file: Access denied, or file already exists!");
                        }
                    } else {
                        editor.diskOpReadDir = true;
                    }
                }
            }
        }

        // open file/folder
        _ => {
            if isDir {
                openDirectory(name);
            } else {
                openFile(&mut nameU);
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn testDiskOpMouseDown(mouseHeldDown: bool) -> bool {
    if !ui.diskOpShown || FReq_FileCount() == 0 {
        return false;
    }

    let max = (FReq_FileCount() - FReq_DirPos).min(DISKOP_ENTRY_NUM as i32); // needed kludge when mouse-scrolling
    let rowH = FONT1_CHAR_H as i32 + 1;

    if !mouseHeldDown {
        // select file
        FReq_EntrySelected = -1;

        if mouse.x >= 169 && mouse.x <= 331 && mouse.y >= 4 && mouse.y <= 168 {
            let tmpEntry = (mouse.y - 4) / rowH;
            if tmpEntry >= 0 && tmpEntry < max {
                FReq_EntrySelected = tmpEntry;
                diskOp_DrawFilelist();
            }

            mouse.lastUsedObjectType = OBJECT_DISKOPLIST;
            return true;
        }

        return false;
    }

    // handle scrolling if outside of disk op. list area
    if mouse.y < 4 {
        scrollBarScrollUp(SB_DISKOP_LIST, 1);
        FReq_EntrySelected = -1;
    } else if mouse.y > 168 {
        scrollBarScrollDown(SB_DISKOP_LIST, 1);
        FReq_EntrySelected = -1;
    }

    if mouse.y == lastMouseY {
        return true;
    }

    lastMouseY = mouse.y;

    let tmpEntry = (mouse.y - 4) / rowH;
    if mouse.x < 169 || mouse.x > 331 || mouse.y < 4 || tmpEntry < 0 || tmpEntry >= max {
        FReq_EntrySelected = -1;
        diskOp_DrawFilelist();
        return true;
    }

    if tmpEntry != FReq_EntrySelected {
        FReq_EntrySelected = tmpEntry;
        diskOp_DrawFilelist();
    }

    true
}

#[no_mangle]
pub unsafe extern "C" fn testDiskOpMouseRelease() {
    if ui.diskOpShown && FReq_EntrySelected != -1 {
        if mouse.x >= 169 && mouse.x <= 329 && mouse.y >= 4 && mouse.y <= 168 {
            fileListPressed((mouse.y - 4) / (FONT1_CHAR_H as i32 + 1));
        }

        FReq_EntrySelected = -1;
        diskOp_DrawFilelist();
    }
}

/* ----------------------------------------------------------------------- */
/*                         READING THE DIRECTORY                           */
/* ----------------------------------------------------------------------- */

unsafe fn extension_in(list: &[*const c_char], ext: &[u8]) -> bool {
    for &e in list {
        let e = cstr(e);
        if stricmp(e, b"END_OF_LIST") == 0 {
            return false;
        }
        if stricmp(e, ext) == 0 {
            return true;
        }
    }
    false
}

/// Should this entry be left out of the listing?
unsafe fn handleEntrySkip(nameU: &[Unichar], isDir: bool) -> bool {
    let name = unicharToCp850(nameU.as_ptr(), false);
    if name.is_null() {
        return true;
    }

    let skip = 'skip: {
        let n = cstr(name);
        if n.is_empty() {
            break 'skip true;
        }

        // skip ".name" dirs/files
        if n.len() >= 2 && n[0] == b'.' && n[1] != b'.' {
            break 'skip true;
        }

        if isDir {
            // skip '.' directory
            if n == b"." {
                break 'skip true;
            }

            // macOS/Linux: skip '..' directory if we're in root
            #[cfg(not(windows))]
            if n == b".." && *FReq_CurPathU == b'/' as Unichar && *FReq_CurPathU.add(1) == 0 {
                break 'skip true;
            }
        } else if !FReq_ShowAllFiles {
            let extOffset = getExtOffset(name, n.len() as i32);
            if extOffset == -1 {
                break 'skip true;
            }
            let extPtr = &n[extOffset as usize + 1..]; // skip '.'

            if extPtr.len() < 2 || extPtr.len() > 6 {
                break 'skip true; // no possibly known extensions to filter out
            }

            // decide what entries to keep based on file extension
            let keep = match FReq_Item {
                DISKOP_ITEM_INSTR => stricmp(b"xi", extPtr) == 0,
                DISKOP_ITEM_SAMPLE => extension_in(&supportedSmpExtensions, extPtr),
                DISKOP_ITEM_PATTERN => stricmp(b"xp", extPtr) == 0,
                DISKOP_ITEM_TRACK => stricmp(b"xt", extPtr) == 0,
                _ => {
                    // show .wav files when save mode is "WAV"
                    (editor.moduleSaveMode == MOD_SAVE_MODE_WAV && stricmp(b"wav", extPtr) == 0)
                        || extension_in(&supportedModExtensions, extPtr)
                }
            };
            if !keep {
                break 'skip true;
            }
        }

        false
    };

    free(name as *mut c_void);
    skip
}

/// The directory reader (the C's findFirst()/findNext()/findClose()).
#[cfg(not(windows))]
struct Finder(*mut libc::DIR);

#[cfg(not(windows))]
impl Finder {
    unsafe fn open() -> Option<Finder> {
        let d = libc::opendir(c".".as_ptr());
        (!d.is_null()).then_some(Finder(d))
    }

    /// The next entry: (LFF_DONE | LFF_SKIP | LFF_OK, entry)
    unsafe fn next(&mut self) -> (i8, Option<DirRec>) {
        let fData = libc::readdir(self.0);
        if fData.is_null() {
            return (LFF_DONE, None);
        }

        let dname = (*fData).d_name.as_ptr();
        let name = cstr(dname);
        let mut rec = DirRec {
            nameU: name.iter().map(|&b| b as Unichar).chain(std::iter::once(0)).collect(),
            isDir: (*fData).d_type == libc::DT_DIR,
            filesize: 0,
        };

        let size_of = |st: &libc::stat| {
            let fSize = st.st_size as i64;
            if fSize > i32::MAX as i64 {
                -1
            } else {
                (fSize & 0xFFFFFFFF) as i32
            }
        };

        let d_type = (*fData).d_type;
        let mut st: libc::stat = std::mem::zeroed();
        if d_type == libc::DT_UNKNOWN || d_type == libc::DT_LNK {
            if libc::stat(dname, &mut st) == 0 {
                rec.filesize = size_of(&st);
                if st.st_mode & libc::S_IFMT == libc::S_IFDIR {
                    rec.isDir = true;
                }
            }
        } else if !rec.isDir && libc::stat(dname, &mut st) == 0 {
            rec.filesize = size_of(&st);
        }

        if rec.filesize < -1 {
            rec.filesize = -1;
        }

        if handleEntrySkip(&rec.nameU, rec.isDir) {
            return (LFF_SKIP, None); // skip file
        }

        (LFF_OK, Some(rec))
    }
}

#[cfg(not(windows))]
impl Drop for Finder {
    fn drop(&mut self) {
        unsafe { libc::closedir(self.0) };
    }
}

/// (Windows: std's FindFirstFileW/FindNextFileW listing, which leaves out
/// "." and ".."; ".." is added back where Windows lists it, i.e. not in a
/// drive's root.)
#[cfg(windows)]
struct Finder(Vec<(Vec<u16>, bool, i32)>, usize);

#[cfg(windows)]
impl Finder {
    unsafe fn open() -> Option<Finder> {
        use std::os::windows::ffi::OsStrExt;
        let rd = std::fs::read_dir(".").ok()?;
        let mut v = Vec::new();
        let cwd = std::env::current_dir().ok()?;
        if cwd.parent().is_some() {
            v.push(("..".encode_utf16().collect(), true, 0));
        }
        for e in rd.flatten() {
            use std::os::windows::fs::MetadataExt;
            let Ok(m) = e.metadata() else { continue };
            let size = if m.len() > u32::MAX as u64 { -1 } else { m.len() as u32 as i32 };
            // (FILE_ATTRIBUTE_DIRECTORY, like the C: also junctions and
            // directory symlinks, which std's is_dir() leaves out)
            let isDir = m.file_attributes() & 0x10 != 0;
            v.push((e.file_name().encode_wide().collect(), isDir, size));
        }
        Some(Finder(v, 0))
    }

    unsafe fn next(&mut self) -> (i8, Option<DirRec>) {
        let Some((name, isDir, size)) = self.0.get(self.1).cloned() else { return (LFF_DONE, None) };
        self.1 += 1;
        let mut rec = DirRec { nameU: name.into_iter().chain(std::iter::once(0)).collect(), isDir, filesize: size };
        if rec.filesize < -1 {
            rec.filesize = -1;
        }
        if handleEntrySkip(&rec.nameU, rec.isDir) {
            return (LFF_SKIP, None);
        }
        (LFF_OK, Some(rec))
    }
}

/// Sort key: directories first ("..", then the rest), then files by name or
/// by extension ("FILENAME.EXT" -> "EXT.FILENAME"). None where the C failed.
unsafe fn ach(e: &DirRec) -> Option<Vec<u8>> {
    let name = unicharToCp850(e.nameU.as_ptr(), true);
    if name.is_null() {
        return None;
    }

    let n = cstr(name).to_vec();
    free(name as *mut c_void);
    if n.is_empty() {
        return None;
    }

    if e.isDir {
        // ".." directory first priority, the rest second
        let mut p = vec![if n == b".." { 0x01 } else { 0x02 }];
        p.extend_from_slice(&n);
        return Some(p);
    }

    let i = getExtOffset(n.as_ptr() as *mut c_char, n.len() as i32);
    if config.cfg_SortPriority == 1 || i == -1 {
        return Some(n); // sort by filename
    }

    // sort by filename extension
    let i = i as usize;
    if n.len() - i <= 1 {
        return Some(n);
    }

    // FILENAME.EXT -> EXT.FILENAME (for sorting)
    let mut p = n[i + 1..].to_vec();
    p.extend_from_slice(&n[..i]);
    Some(p)
}

/// The C's sort (a gapped exchange sort, so equal keys end up where it put them).
unsafe fn sortDirectory() {
    let count = FReq_Buffer.len();
    if count < 2 {
        return; // no need to sort
    }

    let mut keys: Vec<Option<Vec<u8>>> = FReq_Buffer.iter().map(|e| ach(e)).collect();

    let mut offset = count >> 1;
    while offset > 0 {
        let limit = count - offset;
        loop {
            let mut didSwap = false;
            for i in 0..limit {
                let (Some(p1), Some(p2)) = (&keys[i], &keys[offset + i]) else {
                    // (the C showed this with okBox() from the reading thread)
                    okBoxThreadSafe(0, c"System message".as_ptr(), c"Not enough memory!".as_ptr(), None);
                    return;
                };

                if stricmp(p1, p2) > 0 {
                    FReq_Buffer.swap(i, offset + i);
                    keys.swap(i, offset + i);
                    didSwap = true;
                }
            }

            if !didSwap {
                break;
            }
        }

        offset >>= 1;
    }
}

fn numDigits32(x: u32) -> u16 {
    match x {
        1_000_000_000.. => 10,
        100_000_000.. => 9,
        10_000_000.. => 8,
        1_000_000.. => 7,
        100_000.. => 6,
        10_000.. => 5,
        1_000.. => 4,
        100.. => 3,
        10.. => 2,
        _ => 1,
    }
}

unsafe fn printFormattedFilesize(mut x: u16, y: u16, bufEntry: usize) {
    let filesize = FReq_Buffer[bufEntry].filesize;
    if filesize == -1 {
        x += 6;
        textOut(x, y, PAL_BLCKTXT, c">2GB".as_ptr());
        return;
    }

    let cw = FONT1_CHAR_W as u16 - 1;
    let mb = |x: &mut u16| {
        let printFilesize = (filesize as f64 / (1024.0 * 1024.0)).ceil() as i32;
        *x = x.wrapping_add((4u16.wrapping_sub(numDigits32(printFilesize as u32))).wrapping_mul(cw));
        format!("{printFilesize}M")
    };

    let text = if filesize >= 1024 * 1024 * 10 {
        // >= 10MB?
        mb(&mut x)
    } else if filesize >= 1024 * 10 {
        // >= 10kB?
        let printFilesize = (filesize as f64 / 1024.0).ceil() as i32;
        if printFilesize > 9999 {
            mb(&mut x) // ceil visual overflow kludge
        } else {
            x = x.wrapping_add((4u16.wrapping_sub(numDigits32(printFilesize as u32))).wrapping_mul(cw));
            format!("{printFilesize}k")
        }
    } else {
        // bytes
        x = x.wrapping_add((5u16.wrapping_sub(numDigits32(filesize as u32))).wrapping_mul(cw));
        format!("{filesize}")
    };

    let t = CString::new(text).unwrap();
    textOut(x, y, PAL_BLCKTXT, t.as_ptr());
}

unsafe fn displayCurrPath() {
    fillRect(4, 145, 162, 10, PAL_DESKTOP);

    if FReq_CurPathU.is_null() || *FReq_CurPathU == 0 {
        return;
    }

    let asciiPath = unicharToCp850(FReq_CurPathU, true);
    if asciiPath.is_null() {
        message(c"Could not get CWD!");
        return;
    }

    if textWidth(asciiPath) <= 162 {
        // path fits, print it all
        textOut(4, 145, PAL_FORGRND, asciiPath);
    } else {
        // path doesn't fit, print drive + ".." + last directory
        let p = cstr(asciiPath);
        #[cfg(windows)]
        let mut t = {
            let mut t = p[..3.min(p.len())].to_vec(); // get drive (f.ex. C:\)
            t.extend_from_slice(b"..\\");
            t
        };
        #[cfg(not(windows))]
        let mut t = b"/..".to_vec();

        if let Some(d) = p.iter().rposition(|&c| c == DIR_DELIMITER) {
            #[cfg(windows)]
            t.extend_from_slice(&p[d + 1..]);
            #[cfg(not(windows))]
            t.extend_from_slice(&p[d..]);
        }
        set_cstr(FReq_NameTemp, &t[..t.len().min(path_max())]);

        let mut j = strlen(FReq_NameTemp) as i32;
        if j > 6 {
            j -= 1;

            let q = FReq_NameTemp;
            while j >= 6 && textWidth(q) >= 162 {
                *q.offset((j - 2) as isize) = b'.' as c_char;
                *q.offset((j - 1) as isize) = b'.' as c_char;
                *q.offset(j as isize) = 0;
                j -= 1;
            }
        }

        textOutClipX(4, 145, PAL_FORGRND, FReq_NameTemp, 165);
    }

    free(asciiPath as *mut c_void);
}

#[no_mangle]
pub unsafe extern "C" fn diskOp_DrawFilelist() {
    clearRect(FILENAME_TEXT_X - 1, 4, 162, 164);

    if FReq_FileCount() == 0 {
        return;
    }

    let rowH = FONT1_CHAR_H as u16 + 1;

    // draw "selected file" rectangle
    if FReq_EntrySelected != -1 {
        let y = 4 + (rowH as i32 * FReq_EntrySelected) as u16;
        fillRect(FILENAME_TEXT_X - 1, y, 162, FONT1_CHAR_H as u16, PAL_PATTEXT);
    }

    for i in 0..DISKOP_ENTRY_NUM as u16 {
        let bufEntry = FReq_DirPos + i as i32;
        if bufEntry >= FReq_FileCount() {
            break;
        }

        let e = &FReq_Buffer[bufEntry as usize];

        // convert unichar name to codepage 850
        let readName = unicharToCp850(e.nameU.as_ptr(), true);
        if readName.is_null() {
            continue;
        }

        let y = 4 + i * rowH;

        // shrink entry name and add ".." if it doesn't fit on screen
        trimEntryName(readName, e.isDir);

        if e.isDir {
            // directory
            charOut(FILENAME_TEXT_X, y, PAL_BLCKTXT, DIR_DELIMITER as c_char);
            textOut(FILENAME_TEXT_X + FONT1_CHAR_W as u16, y, PAL_BLCKTXT, readName);
        } else {
            // filename
            textOut(FILENAME_TEXT_X, y, PAL_BLCKTXT, readName);
        }

        free(readName as *mut c_void);

        if !e.isDir {
            printFormattedFilesize(FILESIZE_TEXT_X, y, bufEntry as usize);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn diskOp_DrawDirectory() {
    drawTextBox(TB_DISKOP_FILENAME as u16);

    displayCurrPath();
    #[cfg(windows)]
    drives::setupDiskOpDrives();

    setScrollBarEnd(SB_DISKOP_LIST, FReq_FileCount() as u32);
    setScrollBarPos(SB_DISKOP_LIST, FReq_DirPos as u32, DONT_TRIGGER_CALLBACK);

    diskOp_DrawFilelist();
}

/// The listing when nothing could be read: just "..".
fn parent_dir_only() -> Vec<DirRec> {
    vec![DirRec { nameU: vec![b'.' as Unichar, b'.' as Unichar, 0], isDir: true, filesize: 0 }]
}

unsafe fn diskOp_ReadDirectory() {
    FReq_DirPos = 0;

    // free old buffer
    freeDirRecBuffer();

    ugetcwd(FReq_CurPathU);

    let mut list = Vec::new();
    if let Some(mut f) = Finder::open() {
        loop {
            match f.next() {
                (LFF_DONE, _) => break,
                (LFF_OK, Some(rec)) => list.push(rec),
                _ => {}
            }
        }
    }
    FReq_Buffer = list;

    if FReq_FileCount() > 0 {
        sortDirectory();
    } else {
        // access denied or out of memory - create parent directory link
        FReq_Buffer = parent_dir_only();
    }

    std::ptr::write_volatile(addr_of_mut!(editor.diskOpReadDone), true);
    setMouseBusy(false);
}

#[no_mangle]
pub unsafe extern "C" fn diskOp_StartDirReadThread() {
    std::ptr::write_volatile(addr_of_mut!(editor.diskOpReadDone), false);

    mouseAnimOn();
    let spawned = std::thread::Builder::new().name("file lister thread".into()).spawn(|| unsafe {
        diskOp_ReadDirectory();
    });
    if spawned.is_err() {
        std::ptr::write_volatile(addr_of_mut!(editor.diskOpReadDone), true);
        message(c"Couldn't create thread!");
    }
}

/* ----------------------------------------------------------------------- */
/*                                 SCREEN                                  */
/* ----------------------------------------------------------------------- */

unsafe fn shadow(x: u16, y: u16, text: &CStr) {
    textOutShadow(x, y, PAL_FORGRND, PAL_DSKTOP2, text.as_ptr());
}

unsafe fn drawSaveAsElements() {
    match FReq_Item {
        DISKOP_ITEM_INSTR => shadow(19, 101, c"XI"),
        DISKOP_ITEM_SAMPLE => {
            shadow(19, 101, c"RAW");
            shadow(19, 115, c"IFF");
            shadow(19, 129, c"WAV");
        }
        DISKOP_ITEM_PATTERN => shadow(19, 101, c"XP"),
        DISKOP_ITEM_TRACK => shadow(19, 101, c"XT"),
        _ => {
            shadow(19, 101, c"MOD");
            shadow(19, 115, c"XM");
            shadow(19, 129, c"WAV");
        }
    }
}

const SAVEAS_GROUPS: [u16; 5] = [
    RB_GROUP_DISKOP_MOD_SAVEAS,
    RB_GROUP_DISKOP_INS_SAVEAS,
    RB_GROUP_DISKOP_SMP_SAVEAS,
    RB_GROUP_DISKOP_PAT_SAVEAS,
    RB_GROUP_DISKOP_TRK_SAVEAS,
];

unsafe fn setDiskOpItemRadioButtons() {
    for g in SAVEAS_GROUPS {
        uncheckRadioButtonGroup(g);
    }
    for g in SAVEAS_GROUPS {
        hideRadioButtonGroup(g);
    }

    if editor.moduleSaveMode > 3 {
        editor.moduleSaveMode = 3;
    }

    if editor.sampleSaveMode > 3 {
        editor.sampleSaveMode = 3;
    }

    radioButtons[(RB_DISKOP_MOD_SAVEAS_MOD + editor.moduleSaveMode as u16) as usize].state = RADIOBUTTON_CHECKED;
    radioButtons[(RB_DISKOP_SMP_SAVEAS_RAW + editor.sampleSaveMode as u16) as usize].state = RADIOBUTTON_CHECKED;

    if FReq_Item == DISKOP_ITEM_INSTR {
        radioButtons[RB_DISKOP_INS_SAVEAS_XI as usize].state = RADIOBUTTON_CHECKED;
    }
    if FReq_Item == DISKOP_ITEM_PATTERN {
        radioButtons[RB_DISKOP_PAT_SAVEAS_XP as usize].state = RADIOBUTTON_CHECKED;
    }
    if FReq_Item == DISKOP_ITEM_TRACK {
        radioButtons[RB_DISKOP_TRK_SAVEAS_XT as usize].state = RADIOBUTTON_CHECKED;
    }

    if ui.diskOpShown {
        showRadioButtonGroup(match FReq_Item {
            DISKOP_ITEM_INSTR => RB_GROUP_DISKOP_INS_SAVEAS,
            DISKOP_ITEM_SAMPLE => RB_GROUP_DISKOP_SMP_SAVEAS,
            DISKOP_ITEM_PATTERN => RB_GROUP_DISKOP_PAT_SAVEAS,
            DISKOP_ITEM_TRACK => RB_GROUP_DISKOP_TRK_SAVEAS,
            _ => RB_GROUP_DISKOP_MOD_SAVEAS,
        });
    }
}

/// Switches to an item's file name and path (copying the current path to
/// an item whose path was never set).
unsafe fn select_item_path(fileName: *mut c_char, path: *mut Unichar, pathSet: Option<*mut bool>) {
    FReq_FileName = fileName;

    if let Some(set) = pathSet {
        if !*set && !FReq_CurPathU.is_null() && *FReq_CurPathU != 0 {
            ustrcpy(path, ustr(FReq_CurPathU));
            *set = true;
        }
    }

    FReq_CurPathU = path;
    if !FReq_CurPathU.is_null() && (pathSet.is_some() || *FReq_CurPathU != 0) {
        uchdir(FReq_CurPathU);
    }
}

unsafe fn setDiskOpItem(mut item: u8) {
    for g in SAVEAS_GROUPS {
        hideRadioButtonGroup(g);
    }

    if item > 4 {
        item = 4;
    }

    FReq_Item = item;
    match FReq_Item {
        DISKOP_ITEM_INSTR => select_item_path(insTmpFName, FReq_InsCurPathU, Some(addr_of_mut!(insPathSet))),
        DISKOP_ITEM_SAMPLE => select_item_path(smpTmpFName, FReq_SmpCurPathU, Some(addr_of_mut!(smpPathSet))),
        DISKOP_ITEM_PATTERN => select_item_path(patTmpFName, FReq_PatCurPathU, Some(addr_of_mut!(patPathSet))),
        DISKOP_ITEM_TRACK => select_item_path(trkTmpFName, FReq_TrkCurPathU, Some(addr_of_mut!(trkPathSet))),
        // (FReq_ModCurPathU is always set at this point)
        _ => select_item_path(modTmpFName, FReq_ModCurPathU, None),
    }

    if !FReq_CurPathU.is_null() && !FReq_ModCurPathU.is_null() && *FReq_CurPathU == 0 && *FReq_ModCurPathU != 0 {
        ustrcpy(FReq_CurPathU, ustr(FReq_ModCurPathU));
    }

    textBoxes[TB_DISKOP_FILENAME as usize].textPtr = FReq_FileName;

    if ui.diskOpShown {
        editor.diskOpReadDir = true;

        fillRect(4, 101, 40, 38, PAL_DESKTOP);
        drawSaveAsElements();
        setDiskOpItemRadioButtons();

        diskOp_DrawDirectory();
        drawTextBox(TB_DISKOP_FILENAME as u16);
    } else {
        editor.diskOpReadOnOpen = true;
    }
}

const DISKOP_PUSHBUTTONS: [u16; 11] = [
    PB_DISKOP_SAVE,
    PB_DISKOP_DELETE,
    PB_DISKOP_RENAME,
    PB_DISKOP_MAKEDIR,
    PB_DISKOP_REFRESH,
    PB_DISKOP_EXIT,
    PB_DISKOP_PARENT,
    PB_DISKOP_ROOT,
    PB_DISKOP_SET_PATH,
    PB_DISKOP_LIST_UP,
    PB_DISKOP_LIST_DOWN,
];

unsafe fn drawDiskOpScreen() {
    drawFramework(0, 0, 67, 86, FRAMEWORK_TYPE1);
    drawFramework(67, 0, 64, 142, FRAMEWORK_TYPE1);
    drawFramework(131, 0, 37, 142, FRAMEWORK_TYPE1);
    drawFramework(0, 86, 67, 56, FRAMEWORK_TYPE1);
    drawFramework(0, 142, 168, 31, FRAMEWORK_TYPE1);
    drawFramework(168, 0, 164, 3, FRAMEWORK_TYPE1);
    drawFramework(168, 170, 164, 3, FRAMEWORK_TYPE1);
    drawFramework(332, 0, 24, 173, FRAMEWORK_TYPE1);
    drawFramework(30, 157, 136, 14, FRAMEWORK_TYPE2);

    clearRect(168, 2, 164, 168);

    for pb in DISKOP_PUSHBUTTONS {
        showPushButton(pb);
    }

    showCheckBox(CB_DISKOP_SHOW_ALL);
    shadow(85, 108, c"All files");

    crate::widgets::scrollbars::showScrollBar(SB_DISKOP_LIST);
    showTextBox(TB_DISKOP_FILENAME as u16);

    textBoxes[TB_DISKOP_FILENAME as usize].textPtr = FReq_FileName;

    if FReq_Item > 4 {
        FReq_Item = 4;
    }

    uncheckRadioButtonGroup(RB_GROUP_DISKOP_ITEM);
    radioButtons[(RB_DISKOP_MODULE + FReq_Item as u16) as usize].state = RADIOBUTTON_CHECKED;
    showRadioButtonGroup(RB_GROUP_DISKOP_ITEM);

    // item selector
    shadow(5, 3, c"Item:");
    shadow(19, 17, c"Module");
    shadow(19, 31, c"Instr.");
    shadow(19, 45, c"Sample");
    shadow(19, 59, c"Pattern");
    shadow(19, 73, c"Track");

    // file format
    shadow(5, 89, c"Save as:");
    drawSaveAsElements();
    setDiskOpItemRadioButtons();

    // filename
    shadow(4, 159, c"File:");

    diskOp_DrawDirectory();
}

#[no_mangle]
pub unsafe extern "C" fn showDiskOpScreen() {
    // if first time opening Disk Op., set initial directory
    if firstTimeOpeningDiskOp {
        // first test if we can change the dir to the one stored in the config (if present)
        if *FReq_ModCurPathU == 0 || !uchdir(FReq_ModCurPathU) {
            // nope, couldn't do that, set Disk Op. path to the user's desktop directory
            #[cfg(windows)]
            {
                extern "system" {
                    fn SHGetFolderPathW(hwnd: *mut c_void, csidl: i32, token: *mut c_void, flags: u32, path: *mut u16) -> i32;
                }
                const CSIDL_DESKTOPDIRECTORY: i32 = 0x0010;
                SHGetFolderPathW(null_mut(), CSIDL_DESKTOPDIRECTORY, null_mut(), 0, FReq_ModCurPathU);
            }
            #[cfg(not(windows))]
            if let Some(home) = std::env::var_os("HOME") {
                let _ = std::env::set_current_dir(&home);
                let mut p = path_units(std::path::Path::new(&home));
                p.extend(b"/Desktop".iter().map(|&b| b as Unichar));
                ustrcpy(FReq_ModCurPathU, &p[..p.len().min(path_max())]);
            }
            uchdir(FReq_ModCurPathU);
        }

        ugetcwd(FReq_ModCurPathU);
        firstTimeOpeningDiskOp = false;
    }

    if ui.extendedPatternEditor {
        exitPatternEditorExtended();
    }

    hideTopScreen();
    ui.diskOpShown = true;
    ui.scopesShown = false;

    showTopRightMainScreen();
    drawDiskOpScreen();

    // a flag that says if we need to update the filelist after disk op. was shown
    if editor.diskOpReadOnOpen {
        editor.diskOpReadOnOpen = false;
        editor.diskOpReadDir = true;
    }
}

#[no_mangle]
pub unsafe extern "C" fn hideDiskOpScreen() {
    #[cfg(windows)]
    for i in 0..drives::DISKOP_MAX_DRIVE_BUTTONS {
        hidePushButton(drives::pb_drive1() + i);
    }

    for pb in DISKOP_PUSHBUTTONS {
        hidePushButton(pb);
    }

    hideCheckBox(CB_DISKOP_SHOW_ALL);

    crate::widgets::scrollbars::hideScrollBar(SB_DISKOP_LIST);
    hideTextBox(TB_DISKOP_FILENAME as u16);
    hideRadioButtonGroup(RB_GROUP_DISKOP_ITEM);
    for g in SAVEAS_GROUPS {
        hideRadioButtonGroup(g);
    }

    ui.diskOpShown = false;
}

#[no_mangle]
pub unsafe extern "C" fn exitDiskOpScreen() {
    hideDiskOpScreen();
    ui.oldTopLeftScreen = 0; // disk op. ignores previously opened top screens
    showTopScreen(RESTORE_SCREENS);
}

#[no_mangle]
pub unsafe extern "C" fn toggleDiskOpScreen() {
    if ui.diskOpShown {
        exitDiskOpScreen();
    } else {
        showDiskOpScreen();
    }
}

#[no_mangle]
pub unsafe extern "C" fn sbDiskOpSetPos(pos: u32) {
    if pos as i32 != FReq_DirPos && FReq_FileCount() > DISKOP_ENTRY_NUM as i32 {
        FReq_DirPos = pos as i32;
        diskOp_DrawFilelist();
    }
}

#[no_mangle]
pub unsafe extern "C" fn pbDiskOpListUp() {
    if FReq_DirPos > 0 && FReq_FileCount() > DISKOP_ENTRY_NUM as i32 {
        scrollBarScrollUp(SB_DISKOP_LIST, 1);
    }
}

#[no_mangle]
pub unsafe extern "C" fn pbDiskOpListDown() {
    if FReq_DirPos < FReq_FileCount() - DISKOP_ENTRY_NUM as i32 && FReq_FileCount() > DISKOP_ENTRY_NUM as i32 {
        scrollBarScrollDown(SB_DISKOP_LIST, 1);
    }
}

#[no_mangle]
pub unsafe extern "C" fn pbDiskOpParent() {
    diskOpGoParent();
}

#[no_mangle]
pub unsafe extern "C" fn pbDiskOpRoot() {
    #[cfg(windows)]
    openDirectory(&[b'\\' as Unichar]);
    #[cfg(not(windows))]
    openDirectory(&[b'/' as Unichar]);
}

#[no_mangle]
pub unsafe extern "C" fn cbDiskOpAllFiles() {
    FReq_ShowAllFiles ^= true;
    editor.diskOpReadDir = true; // refresh dir
}

#[no_mangle]
pub unsafe extern "C" fn pbDiskOpDelete() {
    setMouseMode(MOUSE_MODE_DELETE as u8);
}

#[no_mangle]
pub unsafe extern "C" fn pbDiskOpRename() {
    setMouseMode(MOUSE_MODE_RENAME as u8);
}

#[no_mangle]
pub unsafe extern "C" fn pbDiskOpMakeDir() {
    *FReq_NameTemp = 0;
    if inputBox(1, c"Enter directory name:".as_ptr(), FReq_NameTemp, path_max() as u16) == 1 {
        if *FReq_NameTemp == 0 {
            message(c"Name can't be empty!");
            return;
        }

        if makeDirAnsi(FReq_NameTemp) {
            editor.diskOpReadDir = true;
        } else {
            message(c"Couldn't create directory: Access denied, or a dir with the same name already exists!");
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn pbDiskOpRefresh() {
    editor.diskOpReadDir = true; // refresh dir
    #[cfg(windows)]
    drives::setupDiskOpDrives();
}

#[no_mangle]
pub unsafe extern "C" fn pbDiskOpSetPath() {
    *FReq_NameTemp = 0;
    if inputBox(1, c"Enter new directory path:".as_ptr(), FReq_NameTemp, path_max() as u16) == 1 {
        if *FReq_NameTemp == 0 {
            message(c"Name can't be empty!");
            return;
        }

        // (the C passed the CP850 text to chdir() as is)
        let pathU = cp850ToUnichar(FReq_NameTemp);
        let ok = !pathU.is_null() && uchdir(pathU);
        if !pathU.is_null() {
            free(pathU as *mut c_void);
        }

        if ok {
            editor.diskOpReadDir = true;
        } else {
            message(c"Couldn't set directory path!");
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn pbDiskOpExit() {
    exitDiskOpScreen();
}

unsafe fn rb_item(rb: u16, item: u8) {
    checkRadioButton(rb);
    setDiskOpItem(item);
}

#[no_mangle]
pub unsafe extern "C" fn rbDiskOpModule() {
    rb_item(RB_DISKOP_MODULE, DISKOP_ITEM_MODULE);
}

#[no_mangle]
pub unsafe extern "C" fn rbDiskOpInstr() {
    rb_item(RB_DISKOP_INSTR, DISKOP_ITEM_INSTR);
}

#[no_mangle]
pub unsafe extern "C" fn rbDiskOpSample() {
    rb_item(RB_DISKOP_SAMPLE, DISKOP_ITEM_SAMPLE);
}

#[no_mangle]
pub unsafe extern "C" fn rbDiskOpPattern() {
    rb_item(RB_DISKOP_PATTERN, DISKOP_ITEM_PATTERN);
}

#[no_mangle]
pub unsafe extern "C" fn rbDiskOpTrack() {
    rb_item(RB_DISKOP_TRACK, DISKOP_ITEM_TRACK);
}

unsafe fn mod_save_mode(mode: u8, rb: u16, e: &CStr) {
    if mode != MOD_SAVE_MODE_WAV && editor.moduleSaveMode == MOD_SAVE_MODE_WAV {
        editor.diskOpReadDir = true;
    }

    editor.moduleSaveMode = mode;
    checkRadioButton(rb);
    ext(e);

    updateCurrSongFilename(); // for window title
    updateWindowTitle(true);

    if mode == MOD_SAVE_MODE_WAV {
        editor.diskOpReadDir = true;
    }
}

#[no_mangle]
pub unsafe extern "C" fn rbDiskOpModSaveMod() {
    mod_save_mode(MOD_SAVE_MODE_MOD, RB_DISKOP_MOD_SAVEAS_MOD, c".mod");
}

#[no_mangle]
pub unsafe extern "C" fn rbDiskOpModSaveXm() {
    mod_save_mode(MOD_SAVE_MODE_XM, RB_DISKOP_MOD_SAVEAS_XM, c".xm");
}

#[no_mangle]
pub unsafe extern "C" fn rbDiskOpModSaveWav() {
    mod_save_mode(MOD_SAVE_MODE_WAV, RB_DISKOP_MOD_SAVEAS_WAV, c".wav");
}

unsafe fn smp_save_mode(mode: u8, rb: u16, e: &CStr) {
    editor.sampleSaveMode = mode;
    checkRadioButton(rb);
    ext(e);
}

#[no_mangle]
pub unsafe extern "C" fn rbDiskOpSmpSaveRaw() {
    smp_save_mode(SMP_SAVE_MODE_RAW, RB_DISKOP_SMP_SAVEAS_RAW, c".raw");
}

#[no_mangle]
pub unsafe extern "C" fn rbDiskOpSmpSaveIff() {
    smp_save_mode(SMP_SAVE_MODE_IFF, RB_DISKOP_SMP_SAVEAS_IFF, c".iff");
}

#[no_mangle]
pub unsafe extern "C" fn rbDiskOpSmpSaveWav() {
    smp_save_mode(SMP_SAVE_MODE_WAV, RB_DISKOP_SMP_SAVEAS_WAV, c".wav");
}

/// Tests: the module's state as text (same format as the C reference's
/// `ref_diskOpDump()` hook in build.rs).
#[cfg(all(test, ft2_ref_diskop))]
pub(crate) unsafe fn test_dump() -> String {
    use std::fmt::Write;
    let s = |p: *const c_char| String::from_utf8_lossy(cstr(p)).into_owned();
    let which_name = |p: *mut c_char| {
        [modTmpFName, insTmpFName, smpTmpFName, patTmpFName, trkTmpFName].iter().position(|&n| n == p).map_or(-1, |i| i as i32)
    };
    let which_path = |p: *mut Unichar| {
        [FReq_ModCurPathU, FReq_InsCurPathU, FReq_SmpCurPathU, FReq_PatCurPathU, FReq_TrkCurPathU]
            .iter()
            .position(|&n| n == p)
            .map_or(-1, |i| i as i32)
    };
    let mut d = String::new();
    let _ = writeln!(
        d,
        "item={} all={} set={}{}{}{} first={} sel={} count={} pos={} lastY={} file={} cur={}",
        FReq_Item,
        FReq_ShowAllFiles as i32,
        insPathSet as i32,
        smpPathSet as i32,
        patPathSet as i32,
        trkPathSet as i32,
        firstTimeOpeningDiskOp as i32,
        FReq_EntrySelected,
        FReq_FileCount(),
        FReq_DirPos,
        lastMouseY,
        which_name(FReq_FileName),
        which_path(FReq_CurPathU)
    );
    let _ = writeln!(d, "names={}|{}|{}|{}|{}", s(modTmpFName), s(insTmpFName), s(smpTmpFName), s(patTmpFName), s(trkTmpFName));
    let utf8 = if modTmpFNameUTF8.is_null() { "(null)".to_string() } else { s(modTmpFNameUTF8) };
    let _ = writeln!(d, "utf8={}\nsysreq={}\nnametemp={}", utf8, s(FReq_SysReqText.as_ptr()), s(FReq_NameTemp));
    #[cfg(not(windows))]
    let _ = writeln!(
        d,
        "paths={}|{}|{}|{}|{}",
        s(FReq_ModCurPathU),
        s(FReq_InsCurPathU),
        s(FReq_SmpCurPathU),
        s(FReq_PatCurPathU),
        s(FReq_TrkCurPathU)
    );
    for e in FReq_Buffer.iter() {
        #[cfg(not(windows))]
        let _ = writeln!(d, "{} {} {}", s(e.nameU.as_ptr()), e.isDir as i32, e.filesize);
    }
    d
}

/// Tests: is the list row `row` the ".." entry? (None: no entry there)
#[cfg(all(test, ft2_ref_diskop))]
pub(crate) unsafe fn test_row_is_parent(row: i32) -> Option<bool> {
    let e = FReq_Buffer.get((FReq_DirPos + row) as usize)?;
    Some(e.isDir && e.nameU[..e.nameU.len() - 1] == [b'.' as Unichar, b'.' as Unichar])
}

/// Tests: the file name buffer the text box edits.
#[cfg(all(test, ft2_ref_diskop))]
pub(crate) unsafe fn test_filename_ptr() -> *mut c_char {
    FReq_FileName
}
