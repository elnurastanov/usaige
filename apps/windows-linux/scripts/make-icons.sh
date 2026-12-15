#!/usr/bin/env bash
# Renders the app icons for Windows and Linux from design/usaige-icon.svg (drawn by apps/macos/scripts/make-icon.py).
# Needs rsvg-convert (librsvg) and ImageMagick. Output: apps/windows-linux/icons/ (committed).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
SRC="$ROOT/design/usaige-icon.svg"
OUT="$ROOT/apps/windows-linux/icons"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

mkdir -p "$OUT"
for size in 16 24 32 48 64 128 256 512; do
  rsvg-convert -w "$size" -h "$size" "$SRC" -o "$TMP/$size.png"
done
cp "$TMP/32.png" "$OUT/32x32.png"
cp "$TMP/128.png" "$OUT/128x128.png"
cp "$TMP/256.png" "$OUT/128x128@2x.png"
cp "$TMP/512.png" "$OUT/icon.png"
magick "$TMP"/{16,24,32,48,64,256}.png "$OUT/icon.ico"
cp "$SRC" "$ROOT/apps/windows-linux/ui/icons/usaige.svg"
echo "Icons written to $OUT"
