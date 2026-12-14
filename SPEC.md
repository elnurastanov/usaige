# Usaige — Specification

Usaige shows how much of your AI subscriptions you have used — session, weekly and monthly limits and when they
reset — in the macOS menu bar and widgets, and later on Windows, Linux and Android.

- Repository: `git@github.com:elnurastanov/usaige.git` (public)
- Landing page: `site/` (M2)
- License: GPL-3.0-only (see [§12](#12-license-and-brand))
- Status: **M1 (macOS MVP) — v0.1.0 in development**

## 1. Goals

1. One glance at every AI subscription's usage, grouped by provider.
2. Same product on every desktop and mobile platform: macOS, Windows, Linux, Android. No iOS app.
3. Private and safe by design: no Usaige server, no account, no telemetry, never reads other apps' secrets, and
   never signs in as another app (no borrowed client ids of Claude Code, the Cursor app or any other app).
4. Open source; installers published on GitHub Releases. Android also on Google Play.

Non-goals (for now): team dashboards, historical analytics, cost optimisation advice, an iOS app.

## 2. Platforms and milestones

| Milestone | Version | Scope |
|---|---|---|
| **M1 — macOS MVP** | 0.1.x | Menu bar + widget + providers window; Anthropic (Claude) and Cursor |
| M2 — Landing page | (website) | Product page with screenshots, install steps and download links to GitHub Releases; no new app version |
| M3 — More providers | 0.2.x | OpenAI (ChatGPT/Codex), GitHub Copilot, Gemini, OpenRouter; alerts at 80/95% |
| M4 — Windows & Linux | 0.3.x | Tray apps (Tauri) on the same Rust core; `.exe`, `.deb`, `.AppImage` |
| M5 — 1.0 (desktop) | 1.0.0 | Polish, stability, docs |
| M6 — Android (last) | 1.1.x | Kotlin app + home-screen widget (Glance); shows usage shared from the user's computer (LAN / Tailscale pairing) — the phone never signs in to providers; `.apk` + Google Play |

Desktop first: Android and computer → phone sharing come after the desktop 1.0.

Versioning: SemVer. Before 1.0 the MINOR number is the app release (0.1 = M1, 0.2 = M3, 0.3 = M4; the landing
page has no app version), PATCH = fixes and small features within it. The app version lives in
`apps/macos/project.yml` (`MARKETING_VERSION`) and `Cargo.toml` (`workspace.package.version`); keep them equal.
A `vX.Y.Z` tag builds the release.

## 3. User experience (macOS)

### 3.1 Providers window (opens on launch)
- Header: app icon (the U), Usaige wordmark ("ai" in the accent colour) and tagline.
- **Show in menu bar** switch above the provider list (one small switch for the whole app, default on), with the
  line "Icon shows your favorite provider's usage" under the title, beside the icon. Off removes Usaige from the
  menu bar; the window and widgets keep working.
- One card per provider: logo, name, plan badge and favorite star (when connected), all in the provider's colour
  (Claude: orange `#D97757`; Cursor: monochrome, follows the text colour). No description or status
  text — the button shows the state:
  - **Connect** (plain button) = not connected. Claude: instant when Claude Code is signed in, otherwise Claude
    Code's own sign-in opens in the browser. Cursor: Cursor's login opens in the browser (§5). While waiting:
    spinner, "Finish in your browser…" and **Cancel**.
  - **Disconnect** (red, filled) = connected. Claude: Usaige stops reading (Claude Code stays signed in). Cursor:
    forgets Usaige's key on this Mac. The provider account is untouched.
  - When a provider ends the sign-in (Claude Code signed out, Cursor key expired or deleted), the card goes back to
    **Connect** with a note.
- Connected cards show the essential data in the provider's colour: a ring with the primary meter (Claude: 5-hour
  session; Cursor: included usage), its reset time, and the other meters as bars. Any meter ≥ 90 % turns red.
- Cards are **collapsible**: a chevron at the right of a connected card hides its meters; the collapsed card shows
  just the primary meter's % next to the button. Errors stay visible. Remembered per provider (`collapsed.<id>`).
- Layout: header, menu bar switch and the "Providers" title stay fixed; only the list of cards scrolls.
- **Favorite** (star): exactly one connected provider (default: the first connected one). It drives the menu bar
  ring and the small widget, and is listed first in the menu and the medium/large widgets.
- Footer: "Usage updated <relative time> · refreshes every 5 min" and **Refresh now** (fetches all connected
  providers immediately; disabled while nothing is connected).
- **Runs in the background:** closing the window only hides it. Usaige keeps refreshing, the menu bar item and
  widgets keep updating, and the Dock icon goes away until the window is open again. Opening the app again
  (Finder, Spotlight) or **Open Usaige** in the menu bar item's right-click menu shows the window.

### 3.2 Menu bar
- Shown only while **Show in menu bar** is on.
- Label: a ring (18 pt, template image so it follows the menu bar's light/dark look) for the favorite provider's
  primary meter. The **ring is the time left until that limit resets** (full right after a reset, empty at the
  reset; redrawn every minute); the **number in the middle is the usage percent**. Without a known window length the
  ring falls back to the usage percent. Tooltip: "Used 54%, resets in 2h 10m". Gauge icon while nothing is connected.
- **Left click:** usage popover (320 pt): header with refresh; one section per connected provider, favorite first
  (logo, name, plan badge, meters); errors in orange; footer with the last update time. No buttons in the footer.
- **Right click** (or control-click): menu with **Open Usaige**, then **Quit Usaige**.
- With nothing connected: "Right-click the menu bar icon, choose Open Usaige, then click Connect next to a provider."

### 3.3 Widget ("AI usage")
- Sizes: small (the favorite provider only — big ring for the primary meter with reset time, plus the next meter),
  medium (2 providers side by side, 3 meters each), large (up to 4 providers, 5 meters, reset times).
- Medium/large: every connected provider, favorite first (independent of the menu bar switch). Placeholder data
  in the gallery.
- "Can't read Usaige's usage data" when the file exists but can't be read (logged under `app.usaige/store`).
- "Open Usaige and connect a provider" when empty; "Needs attention" when a provider has an error.

### 3.4 Meters
- Colour: the provider's brand colour; any meter ≥ 90 % turns red. Unknown percent: grey.
- Percent with one decimal below 10 % when fractional ("3.5%"), else whole numbers.
- Money in USD from cents; request counts as integers; countdown as "4h 12m" / "2d 5h".

## 4. Architecture

```
core/                 Rust crate usaige-core (shared by all platforms, exported with UniFFI)
apps/macos/           SwiftUI app + WidgetKit extension (XcodeGen project.yml)
  scripts/build-core.sh    → Frameworks/UsaigeCore.xcframework (arm64 + x86_64) + Generated/usaige_core.swift
  scripts/package-dmg.sh   → dist/Usaige-<version>-macos.dmg
apps/windows-linux/   (M4) Tauri tray app using core as a Rust dependency
apps/android/         (M6) Kotlin app using core via UniFFI Kotlin bindings
```

### 4.1 Core (`core/`)
Pure logic, no I/O — identical on every platform:
- What to run: Claude Code arguments and stdin lines (`claude_code_*`), Cursor HTTP requests (`HttpRequest`).
- Parsers that turn the answers into a normalized `UsageSnapshot` or a `CoreError`.

Data model:
- `UsageSnapshot { provider, plan?, account?, meters[], fetched_at }`
- `UsageMeter { id, label, used_percent?, used?, limit?, unit (Percent|Cents|Requests), resets_at?, window_seconds? }`
  — `window_seconds` is the length of the window ending at `resets_at`: Claude 5 h / 7 days, Cursor
  `billingCycleEnd − billingCycleStart`.
- `HttpRequest { method, url, headers[], body? }`
- `CoreError`: `SignInRequired` · `Http` · `Network` (no answer) · `Parse` (API changed)

### 4.2 Platform app responsibilities
- Run the user's Claude Code and Cursor requests as the core describes, keep Usaige's own Cursor key in the OS
  secret store, refresh every 5 minutes and on demand, store the last results, feed menu bar / tray / widgets.

### 4.3 macOS specifics
- AppKit shell (`NSApplicationDelegate`) with SwiftUI views: the providers window is an `NSWindow` hosting
  `ProvidersView`; the menu bar item is an `NSStatusItem` (left click → `NSPopover` with `MenuBarView`, right click →
  `NSMenu`), because SwiftUI's `MenuBarExtra` has no right-click menu. Activation policy: `.regular` while the
  window is open, `.accessory` (no Dock icon) after it closes; the app never quits on window close.
  WidgetKit extension. macOS 14+, universal binary.
- App ↔ widget: the app writes `~/Library/Application Support/Usaige/usage.json` (providers, meters, favorite);
  the widget reads it and is reloaded with `WidgetCenter.reloadAllTimelines()` after each refresh (fallback
  timeline: 15 min). Every app copy on disk registers its own widget extension, and macOS may host the widget from
  a stale build copy; `package-dmg.sh` therefore unregisters its build product (`lsregister -u`). When testing, run
  only one copy (normally `/Applications/Usaige.app` or `~/Applications/Usaige.app`).
- **App: not sandboxed** (hardened runtime on). It runs the user's own `claude`, which needs its own settings and
  Keychain item; a sandboxed parent would sandbox Claude Code too. **Widget: sandboxed** with a read-only exception
  for `~/Library/Application Support/Usaige/` (no App Group needed, so ad-hoc signed builds work).
- Running `claude`: found in the usual install folders (`~/.local/bin`, `/opt/homebrew/bin`, …) or via the
  login shell's `command -v claude`; started with PATH extended by those folders, in an empty temp folder.
- HTTP (Cursor): ephemeral `URLSession`, no cookie storage, no cache, redirects refused, https only, 20 s timeout.
- Secrets: Usaige's Cursor API key in a generic-password Keychain item (service `app.usaige`, account
  `cursor`, `AfterFirstUnlockThisDeviceOnly`).
- Provider logos: `Shared/Assets.xcassets`, template SVGs from Simple Icons (CC0), tinted like text.

## 5. Sign-in and security

Usaige **drives what the user is already signed in to**, or signs in through the provider's public login for
third-party apps. Approaches that were rejected: reading other apps' credentials, an embedded web view (blocked by
providers), and signing in with other apps' client ids.

