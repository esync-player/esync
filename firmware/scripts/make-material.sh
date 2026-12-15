#!/bin/bash
FW="${FW:-$(cd "$(dirname "$0")/.." && pwd)}"
# Images for the Material theme (magenta ff00ff = transparent in Rockbox), then deploy to the simulator.
set -eu
D="$FW/themes/Material/.rockbox"
I="$D/wps/Material"; mkdir -p "$I"
SURF='#0a0a0c'; SC='#4a0d18'; PRI='#e1062c'; ONS='#f2f2f4'
convert -size 12x12 xc:'#ff00ff' +antialias -fill "$ONS" -draw 'polygon 2,1 2,10 10,5.5' BMP3:"$I/play.bmp"
convert -size 12x12 xc:'#ff00ff' +antialias -fill "$ONS" -draw 'rectangle 2,1 4,10' -draw 'rectangle 7,1 9,10' BMP3:"$I/pause.bmp"
# selected-row pill (secondary container), fully rounded ends, on surface
convert -size 304x24 xc:"$SURF" -fill "$SC" -draw 'roundrectangle 0,0 303,23 12,12' BMP3:"$I/pill.bmp"
# chip behind position / up next
convert -size 148x26 xc:"$SURF" -fill "$SC" -draw 'roundrectangle 0,0 147,25 8,8' BMP3:"$I/chip.bmp"
# art mask: transparent rounded square, surface-coloured corners
convert -size 128x128 xc:"$SURF" +antialias -fill '#ff00ff' -draw 'roundrectangle 0,0 127,127 12,12' BMP3:"$I/artmask.bmp"
# slider thumb: primary dot on surface
convert -size 16x16 xc:'#ff00ff' -fill "$PRI" -draw 'circle 7.5,7.5 7.5,1.5' -fill none BMP3:"$I/thumb.bmp"
convert -size 288x4 xc:"$SC" BMP3:"$I/track.bmp"
rm -f "$I/chip.bmp" "$I/thumb.bmp" "$I/track.bmp"
SD=~/build-sim/simdisk/.rockbox
cp -r "$D/." "$SD/"
cp "$D/themes/Material.cfg" "$SD/config.cfg"
ls "$I"
