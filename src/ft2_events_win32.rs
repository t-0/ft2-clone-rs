//! The Windows-only parts of `ft2_events.c` (the rest is `ft2_events.rs`):
//! single-instancing (a second instance hands its file argument to the first
//! through shared memory and a window message) and the unhandled exception
//! filter, which saves a backup of the song through `ft2_crashBackup()`.
//! (Ported from `ft2_events_win32_shim.c`.)

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs)]

use std::ffi::{c_char, c_int, c_void};
use std::ptr::null_mut;

use crate::ft2_events::ft2_crashBackup;
use crate::widgets::sysreqs::SdlEvent;
use crate::ft2_structs::editor;
use crate::ft2_video::video;
use crate::loaders::driver::loadDroppedFile;

type Handle = *mut c_void;

extern "system" {
    fn OpenFileMappingW(access: u32, inherit: i32, name: *const u16) -> Handle;
    fn CreateFileMappingW(file: Handle, attributes: *mut c_void, protect: u32, sizeHigh: u32, sizeLow: u32, name: *const u16) -> Handle;
    fn MapViewOfFile(mapping: Handle, access: u32, offsetHigh: u32, offsetLow: u32, bytes: usize) -> *mut c_void;
    fn UnmapViewOfFile(base: *const c_void) -> i32;
    fn CloseHandle(h: Handle) -> i32;
    fn SendMessageW(hwnd: *mut c_void, msg: u32, wParam: usize, lParam: isize) -> isize;
    fn Sleep(ms: u32);
    fn SetUnhandledExceptionFilter(filter: Option<unsafe extern "system" fn(*mut c_void) -> i32>) -> *mut c_void;
}

extern "C" {
    fn SDL_GetWindowWMInfo(window: *mut c_void, info: *mut SysWmInfo) -> c_int;
    fn SDL_EventState(kind: u32, state: c_int) -> u8;
    fn SDL_GetWindowFlags(window: *mut c_void) -> u32;
    fn SDL_RestoreWindow(window: *mut c_void);
    fn SDL_RaiseWindow(window: *mut c_void);
}

const FILE_MAP_ALL_ACCESS: u32 = 0xF001F;
const FILE_MAP_READ: u32 = 0x0004;
const PAGE_READWRITE: u32 = 0x04;
const INVALID_HANDLE_VALUE: Handle = -1isize as Handle;
const WM_USER: u32 = 0x0400;
const EXCEPTION_CONTINUE_SEARCH: i32 = 0;

const SDL_SYSWMEVENT: u32 = 0x201;
const SDL_ENABLE: c_int = 1;
const SDL_SYSWM_WINDOWS: i32 = 1;
const SDL_WINDOW_MINIMIZED: u32 = 0x40;

const SYSMSG_FILE_ARG: u32 = WM_USER + 1;
const HWND_SIZE: usize = std::mem::size_of::<*mut c_void>();
/// `(PATH_MAX+1) * sizeof (WCHAR)`
const ARGV_SHARED_MEM_MAX_LEN: usize = (crate::ft2_diskop::PATH_MAX + 1) * 2;

/// `SDL_SysWMinfo`: the version, the subsystem and a 64-byte union whose
/// Windows member starts with the window's HWND.
#[repr(C)]
struct SysWmInfo {
    version: [u8; 3],
    subsystem: i32,
    info: [*mut c_void; 64 / HWND_SIZE],
}

/// Offset of `SDL_SysWMmsg.msg.win.msg` (after the version and subsystem,
/// then the union's HWND).
const SYSWMMSG_WIN_MSG: usize = 8 + HWND_SIZE;
/// Offset of `SDL_SysWMEvent.msg` in an `SDL_Event`.
const SYSWMEVENT_MSG: usize = 8;

/// UTF-16, NUL-terminated.
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

static mut oneInstHandle: Handle = null_mut();
static mut hMapFile: Handle = null_mut();

unsafe fn instanceAlreadyOpen() -> bool {
    let name = wide("Local\\FT2CloneHwnd");
    hMapFile = OpenFileMappingW(FILE_MAP_ALL_ACCESS, 0, name.as_ptr());
    if !hMapFile.is_null() {
        return true; // another instance is already open
    }

    // no instance is open, let's created a shared memory file with hWnd in it
    oneInstHandle = CreateFileMappingW(INVALID_HANDLE_VALUE, null_mut(), PAGE_READWRITE, 0, HWND_SIZE as u32, name.as_ptr());
    if !oneInstHandle.is_null() {
        let sharedMemBuf = MapViewOfFile(oneInstHandle, FILE_MAP_ALL_ACCESS, 0, 0, HWND_SIZE);
        if !sharedMemBuf.is_null() {
            (sharedMemBuf as *mut *mut c_void).write_unaligned(video.hWnd);
            UnmapViewOfFile(sharedMemBuf);
        }
    }

    false
}