Rules (hard requirements):
- **Never sign in as another app** (no borrowed client ids, redirect URIs, user agents or client-type headers).
- **Never read other apps' credentials** (Keychain items, files, databases).
- No Usaige server, no analytics, no crash reporting. Stored on the Mac only: usage numbers, plan name and account
  email (`usage.json`), and Usaige's own Cursor key (Keychain).

### 5.1 Claude — through the user's Claude Code
- **Status:** `claude auth status --json` → `loggedIn`.
- **Connect:** done when Claude Code is signed in. Otherwise Usaige runs the unmodified
  `claude auth login --claudeai`; Claude Code opens the browser, receives the result itself and exits (5 min limit,
  **Cancel** stops it). Usaige never sees or stores Claude's credentials.
- **Usage:** a background `claude -p` session in stream-JSON mode that never receives a prompt (no model call, no
  cost), with hooks, tools, MCP servers, slash commands and session history off (`--settings
  '{"disableAllHooks":true}' --setting-sources "" --strict-mcp-config --tools "" --disable-slash-commands
  --no-session-persistence`). Usaige sends two control requests — `initialize` (account email) and `get_usage` with
  `skip_behaviors` (plan limits) — reads the answers and stops the session (45 s limit).
- **Disconnect:** Usaige stops reading. Claude Code stays signed in.
- `get_usage` is marked experimental in Anthropic's Agent SDK; a changed shape becomes a `Parse` error.

