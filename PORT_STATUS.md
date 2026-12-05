# ft2-clone Rust port: status

As of 2026-11-29. See `PORTING.md` for how modules are ported and how to run the reference tests.

## Summary

Every module of the C program is now Rust: the audio engine, all of the GUI with its widget tables, input handling, the event loop and the program setup. The program has no C in it on any platform, and building it compiles none: the shims and the startup layout check are gone (12423a0), the Windows shim is Rust and the test-only C is built only for the differential tests (5baa33e). The `.c`/`.h` files left in `src/` exist for those tests. All work is on the `rust-port` branch (79 commits on top of `master`, nothing pushed). The app builds with `cargo build --release` and runs. The `make-*` scripts build the release packages with Cargo (macOS universal app, Linux binary and AppImage, Windows 32/64-bit); Windows cross-compiles cleanly but hasn't been run.

The port is incremental. Each module is rewritten in Rust with the same C symbol names and memory layout, so the remaining C calls it unchanged; then the C file is deleted. About 71,000 lines of Rust exist so far, including tests.

## What's ported

Every engine module is now Rust, plus the first GUI modules; listed newest first.

| Was (C/C++) | Now (Rust) | Commit |
| --- | --- | --- |
| `ft2_widget_tables.c` | `widgets/tables.rs`: the check box, radio button, push button, scroll bar and text box definition tables (generated from the C, callbacks by their C names) | a5c609f |
| `ft2_main.c` | `ft2_main.rs`: initializing the shared state, SDL, window, Disk Op, audio (with its fallbacks), replayer, GUI, scopes and MIDI, loading the module given on the command line, the frame loop, shutdown | 5b92d03 |
| `ft2_events.c` | `ft2_events.rs`: reading input each frame, the SDL event loop, the main loop's work for other threads, the crash handler (+ `ft2_events_win32.rs` for Windows single-instancing and the exception filter) | c3732ae |
| `ft2_keyboard.c` | `ft2_keyboard.rs`: the key down/up handlers and all shortcut keys, the modifier state, the note key table (`keyb` is Rust-owned) | 782d7ec |
| `ft2_sample_ed.c` | `ft2_sample_ed.rs`: sample data allocation and the mixer's interpolation fix-ups, the waveform view (zoom, scroll, range, loop pins, playback line), drawing with the mouse, cut/copy/paste/crop on threads, X-Fade, loop type and bit depth, minimize, the extension screen (backwards, sign/byte swap, DC fix, copy/exchange), save range (`smpEd_Rx1/2` are Rust-owned) | e0e0ee8 |
| `ft2_inst_ed.c` | `ft2_inst_ed.rs`: envelopes (drawing, mouse editing, presets, sustain/loop), sample settings and auto-vibrato, the piano and its note map, the MIDI extension screen, the instrument switcher's mouse handling, copy/exchange, .xi saving and .xi/.pat loading on threads | fc2957d |
| `ft2_pattern_ed.c` | `ft2_pattern_ed.rs`: pattern allocation, the Advanced Edit and Transpose screens, cursor movement, the extended pattern editor, block marking, track/pattern files, the position editor and song/pattern buttons, the instrument switcher, Zap, shrink/expand (`pattMark` is Rust-owned) | 0ce92a2 |
| `ft2_edit.c` | `ft2_edit.rs`: pattern editing (note/data entry, recording, macros, insert/delete, transpose, cut/copy/paste with masks, remap, volume scale-fade) | 16c5742 |
| `ft2_sample_ed_features.c` | `ft2_sample_ed_features.rs`: the sample editor's Resample, Echo, Mix and Volume dialogs (own input loops, work on threads) | 121721c |
| `ft2_smpfx.c` | `ft2_smpfx.rs`: the sample editor's effects panel (waveforms, resonant filters with preview, bass/treble, amplitude, normalization, undo) | 6ca91d7 |
| `ft2_trim.c` | `ft2_trim.rs`: the Trim screen (unused patterns/instruments/samples/channels, sample data after loops, 8-bit conversion, the size calculation), trimming on its own thread | c14bce2 |
| `ft2_pattern_draw.c` | `ft2_pattern_draw.rs`: the pattern editor's grid, notes in all three sizes, row numbers, cursor, block mark and channel numbers | cbd0476 |
| `ft2_audioselector.c`, `ft2_midi.c`, `ft2_sampling.c` | `ft2_audioselector.rs` (device lists, audiodev.ini), `ft2_midi.rs` (MIDI input and recording, mididev.ini; `midi` is Rust-owned), `ft2_sampling.rs` (recording from the input device) | 78d2335 |
| `ft2_about.c`, `ft2_help.c`, `ft2_nibbles.c`, `ft2_palette.c` | `ft2_about.rs`, `ft2_help.rs` (reads FT2.HLP directly; the generated `ft2_help_data.h` is gone), `ft2_nibbles.rs`, `ft2_palette.rs` | 852a70f |
| `ft2_wav_renderer.c` | `ft2_wav_renderer.rs`: the WAV exporting screen and rendering on a thread (whole song or each channel) | 3312f3a |
| `ft2_diskop.c` | `ft2_diskop.rs`: the file requester, directory reading (via the `libc` crate), delete/rename/make dir, file names and paths | 8a40588 |
| `ft2_module_loader.c`, `ft2_sample_loader.c` | `loaders/driver.rs`: loading on a thread or from the command line, drag and drop, handing the result to the replayer and screens | 79b21d4 |
| `ft2_config.c` | `ft2_config.rs`: `config` is Rust-owned, and the `ft2_cfg*` accessor shims are gone | ba1419b |
| rest of `ft2_gui.c` (screen composition, `setupGUI()`) | `widgets/gui.rs` | a4f76d3 |
| `ft2_sysreqs.c` | `widgets/sysreqs.rs` | cb16714 |
| `ft2_textboxes.c` | `widgets/textboxes.rs` (`ft2_keyboard.rs` mirrors `keyb_t`) | 255d885 |
| `ft2_checkboxes.c`, `ft2_radiobuttons.c`, `ft2_pushbuttons.c`, `ft2_scrollbars.c` | `widgets/` (their definition tables stayed C data until all callbacks were ported) | 8dc348a |
| `ft2_mouse.c` | `ft2_mouse.rs` (`ft2_textboxes.rs` mirrors `textBox_t`) | ff4a532 |
| `ft2_video.c` | `ft2_video.rs` | c42c969 |
| `ft2_bmp.c`; drawing routines of `ft2_gui.c` | `ft2_bmp.rs`, `ft2_draw.rs` | 696df3a |
| `gfxdata/*.c` (BMP byte tables) | `gfxdata/mod.rs` (`include_bytes!` of `gfxdata/bmp/*.bmp`) | 9a1228e |
| `ft2_module_saver.c`, `ft2_sample_saver.c` | `savers/` (XM, MOD, RAW, IFF, WAV) | ffe08e9 |
| `scopes/*.c` | `scopes/` | 76f5ea7 |
| `smploaders/*.c` | `loaders/` (WAV, AIFF, IFF, BRR, RAW, MP3/FLAC/OGG) | 038dd4f |
| `modloaders/*.c` | `loaders/` (XM, S3M, STM, MOD, STK, DIGI, BEM, IT) | 7cfb7cd to 52cf993 |
| format detection in the loader drivers | `loaders/detect.rs` | 7cfb7cd |
| `ft2_replayer.c` | `ft2_replayer.rs` | 7b8b5b0 |
| `ft2_audio.c` | `ft2_audio.rs` | 207b494 |
| `ft2_structs.c` | `ft2_structs.rs`, layout check `ft2_layout.rs` (differential tests only now) | 547b91e |
| `mixer/*.c` | `mixer/` (one generic routine for all 72 variants) | 3a29d18 |
| `ft2_unicode.c` (iconv) | `ft2_unicode.rs` (built-in CP850 table) | bddcc9a |
| `ft2_hpc.c` | `ft2_hpc.rs` | 63f2e35 |
| `ft2_tables.c`, `ft2_random.c` | `ft2_tables.rs`, `ft2_random.rs` | d1ff48a |
| minimp3, miniflac, minivorbis | `ft2_audio_decode.rs` (symphonia) | ee73324 |
| RtMidi (C++) | `ft2_midi_backend.rs` (midir) | 8213a7d |

