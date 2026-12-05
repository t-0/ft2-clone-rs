//! Window, renderer and frame output (port of `ft2_video.c`): the SDL
//! window/renderer/texture, fullscreen and window sizing, the sprites (mouse
//! pointer, text cursor, sample loop pins), the CTRL+SHIFT+F frame info box,
//! and the per-frame redraw dispatch.
//!
//! Error message boxes: `widgets::sysreqs::showErrorMsg()`.

#![allow(non_snake_case, non_upper_case_globals, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use crate::ft2_pattern_ed::{drawEditPattern, drawGlobalVol, drawPatternLength, drawPlaybackTime, drawPosEdNums, drawSongBPM, drawSongLength, drawSongLoopStart, drawSongSpeed};
use crate::ft2_config::config;

use crate::ft2_audio::{audio, chSyncEntry};
use crate::ft2_bmp::{bmp, PAL_TRANSPR};
use crate::ft2_draw::*;
use crate::ft2_hpc::{hpcFreq, hpc_Wait, Hpc};
use crate::ft2_mouse::{animateBusyMouse, createMouseCursors, mouse, setMousePosToCenter, updateMouseScaling, MOUSE_CURSOR_H, MOUSE_CURSOR_W};
use crate::ft2_replayer::{
    playMode, song, songPlaying, PLAYMODE_EDIT, PLAYMODE_PATT, PLAYMODE_RECPATT, PLAYMODE_RECSONG,
};
use crate::ft2_pattern_draw::writePattern;
use crate::ft2_structs::{editor, ui};
use crate::widgets::scrollbars::{setScrollBarEnd, setScrollBarPos, SB_POS_ED};
use crate::widgets::textboxes::{getTextCursorX, getTextCursorY, textBoxes, textIsMarked, NUM_TEXTBOXES};
use crate::ft2_inst_ed::{drawPiano, handleInstEditorRedrawing};
use crate::ft2_sample_ed::{handleSampleEditorExtRedrawing, handleSamplerRedrawing};
use crate::widgets::sysreqs::showErrorMsg;

// ---------------------------------------------------------------------------
// C constants mirrored here (checked against the C in ft2_layout.rs)

pub const PAL_LOOPPIN: u8 = 16;
pub const PAL_TEXTMRK: u8 = 17;
pub const PAL_NUM: usize = 19;

/// `PROG_VER_STR` (ft2_header.h): the version shown in the title bar and about
/// screen, "major.minor" from Cargo.toml's version ("2.30.0" -> "2.30")
pub const PROG_VER_STR: &std::ffi::CStr = match std::ffi::CStr::from_bytes_with_nul(
    concat!(env!("CARGO_PKG_VERSION_MAJOR"), ".", env!("CARGO_PKG_VERSION_MINOR"), "\0").as_bytes(),
) {
    Ok(s) => s,
    Err(_) => panic!("version"),
};

pub const SPRITE_LEFT_LOOP_PIN: i32 = 0;
pub const SPRITE_RIGHT_LOOP_PIN: i32 = 1;
pub const SPRITE_TEXT_CURSOR: i32 = 2;
pub const SPRITE_MOUSE_POINTER: i32 = 3;
pub const SPRITE_NUM: usize = 4;

/// ft2_header.h
pub const VBLANK_HZ: u32 = 60;
/// ft2_sample_ed.h
pub const SAMPLE_AREA_HEIGHT: u16 = 154;
/// ft2_textboxes.h
pub const TEXT_CURSOR_BLINK_RATE: u8 = 6;

// config.specialFlags2
pub const HARDWARE_MOUSE: u8 = 2;
pub const STRETCH_IMAGE: u8 = 4;
// config.windowFlags
pub const WINSIZE_AUTO: u8 = 1;
pub const WINSIZE_1X: u8 = 2;
pub const WINSIZE_2X: u8 = 4;
pub const WINSIZE_3X: u8 = 8;
pub const WINSIZE_4X: u8 = 16;
pub const PIXEL_FILTER: u8 = 32;
pub const FORCE_VSYNC_OFF: u8 = 64;

// SDL2 constants
pub const SDL_WINDOW_FULLSCREEN_DESKTOP: u32 = 0x0000_1001;
pub const SDL_WINDOW_HIDDEN: u32 = 0x0000_0008;
pub const SDL_WINDOW_MINIMIZED: u32 = 0x0000_0040;
pub const SDL_WINDOW_INPUT_FOCUS: u32 = 0x0000_0200;
pub const SDL_WINDOW_ALLOW_HIGHDPI: u32 = 0x0000_2000;
pub const SDL_WINDOWPOS_CENTERED: c_int = 0x2FFF_0000;
pub const SDL_RENDERER_PRESENTVSYNC: u32 = 0x0000_0004;
pub const SDL_PIXELFORMAT_ARGB8888: u32 = 0x1636_2004;
pub const SDL_TEXTUREACCESS_STREAMING: c_int = 1;
pub const SDL_BLENDMODE_NONE: c_int = 0;

// ---------------------------------------------------------------------------
// shared state

/// `SDL_Rect`
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SdlRect {
    pub x: c_int,
    pub y: c_int,
    pub w: c_int,
    pub h: c_int,
}

/// `SDL_DisplayMode`
#[repr(C)]
pub struct SdlDisplayMode {
    pub format: u32,
    pub w: c_int,
    pub h: c_int,
    pub refresh_rate: c_int,
    pub driverdata: *mut c_void,
}

impl SdlDisplayMode {
    fn new() -> Self {
        SdlDisplayMode { format: 0, w: 0, h: 0, refresh_rate: 0, driverdata: std::ptr::null_mut() }
    }
}

/// `SDL_version`
#[repr(C)]
#[derive(Default)]
struct SdlVersion {
    major: u8,
    minor: u8,
    patch: u8,
}

