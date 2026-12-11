#!/bin/bash
# Put the stock Rockbox fonts each theme uses into that theme's own fonts/
# folder, so every theme is complete on its own (the app installs a theme
# as-is, and an iPod without Rockbox's font pack would otherwise lack them).
# Needs ~/rockbox (source) for the .bdf files and tools/convbdf.
FW="${FW:-$(cd "$(dirname "$0")/.." && pwd)}"
set -u
make -C ~/rockbox/tools convbdf >/dev/null
for t in "$FW"/themes/*/; do
  case "$(basename "$t")" in _*|shots) continue;; esac
  for f in $(grep -rhoE '[0-9]+-[A-Za-z0-9_-]+\.fnt' "$t.rockbox/themes" "$t.rockbox/wps" 2>/dev/null | sort -u); do
    [ -f "$t.rockbox/fonts/$f" ] && continue
    bdf=~/rockbox/fonts/"${f%.fnt}".bdf
    if [ -f "$bdf" ]; then
      mkdir -p "$t.rockbox/fonts"
      ~/rockbox/tools/convbdf -f -o "$t.rockbox/fonts/$f" "$bdf" >/dev/null
      echo "$(basename "$t"): $f"
    else
      echo "$(basename "$t"): $f NOT FOUND" >&2
    fi
  done
done
