# Usaige — Specification

Usaige shows how much of your AI subscriptions you have used — session, weekly and monthly limits and when they
reset — and what pay-as-you-go APIs cost this month, in the macOS menu bar and widgets and in the Windows and Linux
tray; Android comes later.

- Repository: `git@github.com:elnurastanov/usaige.git` (public)
- Landing page: `site/` (M2)
- License: GPL-3.0-only (see [§12](#12-license-and-brand))
- Status: **v1.3.2: macOS (M1), Windows and Linux (M4), more providers, spend and alerts (M3), desktop 1.0 (M5),
  several accounts and main metric (§3.7, §3.8), hourly update check, Check now and Update now (§3.6);
  M2 landing page live**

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
| M3 — More providers | 0.4.x | Codex (ChatGPT plans), GitHub Copilot, Gemini (Google AI plans), OpenRouter; pay-as-you-go spend (Claude API, OpenAI API, OpenRouter) with pasted keys; alerts at 80/95% (§3.5, §6.3–6.8) |
| M4 — Windows & Linux | 0.3.x | Tray apps (Tauri) on the same Rust core; `.exe`, `.deb`, `.rpm`, `.AppImage` (§4.4) |
| M5 — 1.0 (desktop) | 1.0.0 | DeepSeek, xAI, ElevenLabs, Higgsfield (§6.9–6.12); open at login; update check (§3.6); clearer errors; docs (`docs/`) |
| M6 — Android (last) | not set | Kotlin app + home-screen widget (Glance); shows usage shared from the user's computer (LAN / Tailscale pairing) — the phone never signs in to providers; `.apk` + Google Play |

Desktop first: Android and computer → phone sharing come after the desktop 1.0.

Versioning: SemVer, with **one version for every app**: macOS, Windows and Linux always carry the same number, and
every release ships all three (0.1.0 was macOS only, before the others existed). Before 1.0 the MINOR number is the
milestone release (0.1 = M1, 0.3 = M4, 0.4 = M3: M4 shipped first, so there is no 0.2; the landing page has no app
version), PATCH = fixes and small features within it. `scripts/version.sh X.Y.Z` sets it everywhere: `Cargo.toml`
(`workspace.package.version`, used by the core and the Windows/Linux app) and `Cargo.lock`, and
`apps/macos/project.yml` (`MARKETING_VERSION`, and the build number `CURRENT_PROJECT_VERSION` =
MAJOR × 10000 + MINOR × 100 + PATCH, so it only goes up). CI fails a pull request whose versions differ; a `vX.Y.Z` tag builds the release
only when every app is at X.Y.Z.

## 3. User experience (macOS)

### 3.1 Providers window (opens on launch)
- Header: app icon (the U), Usaige wordmark ("ai" in the accent colour) and tagline.
- Tagline "Your AI limits and spend in one place." (demo mode: "Demo: sample data, nothing is fetched.", §10).
- **Settings box** above the provider list: two columns, one line per setting (icon, title, switch); the explanation is
  the tooltip. **Show in menu bar** ("Icon shows your favorite provider's usage"; default on; off removes Usaige from
  the menu bar, the window and widgets keep working) · **Usage alerts** ("All providers. Each card also has its own
  Alerts switch") · **Open at login** ("Starts in the background when you log in"; `SMAppService.mainApp`, so it is
  listed in System Settings → Login Items; started at login Usaige shows no window and no Dock icon; switched off there
  → an amber note with **Open Login Items**) · **Sound at 95%** ("The 80% alert is always silent"). Alerts and sound are
  on by default (§3.5). Under them, over both columns: **Check for updates** with its status and **Check now** (§3.6);
  the status goes under the title when it doesn't fit beside it. Demo mode leaves Open at login disabled.
- The cards come in two sections: **Subscriptions** (Claude, Cursor, Codex, Copilot, Gemini, ElevenLabs) and
  **Pay-as-you-go** (OpenRouter, Claude API, OpenAI API, DeepSeek, xAI, Higgsfield). The list scrolls; a provider can be scrolled to (a
  popover row or an alert opens the window at its card).
- One card per account (§3.7): logo, name, plan badge and favorite star (when connected), all in the provider's colour
  (Claude and Claude API: orange `#D97757`; Cursor, Codex and OpenAI API: monochrome, follows the text colour;
  Copilot `#6E40C9`; Gemini `#1A73E8`; OpenRouter `#5254D8`; DeepSeek `#4D6BFE`; xAI, ElevenLabs and Higgsfield
  monochrome). No links to provider consoles. Connected cards have a
  small **Alerts** switch (bell) before the button, greyed out while Usage alerts is off. After an alert in the
  current window the card shows "80% alert sent at 14:05. Next alert at 95%." (amber) or "95% alert sent at …"
  (red). No description or status text — the button shows the state:
  - **Connect** (plain button) = not connected. Claude: instant when Claude Code is signed in, otherwise Claude
    Code's own sign-in opens in the browser. Cursor: Cursor's login opens in the browser (§5). While waiting:
    spinner, "Finish in your browser…" and **Cancel**.
  - **Disconnect** (red, filled) = connected. Claude: Usaige stops reading (Claude Code stays signed in). Cursor:
    forgets Usaige's key on this Mac. The provider account is untouched.
  - When a provider ends the sign-in (Claude Code signed out, Cursor key expired or deleted), the card goes back to
    **Connect** with a note.
  - Codex and Gemini work like Claude: through the user's own CLI (§6.3, §6.5). Copilot, ElevenLabs and the
    pay-as-you-go providers: **Connect** opens a sheet to paste a key (secure field), with "Kept in your Keychain on this
    Mac and sent only to <host>." (Windows: Credential Manager; Linux: your keyring) and, for providers with a
    budget, a budget field ($). The key is checked by reading usage with it before it is kept; a refusal shows
    in the sheet. **Disconnect** forgets Usaige's copy; the key stays valid at the provider.
  - Budget cards (Claude API, OpenAI API, Higgsfield, Copilot) end with a line and **Edit budget**: "Budget is yours, set in
    Usaige. Data runs a few minutes behind." / "No budget: dollars spent only, no alerts." (Copilot: "Allowance
    is yours, set in Usaige. 1 AI credit = 1¢." / "Set your plan's monthly AI credits to see the share used and
    get alerts.").
- Connected cards show the essential data in the provider's colour: a ring with the primary meter (Claude: 5-hour
  session; Cursor: included usage; pay-as-you-go: this month's spend), its reset time, and the other meters as
  bars. Plans show percents; pay-as-you-go shows dollars ("$42" in the ring, "$42.18 of $100.00" under it), with a
  ring only against a budget or key limit. Meters turn amber at 80 % and red at 95 % (§3.4).
- Cards are **collapsible**: a chevron at the right of a connected card hides its meters; the collapsed card shows
  just the primary meter's % next to the button. Errors stay visible. Remembered per account (`collapsed.<key>`).
- Layout (macOS): header, settings and the footer stay fixed; the sections and cards scroll.
- **Main metric:** a click on a limit next to the ring makes it the card's main one (§3.8).
- **Favorite** (star): exactly one connected account (default: the first connected one). It drives the menu bar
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
- **Left click:** usage popover (320 pt wide, at most 520 pt or 70 % of the screen tall; the list scrolls past
  that): header with refresh; the **favorite** in full (logo, name, plan badge, star, every meter, "80% alert
  sent" when one fired), then **one line per other connected provider**: logo, name, a bar and the value of the
  meter closest to its limit (labelled under the name when it isn't the provider's usual one, e.g. "Weekly";
  with a main metric the user chose, that one, and any other limit at 80 % or more named under the account, §3.8);
  "Needs attention" on an error. Clicking a line opens the window at that provider's card. Footer with the last
  update time. No buttons in the footer.
- **Right click** (or control-click): menu with **Open Usaige**, then **Quit Usaige**.
- With nothing connected: "Right-click the menu bar icon, choose Open Usaige, then click Connect next to a provider."

### 3.3 Widget ("AI usage")
- Sizes: small (the favorite account only — big ring for the main metric with reset time, plus the next meter),
  medium (2 providers side by side, 3 meters each), large (up to 4 providers, 5 meters, reset times).
- Medium/large: every connected provider, favorite first (independent of the menu bar switch). Placeholder data
  in the gallery.
- "Can't read Usaige's usage data" when the file exists but can't be read (logged under `app.usaige/store`).
- "Open Usaige and connect a provider" when empty; "Needs attention" when a provider has an error.

### 3.4 Meters
- Colour: the provider's brand colour; **amber (`#C2580C`, dark mode `#FB923C`) at ≥ 80 %, red at ≥ 95 %**
  (also the menu bar / tray ring). Unknown percent: grey; spend without a budget: plain text colour.
- Headline value: percent for plan limits; dollars for pay-as-you-go ("$42.18"); the amount when there is no
  percent.
- Percent with one decimal below 10 % when fractional ("3.5%"), else whole numbers.
- Money in USD from cents; request and credit counts as grouped integers ("10,000"); countdown as "4h 12m" /
  "2d 5h".
- A prepaid **balance** (DeepSeek, xAI prepaid credits) is money left: "$12.34 left", no ring fill, no alerts.
- A card with an error keeps its last meters and says how old they are: "Can't reach X. … Showing usage from
  14:05." Server errors (HTTP 5xx) read "X is having problems right now. Usaige will try again."; other HTTP errors
  show the provider's own message with the status.

### 3.5 Usage alerts (M3)
- System notifications when a meter crosses **80 %** (silent) and **95 %** (with the system sound, unless **Sound
  at 95%** is off). Title "Claude · Session (5h) at 80%" or "Claude API at 95% of budget"; body "Resets in 1h 12m."
  or "$95.10 of $100.00 this month. Resets in 6d 2h."
- Every meter with a percent counts: plan limits, and spend against a budget or a key limit. Spend without a
  budget never alerts.
- **Once per level per reset window.** Jumping from 70 % to 96 % sends only the 95 % alert. A new window (the reset
  time moved on by more than 10 minutes, or the old one passed) re-arms both; a meter without a reset time re-arms
  below 75 %. The logic is the core's `check_alerts`; the apps keep its marks (macOS: `alerts.marks` in
  UserDefaults; Windows/Linux: `alerts.json`) and call it after every reading, also while alerts are off, so
  turning them on later doesn't fire for an old crossing.
- Each account alerts on its own, under its name ("Claude Work · Weekly at 95%"). The main metric (§3.8) changes
  nothing here: every limit alerts.
- Shown only when **both** the global **Usage alerts** switch and the account's own **Alerts** switch are on.
- Clicking the notification opens the menu bar popover (macOS) / the providers window at that provider
  (Windows, Linux). macOS asks for notification permission at launch while alerts are on.

### 3.6 Update check (1.0) and Update now (1.3)
- **Check for updates** (settings box, default on): at launch and every hour, the app asks
  `GET api.github.com/repos/elnurastanov/usaige/releases/latest` (core `update_check_request` /
  `update_parse_latest`; drafts and pre-releases don't count). It looks every 5 minutes whether an hour has passed
  (core `update_check_due`), apart from the usage refresh, so a slow provider doesn't hold it up and it catches up soon
  after sleep. **Check now**, next to the switch, asks right away, also while the switch is off.
- GitHub allows 60 of these requests an hour per internet address. A request that never reached GitHub is tried again
  after 5 minutes; after an error from GitHub the hourly check waits the full hour.
- The line under the title: "Asking GitHub for the latest release…" · "Up to date · checked <relative time>" · in amber "Can't reach GitHub" / "GitHub can't answer",
  with " · last checked …" · "Automatic checks are off · last checked …".
- A newer version shows an update button at the top right of the window, a line with a button above the footer of the
  menu bar / tray popover, and a line in the tray menu on GNOME. The finding is kept
  with the version that was running (macOS `updates.found`, Windows/Linux `settings.json`), so it survives a restart and
  goes away once Usaige is updated. Switching the check off clears it. Not in demo mode.

**Update now.** Two clicks; Usaige never downloads, installs or restarts by itself.

| Button | Status next to "Check for updates" |
|---|---|
| **Update now** | X.Y.Z is available · What's new (the release page) |
| Downloading 42% (disabled) | Downloading X.Y.Z · 1.2 of 2.8 MB; **Check now** becomes **Cancel** |
| **Restart to update** (.deb / .rpm: **Install and restart**) | X.Y.Z is ready · What's new |
| none, after the restart | Updated to X.Y.Z · What's new (until the next **Check now**) |
| **Try again** | amber: Download stopped / Failed the safety check, so it was deleted / Couldn't install X.Y.Z; with **Open release page** |
| **Open release page** | X.Y.Z is available; this copy can't update itself, or the release isn't signed |

- The first click downloads `Usaige.minisig` (the signatures of all installers, one after the other; 1.3.0 reads
  `Usaige.<extension>.minisig`), then `Usaige.<extension>`, from
  `github.com/elnurastanov/usaige/releases/download/vX.Y.Z/` (core `update_download`; redirects are followed, https only,
  no key or cookie is sent).
- The core checks the minisign signature (`update_verify`): by a key in `core/update-keys.txt` (the main key and an
  offline spare, see SECURITY.md), with the signed comment `usaige X.Y.Z Usaige.<extension>`. A build without keys only
  opens the release page. The file is checked again right before it is installed.
- **Windows:** the installer, passive (`/P /UPDATE /R`); it starts the new version.
- **Linux .deb / .rpm:** `pkexec` with apt-get, dnf or zypper, only when that package owns `/usr/bin/usaige`. The system asks
  for the password. The administrator part copies the file first and compares its SHA-256. Closing the password window
  leaves the update ready.
- **Linux AppImage:** the file is replaced where it is, under its own name; a copy unpacked by `install.sh` gets the new
  folder. The user must be able to write next to it.
- **macOS:** `Usaige.dmg` is mounted, `codesign --verify` and the version are checked, and the app is replaced where it
  is. **Off for now** (`Updater.isOnByDefault`): the button opens the release page.
  `defaults write app.usaige updates.selfInstall -bool true` switches it on for a test, but only where the user can write
  to the app and its folder, and only without macOS's download mark (`com.apple.quarantine`), as `install.sh` leaves it
  (`Updater.canInstall`). An ad-hoc signed copy in `~/Applications` replaced itself on macOS 27.3, before the check for
  the mark was added. Not tried yet: the version with that check, `/Applications` as an administrator, and a copy
  downloaded in a browser.
- After a restart Usaige compares its version with the one that was being installed (`updates.installing` /
  `installingUpdate`) and says whether it worked.
- Debug builds for Windows and Linux can try an update from a local server: `USAIGE_UPDATE_TEST` (`updater.rs`).

### 3.7 Several accounts of one provider
- **Add account** (small button, bottom right of the provider's last card, once one of its accounts is connected)
  asks for a name and signs in to the other account. Every account has its own card, favorite star, alerts, budget
  and main metric. Gemini stays at one account: Antigravity CLI documents no separate sign-in folder.
- **Names:** the provider in the usual style, the account's name in grey after it ("Claude Work"). A click renames
  it. The first account has no name until the user gives it one. Names are unique per provider (upper and lower case
  count as the same): "You already have a Claude account named Work." under the field, and the button stays off.
- **How** a second account is read:
  - Claude, Codex: the CLI's own sign-in in a folder Usaige makes for it (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`), so the
    account in the terminal stays signed in. Usaige never reads what the CLI keeps there.
  - Cursor: Cursor's login again, with its own Usaige key.
  - Copilot, ElevenLabs and pay-as-you-go: another pasted key, with its own budget.
- **Same account twice:** after the sign-in Usaige compares who it is (Claude: email and organization; Codex: email
  and plan; Cursor: email; keys: the GitHub login, the xAI team or the key itself) and says "That is the same
  account" instead of adding it. A failed or cancelled sign-in leaves nothing behind.
- **Disconnect** on an added account asks first, then removes it altogether: the CLI's own sign-out for that folder and
  the folder itself, or the key, plus its settings and card. A provider's first account works as before (the card
  goes back to Connect, the CLI stays signed in); Usaige never signs that one out.
- **Keys:** the first account's key is the provider id (`anthropic`), so settings from before accounts carry over;
  added ones get `<provider>-<8 hex digits>`. The key names the account in settings, the secret store, alert marks
  and its folder. The rules are the core's (`core/src/accounts.rs`).

### 3.8 Main metric
- **Automatic** (default): the primary meter of §3.1 everywhere, and the limit closest to full in the popover's lines.
- A click on a limit in the card makes it the account's main metric; **Main ×** by the ring goes back to Automatic.
  When the provider stops reporting the chosen limit, the account is on Automatic until it is back.
- The main metric is in the ring, the folded card, the menu bar / tray icon, the popover's line and the small widget
  (with the fullest other limit under it). The favorite in the popover lists every limit, the main one first.
- **Another limit at 80 % or more** stays visible: a dot on the menu bar / tray icon (amber, red from 95 %), "Weekly
  96%" on the folded card and in the popover's line, and a line in the icon's tooltip.

## 4. Architecture

```
core/                 Rust crate usaige-core (shared by all platforms, exported with UniFFI)
apps/macos/           SwiftUI app + WidgetKit extension (XcodeGen project.yml)
  scripts/build-core.sh    → Frameworks/UsaigeCore.xcframework (arm64 + x86_64) + Generated/usaige_core.swift
  scripts/package-dmg.sh   → dist/Usaige.dmg
apps/windows-linux/   (M4) Tauri 2 tray app using core as a Rust dependency (§4.4)
  ui/                     the window: one static page (HTML/CSS/JS, no build step)
  scripts/make-icons.sh   → icons/ (PNG + ICO) from design/usaige-icon.svg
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
- Secrets: generic-password Keychain items (service `app.usaige`, `AfterFirstUnlockThisDeviceOnly`): Usaige's
  Cursor API keys and the keys the user pasted (account = the account key of §3.7: `cursor`, `copilot`, `openrouter`,
  `claude_api`, `openai_api`; Copilot's item also keeps the GitHub login).
- Settings in UserDefaults: `alerts.enabled`, `alerts.sound95`, `alerts.<key>`, `budget.<key>` (cents),
  `alerts.marks` / `alerts.times` (§3.5), `accounts` (keys of added accounts), `name.<key>`, `metric.<key>` (§3.7, §3.8).
- Sign-in folders of added Claude and Codex accounts: `~/Library/Application Support/Usaige/accounts/<key>` (`0700`).
- **Debug builds are a separate app:** bundle id `app.usaige.debug`, "Usaige Debug", with their own settings, Keychain
  items and data folder (`~/Library/Application Support/Usaige Debug`), so trying one leaves the installed app alone.
- Running CLIs (`claude`, `codex`, `agy`): the same search (also `~/.antigravity/bin`), each in its own empty
  temp folder.
- Provider logos: `Shared/Assets.xcassets`, template SVGs from Simple Icons (CC0; the GitHub Copilot mark is MIT in
  Simple Icons), tinted like text.

### 4.4 Windows & Linux specifics (M4)
- Tauri 2 app in `apps/windows-linux` (crate `usaige-desktop`, binary `usaige`), using `usaige-core` directly as a
  Rust dependency. The Rust side runs the providers, keeps the state and pushes it to the window (`state` event);
  the window calls commands (`connect`, `cancel_sign_in`, `disconnect`, `refresh_all`, `set_favorite`,
  `set_collapsed`, `set_show_in_tray`). The window is one static page (`ui/`): no framework, no build step, strict
  CSP (`'self'` only), DOM built without `innerHTML`; it may only listen to events besides Usaige's own commands.
- **Window** = the providers window of §3.1, with **Show in tray** instead of Show in menu bar. Opens on launch
  (`--hidden` starts in the tray only). **Open at login** (`support/autostart.rs`): Windows writes `"<exe>"
  --hidden` to `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (value `Usaige`); Linux writes
  `~/.config/autostart/app.usaige.desktop` (`$XDG_CONFIG_HOME` respected; an AppImage starts `$APPIMAGE`, an
  unpacked one its `AppRun`). When the program in the Linux entry is gone (a moved or renamed AppImage) or is the inner
  binary of an unpacked AppImage, Usaige points the entry at itself on its next start; other entries stay as they are.
  The switch reads the system setting each time. Closing hides it; Usaige keeps running and refreshing. Starting Usaige
  again shows the running copy's window (single instance).
- **Tray item** (follows Show in tray):
  - Icon: like the macOS ring (§3.2) — ring = time left until the favorite's primary limit resets, number = usage
    percent, drawn in Rust as vectors (rounded stroke digits; three digits smaller) in Usaige teal `#21A9B5` (red
    ≥ 90 %). Linux: digits about half the icon tall, white with a soft dark edge so they read on light and dark
    panels; 16, 22, 24, 32, 48 and 64 px versions so the tray host doesn't blur a scaled one. Windows: digits a
    little smaller (46 %), in the taskbar's own text colour (dark on a light taskbar, white on a dark one; read at
    each redraw), drawn at the taskbar's exact icon size (16 px at 100 % scaling, 24 at 150 %, …) so Windows
    doesn't resample it. The app icon while nothing is connected. Tooltip: "Used 54%, resets in 2h 10m".
  - **Left click: the usage popover** (`popover.html`), the same content as the macOS popover (§3.2): header with
    refresh, one section per connected provider (favorite first) with its meters and errors, "Usage updated
    <time>"; empty state with **Open Usaige**. 340 px wide, as tall as its content, borderless, always on top, not
    in the taskbar. Hides when it loses focus, on Escape, or on another click on the icon. (Windows: when another
    window comes to the front, checked ten times a second while it shows; Tauri reports WebView2's focus changes as
    the window's, and those closed the popover as it opened.)
  - Popover look: a rounded panel (12 px on Linux, 8 px on Windows like its flyouts) with a thin border and a soft
    shadow, drawn by the page in a transparent window with 16 px of room for the shadow. Its **background, text and
    font follow the desktop**; Usaige's own colours (accent, provider and meter colours) never change. Linux: the
    GTK theme's popover (or window) colours and interface font, read each time the popover gains focus; clicks on
    the shadow room pass through. Where the compositor offers KDE's stable blur protocol (`org_kde_kwin_blur`; e.g.
    KWin, niri) the panel is 80 % opaque over a blur of what is behind it, requested over GTK's own Wayland
    connection each time the window maps; elsewhere (GNOME, X11) it is opaque. Windows: light/dark from the system,
    opaque. (Windows' own frame and Acrylic material aren't used: Windows doesn't round a transparent borderless
    window, even when asked, so the popover was a square box. `ext-background-effect-v1` is still a staging
    protocol, so it isn't used on Linux yet.)
  - Right click: menu with **Open Usaige**, then **Quit Usaige** (like macOS, §3.2). **GNOME only**
    (`XDG_CURRENT_DESKTOP` lists `GNOME`, e.g. `ubuntu:GNOME`), the menu also lists every connected provider —
    "Claude · Pro", one line per meter ("Session (5h): 54% · resets in 2h 10m") and its error — and **Refresh
    now** first. GNOME's tray extension opens the menu on a left click too and passes only a double click to the
    app, and GNOME puts the popover in the middle of the screen (no layer-shell), so there the menu is where the
    usage is; a double click still opens the popover.
  - Windows: Tauri's tray icon; the popover sits centred on the icon, above the taskbar (below it when the taskbar
    is at the top).
  - Linux: Usaige's own StatusNotifierItem (`ksni`, D-Bus), not AppIndicator — AppIndicator marks the item as
    menu-only, so tray hosts never pass a left click to the app. Middle click opens the window. Works with KDE,
    waybar, quickshell and other SNI hosts; GNOME needs the "AppIndicator and KStatusNotifierItem Support"
    extension. On Wayland apps can't place their own windows, so the popover is a **layer-shell surface**
    (`gtk-layer-shell`, loaded at runtime): top layer, keyboard on demand, anchored to the screen corner nearest the
    click (below a top panel, above a bottom one) and centred on the click. Some hosts (Quickshell-based shells
    such as DankMaterialShell) send the click as (0, 0); then Usaige shows an invisible full-screen overlay surface
    for a moment, reads the pointer position from it (Wayland tells apps where the pointer is only over their own
    surfaces) and uses that instead; if nothing arrives within 250 ms it falls back to the top-right corner. Without
    layer-shell (GNOME, or the library missing) the compositor places it; on X11 it opens at the click, or at the
    pointer when the host sends (0, 0).
- No widgets on Windows and Linux.
- Files: `%LOCALAPPDATA%\app.usaige\` (Windows; the app itself installs to `%LOCALAPPDATA%\Usaige\`),
  `~/.config/usaige/` (Linux): `settings.json` (connected
  providers, favorite, collapsed cards, Show in tray, alert switches, budgets in cents, names, main metrics; added
  accounts in `accounts`, so that 1.0 still reads the rest), `accounts/<key>/` (sign-in folders, §3.7), `usage.json` (last usage,
  shown at the next launch), `alerts.json` (which alerts fired in each meter's window, §3.5) and
  `usaige.log` (Usaige's info, warning and error messages and panics, so a crash can be reported; Windows release
  builds have no console; started afresh past 256 KB). Owner-only on Linux (`0600` files in a `0700` folder).
- Secrets: Usaige's Cursor key and the pasted keys in Windows Credential Manager or the Linux Secret Service
  (GNOME Keyring, KWallet, KeePassXC), service `app.usaige`, account = the account key of §3.7 (`cursor`, `copilot`,
  `openrouter`, `claude_api`, `openai_api`). Linux without a Secret Service (common with tiling window managers):
  owner-only files `~/.config/usaige/<account>-key.json` instead, like an SSH key.
- Alerts (§3.5): Linux through the freedesktop Notifications service (`notify-rust` over the same zbus; sound
  hint `message-new-instant` at 95 %, `suppress-sound` at 80 %; the default action opens the window at the
  provider). Windows: toasts (`tauri-winrt-notification`) under the app id `app.usaige`, which the installer puts
  on the Start menu shortcut; a click while the toast is up opens the window at the provider (no click handling
  from Action Center after Usaige restarted).
- Popover: at most 520 px or 70 % of the screen tall; past that the list scrolls (§3.2). Tray ring amber at 80 %,
  red at 95 %.
- `codex` and `agy` are found like `claude` (below; also `~/.antigravity/bin`), each run in its own empty temp
  folder.
- Running `claude`: known install folders (Windows `%USERPROFILE%\.local\bin\claude.exe`,
  `%APPDATA%\npm\claude.cmd`; Linux `~/.local/bin`, `~/.claude/local`, `/usr/local/bin`, `/usr/bin`, `~/.bun/bin`,
  `~/.npm-global/bin`, `~/.volta/bin`), then PATH, then (Linux) the login shell's `command -v claude` (nvm and
  similar setups). PATH for the child adds `claude`'s own folder (npm and nvm keep `node` next to it). Windows: no
  console window (`CREATE_NO_WINDOW`). Runs in an empty temp folder (`usaige-claude`, `0700` on Linux).
- HTTP (Cursor): no redirects, no cookies, no cache, https only, 20 s connect / 40 s total; TLS from the system on
  Windows (SChannel), rustls on Linux, both checking certificates against the system's trust store. User agent `Usaige/<version> (Windows|Linux)`. The Cursor login opens in the
  default browser; the key is named "Usaige (<computer name>)".

## 5. Sign-in and security

Usaige **drives what the user is already signed in to**, or signs in through the provider's public login for
third-party apps. Approaches that were rejected: reading other apps' credentials, an embedded web view (blocked by
providers), and signing in with other apps' client ids.

Rules (hard requirements):
- **Never sign in as another app** (no borrowed client ids, redirect URIs, user agents or client-type headers).
- **Never read other apps' credentials** (Keychain items, files, databases).
- No Usaige server, no analytics, no crash reporting. Besides providers, the only requests are the hourly update
  check to GitHub (§3.6), which the user can switch off, and the download when the user clicks **Update now**. Stored on the computer only: usage numbers, plan name and account
  email (`usage.json`), Usaige's own Cursor key and the keys the user pasted into Usaige (Keychain; on
  Windows/Linux see §4.4). A pasted key is sent only to its provider's API host.
- Usaige signs a CLI out only in a folder it made for an added account (§3.7), never the user's own sign-in.
- CLIs Usaige drives (Claude Code, Codex, Antigravity) are the user's own, unmodified, and keep their own
  sign-in. Usaige introduces itself as `usaige` where a protocol asks for a client name.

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
- **Disconnect:** Usaige stops reading. Claude Code stays signed in. (Added accounts: §3.7.)
- `get_usage` is marked experimental in Anthropic's Agent SDK; a changed shape becomes a `Parse` error.

### 5.2 Cursor — Cursor's SDK login, Usaige's own key
- **Connect:** like `@cursor/sdk`'s login. Usaige opens `cursor.com/loginDeepControl?…&redirectTarget=sdk` with a
  PKCE S256 challenge and a one-time uuid, then polls `POST api2.cursor.sh/auth/poll` (verifier in the body, never
  in a URL; 1 s growing to 10 s; 5 min limit). The one-time session token is used once to create an API key named
  **"Usaige (<computer name>)"**, valid for 90 days (`DashboardService/CreateUserApiKey`), and to read the email
  (`GetMe`), then dropped. Only the key is stored (Keychain; §4.4 on Windows/Linux).
- **Usage:** `POST /auth/exchange_user_api_key` (key → short-lived token), then `GetCurrentPeriodUsage` and
  `GetPlanInfo`.
- **Disconnect:** forgets the key on this computer. It stays listed in the Cursor dashboard until it expires or the user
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

Fixture provenance (M3, `core/tests/fixtures/`): **docs** = copied from the provider's documentation;
**constructed** = written from the documented schema or field list, not captured from a live account; **guessed**
= the format isn't documented, the parser is lenient; **live** = captured from a real account. See "Unverified
live" in each section.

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

### 6.3 Codex (ChatGPT plans) — via the user's Codex CLI
- **Status / Connect:** `codex login status` (exit code 0 = signed in; it writes to stderr). Connect runs the
  unmodified `codex login`, which opens the browser (5 min limit, **Cancel** stops it).
- **Usage:** `codex app-server` (newline-delimited JSON-RPC over stdio, no `jsonrpc` field), run in an empty temp
  folder: `initialize` (`clientInfo {name: "usaige", title: "Usaige", version}`), the `initialized`
  notification, `account/read` (`refreshToken: false`), `account/rateLimits/read`; Usaige stops the server once
  both answers are in (45 s limit). No prompt, no model call.
- `rateLimits` / `rateLimitsByLimitId` → `primary` / `secondary` windows (`usedPercent`, `windowDurationMins`,
  `resetsAt` unix seconds): 300 min → "Session (5h)", 10080 min → "Weekly", others by length; extra buckets
  (e.g. GPT-5.3-Codex-Spark) → "<limitName> · <window>". Plan from `planType` (plus, pro, team, …), account =
  `email`. An API-key login has no plan limits → Connect with a note.
- Answers come in any order (live: the limits before the account), with notifications in between; Usaige waits
  for both answers. A free plan (December 2026) has one window of 43,200 min → "Monthly"; `resetsAt` is unix
  seconds; sending `initialized` right after `initialize` works.
- Fixtures: `codex_app_server.jsonl` constructed from the TypeScript schema in the Codex repository
  (`codex-rs/app-server-protocol/schema/typescript`), with Plus-style 5-hour and weekly windows;
  `codex_app_server_free_live.jsonl` **live** (Codex CLI 0.178.0, free ChatGPT account; email and ids replaced).
  Unverified live: paid plans' windows and extra buckets.

### 6.4 GitHub Copilot — a pasted fine-grained token
- Since June 2026 Copilot plans meter **AI Credits** (1 credit = $0.01), resetting on the 1st at 00:00 UTC; Pro
  1,500, Pro+ 7,000, Max 20,000 credits a month; Free / Business / Enterprise have no per-user number.
- **Connect:** paste a fine-grained personal access token with the account permission **Plan** (read). Usaige
  reads `GET api.github.com/user` (login, kept with the key), then
  `GET /users/{login}/settings/billing/ai_credit/usage?year&month` (`X-GitHub-Api-Version: 2026-03-10`).
- `usageItems[]` summed: credits = `grossQuantity` when `unitType` names credits, else `grossAmount` × 100.
  Meter "AI credits" (cents), reset next month 00:00 UTC.
- The API doesn't report the plan's allowance: the user sets it (**budget**, default $15 = Pro). Plan badge from
  the allowance (1,500 → Pro, 7,000 → Pro+, 20,000 → Max). 403 → "give the token Plan (read)"; 404 → "no Copilot
  usage billed to this account".
- Fixture `copilot_ai_credit_usage.json`: constructed from the documented response schema. Unverified live:
  `unitType` values and amount units, the API version header.

### 6.5 Gemini (Google AI plans) — via the user's Antigravity CLI
- **Usage:** `agy usage --json` (Antigravity CLI 1.5.22+, signed in with Google), stdout and stderr read. Connect
  checks that it answers; there is no Usaige sign-in (the CLI keeps its own). Gemini API (pay-as-you-go) billing
  is not covered.
- Answer: `{status: "SUCCESS", command: {name: "usage", data: {groups: [{name: "Gemini Models", buckets: [{id,
  name: "Weekly Limit Remaining", window: "weekly", remaining_fraction, reset_time}]}]}}}` (models in a group
  share the limit). Each bucket → a meter "<group without "Models"> · 5h | Weekly | Daily | Limit", used =
  (1 − `remaining_fraction`) × 100. A status other than SUCCESS shows its `response` text (sign-in wording →
  Connect). Other shapes still fall back to rows found by meaning.
- A free account has one bucket ("Gemini · Weekly"); while unused its `reset_time` is now + 7 days and moves
  with every call (fine for alerts: a mark's window end follows the meter, §3.5).
- Fixture `antigravity_usage.json`: **live** (free Google account, CLI 1.5.32, December 2026). Unverified live:
  paid tiers (more groups or a 5-hour window, plan name).

### 6.6 OpenRouter — a pasted API key
- `GET openrouter.ai/api/v1/key` (Bearer key) → `data`: `limit` / `limit_remaining` / `limit_reset` or
  `effective_budget {limit_usd, spend_usd, resets_at, reset_interval}` → meter "Key limit" / "Budget" (dollars →
  cents); `free_model_daily_requests {used, limit}` → "Free requests today" (requests; free keys or when used);
  `usage_monthly` → "This month". Plan "Free tier" (`is_free_tier`) or "API key". The key's own limit is the
  budget; Usaige sets none.
- Fixtures: `openrouter_key.json` constructed from the documented field list (a key with a monthly limit);
  `openrouter_key_free_live.json` **live** (a new free key, ids redacted): `limit` and `effective_budget.limit_usd`
  are 0, which is no limit (no "Key limit" meter), and `free_model_daily_requests` is 50 a day. Unverified live:
  a paid key with a limit.

### 6.7 Claude API — a pasted Anthropic Admin key
- `GET api.anthropic.com/v1/organizations/cost_report?starting_at=<month start>&bucket_width=1d&limit=31&page=`
  (`x-api-key`, `anthropic-version: 2023-06-01`), up to 5 pages; `amount` is a decimal string in **cents**, USD
  only. Daily buckets → the core's `spend_snapshot`: "This month" (against the user's optional budget; resets on
  the 1st, UTC) and "Today". Plan badge "Admin key". 401/403 → "needs an Admin key".
- Fixture `claude_api_cost_report.json`: **docs** (the example response). Unverified live: the auth header (the
  docs' curl shows Bearer), whether the legacy endpoint stays.

### 6.8 OpenAI API — a pasted OpenAI Admin key
- `GET api.openai.com/v1/organization/costs?start_time=<unix month start>&bucket_width=1d&limit=31&page=` (Bearer),
  up to 5 pages; `amount.value` in **dollars** (`currency: usd`). Same meters and budget as §6.7.
- Fixture `openai_api_costs.json`: constructed from the documented example. Unverified live: amount units (dollars
  inferred from the example).

### 6.9 DeepSeek — a pasted API key
- `GET api.deepseek.com/user/balance` (Bearer) → `balance_infos[]` (`currency` CNY or USD; `total_balance`,
  `granted_balance`, `topped_up_balance` as decimal strings). The USD entry → "Balance" (balance unit, §3.4) and,
  when above 0, "Granted credit". Only CNY → a parse error ("Usaige shows US dollars only"). `is_available: false`
  → plan badge "Top up needed", else "API key".
- Fixtures: `deepseek_balance.json` constructed from the documented schema; `deepseek_balance_empty_live.json`
  **live** (a new account without credit, December 2026: one USD entry of "0.00", `is_available: false`).
  Unverified live: a topped-up or granted balance, and CNY accounts.

### 6.10 xAI (Grok API) — a pasted management key
- A management key (xAI console → Management keys, team scope, billing read). Bearer, host `management-api.x.ai`:
  1. `GET /auth/management-keys/validation` → `scopeId` when `scope` is `SCOPE_TEAM` (older: `teamId`), checked
     as a safe id and kept with the key; an organization-scoped key → "needs a key scoped to one team".
  2. `GET /v1/billing/teams/{team}/postpaid/invoice/preview` → "This month": `coreInvoice.amountBeforeVat` (or
     `totalWithCorr.val`) against `effectiveSpendingLimit` (both **US cents** as strings; 0 = no limit), reset on
     the 1st (UTC). 403 → "give it billing read access".
  3. `GET /v1/billing/teams/{team}/prepaid/balance` → `total.val` (cents; credits are negative, the absolute value
     is shown) → "Prepaid credits" (balance). Optional: a failure only drops this meter.
- Fixtures `xai_key_validation.json`, `xai_invoice_preview.json`, `xai_prepaid_balance.json`: constructed from
  the documented schemas; `*_live.json` **live** (a new team with no spend and no credits, December 2026; ids
  replaced): the key check has `scope: SCOPE_TEAM` with `scopeId`, amounts are "0" strings, a spending limit of
  "0" means none. Unverified live: the balance's sign, and which invoice amount counts against the limit (needs
  spend and credits).

### 6.11 ElevenLabs — a pasted API key
- `GET api.elevenlabs.io/v1/user/subscription` (`xi-api-key`; a restricted key needs "User → Read") →
  "Credits": `character_count` of `character_limit` (requests unit), reset `next_character_count_reset_unix`,
  window from `character_refresh_period` (monthly ≈ 30 days). Plan from `tier`. `current_overage.amount` > 0 in
  USD → "Overage" (cents). Listed under Subscriptions.
- Fixtures: `elevenlabs_subscription.json` constructed from the documented example;
  `elevenlabs_subscription_free_live.json` **live** (a free account, December 2026: `tier` "free", 10,000 credits,
  overage "0"). Unverified live: paid tiers and overage.

### 6.12 Higgsfield (developer API) — a pasted `KEY_ID:KEY_SECRET`
- `GET api.higgsfield.ai/models/usage?start=<month start>&end=<now>&timeframe=day&page=&limit=100`
  (`Authorization: Key <id>:<secret>`), up to 5 pages (`page` × `limit` < `total` → next). `time_series[].results[]`
  `cost` (USD decimal strings, Higgsfield's estimate) summed per day → `spend_snapshot` ("This month", "Today")
  with the user's optional budget. Non-USD → parse error. The app checks the `id:secret` shape before sending.
- Credits of the Higgsfield app plans have no official API and are not shown.
- Fixtures: `higgsfield_usage.json` constructed from the documented example; `higgsfield_usage_empty_live.json`
  **live** (a new key without usage, December 2026: `time_series: []`, `total: 0`, `page: 1`, `limit: 100`; the
  auth and query were accepted). Unverified live: buckets with costs (`cost` units, `currency`) and paging.

### 6.13 Checking a parser against a live answer
`scripts/check-provider.sh <deepseek|xai|elevenlabs|higgsfield|openrouter>` asks for a key (hidden; curl reads it
from a private temp file), calls the same read-only endpoints, runs the answers through the core
(`cargo run -p usaige-core --bin usaige-check -- <provider> <answer.json>`) and saves redacted copies (ids,
emails, names and keys replaced, numbers kept) in `provider-checks/` (git-ignored). Reviewed copies become `*_live`
fixtures. `usaige-check redact <file>` redacts any saved answer.

### 6.14 Adding a provider
1. Core: parsers with fixture tests (note their provenance above); demo data in `core/src/demo.rs`.
2. Apps: `ProviderID` case, a `UsageProvider` following §5 (drive the provider's own tool, or its public
   third-party login / official API with a key the user pastes), logo in the asset catalog and `ui/common.js`.
3. SPEC: a §6 section with endpoints, field mapping and what is unverified live.

## 7. Refresh policy
- On launch, every 5 minutes (timer tolerance 30 s), on **Refresh**, and right after signing in.
- Providers refresh in parallel; one failing does not affect the others; the last good meters stay visible with the
  error shown next to them.
- 429 responses are reported and retried at the next interval.

## 8. Build

Requirements: Xcode 26+ (for the Icon Composer app icon; the app itself runs on macOS 14+), Rust stable (≥ 1.88)
with `aarch64-apple-darwin` and `x86_64-apple-darwin` targets, XcodeGen (`brew install xcodegen`).

```sh
cargo test -p usaige-core                 # core tests
./apps/macos/scripts/build-core.sh        # XCFramework + Swift bindings
cd apps/macos && xcodegen generate        # Usaige.xcodeproj (git-ignored)
open Usaige.xcodeproj                     # or: xcodebuild -scheme Usaige build
./apps/macos/scripts/package-dmg.sh       # dist/Usaige.dmg
```

Windows / Linux app (§4.4). Linux needs WebKitGTK 4.1 and librsvg to build, and gtk-layer-shell at runtime for
the popover's placement on Wayland (Arch: `webkit2gtk-4.1 librsvg gtk-layer-shell`; Debian/Ubuntu:
`libwebkit2gtk-4.1-dev librsvg2-dev libxdo-dev libgtk-layer-shell0`, plus `libayatana-appindicator3-dev` for
bundling only: the bundler wants it because of the Windows-only tray feature); Windows needs the MSVC Build Tools and WebView2 (built into
Windows 10/11). `.cargo/config.toml` links the C runtime statically on Windows, so `usaige.exe` runs without the
Visual C++ Redistributable (a fresh Windows lacks `VCRUNTIME140.dll`); CI fails if the exe needs it again.

```sh
cargo run -p usaige-desktop                              # run from source
cargo test -p usaige-desktop                             # app tests (live Claude check: -- --ignored live)
cd apps/windows-linux && npx @tauri-apps/cli@2.13.1 build  # installers in target/release/bundle/
./apps/windows-linux/scripts/make-icons.sh                 # icons/ from design/usaige-icon.svg
```

Linux release builds strip the binary with `CARGO_PROFILE_RELEASE_STRIP=symbols` (set in CI; ~8 MB smaller). It is
not in `Cargo.toml` because the macOS build must not strip (see the toolchain note below); Windows binaries keep
their symbols in a separate PDB anyway. Linux packages: `.deb` and `.rpm` use the system's WebKitGTK (~6 MB) and
depend on gtk-layer-shell (`libgtk-layer-shell0`; for rpm the soname `libgtk-layer-shell.so.0`, so it installs on
Fedora and openSUSE alike); the `.AppImage` bundles WebKitGTK and its libraries (~110 MB) and runs on any
distribution. gtk-layer-shell is loaded at runtime, so the build adds it to the AppImage explicitly (`--config` with
`bundle.linux.appimage.files`).

Toolchain notes (rustc 1.85 on macOS 27 / Xcode 27): release builds use `lto = "thin"` and `strip = false`
(also for build scripts and proc-macros); Apple's `strip` otherwise produces proc-macro dylibs that fail to load.

## 9. Distribution
- GitHub Releases, built by `.github/workflows/release.yml` on `v*` tags (tag must equal the app version).
  Files are named `Usaige.<extension>`, the same in every release, so `releases/latest/download/Usaige.<extension>`
  always gets the newest one (the site and the install scripts depend on these names). The `sign` job makes the
  signatures for **Update now** (§3.6) with `scripts/sign-release.sh`: `Usaige.minisig` with all of them, and one
  `Usaige.<extension>.minisig` per installer, which only 1.3.0 needs and which can go once few people have it. No
  release is published without them. There are no checksum files: GitHub shows the SHA-256 of every file.
  - macOS: `Usaige.dmg` (0.1.0 still has its old name, `Usaige-0.1.0-macos.dmg`)
  - Windows (from 0.3): `Usaige.exe` (NSIS, per-user install, no admin rights; x64)
  - Linux (from 0.3, x86-64): `Usaige.deb`, `Usaige.rpm`, `Usaige.AppImage`
  - Android (M6): `Usaige.apk`
  Every release from 0.3.0 has all of them (0.1.0 was macOS only). The three builds run in parallel and the release
  is published only when all of them succeed, so the install scripts never find a latest release without their file.
- Google Play: Android only (M6).
- macOS signing: **ad-hoc, not notarized — by decision, no paid Apple Developer Program.** macOS therefore blocks
  the first launch ("Apple could not verify…"): **Done**, then System Settings → Privacy & Security → **Open
  Anyway** (macOS 15+), right-click → Open on macOS 14, or `xattr -dr com.apple.quarantine /Applications/Usaige.app`.
  The README explains this; the SHA-256 on the release page lets users check the download.
- **Install scripts** (recommended). Every download is checked against the SHA-256 that GitHub's API has for it
  before anything is installed; `USAIGE_VERSION` picks a version instead of the latest. A release without a build for the platform ends with a
  link to the releases page.
  - macOS and Linux: `curl -fsSL https://raw.githubusercontent.com/elnurastanov/usaige/main/install.sh | bash`
    (Git Bash on Windows points to the PowerShell command).
  - Windows: `irm https://raw.githubusercontent.com/elnurastanov/usaige/main/install.ps1 | iex` (`install.ps1`).
    Downloads the setup `.exe` with PowerShell (no "downloaded from the internet" mark, so no SmartScreen block),
    quits a running copy, runs the installer silently for the current user (`/S`, no admin rights) and starts Usaige.
  - Linux (x86-64): apt → the `.deb` (`sudo apt-get install`), dnf / zypper → the `.rpm` (`sudo dnf install`,
    `zypper --allow-unsigned-rpm`: release packages aren't GPG-signed, the checksum is the check), anything else
    (Arch, …) → the AppImage, unpacked (`--appimage-extract`, so no FUSE needed) into
    `~/.local/share/usaige/app`, with `~/.local/bin/usaige` and a menu entry, no sudo.
    `USAIGE_LINUX_FORMAT=deb|rpm|appimage` overrides the choice. Quits a running copy, starts the new one when a
    desktop session is there, and points GNOME users to the AppIndicator extension.
  - macOS: downloads the latest (or `USAIGE_VERSION`) release with curl (https only), checks the SHA-256 and
  `codesign --verify`, mounts the dmg read-only, replaces `/Applications/Usaige.app` (or `~/Applications` when
  `/Applications` isn't writable; an existing copy is updated in place), quits a running copy first and opens the
  app. No sudo. curl downloads carry no quarantine mark, so Gatekeeper doesn't block the first launch; users trust
  the script and the GitHub release instead. App ↔ widget sharing stays a file with a
  sandbox exception (an App Group would need a Team ID).
- **Website** (`site/`): one static page on Cloudflare (Worker with static assets). Merging to `main` doesn't put it
  live: the last job of `release.yml` does, as the page is at the tag, once the release is published. So landing page
  changes are merged before the tag of the version they describe. If only that job fails, the release stays as it is
  and "Re-run failed jobs" deploys the page. `wrangler.jsonc` pins the build (`bash site/build.sh`) and the assets
  directory (`_site`). The script copies `site/` and fills `__SITE_URL__` from the `SITE_URL` variable (GitHub's Actions
  settings, next to the Cloudflare token), so the repository doesn't name the domain; when `SITE_URL`
  has a path (`/usaige`) the page goes to `_site/usaige/`, so a route `<domain>/usaige*` serves it directly
  (`/usaige` redirects to `/usaige/`). `_headers` sets the security headers; `sitemap.xml`, `og.png` (1200×630 link
  preview) and JSON-LD `SoftwareApplication` cover search and sharing. Nothing on the page changes per release: the
  download links go to `releases/latest/download/Usaige.<extension>`, and `build.sh` fills `__VERSION__` (shown
  version, `softwareVersion`) from `Cargo.toml`.
- Windows builds are unsigned (SmartScreen warns about an installer downloaded in a browser; `install.ps1` avoids
  it). Pull-request CI uploads every installer as a workflow artifact for testing; releases come from tags.

## 10. Testing
- Core: unit tests with recorded response fixtures (`core/tests/fixtures/`), status mapping, plan labels.
- CI runs only on **pull requests** (every change goes through one; nothing runs on pushes to `main`) and on
  **version tags** (release). Pull requests start with the checks (`.github/workflows/checks.yml`): `cargo audit`,
  `cargo fmt --check`, `clippy -D warnings` and `cargo test` for the core and for the Windows/Linux app on Linux
  (`ubuntu-22.04`) and Windows. The app builds wait for every check and don't start when one fails.
  - Only what a pull request changes is checked and built (job "Detect changes"): `core/`, `Cargo.toml`,
    `Cargo.lock` or `.github/` → everything; `apps/macos/` → audit and macOS build; `apps/windows-linux/` → audit,
    Windows/Linux tests and installers; the site, docs and install scripts → nothing on GitHub. The other jobs are
    skipped, which counts as passed for required checks.
  - Pull requests (`ci.yml`): macOS app build on `macos-26-intel` (Xcode 26+ is needed for the `.icon` app icon; Intel
    because GitHub is short of Apple silicon runners and cancels jobs that wait 15 minutes; the app is universal);
    Windows/Linux installers on `ubuntu-22.04` (`.deb`, `.rpm`, `.AppImage`) and `windows-latest` (NSIS `.exe`),
    uploaded as workflow artifacts named `Usaige.deb`, `Usaige.rpm`, `Usaige.AppImage` and `Usaige.exe` (single
    files, not zips). A newer push to the same pull request cancels the older run.
  - Tags (`release.yml`): the release files of §9, without running the checks again (`main` only gets changes
    through pull requests); first a check that the tagged commit is on `main` and every app is at the tag's version.
    The builds upload their files as artifacts; one publishing job, the only one that may write to the repository,
    checks the checksums and creates the release with all of them. Notes already written on the release or its draft are
    kept; GitHub generates them only when there are none. Then the website goes live (§9).
- Dependencies: stable releases only (no alpha, beta or staging protocols); GitHub Actions pinned to release commit
  SHAs. CI runs `cargo audit` (RustSec): a known vulnerability fails the build; "unmaintained" notices are only
  reported (today all come from Tauri's GTK3 stack and zbus). Desktop crates follow Tauri's versions where Tauri
  uses the same crate, so there is one copy of each. Secrets through `keyring-core` with only the platform's store
  (Windows Credential Manager; Secret Service over zbus, shared with the tray).
- Windows/Linux app: unit tests for the process runner, formatting, settings files, PKCE and the tray ring; an
  ignored live test reads usage from the computer's Claude Code.
- **Demo mode (debug builds only; release builds ignore it):** start the app with `--demo` (or
  `USAIGE_DEMO=1`): every provider shows the core's sample data
  (`core/src/demo.rs`, built from the fixtures; times moved to the future), nothing is fetched, no keys are read
  or deleted, nothing is written (settings, usage file, widget data, alert marks). Switches and budgets work in
  memory. The demo starts with no alerts sent, so its sample meters (Claude 82 %, Codex 96 %, Copilot 88 %) send
  real notifications once: the way to try alerts without accounts. macOS Debug builds also have
  `USAIGE_SNAPSHOT_DIR` (saves the window, popover, menu bar icon and account sheets as PNGs and quits) for previews, and
  `USAIGE_SNAPSHOT_METRIC=anthropic=weekly` to draw them with a main metric chosen. The demo has two Claude and two
  OpenAI API accounts.
- Cheapest real checks for M3: an OpenRouter free key and Antigravity CLI with a free Google account (both done,
  December 2026); Codex with a free ChatGPT account (done); Copilot Free has no numeric allowance (credits
  only).
- Manual check per release: connect each provider, see meters in the window, menu bar ring and all widget sizes;
  Cancel and timeout leave the card on Connect; Disconnect forgets the provider; the menu bar switch hides and shows
  the menu bar item.

## 11. Open questions
- Cursor: also offer pasting an existing API key (for teams that block key creation).
- Gemini API (pay-as-you-go) billing: Google Cloud Billing needs a service account and BigQuery export; left out.
- Copilot for organizations (Business / Enterprise billing endpoints) — not in M3.

## 12. License and brand
- Code: **GPL-3.0-only**. Forks must stay open source under the GPL.
- The "Usaige" name and logo are not covered by the license; forks must use a different name.
- Brand colour: **#21A9B5**, an even blend of green `#22C55E` and blue `#3B82F6` (no gradients in the UI). App accent
  colour (`AccentColor`): `#008994` in light mode, `#51CCD7` in dark mode. Amber and red stay reserved for usage ≥ 80 % / ≥ 95 %;
  provider cards keep their own brand colours.
- App icon: a progress bar bent into a "U", 90 % full, white on a `#21A9B5` → `#1B97A2` tile, with a gap (2 px at
  128 px) between bar and track. Icon Composer file `apps/macos/Usaige/AppIcon.icon`, drawn by
  `apps/macos/scripts/make-icon.py` (also writes `design/usaige-icon.svg`).
- Contributions are accepted under the GPL with a DCO sign-off (`git commit -s`), see `CONTRIBUTING.md`.
