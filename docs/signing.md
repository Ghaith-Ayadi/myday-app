# Signing and updates

Paths and commands below are inside the `app/` folder.

How MyDay copies are signed, how they update, and what the maintainer has to keep safe. If you
only want to build MyDay for yourself, read "Building from source" and stop there.

## The three kinds of copy

| Copy | Who makes it | Signed with | Updates itself |
|---|---|---|---|
| Official release | The maintainer, with `npm run release` | The maintainer's identity | Yes, from the release feed |
| Built from source | Anyone, with `scripts/install-mac.sh` | Ad hoc, or your own identity | No: pull and build again |
| A fork's release | The fork's maintainer | The fork's identity | Yes, from the fork's own feed |

Only an official build updates itself. The switch is a build-time variable, `MYDAY_OFFICIAL_BUILD=1`,
set by `scripts/release.sh` and by `scripts/install-mac.sh` on a Mac that holds the updater key.
`myday --build-info` prints whether a copy has it. The release script refuses to publish a build
without it, since that build could never update.

Why a source build does not update from the feed: the feed's copy is signed by someone else. macOS
ties Accessibility, Screen Recording and Full Disk Access to the signature, so the swap would make
it ask for all three again, and the app would no longer be the one you built.

## Building from source

`scripts/install-mac.sh` picks a signature in this order:

1. A Developer ID in your keychain.
2. The maintainer's self-signed identity, when its folder is on this Mac (see below).
3. Ad hoc. This is what you get on your own Mac. It works; macOS may ask for Accessibility and
   the other permissions again after a rebuild, because an ad hoc signature changes with the build.

A fork that publishes releases makes its own updater key (`npx tauri signer generate`), puts the
public half and its own feed address in `src-tauri/tauri.conf.json` (`plugins.updater`), and
builds with `MYDAY_OFFICIAL_BUILD=1`.

## What the maintainer holds

Everything lives in one folder outside the repo: `~/.myday-signing`, or the older
`~/.uptime-signing`. `scripts/signing.sh status` shows what is there without printing a secret.

| Thing | File | What it does | If it is lost | If it is copied |
|---|---|---|---|---|
| Updater key | `updater.key` (encrypted with a password) | Signs each update archive. Installed copies only install an update signed with it. | No installed copy can ever update again. Everyone reinstalls by hand. | With write access to the releases repo as well, someone can ship code to every installed copy. |
| Code signing identity | `*-signing.keychain-db`, `signing.p12`, `key.pem` | Signs the app, so macOS sees every release as the same app and keeps its permissions. | The next release is a different app to macOS: every tester grants permissions again. | Someone can sign an app that macOS treats as MyDay, with MyDay's permissions, on any Mac where MyDay has them. |
| The two passwords | Login Keychain, or the older `updater.pass` and `p12.pass` | Unlock the two things above. | Same as losing the key they unlock. | Nothing alone; with the folder, everything. |

The public half of the updater key (`updater.key.pub`) is in `src-tauri/tauri.conf.json`. It is
meant to be public.

### Do these three things once

1. **Move the passwords out of the folder.** While `updater.pass` and `p12.pass` sit beside the
   keys, a copy of the folder is a copy of everything.
   ```bash
   scripts/signing.sh to-keychain
   ```
   It stores each password in the login Keychain, reads it back to be sure, and only then offers
   to delete the file. Say no to deleting until step 2 is done. The release and install scripts
   look in the Keychain first and fall back to the files.

