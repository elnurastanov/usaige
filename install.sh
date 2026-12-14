#!/bin/bash
# Installs the latest Usaige release on macOS.
#
#   curl -fsSL https://raw.githubusercontent.com/elnurastanov/usaige/main/install.sh | bash
#
# What it does: downloads the .dmg and its .sha256 from the latest GitHub release, checks the checksum and the
# app's code signature, copies Usaige.app to /Applications (or ~/Applications when /Applications isn't writable)
# and opens it. No sudo, nothing else is changed.
#
# Why: Usaige isn't notarized by Apple, so a .dmg downloaded in a browser makes macOS block the first launch.
# Files downloaded with curl aren't marked as "downloaded from the internet", so the app opens normally. This means
# you trust this script and the GitHub release instead of Apple's check; read the script before running it.
#
# Options (environment variables):
#   USAIGE_VERSION=0.1.0        install this version instead of the latest
#   USAIGE_INSTALL_DIR=<folder>  install into this folder

set -euo pipefail

REPO="elnurastanov/usaige"
APP_NAME="Usaige.app"

say()  { printf '\033[1m%s\033[0m\n' "$*"; }
fail() { printf '\033[31mError:\033[0m %s\n' "$*" >&2; exit 1; }
fetch() { curl --proto '=https' --tlsv1.2 -fsSL --retry 2 "$@"; }

[ "$(uname -s)" = "Darwin" ] || fail "Usaige is a macOS app."
major=$(sw_vers -productVersion | cut -d. -f1)
[ "$major" -ge 14 ] || fail "Usaige needs macOS 14 or newer."

# Version: latest release unless USAIGE_VERSION is set.
if [ -n "${USAIGE_VERSION:-}" ]; then
  tag="v${USAIGE_VERSION#v}"
else
  tag=$(fetch "https://api.github.com/repos/$REPO/releases/latest" |
        sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)
  [ -n "$tag" ] || fail "Couldn't find the latest release."
fi
case "$tag" in v[0-9]*.[0-9]*.[0-9]*) ;; *) fail "Unexpected version: $tag" ;; esac
version="${tag#v}"
dmg_name="Usaige-$version-macos.dmg"
base="https://github.com/$REPO/releases/download/$tag"

tmp=$(mktemp -d "${TMPDIR:-/tmp}/usaige-install.XXXXXX")
mount=""
cleanup() {
  [ -n "$mount" ] && hdiutil detach "$mount" -quiet 2>/dev/null || true
  rm -rf "$tmp"
}
trap cleanup EXIT

say "Downloading Usaige ${version}…"
fetch -o "$tmp/$dmg_name" "$base/$dmg_name" || fail "Download failed."
fetch -o "$tmp/$dmg_name.sha256" "$base/$dmg_name.sha256" || fail "Checksum download failed."

expected=$(awk '{print $1; exit}' "$tmp/$dmg_name.sha256")
actual=$(shasum -a 256 "$tmp/$dmg_name" | awk '{print $1}')
[ -n "$expected" ] && [ "$expected" = "$actual" ] || fail "Checksum mismatch: the download is damaged or was changed."

mount="$tmp/mount"
mkdir -p "$mount"
hdiutil attach "$tmp/$dmg_name" -nobrowse -readonly -noautoopen -mountpoint "$mount" -quiet || fail "Couldn't open the disk image."
[ -d "$mount/$APP_NAME" ] || fail "The disk image has no $APP_NAME."
codesign --verify --deep --strict "$mount/$APP_NAME" 2>/dev/null || fail "The app's code signature is broken."

# Where to install: an existing copy we can update, else /Applications, else ~/Applications.
if [ -n "${USAIGE_INSTALL_DIR:-}" ]; then
  dir="$USAIGE_INSTALL_DIR"
elif [ -w "/Applications/$APP_NAME" ] || { [ ! -e "/Applications/$APP_NAME" ] && [ -w /Applications ]; }; then
  dir="/Applications"
else
  dir="$HOME/Applications"
fi
mkdir -p "$dir"
target="$dir/$APP_NAME"

# Quit a running copy first.
if pgrep -xq Usaige; then
  osascript -e 'tell application id "app.usaige" to quit' >/dev/null 2>&1 || pkill -x Usaige || true
  sleep 1
fi

say "Installing to ${target}…"
if [ -d "$target" ]; then
  # Replace the contents in place (works even when the parent folder isn't writable).
  rm -rf "$target/Contents"
  ditto "$mount/$APP_NAME" "$target"
else
  ditto "$mount/$APP_NAME" "$target"
fi
# In case an earlier browser download left the "downloaded from the internet" mark on this copy.
xattr -dr com.apple.quarantine "$target" 2>/dev/null || true

if [ "$dir" != "/Applications" ] && [ -e "/Applications/$APP_NAME" ]; then
  say "Note: another copy is in /Applications. Delete it so macOS doesn't mix up the two (widgets)."
fi

if [ -z "${USAIGE_INSTALL_DIR:-}" ]; then
  open "$target"
fi
say "Done. Usaige $version is installed."
