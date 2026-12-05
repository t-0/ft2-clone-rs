# Rust port status

The C → Rust port is incremental. `cargo build --release` produces a working
`target/release/ft2-clone` at every step: Rust owns `main()` and `build.rs`
compiles whatever C is left in `src/` (via the `cc` crate) and links SDL2
(via pkg-config).

## How a module is ported

1. Write `src/<module>.rs` next to `src/<module>.c`, exporting the same
   symbols with `#[no_mangle] extern "C"` (and `#[repr(C)]` types), so the
   remaining C links against it unchanged.
2. Verify against the C (byte dumps / reference output). See the tests in
   `ft2_tables.rs` and `ft2_audio_decode.rs`.
3. Delete the `.c` file; add `mod <module>;` to `src/main.rs`.

C #defines/enums that Rust mirrors go in the `ft2_constants[]` table in
`ft2_layout.c` (checked the same way).

Structs that were shared between Rust and C are `#[repr(C)]` mirrors of the
C definitions. `ft2_layout.c` + `ft2_layout.rs` compare their sizes and
every field offset. This ran at startup while C was linked into the program;
now it is a test, built with the reference C (`FT2_REF_DIR`), which still
reads these structs.

## Differential tests against the old C

`build.rs` can compile pre-port copies of C files with their exported
symbols renamed to `ref_*`, so tests can run the Rust and the original side
by side (groups are listed in `build_c_reference`). Put the old files in one
directory and point FT2_REF_DIR at it:

```sh
R=/tmp/ft2ref; mkdir -p $R
for f in ft2_mix.c ft2_mix_macros.h ft2_windowed_sinc.c; do git show 146c8ee:src/mixer/$f > $R/$f; done
git show 547b91e:src/ft2_audio.c > $R/ft2_audio.c
git show 207b494:src/ft2_replayer.c > $R/ft2_replayer.c
for f in xm s3m mod stk stm digi bem it; do git show 7b8b5b0:src/modloaders/ft2_load_$f.c > $R/ft2_load_$f.c; done
for f in wav aiff iff brr raw compressed; do git show 7b8b5b0:src/smploaders/ft2_load_$f.c > $R/ft2_load_$f.c; done
git show 7b8b5b0:src/ft2_module_loader.c > $R/ft2_module_loader.c
git show 7b8b5b0:src/ft2_sample_loader.c > $R/ft2_sample_loader.c
git show 76f5ea7:src/ft2_module_saver.c > $R/ft2_module_saver.c
git show 76f5ea7:src/ft2_sample_saver.c > $R/ft2_sample_saver.c
for f in ft2_scopes.c ft2_scopedraw.c ft2_scopes.h ft2_scopedraw.h ft2_scope_macros.h; do git show 7cf0949:src/scopes/$f > $R/$f; done
for f in ft2_bmp.c ft2_gui.c; do git show 9a1228e:src/$f > $R/$f; done
git show 943e9af:src/ft2_video.c > $R/ft2_video.c
git show 7c6358f:src/ft2_mouse.c > $R/ft2_mouse.c
for f in checkboxes radiobuttons pushbuttons scrollbars; do git show 142f15c:src/ft2_$f.c > $R/ft2_$f.c; done
git show 4828799:src/ft2_textboxes.c > $R/ft2_textboxes.c
git show 56c843f:src/ft2_sysreqs.c > $R/ft2_sysreqs.c
git show cdb92ff:src/ft2_config.c > $R/ft2_config.c
git show c10444f:src/ft2_diskop.c > $R/ft2_diskop.c
git show 2848bac:src/ft2_wav_renderer.c > $R/ft2_wav_renderer.c
for f in ft2_about.c ft2_help.c ft2_nibbles.c ft2_palette.c; do git show 538c061:src/$f > $R/$f; done
mkdir -p $R/helpdata && git show 538c061:src/helpdata/ft2_help_data.h > $R/helpdata/ft2_help_data.h
for f in ft2_audioselector.c ft2_midi.c ft2_sampling.c; do git show 117b7fc:src/$f > $R/$f; done
git show ddaa4c3:src/ft2_pattern_draw.c > $R/ft2_pattern_draw.c
git show 0142f97:src/ft2_trim.c > $R/ft2_trim.c
git show e78c4f0:src/ft2_smpfx.c > $R/ft2_smpfx.c
git show 5dda7a2:src/ft2_sample_ed_features.c > $R/ft2_sample_ed_features.c
git show b80ce48:src/ft2_edit.c > $R/ft2_edit.c
git show a12f18c:src/ft2_pattern_ed.c > $R/ft2_pattern_ed.c
git show 2929140:src/ft2_inst_ed.c > $R/ft2_inst_ed.c
git show d53b287:src/ft2_sample_ed.c > $R/ft2_sample_ed.c
git show 259a94d:src/ft2_keyboard.c > $R/ft2_keyboard.c
git show 7b95651:src/ft2_events.c > $R/ft2_events.c
git show 787cebd:src/ft2_main.c > $R/ft2_main.c
git show 17992f4:src/ft2_widget_tables.c > $R/ft2_widget_tables.c
FT2_REF_DIR=$R cargo test --release -- --nocapture
```

