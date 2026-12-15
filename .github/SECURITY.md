# Security

MyDay reads a lot about your day, so we take reports seriously.

## Reporting a vulnerability

Please don't open a public issue. Instead, use **[Report a vulnerability](https://github.com/Ghaith-Ayadi/myday-app/security/advisories/new)**
on this repo (GitHub's private reporting), or email **hello@trymyday.com** with "Security" in the subject.

Tell us what you found, how to reproduce it, and which version (Settings shows it at the bottom).
We answer within 3 working days, keep you posted while we fix it, and credit you in the release
notes unless you'd rather not be named.

## What counts

Anything that lets data leave the device when it shouldn't, lets another app or device on the
network read MyDay's data, or lets someone ship code to installed copies. Some places to look:

- The local sync server (Mac and iPhone over your own Wi-Fi, end-to-end encrypted): `app/src-tauri/src/sync.rs`, `app/crates/myday-core/src/sync.rs`
- The local MCP server that lets Claude read your day once you connect it: `app/src-tauri/src/mcp.rs`
- What opt-in telemetry sends, and its scrubbing: `app/src-tauri/src/telemetry.rs`, `app/crates/myday-core/src/anonymize.rs`
- The auto-updater and how releases are signed: `app/src-tauri/src/updates.rs`, [docs/signing.md](../docs/signing.md)

Every time the app goes online is listed at [trymyday.com/privacy](https://trymyday.com/privacy#online).
If the code does something that page doesn't say, that's a bug we want to hear about.

## Supported versions

Only the latest release gets fixes. Official builds update themselves; builds from source update
with `git pull` and a rebuild.
