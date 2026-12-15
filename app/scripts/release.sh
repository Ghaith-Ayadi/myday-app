#!/usr/bin/env bash
# Builds, signs and publishes a MyDay release for testers. Installed copies check the feed a minute
# after launch and every 6 hours, back up their database, then update themselves.
#
#   npm run release -- 1.0.1 "What changed"
#
# What's new: write the version's notes in src/whatsnew/notes/next.json while you work (points in order
# of how notable they are, image in src/whatsnew/media). The release renames it to <version>.json, so
# the app shows the card, the menu bar dot and the window after updating, and uses it as the release
# notes when no notes are given on the command line.
#
# Publishes to the public, release-only repo Ghaith-Ayadi/myday-releases (the code repo stays
# private). The feed testers read is
#   https://github.com/Ghaith-Ayadi/myday-releases/releases/latest/download/latest.json
#
# Needs, outside the repo (never commit these; docs/signing.md explains each and how to back it up):
#   ~/.uptime-signing/uptime-signing.keychain-db   code signing identity "Uptime Local Signing".
#       Every release MUST be signed with the same identity, or macOS asks testers to grant Screen
#       Recording, Accessibility and Full Disk Access again. `scripts/signing.sh use developer-id`
#       switches to Apple's Developer ID with notarization, once, on purpose.
#   ~/.uptime-signing/updater.key                  Tauri updater key; its public half is
#       plugins.updater.pubkey in src-tauri/tauri.conf.json. Lose it and installed copies can never
#       update again (they would need a manual reinstall).
#   The passwords of both: in the login Keychain (`scripts/signing.sh to-keychain`), or the older
#       p12.pass and updater.pass files beside them.
#   gh, signed in with push access to Ghaith-Ayadi/myday-releases.
set -euo pipefail

VERSION="${1:?usage: npm run release -- <version> [notes]}"
NOTES="${2:-}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=scripts/lib-signing.sh
source "$ROOT/scripts/lib-signing.sh"
SIGN="${UPTIME_SIGNING_DIR:-$HOME/.uptime-signing}"
[[ -d "$SIGN" ]] || SIGN="$(signing_dir)"
REPO="${MYDAY_RELEASES_REPO:-Ghaith-Ayadi/myday-releases}"
BASE="https://github.com/$REPO/releases"
export PATH="$HOME/.cargo/bin:$PATH"
cd "$ROOT"

step() { printf '\n== %s\n' "$*"; }
die() { echo "$*" >&2; exit 1; }