- mixer: all 72 routines on random voices; voice state must match exactly,
  output to within float noise (the C was built with `-ffast-math`); plus a
  speed comparison.
- audio: random replayer channel updates through `updateVoices` + mixing +
  dithering, every interpolation mode, ramping on/off, 16-bit and float
  output; output must match (currently bit-identical on arm64).
- replayer: 300 random songs (every effect, volume column command,
  envelope mode, muted channels, jammed notes) played tick by tick; channel
  and song state must be identical after every tick. Plus the helper
  functions (period/delta maths, sample conversion, ...) on random input.
  Set FT2_TEST_MODULE_DIR to a directory of .xm/.s3m/.mod/.it files to also
  play real modules through both replayers to their end.
- loaders: every file in FT2_TEST_MODULE_DIR / FT2_TEST_SAMPLE_DIR
  (FT2_TEST_SAMPLE_LIMIT caps files per sample format; FT2_TEST_ALL_FILES
  also tries non-module files as STK) is loaded by the C and the Rust
  loader: return value, messages, file position, song, patterns,
  instruments and sample data must be identical. Plus generated/mutated
  files for every format (`gen_ref_tests`, `it::ref_tests`,
  `smp_fuzz_tests`); inputs where the C has undefined behaviour are
  detected and only checked for not crashing on the Rust side.
- savers: modules from FT2_TEST_MODULE_DIR (FT2_TEST_SAVER_LIMIT, default
  150) saved as XM, MOD and every sample as RAW/IFF/WAV (whole and random
  ranges) by both; files, messages and sample data in memory must match.
- scopes: random triggers, scope-thread updates, drawing (every
  interpolation mode, dots and lines), mouse clicks and position queries;
  scope state and every framebuffer pixel must match.
- draw: BMP unpacking (every bitmap) and 20,000 random calls of the drawing
  primitives (text, hex, rects, blits, lines, frameworks), including
  clipping at the screen edges; every pixel must match.
- video: 20,000 random sprite steps (mouse pointer, text cursor, loop
  pins: moving off the edges, hiding, pin states, the text-box pointer
  colours, render/erase order) and 2,000 draws of the CTRL+SHIFT+F info
  box with random values; framebuffer and sprite positions must match.
- mouse: 50,000 random steps of pointer shapes and modes, the busy
  animation, busy flags, text-box hover (random boxes), centering and
  scaling; `mouse_t`, the module's statics and the pointer sprite must match.
