#!/bin/bash
# Make each theme's preview.png (Now Playing) and preview-menu.png (main
# menu) with the ipod6g simulator (build it with build-sim.sh). The app
# shows these on its Themes page. Needs a few tagged tracks with cover art
# under ~/build-sim/simdisk/Music/<Artist>/<Album>/ (first entries in Files).
FW="${FW:-$(cd "$(dirname "$0")/.." && pwd)}"
set -u
SD=~/build-sim/simdisk/.rockbox
OUT=$(mktemp -d)
for t in "$FW"/themes/*/; do
  k=$(basename "$t"); case "$k" in _*|shots) continue;; esac
  [ $# -gt 0 ] && [[ " $* " != *" $k "* ]] && continue
  cp -r "$t.rockbox/." "$SD/"
  cp "$(ls "$t.rockbox/themes/"*.cfg | head -1)" "$SD/config.cfg"
  # Files > Music > artist > album > first track
  timeout 100 bash "$FW/scripts/sim.sh" "$OUT" "sleep:1" "shot:$k-menu" Return "sleep:1" Return Return Return Return "sleep:4" "shot:$k-wps" >/dev/null 2>&1
  cp "$OUT/$k-wps.png" "$t/preview.png" && cp "$OUT/$k-menu.png" "$t/preview-menu.png" && echo "$k ok"
done
