# Security policy

## Supported versions

Only the latest release gets security fixes. Today that is **1.0.x** on macOS, Windows and Linux.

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

Out of scope: problems in the providers' own services, and attacks that need someone who already controls your
user account on the computer.
