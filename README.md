# ft2-clone-rs

This is a clone of 8bitbubsy's Fasttracker II clone for Windows/macOS/Linux, in rust.

Use his version instead!

## Building

`cargo build --release` builds `target/release/ft2-clone`. It needs SDL2: via
pkg-config on macOS and Linux (`brew install sdl2 pkg-config`, or
`libsdl2-dev`), and from `windows-sdl2/` (or `SDL2_DIR`) on Windows. On Linux,
MIDI input needs ALSA's development files; `--no-default-features` builds
without MIDI.

The `make-*` scripts build the release packages (macOS universal app, Linux
binary and AppImage, Windows 64/32-bit, natively or cross-compiled with
cargo-zigbuild); see [HOW-TO-COMPILE.txt](HOW-TO-COMPILE.txt). They put the
results in `release/`, which must already hold `SDL2.dll` (Windows) and the
app bundle with its `SDL2.framework` (macOS). That folder isn't in the
repository.

The version comes from `Cargo.toml` (shown as "major.minor").

## Tests

`cargo test --release` runs the unit tests (tables, the CP850 conversion, the
mixer, decoding, config, ...). Tests that touch the global state take
`test_support::lock_globals()` and reset what they rely on first, since they
run in any order.

During the port every module was also checked against the original C, run
side by side on the same input (random songs played tick by tick, thousands of
real modules and samples loaded and saved, the GUI driven through random
input with every pixel compared). Those differential tests were removed along
with the C.

## Code

Each module replaced the C file of the same name (`src/ft2_replayer.rs` was
`src/ft2_replayer.c`) and keeps the C's function and variable names, so it
reads side by side with upstream. The global state is `static mut`, as in the
C. Fields that are `volatile` in C use volatile reads/writes (`vread!`/
`vwrite!`); everything else is guarded the C way, by locking the SDL audio
device.

The only functions with a foreign ABI are the ones SDL or the OS calls: the
audio and sampling callbacks, the crash signal handler and, on Windows, the
exception filter.

On Windows the 8 Disk Op drive buttons come right after `PB_DISKOP_PARENT`, so
every push button ID after them is 8 higher there (`PB_DRIVE_SHIFT`).

## Differences from the C

It matches the C everywhere the C's behaviour is defined, except:

**Fixed bugs**

- CP850 text conversion no longer truncates box-drawing text, and files with
  CJK or invalid UTF-8 names show in Disk Op instead of being hidden.
- MP3 loading no longer drops the first sample when reading one channel of a
  stereo file.
- BEM loading: the C overflowed buffers even on valid files (long song names,
  more than 16 samples per instrument, out-of-range tracks); this truncates or
  skips instead.
- Corrupt files where the C read uninitialized memory or past a buffer read
  zeros instead.
- WAV loop export with a C-4 rate of 0 no longer divides by zero.
- Windows: saving a looped sample no longer rewrites its loop points in text
  mode (corrupting bytes after any 0x0A), and deleting a folder passes
  SHFileOperationW a properly double-NUL-terminated name list.
- RAW sample saving writes the whole of a 16-bit sample, not the first half.
- WAV saving: the `LIST` chunk size no longer uses the program name's length
  for the sample-name part.
- Loading a sample into instrument 0 (drag and drop or Disk Op) shows an error
  instead of freezing.
- Disk Op: rename mode no longer offers to rename "..", and Make dir / Set path
  work with å, ä, ö etc.
- After a failed save (e.g. "The sample is empty!") the busy mouse pointer
  goes back to normal.
- MIDI: recording the modulation wheel into an empty pattern with multichannel
  record no longer crashes; clicking an empty slot in the MIDI device list does
  nothing instead of crashing.
- Sampling: stopping a session no longer "fixes" the previous session's
  samples a second time (which could corrupt a looped sample).
- WAV export to a file name with å, ä, ö etc. works on macOS and Linux.
- The playback time no longer reads past its table after 100 hours; it stays
  at 99 hours.
- Pattern editing: the Paste mask works; recording a key release at the end of
  a pattern no longer crashes on an empty next pattern; scale-fade redraws the
  pattern and marks the song as modified, and large factors no longer overflow
  its dialog text.
- Sample editor: Mix into an empty instrument no longer crashes; Enter in the
  Resample/Echo/Mix/Volume dialogs starts the operation once (the C restarted
  it every frame until it finished); pasting over a marked range moves the
  loop correctly; pasting into an empty sample after copying part of a sample
  no longer uses an earlier copy's length (a heap overflow); making a looped
  8-bit sample 16-bit without converting keeps the loop inside the sample.
- Sample effects: with instrument 0 selected, the waveform buttons no longer
  write into the hidden placeholder instrument.
- The first SIGTERM (e.g. from `kill` or at logout) quits like closing the
  window, with the unsaved-changes prompt; the C ignored it.
- macOS: starting the program by its full path from a terminal no longer
  changes to the directory three levels above the binary (meant only for an
  app bundle).
- Instrument loading: an .xi with more than 16 samples no longer overflows the
  heap (the first 16 load, with the warning the C never showed); a failed or
  empty load no longer leaves the busy pointer on.
- Trim with "Unused patterns": order list entries pointing at an empty pattern
  above the last used one stay as they are; the C turned them into another
  pattern, changing the song.

**Behaviour changes**

- Stereo MP3/FLAC/OGG: the "which channel?" prompt appears after decoding
  instead of before.
- Untranslatable characters in names become `?` on every platform (previously
  dropped on macOS).
- The C was built with `-ffast-math`; this computes as written. So a few
  results can differ by one step: the about screen's starfield rotation (a
  star can land one pixel off), the sample effects' filters and saw waveform,
  echo, mix and the volume ramp, normalizing float and 32-bit samples on load,
  and positions on the sample editor's waveform (a point exactly on a half
  pixel).

## Not tested yet

Everything has run on macOS arm64 only. The macOS app's x86_64 half, Linux and
Windows (which cross-compiles but has never been run) are untested, and nothing
has been tried by hand beyond starting and quitting the program. The
differential tests didn't cover the live threads (audio callback, scope
thread, save threads), real audio/MIDI devices, the SDL window/renderer code,
or what actually appears on screen.
