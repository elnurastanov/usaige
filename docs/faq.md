# FAQ

## Installing

### macOS says "Apple could not verify Usaige…"
Usaige is free and isn't notarized by Apple, so macOS blocks the first launch of a copy downloaded in a browser.
Click **Done** (not Move to Trash), then open System Settings → Privacy & Security and click **Open Anyway** next
to the Usaige message. On macOS 14, right-click Usaige in Applications and choose **Open**. You do this once per
download. The [install script](../README.md#install-macos-14) avoids the warning, because files it downloads
aren't marked as coming from the internet.

### Windows says "Windows protected your PC" (SmartScreen)
The Windows installer isn't code-signed. Click **More info**, then **Run anyway**. Or install with the PowerShell
line in the [README](../README.md#windows-and-linux), which doesn't trigger the warning. Either way, you can check
the download against its `.sha256` file on the release page.

### Linux: no tray icon on GNOME (Ubuntu)
GNOME has no tray by default. Install the "AppIndicator and KStatusNotifierItem Support" extension (Ubuntu ships
it). On GNOME a click on the icon shows a menu with every provider's limits; a double click opens the popover.

## Using Usaige

### How do I start Usaige when I log in?
Switch on **Open at login** at the top of the Usaige window. Usaige then starts in the background (menu bar or
tray only). On macOS it appears in System Settings → General → Login Items, where you can also turn it off. On
Windows it is in Settings → Apps → Startup. On Linux it is a file in `~/.config/autostart/`.

### Can I add two accounts of the same provider?
Yes, for every provider except Gemini. Click **Add account** on the provider's card, name the account and sign in, or
paste its key. A second Claude or Codex account is signed in by Claude Code or Codex in a separate folder, so the
account in your terminal stays as it is. If your browser is still signed in to the first account, switch accounts
there before you continue. Click an account's name to rename it.

### Can the menu bar show my weekly limit instead of the 5-hour one?
Yes. Click any limit on a card to make it the main one: it moves into the ring, the menu bar or tray icon and the
small widget. The × on **Main** goes back to automatic. If another limit reaches 80%, a small dot on the icon tells you,
and alerts still cover every limit.

### How do I get new versions?
With **Check for updates** on (the default), Usaige asks GitHub at launch and every hour whether a newer release
exists; **Check now** asks right away. When one does, **Update now** appears at the top of the window and in the menu
bar or tray popover:

1. **Update now** downloads the new version and checks that it really comes from Usaige.
2. **Restart to update** installs it and starts it. Until you click that, nothing changes: Usaige never downloads,
   installs or restarts by itself.

Installed as a `.deb` or `.rpm`, the second button is **Install and restart**, and your system asks for your password.

The button says **Open release page** when Usaige can't replace itself: when you built it from source, when it is in a
folder you can't write to, or on macOS when you downloaded the `.dmg` in a browser. Then run the install line again or
download the new version from the release page. On macOS, the install line also gives you **Update now** from then on,
if you can write to the folder it is in. Versions up to 1.2.0 don't have the button yet, so update those the same way
once more.

### Why does a card say "Data runs a few minutes behind"?
Cost reports from the Claude API, OpenAI API and Higgsfield are updated by the provider every few minutes, so the
spend shown can lag a little behind your real use.

### Why isn't my provider listed?
Usaige only reads usage through official APIs or the provider's own tools, never by signing in as another app.
Some providers have no such API for personal accounts yet (for example Midjourney, Perplexity, Windsurf personal
plans and the Higgsfield app's credits). Ideas and requests are welcome as
[issues](https://github.com/elnurastanov/usaige/issues).

## Privacy

### What does Usaige send, and where?
- To each provider you connect: the usage request, with your key or through the provider's own tool.
- To GitHub, at launch and every hour while **Check for updates** is on, and when you click **Check now**: a request for the latest release.
- To GitHub, when you click **Update now**: the download of the new version.

Nothing else. There is no Usaige server, no account and no analytics. Keys you paste stay in your Keychain
(Credential Manager on Windows, your keyring on Linux) and are sent only to their provider.

### Where is my data stored?
Usage readings and settings stay on your computer: `~/Library/Application Support/Usaige` and the app's
preferences on macOS, `%LOCALAPPDATA%\app.usaige` on Windows, `~/.config/usaige` on Linux. Disconnect forgets Usaige's copy
of a key. For a Claude or Codex account you added, it also signs that account out and deletes its folder.
