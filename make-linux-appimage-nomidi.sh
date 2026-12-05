#!/bin/bash

# Builds the AppImage without MIDI input (no ALSA needed).
exec "$(dirname "$0")/make-linux-appimage.sh" --no-midi