- widgets: 100,000 random steps over check boxes, radio buttons, push
  buttons and scroll bars (show/hide/draw, radio groups, scroll bar
  pos/end/page/scrolling, mouse press, hold, drag and release in
  mouseButtonDownHandler()'s order, system request mode). Callbacks are
  replaced by recording stubs (every 7th drops the mouse's object, like a
  callback that opens a dialog); framebuffer, tables, mouse state, statics
  and the callback log must match.
- textboxes: 100,000 random steps with separate tables, texts and render
  buffers per side: clicks (left/right, system request mode), drags that
  mark and scroll, editing keys with random Shift/Ctrl/Cmd/Alt, typed
  characters (incl. CP850 Nordic and rejected ones), exit, redraws. Text,
  render buffers, framebuffer, marking, cursor, mouse and keyboard state
  must match. (No clipboard without a display: paste is checked by hand.)
- sysreqs: 400 okBox()/inputBox() dialogs of every type (with and without
  the check box, extended pattern editor or not), driven frame by frame
  from a hook in flipFrame(): each frame is recorded, then scripted keys,
  held keys, modifiers and mouse presses/releases at chosen positions are
  queued. The C's SDL_PollEvent is renamed to read the same queue (pushing
  events into sdl2-compat without video corrupts memory). Every frame, the
  result, the edited text and widget/mouse/keyboard state must match.
- config: the original works on the real (Rust-owned) `config` through a
  pointer (a group symbol can be `"name=replacement"`; here
  `config=(*ref_configPtr)`), so each operation runs on the C, the shared
  state is restored, then the Rust runs. 1,000 random configs loaded from a
  buffer; 300 FT2.CFG files (random sizes, IDs, contents) through
  loadConfig() and saveConfig() (files byte for byte); 3,000 steps on the
  config screen (show/hide, every callback that doesn't reopen the audio
  device, resize the window, create OS cursors or open a dialog).