/// `video_t` (ft2_video.h). The SDL objects are opaque pointers.
#[repr(C)]
pub struct Video {
    pub fullscreen: bool,
    pub showFPSCounter: bool,
    pub useCustomRenderRect: bool,
    pub vsync60HzPresent: bool,
    pub windowHidden: bool,
    pub windowModeUpscaleFactor: u8,
    pub renderX: i32,
    pub renderY: i32,
    pub renderW: i32,
    pub renderH: i32,
    pub displayW: i32,
    pub displayH: i32,
    pub windowW: i32,
    pub windowH: i32,
    pub mouseCursorUpscaleFactor: u32,
    pub frameBuffer: *mut u32,
    pub palette: [u32; PAL_NUM],
    pub dMonitorRefreshRate: f64,
    pub dDpiZoomFactorX: f64,
    pub dDpiZoomFactorY: f64,
    pub dMouseXMul: f64,
    pub dMouseYMul: f64,
    #[cfg(windows)]
    pub hWnd: *mut c_void,
    pub vblankHpc: Hpc,
    pub window: *mut c_void,
    pub renderRect: SdlRect,
    pub renderer: *mut c_void,
    pub texture: *mut c_void,
    pub iconSurface: *mut c_void,
}

#[no_mangle]
pub static mut video: Video = unsafe { std::mem::zeroed() };

/// `sprite_t` (private here; the C header's copy is unused outside ft2_video.c)
pub(crate) struct Sprite {
    /// what was under the sprite before it was drawn (w*h pixels)
    refresh: Vec<u32>,
    pub(crate) data: *const u8,
    pub(crate) newX: i16,
    pub(crate) newY: i16,
    x: i16,
    pub(crate) y: i16,
    w: u16,
    h: u16,
}

const SPRITE_INIT: Sprite =
    Sprite { refresh: Vec::new(), data: std::ptr::null(), newX: 0, newY: 0, x: 0, y: 0, w: 0, h: 0 };

pub(crate) static mut sprites: [Sprite; SPRITE_NUM] = [SPRITE_INIT, SPRITE_INIT, SPRITE_INIT, SPRITE_INIT];

static textCursorData: [u8; 12] = [PAL_FORGRND; 12];

static mut songIsModified: bool = false;

// FPS counter (CTRL+SHIFT+F)
const FPS_LINES: i32 = 15;
const FPS_SCAN_FRAMES: u32 = 60;
const FPS_RENDER_W: i32 = 285;
const FPS_RENDER_H: i32 = ((FONT1_CHAR_H as i32 + 1) * FPS_LINES) + 1;
const FPS_RENDER_X: i32 = 2;
const FPS_RENDER_Y: i32 = 2;

static mut avgFramesReady: bool = false;
static mut videoFrameCounter: u32 = 0;
static mut frameStartTime: u64 = 0;
pub(crate) static mut runningFrameDuration: u64 = 0;
pub(crate) static mut dFrameDurationDiv: f64 = 0.0;
static mut dAvgFPS: f64 = 0.0;

// ---------------------------------------------------------------------------
// FFI

extern "C" {
    fn SDL_GetPerformanceCounter() -> u64;
    fn SDL_GetVersion(ver: *mut SdlVersion);
    fn SDL_GetError() -> *const c_char;
    fn SDL_GetWindowFlags(window: *mut c_void) -> u32;
    fn SDL_GetWindowDisplayIndex(window: *mut c_void) -> c_int;
    fn SDL_GetDesktopDisplayMode(displayIndex: c_int, mode: *mut SdlDisplayMode) -> c_int;
    fn SDL_GetWindowSize(window: *mut c_void, w: *mut c_int, h: *mut c_int);
    fn SDL_SetWindowSize(window: *mut c_void, w: c_int, h: c_int);
    fn SDL_SetWindowPosition(window: *mut c_void, x: c_int, y: c_int);
    fn SDL_SetWindowFullscreen(window: *mut c_void, flags: u32) -> c_int;
    fn SDL_SetWindowTitle(window: *mut c_void, title: *const c_char);
    fn SDL_GL_GetDrawableSize(window: *mut c_void, w: *mut c_int, h: *mut c_int);
    fn SDL_CreateWindow(title: *const c_char, x: c_int, y: c_int, w: c_int, h: c_int, flags: u32) -> *mut c_void;
    fn SDL_DestroyWindow(window: *mut c_void);
    #[cfg(target_os = "macos")]
    fn SDL_ShowWindow(window: *mut c_void);
    #[cfg(target_os = "macos")]
    fn SDL_PumpEvents();
    fn SDL_Delay(ms: u32);
    fn SDL_SetHint(name: *const c_char, value: *const c_char) -> c_int;
    fn SDL_CreateRenderer(window: *mut c_void, index: c_int, flags: u32) -> *mut c_void;
    fn SDL_DestroyRenderer(renderer: *mut c_void);
    fn SDL_SetRenderDrawBlendMode(renderer: *mut c_void, mode: c_int) -> c_int;
    fn SDL_SetRenderDrawColor(renderer: *mut c_void, r: u8, g: u8, b: u8, a: u8) -> c_int;
    fn SDL_RenderClear(renderer: *mut c_void) -> c_int;
    fn SDL_RenderCopy(renderer: *mut c_void, texture: *mut c_void, src: *const SdlRect, dst: *const SdlRect) -> c_int;
    fn SDL_RenderPresent(renderer: *mut c_void);
    fn SDL_CreateTexture(renderer: *mut c_void, format: u32, access: c_int, w: c_int, h: c_int) -> *mut c_void;
    fn SDL_DestroyTexture(texture: *mut c_void);
    fn SDL_UpdateTexture(texture: *mut c_void, rect: *const SdlRect, pixels: *const c_void, pitch: c_int) -> c_int;
    fn SDL_SetTextureBlendMode(texture: *mut c_void, mode: c_int) -> c_int;
    fn SDL_ShowCursor(toggle: c_int) -> c_int;



    // not ported yet
    fn getCurrSongFilename() -> *mut c_char;
    fn renderAboutScreenFrame();
    fn moveNibblesPlayers();
}

macro_rules! vread {
    ($place:expr) => {
        std::ptr::read_volatile(std::ptr::addr_of!($place))
    };
}

macro_rules! vwrite {
    ($place:expr, $value:expr) => {
        std::ptr::write_volatile(std::ptr::addr_of_mut!($place), $value)
    };
}

unsafe fn sdl_error() -> String {
    CStr::from_ptr(SDL_GetError()).to_string_lossy().into_owned()
}

/// Shows a message box with `msg` as is (no printf formatting).
unsafe fn error_box(msg: &str) {
    let msg = CString::new(msg.replace('\0', "")).unwrap_or_default();
    showErrorMsg(&msg);
}

