#!/bin/bash
# Make a Rockbox working tree match this repository's patches: (re)create the
# branch rbsync-<build> at the build's base commit with the patches applied.
# firmware/patches/ is the single source of truth; working trees (a local
# checkout or a fork) are copies made with this.
# usage: patches-to-branch.sh <rockbox tree> [build id, default custom]
set -euo pipefail
FW="$(cd "$(dirname "$0")/.." && pwd)"
TREE="$1"; ID="${2:-custom}"
field() { python3 -c "import json,sys; b=[b for b in json.load(open('$FW/builds.json'))['builds'] if b['id']=='$ID']; print((b[0].get('$1') or '') if b else sys.exit('unknown build $ID'))"; }
BASE=$(field base); PATCHES=$(field patches)
[ -n "$PATCHES" ] || { echo "build $ID has no patches"; exit 1; }
cd "$TREE"
git diff --quiet && git diff --cached --quiet || { echo "$TREE has uncommitted changes; commit or stash them first"; exit 1; }
git cat-file -e "$BASE^{commit}" 2>/dev/null || git fetch -q origin "$BASE"
git checkout -q -B "rbsync-$ID" "$BASE"
git -c user.name=rbsync -c user.email=rbsync@localhost am -q "$FW/$PATCHES"/*.patch
echo "$TREE: branch rbsync-$ID = $BASE + $(ls "$FW/$PATCHES"/*.patch | wc -l) patches"
