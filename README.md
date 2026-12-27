<div align="center">

<img src="design/usaige-icon.svg" width="128" alt="Usaige icon">

# Usaige

Your AI plan limits and API spend, at a glance.

[![CI](https://img.shields.io/github/actions/workflow/status/elnurastanov/usaige/ci.yml?event=pull_request&label=CI&logo=github)](https://github.com/elnurastanov/usaige/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/elnurastanov/usaige?label=release&color=e05d44)](https://github.com/elnurastanov/usaige/releases/latest)
[![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-21A9B5)](#install-macos-14)
[![License](https://img.shields.io/github/license/elnurastanov/usaige?color=blue)](LICENSE)

</div>

Usaige shows how much of your AI plans you have used — session, weekly
and monthly limits and when they reset — and what your pay-as-you-go APIs cost this month, in the macOS menu bar and
widgets, and in the Windows and Linux tray. Alerts at 80 % and 95 %. Android comes after the desktop 1.0.

- 🔒 **Private by design.** Claude, Codex and Gemini usage comes from your own Claude Code, Codex CLI and
  Antigravity CLI, which keep their own sign-in. Cursor signs in in your browser and gives Usaige its own API key,
  which you can see and revoke in your Cursor dashboard. API keys you paste stay in your Keychain (Credential
  Manager / keyring on Windows and Linux) and go only to their provider. Usaige never sees your password, never
  signs in as another app, never reads other apps' data, and talks only to the provider (plus GitHub at
  launch and every hour to check for a new version, which you can switch off, and to download one when you click
  **Update now**). No server, no account, no analytics.
- 🧩 **Grouped by provider.** Menu bar dropdown and widgets show each provider's meters side by side.
- 🖥️ **Native.** macOS menu bar app (AppKit + SwiftUI) with a sandboxed WidgetKit widget, universal (Apple Silicon
  and Intel).

## Providers

| Provider | What you see |
|---|---|
| Claude (Pro / Max / Team) | 5-hour session and weekly limits (plus Opus/Sonnet weekly and extra usage when your plan has them) |
| Cursor | Included plan usage, Auto / API model usage, on-demand spend, billing-cycle reset |
| Codex (ChatGPT plans) | 5-hour and weekly limits, from your Codex CLI |
| GitHub Copilot | AI credits this month against your plan's allowance (fine-grained token with "Plan" read) |
| Gemini (Google AI plans) | Plan quotas from your Antigravity CLI (`agy usage`) |
| ElevenLabs | Credits used this period and when they refill (API key) |
| OpenRouter | Spend against the key's limit, free requests today, this month (API key) |
| Claude API | Spend this month and today, against your budget (Anthropic Admin key) |
| OpenAI API | Spend this month and today, against your budget (OpenAI Admin key) |
| DeepSeek | Prepaid balance left (API key) |
| xAI (Grok API) | Spend this month against your team's spending limit, prepaid credits left (management key) |
| Higgsfield (developer API) | Estimated API spend this month, against your budget (API key) |

Several providers are built from the providers' documentation; see [SPEC.md §6](SPEC.md#6-providers) for what
has not been checked against a live account yet. **How to connect each one** (which key, where to create it):
[docs/providers.md](docs/providers.md). Install and privacy questions: [docs/faq.md](docs/faq.md). Debug builds
started with `--demo` show every provider with sample data.

> These are not stable public APIs (Claude Code's usage request is marked experimental), so a provider change can
> break a provider until Usaige is updated.

## Install (macOS 14+)

**One line** (in Terminal):

```sh
curl -fsSL https://raw.githubusercontent.com/elnurastanov/usaige/main/install.sh | bash
```

[`install.sh`](install.sh) downloads the latest release from GitHub, checks its checksum and code signature, installs
Usaige to Applications (or `~/Applications`) and opens it — no sudo. Usaige is free and not notarized by Apple; a
download made by the script isn't marked as "from the internet", so macOS doesn't block it. You trust the script and
the GitHub release instead of Apple's check, so read the script first if you like.

**Or by hand:**

1. Download `Usaige.dmg` from [Releases](https://github.com/elnurastanov/usaige/releases).
2. Drag **Usaige** to Applications.
3. macOS blocks the first launch ("Apple could not verify…"). Click **Done** (not Move to Trash), then go to
   System Settings → Privacy & Security → **Open Anyway** (on macOS 14: right-click Usaige → **Open**). Once per
   download.

Then click **Connect** next to a provider and add the **AI usage** widget from the widget gallery.
   - **Claude** needs [Claude Code](https://claude.com/claude-code) installed. If it is signed in, Connect is
     instant; otherwise Claude Code's own sign-in opens in your browser.
   - **Cursor** opens Cursor's login in your browser.
   - **Codex** needs the Codex CLI, **Gemini** the Antigravity CLI (1.5.22+), each signed in.
   - **Copilot, ElevenLabs and the pay-as-you-go providers**: paste a key (and for some, a monthly budget). See
     [docs/providers.md](docs/providers.md) for which key each one needs.

Switch on **Open at login** at the top of the window to start Usaige in the background when you log in. When a new version
is out, Usaige tells you: see [How do I get new versions?](docs/faq.md#how-do-i-get-new-versions)

## Build from source

Needs Xcode 26+ and Rust stable.

```sh
brew install xcodegen
rustup target add aarch64-apple-darwin x86_64-apple-darwin
./apps/macos/scripts/build-core.sh
cd apps/macos && xcodegen generate && open Usaige.xcodeproj
```

`./apps/macos/scripts/package-dmg.sh` builds the installer. Details in [SPEC.md](SPEC.md#8-build).

### Windows and Linux

A tray app (Tauri) on the same Rust core: the providers window plus a tray icon with your favorite provider's
usage — click it for the usage popover, right-click to open the window or quit. On GNOME (Ubuntu) a click shows a
menu with every provider's limits instead (GNOME's tray opens menus on a left click), and a double click opens the
popover. Needs Rust stable; on
Linux also WebKitGTK 4.1, librsvg and gtk-layer-shell (Debian/Ubuntu: `libwebkit2gtk-4.1-dev librsvg2-dev libxdo-dev
libgtk-layer-shell0`, and `libayatana-appindicator3-dev` to build the packages), on Windows the MSVC Build Tools.

```sh
cargo run -p usaige-desktop                                  # run from source
cd apps/windows-linux && npx @tauri-apps/cli@2.13.1 build    # .deb / .rpm / .AppImage or .exe in target/release/bundle/
```

Pull-request CI uploads the installers as workflow artifacts for testing. Releases install with one line, like on
macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/elnurastanov/usaige/main/install.sh | bash   # Linux: .deb, .rpm or AppImage
```
```powershell
irm https://raw.githubusercontent.com/elnurastanov/usaige/main/install.ps1 | iex          # Windows (PowerShell)
```

## Project layout

```
core/                Rust core shared by all platforms: provider recipes and parsers (UniFFI)
apps/macos/          SwiftUI app + WidgetKit extension
apps/windows-linux/  Tauri tray app for Windows and Linux
docs/                Setup per provider and FAQ
scripts/             Version bump, live parser check (check-provider.sh)
SPEC.md              What Usaige does and how
```

## Contributing

Issues and pull requests are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md).

## License

GPL-3.0-only — see [LICENSE](LICENSE). The Usaige name and logo are not covered by the license; forks must use a
different name.

Not affiliated with Anthropic, Cursor, OpenAI, GitHub, Google, OpenRouter, DeepSeek, xAI, ElevenLabs or
Higgsfield. Provider logos from [Simple Icons](https://simpleicons.org) (CC0; the GitHub Copilot mark under MIT)
and [Lobe Icons](https://github.com/lobehub/lobe-icons) (the xAI mark, MIT); Higgsfield is shown as a plain "H".
