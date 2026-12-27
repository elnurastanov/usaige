#!/bin/bash
# Installs the latest Usaige release on macOS or Linux. (Windows: see install.ps1.)
#
#   curl -fsSL https://raw.githubusercontent.com/elnurastanov/usaige/main/install.sh | bash
#
# Every download is checked against the SHA-256 GitHub shows for it on the release before anything is installed.
#
# macOS: downloads the .dmg, checks the app's code signature, copies Usaige.app to /Applications (or ~/Applications
#   when /Applications isn't writable) and opens it. No sudo, nothing else is changed.
#   Why: Usaige isn't notarized by Apple, so a .dmg downloaded in a browser makes macOS block the first launch.
#   Files downloaded with curl aren't marked as "downloaded from the internet", so the app opens normally. This
#   means you trust this script and the GitHub release instead of Apple's check; read the script before running it.
#
# Linux (x86-64): installs the package for your system and starts Usaige.
#   - apt (Debian, Ubuntu, Mint…)     → the .deb, with sudo apt-get
#   - dnf or zypper (Fedora, openSUSE) → the .rpm, with sudo dnf / zypper
#   - anything else (Arch, …)          → the AppImage, unpacked into ~/.local/share/usaige with a menu entry and
#                                        ~/.local/bin/usaige. No sudo, and no FUSE needed.
#   The tray icon needs a tray in your panel (GNOME: the AppIndicator extension).
#
# Options (environment variables):
#   USAIGE_VERSION=0.3.0              install this version instead of the latest
#   USAIGE_INSTALL_DIR=<folder>       macOS: install into this folder; Linux (AppImage): unpack into this folder
#   USAIGE_LINUX_FORMAT=appimage      Linux: deb, rpm or appimage instead of the automatic choice
#                                     (appimage installs for your user only, without sudo)

set -euo pipefail

REPO="elnurastanov/usaige"

say()  { printf '\033[1m%s\033[0m\n' "$*"; }
note() { printf '%s\n' "$*"; }
fail() { printf '\033[31mError:\033[0m %s\n' "$*" >&2; exit 1; }
fetch() { curl --proto '=https' --tlsv1.2 -fsSL --retry 2 "$@"; }

tmp=$(mktemp -d "${TMPDIR:-/tmp}/usaige-install.XXXXXX")
mount=""
cleanup() {
  [ -n "$mount" ] && hdiutil detach "$mount" -quiet 2>/dev/null || true
  rm -rf "$tmp"
}
trap cleanup EXIT

# Reads GitHub's answer about the release in $tmp/release.json: one "key": "value" per line, whatever its layout.
release_fields() { tr ',{' '\n\n' < "$tmp/release.json"; }

# The release tag: latest unless USAIGE_VERSION is set. Leaves GitHub's answer in $tmp/release.json.
release_tag() {
  local tag
  if [ -n "${USAIGE_VERSION:-}" ]; then
    tag="v${USAIGE_VERSION#v}"
    fetch -o "$tmp/release.json" "https://api.github.com/repos/$REPO/releases/tags/$tag" ||
      fail "Couldn't find release $tag: https://github.com/$REPO/releases"
  else
    fetch -o "$tmp/release.json" "https://api.github.com/repos/$REPO/releases/latest" ||
      fail "Couldn't find the latest release."
    tag=$(release_fields | awk -F'"' '$2 == "tag_name" { print $4 }')
    [ -n "$tag" ] || fail "Couldn't find the latest release."
  fi
  case "$tag" in v[0-9]*.[0-9]*.[0-9]*) ;; *) fail "Unexpected version: $tag" ;; esac
  printf '%s' "$tag"
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | awk '{print $1}'
  else shasum -a 256 "$1" | awk '{print $1}'; fi
}