unsafe fn display_index() -> c_int {
    let di = SDL_GetWindowDisplayIndex(video.window);
    if di < 0 {
        0 // display 0 (default) on error
    } else {
        di
    }
}

// ---------------------------------------------------------------------------
// FPS counter

#[no_mangle]
pub unsafe extern "C" fn resetFPSCounter() {
    videoFrameCounter = 0;
    runningFrameDuration = 0;
    avgFramesReady = false;
}

#[no_mangle]
pub unsafe extern "C" fn beginFPSCounter() {
    if video.showFPSCounter {
        frameStartTime = SDL_GetPerformanceCounter();
    }
}

#[no_mangle]
pub unsafe extern "C" fn endFPSCounter() {
    if video.showFPSCounter && frameStartTime > 0 {
        runningFrameDuration = runningFrameDuration.wrapping_add(SDL_GetPerformanceCounter().wrapping_sub(frameStartTime));
    }
}

unsafe fn fps_text() -> String {
    let mut ver = SdlVersion::default();
    SDL_GetVersion(&mut ver);

    let mut dRefreshRate = video.dMonitorRefreshRate;
    if dRefreshRate < 0.0 || dRefreshRate > 9999.9 {
        dRefreshRate = 9999.9; // prevent number from overflowing text box
    }

    format!(
        "SDL version: {}.{}.{}\n\
         Frames per second: {:.3}\n\
         Monitor refresh rate: {:.1}Hz (+/-)\n\
         59..61Hz GPU VSync used: {}\n\
         HPC frequency (timer): {:.4}MHz\n\
         Audio frequency: {:.1}kHz (expected {:.1}kHz)\n\
         Audio buffer samples: {} (expected {})\n\
         Render size: {}x{} (offset {},{})\n\
         Disp. size: {}x{} (window: {}x{})\n\
         Render scaling: x={:.4}, y={:.4}\n\
         DPI zoom factors: x={:.4}, y={:.4}\n\
         Mouse pixel-space muls: x={:.4}, y={:.4}\n\
         Relative mouse coords: {},{}\n\
         Absolute mouse coords: {},{}\n\
         Press CTRL+SHIFT+F to close this box.\n",
        ver.major,
        ver.minor,
        ver.patch,
        dAvgFPS,
        dRefreshRate,
        if video.vsync60HzPresent { "yes" } else { "no" },
        hpcFreq.freq64 as f64 / (1000.0 * 1000.0),
        audio.haveFreq as f64 / 1000.0,
        audio.wantFreq as f64 / 1000.0,
        audio.haveSamples as i32, // printed with %d in the C
        audio.wantSamples as i32,
        video.renderW,
        video.renderH,
        video.renderX,
        video.renderY,
        video.displayW,
        video.displayH,
        video.windowW,
        video.windowH,
        video.renderW as f64 / SCREEN_W as f64,
        video.renderH as f64 / SCREEN_H as f64,
        video.dDpiZoomFactorX,
        video.dDpiZoomFactorY,
        video.dMouseXMul,
        video.dMouseYMul,
        mouse.x,
        mouse.y,
        mouse.absX,
        mouse.absY,
    )
}

pub(crate) unsafe fn drawFPSCounter() {
    videoFrameCounter += 1;
    if videoFrameCounter >= FPS_SCAN_FRAMES {
        dAvgFPS = dFrameDurationDiv / runningFrameDuration as f64;
        // prevent number from overflowing text box
        if dAvgFPS < 0.0 || dAvgFPS > 99999999.9999 {
            dAvgFPS = 99999999.9999;
        }

        runningFrameDuration = 0;
        videoFrameCounter = 0;
        avgFramesReady = true;
    }

    let (x, y, w, h) = (FPS_RENDER_X, FPS_RENDER_Y, FPS_RENDER_W, FPS_RENDER_H);
    clearRect((x + 2) as u16, (y + 2) as u16, w as u16, h as u16);
    vLineDouble(x as u16, (y + 1) as u16, (h + 2) as u16, PAL_FORGRND);
    vLineDouble((x + w) as u16, (y + 1) as u16, (h + 2) as u16, PAL_FORGRND);
    hLineDouble((x + 1) as u16, y as u16, w as u16, PAL_FORGRND);
    hLineDouble((x + 1) as u16, (y + h + 2) as u16, w as u16, PAL_FORGRND);

    // if enough frame data isn't collected yet, show a message
    if !avgFramesReady {
        let text = c"Gathering frame information...";
        let textW = textWidth(text.as_ptr()) as i32;
        let tx = x + ((w / 2) - (textW / 2));
        let ty = y + ((h / 2) - (FONT1_CHAR_H as i32 / 2));
        textOut(tx as u16, ty as u16, PAL_FORGRND, text.as_ptr());
        return;
    }

    // (a NaN would print as "NaN" here but "nan" in the C; it needs a refresh
    // rate or timer frequency of NaN, which SDL doesn't give)
    let text = fps_text();

    let mut xPos = (x + 3) as u16;
    let mut yPos = (y + 3) as u16;
    for &b in text.as_bytes() {
        let ch = b as c_char;
        if b == b'\n' {
            yPos = yPos.wrapping_add(FONT1_CHAR_H as u16 + 1);
            xPos = (x + 3) as u16;
            continue;
        }
        charOut(xPos, yPos, PAL_FORGRND, ch);
        xPos = xPos.wrapping_add(charWidth(ch) as u16);
    }

    // framerate tester symbol, ping-pong movement
    const SYMBOL_END: u32 = 115;
    let mut sx = (editor.framesPassed % (SYMBOL_END * 2)) as u16;
    if sx as u32 >= SYMBOL_END {
        sx = (SYMBOL_END * 2) as u16 - sx;
    }
    charOut(164 + sx, 16, PAL_FORGRND, b'*' as c_char);
}

// ---------------------------------------------------------------------------
// frame output

/// Tests: called at the end of every flipFrame() (drives modal loops frame by frame).
#[cfg(test)]
pub(crate) static mut FLIP_HOOK: Option<unsafe fn()> = None;

