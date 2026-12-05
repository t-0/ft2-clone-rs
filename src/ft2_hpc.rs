//! Hardware Performance Counter delay routines (port of `ft2_hpc.c`).
//!
//! These are made for specific use cases (the 60Hz vblank loop and the
//! scope thread). `hpc_SetDurationInHz()` has some overhead, so keep one
//! `Hpc` per delay value and set its duration once at init rather than
//! every time you want to delay.

#![allow(non_snake_case, non_upper_case_globals)]

const DURATION_FRAC_BITS: u32 = 56; // more makes little sense
const DURATION_FRAC_SCALE: u64 = 1 << DURATION_FRAC_BITS;
const DURATION_FRAC_MASK: u64 = DURATION_FRAC_SCALE - 1;

/// `hpcFreq_t`
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HpcFreq {
    pub freq64: u64,
    pub dFreqMulMicro: f64,
    pub dFreqMulMs: f64,
}

/// `hpc_t`
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Hpc {
    pub durationInt: u64,
    pub durationFrac: u64,
    pub endTimeInt: u64,
    pub endTimeFrac: u64,
    pub frameCounter: u64,
    pub resetFrame: u64,
}

/// Performance counter frequency. Written once by `hpc_Init()` before any
/// other thread starts; read directly by C (video, audio, replayer).
#[no_mangle]
pub static mut hpcFreq: HpcFreq = HpcFreq { freq64: 0, dFreqMulMicro: 0.0, dFreqMulMs: 0.0 };

extern "C" {
    fn SDL_GetPerformanceFrequency() -> u64;
    fn SDL_GetPerformanceCounter() -> u64;
}

#[inline]
fn freq() -> HpcFreq {
    // SAFETY: only written in hpc_Init(), before any reader exists.
    unsafe { std::ptr::addr_of!(hpcFreq).read() }
}

#[no_mangle]
pub extern "C" fn hpc_Init() {
    sleep::init();

    let freq64 = unsafe { SDL_GetPerformanceFrequency() };
    let dFreq = freq64 as f64;
    let f = HpcFreq {
        freq64,
        dFreqMulMs: 1000.0 / dFreq,
        dFreqMulMicro: (1000.0 * 1000.0) / dFreq,
    };
    // SAFETY: see `hpcFreq`.
    unsafe { std::ptr::addr_of_mut!(hpcFreq).write(f) };
}

/// Duration math, separated from the global so it can be tested.
fn set_duration_in_hz(hpc: &mut Hpc, freq64: u64, dHz: f64) {
    let dTickTime = freq64 as f64 / dHz;
    let dTimeInt = dTickTime.trunc();
    let dTimeFrac = dTickTime - dTimeInt;

    hpc.durationInt = dTimeInt as u32 as u64; // C stores it via (uint32_t)
    hpc.durationFrac = (dTimeFrac * DURATION_FRAC_SCALE as f64) as u64;
    hpc.resetFrame = (dHz * (60.0 * 30.0)) as u64; // reset counters every half an hour
}

/// Advance the end time by one period (int + 56-bit fraction).
/// Returns true when the counters are due for a reset.
fn advance(hpc: &mut Hpc) -> bool {
    hpc.endTimeInt = hpc.endTimeInt.wrapping_add(hpc.durationInt);

    hpc.endTimeFrac += hpc.durationFrac;
    if hpc.endTimeFrac >= DURATION_FRAC_SCALE {
        hpc.endTimeFrac &= DURATION_FRAC_MASK;
        hpc.endTimeInt = hpc.endTimeInt.wrapping_add(1);
    }

    /* The counter ("endTimeInt") can accumulate major errors after a couple of hours,
    ** since each frame is not happening at perfect intervals. To fix this, reset the
    ** counter's int & frac once every half an hour. We should only get up to one frame
    ** of jitter while they are resetting, then it's back to normal.
    */
    hpc.frameCounter += 1;
    if hpc.frameCounter >= hpc.resetFrame {
        hpc.frameCounter = 0;
        return true;
    }
    false
}

/// # Safety
/// `hpc` must be a valid pointer to an `hpc_t`.
#[no_mangle]
pub unsafe extern "C" fn hpc_SetDurationInHz(hpc: *mut Hpc, dHz: f64) {
    set_duration_in_hz(&mut *hpc, freq().freq64, dHz);
}

/// # Safety
/// `hpc` must be a valid pointer to an `hpc_t`.
#[no_mangle]
pub unsafe extern "C" fn hpc_SetDurationInMs(hpc: *mut Hpc, dMs: f64) {
    hpc_SetDurationInHz(hpc, 1000.0 / dMs);
}

/// # Safety
/// `hpc` must be a valid pointer to an `hpc_t`.
#[no_mangle]
pub unsafe extern "C" fn hpc_ResetCounters(hpc: *mut Hpc) {
    let hpc = &mut *hpc;
    hpc.endTimeInt = SDL_GetPerformanceCounter().wrapping_add(hpc.durationInt);
    hpc.endTimeFrac = hpc.durationFrac;
}

