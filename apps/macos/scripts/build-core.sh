#!/usr/bin/env bash
# Builds the Rust core as a universal (arm64 + x86_64) static XCFramework and generates its Swift bindings.
#
# Output (both git-ignored):
#   apps/macos/Frameworks/UsaigeCore.xcframework
#   apps/macos/Generated/usaige_core.swift
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
MAC="$ROOT/apps/macos"
BUILD="$ROOT/target/apple"
TARGETS=(aarch64-apple-darwin x86_64-apple-darwin)
PROFILE="${PROFILE:-release}"
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.0}"

cd "$ROOT"
for t in "${TARGETS[@]}"; do
  rustup target list --installed | grep -qx "$t" || rustup target add "$t"
  cargo build -p usaige-core --lib --profile "$PROFILE" --target "$t"
done

rm -rf "$BUILD" && mkdir -p "$BUILD/headers" "$BUILD/bindings"
lipo -create \
  "target/aarch64-apple-darwin/$PROFILE/libusaige_core.a" \
  "target/x86_64-apple-darwin/$PROFILE/libusaige_core.a" \
  -output "$BUILD/libusaige_core.a"

cargo run -q -p usaige-core --features bindgen --bin uniffi-bindgen -- generate \
  --library "target/aarch64-apple-darwin/$PROFILE/libusaige_core.dylib" \
  --language swift --out-dir "$BUILD/bindings"

cp "$BUILD/bindings/usaige_coreFFI.h" "$BUILD/headers/"
cp "$BUILD/bindings/usaige_coreFFI.modulemap" "$BUILD/headers/module.modulemap"

rm -rf "$MAC/Frameworks/UsaigeCore.xcframework"
mkdir -p "$MAC/Frameworks" "$MAC/Generated"
xcodebuild -create-xcframework \
  -library "$BUILD/libusaige_core.a" -headers "$BUILD/headers" \
  -output "$MAC/Frameworks/UsaigeCore.xcframework" >/dev/null
cp "$BUILD/bindings/usaige_core.swift" "$MAC/Generated/usaige_core.swift"

echo "Core ready: $MAC/Frameworks/UsaigeCore.xcframework"