/// Where sprite `i` was last drawn (getSpritePosX()).
#[cfg(test)]
pub(crate) unsafe fn test_set_sprite_x(i: usize, x: i16) {
    sprites[i].x = x;
}

#[no_mangle]
pub unsafe extern "C" fn flipFrame() {
    let windowFlags = SDL_GetWindowFlags(video.window);
    let minimized = windowFlags & SDL_WINDOW_MINIMIZED != 0;

    renderSprites();

    if video.showFPSCounter {
        drawFPSCounter();
    }

    SDL_UpdateTexture(video.texture, std::ptr::null(), video.frameBuffer as *const c_void, (SCREEN_W * 4) as c_int);

    // SDL 2.0.14 bug on Windows (?): this consumes ever-increasing memory if the program is minimized
    if !minimized {
        SDL_RenderClear(video.renderer);
    }

    let dst = if video.useCustomRenderRect { &video.renderRect as *const SdlRect } else { std::ptr::null() };
    SDL_RenderCopy(video.renderer, video.texture, std::ptr::null(), dst);
    SDL_RenderPresent(video.renderer);

    eraseSprites();

    if !video.vsync60HzPresent {
        // no VSync: crude thread sleeping to sync to ~60Hz
        hpc_Wait(&mut video.vblankHpc);
    } else {
        // VSync can unexpectedly get inactive in certain scenarios; force thread sleeping if so
        #[cfg(target_os = "macos")]
        // macOS: VSync gets disabled if the window is 100% covered by another window
        let vsync_off = minimized || windowFlags & SDL_WINDOW_INPUT_FOCUS == 0;
        #[cfg(all(unix, not(target_os = "macos")))]
        // *NIX: VSync can get disabled in fullscreen mode on some systems (a hack, as in the C)
        let vsync_off = minimized || video.fullscreen;
        #[cfg(not(unix))]
        let vsync_off = minimized;

        if vsync_off {
            hpc_Wait(&mut video.vblankHpc);
        }
    }

    editor.framesPassed = editor.framesPassed.wrapping_add(1);

    #[cfg(test)]
    if let Some(hook) = FLIP_HOOK {
        hook();
    }

    // Reset the audio/video sync timestamp every half an hour, to prevent sync
    // drifting after hours of playing a song without a song stop in-between.
    if editor.framesPassed >= VBLANK_HZ * 60 * 30 {
        vwrite!(audio.resetSyncTickTimeFlag, true);
    }
}

// ---------------------------------------------------------------------------
// window size and fullscreen

unsafe fn updateRenderSizeVars() {
    let mut dm = SdlDisplayMode::new();
    SDL_GetDesktopDisplayMode(display_index(), &mut dm);
    video.displayW = dm.w;
    video.displayH = dm.h;

    SDL_GetWindowSize(video.window, &mut video.windowW, &mut video.windowH);
    video.renderX = 0;
    video.renderY = 0;
    video.useCustomRenderRect = false;

    // DPI zoom factors (Retina Macs etc.; 1.0 if no zoom)
    let update_dpi_factors = || {
        let (mut widthInPixels, mut heightInPixels) = (0, 0);
        SDL_GL_GetDrawableSize(video.window, &mut widthInPixels, &mut heightInPixels);
        video.dDpiZoomFactorX = widthInPixels as f64 / video.windowW as f64;
        video.dDpiZoomFactorY = heightInPixels as f64 / video.windowH as f64;
    };

    if video.fullscreen {
        if config.specialFlags2 & STRETCH_IMAGE != 0 {
            // "stretched out" windowed fullscreen
            video.renderW = video.windowW;
            video.renderH = video.windowH;
            update_dpi_factors();
        } else {
            // centered windowed fullscreen, with pixel-perfect integer upscaling
            let maxUpscaleFactor = (video.windowW / SCREEN_W as i32).min(video.windowH / SCREEN_H as i32);
            video.renderW = SCREEN_W as i32 * maxUpscaleFactor;
            video.renderH = SCREEN_H as i32 * maxUpscaleFactor;
            video.renderX = (video.windowW - video.renderW) / 2;
            video.renderY = (video.windowH - video.renderH) / 2;
            update_dpi_factors();

            video.renderRect = SdlRect {
                x: (video.renderX as f64 * video.dDpiZoomFactorX).floor() as i32,
                y: (video.renderY as f64 * video.dDpiZoomFactorY).floor() as i32,
                w: (video.renderW as f64 * video.dDpiZoomFactorX).floor() as i32,
                h: (video.renderH as f64 * video.dDpiZoomFactorY).floor() as i32,
            };
            video.useCustomRenderRect = true; // use these destination coordinates in SDL_RenderCopy()
        }
    } else {
        // windowed mode
        SDL_GetWindowSize(video.window, &mut video.renderW, &mut video.renderH);
        update_dpi_factors();
    }

    // "hardware mouse" calculations
    video.mouseCursorUpscaleFactor =
        (video.renderW / SCREEN_W as i32).min(video.renderH / SCREEN_H as i32) as u32;
    createMouseCursors();
}

#[no_mangle]
pub unsafe extern "C" fn enterFullscreen() {
    SDL_SetWindowFullscreen(video.window, SDL_WINDOW_FULLSCREEN_DESKTOP);
    SDL_Delay(15); // fixes possible issues

    updateRenderSizeVars();
    updateMouseScaling();
    setMousePosToCenter();
}

#[no_mangle]
pub unsafe extern "C" fn leaveFullscreen() {
    SDL_SetWindowFullscreen(video.window, 0);
    SDL_Delay(15); // fixes possible issues

    setWindowSizeFromConfig(false);
    let f = video.windowModeUpscaleFactor as c_int;
    SDL_SetWindowSize(video.window, SCREEN_W as c_int * f, SCREEN_H as c_int * f);

    updateRenderSizeVars();
    updateMouseScaling();
    setMousePosToCenter();

    // can be required on Linux (or else the window keeps moving down every time you leave fullscreen)
    #[cfg(all(unix, not(target_os = "macos")))]
    SDL_SetWindowPosition(video.window, SDL_WINDOWPOS_CENTERED, SDL_WINDOWPOS_CENTERED);
}

#[no_mangle]
pub unsafe extern "C" fn toggleFullscreen() {
    video.fullscreen = !video.fullscreen;
    if video.fullscreen {
        enterFullscreen();
    } else {
        leaveFullscreen();
    }
}

