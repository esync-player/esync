#!/bin/bash
FW="${FW:-$(cd "$(dirname "$0")/.." && pwd)}"
# Convert open-licensed fonts for the eight themes into Rockbox .fnt files.
# Output goes to theme/_fonts (shared), then copied into each theme by gen8.py.
set -u
O="$FW/themes/_fonts"; mkdir -p "$O"; cd "$O"
cv() { # name ttf size [lo hi]
  local lo=${4:-32} hi=${5:-8482}
  [ -f "$1.fnt" ] || ~/convttf -s $lo -l $hi -p $3 -o "$1.fnt" "$2" >/dev/null 2>&1 || echo "FAIL $1"
}
f() { fc-match -f '%{file}' "$1"; }
cv 22-DejaVuSerif-Bold "$(f 'DejaVu Serif:bold')" 22
cv 18-PlexSerif "$(f 'IBM Plex Serif')" 18
cv 15-PlexSerif "$(f 'IBM Plex Serif')" 15
cv 14-PlexSerif-Italic "$(f 'IBM Plex Serif:italic')" 14
cv 24-URWGothic-Demi "$(f 'URW Gothic:demi')" 24
cv 18-URWGothic-Demi "$(f 'URW Gothic:demi')" 18
cv 16-URWGothic-Book "$(f 'URW Gothic:book')" 16
cv 18-RobotoCond-Bold "$(f 'Roboto Condensed:bold')" 18
cv 16-RobotoCond "$(f 'Roboto Condensed')" 16
cv 18-RobotoCond "$(f 'Roboto Condensed')" 18
cv 22-RobotoCond-Bold-Digits "$(f 'Roboto Condensed:bold')" 22 32 64
cv 14-PlexMono "$(f 'IBM Plex Mono')" 14
cv 16-PlexMono "$(f 'IBM Plex Mono')" 16
cv 18-PlexMono-Bold "$(f 'IBM Plex Mono:bold')" 18
cv 26-Spartan-Bold "$(f 'League Spartan:bold')" 26
cv 20-Spartan-Bold "$(f 'League Spartan:bold')" 20
cv 70-Spartan-Black-Digits "$(f 'League Spartan:black')" 70 48 57
cv 16-Lato "$(f 'Lato')" 16
cv 18-Lato "$(f 'Lato')" 18
cv 14-Lato-Light "$(f 'Lato:light')" 14
cv 16-Lato-Light "$(f 'Lato:light')" 16
cv 24-P052-Italic "$(f 'P052:italic')" 24
ls -la "$O" | awk '{print $5, $9}'
cp "$O"/*.fnt ~/build-sim/simdisk/.rockbox/fonts/
for x in "$O"/*.fnt; do python3 - "$x" <<'EOF'
import sys,struct
b=open(sys.argv[1],'rb').read(12)
print(sys.argv[1].split('/')[-1], "height", struct.unpack('<H',b[6:8])[0])
EOF
done
