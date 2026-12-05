#!/bin/bash

# Builds release/other/ft2-clone for this machine's CPU.
#   ./make-linux.sh            with MIDI input (needs the ALSA dev package)
#   ./make-linux.sh --no-midi  without MIDI input (no ALSA needed)
#
# Needs Rust (rustup.rs), a C compiler, pkg-config and the SDL2 dev package
# (see HOW-TO-COMPILE.txt).

set -e
cd "$(dirname "$0")"

FEATURES=
MSG=
if [ "$1" = "--no-midi" ]; then
    FEATURES=--no-default-features
    MSG=" (with no MIDI functionality)"
fi

echo "Compiling$MSG, please wait patiently..."

# (tuned for this CPU, like the C build's -march=native: a separate target
# dir so it doesn't rebuild the portable build in target/)
RUSTFLAGS="-C target-cpu=native" cargo build --release $FEATURES --target-dir target/native

mkdir -p release/other
cp target/native/release/ft2-clone release/other/ft2-clone

echo Done. The executable can be found in \'release/other\'.