Structs the Rust shares with the reference C (used by the differential tests) have their sizes, field offsets and 673 shared constants checked by `cargo test`; this used to run at startup while C was linked into the program.

## How it's verified

Each ported module is checked against the original C running side by side in the same test binary. `build.rs` can compile pre-port copies of the C with every exported symbol renamed to `ref_*`, so tests call both versions on the same input and compare.

| Module | Compared against the original C | Result |
| --- | --- | --- |
| Replayer | 300 random songs (598k ticks); 780 real modules from ~/Music (13.8M ticks) | Channel and song state identical after every tick |
| Audio | 19M stereo frames, 23k note triggers, every interpolation mode | Bit-identical output (16-bit and float) |
| Mixer | 72 routines on 28,800 random voices | Voice state identical; output within 1.7e-5 (C built with -ffast-math); speed within 1–13% |
| Module loaders | 217 XM, 134 S3M, 80 STM, 429 MOD, 904 STK real files; 2,000+ generated/corrupted files per format | Identical song, patterns, instruments, sample data, messages |
| Sample loaders | 110,652 WAV, 20,091 AIFF, 5,240 OGG, 106 MP3, 84 FLAC, 173,284 RAW; fuzzed IFF/BRR | Identical (except where the C reads uninitialized memory) |
| Scopes | 10,000 random steps incl. 2,944 mouse clicks | Scope state and every framebuffer pixel identical |
| Drawing | Every bitmap; 20,000 random drawing calls | Every pixel identical |
| Video | 20,000 random sprite steps; 2,000 CTRL+SHIFT+F info-box draws | Every pixel and sprite position identical |
| Mouse | 50,000 random pointer-shape, busy-animation, text-box hover and scaling steps | Mouse state and pointer sprite identical |
| Config | 1,000 random configs loaded; 300 FT2.CFG files loaded and saved; 3,000 config screen steps incl. 2,000+ callbacks | Config, saved files (byte for byte), every pixel, widget and audio state identical |
| Widget tables | Every entry of the 5 tables (70 check boxes, 101 radio buttons, 283 push buttons, 29 scroll bars, 21 text boxes) | Byte-identical to the C tables, callbacks included; captions identical text |
| Main | initializeVars() from garbage in every struct it sets (4 patterns), each side in a child process; the macOS program directory for absolute and relative paths in and out of an app bundle; the program itself started with SDL's dummy video/audio drivers, left running its frame loop, quit with SIGTERM | Shared state and the next rand() value identical; the same directories (apart from the fixed bug); the program starts, runs and quits cleanly |
| Events | 6,000 sessions, 32,854 steps forked per step like the keyboard: event lists (keys, text, wheel, buttons, motion, window events, drop, quit) idle and busy, the main loop's flags, pending thread message boxes, the window-event timing quirk; the crash handler's signals in child processes | Same state as the keyboard test, plus the window/timer flags, thread message box and MIDI vibrato, identical |
| Keyboard | 6,000 sessions, 50,102 steps forked per step (the C handler in the child, the Rust one in the parent, from identical memory): key presses of every handled key with random modifiers, repeats and dialog answers, releases, modifier reading, the note table | Patterns, song, instruments and sample data, editor/ui/config/cursor/keyb/mouse, block mark, widgets, the editing and sample editor statics, messages and screen identical |
| Sample editor | 6,000 sessions, 44,792 steps in lockstep calling every exported function but the play buttons, with both dialog answers (cut/copy/paste/crop, X-Fade, loop and bit depth, minimize, clear, the extension's functions, save range up to its dialogs), the mouse on the sample data and loop pins, the playback line, the fix-ups and allocation | Instruments and sample data (with the interpolation taps around it), statics (copy buffer included), editor/ui/mouse, sprites, widgets, messages and screen identical (the reference built without -ffast-math, see below) |
| Instrument editor | 3,000 sessions, 19,552 steps in lockstep calling every exported function (envelope/preset/settings buttons, scroll bar and check box callbacks, the screens), the mouse on the envelopes, piano and switcher, drawPiano() playing and jamming, .xi saves (files compared, then loaded back) and crafted, broken and truncated .xi/.pat loads | Instruments and sample data, names, editor/ui/config/mouse, widgets, statics, messages, saved files and screen identical (busy pointer after loads checked separately) |
| Pattern editor surroundings | 800 sessions, 5,133 steps in lockstep calling every exported function (incl. Zap with each answer, track/pattern files saved and loaded back, broken files) on random songs and screens | Patterns, song, instruments, editor/ui/cursor/mouse, block mark, widgets, statics and screen identical |
| Pattern editing | 1,500 sessions, 9,756 steps in lockstep (1,864 changed pattern data): edit keys in every cursor column and mode, recording with multi-channel/quantization/key release, macros, insert/delete, all 32 transposes, cut/copy/paste with masks, remaps, scale-fade with typed factors | Patterns, song, editor, config, channels, statics and screen identical |
| Resample/Echo/Mix/Volume | 500 sessions, 1,695 dialog runs in their own input loops (scripted arrows, scroll bars, check box, Apply, Get maximum scale, Exit, Enter, Esc; threads run inline), 19,692 frames compared | Every frame, statics, instruments, sample data and widgets identical; after 15 echo/mix/volume runs some points one step apart (see below) |
| Sample effects | 2,000 sessions, 10,837 steps in lockstep (2,107 changed sample data): every effect with typed dialog input (valid, out of range, empty, non-numeric, cancelled), marks inside/outside the sample, missing instruments, undo | Statics, undo data, instruments, sample data, screen and widgets identical; after 179 filter/saw steps some points one step apart (see below) |
| Trim | 2,000 sessions on random songs (gaps, empty and unallocated patterns, odd lengths, hidden-channel data, name-only instruments, up to 16 samples with loops), 9,011 steps incl. 1,816 Calculates and 1,433 trims run on their thread; every size format around the unit boundaries and rounding ties | Song, patterns, instruments, sample data, order list, sizes, every pixel and widget identical (apart from the fixed order-list bug, checked separately) |
| Pattern drawing | 20,000 random steps: 17,959 pattern views (random data, rows, channel count/offset, cursor, block mark, font and every pattern option; 4,952 of an unallocated pattern) and 2,041 `pattTwoHexOut()` calls | Every pixel, ui/editor state and widget identical |
| Audio/MIDI selectors, sampling | Audio selector: 3,000 steps (rescans of odd device lists, clicks, scrolling, audiodev.ini read/saved with random contents). MIDI: 3,000 steps (random messages recorded with random settings, device list, clicks, mididev.ini, open/close). Sampling: 300 sessions (103 mono and 36 stereo recordings, 424 preview redraws, 3,134 frames) | Devices, ini files, pattern/channel state, sample data, every pixel and every device/backend call identical |
| About, help, Nibbles, palette | About: 3,000 starfield frames. Help: all 1,000 parsed help lines, 4,000 screen steps. Nibbles: 20,000 steps of real games (577 level changes, deaths, cheat codes, a high score entry). Palette: 3,000 editor steps plus every contrast value | Every pixel and all state identical (about: the rotation matrix within one, see below) |
| WAV renderer | 1,500 random steps incl. 242 renders (555 WAV files) of generated songs (random rate, amp, bit depth, start/stop, whole song or per channel, overwrite prompt) | Every WAV file byte for byte, renderer state, every pixel, widgets and song state identical |
| Disk Op | 3,000 random steps in a scratch folder tree: screen, item/save-as buttons, scrolling, list clicks in normal/delete/rename mode, make dir, set path, save, with scripted dialogs | Disk Op state, every dialog frame, every pixel, widgets, current directory and folder tree identical |
| Loader drivers | 511 files (250 modules, 250 samples, 11 generated) dropped on the window and loaded into a sample slot; 233 modules also as the command-line argument | Song, patterns, instruments, sample data, editor/ui/widget state, every pixel and every message identical |
| Screens | 3,000 random show/hide calls of the main screens, stuck-widget releases | Every pixel, ui flag, widget table and mouse state identical |
| Dialogs | 400 okBox()/inputBox() runs (10,890 frames) driven by scripted keys and clicks | Every frame, result, edited text and widget state identical |
| Text boxes | 100,000 random steps: clicks, drag-marking, editing keys with modifiers, typing | Text, render buffers, pixels, marking and cursor identical |
| Widgets | 100,000 random steps: show/hide/draw, scroll bar settings, mouse press/hold/drag/release on check boxes, radio buttons, push buttons, scroll bars | Every pixel, widget table, mouse state and callback call identical |
| Savers | 150 modules saved as XM and MOD; 9,462 sample saves | Byte-identical files, apart from the two fixed saver bugs (checked separately) |
| Tables, unicode | Byte dump of the C tables; every CP850 byte | Identical |

IT, DIGI, BEM, IFF and BRR had no real files on this machine, so they rest on generated files only. Nothing above covers the live threads (audio callback, scope thread, save threads), real audio/MIDI devices (the device lists, capture and MIDI input run on fakes), the SDL window/renderer code, reading the OS mouse, the mouse button and wheel dispatch, or what actually appears on screen.

## Differences from the C

The Rust matches the C everywhere the C's behaviour is defined. It differs on purpose in these places.

**Fixed while porting**

- CP850 text conversion: no longer truncates box-drawing text, and files with CJK or invalid UTF-8 names now show in Disk Op instead of being hidden.
- MP3 loading: no longer drops the first sample when reading one channel of a stereo file.
- BEM loading: the C overflowed buffers even on valid files (long song names, more than 16 samples per instrument, out-of-range tracks); the Rust truncates or skips instead.
- Corrupt files where the C read uninitialized memory or past a buffer: the Rust uses zeros.
- WAV loop export with a C-4 rate of 0: the C divided by zero (crash on x86); the Rust writes 0.
- Windows: saving a looped sample rewrote its loop-end points in text mode (`"r+"`), corrupting bytes after any 0x0A; and deleting a folder passed SHFileOperationW a name list without its double NUL. Both fixed (see C_BUGS.md).
- RAW sample saving: the C wrote only the first half of a 16-bit sample.
- Loader messages: the C's message box showed the unformatted text. With the Rust loaders this made every loader error read "%s" (from the loader port until this fix).
- WAV saving: the C's `LIST` chunk size used the program name's length for the sample-name part.
- Loading a sample into instrument 0 (drag and drop or Disk Op): the C froze waiting for its own message box; the Rust shows the error.
- Disk Op: rename mode no longer offers to rename "..", and Make dir / Set path work with å, ä, ö etc.
- After a failed save (e.g. "The sample is empty!") the busy mouse pointer now goes back to normal.
- MIDI: recording the modulation wheel into an empty pattern with multichannel record on no longer crashes; clicking an empty slot in the MIDI device list (a device without a readable name) does nothing instead of crashing.
- Sampling: stopping a session no longer "fixes" the previous session's samples a second time (which could corrupt a looped sample's points after the loop end).
- WAV export to a file name with å, ä, ö etc. now works on macOS and Linux.
- The playback time no longer reads past its table (a crash in the C) after 100 hours of playback; it stays at 99 hours.
- Pattern editing: the Paste mask works; recording a key release at the end of a pattern no longer crashes on an empty next pattern; scale-fade redraws the pattern and marks the song as modified, and large factors no longer overflow its dialog text.
- Sample editor Mix into an empty instrument no longer crashes; Enter in the Resample/Echo/Mix/Volume dialogs starts the operation once (the C restarted it every frame until it finished).
- Sample effects: with instrument 0 selected, the waveform buttons no longer write into the hidden placeholder instrument.
- The first SIGTERM (e.g. from `kill` or at logout) now quits the program like closing the window (with the unsaved-changes prompt); the C ignored it, and a second one killed it outright.
- macOS: starting the program by its full path from a terminal no longer changes to the directory three levels above the binary (meant only for an app bundle).
- Instrument loading: an .xi with more than 16 samples no longer overflows the heap (the first 16 are loaded, with the warning the C never showed); a failed or empty load no longer leaves the busy mouse pointer on.
- Sample editor: pasting over a marked range moves the loop correctly (the C could lose it); pasting into an empty sample after copying part of a sample no longer takes an earlier whole-sample copy's length (a heap overflow); making a looped 8-bit sample 16-bit without converting keeps the loop inside the sample (a heap overflow).
- Trim with "Unused patterns": order list entries pointing at an empty pattern above the last used one stay as they are; the C turned them into another pattern (usually 0), changing the song.

