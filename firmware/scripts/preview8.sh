#!/bin/bash
FW="${FW:-$(cd "$(dirname "$0")/.." && pwd)}"
# Preview each theme in the simulator: menu + now playing, then a contact sheet.
# usage: preview8.sh [ThemeKey ...]   (default: all eight)
R="$FW/themes"
OUT="$R/shots/eight"; mkdir -p "$OUT"
SD=~/build-sim/simdisk/.rockbox
KEYS="${@:-Phosphor Broadsheet Nightdrive SideA Blueprint Grid PixelQuest LateNight}"
for k in $KEYS; do
  cp -r "$R/$k/.rockbox/." "$SD/"
  cfg=$(ls "$R/$k/.rockbox/themes/"*.cfg | head -1)
  cp "$cfg" "$SD/config.cfg"
  bash "$FW/scripts/sim.sh" "$OUT" "sleep:1" Down Down "shot:$k-1menu" Up Up Return Return Return Return "sleep:1" Return "sleep:3" "shot:$k-2wps" >/dev/null 2>&1
  grep -i -E "error|unable|fail" /tmp/sim.log | grep -v playername | sed "s/^/[$k] /" | head -5
done
cd "$OUT" && montage $(for k in Phosphor Broadsheet Nightdrive SideA Blueprint Grid PixelQuest LateNight; do [ -f "$k-1menu.png" ] && echo "$k-1menu.png $k-2wps.png"; done) -tile 4x -geometry +6+6 -background '#444' contact.png && echo contact ok