[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "Version must look like 1.2.3"
[[ -z "$(git status --porcelain)" ]] || die "Commit or stash your changes first: a release is built from a clean tree."
[[ -f "$SIGN/updater.key" ]] || die "Missing $SIGN/updater.key"
UPDATER_PW=$(signing_password "$UPDATER_PW_ITEM" "$SIGN/updater.pass") || die "No password for the updater key: not in the login Keychain ($UPDATER_PW_ITEM) and no $SIGN/updater.pass"
IDENTITY="$(signing_identity_choice)"
if [[ "$IDENTITY" == "developer-id" ]]; then
  DEVID="$(developer_id_name)"
  [[ -n "$DEVID" ]] || die "Releases are set to Developer ID ($SIGN/identity), but no 'Developer ID Application' identity is in the keychain"
  xcrun notarytool history --keychain-profile "$(notary_profile)" >/dev/null 2>&1 || die "No notarytool profile '$(notary_profile)' (see docs/signing.md, Going public)"
else
  KC=$(ls "$SIGN"/*-signing.keychain-db 2>/dev/null | head -1 || true)
  [[ -n "$KC" && -f "$KC" ]] || die "Missing the signing keychain in $SIGN"
  KC_PW=$(signing_password "$KEYCHAIN_PW_ITEM" "$SIGN/p12.pass") || die "No password for the signing keychain: not in the login Keychain ($KEYCHAIN_PW_ITEM) and no $SIGN/p12.pass"
fi
signing_backup_warning
# A signing change (local identity to Developer ID, or a new certificate) makes macOS stop trusting
# installed copies: System Settings keeps MyDay switched on, but Accessibility, Screen Recording and
# Full Disk Access are refused until MyDay is removed and added back (Dec 6 2026: a day of Claude
# time went Unsorted). Say so whenever this release is signed differently from the last one.
LAST_IDENTITY="$(cat "$SIGN/last-release-identity" 2>/dev/null || true)"
if [[ -n "$LAST_IDENTITY" && "$LAST_IDENTITY" != "$IDENTITY" ]] || [[ -z "$LAST_IDENTITY" && "$IDENTITY" == "developer-id" ]]; then
  echo "  WARNING: signed with '$IDENTITY' (last release: '${LAST_IDENTITY:-unknown}'). The first install of this version needs Screen Recording, Accessibility and Full Disk Access granted again: in System Settings remove MyDay with minus and add it back with plus. Say so in the What's new notes." >&2
fi
gh auth status >/dev/null 2>&1 || die "Sign in to gh first: gh auth login"
gh repo view "$REPO" >/dev/null 2>&1 || die "Can't reach $REPO. Create it on GitHub (public, empty) first."

# The key in the app must be the key we sign with, or every tester's update fails verification.
if [[ -f "$SIGN/updater.key.pub" ]]; then
  WANT=$(tr -d '\n' < "$SIGN/updater.key.pub")
  HAVE=$(node -e 'console.log(require("./src-tauri/tauri.conf.json").plugins.updater.pubkey)')
  [[ "$WANT" == "$HAVE" ]] || die "plugins.updater.pubkey in tauri.conf.json is not $SIGN/updater.key.pub"
fi

LIVE=$(curl -fsSL "$BASE/latest/download/latest.json" 2>/dev/null | node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>{try{console.log(JSON.parse(s).version)}catch{console.log("")}})' || true)
if [[ -n "$LIVE" ]] && ! node -e "const [a,b]=['$VERSION','$LIVE'].map(v=>v.split('.').map(Number));process.exit((a[0]-b[0]||a[1]-b[1]||a[2]-b[2])>0?0:1)"; then
  die "Version $VERSION is not newer than the live $LIVE"
fi

# What's new: the notes written during the cycle (src/whatsnew/notes/next.json) become this version's,
# so the app shows them after the update; they are also the release notes when none are given.
WN="src/whatsnew/notes"
if [[ -f "$WN/next.json" ]]; then
  [[ ! -f "$WN/$VERSION.json" ]] || die "Both $WN/next.json and $WN/$VERSION.json exist: keep one"
  git mv "$WN/next.json" "$WN/$VERSION.json"
  # The release date, for Settings › Changelog and the changelog on trymyday.com.
  node -e '
    const fs = require("fs");
    const f = process.argv[1];
    const n = JSON.parse(fs.readFileSync(f, "utf8"));
    if (!n.date) fs.writeFileSync(f, JSON.stringify({ date: new Date().toISOString().slice(0, 10), ...n }, null, 2) + "\n");' "$WN/$VERSION.json"
fi
if [[ -f "$WN/$VERSION.json" ]]; then
  node -e '
    const fs = require("fs");
    const [file, media] = process.argv.slice(1);
    const n = JSON.parse(fs.readFileSync(file, "utf8"));
    const bad = (m) => { console.error(`${file}: ${m}`); process.exit(1); };
    if (!Array.isArray(n.points) || !n.points.length) bad("no points");
    n.points.forEach((p, i) => {
      for (const k of ["short", "title", "body"]) if (!p[k]) bad(`point ${i + 1} has no ${k}`);
      if (!["new", "better", "fixed"].includes(p.kind)) bad(`point ${i + 1}: kind is new, better or fixed`);
      if (p.cta && (!p.cta.label || !["find-projects", "backfill", "connect-mcp"].includes(p.cta.action))) bad(`point ${i + 1}: cta needs a label and an action (find-projects, backfill or connect-mcp)`);
    });
    if (n.image && !fs.existsSync(`${media}/${n.image}`)) bad(`no image ${media}/${n.image}`);' "$WN/$VERSION.json" "src/whatsnew/media" || die "Fix the What's new notes first"
  if [[ -z "$NOTES" ]]; then
    NOTES=$(node -e '
      const n = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"));
      const kind = { new: "New", better: "Better", fixed: "Fixed" };
      console.log(n.points.map((p) => `- **${p.title}** (${kind[p.kind]}). ${p.body}`).join("\n"));' "$WN/$VERSION.json")
  fi
else
  echo "  No What's new notes ($WN/next.json): this update shows no card or dot."
fi

step "Version $VERSION (live: ${LIVE:-none})"
node -e '
  const fs = require("fs");
  for (const f of ["package.json", "src-tauri/tauri.conf.json"]) {
    const j = JSON.parse(fs.readFileSync(f, "utf8"));
    j.version = process.argv[1];
    fs.writeFileSync(f, JSON.stringify(j, null, 2) + "\n");
  }' "$VERSION"
sed -i '' -E "s/^version = \"[0-9.]+\"/version = \"$VERSION\"/" src-tauri/Cargo.toml

step "Dependencies"
# Known vulnerabilities in what MyDay is built from. It reports and goes on: a release is not held
# up by an advisory published this morning, but it should not go out without anyone having seen it.
bash scripts/audit-deps.sh || true

step "Test"
(cd crates/myday-core && cargo test --quiet >/dev/null 2>&1) || die "myday-core tests failed"
(cd src-tauri && cargo test --quiet >/dev/null 2>&1) || die "app tests failed"

step "Build"
# Old copies of each crate go first, so the build folder stays a few GB.
bash scripts/prune-builds.sh || true
# An official build: the only kind that updates itself from the release feed. A copy built from
# source without this stays as built (see src-tauri/src/updates.rs).
export MYDAY_OFFICIAL_BUILD=1
npx tauri build --bundles app >/dev/null
APP="src-tauri/target/release/bundle/macos/MyDay.app"
[[ -d "$APP" ]] || die "No $APP"
# A release that cannot update itself would strand every tester on it: check before anything is signed.
"$APP/Contents/MacOS/myday" --build-info | grep -q '"official":true' || die "The build does not have updates switched on (MYDAY_OFFICIAL_BUILD did not reach it). Not releasing."

step "Sign ($IDENTITY)"
OUT="release/$VERSION"
rm -rf "$OUT" && mkdir -p "$OUT"
if [[ "$IDENTITY" == "developer-id" ]]; then
  for bin in "$APP"/Contents/MacOS/myday-ocr; do
    [[ -f "$bin" ]] && { codesign --force --options runtime --timestamp -s "$DEVID" "$bin" 2>&1 | grep -v "replacing existing signature" || true; }
  done
  codesign --force --deep --options runtime --timestamp -s "$DEVID" "$APP" 2>&1 | grep -v "replacing existing signature" || true
  codesign --verify --deep --strict "$APP"
  codesign -d --requirements - "$APP" 2>&1 | grep designated
  # Apple checks the app (a few minutes), then the ticket is attached so it opens with no warning,
  # online or not. The update archive is made after this, from the app with its ticket.
  step "Notarize"
  ditto -c -k --keepParent "$APP" "$OUT/notarize.zip"
  xcrun notarytool submit "$OUT/notarize.zip" --keychain-profile "$(notary_profile)" --wait
  xcrun stapler staple "$APP"
  rm -f "$OUT/notarize.zip"
  spctl --assess --type execute "$APP" || die "macOS would not open this build without a warning"
else
  security unlock-keychain -p "$KC_PW" "$KC"
  HASH=$(security find-identity -p codesigning "$KC" | awk '/Local Signing/ { print $2; exit }')
  [[ -n "$HASH" ]] || die "No 'Local Signing' identity in $KC"
  for bin in "$APP"/Contents/MacOS/myday-ocr; do
    [[ -f "$bin" ]] && { codesign --force --options runtime --keychain "$KC" -s "$HASH" "$bin" 2>&1 | grep -v "replacing existing signature" || true; }
  done
  codesign --force --deep --options runtime --keychain "$KC" -s "$HASH" "$APP" 2>&1 | grep -v "replacing existing signature" || true
  codesign --verify --deep --strict "$APP"
  codesign -d --requirements - "$APP" 2>&1 | grep designated
fi

step "Package"
(cd "$(dirname "$APP")" && COPYFILE_DISABLE=1 tar -czf "$ROOT/$OUT/MyDay.app.tar.gz" MyDay.app)
# The password goes in the environment, not on the command line where other processes can read it.
TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$UPDATER_PW" npx tauri signer sign -f "$SIGN/updater.key" "$OUT/MyDay.app.tar.gz" >/dev/null
[[ -s "$OUT/MyDay.app.tar.gz.sig" ]] || die "The update archive was not signed"
STAGE=$(mktemp -d)
cp -R "$APP" "$STAGE/" && ln -s /Applications "$STAGE/Applications"
hdiutil create -volname MyDay -srcfolder "$STAGE" -ov -format UDZO "$OUT/MyDay-$VERSION.dmg" >/dev/null
if [[ "$IDENTITY" == "developer-id" ]]; then
  codesign --force --timestamp -s "$DEVID" "$OUT/MyDay-$VERSION.dmg"
  xcrun notarytool submit "$OUT/MyDay-$VERSION.dmg" --keychain-profile "$(notary_profile)" --wait
  xcrun stapler staple "$OUT/MyDay-$VERSION.dmg"
fi
node -e '
  const fs = require("fs");
  const [version, notes, base, out] = process.argv.slice(1);
  const feed = {
    version,
    notes,
    pub_date: new Date().toISOString(),
    platforms: {
      "darwin-aarch64": {
        signature: fs.readFileSync(`${out}/MyDay.app.tar.gz.sig`, "utf8").trim(),
        url: `${base}/download/v${version}/MyDay.app.tar.gz`,
      },
    },
  };
  fs.writeFileSync(`${out}/latest.json`, JSON.stringify(feed, null, 2) + "\n");' "$VERSION" "$NOTES" "$BASE" "$OUT"
ls -la "$OUT"

step "Publish"
# Uploaded as a draft, then published in one step: installed copies only see the release once every
# file is in place.
gh release create "v$VERSION" -R "$REPO" --draft --title "MyDay $VERSION" --notes "${NOTES:-MyDay $VERSION}" \
  "$OUT/MyDay.app.tar.gz" "$OUT/MyDay.app.tar.gz.sig" "$OUT/MyDay-$VERSION.dmg" "$OUT/latest.json"
gh release edit "v$VERSION" -R "$REPO" --draft=false --latest

echo "$IDENTITY" > "$SIGN/last-release-identity"

step "Commit version"
git add package.json src-tauri/tauri.conf.json src-tauri/Cargo.toml Cargo.lock 2>/dev/null || true
git add -A "$WN" 2>/dev/null || true
git commit -qm "Release $VERSION" && git tag "v$VERSION" && echo "  committed and tagged v$VERSION (push when ready)"

step "Check"
sleep 3
curl -fsSL "$BASE/latest/download/latest.json" | node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>console.log("  live version:", JSON.parse(s).version))'
echo
echo "Released $VERSION. Installed copies update within 6 hours (or Settings > Updates > Check now)."