# Downloads a release file into $tmp and compares it with the SHA-256 GitHub made when the file was uploaded.
download() {
  local name="$1" base="https://github.com/$REPO/releases/download/$tag"
  say "Downloading ${name}…"
  if ! fetch -o "$tmp/$name" "$base/$name"; then
    fail "Release $tag has no $name. Builds for this system may not be released yet: https://github.com/$REPO/releases"
  fi
  local expected actual
  # In the answer every file has its "name" before its "digest": "sha256:…".
  expected=$(release_fields | awk -F'"' -v file="$name" '
    $2 == "name" { name = $4 }
    $2 == "digest" && name == file { sub(/^sha256:/, "", $4); print $4 }')
  [ -n "$expected" ] || fail "GitHub shows no checksum for $name."
  actual=$(sha256_of "$tmp/$name")
  [ "$expected" = "$actual" ] || fail "Checksum mismatch: the download is damaged or was changed."
}

# MARK: - macOS

install_macos() {
  local app="Usaige.app" major dir target
  major=$(sw_vers -productVersion | cut -d. -f1)
  [ "$major" -ge 14 ] || fail "Usaige needs macOS 14 or newer."
  local dmg="Usaige.dmg"
  case "$version" in 0.1.*|0.2.*) dmg="Usaige-$version-macos.dmg" ;; esac # older releases had the version in the name
  download "$dmg"

  mount="$tmp/mount"
  mkdir -p "$mount"
  hdiutil attach "$tmp/$dmg" -nobrowse -readonly -noautoopen -mountpoint "$mount" -quiet || fail "Couldn't open the disk image."
  [ -d "$mount/$app" ] || fail "The disk image has no $app."
  codesign --verify --deep --strict "$mount/$app" 2>/dev/null || fail "The app's code signature is broken."

  # Where to install: an existing copy we can update, else /Applications, else ~/Applications.
  if [ -n "${USAIGE_INSTALL_DIR:-}" ]; then
    dir="$USAIGE_INSTALL_DIR"
  elif [ -w "/Applications/$app" ] || { [ ! -e "/Applications/$app" ] && [ -w /Applications ]; }; then
    dir="/Applications"
  else
    dir="$HOME/Applications"
  fi
  mkdir -p "$dir"
  target="$dir/$app"

  # Quit a running copy first.
  if pgrep -xq Usaige; then
    osascript -e 'tell application id "app.usaige" to quit' >/dev/null 2>&1 || pkill -x Usaige || true
    sleep 1
  fi

  say "Installing to ${target}…"
  # Replace the contents in place (works even when the parent folder isn't writable).
  [ -d "$target" ] && rm -rf "$target/Contents"
  ditto "$mount/$app" "$target"
  # In case an earlier browser download left the "downloaded from the internet" mark on this copy.
  xattr -dr com.apple.quarantine "$target" 2>/dev/null || true

  if [ "$dir" != "/Applications" ] && [ -e "/Applications/$app" ]; then
    say "Note: another copy is in /Applications. Delete it so macOS doesn't mix up the two (widgets)."
  fi
  [ -z "${USAIGE_INSTALL_DIR:-}" ] && open "$target"
  say "Done. Usaige $version is installed."
}

# MARK: - Linux

# Runs a command as root: directly when already root, else with sudo (asks for your password).
as_root() {
  if [ "$(id -u)" -eq 0 ]; then "$@"
  elif command -v sudo >/dev/null 2>&1; then sudo "$@"
  else fail "This needs root (sudo isn't available). Try USAIGE_LINUX_FORMAT=appimage to install for your user only."; fi
}

