//! MIDI input backend built on `midir`, replacing the vendored RtMidi C++.
//!
//! Exposes a tiny C ABI used by `ft2_midi.rs`. Without the `midi` feature
//! (no midir, so no ALSA needed on Linux) there is no MIDI input: init fails
//! and there are no ports, like the C built without HAS_MIDI's RtMidi.

#[cfg(not(feature = "midi"))]
mod none {
    use std::ffi::c_char;

    pub type MidiCallback = extern "C" fn(message: *const u8, size: usize);

    #[no_mangle]
    pub extern "C" fn ft2rs_midi_in_init() -> bool {
        false
    }
    #[no_mangle]
    pub extern "C" fn ft2rs_midi_in_free() {}
    #[no_mangle]
    pub extern "C" fn ft2rs_midi_in_is_init() -> bool {
        false
    }
    #[no_mangle]
    pub extern "C" fn ft2rs_midi_in_port_count() -> u32 {
        0
    }
    #[no_mangle]
    pub extern "C" fn ft2rs_midi_in_port_name(_port: u32) -> *mut c_char {
        std::ptr::null_mut()
    }
    #[no_mangle]
    pub extern "C" fn ft2rs_midi_in_open(_port: u32, _callback: MidiCallback) -> bool {
        false
    }
    #[no_mangle]
    pub extern "C" fn ft2rs_midi_in_close() {}
}
#[cfg(not(feature = "midi"))]
pub use none::*;

#[cfg(feature = "midi")]
pub use with_midir::*;
#[cfg(feature = "midi")]
mod with_midir {
use std::ffi::{c_char, c_void};
use std::sync::Mutex;

use midir::{Ignore, MidiInput, MidiInputConnection};

const CLIENT_NAME: &str = "FT2 Clone";
const PORT_NAME: &str = "FT2 Clone MIDI Port";

pub type MidiCallback = extern "C" fn(message: *const u8, size: usize);

struct State {
    /// Kept open for enumerating ports while a connection is active.
    enumerator: MidiInput,
    conn: Option<MidiInputConnection<()>>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

extern "C" {
    fn malloc(size: usize) -> *mut c_void;
}

fn lock() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

#[no_mangle]
pub extern "C" fn ft2rs_midi_in_init() -> bool {
    let mut st = lock();
    if st.is_some() {
        return true;
    }
    match MidiInput::new(CLIENT_NAME) {
        Ok(enumerator) => {
            *st = Some(State { enumerator, conn: None });
            true
        }
        Err(_) => false,
    }
}

#[no_mangle]
pub extern "C" fn ft2rs_midi_in_free() {
    // Dropping the connection closes it.
    *lock() = None;
}

#[no_mangle]
pub extern "C" fn ft2rs_midi_in_is_init() -> bool {
    lock().is_some()
}

#[no_mangle]
pub extern "C" fn ft2rs_midi_in_port_count() -> u32 {
    lock().as_ref().map_or(0, |s| s.enumerator.port_count() as u32)
}

/// Returns a `malloc`'d, NUL-terminated UTF-8 name (caller frees with `free`),
/// or NULL on error.
#[no_mangle]
pub extern "C" fn ft2rs_midi_in_port_name(port: u32) -> *mut c_char {
    let st = lock();
    let Some(s) = st.as_ref() else { return std::ptr::null_mut() };
    let ports = s.enumerator.ports();
    let Some(p) = ports.get(port as usize) else { return std::ptr::null_mut() };
    let Ok(name) = s.enumerator.port_name(p) else { return std::ptr::null_mut() };

    let bytes = name.as_bytes();
    let len = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    unsafe {
        let out = malloc(len + 1) as *mut u8;
        if out.is_null() {
            return std::ptr::null_mut();
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, len);
        *out.add(len) = 0;
        out as *mut c_char
    }
}

#[no_mangle]
pub extern "C" fn ft2rs_midi_in_open(port: u32, callback: MidiCallback) -> bool {
    let mut st = lock();
    let Some(s) = st.as_mut() else { return false };
    s.conn = None;

    let Ok(mut input) = MidiInput::new(CLIENT_NAME) else { return false };
    input.ignore(Ignore::All); // sysex, timing, active sensing
    let ports = input.ports();
    let Some(p) = ports.get(port as usize) else { return false };

    match input.connect(
        p,
        PORT_NAME,
        move |_ts, msg, _| callback(msg.as_ptr(), msg.len()),
        (),
    ) {
        Ok(conn) => {
            s.conn = Some(conn);
            true
        }
        Err(_) => false,
    }
}

#[no_mangle]
pub extern "C" fn ft2rs_midi_in_close() {
    if let Some(s) = lock().as_mut() {
        if let Some(c) = s.conn.take() {
            c.close();
        }
    }
}
}
