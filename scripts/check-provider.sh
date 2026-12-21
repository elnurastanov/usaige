#!/usr/bin/env bash
# Checks a provider parser against a live answer, with your own key.
#
#   scripts/check-provider.sh <deepseek|xai|elevenlabs|higgsfield|openrouter>
#
# Asks for the key (not echoed, never written to disk or shown in the process list: curl reads it from a
# private temporary file that is deleted on exit). Calls the same read-only endpoint Usaige calls, runs the answer
# through Usaige's parser (usaige-check) and saves a redacted copy of the answer in provider-checks/ (git-ignored).
# Look the redacted copy over before you share it or add it as a test fixture.
# Run with bash even when started as `sh scripts/check-provider.sh`.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi
set -euo pipefail

provider="${1:-}"
case "$provider" in
  deepseek | xai | elevenlabs | higgsfield | openrouter) ;;
  *) echo "usage: $0 <deepseek|xai|elevenlabs|higgsfield|openrouter>" >&2; exit 2 ;;
esac

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/provider-checks"
mkdir -p "$OUT"
TMP="$(mktemp -d)"
chmod 700 "$TMP"
trap 'rm -rf "$TMP"' EXIT

# Usaige's core needs Rust 1.88 or newer. Without RUSTUP_TOOLCHAIN set, use the newest installed rustup toolchain
# that is new enough when the default one is older.
rust_ok() { # <rustc --version output> → true when ≥ 1.88
  local v="${1#rustc }"; v="${v%% *}"; local major="${v%%.*}" rest="${v#*.}"; local minor="${rest%%.*}"
  [ "${major:-0}" -gt 1 ] || { [ "${major:-0}" -eq 1 ] && [ "${minor:-0}" -ge 88 ]; }
}
if [ -z "${RUSTUP_TOOLCHAIN:-}" ] && ! rust_ok "$(rustc --version 2>/dev/null || echo 'rustc 0.0.0')"; then
  if command -v rustup >/dev/null; then
    for t in $(rustup toolchain list 2>/dev/null | awk '{print $1}'); do
      if rust_ok "$(rustup run "$t" rustc --version 2>/dev/null || echo 'rustc 0.0.0')"; then export RUSTUP_TOOLCHAIN="$t"; break; fi
    done
  fi
  if [ -z "${RUSTUP_TOOLCHAIN:-}" ]; then
    echo "Usaige needs Rust 1.88 or newer ($(rustc --version 2>/dev/null || echo 'no rustc') found). Run: rustup update stable" >&2
    exit 1
  fi
fi

# Build the checker once, before asking for the key.
echo "Building the parser checker (first time takes a minute)…"
if ! cargo build -q --manifest-path "$ROOT/Cargo.toml" -p usaige-core --bin usaige-check; then
  echo "Couldn't build usaige-check; see the error above." >&2
  exit 1
fi
CHECKER="$ROOT/target/debug/usaige-check"

case "$provider" in
  xai) prompt="xAI management key" ;;
  higgsfield) prompt="Higgsfield key as KEY_ID:KEY_SECRET" ;;
  *) prompt="$provider API key" ;;
esac
read -rsp "$prompt: " KEY
echo
[ -n "$KEY" ] || { echo "No key." >&2; exit 2; }

# One header file per auth style, readable only by you.
headers="$TMP/headers"
( umask 077
  case "$provider" in
    elevenlabs) printf 'xi-api-key: %s\n' "$KEY" ;;
    higgsfield) printf 'Authorization: Key %s\n' "$KEY" ;;
    *) printf 'Authorization: Bearer %s\n' "$KEY" ;;
  esac > "$headers"
  printf 'Accept: application/json\n' >> "$headers" )
unset KEY

check() { "$CHECKER" "$@"; }

# GET <name> <url> → prints the saved file (<name>.<status>.json).
get() {
  local name="$1" url="$2" status
  status="$(curl -sS --proto '=https' --max-time 30 -H @"$headers" -o "$TMP/$name.body" -w '%{http_code}' "$url" || echo 0)"
  status="${status:0:3}"
  mv "$TMP/$name.body" "$TMP/$name.$status.json" 2>/dev/null || : > "$TMP/$name.$status.json"
  echo "$name: HTTP $status" >&2
  echo "$TMP/$name.$status.json"
}

save() {
  local file="$1" name="$2" dest
  dest="$OUT/$provider-$name-$(date +%Y%m%d-%H%M%S).json"
  if check redact "$file" > "$dest" 2>/dev/null; then
    echo "Redacted answer: $dest"
  else
    rm -f "$dest"
    echo "($name answer isn't JSON, so nothing was saved.)"
  fi
}

case "$provider" in
  deepseek)
    f="$(get balance https://api.deepseek.com/user/balance)"; check deepseek "$f" || true; save "$f" balance ;;
  elevenlabs)
    f="$(get subscription https://api.elevenlabs.io/v1/user/subscription)"; check elevenlabs "$f" || true; save "$f" subscription ;;
  openrouter)
    f="$(get key https://openrouter.ai/api/v1/key)"; check openrouter "$f" || true; save "$f" key ;;
  higgsfield)
    start="$(date -u +%Y-%m-01T00:00:00Z)"; end="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
    f="$(get usage "https://api.higgsfield.ai/models/usage?start=${start//:/%3A}&end=${end//:/%3A}&timeframe=day&page=1&limit=100")"
    check higgsfield "$f" || true; save "$f" usage ;;
  xai)
    v="$(get validation https://management-api.x.ai/auth/management-keys/validation)"
    save "$v" validation
    team="$( (check xai-team "$v" || true) | sed -n 's/^OK: //p')"
    if [ -z "$team" ]; then check xai-team "$v" || true; exit 1; fi
    i="$(get invoice "https://management-api.x.ai/v1/billing/teams/$team/postpaid/invoice/preview")"
    b="$(get balance "https://management-api.x.ai/v1/billing/teams/$team/prepaid/balance")"
    check xai "$i" "$b" || true
    save "$i" invoice; save "$b" balance ;;
esac
