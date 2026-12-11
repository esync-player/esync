#!/bin/bash
# Build the ipod6g UI simulator (desktop app that runs Rockbox's UI) + checkwps, from ~/rockbox (current branch).
set -u
BD="$HOME/build-sim"
rm -rf "$BD"; mkdir -p "$BD" && cd "$BD" || exit 1
../rockbox/tools/configure --target=ipod6g --type=s > cfg.log 2>&1; echo "configure=$?"
make -j16 > make.log 2>&1; echo "make=$?"
make install > install.log 2>&1; echo "install=$?"
tail -3 make.log
ls -la rockboxui simdisk 2>&1 | head
# checkwps (theme syntax checker)
mkdir -p "$HOME/build-checkwps" && cd "$HOME/build-checkwps"
make -C ../rockbox/tools/checkwps -f Makefile 2>/dev/null >/dev/null
cd ~/rockbox/tools/checkwps && ./buildall.sh > /tmp/checkwps.log 2>&1; echo "checkwps=$?"; ls ~/rockbox/tools/checkwps | grep -i ipod6g
