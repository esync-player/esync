#!/bin/bash
# Build one firmware from builds.json into a rockbox.zip the app can install.
# usage: ci-build.sh <build id> [out dir]      e.g. ci-build.sh custom
# Used by .github/workflows/firmware.yml; also works in WSL/Linux.
# Needs: the Rockbox ARM toolchain in $RBDEV (default /opt/rbdev; built with
# tools/rockboxdev.sh if missing), git, python3, zip, perl, make.
set -euo pipefail
FW="$(cd "$(dirname "$0")/.." && pwd)"
ID="$1"; OUT="${2:-$FW/out}"
RBDEV="${RBDEV:-/opt/rbdev}"
WORK="${WORK:-$HOME/rbsync-fw}"

field() { python3 -c "import json,sys; b=[b for b in json.load(open('$FW/builds.json'))['builds'] if b['id']=='$ID']; print((b[0].get('$1') or '') if b else sys.exit('unknown build $ID'))"; }
BASE=$(field base); PATCHES=$(field patches); TOOLCHAIN=$(field toolchain); COMPILER=$(field compiler)
echo "build $ID: base $BASE, patches ${PATCHES:-none}"

# Rockbox source at the base commit, with the patches applied.
SRC="$WORK/src-$ID"; rm -rf "$SRC"; mkdir -p "$SRC"; cd "$SRC"
git init -q && git remote add origin https://github.com/Rockbox/rockbox.git
git fetch -q --depth 1 origin "$BASE" && git checkout -q FETCH_HEAD
if [ -n "$PATCHES" ]; then
  git -c user.name=rbsync -c user.email=rbsync@localhost am -q "$FW/$PATCHES"/*.patch
fi

# Toolchain: built by tools/rockboxdev.sh from $TOOLCHAIN (default: the
# base itself). The tested builds use gcc 4.9.4 from Rockbox 4.0; newer
# Rockbox sources build gcc 9.5 by default, which gave a firmware whose USB
# drive never appeared on the iPod Classic.
if [ ! -x "$RBDEV/bin/arm-elf-eabi-gcc" ]; then
  mkdir -p "$RBDEV"
  TC="$WORK/toolchain-src"; rm -rf "$TC"; mkdir -p "$TC"
  (cd "$TC" && git init -q && git remote add origin https://github.com/Rockbox/rockbox.git \
     && git fetch -q --depth 1 origin "${TOOLCHAIN:-$BASE}" && git checkout -q FETCH_HEAD \
     && cd tools && ./rockboxdev.sh --target=a --prefix="$RBDEV" --makeflags="-j$(nproc)")
fi
export PATH="$RBDEV/bin:$PATH"
if [ -n "$COMPILER" ]; then
  have=$(arm-elf-eabi-gcc -dumpversion)
  [ "$have" = "$COMPILER" ] || { echo "toolchain is gcc $have, but build $ID needs gcc $COMPILER"; exit 1; }
fi

# Build: core + codecs + plugins, packed as rockbox.zip.
BD="$WORK/build-$ID"; rm -rf "$BD"; mkdir -p "$BD"; cd "$BD"
"$SRC/tools/configure" --target=ipod6g --type=N >/dev/null
make -j"$(nproc)" >make.log 2>&1 || { tail -40 make.log; exit 1; }
make zip >zip.log 2>&1 || { tail -40 zip.log; exit 1; }
VERSION=$(sed -n 's/^Version: *//p' rockbox-info.txt)

# Name the build inside the package, so the app can tell what's installed.
mkdir -p tag/.rockbox
python3 - "$ID" "$VERSION" "${GITHUB_SHA:-$(git -C "$FW" rev-parse HEAD 2>/dev/null || echo unknown)}" > tag/.rockbox/rbsync-firmware.json <<'PY'
import json, sys, datetime
print(json.dumps({"build": sys.argv[1], "version": sys.argv[2], "source_commit": sys.argv[3],
                  "built_at": datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")}, indent=2))
PY
(cd tag && zip -q ../rockbox.zip .rockbox/rbsync-firmware.json)

mkdir -p "$OUT"
cp rockbox.zip "$OUT/rockbox-$ID.zip"
cp rockbox-info.txt "$OUT/rockbox-info-$ID.txt"
echo "built $OUT/rockbox-$ID.zip (version $VERSION)"
