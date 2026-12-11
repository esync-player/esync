#!/bin/bash
FW="${FW:-$(cd "$(dirname "$0")/.." && pwd)}"
# Generate the "Plain Dark" theme from Plain by swapping the colour palette.
set -eu
R="$FW/themes"
S="$R/Plain/.rockbox"; D="$R/PlainDark/.rockbox"
rm -rf "$R/PlainDark"; mkdir -p "$D/themes" "$D/wps/PlainDark"
MAP='s/f7f7f5/141414/g; s/ededeb/1e1e1e/g; s/cfcfcb/2c2c2c/g; s/202020/ececec/g; s/55554f/b4b4ae/g; s/6b6b6b/9a9a96/g; s/404040/d0d0d0/g; s/e4e4e0/262626/g; s/dcdcd8/333333/g; s/8a8a86/858580/g'
sed -e "$MAP" "$S/wps/Plain.sbs" > "$D/wps/PlainDark.sbs"
sed -e "$MAP" "$S/wps/Plain.wps" > "$D/wps/PlainDark.wps"
sed -e "$MAP" -e 's#/Plain\.#/PlainDark.#g' -e 's/^# Plain:/# Plain Dark:/' "$S/themes/Plain.cfg" > "$D/themes/Plain Dark.cfg"
convert -size 12x12 xc:'#ff00ff' +antialias -fill '#ececec' -draw 'polygon 2,1 2,10 10,5.5' BMP3:"$D/wps/PlainDark/play.bmp"
convert -size 12x12 xc:'#ff00ff' +antialias -fill '#ececec' -draw 'rectangle 2,1 4,10' -draw 'rectangle 7,1 9,10' BMP3:"$D/wps/PlainDark/pause.bmp"
SD=~/build-sim/simdisk/.rockbox
cp -r "$D/." "$SD/"
cp "$D/themes/Plain Dark.cfg" "$SD/config.cfg"
grep -n "wps:\|sbs:\|color" "$SD/config.cfg"
