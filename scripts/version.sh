#!/usr/bin/env bash
# One version for every Usaige app: macOS, Windows and Linux (and the shared core) always carry the same number,
# and every release ships all of them.
#
#   scripts/version.sh                 print the version
#   scripts/version.sh 0.3.0           set it everywhere
#   scripts/version.sh --check         fail unless every place has the same version (CI, on every pull request)
#   scripts/version.sh --check 0.3.0   … and it is 0.3.0 (the release, for the tag)
#
# Where it is written:
#   Cargo.toml          workspace.package.version: the core and the Windows/Linux app (Tauri reads it from there)
#   Cargo.lock          the same, for the workspace's own packages
#   apps/macos/project.yml
#                       MARKETING_VERSION, and CURRENT_PROJECT_VERSION (the build number, which only ever goes up):
#                       MAJOR × 10000 + MINOR × 100 + PATCH, e.g. 0.3.0 → 300
set -euo pipefail
cd "$(dirname "$0")/.."

MAC=apps/macos/project.yml
PACKAGES='usaige-core|usaige-desktop'

fail() { printf 'Error: %s\n' "$*" >&2; exit 1; }

valid() { [[ "$1" =~ ^[0-9]+\.[0-9]{1,2}\.[0-9]{1,2}$ ]]; }

build_number() {
  local major minor patch
  IFS=. read -r major minor patch <<< "$1"
  echo $((10#$major * 10000 + 10#$minor * 100 + 10#$patch))
}

# Reading ignores carriage returns: on Windows, Git may check the files out with CRLF line endings.
read_file() { tr -d '\r' < "$1"; }
cargo_version() { read_file Cargo.toml | sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' | head -n 1; }
lock_versions() {
  read_file Cargo.lock | awk -v re="^name = \"($PACKAGES)\"$" '$0 ~ re { getline; gsub(/version = |"/, ""); print }'
}
mac_version() { read_file "$MAC" | sed -n 's/^ *MARKETING_VERSION: "\(.*\)"$/\1/p'; }
mac_build() { read_file "$MAC" | sed -n 's/^ *CURRENT_PROJECT_VERSION: "\(.*\)"$/\1/p'; }

check() {
  local want="${1:-}" version problems=()
  version=$(cargo_version)
  valid "$version" || fail "Cargo.toml has no usable version: '$version'"
  [ -z "$want" ] || [ "$version" = "$want" ] || problems+=("Cargo.toml is $version, expected $want")
  while read -r v; do
    [ "$v" = "$version" ] || problems+=("Cargo.lock has $v for a workspace package (run scripts/version.sh $version)")
  done < <(lock_versions)
  [ "$(mac_version)" = "$version" ] || problems+=("$MAC MARKETING_VERSION is $(mac_version), Cargo.toml is $version")
  [ "$(mac_build)" = "$(build_number "$version")" ] ||
    problems+=("$MAC CURRENT_PROJECT_VERSION is $(mac_build), expected $(build_number "$version") for $version")
  if [ ${#problems[@]} -gt 0 ]; then
    printf 'Versions differ:\n' >&2; printf '  %s\n' "${problems[@]}" >&2
    printf 'Set them all with: scripts/version.sh <version>\n' >&2
    exit 1
  fi
  echo "Every app is at $version"
}

set_version() {
  local version="$1" build
  valid "$version" || fail "Use MAJOR.MINOR.PATCH, e.g. 0.3.0 (MINOR and PATCH below 100)"
  build=$(build_number "$version")
  sed -i.bak '/^\[workspace\.package\]/,/^\[/s/^version = ".*"/version = "'"$version"'"/' Cargo.toml
  awk -v re="^name = \"($PACKAGES)\"$" -v v="$version" \
    '{ print } $0 ~ re { getline; print "version = \"" v "\"" }' Cargo.lock > Cargo.lock.new
  mv Cargo.lock.new Cargo.lock
  sed -i.bak -e 's/^\( *MARKETING_VERSION: \)".*"$/\1"'"$version"'"/' \
             -e 's/^\( *CURRENT_PROJECT_VERSION: \)".*"$/\1"'"$build"'"/' "$MAC"
  rm -f Cargo.toml.bak "$MAC.bak"
  check "$version"
}

case "${1:-}" in
  "") cargo_version ;;
  --check) check "${2:-}" ;;
  -h|--help) sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//' ;;
  -*) fail "Unknown option $1" ;;
  *) set_version "$1" ;;
esac