### 5.2 Cursor — Cursor's SDK login, Usaige's own key
- **Connect:** like `@cursor/sdk`'s login. Usaige opens `cursor.com/loginDeepControl?…&redirectTarget=sdk` with a
  PKCE S256 challenge and a one-time uuid, then polls `POST api2.cursor.sh/auth/poll` (verifier in the body, never
  in a URL; 1 s growing to 10 s; 5 min limit). The one-time session token is used once to create an API key named
  **"Usaige (<Mac name>)"**, valid for 90 days (`DashboardService/CreateUserApiKey`), and to read the email
  (`GetMe`), then dropped. Only the key is stored (Keychain).
- **Usage:** `POST /auth/exchange_user_api_key` (key → short-lived token), then `GetCurrentPeriodUsage` and
  `GetPlanInfo`.
- **Disconnect:** forgets the key on this Mac. It stays listed in the Cursor dashboard until it expires or the user
  deletes it there. An expired or deleted key → the card returns to **Connect**.
- Teams can forbid user API keys; Usaige then shows Cursor's refusal.

Hardening:
- Child processes run without a shell, with arguments fixed by the core; Claude runs in an empty temp folder (no
  project settings) with hooks and tools off.
- `usage.json` is `0600` in a `0700` folder. Log messages that may carry provider text are `private`.
- Release builds carry no `get-task-allow`; hardened runtime on; the widget is sandboxed.
- Core dependencies: `serde_json`, `thiserror`, `uniffi`; check them against OSV (osv.dev) before each release (manual
  step). CI actions pinned to commit SHAs; the release job has no build cache and no persisted git credentials.
