#!/bin/bash
# After changing the firmware in a Rockbox working tree, write the commits on
# top of the build's base back into this repository's patch folder (which
# replaces the old patch files). Then commit them here and open a PR: the
# Firmware workflow builds them, and only main reaches the app.
# usage: branch-to-patches.sh <rockbox tree> [build id, default custom] [branch, default HEAD]
set -euo pipefail
FW="$(cd "$(dirname "$0")/.." && pwd)"
TREE="$1"; ID="${2:-custom}"; BRANCH="${3:-HEAD}"
field() { python3 -c "import json,sys; b=[b for b in json.load(open('$FW/builds.json'))['builds'] if b['id']=='$ID']; print((b[0].get('$1') or '') if b else sys.exit('unknown build $ID'))"; }
BASE=$(field base); PATCHES=$(field patches)
[ -n "$PATCHES" ] || { echo "build $ID has no patches"; exit 1; }
cd "$TREE"
git merge-base --is-ancestor "$BASE" "$BRANCH" || { echo "$BRANCH isn't based on $BASE"; exit 1; }
N=$(git rev-list --count "$BASE..$BRANCH")
[ "$N" -gt 0 ] || { echo "no commits on $BRANCH after $BASE"; exit 1; }
rm -f "$FW/$PATCHES"/[0-9][0-9][0-9][0-9]-*.patch
git format-patch -q --no-signature --zero-commit -o "$FW/$PATCHES" "$BASE..$BRANCH"
echo "wrote $N patches to $FW/$PATCHES"
