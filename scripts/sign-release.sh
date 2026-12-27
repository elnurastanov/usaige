#!/usr/bin/env bash
# Signs the installers of a release for "Update now" and checks every signature with the key the apps have.
#   MINISIGN_KEY=<private key file's text> MINISIGN_PASSWORD=<password> scripts/sign-release.sh <folder> <version>
# Writes Usaige.minisig with all signatures, one after the other, which the apps read from 1.3.1 on, and
# <file>.minisig next to each installer, which 1.3.0 reads. Used by .github/workflows/release.yml.
set -euo pipefail

dir="$1" version="$2"
root="$(cd "$(dirname "$0")/.." && pwd)"

[ -n "${MINISIGN_KEY:-}" ] && [ -n "${MINISIGN_PASSWORD:-}" ] || {
  echo "::error::MINISIGN_KEY or MINISIGN_PASSWORD is missing in Settings → Environments → release-signing"; exit 1; }
# The first key in the file is the one releases are signed with.
public="$(grep -v '^#' "$root/core/update-keys.txt" | grep -m 1 . || true)"
[ -n "$public" ] || { echo "::error::core/update-keys.txt has no key"; exit 1; }

umask 077
key="$(mktemp)"
trap 'rm -f "$key"' EXIT
printf '%s\n' "$MINISIGN_KEY" > "$key"

all="$dir/Usaige.minisig"
: > "$all"
for name in Usaige.dmg Usaige.exe Usaige.deb Usaige.rpm Usaige.AppImage; do
  file="$dir/$name"
  [ -f "$file" ] || { echo "::error::$name is missing"; exit 1; }
  # The apps compare this comment with the version and the file they asked for (core/src/update.rs).
  comment="usaige $version $name"
  minisign -S -s "$key" -m "$file" -x "$file.minisig" -c "Usaige release" -t "$comment" <<< "$MINISIGN_PASSWORD" > /dev/null
  signed="$(minisign -V -Q -P "$public" -m "$file" -x "$file.minisig")" || {
    echo "::error::$name isn't signed with the first key in core/update-keys.txt"; exit 1; }
  [ "$signed" = "$comment" ] || { echo "::error::$name is signed as \"$signed\""; exit 1; }
  cat "$file.minisig" >> "$all"
  echo "$name signed"
done
