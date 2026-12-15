#!/usr/bin/env bash
# Builds MyDay for this Mac, signs it and installs it to /Applications/MyDay.app.
# Signing, first match wins:
#   1. a Developer ID in the keychain;
#   2. a self-signed identity in $MYDAY_SIGNING_DIR (default ~/.myday-signing, or the older
#      ~/.uptime-signing on the maintainer's Mac), so macOS keeps permissions across rebuilds;
#   3. ad hoc. Fine for building it yourself; macOS may ask for Accessibility again after a rebuild.
#
#   scripts/install-mac.sh            build, sign, install, launch
#   scripts/install-mac.sh --no-open  same, without launching
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=scripts/lib-signing.sh
source "$ROOT/scripts/lib-signing.sh"
SIGN="$(signing_dir)"
export PATH="$HOME/.cargo/bin:$PATH"
cd "$ROOT"
step() { printf '\n== %s\n' "$*"; }

step "Test"
(cd crates/myday-core && cargo test --quiet 2>&1 | grep -E "test result|FAILED|panicked" || true)
(cd src-tauri && cargo test --quiet 2>&1 | grep -E "test result|FAILED|panicked" || true)

step "Build"
# Old copies of each crate go first, so the build folder stays a few GB.
bash scripts/prune-builds.sh || true
# Only the Mac that holds the updater key builds copies that update themselves from the release
# feed. Everywhere else a build stays as built: an update from the feed would replace it with a
# copy signed by someone else, and macOS would ask for every permission again.
if [[ -f "$SIGN/updater.key" ]]; then
  export MYDAY_OFFICIAL_BUILD=1
fi
npx tauri build --bundles app >/dev/null
APP="src-tauri/target/release/bundle/macos/MyDay.app"
test -d "$APP"

step "Sign"
DEVID=$(security find-identity -v -p codesigning 2>/dev/null | awk -F'"' '/Developer ID Application/ { print $2; exit }')
KC=()
if [[ -n "$DEVID" ]]; then
  ID="$DEVID"
  echo "  Developer ID: $ID"
elif KC_FILE=$(ls "$SIGN"/*-signing.keychain-db 2>/dev/null | head -1) && [[ -n "$KC_FILE" ]] && KC_PW=$(signing_password "$KEYCHAIN_PW_ITEM" "$SIGN/p12.pass"); then
  security unlock-keychain -p "$KC_PW" "$KC_FILE"
  ID=$(security find-identity -p codesigning "$KC_FILE" | awk '/Local Signing/ { print $2; exit }')
  KC=(--keychain "$KC_FILE")
  echo "  self-signed ($SIGN)"
else
  ID="-"
  echo "  ad hoc (no Developer ID or signing folder; see README, Build it yourself)"
fi
# Helpers first, then the app.
for bin in "$APP"/Contents/MacOS/myday-ocr; do
  [[ -f "$bin" ]] && codesign --force --options runtime ${KC[@]+"${KC[@]}"} -s "$ID" "$bin" 2>&1 | grep -v "replacing existing signature" || true
done
codesign --force --deep --options runtime ${KC[@]+"${KC[@]}"} -s "$ID" "$APP" 2>&1 | grep -v "replacing existing signature" || true
codesign --verify --deep --strict "$APP"

step "Install"
if pgrep -x myday >/dev/null; then
  osascript -e 'tell application id "com.pedanticdesign.myday" to quit' >/dev/null 2>&1 || pkill -x myday || true
  sleep 2
fi
# The app was Myday.app before the MyDay rename. On a case-insensitive volume that is the same
# folder, so remove it by its old name first and copy under a temporary name, then move into place:
# the folder ends up spelled MyDay.app.
rm -rf /Applications/Myday.app /Applications/MyDay.app /Applications/.MyDay-install.app
cp -R "$APP" /Applications/.MyDay-install.app
mv /Applications/.MyDay-install.app /Applications/MyDay.app
echo "  /Applications/MyDay.app ($(defaults read /Applications/MyDay.app/Contents/Info.plist CFBundleShortVersionString))"

if [[ "${1:-}" != "--no-open" ]]; then
  open /Applications/MyDay.app
fi