- Residual risks: the app is not sandboxed (needed to run Claude Code); builds are ad-hoc signed and not notarized
  (macOS blocks the first launch; it may ask for Keychain access again after each update); Claude's `get_usage` and
  Cursor's RPCs are not stable public APIs.

## 6. Providers

### 6.1 Anthropic (Claude Pro / Max / Team) — via Claude Code `get_usage`
- `rate_limits` → meters: `five_hour` → "Session (5h)", `seven_day` → "Weekly", `seven_day_opus` /
  `seven_day_sonnet` → "Weekly · Opus/Sonnet", `extra_usage` (only when `is_enabled`) → "Extra usage".
  Percent from `utilization_precise` or `utilization`; reset from `resets_at` (RFC 3339).
- Plan from `subscription_type` (`pro` → "Pro"); account from `initialize` → `account.email`.
- `rate_limits_available: false` (API-key or cloud-provider login) → "no plan limits to show".

### 6.2 Cursor — via Usaige's API key
- `GetCurrentPeriodUsage` (cents) → "Included usage" (`planUsage.totalPercentUsed`, used = limit − remaining),
  "Auto" (`autoPercentUsed`), "API models" (`apiPercentUsed`); `spendLimitUsage` individual / pooled →
  "On-demand" / "Team on-demand"; reset = `billingCycleEnd`, window = `billingCycleEnd − billingCycleStart` (ms).
- Plan from `GetPlanInfo` → `planInfo.planName`; account = email from sign-in.

### 6.3 Adding a provider (M3+)
1. Core: parsers with fixture tests.
2. Apps: `ProviderID` case, a `UsageProvider` following §5 (drive the provider's own tool, or its public
   third-party login / official API), logo in the asset catalog.
3. SPEC: a §6 section with endpoints and field mapping.
Prefer official APIs (e.g. OpenAI / Anthropic Admin API usage endpoints for pay-as-you-go accounts) where they exist.

## 7. Refresh policy
- On launch, every 5 minutes (timer tolerance 30 s), on **Refresh**, and right after signing in.
- Providers refresh in parallel; one failing does not affect the others; the last good meters stay visible with the
  error shown next to them.
- 429 responses are reported and retried at the next interval.

## 8. Build

Requirements: Xcode 26+ (for the Icon Composer app icon; the app itself runs on macOS 14+), Rust stable (≥ 1.85)
with `aarch64-apple-darwin` and `x86_64-apple-darwin` targets, XcodeGen (`brew install xcodegen`).

```sh
cargo test -p usaige-core                 # core tests
./apps/macos/scripts/build-core.sh        # XCFramework + Swift bindings
cd apps/macos && xcodegen generate        # Usaige.xcodeproj (git-ignored)
open Usaige.xcodeproj                     # or: xcodebuild -scheme Usaige build
./apps/macos/scripts/package-dmg.sh       # dist/Usaige-<version>-macos.dmg
```

Toolchain notes (rustc 1.85 on macOS 27 / Xcode 27): release builds use `lto = "thin"` and `strip = false`
(also for build scripts and proc-macros); Apple's `strip` otherwise produces proc-macro dylibs that fail to load.

