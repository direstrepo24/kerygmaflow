#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
REPO_ROOT="$(cd "$ROOT_DIR/.." && pwd)"
SWIFT_OUT="$REPO_ROOT/compose-app/iosApp/GeneratedFFI"

cd "$ROOT_DIR"

echo "==> [1/3] Building kf-ffi staticlibs for iOS (device + simulator)"
cargo build --release -p kf-ffi --target aarch64-apple-ios
cargo build --release -p kf-ffi --target aarch64-apple-ios-sim

echo "==> [2/3] Generating Swift UniFFI bindings -> $SWIFT_OUT"
mkdir -p "$SWIFT_OUT"
cargo run -p kf-ffi --bin uniffi-bindgen -- \
  generate --library "$ROOT_DIR/target/aarch64-apple-ios/release/libkf_ffi.a" \
  --language swift --out-dir "$SWIFT_OUT"

echo "==> [3/3] Creating KerygmaFlowFFI.xcframework"
rm -rf "$SWIFT_OUT/KerygmaFlowFFI.xcframework"
xcodebuild -create-xcframework \
  -library "$ROOT_DIR/target/aarch64-apple-ios/release/libkf_ffi.a" -headers "$SWIFT_OUT" \
  -library "$ROOT_DIR/target/aarch64-apple-ios-sim/release/libkf_ffi.a" -headers "$SWIFT_OUT" \
  -output "$SWIFT_OUT/KerygmaFlowFFI.xcframework"

echo "✅ iOS XCFramework & Swift bindings ready at $SWIFT_OUT"
