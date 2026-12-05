#!/bin/bash

# Builds release/other/ft2-clone without MIDI input (no ALSA needed).
exec "$(dirname "$0")/make-linux.sh" --no-midi
