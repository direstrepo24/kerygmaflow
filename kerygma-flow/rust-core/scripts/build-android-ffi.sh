#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
REPO_ROOT="$(cd "$ROOT_DIR/.." && pwd)"
JNILIBS="$REPO_ROOT/compose-app/composeApp/src/androidMain/jniLibs"
KT_OUT="$REPO_ROOT/compose-app/composeApp/src/androidMain/kotlin"

cd "$ROOT_DIR"

echo "==> [1/2] Building libkf_ffi.so for Android arm64-v8a (requires cargo-ndk + Android NDK)"
cargo ndk -t arm64-v8a -o "$JNILIBS" build --release -p kf-ffi

echo "==> [2/2] Generating Kotlin UniFFI bindings -> $KT_OUT"
mkdir -p "$KT_OUT"
cargo run -p kf-ffi --bin uniffi-bindgen -- \
  generate --library "$JNILIBS/arm64-v8a/libkf_ffi.so" \
  --language kotlin --out-dir "$KT_OUT"

echo "✅ Android libkf_ffi.so & Kotlin bindings ready."
