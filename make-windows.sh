#!/bin/bash

# Cross-compiles the Windows build from macOS or Linux:
# release/win64/ft2-clone-win64.exe and release/win32/ft2-clone-win32.exe
# (SDL2.dll is already next to them). On Windows, use make-windows.cmd.
#
# Needs Rust (rustup.rs), zig (ziglang.org) and cargo-zigbuild:
#   cargo install cargo-zigbuild
#   rustup target add x86_64-pc-windows-gnu i686-pc-windows-gnu

set -e
cd "$(dirname "$0")"

for arch in win64 win32; do
    if [ $arch = win64 ]; then TARGET=x86_64-pc-windows-gnu; else TARGET=i686-pc-windows-gnu; fi
    echo "Compiling $arch binary, please wait patiently..."
    cargo zigbuild --release --target $TARGET
    cp target/$TARGET/release/ft2-clone.exe release/$arch/ft2-clone-$arch.exe
done

echo "Done. The executables can be found in 'release/win64' and 'release/win32'."