install_linux() {
  case "$(uname -m)" in x86_64|amd64) ;; *) fail "Usaige for Linux is built for x86-64 only so far." ;; esac

  local format="${USAIGE_LINUX_FORMAT:-}"
  if [ -z "$format" ]; then
    if command -v apt-get >/dev/null 2>&1 && command -v dpkg >/dev/null 2>&1; then format=deb
    elif command -v dnf >/dev/null 2>&1 || command -v zypper >/dev/null 2>&1; then format=rpm
    else format=appimage; fi
  fi

  # Quit a running copy first.
  pkill -x usaige 2>/dev/null && sleep 1 || true

  local run
  case "$format" in
    deb)
      local deb="Usaige.deb"
      download "$deb"
      say "Installing the .deb (sudo may ask for your password)…"
      as_root apt-get install -y "$tmp/$deb"
      run=/usr/bin/usaige
      ;;
    rpm)
      local rpm="Usaige.rpm"
      download "$rpm"
      say "Installing the .rpm (sudo may ask for your password)…"
      if command -v dnf >/dev/null 2>&1; then
        as_root dnf install -y "$tmp/$rpm"
      else
        # Release packages aren't GPG-signed; the checksum above is the check.
        as_root zypper --non-interactive install --allow-unsigned-rpm "$tmp/$rpm"
      fi
      run=/usr/bin/usaige
      ;;
    appimage)
      run=$(install_appimage)
      ;;
    *) fail "USAIGE_LINUX_FORMAT must be deb, rpm or appimage." ;;
  esac

  case "${XDG_CURRENT_DESKTOP:-}" in
    *GNOME*) note "GNOME shows tray icons only with the AppIndicator extension (\"AppIndicator and KStatusNotifierItem Support\")." ;;
  esac
  # Start it when there is a desktop session to show it in.
  if [ -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ] && [ -x "$run" ]; then
    (setsid "$run" >/dev/null 2>&1 < /dev/null &) || true
  fi
  say "Done. Usaige $version is installed. Find it in your app menu, or run: usaige"
}

# Unpacks the AppImage into a folder you own and adds a menu entry. Unpacked, it starts without FUSE (missing on
# many current distributions) and a little faster. Prints the program to start.
install_appimage() {
  local file="Usaige.AppImage"
  local data="${XDG_DATA_HOME:-$HOME/.local/share}"
  local dir="${USAIGE_INSTALL_DIR:-$data/usaige/app}"
  local bin="$HOME/.local/bin"
  download "$file" >&2

  say "Unpacking to ${dir}…" >&2
  chmod +x "$tmp/$file"
  (cd "$tmp" && "./$file" --appimage-extract >/dev/null) || fail "Couldn't unpack the AppImage."
  [ -x "$tmp/squashfs-root/AppRun" ] || fail "The AppImage has no AppRun."
  rm -rf "$dir"
  mkdir -p "$(dirname "$dir")"
  mv "$tmp/squashfs-root" "$dir"

  mkdir -p "$bin" "$data/applications" "$data/icons/hicolor/128x128/apps"
  printf '#!/bin/sh\nexec "%s/AppRun" "$@"\n' "$dir" > "$bin/usaige"
  chmod +x "$bin/usaige"
  local icon
  icon=$(find "$dir" -name 'usaige.png' -path '*128x128*' 2>/dev/null | head -n 1)
  [ -n "$icon" ] || icon=$(find "$dir" -maxdepth 1 -name '*.png' | head -n 1)
  [ -n "$icon" ] && cp "$icon" "$data/icons/hicolor/128x128/apps/usaige.png"
  cat > "$data/applications/usaige.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Usaige
Comment=Your AI subscription limits, at a glance.
Exec=$bin/usaige
Icon=usaige
Terminal=false
Categories=Utility;
StartupWMClass=usaige
EOF
  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$data/applications" >/dev/null 2>&1 || true
  case ":$PATH:" in *":$bin:"*) ;; *) note "Add $bin to your PATH to run 'usaige' from a terminal." >&2 ;; esac
  printf '%s' "$bin/usaige"
}

# MARK: - Start

case "$(uname -s)" in
  Darwin) tag=$(release_tag); version="${tag#v}"; install_macos ;;
  Linux)  tag=$(release_tag); version="${tag#v}"; install_linux ;;
  MINGW*|MSYS*|CYGWIN*)
    say "On Windows, Usaige installs with PowerShell:"
    note "  irm https://raw.githubusercontent.com/$REPO/main/install.ps1 | iex"
    exit 1
    ;;
  *) fail "Usaige runs on macOS, Windows and Linux." ;;
esac