/// Sleep until the current period's end time, then schedule the next one.
///
/// # Safety
/// `hpc` must be a valid pointer to an `hpc_t`.
#[no_mangle]
pub unsafe extern "C" fn hpc_Wait(hpc: *mut Hpc) {
    sleep::ensure_timer_resolution();

    let h = &mut *hpc;
    let currTime64 = SDL_GetPerformanceCounter();
    if currTime64 < h.endTimeInt {
        let timeLeft32 = (h.endTimeInt - currTime64).min(i32::MAX as u64) as i32;

        let microSecsLeft = ((timeLeft32 as f64 * freq().dFreqMulMicro) + 0.5) as i32; // rounded
        if microSecsLeft > 0 {
            sleep::usleep(microSecsLeft);
        }
    }

    if advance(h) {
        hpc_ResetCounters(hpc);
    }
}

#[cfg(not(windows))]
mod sleep {
    pub fn init() {}

    pub fn ensure_timer_resolution() {}

    pub fn usleep(usec: i32) {
        std::thread::sleep(std::time::Duration::from_micros(usec as u64));
    }
}

#[cfg(windows)]
mod sleep {
    //! `usleep()` via `NtDelayExecution()` (falls back to `Sleep()`), plus
    //! raising the system timer resolution to 0.5ms, which is confirmed to
    //! improve both.

    use std::ffi::c_void;
    use std::sync::OnceLock;

    const STATUS_SUCCESS: i32 = 0;

    type NtDelayExecution = unsafe extern "system" fn(alertable: i32, interval: *mut i64) -> i32;
    type NtQueryTimerResolution = unsafe extern "system" fn(min: *mut u32, max: *mut u32, cur: *mut u32) -> i32;
    type NtSetTimerResolution = unsafe extern "system" fn(desired: u32, set: u8, cur: *mut u32) -> i32;

    struct Ntdll {
        delay: Option<NtDelayExecution>,
        query_res: Option<NtQueryTimerResolution>,
        set_res: Option<NtSetTimerResolution>,
    }

    static NTDLL: OnceLock<Ntdll> = OnceLock::new();

    extern "system" {
        fn GetModuleHandleA(name: *const u8) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        fn Sleep(ms: u32);
    }

    fn ntdll() -> &'static Ntdll {
        NTDLL.get_or_init(|| unsafe {
            let m = GetModuleHandleA(b"ntdll.dll\0".as_ptr());
            let get = |name: &[u8]| if m.is_null() { std::ptr::null_mut() } else { GetProcAddress(m, name.as_ptr()) };
            let delay = get(b"NtDelayExecution\0");
            let query = get(b"NtQueryTimerResolution\0");
            let set = get(b"NtSetTimerResolution\0");
            Ntdll {
                delay: (!delay.is_null()).then(|| std::mem::transmute::<*mut c_void, NtDelayExecution>(delay)),
                // both are needed to adjust the resolution
                query_res: (!query.is_null() && !set.is_null())
                    .then(|| std::mem::transmute::<*mut c_void, NtQueryTimerResolution>(query)),
                set_res: (!query.is_null() && !set.is_null())
                    .then(|| std::mem::transmute::<*mut c_void, NtSetTimerResolution>(set)),
            }
        })
    }

    pub fn init() {
        ntdll();
    }

    /// Only changes the resolution when needed, not per frame.
    pub fn ensure_timer_resolution() {
        let n = ntdll();
        if let (Some(query), Some(set)) = (n.query_res, n.set_res) {
            let (mut min, mut max, mut cur, mut junk) = (0u32, 0u32, 0u32, 0u32);
            unsafe {
                if query(&mut min, &mut max, &mut cur) == STATUS_SUCCESS && cur != 5000 && max <= 5000 {
                    set(5000, 1, &mut junk); // 0.5ms
                }
            }
        }
    }

    pub fn usleep(usec: i32) {
        match ntdll().delay {
            Some(delay) => {
                // 100ns units; negative means relative to the current time
                let mut interval: i64 = -(usec as i64) * 10;
                unsafe { delay(0, &mut interval) };
            }
            None => unsafe { Sleep(((usec + 500) / 1000) as u32) },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_split_and_frac_carry() {
        // macOS/SDL: 1GHz counter at 60Hz = 16666666.666... ticks
        let mut h = Hpc::default();
        set_duration_in_hz(&mut h, 1_000_000_000, 60.0);
        assert_eq!(h.durationInt, 16_666_666);
        assert_eq!(h.resetFrame, 108_000);

        // After 3 periods the 2/3-tick fractions must carry exactly 2 ticks
        // (the third carry lands at 3/3 minus float error, so it may be 1 or 2).
        for _ in 0..3 {
            advance(&mut h);
        }
        let ticks = h.endTimeInt;
        assert!(ticks == 3 * 16_666_666 + 2 || ticks == 3 * 16_666_666 + 1, "{ticks}");

        // Long-run drift stays below one tick versus the exact rate.
        let mut h2 = Hpc::default();
        set_duration_in_hz(&mut h2, 1_000_000_000, 60.0);
        for _ in 0..60_000 {
            advance(&mut h2);
        }
        let exact = 1_000_000_000u64 * 1000;
        assert!(exact.abs_diff(h2.endTimeInt) <= 1, "{}", h2.endTimeInt);
    }

    #[test]
    fn requests_reset_after_half_an_hour_of_frames() {
        let mut h = Hpc::default();
        set_duration_in_hz(&mut h, 1_000_000, 2.0); // resetFrame = 3600
        let resets = (0..3600 * 2).filter(|_| advance(&mut h)).count();
        assert_eq!(resets, 2);
        assert_eq!(h.frameCounter, 0);
    }
}
