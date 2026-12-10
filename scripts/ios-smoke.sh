#!/usr/bin/env bash
# Smoke test for the iPhone app in the simulator: build, install, launch, wait, screenshot, and
# fail on any error the web view reported (forwarded as "[myday-ui error]" lines).
#
#   scripts/ios-smoke.sh ["iPhone 18 Pro"]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SIM="${1:-iPhone 18 Pro}"
OUT="${SMOKE_OUT:-$ROOT/release/ios-smoke}"
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
export PATH="$HOME/.cargo/bin:$PATH"
cd "$ROOT"
mkdir -p "$OUT"

npm run build >/dev/null
(cd src-tauri && cargo rustc --target aarch64-apple-ios-sim --lib --release --features tauri/custom-protocol --crate-type staticlib)
mkdir -p src-tauri/gen/apple/Externals/arm64/release
cp src-tauri/target/aarch64-apple-ios-sim/release/libmyday_lib.a src-tauri/gen/apple/Externals/arm64/release/libapp.a
(cd src-tauri/gen/apple && xcodebuild -project myday.xcodeproj -scheme myday_iOS -configuration release \
  -destination "platform=iOS Simulator,name=$SIM" -derivedDataPath build/sim CODE_SIGNING_ALLOWED=NO build | tail -1)

UDID=$(xcrun simctl list devices available | grep -F "$SIM (" | head -1 | grep -Eo '[0-9A-F-]{36}')
xcrun simctl boot "$UDID" 2>/dev/null || true
xcrun simctl bootstatus "$UDID" -b >/dev/null
xcrun simctl install "$UDID" src-tauri/gen/apple/build/sim/Build/Products/release-iphonesimulator/Myday.app
xcrun simctl terminate "$UDID" com.pedanticdesign.myday 2>/dev/null || true
xcrun simctl launch --console-pty "$UDID" com.pedanticdesign.myday > "$OUT/console.log" 2>&1 &
LAUNCH=$!
sleep 15
xcrun simctl io "$UDID" screenshot "$OUT/today.png" >/dev/null
kill "$LAUNCH" 2>/dev/null || true

if grep -q "\[myday-ui error\]" "$OUT/console.log"; then
  grep "\[myday-ui" "$OUT/console.log"
  echo "FAIL: the web view reported errors (screenshot: $OUT/today.png)" >&2
  exit 1
fi
if ! pgrep -f "com.pedanticdesign.myday" >/dev/null && ! xcrun simctl spawn "$UDID" launchctl list | grep -q pedanticdesign.myday; then
  echo "FAIL: the app is not running" >&2
  exit 1
fi
echo "OK: launched, no web view errors. Screenshot: $OUT/today.png"
