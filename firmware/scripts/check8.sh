#!/bin/bash
FW="${FW:-$(cd "$(dirname "$0")/.." && pwd)}"
CW=~/rockbox/tools/checkwps/output/checkwps.ipod6g
R="$FW/themes"
for k in ${@:-Phosphor Broadsheet Nightdrive SideA Blueprint Grid PixelQuest LateNight}; do
  for e in sbs wps; do
    out=$("$CW" "$R/$k/.rockbox/wps/$k.$e" 2>&1)
    echo "$out" | grep -q "parsed OK" && echo "OK   $k.$e" || { echo "FAIL $k.$e"; echo "$out" | tail -3; }
  done
done