## 9. Distribution
- GitHub Releases, built by `.github/workflows/release.yml` on `v*` tags (tag must equal the app version).
  macOS: `Usaige-<version>-macos.dmg` + `.sha256`. Later: `.exe`, `.deb`, `.AppImage`, `.apk`.
- Google Play: Android only (M6).
- macOS signing: **ad-hoc, not notarized — by decision, no paid Apple Developer Program.** macOS therefore blocks
  the first launch ("Apple could not verify…"): **Done**, then System Settings → Privacy & Security → **Open
  Anyway** (macOS 15+), right-click → Open on macOS 14, or `xattr -dr com.apple.quarantine /Applications/Usaige.app`.
  The README explains this; the `.sha256` file lets users check the download.
- **Install script** (`install.sh`, recommended): `curl -fsSL https://raw.githubusercontent.com/elnurastanov/usaige/main/install.sh | bash`.
  Downloads the latest (or `USAIGE_VERSION`) release with curl (https only), checks the `.sha256` and
  `codesign --verify`, mounts the dmg read-only, replaces `/Applications/Usaige.app` (or `~/Applications` when
  `/Applications` isn't writable; an existing copy is updated in place), quits a running copy first and opens the
  app. No sudo. curl downloads carry no quarantine mark, so Gatekeeper doesn't block the first launch; users trust
  the script and the GitHub release instead. App ↔ widget sharing stays a file with a
  sandbox exception (an App Group would need a Team ID).
- **Website** (`site/`): one static page, deployed by Cloudflare (Worker with static assets, Git integration on
  `main`); `wrangler.jsonc` pins the build (`bash site/build.sh`) and the assets directory (`_site`). The script copies `site/` and fills
  `__SITE_URL__` from the project's `SITE_URL` variable, so the repository doesn't name the domain; when `SITE_URL`
  has a path (`/usaige`) the page goes to `_site/usaige/`, so a route `<domain>/usaige*` serves it directly
  (`/usaige` redirects to `/usaige/`). `_headers` sets the security headers; `sitemap.xml`, `og.png` (1200×630 link
  preview) and JSON-LD `SoftwareApplication` cover search and sharing. On each release update the page's `.dmg` /
  `.sha256` links and `softwareVersion`.
- Windows builds will be unsigned at first (SmartScreen warning).

## 10. Testing
- Core: unit tests with recorded response fixtures (`core/tests/fixtures/`), status mapping, plan labels.
- CI (`.github/workflows/ci.yml`): `cargo fmt --check`, `clippy -D warnings`, `cargo test` on Linux; macOS app build
  on `macos-26` (Xcode 26+ is needed for the `.icon` app icon).
- Manual check per release: connect each provider, see meters in the window, menu bar ring and all widget sizes;
  Cancel and timeout leave the card on Connect; Disconnect forgets the provider; the menu bar switch hides and shows
  the menu bar item.

## 11. Open questions
- Cursor: also offer pasting an existing API key (for teams that block key creation).
- Launch at login (SMAppService) — likely an M1.x setting.
- Notifications at 80 % / 95 % (M3).
- Whether to offer API-key based providers (OpenAI/Anthropic Admin API) for pay-as-you-go users.

## 12. License and brand
- Code: **GPL-3.0-only**. Forks must stay open source under the GPL.
- The "Usaige" name and logo are not covered by the license; forks must use a different name.
- Brand colour: **#21A9B5**, an even blend of green `#22C55E` and blue `#3B82F6` (no gradients in the UI). App accent
  colour (`AccentColor`): `#008994` in light mode, `#51CCD7` in dark mode. Red stays reserved for usage ≥ 90 %;
  provider cards keep their own brand colours.
- App icon: a progress bar bent into a "U", 90 % full, white on a `#21A9B5` → `#1B97A2` tile, with a gap (2 px at
  128 px) between bar and track. Icon Composer file `apps/macos/Usaige/AppIcon.icon`, drawn by
  `apps/macos/scripts/make-icon.py` (also writes `design/usaige-icon.svg`).
- Contributions are accepted under the GPL with a DCO sign-off (`git commit -s`), see `CONTRIBUTING.md`.
