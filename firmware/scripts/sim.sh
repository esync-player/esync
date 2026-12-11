#!/bin/bash
# sim.sh <outdir> <keyseq...>
# Runs the ipod6g simulator headless, presses keys (xdotool names, or "sleep:N"), screenshots on "shot:name".
set -u
OUT="$1"; shift
mkdir -p "$OUT"
pkill -f rockboxui 2>/dev/null; pkill Xvfb 2>/dev/null; sleep 0.5
Xvfb :99 -screen 0 320x240x24 >/dev/null 2>&1 &
sleep 1
export DISPLAY=:99 SDL_AUDIODRIVER=dummy
cd ~/build-sim
timeout 120 ./rockboxui --nobackground >/tmp/sim.log 2>&1 &
sleep 4
WID=$(timeout 5 xdotool search --name "Rockbox" | head -1)
echo "wid=$WID"
[ -n "$WID" ] && timeout 5 xdotool windowfocus "$WID"
for k in "$@"; do
  case "$k" in
    sleep:*) sleep "${k#sleep:}";;
    shot:*) timeout 10 import -window root "$OUT/${k#shot:}.png";;
    *) timeout 5 xdotool keydown "$k"; sleep 0.08; timeout 5 xdotool keyup "$k"; sleep 0.5;;
  esac
done
pkill -f rockboxui; pkill Xvfb
ls "$OUT"
