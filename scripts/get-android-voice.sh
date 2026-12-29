#!/bin/sh
# Put the DJ voice's engine (sherpa-onnx, 64-bit phones only) into the Android
# app. The version is pinned: crates/core/src/dj_local.rs is written for it.
set -eu
cd "$(dirname "$0")/.."
to=src-tauri/gen/android/app/src/main/jniLibs/arm64-v8a
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl -fL --retry 5 --retry-all-errors -o "$tmp/engine.tar.bz2" \
  https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.3/sherpa-onnx-v2.0.3-android.tar.bz2
echo "2a30b222abae6d5cf544df4a1c27944279449c25dbb9c755097189cb45db1df0  $tmp/engine.tar.bz2" | sha256sum -c -
mkdir "$tmp/engine"
tar xjf "$tmp/engine.tar.bz2" -C "$tmp/engine"
mkdir -p "$to"
for lib in libonnxruntime.so libsherpa-onnx-c-api.so; do
  cp "$tmp/engine/jniLibs/arm64-v8a/$lib" "$to/$lib"
done
ls -l "$to"