#[no_mangle]
pub unsafe extern "C" fn setWindowSizeFromConfig(updateRenderer: bool) {
    const MAX_UPSCALE_FACTOR: u8 = 16; // 10112x6400 - ought to be good enough for many years to come

    let oldUpscaleFactor = video.windowModeUpscaleFactor;
    let windowFlags = config.windowFlags;
    if windowFlags & WINSIZE_AUTO != 0 {
        let mut dm = SdlDisplayMode::new();
        video.windowModeUpscaleFactor = if SDL_GetDesktopDisplayMode(display_index(), &mut dm) == 0 {
            // the biggest upscaling factor that fits on screen; the height test is slightly
            // taller because of window title, window borders and taskbar/menu/dock.
            // 1x if nothing fits (it won't fit, but use 1x anyway).
            (1..=MAX_UPSCALE_FACTOR)
                .rev()
                .find(|&i| {
                    let i = i as c_int;
                    dm.w >= SCREEN_W as c_int * i && dm.h >= (SCREEN_H as c_int + 64) * i
                })
                .unwrap_or(1)
        } else {
            1 // couldn't get screen resolution
        };
    } else if windowFlags & WINSIZE_1X != 0 {
        video.windowModeUpscaleFactor = 1;
    } else if windowFlags & WINSIZE_2X != 0 {
        video.windowModeUpscaleFactor = 2;
    } else if windowFlags & WINSIZE_3X != 0 {
        video.windowModeUpscaleFactor = 3;
    } else if windowFlags & WINSIZE_4X != 0 {
        video.windowModeUpscaleFactor = 4;
    }

    if updateRenderer {
        let f = video.windowModeUpscaleFactor as c_int;
        SDL_SetWindowSize(video.window, SCREEN_W as c_int * f, SCREEN_H as c_int * f);

        if oldUpscaleFactor != video.windowModeUpscaleFactor {
            SDL_SetWindowPosition(video.window, SDL_WINDOWPOS_CENTERED, SDL_WINDOWPOS_CENTERED);
        }

        updateRenderSizeVars();
        updateMouseScaling();
        setMousePosToCenter();
    }
}

/// The window title for the current song name (None: untitled).
fn window_title(songName: Option<&[u8]>, modified: bool, version: &[u8]) -> Vec<u8> {
    let mut t = b"Fasttracker II clone v".to_vec();
    t.extend_from_slice(version);
    t.extend_from_slice(b" - \"");
    match songName {
        // the C truncates the name to 127 bytes
        Some(name) => t.extend_from_slice(&name[..name.len().min(127)]),
        None => t.extend_from_slice(b"untitled"),
    }
    t.push(b'"');
    if modified {
        t.extend_from_slice(b" (unsaved)");
    }
    t
}

#[no_mangle]
pub unsafe extern "C" fn updateWindowTitle(forceUpdate: bool) {
    if !forceUpdate && songIsModified == song.isModified {
        return; // window title is already set to the same
    }

    let songTitle = getCurrSongFilename();
    let name = (!songTitle.is_null()).then(|| CStr::from_ptr(songTitle).to_bytes());
    let version = PROG_VER_STR.to_bytes();
    let title = CString::new(window_title(name, song.isModified, version)).unwrap_or_default();

    SDL_SetWindowTitle(video.window, title.as_ptr());
    songIsModified = song.isModified;
}

// ---------------------------------------------------------------------------
// setup and teardown

#[no_mangle]
pub unsafe extern "C" fn recreateTexture() -> bool {
    if !video.texture.is_null() {
        SDL_DestroyTexture(video.texture);
        video.texture = std::ptr::null_mut();
    }

    let quality = if config.windowFlags & PIXEL_FILTER != 0 { c"best" } else { c"nearest" };
    SDL_SetHint(c"SDL_RENDER_SCALE_QUALITY".as_ptr(), quality.as_ptr());

    // SDL_PIXELFORMAT_ARGB8888 is the fastest mode when using texture streaming
    video.texture = SDL_CreateTexture(
        video.renderer,
        SDL_PIXELFORMAT_ARGB8888,
        SDL_TEXTUREACCESS_STREAMING,
        SCREEN_W as c_int,
        SCREEN_H as c_int,
    );
    if video.texture.is_null() {
        error_box(&format!(
            "Couldn't create a {SCREEN_W}x{SCREEN_H} GPU texture:\n\"{}\"\n\nIs your GPU (+ driver) too old?",
            sdl_error()
        ));
        return false;
    }

    // disable alpha blending, as we store the palette number in the MSB (0xXX000000)
    SDL_SetTextureBlendMode(video.texture, SDL_BLENDMODE_NONE);
    true
}

#[no_mangle]
pub unsafe extern "C" fn setupWindow() -> bool {
    video.vsync60HzPresent = false;

    #[allow(unused_mut)]
    let mut windowFlags = SDL_WINDOW_ALLOW_HIGHDPI;
    #[cfg(any(target_os = "macos", windows))] // yet another quirk!
    {
        windowFlags |= SDL_WINDOW_HIDDEN;
    }

    setWindowSizeFromConfig(false);

    let mut dm = SdlDisplayMode::new();
    SDL_GetDesktopDisplayMode(display_index(), &mut dm);
    video.dMonitorRefreshRate = dm.refresh_rate as f64;

    SDL_SetHint(c"SDL_VIDEO_X11_NET_WM_BYPASS_COMPOSITOR".as_ptr(), c"0".as_ptr());

    if (59..=61).contains(&dm.refresh_rate) {
        video.vsync60HzPresent = true;
    }
    if config.windowFlags & FORCE_VSYNC_OFF != 0 {
        video.vsync60HzPresent = false;
    }

    let f = video.windowModeUpscaleFactor as c_int;
    video.window = SDL_CreateWindow(
        c"".as_ptr(),
        SDL_WINDOWPOS_CENTERED,
        SDL_WINDOWPOS_CENTERED,
        SCREEN_W as c_int * f,
        SCREEN_H as c_int * f,
        windowFlags,
    );
    if video.window.is_null() {
        error_box(&format!("Couldn't create SDL window:\n{}", sdl_error()));
        return false;
    }

    #[cfg(target_os = "macos")] // needed here on macOS, for reasons the C's author has forgotten
    {
        SDL_PumpEvents();
        SDL_ShowWindow(video.window);
    }

    updateWindowTitle(true);
    true
}

