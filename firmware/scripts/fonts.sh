#!/bin/bash
FW="${FW:-$(cd "$(dirname "$0")/.." && pwd)}"
# Convert Roboto (Apache 2.0) into Rockbox .fnt bitmap fonts. Latin, Greek, Cyrillic, punctuation (to U+2122).
set -u
F=/usr/share/fonts/truetype/roboto/unhinted/RobotoTTF
O="$FW/themes/Material/.rockbox/fonts"
mkdir -p "$O"; cd "$O"
for s in 14 16 18 20; do ~/convttf -s 32 -l 8482 -p $s -o "$s-Roboto.fnt" "$F/Roboto-Regular.ttf"; done
for s in 16 18 22; do ~/convttf -s 32 -l 8482 -p $s -o "$s-Roboto-Medium.fnt" "$F/Roboto-Medium.ttf"; done
ls -l "$O"
cp "$O"/*.fnt ~/build-sim/simdisk/.rockbox/fonts/
