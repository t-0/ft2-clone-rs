#!/bin/bash

# Builds release/linux/ft2-clone-<arch>.AppImage (portable: no -march=native).
#   ./make-linux-appimage.sh            with MIDI input (needs the ALSA dev package)
#   ./make-linux-appimage.sh --no-midi  without MIDI input (no ALSA needed)
#
# Needs Rust (rustup.rs), a C compiler, pkg-config, the SDL2 dev package and
# curl (downloads linuxdeploy).

set -e
cd "$(dirname "$0")"

LINUXDEPLOY="linuxdeploy-$(uname -m).AppImage"
BUILDDIR="release/linux"

FEATURES=
if [ "$1" = "--no-midi" ]; then
    FEATURES=--no-default-features
fi

rm -f "$BUILDDIR/$LINUXDEPLOY" "$BUILDDIR/ft2-clone.desktop"
rm -rf "$BUILDDIR/ft2-clone.AppDir"
echo Compiling, please wait patiently...

cargo build --release $FEATURES
mkdir -p "$BUILDDIR/ft2-clone.AppDir/usr/bin"
cp target/release/ft2-clone "$BUILDDIR/ft2-clone.AppDir/usr/bin/ft2-clone"

curl "https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/$LINUXDEPLOY" -L -o "$BUILDDIR/$LINUXDEPLOY"
chmod +x "$BUILDDIR/$LINUXDEPLOY"

cat >"$BUILDDIR/ft2-clone.desktop" <<DESKTOP
[Desktop Entry]
Name=ft2-clone
Exec=ft2-clone
Icon=ft2-clone
Type=Application
Categories=Audio;AudioVideo;
DESKTOP

ROOTDIR="$PWD"
cd "$BUILDDIR"
"./$LINUXDEPLOY" --appdir ft2-clone.AppDir --output appimage --icon-file "$ROOTDIR/src/gfxdata/icon/ft2-clone.png" --icon-filename "ft2-clone" --desktop-file "ft2-clone.desktop"

echo "Done. The AppImage can be found at '$BUILDDIR/ft2-clone-$(uname -m).AppImage'."
