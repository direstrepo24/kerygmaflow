#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
REPO_ROOT="$(cd "$ROOT_DIR/.." && pwd)"
KT_OUT="$REPO_ROOT/compose-app/composeApp/src/desktopMain/kotlin"
RES_OUT="$REPO_ROOT/compose-app/composeApp/src/desktopMain/resources/darwin-aarch64"

cd "$ROOT_DIR"

echo "==> [1/3] Building libkf_ffi.dylib (macOS Apple Silicon)"
cargo build --manifest-path "$ROOT_DIR/Cargo.toml" -p kf-ffi --release

DYLIB_PATH="$ROOT_DIR/target/release/libkf_ffi.dylib"
if [[ ! -f "$DYLIB_PATH" ]]; then
  echo "ERROR: Expected $DYLIB_PATH not found" >&2
  exit 1
fi

echo "==> [2/3] Generating UniFFI Kotlin bindings -> $KT_OUT"
mkdir -p "$KT_OUT" "$RES_OUT"
cargo run --manifest-path "$ROOT_DIR/Cargo.toml" -p kf-ffi --bin uniffi-bindgen -- \
  generate --library "$DYLIB_PATH" --language kotlin --out-dir "$KT_OUT"

echo "==> [3/3] Staging libkf_ffi.dylib -> $RES_OUT"
cp "$DYLIB_PATH" "$RES_OUT/libkf_ffi.dylib"

echo "✅ Done! dylib & Kotlin UniFFI bindings ready."
