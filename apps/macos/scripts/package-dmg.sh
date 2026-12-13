#!/usr/bin/env bash
# Builds a Release Usaige.app (universal) and packs it into dist/Usaige-<version>-macos.dmg.
#
#   ./apps/macos/scripts/package-dmg.sh
#
# Signing: ad-hoc by default. Set SIGN_IDENTITY="Developer ID Application: …" (and notarize
# afterwards) once a Developer ID exists; see SPEC.md → Distribution.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
MAC="$ROOT/apps/macos"
DIST="$ROOT/dist"
DERIVED="$ROOT/target/xcode-release"
SIGN_IDENTITY="${SIGN_IDENTITY:--}"

"$MAC/scripts/build-core.sh"
command -v xcodegen >/dev/null || { echo "xcodegen missing: brew install xcodegen" >&2; exit 1; }
(cd "$MAC" && xcodegen generate --quiet)

xcodebuild -project "$MAC/Usaige.xcodeproj" -scheme Usaige -configuration Release \
  -derivedDataPath "$DERIVED" ARCHS="arm64 x86_64" ONLY_ACTIVE_ARCH=NO \
  CODE_SIGN_IDENTITY="$SIGN_IDENTITY" build | grep -E "error:|BUILD (SUCCEEDED|FAILED)" || true

APP="$DERIVED/Build/Products/Release/Usaige.app"
[ -d "$APP" ] || { echo "Build failed: $APP not found" >&2; exit 1; }
VERSION="$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$APP/Contents/Info.plist")"

STAGE="$(mktemp -d)"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
mkdir -p "$DIST"
DMG="$DIST/Usaige-$VERSION-macos.dmg"
rm -f "$DMG"
hdiutil create -volname "Usaige $VERSION" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
rm -rf "$STAGE"
# Checksum with the bare file name, so `shasum -a 256 -c` works next to the downloaded .dmg.
(cd "$DIST" && shasum -a 256 "$(basename "$DMG")") | tee "$DMG.sha256"

# Don't let the build copy host the widget: macOS may otherwise attach widgets to it instead of the installed app.
LSREGISTER=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
"$LSREGISTER" -u "$APP" 2>/dev/null || true
echo "Built $DMG"
