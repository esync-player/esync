#!/bin/bash
FW="${FW:-$(cd "$(dirname "$0")/.." && pwd)}"
# Make Plain's icons, validate with checkwps, copy theme + one test album into the simulator's disk, set it active.
set -u
T="$FW/themes/Plain/.rockbox"
mkdir -p "$T/wps/Plain"
# 12x12 icons, magenta = transparent
convert -size 12x12 xc:'#ff00ff' +antialias -fill '#202020' -draw 'polygon 2,1 2,10 10,5.5' BMP3:"$T/wps/Plain/play.bmp"
convert -size 12x12 xc:'#ff00ff' +antialias -fill '#202020' -draw 'rectangle 2,1 4,10' -draw 'rectangle 7,1 9,10' BMP3:"$T/wps/Plain/pause.bmp"
CW=$(ls ~/rockbox/tools/checkwps/checkwps.ipod6g* 2>/dev/null | head -1)
echo "checkwps: $CW"
SD=~/build-sim/simdisk
cp -r "$T/." "$SD/.rockbox/"
if [ -n "$CW" ]; then
  for f in "$SD/.rockbox/wps/Plain.sbs" "$SD/.rockbox/wps/Plain.wps"; do (cd "$SD" && "$CW" "$f" 2>&1 | tail -3); done
fi
# use the theme on next sim start
cat "$SD/.rockbox/themes/Plain.cfg" > "$SD/.rockbox/config.cfg"
echo "database scan paths: /Music" >> "$SD/.rockbox/config.cfg"
ls "$SD/Music" 2>/dev/null | head