- loader drivers (`loaders/driver_ref_tests.rs`, uses the "loaders"
  group's old drivers): files from FT2_TEST_MODULE_DIR /
  FT2_TEST_SAMPLE_DIR (FT2_TEST_DRIVER_LIMIT of each, default 40, spread
  over the collection) plus generated "possibly STK" files under accepted
  and rejected names, loaded the ways the app loads them: dropped on the
  window (module thread + handleLoadMusicEvents(), or sample thread),
  loadSample() into a random slot (normal and instrument mode), and, for
  modules that loaded without messages, as the command line argument.
  Each side starts from the same random state; song, patterns,
  instruments, sample data, editor/ui/mouse/widget state, framebuffer,
  Disk Op file name and the messages shown (okBoxThreadSafe() logs them in
  tests) must match. FT2_TEST_SELFCHECK=1 runs C against C to check the
  harness itself. The normalization helpers are compared separately, to
  within a few ulp (the C's -ffast-math results depend on vectorization;
  in tests the loaders use the C's, so their output stays comparable).
- diskop (`ft2_diskop_ref_tests.rs`): the old and new Disk Op. run in
  lockstep on a scratch tree under /tmp (each with its own statics; the
  shared state, current directory and tree are restored between the
  sides). 3,000 random steps (FT2_TEST_DISKOP_STEPS): screen show/hide,
  item and save-as buttons, All files, scrolling, list presses/drags/
  releases in normal, delete and rename mode, make dir, set path, save,
  file name changes, and the directory reads the main loop triggers.
  Dialogs get scripted keys and typed text (SDL_TEXTINPUT events through
  the sysreqs test hook), one event per frame; every frame is compared.
  Disk Op's statics are compared as a text dump (a hook in the reference
  group), plus screen, widgets, ui/editor/mouse, directory and tree. Never
  leaves the tree; skips renaming ".." and non-ASCII make dir/set path
  (fixed C bugs). Plus the string helpers on random names.
- wavrender (`ft2_wav_renderer_ref_tests.rs`): the old and new WAV
  renderer in lockstep (own statics, shared state restored between the
  sides), 1,500 random steps (FT2_TEST_WAV_STEPS): show/hide/draw, every
  button, bit depth, rate/bit depth/amp set from the audio settings, reset,
  song length changes, and renders of generated short songs (real sample
  data, a few effects) with random rate (up to 48 kHz), amp, bit depth,
  start/stop positions, whole song or each channel to its own file, the
  overwrite prompt answered yes/no. Every WAV file must match byte for
  byte, plus statics, screen, widgets, ui/editor/mouse and the song.
- about, help, nibbles, palette (`ft2_*_ref_tests.rs`), each in lockstep
  with its own reference group:
  - about: same random seed for the stars, 3,000 starfield frames on
    separate framebuffers; every pixel and the star state must match. The
    rotation matrix may be one off per entry (the C's -ffast-math); after
    each frame the C's is used on both sides.
  - help: the help data built from FT2.HLP must equal the C's
    `helpData[]`, the parsed pages must match (a dump of every line), then
    4,000 random screen/subject/scroll steps.
  - nibbles: 20,000 random steps of real games (screen, buttons, settings,
    steering keys for both players, frames of movement, cheat codes;
    dialogs answered Enter/Esc; `rand()` reseeded the same for both):
    game state, screen, widgets, config (high scores) must match.
  - palette: 3,000 random editor steps (colors, presets, scroll bars,
    arrows, setPalette()) plus every contrast for both contrast colors.
- selectors (`ft2_selectors_ref_tests.rs`): the audio device selectors,
  MIDI input and sampling against their originals (one reference group;
  SDL's device list, the capture device, setNewAudioSettings() and the
  MIDI backend are renamed to fakes the Rust modules provide under
  `cfg(test)`, so both sides see the same devices and their calls can be
  compared):
  - audio selector: 3,000 random steps (FT2_TEST_SELECTOR_STEPS): rescans
    of random device lists (non-ASCII, empty, long and unreadable names,
    more than fit), list drawing, clicks, scrolling, the default devices,
    audiodev.ini read and saved with random contents. Devices, screen,
    widgets, audiodev.ini and the fakes' calls must match.
  - MIDI: 3,000 random steps: MIDI messages (notes, modulation wheel,
    pitch bend, short and junk messages) recorded with random settings
    (channel filter, velocity, transpose, multichannel record, play mode,
    empty patterns), the device list, clicks, scrolling, mididev.ini,
    init/open/close and the init thread function. Each side has its own
    `midi` struct and statics, which must stay equal; pattern, channels,
    editor, screen and the backend calls must match.
  - sampling: 300 sessions (FT2_TEST_SAMPLING_SESSIONS) from the same
    baseline on each side: the mono/stereo prompt, open results, random
    capture buffers (too long, negative, odd sizes, the instrument removed
    meanwhile), preview and length updates, stopping. Every frame, the
    statics, the instrument's samples and the device calls must match.
  FT2_TEST_VERBOSE=1 prints each step/session. Where the C crashes (an
  effect recorded into an empty pattern with multichannel record, a click
  on an unnamed MIDI device's slot; see C_BUGS.md) the step is changed or
  checked on the Rust side only.
- pattern editor surroundings (`ft2_pattern_ed_ref_tests.rs`, "pattern_ed"
  group): 800 sessions (FT2_TEST_PATTERN_ED_SESSIONS) of random steps in
  lockstep calling every exported function. The reference C's pattMark and
  playback time are the Rust ones (`pattMark=(*ft2_pattMarkPtr)` etc. in the
  group), since the Rust GUI code it calls uses those; its other statics are
  copied in before each C step. playback_time_past_99_hours checks the fix
  for the C's crash after 100 hours.
- widget tables (`widgets/tables_ref_tests.rs`, "widget_tables" group): the
  C tables renamed `ref_*`; every entry of the Rust tables (as built, before
  any test changes them at run time) must be byte-identical, callbacks
  included (the C's point at the same Rust functions), captions by text. The
  Rust tables were generated from the preprocessed C (with HAS_MIDI);
  `PATH_MAX` (the Disk Op file name box) is per platform. 6 mutations caught.
- program setup (`ft2_main_ref_tests.rs`, "main" group): the startup and
  shutdown sequences need a window, an audio device and MIDI, so the test
  compares initializeVars() (from garbage in every struct it sets) and the
  macOS program directory (argv[0] in and out of an app bundle), each side
  in a child process; the C file's statics are reached through hook
  functions. 11 mutations of the Rust were all caught. The sequence itself
  was checked by running the program with SDL's dummy drivers
  (`SDL_VIDEODRIVER=dummy SDL_AUDIODRIVER=dummy target/release/ft2-clone`,
  then SIGTERM): it starts, runs the frame loop and quits cleanly.
- events (`ft2_events_ref_tests.rs`, "events" group): forked per step
  like the keyboard test (the fork machinery, random state and snapshot
  are shared in `fork_test_support.rs`). 6,000 sessions
  (FT2_TEST_EVENTS_SESSIONS): readInput() with random event lists (keys,
  text input, wheel, mouse buttons and motion, window events, a dropped
  empty path, quit with both answers, unknown events) idle and busy, with
  MIDI vibrato; handleEvents() with the main loop's flags; pending thread
  message boxes; handleWaitVblQuirk(). The reference C's SDL_PollEvent()
  is renamed to the test's queue. crash_handler_leaves_sigterm_alone
  installs each side's crash handler in a child process and raises
  SIGTERM (the C child survives it). The mouse position is the test's
  (`mouse.setPosFlag`, so readMouseXY() doesn't read the OS cursor); text
  editing, held widgets, record mode and the dialogs' own readInput() calls
  are part of the random state. 21 mutations of the Rust were all caught.
- keyboard (`ft2_keyboard_ref_tests.rs`, "keyboard" group): the key
  handlers dispatch into nearly every module, so each step forks: the
  child runs the C handler and sends back a hashed snapshot of the program
  state (patterns, song, instruments and sample data, editor/ui/config/
  cursor/keyb/mouse, block mark, widgets, the editing and sample editor
  statics, messages, screen), the parent runs the Rust handler on the
  identical memory and compares. 6,000 sessions (FT2_TEST_KEYBOARD_SESSIONS)
  of random key presses with random modifiers, repeats and dialog answers,
  releases, readKeyModifiers() with random SDL modifier states and
  scancodeKeyToNote(). The keys that start playback, toggle fullscreen or
  read/change the directory in Disk Op aren't tried. The C file's keyb is
  the Rust one (`keyb=(*ft2_ref_keyb)`). 28 mutations of the Rust (the note
  table, modifiers, banks, numpad, function keys, row keys, the Ctrl/Alt
  shortcuts, macros) were all caught.
- sample editor (`ft2_sample_ed_ref_tests.rs`, "sample_ed" group): 6,000
  sessions (FT2_TEST_SAMPLE_ED_SESSIONS) of random steps in lockstep on
  random instruments (8/16-bit samples, loops, odd lengths) and views:
  every exported function except the three play buttons (they need the
  audio device), with both answers to the dialogs, the mouse on the sample
  data and loop pins, the playback position line, writeSample(),
  sampleLine(), the fix-ups and allocation. All the C file's statics,
  smpEd_Rx1/2 included, are the Rust ones through pointers
  (`ref_sampleEdBind()`), and threads run inline. This group is compiled
  without -ffast-math and FP contraction (see C_BUGS.md, smpPos2Scr()).
  Steps the app can't make are kept out (scroll positions past the scroll
  bar's end, a bit depth button on a sample of that depth), and so are the
  fixed C bugs: paste_moves_the_loop_by_the_size_change,
  partial_copy_after_whole_copy and
  reinterpret_to_16_bit_keeps_the_loop_inside check those. Between steps
  the range and view are clamped as the screen's redraw does. Sample data
  is compared with the interpolation taps fixSample() writes around it. 29
  mutations of the Rust (fix-ups, drawing, cut/paste/crop, X-Fade, mouse
  editing, zoom, loop pins, the extension's functions) were all caught.
- instrument editor (`ft2_inst_ed_ref_tests.rs`, "inst_ed" group): 3,000
  sessions (FT2_TEST_INST_ED_SESSIONS) of random steps in lockstep on random
  instruments (envelopes, presets, settings, samples with data) and screens:
  every exported function, the mouse on the envelopes, piano and instrument
  switcher, drawPiano() playing and jamming, sanitizeInstrument() on garbage,
  fileIsInstr(), .xi saving (the file compared, then loaded back) and loading
  crafted, broken and truncated .xi/.pat files. The reference C's statics are
  the Rust ones through pointers (`updateVolEnv=(*ft2_ref_updateVolEnv)` etc.;
  `ref_instEdBind()` sets them), and its load/save/copy threads run inline
  through the same hook as the Rust's. After loads the busy pointer and the
  redraw flag aren't compared (the C left the pointer busy after a failed
  load); .xi files with more than 16 samples aren't loaded on the C side (a
  heap overflow). xi_with_more_than_16_samples and
  failed_load_clears_busy_pointer check those two fixes. 16 mutations of the
  Rust (envelope edits, the switcher's column edges, .xi/.pat fields,
  drawing) were all caught.
- pattern editing (`ft2_edit_ref_tests.rs`, "edit" group): 1,500 sessions
  (FT2_TEST_EDIT_SESSIONS) of random steps in lockstep on random songs and
  editing states (play/record modes, cursor column, masks, mark, recording
  options, modifier keys). The fixed C bugs are kept out of these steps
  (paste mask equal to the copy mask, the song's patterns allocated before
  key releases are recorded, small scale-fade factors, the modified flags
  set before scale-fades) and checked by paste_uses_the_paste_mask,
  key_release_into_next_pattern and scale_fade_text_and_flags.
- sample editor dialogs (`ft2_sample_ed_features_ref_tests.rs`, "features"
  group): 500 sessions (FT2_TEST_FEATURES_SESSIONS) of Resample, Echo, Mix
  and Volume dialog runs in lockstep. readInput(), SDL_CreateThread() and
  SDL_DetachThread() are renamed in the reference C to hooks that
  ft2_sample_ed_features.rs provides under cfg(test), so both sides' dialog
  loops get the same scripted input and run their threads inline; every
  frame is hashed through FLIP_HOOK. The C sample editor's view and drawn
  mark live in its statics, so each run starts from a freshly set up view
  on both sides. Echo/Mix/Volume results may be one step apart
  (-ffast-math). enter_starts_the_action_once and
  mix_into_missing_instrument show the two C bugs and check the fixes.
- sample effects (`ft2_smpfx_ref_tests.rs`, "smpfx" group): 2,000 sessions
  (FT2_TEST_SMPFX_SESSIONS) of random effect steps run in lockstep (state
  saved, C run, state restored, Rust run), with typed dialog input. The C
  sample editor draws the panel through the Rust functions, so the C side
  runs with the C's panel values copied into the Rust statics. After a
  filter or the saw waveform, points may be one step apart (-ffast-math in
  the C; checked to be at most one step, everything else exact).
  waveforms_leave_instrument_0_alone shows the C bug and checks the fix.
- trim (`ft2_trim_ref_tests.rs`, "trim" group): 2,000 sessions
  (FT2_TEST_TRIM_SESSIONS), each building the same random song for both
  sides and running the same random steps (option check boxes, initial
  flags, show/hide/toggle, reset, Calculate, Trim confirmed or not, the
  trim on its thread and then trimThreadDone() as the main loop does).
  Statics, song, patterns, instruments, sample data, editor/ui/cursor,
  screen and widgets must match after every step. Order list entries that
  would hit the C's stale mapping (C_BUGS.md) are moved first;
  trim_keeps_orders_of_empty_patterns shows the C bug and checks the fix.
  format_bytes_matches_c compares formatBytes() on 228,805 sizes.
- pattern drawing (`ft2_pattern_draw_ref_tests.rs`, "pattdraw" group): 20,000
  random steps (FT2_TEST_PATTDRAW_STEPS), each a pattern view drawn by both
  over the same random screen: random pattern data (invalid notes too, and
  an unallocated pattern), row count, current row, channel count/offset as
  the pattern editor sets them up, cursor, block mark (also the reversed
  one), pattern font and every pattern option; or pattTwoHexOut() at a
  random place. Screen, ui, editor and widgets must match.
- screens (`widgets/gui_ref_tests.rs`, uses the "draw" group's old
  `ft2_gui.c`): 3,000 random show/hide calls of the main screens and
  releases of stuck widgets, each from the same saved state; framebuffer,
  ui flags, widget tables and mouse must match. The C screens that need
  their own setup (Disk Op, about, config, help, nibbles, the top left
  extension screens) are left out.

A group can set
  `hooks` (C code compiled into the same translation unit as the old
  files) to reach their statics.

Tests touching global state take `test_support::lock_globals()`, and must not depend on what earlier tests left in it (they run in any order): reset the state a test relies on at its start.

## Generating struct mirrors

`tools/c_struct_to_rust.py HEADER:c_struct_t:RustName ...` prints the
`#[repr(C)]` Rust struct, the `ft2_layout.c` table and the `ft2_layout.rs`
check entry for each struct.

## Done

| Was (C/C++)                                   | Now (Rust)                                  |
|-----------------------------------------------|---------------------------------------------|
| `src/rtmidi/` (RtMidi)                        | `ft2_midi_backend.rs` (midir)               |
| `minimp3`, `miniflac`, `minivorbis`           | `ft2_audio_decode.rs` (symphonia)           |
| `ft2_tables.c`                                | `ft2_tables.rs`                             |
| `ft2_random.c`                                | `ft2_random.rs`                             |
| `ft2_hpc.c`                                   | `ft2_hpc.rs`                                |
| `ft2_unicode.c` (iconv / Win32 code pages)    | `ft2_unicode.rs` (built-in CP850 table)     |
| `mixer/ft2_mix.c`, `ft2_mix_macros.h`         | `mixer/ft2_mix.rs` (one generic routine)    |
| `mixer/ft2_windowed_sinc.c`                   | `mixer/ft2_windowed_sinc.rs`                |
| `ft2_structs.c` (`editor`, `ui`, `cursor`)    | `ft2_structs.rs`                            |
| `ft2_audio.c`                                 | `ft2_audio.rs`                              |
| `ft2_replayer.c`                              | `ft2_replayer.rs`                           |
| `modloaders/*.c` (XM, S3M, STM, MOD, STK, DIGI, BEM, IT) | `loaders/*.rs`                 |
| `smploaders/*.c` (WAV, AIFF, IFF, BRR, RAW, MP3/FLAC/OGG) | `loaders/*.rs`                |
| format detection in the loader drivers        | `loaders/detect.rs`                         |
| `scopes/*.c`                                  | `scopes/*.rs`                               |
| `ft2_module_saver.c`, `ft2_sample_saver.c`    | `savers/*.rs`                               |
| `gfxdata/*.c`                                | `gfxdata/mod.rs` (`include_bytes!`)         |
| `ft2_bmp.c`, drawing part of `ft2_gui.c`      | `ft2_bmp.rs`, `ft2_draw.rs`                 |
| `ft2_video.c`                                 | `ft2_video.rs`                              |
| `ft2_checkboxes.c`, `ft2_radiobuttons.c`, `ft2_pushbuttons.c`, `ft2_scrollbars.c`, `ft2_textboxes.c`, `ft2_sysreqs.c`, rest of `ft2_gui.c` | `widgets/*.rs` (tables in `widgets/tables.rs`; `ft2_keyboard.rs` mirrors `keyb_t`) |
| `ft2_config.c`                                | `ft2_config.rs` (`config` is Rust-owned; the `ft2_cfg*` accessor shims are gone) |
| `ft2_mouse.c`                                 | `ft2_mouse.rs` (`ft2_textboxes.rs` mirrors `textBox_t`) |
| `ft2_module_loader.c`, `ft2_sample_loader.c`  | `loaders/driver.rs`                         |
| `ft2_diskop.c`                                | `ft2_diskop.rs` (directory reading via the `libc` crate) |
| `ft2_wav_renderer.c`                          | `ft2_wav_renderer.rs`                       |
| `ft2_about.c`, `ft2_help.c` (+ `helpdata/ft2_help_data.h`), `ft2_nibbles.c`, `ft2_palette.c` | `ft2_about.rs`, `ft2_help.rs` (reads `helpdata/FT2.HLP` directly), `ft2_nibbles.rs`, `ft2_palette.rs` |
| `ft2_audioselector.c`, `ft2_midi.c`, `ft2_sampling.c` | `ft2_audioselector.rs`, `ft2_midi.rs` (`midi` is Rust-owned), `ft2_sampling.rs` |
| `ft2_pattern_draw.c`                          | `ft2_pattern_draw.rs`                       |
| `ft2_trim.c`                                  | `ft2_trim.rs`                               |
| `ft2_smpfx.c`                                 | `ft2_smpfx.rs`                              |
| `ft2_sample_ed_features.c`                    | `ft2_sample_ed_features.rs`                 |
| `ft2_edit.c`                                  | `ft2_edit.rs`                               |
| `ft2_pattern_ed.c`                            | `ft2_pattern_ed.rs` (`pattMark` is Rust-owned) |
| `ft2_inst_ed.c`                               | `ft2_inst_ed.rs`                            |
| `ft2_sample_ed.c`                             | `ft2_sample_ed.rs`                          |
| `ft2_keyboard.c`                              | `ft2_keyboard.rs` (`keyb` is Rust-owned)    |
| `ft2_events.c`                                | `ft2_events.rs` (+ `ft2_events_win32.rs`: Windows single-instancing and exception filter) |
| `ft2_main.c`                                  | `ft2_main.rs` (`main()` in `main.rs` calls it)  |
| `ft2_widget_tables.c`                         | `widgets/tables.rs`                         |

The `*_shim.c` files are gone too (their constants are Rust constants, and
the Rust message boxes take finished text: `showErrorMsg()`,
`loaderMsgBoxText()`). The C program's variadic message boxes, which only the
reference C calls, live in the test-only `ft2_test_shim.c`.

## Remaining

No C is in the program or compiled to build it, on any platform. Left in the
tree, for the differential tests only (`build.rs` compiles them with the
reference C when `FT2_REF_DIR` is set):
- `ft2_layout.c`, `ft2_test_shim.c`
- the headers (`src/*.h`, `mixer/*.h`, `scopes/*.h`)
The tools that turned the help text and the graphics into C headers
(`ft2hlp_to_h.c`, `bin2h.c`) are gone: the Rust embeds `helpdata/FT2.HLP`
and `gfxdata/bmp/*.bmp` directly with `include_bytes!`.

## Build scripts

The `make-*` scripts wrap Cargo (see HOW-TO-COMPILE.txt):
- `make-macos.sh`: x86_64 and arm64 builds linked against the app bundle's
  SDL2.framework (`SDL2_FRAMEWORK_DIR`, rpath `@executable_path/../Frameworks`),
  merged with lipo, ad-hoc signed with `ft2-clone.entitlements`.
- `make-linux.sh` (`-C target-cpu=native`, like the C's `-march=native`, in
  `target/native`), `make-linux-appimage.sh` (portable, linuxdeploy);
  `--no-midi` / the `*-nomidi.sh` scripts build without the `midi` feature
  (no midir, so no ALSA; there is no MIDI input then).
- `make-windows.cmd` (native MSVC), `make-windows.sh` (cross-compiled with
  cargo-zigbuild). `build.rs` finds SDL2 in `windows-sdl2/` (or `SDL2_DIR`)
  and compiles `src/ft2-clone.rc` (version info, icon, the manifest with
  per-monitor DPI awareness) with zig, windres or rc.exe.

The program's version comes from Cargo.toml (`PROG_VER_STR` is
"major.minor").

On Windows, the 8 Disk Op drive buttons come right after `PB_DISKOP_PARENT`,
so every push button ID after them is 8 higher there (`PB_DRIVE_SHIFT`).
