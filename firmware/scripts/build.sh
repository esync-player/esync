#!/bin/bash
# Usage: build.sh <builddir>   (builds Rockbox ipod6g "normal" from ~/rockbox)
set -u
export PATH=/opt/rbdev/bin:$PATH
BD="$HOME/$1"
rm -rf "$BD"; mkdir -p "$BD" && cd "$BD" || exit 1
../rockbox/tools/configure --target=ipod6g --type=N > cfg.log 2>&1; echo "configure=$?"
make -j16 > make.log 2>&1; echo "make=$?"
tail -3 make.log
ls -l rockbox.ipod
grep -E 'Version|Binary size|Actual size|gcc:' rockbox-info.txt