2. **Make an encrypted backup and put it somewhere that is not this Mac.**
   ```bash
   scripts/signing.sh backup
   ```
   It asks for a passphrase and writes `~/Documents/MyDay-signing-<date>.dmg`: an AES-256 disk
   image holding the whole folder, both passwords and this guide. Put the file in two places (a
   password manager's document storage and an external drive are good ones) and the passphrase in
   the password manager. `scripts/signing.sh check-backup <file>` confirms a copy still opens.
   Make a new backup whenever a key changes; the release script warns when one is due.

3. **Protect the releases repo.** An update needs two things to be forged: the updater key and
   write access to `myday-releases`. Keep two-factor sign-in on the GitHub account, and do not
   leave a personal access token with write access to that repo lying in a file.

### Restoring on a new Mac

Open the backup image, copy its folder to `~/.myday-signing`, run `scripts/signing.sh to-keychain`
if the `.pass` files are in it, or add the two passwords from `PASSWORDS.txt` to the login
Keychain as `myday-updater-key-password` and `myday-signing-keychain-password` (account: your user
name). Then `scripts/signing.sh status` should show every line as present.

## Going public: Developer ID and notarization

The self-signed identity is fine for testers who were told to click Open Anyway. A public
download should open without a warning, which takes Apple's Developer ID and notarization. It
also removes the single-copy risk for code signing: Apple can issue the certificate again, and
macOS treats a renewed Developer ID from the same team as the same app.

One time, with a paid Apple Developer membership:

1. In Xcode › Settings › Accounts › Manage Certificates, add a **Developer ID Application**
   certificate. Its private key lands in the login keychain.
2. Store notarization credentials. The App Store Connect API key that uploads the iPhone app to
   TestFlight (`~/.appstoreconnect/private_keys/AuthKey_<id>.p8`, ids in `~/.appstoreconnect/env`)
   does this too:
   ```bash
   source ~/.appstoreconnect/env
   xcrun notarytool store-credentials myday-notary --key ~/.appstoreconnect/private_keys/AuthKey_$ASC_KEY_ID.p8 \
     --key-id "$ASC_KEY_ID" --issuer "$ASC_ISSUER_ID"
   ```
   Without that key, an app-specific password from account.apple.com works the same:
   `xcrun notarytool store-credentials myday-notary --apple-id <your Apple ID> --team-id <team id>`
3. Switch releases over:
   ```bash
   scripts/signing.sh use developer-id
   ```

From then on `npm run release` signs with the Developer ID, sends the app and the disk image to
Apple, waits, and attaches the ticket. Two things to know before switching:

- The first release signed this way is a different app to macOS than the self-signed ones.
  Every tester is asked for Accessibility, Screen Recording and Full Disk Access once more. Do
  it once, at launch, and say so in the release notes.
- The updater key does not change. Installed copies still update on their own.

This path in `scripts/release.sh` has not run yet, since there is no Developer ID on the
maintainer's Mac. It stops before publishing if any step fails. Expect to adjust it on the first
real run.

`scripts/signing.sh use self` goes back to the self-signed identity.

## Replacing the updater key

Needed if the key may have been copied, or to move to a new one on purpose. Installed copies
trust the public key inside them, so the change takes one bridge release:

1. Make the new key beside the old one, with a new password:
   `npx tauri signer generate -w ~/.myday-signing/updater-new.key`
2. Put the new public key (`updater-new.key.pub`) in `src-tauri/tauri.conf.json` as
   `plugins.updater.pubkey`.
3. Publish one bridge release that carries the new public key but is signed with the OLD key.
   `release.sh` signs with `updater.key` and checks the config against `updater.key.pub`, so for
   this one run keep `updater.key` as it is, move `updater.key.pub` to `updater-old.key.pub`, and
   copy `updater-new.key.pub` to `updater.key.pub`.
4. Every copy that installs the bridge release now trusts the new key. Move `updater.key` to
   `updater-old.key`, move `updater-new.key` to `updater.key`, store the new password in the login
   Keychain as `myday-updater-key-password`, and make a new backup.
5. Later releases are signed with the new key. A copy that never installed the bridge release
   cannot update past it and has to be reinstalled from the disk image, so leave the bridge
   release as the latest for a couple of weeks before publishing the next one.

This has not been needed yet, so it has not been run: go through it on a test copy first.

If the key was copied by someone else, do this the same day, and change the GitHub password and
tokens first: the feed is the other half of what they would need.

## What never goes in the repo

The signing folder, any `.pass`, `.key`, `.p12`, `.pem` or keychain file, and backups. The public
updater key and the release scripts are the only signing material that belongs here.