#[no_mangle]
pub unsafe extern "C" fn setupRenderer() -> bool {
    let mut rendererFlags = 0;
    if video.vsync60HzPresent {
        rendererFlags |= SDL_RENDERER_PRESENTVSYNC;
    }

    video.renderer = SDL_CreateRenderer(video.window, -1, rendererFlags);
    if video.renderer.is_null() {
        if video.vsync60HzPresent {
            // try again without vsync
            video.vsync60HzPresent = false;
            rendererFlags &= !SDL_RENDERER_PRESENTVSYNC;
            video.renderer = SDL_CreateRenderer(video.window, -1, rendererFlags);
        }

        if video.renderer.is_null() {
            error_box(&format!(
                "Couldn't create SDL renderer:\n\"{}\"\n\nIs your GPU (+ driver) too old?",
                sdl_error()
            ));
            return false;
        }
    }

    SDL_SetRenderDrawBlendMode(video.renderer, SDL_BLENDMODE_NONE);

    if !recreateTexture() {
        // (recreateTexture() already showed this; the C shows it twice too)
        error_box(&format!(
            "Couldn't create a {SCREEN_W}x{SCREEN_H} GPU texture:\n\"{}\"\n\nIs your GPU (+ driver) too old?",
            sdl_error()
        ));
        return false;
    }

    // framebuffer used by SDL (for the texture). Allocated with malloc(), as
    // the C frees it in places, and zeroed (the C left it uninitialized).
    video.frameBuffer = libc_calloc(SCREEN_W * SCREEN_H, 4) as *mut u32;
    if video.frameBuffer.is_null() {
        error_box("Not enough memory!");
        return false;
    }

    if !setupSprites() {
        return false;
    }

    updateRenderSizeVars();
    updateMouseScaling();

    SDL_ShowCursor((config.specialFlags2 & HARDWARE_MOUSE != 0) as c_int);
    SDL_SetRenderDrawColor(video.renderer, 0, 0, 0, 255);

    // for the CTRL+SHIFT+F info box
    dFrameDurationDiv = (1000.0 * FPS_SCAN_FRAMES as f64) / hpcFreq.dFreqMulMs;

    true
}

extern "C" {
    #[link_name = "calloc"]
    fn libc_calloc(n: usize, size: usize) -> *mut c_void;
    #[link_name = "free"]
    fn libc_free(p: *mut c_void);
}

#[no_mangle]
pub unsafe extern "C" fn closeVideo() {
    if !video.texture.is_null() {
        SDL_DestroyTexture(video.texture);
        video.texture = std::ptr::null_mut();
    }
    if !video.renderer.is_null() {
        SDL_DestroyRenderer(video.renderer);
        video.renderer = std::ptr::null_mut();
    }
    if !video.window.is_null() {
        SDL_DestroyWindow(video.window);
        video.window = std::ptr::null_mut();
    }
    if !video.frameBuffer.is_null() {
        libc_free(video.frameBuffer as *mut c_void);
        video.frameBuffer = std::ptr::null_mut();
    }
}

// ---------------------------------------------------------------------------
// sprites

unsafe fn sprite(i: i32) -> Option<&'static mut Sprite> {
    sprites.get_mut(usize::try_from(i).ok()?)
}

#[no_mangle]
pub unsafe extern "C" fn setupSprites() -> bool {
    for s in sprites.iter_mut() {
        *s = SPRITE_INIT;
        s.x = i16::MAX;
        s.y = i16::MAX;
    }

    let set = |i: i32, data: *const u8, w: u16, h: u16| {
        let s = &mut sprites[i as usize];
        s.data = data;
        s.w = w;
        s.h = h;
    };
    set(SPRITE_MOUSE_POINTER, bmp.mouseCursors, MOUSE_CURSOR_W, MOUSE_CURSOR_H);
    set(SPRITE_LEFT_LOOP_PIN, loop_pin(0), 16, SAMPLE_AREA_HEIGHT);
    set(SPRITE_RIGHT_LOOP_PIN, loop_pin(2), 16, SAMPLE_AREA_HEIGHT);
    set(SPRITE_TEXT_CURSOR, textCursorData.as_ptr(), 1, 12);

    for i in 0..SPRITE_NUM as i32 {
        hideSprite(i);
    }

    // refresh buffers (what's under each sprite, to erase it after the frame)
    for s in sprites.iter_mut() {
        s.refresh = vec![0; s.w as usize * s.h as usize];
    }
    true
}

/// Loop pin graphics `n` (0/1: left normal/clicked, 2/3: right)
unsafe fn loop_pin(n: usize) -> *const u8 {
    bmp.loopPins.wrapping_add(n * (154 * 16))
}

#[no_mangle]
pub unsafe extern "C" fn changeSpriteData(sprite_: i32, data: *const u8) {
    if let Some(s) = sprite(sprite_) {
        s.data = data;
        s.refresh.fill(0);
    }
}

#[no_mangle]
pub unsafe extern "C" fn freeSprites() {
    for s in sprites.iter_mut() {
        s.refresh = Vec::new();
    }
}

#[no_mangle]
pub unsafe extern "C" fn setLeftLoopPinState(clicked: bool) {
    changeSpriteData(SPRITE_LEFT_LOOP_PIN, loop_pin(if clicked { 1 } else { 0 }));
}

#[no_mangle]
pub unsafe extern "C" fn setRightLoopPinState(clicked: bool) {
    changeSpriteData(SPRITE_RIGHT_LOOP_PIN, loop_pin(if clicked { 3 } else { 2 }));
}

#[no_mangle]
pub unsafe extern "C" fn getSpritePosX(sprite_: i32) -> i32 {
    sprite(sprite_).map_or(0, |s| s.x as i32)
}

#[no_mangle]
pub unsafe extern "C" fn setSpritePos(sprite_: i32, x: i32, y: i32) {
    if let Some(s) = sprite(sprite_) {
        s.newX = x as i16;
        s.newY = y as i16;
    }
}

