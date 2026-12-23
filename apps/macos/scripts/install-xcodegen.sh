#!/usr/bin/env bash
# CI only: installs XcodeGen from its own release, which runs on Intel and Apple silicon. Homebrew has no prebuilt
# XcodeGen for Intel Macs and compiles it there, which takes about 10 minutes.
# To update: change the version and the checksum (shown next to xcodegen.zip on XcodeGen's release page).
set -euo pipefail

VERSION=2.49.1
SHA256=85a9fc411a8d0c1679093b9cd56f6cc4d6b360758eb8a0819cc730e10730f63b

DIR="$RUNNER_TEMP/xcodegen-$VERSION"
mkdir -p "$DIR"
curl -fsSL --retry 3 -o "$DIR/xcodegen.zip" \
  "https://github.com/yonaskolb/XcodeGen/releases/download/$VERSION/xcodegen.zip"
echo "$SHA256  $DIR/xcodegen.zip" | shasum -a 256 -c -
unzip -q "$DIR/xcodegen.zip" -d "$DIR"
"$DIR/xcodegen/bin/xcodegen" --version
echo "$DIR/xcodegen/bin" >> "$GITHUB_PATH"
