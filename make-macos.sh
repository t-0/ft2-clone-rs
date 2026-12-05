#!/bin/bash

# Builds release/macos/ft2-clone-macos.app: a universal (x86_64 + arm64)
# binary linked against the SDL2.framework inside the app bundle, ad-hoc
# signed with ft2-clone.entitlements (audio input, for sampling).
#
# Needs Rust (rustup.rs) with both macOS targets:
#   rustup target add x86_64-apple-darwin aarch64-apple-darwin
# and the Xcode Command Line Tools (clang, lipo, strip, codesign).

set -e
cd "$(dirname "$0")"

APP_DIR=release/macos/ft2-clone-macos.app
TARGET=$APP_DIR/Contents/MacOS/ft2-clone-macos

if [ "$(arch)" == "ppc" ]; then
    echo Sorry, PowerPC \(PPC\) is not supported...
    exit 1
fi

if command -v rustup &> /dev/null; then
    for t in x86_64-apple-darwin aarch64-apple-darwin; do
        if ! rustup target list --installed | grep -qx $t; then
            echo "Missing the Rust target $t. Install it with: rustup target add $t"
            exit 1
        fi
    done
fi

# link the bundle's SDL2.framework (found at run time in Contents/Frameworks)
export SDL2_FRAMEWORK_DIR="$PWD/$APP_DIR/Contents/Frameworks"

echo Compiling x86_64 binary, please wait patiently...
MACOSX_DEPLOYMENT_TARGET=10.12 cargo build --release --target x86_64-apple-darwin

echo Compiling arm64 binary, please wait patiently...
MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --release --target aarch64-apple-darwin

echo Building universal binary...
mkdir -p "$(dirname "$TARGET")"
rm -f "$TARGET"
lipo -create -output "$TARGET" \
    target/x86_64-apple-darwin/release/ft2-clone \
    target/aarch64-apple-darwin/release/ft2-clone
strip "$TARGET"
codesign --force -s - --entitlements ft2-clone.entitlements "$APP_DIR"

echo Done. The app can be found in \'release/macos\'.