/// Called after the window is made: true if another instance is running and
/// got this one's file argument (this instance should quit).
pub(crate) unsafe fn handleSingleInstancing(argc: i32, argv: *mut *mut c_char) -> bool {
    let mut wmInfo: SysWmInfo = std::mem::zeroed();
    wmInfo.version = sdl_compiled_version();
    if SDL_GetWindowWMInfo(video.window as *mut c_void, &mut wmInfo) == 0 {
        return false;
    }

    video.hWnd = wmInfo.info[0];
    if instanceAlreadyOpen() && argc >= 2 && **argv.add(1) != 0 {
        let sharedMemBuf = MapViewOfFile(hMapFile, FILE_MAP_ALL_ACCESS, 0, 0, HWND_SIZE);
        if !sharedMemBuf.is_null() {
            let hWnd = (sharedMemBuf as *const *mut c_void).read_unaligned();

            UnmapViewOfFile(sharedMemBuf);
            CloseHandle(hMapFile);
            hMapFile = null_mut();

            let name = wide("Local\\FT2CloneFilename");
            hMapFile = CreateFileMappingW(INVALID_HANDLE_VALUE, null_mut(), PAGE_READWRITE, 0, ARGV_SHARED_MEM_MAX_LEN as u32, name.as_ptr());
            if !hMapFile.is_null() {
                let sharedMemBuf = MapViewOfFile(hMapFile, FILE_MAP_ALL_ACCESS, 0, 0, ARGV_SHARED_MEM_MAX_LEN);
                if !sharedMemBuf.is_null() {
                    // strcpy() (the argument is UTF-8). The C didn't check
                    // the length; this stops at the shared memory's end.
                    let arg = std::ffi::CStr::from_ptr(*argv.add(1)).to_bytes();
                    let n = arg.len().min(ARGV_SHARED_MEM_MAX_LEN - 1);
                    std::ptr::copy_nonoverlapping(arg.as_ptr(), sharedMemBuf as *mut u8, n);
                    *(sharedMemBuf as *mut u8).add(n) = 0;

                    UnmapViewOfFile(sharedMemBuf);

                    SendMessageW(hWnd, SYSMSG_FILE_ARG, 0, 0);
                    Sleep(80); // wait a bit to make sure first instance received msg

                    CloseHandle(hMapFile);
                    hMapFile = null_mut();

                    return true; // quit instance now
                }
            }

            return true;
        }

        CloseHandle(hMapFile);
        hMapFile = null_mut();
    }

    SDL_EventState(SDL_SYSWMEVENT, SDL_ENABLE);
    false
}

/// An SDL_SYSWMEVENT from the event loop: another instance's file argument.
pub(crate) unsafe fn handleSysWMEvent(inputEvent: &SdlEvent) {
    let wmMsg = (inputEvent as *const SdlEvent as *const u8).add(SYSWMEVENT_MSG).cast::<*const u8>().read_unaligned();
    if wmMsg.is_null() {
        return;
    }
    let subsystem = wmMsg.add(4).cast::<i32>().read_unaligned();
    let msg = wmMsg.add(SYSWMMSG_WIN_MSG).cast::<u32>().read_unaligned();
    if subsystem != SDL_SYSWM_WINDOWS || msg != SYSMSG_FILE_ARG {
        return;
    }

    let name = wide("Local\\FT2CloneFilename");
    hMapFile = OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr());
    if !hMapFile.is_null() {
        let sharedMemBuf = MapViewOfFile(hMapFile, FILE_MAP_READ, 0, 0, ARGV_SHARED_MEM_MAX_LEN);
        if !sharedMemBuf.is_null() {
            editor.autoPlayOnDrop = true;

            let window = video.window as *mut c_void;
            if !window.is_null() && !video.fullscreen {
                if SDL_GetWindowFlags(window) & SDL_WINDOW_MINIMIZED != 0 {
                    SDL_RestoreWindow(window);
                }
                SDL_RaiseWindow(window);
            }

            loadDroppedFile(sharedMemBuf as *mut c_char);

            UnmapViewOfFile(sharedMemBuf);
        }

        CloseHandle(hMapFile);
        hMapFile = null_mut();
    }
}

pub(crate) unsafe fn closeSingleInstancing() {
    if !oneInstHandle.is_null() {
        CloseHandle(oneInstHandle);
        oneInstHandle = null_mut();
    }
}

unsafe extern "system" fn exceptionHandler(_ptr: *mut c_void) -> i32 {
    if !oneInstHandle.is_null() {
        CloseHandle(oneInstHandle);
    }

    ft2_crashBackup();
    EXCEPTION_CONTINUE_SEARCH
}

pub(crate) unsafe fn setupCrashHandlerWin32() {
    SetUnhandledExceptionFilter(Some(exceptionHandler));
}

/// `SDL_VERSION()`: the SDL2 version the program was built against.
fn sdl_compiled_version() -> [u8; 3] {
    let mut v = [0u8; 3];
    for (d, part) in v.iter_mut().zip(env!("FT2_SDL_VERSION").split('.')) {
        *d = part.parse().unwrap_or(0);
    }
    v
}