#[no_mangle]
pub unsafe extern "C" fn hideSprite(sprite_: i32) {
    if let Some(s) = sprite(sprite_) {
        s.newX = SCREEN_W as i16;
    }
}

unsafe fn frame_buffer() -> Option<&'static mut [u32]> {
    (!video.frameBuffer.is_null()).then(|| std::slice::from_raw_parts_mut(video.frameBuffer, SCREEN_W * SCREEN_H))
}

#[no_mangle]
pub unsafe extern "C" fn eraseSprites() {
    let Some(fb) = frame_buffer() else { return };

    // erasing must be done in reverse order
    for s in sprites.iter().rev() {
        let (sx, sy) = (s.x as i32, s.y as i32);
        if sx >= SCREEN_W as i32 || sy >= SCREEN_H as i32 {
            continue; // sprite is hidden
        }

        let (mut sw, mut sh) = (s.w as i32, s.h as i32);
        let (sx, sy) = (sx.max(0), sy.max(0));
        sw += (s.x as i32).min(0); // negative x/y: skip the part off-screen
        sh += (s.y as i32).min(0);

        // x/y clipping
        if sx + sw >= SCREEN_W as i32 {
            sw = SCREEN_W as i32 - sx;
        }
        if sy + sh >= SCREEN_H as i32 {
            sh = SCREEN_H as i32 - sy;
        }
        if sw <= 0 || sh <= 0 {
            continue;
        }

        for y in 0..sh as usize {
            let src = y * s.w as usize;
            let dst = (sy as usize + y) * SCREEN_W + sx as usize;
            let (Some(src), Some(dst)) = (s.refresh.get(src..src + sw as usize), fb.get_mut(dst..dst + sw as usize))
            else {
                continue;
            };
            dst.copy_from_slice(src);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum SpriteKind {
    Normal,
    /// mouse pointer over a text box: inverted-looking colors
    TextBoxPointer,
    /// right loop pin: its marker line isn't drawn over the left pin's thumb
    RightLoopPin,
}

/// Draws sprite `s` at its (already updated) x/y, saving what's under it.
/// `clip_y`: handle negative y and clip at the bottom (the loop pins don't).
unsafe fn draw_sprite(fb: &mut [u32], s: &mut Sprite, kind: SpriteKind, clip_y: bool) {
    if s.refresh.len() < s.w as usize * s.h as usize {
        return; // setupSprites() wasn't called, or freeSprites() was
    }
    let (mut sx, mut sy) = (s.x as i32, s.y as i32);
    let (mut sw, mut sh) = (s.w as i32, s.h as i32);
    let mut src = s.data;

    // negative x/y: skip the part off-screen
    if sx < 0 {
        sw += sx;
        src = src.wrapping_offset(-sx as isize);
        sx = 0;
    }
    if clip_y && sy < 0 {
        sh += sy;
        src = src.wrapping_offset(-sy as isize * s.w as isize);
        sy = 0;
    }
    if sw <= 0 || sh <= 0 {
        return; // sprite is hidden
    }

    // x/y clipping
    if sx + sw >= SCREEN_W as i32 {
        sw = SCREEN_W as i32 - sx;
    }
    if clip_y && sy + sh >= SCREEN_H as i32 {
        sh = SCREEN_H as i32 - sy;
    }

    let palette = &video.palette;
    let textMarkColor = palette[PAL_TEXTMRK as usize];
    for y in 0..sh as usize {
        let row = sy as isize + y as isize;
        if !(0..SCREEN_H as isize).contains(&row) {
            continue; // off-screen (only possible for the loop pins; the C wrote out of bounds)
        }
        let dst_row = row as usize * SCREEN_W + sx as usize;
        let src_row = src.wrapping_add(y * s.w as usize);
        let clr_row = y * s.w as usize;

        for x in 0..sw as usize {
            let dst = &mut fb[dst_row + x];
            s.refresh[clr_row + x] = *dst; // fill clear buffer

            let p = *src_row.add(x);
            if p == PAL_TRANSPR {
                continue;
            }
            match kind {
                SpriteKind::TextBoxPointer => {
                    // color depends on the content under it
                    *dst = if *dst & 0x00FF_FFFF == 0 || *dst == textMarkColor { 0xB3DBF6 } else { 0x004ECE };
                }
                SpriteKind::RightLoopPin if y < 9 && p == PAL_LOOPPIN => {
                    // don't draw the marker line on top of the left loop pin's thumb graphics
                    let pal = (*dst >> 24) as u8;
                    if pal != PAL_DESKTOP && pal != PAL_DSKTOP1 && pal != PAL_DSKTOP2 {
                        *dst = palette.get(p as usize).copied().unwrap_or(0);
                    }
                }
                _ => *dst = palette.get(p as usize).copied().unwrap_or(0),
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn renderSprites() {
    let Some(fb) = frame_buffer() else { return };

    for (i, s) in sprites.iter_mut().enumerate() {
        let i = i as i32;
        if i == SPRITE_LEFT_LOOP_PIN || i == SPRITE_RIGHT_LOOP_PIN {
            continue; // these need special drawing (renderLoopPins())
        }

        // don't render the text edit cursor if the window is inactive
        if i == SPRITE_TEXT_CURSOR && SDL_GetWindowFlags(video.window) & SDL_WINDOW_INPUT_FOCUS == 0 {
            continue;
        }

        s.x = s.newX;
        s.y = s.newY;
        if s.x as i32 >= SCREEN_W as i32 || s.y as i32 >= SCREEN_H as i32 || s.data.is_null() {
            continue; // sprite is hidden
        }

        let kind = if mouse.mouseOverTextBox && i == SPRITE_MOUSE_POINTER {
            SpriteKind::TextBoxPointer
        } else {
            SpriteKind::Normal
        };
        draw_sprite(fb, s, kind, true);
    }
}

#[no_mangle]
pub unsafe extern "C" fn renderLoopPins() {
    let Some(fb) = frame_buffer() else { return };

    for (i, kind) in [(SPRITE_LEFT_LOOP_PIN, SpriteKind::Normal), (SPRITE_RIGHT_LOOP_PIN, SpriteKind::RightLoopPin)] {
        let s = &mut sprites[i as usize];
        s.x = s.newX;
        s.y = s.newY;
        if (s.x as i32) < SCREEN_W as i32 && !s.data.is_null() {
            draw_sprite(fb, s, kind, false);
        }
    }
}

// ---------------------------------------------------------------------------
// per-frame redrawing

#[no_mangle]
pub unsafe extern "C" fn handleRedrawing() {
    if !ui.configScreenShown && !ui.helpScreenShown {
        if ui.aboutScreenShown {
            renderAboutScreenFrame();
        } else if ui.nibblesShown {
            if editor.NI_Play {
                moveNibblesPlayers();
            }
        } else {
            if ui.updatePosSections {
                ui.updatePosSections = false;
                if !ui.diskOpShown {
                    drawPosSections();
                }
            }

            if ui.updatePosEdScrollBar {
                ui.updatePosEdScrollBar = false;
                setScrollBarPos(SB_POS_ED, song.songPos as u32, false);
                setScrollBarEnd(SB_POS_ED, ((song.songLength as i32 - 1) + 5) as u32);
            }
            if !ui.diskOpShown {
                drawPlaybackTime();
            }

            if !ui.extendedPatternEditor {
                if ui.sampleEditorExtShown {
                    handleSampleEditorExtRedrawing();
                } else if ui.scopesShown {
                    crate::scopes::ft2_scopes::drawScopes();
                }
            }
        }
    }
    drawReplayerData();

    if ui.instEditorShown {
        handleInstEditorRedrawing();
    } else if ui.sampleEditorShown {
        handleSamplerRedrawing();
    }

    // blink the text edit cursor
    if editor.editTextFlag && mouse.lastEditBox != -1 {
        let txt = std::ptr::addr_of_mut!(textBoxes[(mouse.lastEditBox as usize).min(NUM_TEXTBOXES - 1)]);
        if (editor.textCursorBlinkCounter as i32) < 256 / 2
            && !textIsMarked()
            && !(mouse.leftButtonPressed | mouse.rightButtonPressed)
        {
            // show text cursor
            setSpritePos(SPRITE_TEXT_CURSOR, getTextCursorX(txt) as i32, getTextCursorY(txt) as i32 - 1);
        } else {
            hideSprite(SPRITE_TEXT_CURSOR);
        }
        editor.textCursorBlinkCounter = editor.textCursorBlinkCounter.wrapping_add(TEXT_CURSOR_BLINK_RATE);
    }
    if vread!(editor.busy) {
        animateBusyMouse();
    }
    renderLoopPins();
}

/// The position editor's numbers and the play mode text.
unsafe fn drawPosSections() {
    drawSongLoopStart();
    drawSongLength();
    drawPosEdNums(editor.songPos);
    drawEditPattern(editor.editPattern);
    drawPatternLength(editor.editPattern);
    drawSongBPM(editor.BPM);
    drawSongSpeed(editor.speed);
    drawGlobalVol(editor.globalVolume as u16);

    if !songPlaying || vread!(editor.wavIsRendering) {
        setScrollBarPos(SB_POS_ED, editor.songPos as u32, false);
    }

    // current mode text
    let str = match playMode {
        PLAYMODE_PATT => Some(c"> Play ptn. <"),
        PLAYMODE_EDIT => Some(c"> Editing <"),
        PLAYMODE_RECSONG => Some(c"> Rec. sng. <"),
        PLAYMODE_RECPATT => Some(c"> Rec. ptn. <"),
        _ => None,
    };

    let mut areaWidth: u16 = 102;
    let maxStrWidth: u16 = 76; // wide enough
    let mut x: u16 = 101;
    let mut y: u16 = 80;
    if ui.extendedPatternEditor {
        y = 56;
        areaWidth = 443;
    }

    // clear area
    let clrX = x + ((areaWidth - maxStrWidth) / 2);
    fillRect(clrX, y, maxStrWidth, FONT1_CHAR_H as u16 + 1, PAL_DESKTOP);

    if let Some(str) = str {
        x = (x as i32 + (areaWidth as i32 - textWidth(str.as_ptr()) as i32) / 2) as u16;
        textOut(x, y, PAL_FORGRND, str.as_ptr());
    }
}

unsafe fn drawReplayerData() {
    if songPlaying {
        if ui.drawReplayerPianoFlag {
            ui.drawReplayerPianoFlag = false;
            if ui.instEditorShown && !chSyncEntry.is_null() {
                drawPiano(chSyncEntry);
            }
        }

        let drawPosText = !(ui.configScreenShown
            || ui.nibblesShown
            || ui.helpScreenShown
            || ui.aboutScreenShown
            || ui.diskOpShown);

        if drawPosText {
            if ui.drawBPMFlag {
                ui.drawBPMFlag = false;
                drawSongBPM(editor.BPM);
            }
            if ui.drawSpeedFlag {
                ui.drawSpeedFlag = false;
                drawSongSpeed(editor.speed);
            }
            if ui.drawGlobVolFlag {
                ui.drawGlobVolFlag = false;
                drawGlobalVol(editor.globalVolume as u16);
            }
            if ui.drawPosEdFlag {
                ui.drawPosEdFlag = false;
                drawPosEdNums(editor.songPos);
                setScrollBarPos(SB_POS_ED, editor.songPos as u32, false);
            }
            if ui.drawPattNumLenFlag {
                ui.drawPattNumLenFlag = false;
                drawEditPattern(editor.editPattern);
                drawPatternLength(editor.editPattern);
            }
        }
    } else if ui.instEditorShown {
        drawPiano(std::ptr::null_mut());
    }

    // pattern data updates
    if ui.updatePatternEditor {
        ui.updatePatternEditor = false;
        if ui.patternEditorShown {
            writePattern(editor.row as i32, editor.editPattern as i32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        let t = |n: Option<&[u8]>, m| String::from_utf8(window_title(n, m, b"2.30")).unwrap();
        assert_eq!(t(None, false), "Fasttracker II clone v2.30 - \"untitled\"");
        assert_eq!(t(None, true), "Fasttracker II clone v2.30 - \"untitled\" (unsaved)");
        assert_eq!(t(Some(b"a.xm"), true), "Fasttracker II clone v2.30 - \"a.xm\" (unsaved)");
        let long = [b'x'; 300];
        assert_eq!(window_title(Some(&long), false, b"2.30").len(), 30 + 127 + 1);
    }
}
