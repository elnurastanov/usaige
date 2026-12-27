# Security policy

## Supported versions

Only the latest release gets security fixes. Today that is **1.3.x** on macOS, Windows and Linux.

## Reporting a vulnerability

Please **don't open a public issue** for a security problem. Report it privately instead:
[Report a vulnerability](https://github.com/elnurastanov/usaige/security/advisories/new) (the **Security** tab →
**Report a vulnerability**).

Include what you found, the version and platform, and steps to reproduce it if you can. Never send real API keys or
tokens: redact them, as you would in a fixture.

You can expect a first reply within 7 days. Once a fix is ready it ships in a new release, and the advisory is
published with credit to you, unless you'd rather stay anonymous.

## Scope

In scope, for example:

- API keys or tokens leaking out of the Keychain (Credential Manager / keyring on Windows and Linux), into logs,
  crash reports, fixtures or anywhere other than their own provider.
- Usaige sending data to any host other than the provider's own origin, or reading another app's credentials
  (see the privacy rules in [CONTRIBUTING.md](CONTRIBUTING.md) and SPEC §5).
- Problems in how release builds are made or published, or in a dependency, that affect Usaige users.

- A way to make **Update now** install anything other than a signed Usaige release.

Out of scope: problems in the providers' own services, and attacks that need someone who already controls your
user account on the computer.

## How updates are signed

**Update now** installs a file only when its [minisign](https://jedisct1.github.io/minisign/) signature
(in the release's `Usaige.minisig`, which has one for each installer) is by one of the two keys built into the app
([`core/update-keys.txt`](core/update-keys.txt)) and names that version and that file. So neither a changed file nor an
older release passed off as a new one is installed, even if someone could change the files of a release.

To check a download yourself, get its own signature (`Usaige.dmg.minisig`) too and use the first key in that file:

```sh
minisign -V -P <key> -m Usaige.dmg
```

For maintainers:

- **Main key:** signs every release. Its private half and password are the secrets `MINISIGN_KEY` and
  `MINISIGN_PASSWORD` of the GitHub environment `release-signing`, which only `v*` tags can use.
- **Spare key:** its private half is kept offline and never on GitHub. Installed apps already accept it.
- **Main key lost or stolen:** put the spare in the environment, make it the first key in `core/update-keys.txt`, add a
  new spare as the second, and release. When the main key was stolen, say so in the release notes: versions that still
  have the old key would accept a file signed with it until they are updated.
