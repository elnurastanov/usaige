# Contributing to Usaige

Thanks for helping! A few rules keep the project healthy.

## Before you start
- Read [SPEC.md](SPEC.md). Bigger changes (new provider, new platform) start with an issue.
- Privacy rules are not negotiable: no servers, no analytics, never read other apps' credentials, request only
  usage data from the provider's own origin.

## Development
```sh
cargo fmt --all && cargo clippy -p usaige-core --all-targets -- -D warnings && cargo test -p usaige-core
./apps/macos/scripts/build-core.sh && (cd apps/macos && xcodegen generate)            # macOS
cargo clippy -p usaige-desktop --all-targets -- -D warnings && cargo test -p usaige-desktop  # Windows / Linux
cargo audit                                                                                  # cargo install cargo-audit
```
- Dependencies: stable releases only (no alpha/beta crates, no staging Wayland protocols), the version Tauri uses
  when it uses the same crate, and no new known vulnerabilities (`cargo audit` runs in CI). Pin GitHub Actions to a
  release's commit SHA.
- Provider parsing belongs in `core/` with fixture tests (`core/tests/fixtures/`). Remove personal data from
  fixtures (emails, ids, org names). With your own key, `scripts/check-provider.sh <provider>` runs a live answer
  through the parser and saves a redacted copy (SPEC §6.13); read it over before adding it as a fixture.
- Keep the apps thin: UI, running what the core describes (Claude Code, HTTP), storage. Behaviour changes land in
  every app (macOS, Windows/Linux) or are noted in SPEC.md as platform-specific.
- Never sign in as another app (no borrowed client ids) and never read other apps' credentials (SPEC §5).
- Update SPEC.md when behaviour or endpoints change.

## Pull requests
- Every change goes through a pull request; nothing is pushed straight to `main`.
- One topic per PR, with a short description of what and why.
- CI must pass. It runs on pull requests only: first the checks (dependency audit, format, clippy, tests), then the
  app builds, which are skipped when a check fails. Only the parts a pull request changes are checked and built (see
  SPEC §10). Releases build from version tags on `main`, without running
  the checks again.
- Every app has the same version. Change it only with `scripts/version.sh X.Y.Z`, which sets it for macOS, Windows,
  Linux and the core at once; CI fails when they differ.
- Sign off your commits (`git commit -s`) to certify the
  [Developer Certificate of Origin](https://developercertificate.org/): you wrote the change or have the right to
  submit it under the project's license.

## License
By contributing you agree that your contribution is licensed under GPL-3.0-only. The Usaige name and logo are
not licensed for use by forks.