All C bugs found during the port, and which were fixed, are listed in `C_BUGS.md`.

**Behaviour changes**

- Stereo MP3/FLAC/OGG: the "which channel?" prompt now appears after decoding instead of before.
- Untranslatable characters in names become `?` on every platform (previously dropped on macOS).
- About screen: the starfield's rotation matrix is computed as written; the C's `-ffast-math` build rounded it differently (entries can be one apart, so a star can land one pixel off).
- Sample effects and the Echo/Mix/Volume dialogs: the filters, the saw waveform, echo, mix and the volume ramp are computed as written; the C's `-ffast-math` build reassociated/vectorized them, so a sample point can differ by one step.
- Sample editor: positions on the waveform (range, loop pins, playback line) are computed as written; the C's `-ffast-math` build fused them into one rounding, so a point exactly on a half pixel could land one pixel to the left.
- Normalizing float and 32-bit samples on load: the gain is computed as written (`32767/peak`); the C's `-ffast-math` build mixed two roundings, so a converted sample value can differ by one step.

## To check in the running app

None of the ported code has been tried by hand yet (only started with SDL's dummy drivers and quit); these exercise what the tests can't reach.

- [ ] Windows (never run): starts without a console window, with the icon, sharp on a high-DPI monitor; a second start passes its file to the running one; Disk Op drive buttons, going back to a drive's last folder, folders that are junctions or links, renaming onto an existing name (must fail, not overwrite), deleting a folder; saving a looped sample and reloading it; MIDI input; audio device selection
- [ ] Startup and quitting: start from Finder (app bundle) and from a terminal by full and relative path, with and without a module argument; config auto-save on quit; quit with unsaved changes (window close button, Esc, `kill`); a missing or broken FT2.CFG; no audio device (the fallbacks)
- [ ] Play a song; listen with each interpolation mode and with volume ramping on/off
- [ ] Config → Audio: change bit depth, buffer size and output device (re-opens the audio device)
- [ ] Pattern play, jamming notes from the keyboard, the sample editor's play buttons
- [ ] MIDI input from a connected keyboard (now via midir)
- [ ] Scopes: dots vs lines, mute/solo/record by clicking, the sample editor's playback line
- [ ] Load modules of several formats from Disk Op and by drag-and-drop; with a song playing (Disk Op keeps it playing, drag-and-drop follows "autoplay on drop")
- [ ] Start the app with a module as the argument (`ft2-clone /full/path/song.xm`); drop a sample, an instrument (.xi) and a big file (over 128 MB asks first)
- [ ] Select instrument 0 (keypad 0), then drop a sample: an error box, no freeze
- [ ] Load WAV, AIFF, MP3/FLAC/OGG samples, including a stereo one (channel prompt)
- [ ] Save a song as XM and as MOD; save a sample as RAW, IFF and WAV, whole and as a range
- [ ] WAV export (Disk Op → Save as WAV, or the WAV renderer screen): 16-bit and float, a few rates, amplification, start/stop positions, "Render individual tracks", stopping a render with Esc, the overwrite prompt; listen to the result
- [ ] Disk Op on a folder with non-ASCII file names; sorting by name and by extension (Config → Miscellaneous)
- [ ] Disk Op: every item (module/instr/sample/pattern/track) and save-as format, All files, scrolling (buttons, scroll bar, wheel, dragging past the list's ends), parent, root, refresh
- [ ] Disk Op: delete and rename a file and a folder (and "..": rename should do nothing now), make dir (also with å ä ö), set path, save with and without the overwrite prompt, the first opening (goes to the config's module path, else ~/Desktop)
- [ ] Window: title (song name, "(unsaved)" after an edit), Config → Layout window size 1x–4x/auto, pixel filter
- [ ] Fullscreen on/off (stretched and integer-scaled), mouse position afterwards
- [ ] Mouse pointer, text-box pointer, blinking text cursor, busy pointer; hardware mouse option
- [ ] Sample editor loop pins: dragging, clicked state, the right pin's line over the left pin
- [ ] CTRL+SHIFT+F info box
- [ ] About screen (starfield, texts with today's build date), Help (every subject, scrolling with buttons/wheel/scroll bar), Nibbles (1 and 2 players, each difficulty, surround/grid/wrap, dying, game over, high score entry, the "triton"/"skip" cheats with left Shift+Ctrl+Alt), Config → Layout palette editor (presets, user-defined colors and contrast)
- [ ] Config → Audio device lists: select an output device (reopens audio; a failing one shows an error), an input device, Re-scan, scrolling; the choices survive a restart (audiodev.ini)
- [ ] Config → MIDI input: the list after start-up ("wait a few seconds" text first), selecting a device, the choice surviving a restart (mididev.ini); with a MIDI keyboard: jamming, recording notes (velocity, transpose, channel filter), modulation wheel and pitch bend in record mode, also with multichannel record
- [ ] Sampling (sample editor → Sample): mono and stereo, at 44.1/48/96 kHz input rate, the live preview and length display, stopping with a key, stereo from the last sample slot (error), the recorded sample afterwards
- [ ] Pattern editor: cursor keys and Tab across channels (with the channel scroll bar), Ctrl+Z extended editor in and out (also with Advanced Edit/Transpose/Trim open), block marking with mouse (dragging past the edges) and Shift+arrows, position editor buttons, BPM/speed/add/channels/pattern/length buttons, instrument switcher banks and Swap Bank, Zap (each choice), Shrink/Expand, saving and loading .xt/.xp files
- [ ] Pattern editing: typing notes/instruments/volume/effects in each column, Delete with Shift/Ctrl/Alt, Ins/Backspace (with "true insert"), recording while playing (quantize, multi-channel, "Rec. release"), macros, transpose (all four ranges), cut/copy/paste of track/pattern/block with the copy/paste/transparency masks, remap, volume scale-fade
- [ ] Sample editor → Resample, Echo (also a long one stopped with Esc), Mix (with a source sample; also into an empty instrument) and Volume (ramps, Get maximum scale, with a mark); Apply by button and by Enter
- [ ] Sample editor → Effects: each waveform (cycles, lengths), low/high-pass with resonance and the Preview button (plays for a second), sub/add bass and treble with and without Normalization, amplitude, Undo (with a mark); listen to the results
- [ ] Trim screen (top right "Trim" button): Calculate with each option, then Trim on a copy of a real song (with and without a song playing); check the song still plays the same, the pattern/instrument/sample editors afterwards, and that the sizes shown match the saved .xm
- [ ] Pattern editor display: 4 to 12 visible channels with and without the volume column, the channel scroll bar, extended editor (Ctrl+Z), Config → Layout pattern options (stretch, framework, hex/decimal rows, line light, channel numbers, instrument zeroes, alternative layout, flats, the four fonts), cursor in each column, block marking, the position editor's numbers
- [ ] Instrument editor: drag envelope points (both envelopes), add/delete points, sustain/loop buttons and check boxes, store (right click) and use the presets; the settings bars and arrows, vibrato waveforms, relative note; click piano keys to map samples, watch the keys light up while playing and jamming; the extension screen (MIDI); copy/exchange instruments (source/destination in the switcher); save an .xi and load it back, load a .pat, an .xi from another tracker, and a broken .xi (the pointer must go back to normal)
- [ ] Sample editor: zoom in/out with the wheel and buttons, scroll, mark ranges (also past the window edge), drag both loop pins, the Repeat/Replen arrows; draw with the right button (and Shift); cut/copy/paste/crop with and without "cut to buffer", paste into an empty sample, X-Fade on forward and pingpong loops, loop type and 8/16-bit with both answers, minimize, clear; the playback line while playing; the extension (backwards, sign/byte swap, DC fix, copy/exchange); save a range
- [ ] Config: every screen (audio, layout, misc, MIDI input); audio settings that reopen the device (buffer size, bit depth, rate); window size and video settings; mouse options; Load/Save/Reset config; FT2.CFG from an older clone or the original FT2 loads; settings survive a restart
- [ ] Dialogs: quit (click the top-left pixel / Esc), Yes/No/OK with mouse, Enter, Esc and shortcut keys, "Don't show again" check box, input boxes (e.g. Disk Op rename, sample editor filters with Preview), a loader error message (load a broken file: the text must show, not "%s")
- [ ] Text boxes: song/instrument/sample names, Disk Op file name, Config paths: typing (incl. å ä ö), marking with mouse and Shift+arrows/Home/End, Ctrl/Cmd+A/X/C/V, Backspace/Delete, scrolling long text, Enter/Esc
- [ ] Mouse: clicking and dragging every kind of widget, both buttons at once, releasing outside the window, the wheel in each screen (shift+wheel in the sample editor), clicking the top-left pixel (quit box), Disk Op delete/rename pointer modes, the pointer shape options in Config

## What's left

The program has no C in it, and `cargo build` compiles no C, on every platform: a copy of the tree with every `.c` and `.h` file deleted builds for macOS and cross-builds for Windows, and the macOS build runs. What's left of the C exists only for the differential tests (built only with `FT2_REF_DIR`). The tools that turned the help text and graphics into C headers are gone: the Rust embeds `FT2.HLP` and the BMPs directly.

| Files | Lines | What |
| --- | --- | --- |
| `ft2_layout.c` | 1,007 | The C side of the struct layout and constant check |
| `ft2_test_shim.c` | 134 | Message box stand-ins, and the C program's variadic message boxes that the reference C calls |
| 52 headers (`src/*.h`, `mixer/`, `scopes/`) | ~3,500 | The declarations the reference C and the layout check compile against |

Windows builds (64- and 32-bit, cross-compiled with cargo-zigbuild; `make-windows.cmd` for native MSVC builds hasn't been tried) but has never been run: no Windows machine or Wine here. The Windows code paths were reviewed side by side with the C's `_WIN32` code instead; see "To check in the running app".

## Building and testing

Build with `cargo build --release` (needs SDL2 via pkg-config; on Windows the copy in `windows-sdl2/`); the binary is `target/release/ft2-clone`. The release packages: `make-macos.sh`, `make-linux.sh`, `make-linux-appimage.sh` (`--no-midi`, or the `*-nomidi.sh` scripts, build without the `midi` feature and so without ALSA), `make-windows.cmd` / `make-windows.sh` (see HOW-TO-COMPILE.txt). `cargo test --release` runs 17 standalone tests in under a second.

The comparisons against the original C need the pre-port C files in one directory. `PORTING.md` lists the exact `git show` commands to fill it. Then set:

| Variable | Effect |
| --- | --- |
| `FT2_REF_DIR` | Directory of old C files; enables every reference comparison and the struct layout check (83 tests in all) |
| `FT2_TEST_MODULE_DIR` | Modules to load, play and save through both versions (e.g. `~/Music`) |
| `FT2_TEST_SAMPLE_DIR` | Samples to load through both versions |
| `FT2_TEST_SAMPLE_LIMIT` | Max sample files per format (there are 60,000+ in ~/Music) |
| `FT2_TEST_SAVER_LIMIT` | Max modules for the saver test (default 150) |
| `FT2_TEST_WAV_STEPS` | Steps for the WAV renderer test (default 1,500) |
| `FT2_TEST_SELECTOR_STEPS` | Steps for the audio selector and MIDI tests (default 3,000 each) |
| `FT2_TEST_SAMPLING_SESSIONS` | Sessions for the sampling test (default 300) |
| `FT2_TEST_PATTDRAW_STEPS` | Steps for the pattern drawing test (default 20,000) |
| `FT2_TEST_TRIM_SESSIONS` | Sessions for the Trim test (default 2,000) |
| `FT2_TEST_SMPFX_SESSIONS` | Sessions for the sample effects test (default 2,000) |
| `FT2_TEST_FEATURES_SESSIONS` | Sessions for the Resample/Echo/Mix/Volume test (default 500) |
| `FT2_TEST_EDIT_SESSIONS` | Sessions for the pattern editing test (default 1,500) |
| `FT2_TEST_PATTERN_ED_SESSIONS` | Sessions for the pattern editor surroundings test (default 800) |
| `FT2_TEST_INST_ED_SESSIONS` | Sessions for the instrument editor test (default 3,000) |
| `FT2_TEST_SAMPLE_ED_SESSIONS` | Sessions for the sample editor test (default 6,000) |
| `FT2_TEST_KEYBOARD_SESSIONS` | Sessions for the keyboard test (default 6,000) |
| `FT2_TEST_EVENTS_SESSIONS` | Sessions for the events test (default 6,000) |
| `FT2_TEST_DISKOP_STEPS` | Steps for the Disk Op test (default 3,000) |
| `FT2_TEST_DRIVER_LIMIT` | Max modules and samples each for the loader driver test (default 40) |
| `FT2_TEST_ALL_FILES` | Also try every non-module file as STK (slow fuzzing) |

The full run with ~/Music takes about 5 minutes of heavy CPU and disk use. `tools/c_struct_to_rust.py` generates Rust mirrors of C structs plus their layout checks.

## Housekeeping

- **Untested platforms:** everything ran on macOS arm64 only. The macOS app's x86_64 half (no Rosetta here), Linux (`make-linux.sh` ran on macOS; the AppImage script hasn't run) and Windows (builds, never run) are untested.
- **CMake and Visual Studio:** `CMakeLists.txt` and the VS project are gone (they built the C). Cargo builds on every platform; the VS project's SDL2 files moved to `windows-sdl2/`, and its manifest settings and `ft2-clone.rc` resources are compiled by `build.rs`.
- **Audio dropouts:** builds and the full test run max out CPU and disk and caused dropouts on this machine. Run them at low priority (`nice -n 19`, `-j 4`) or when audio doesn't matter.
