#!/usr/bin/env bash
# Sets up and builds the Myday iPhone app. Needs full Xcode (App Store), signed in with an Apple ID
# (Xcode > Settings > Accounts). Run once after installing Xcode:
#
#   scripts/ios-setup.sh                 # init the Xcode project, build for a connected iPhone
#   TEAM=ABCDE12345 scripts/ios-setup.sh # a specific team (paid or personal)
#   scripts/ios-setup.sh testflight      # archive and upload to TestFlight (paid team + App Store Connect API key)
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
export PATH="$HOME/.cargo/bin:$PATH"

# Use the full Xcode even when xcode-select points at the Command Line Tools.
[[ -d /Applications/Xcode.app ]] && export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
xcodebuild -version >/dev/null 2>&1 || { echo "Install Xcode from the App Store first, then: sudo xcode-select -s /Applications/Xcode.app" >&2; exit 1; }
rustup target add aarch64-apple-ios aarch64-apple-ios-sim >/dev/null

TEAM="${TEAM:-$(defaults read com.apple.dt.Xcode IDEProvisioningTeamByIdentifier 2>/dev/null | grep -Eo 'teamID = [A-Z0-9]{10}' | head -1 | awk '{print $3}' || true)}"
if [[ -z "$TEAM" ]]; then
  echo "No signing team found. Open Xcode > Settings > Accounts and add your Apple ID, then rerun." >&2
  exit 1
fi
export APPLE_DEVELOPMENT_TEAM="$TEAM"

if [[ ! -d src-tauri/gen/apple ]]; then
  npx tauri ios init
fi
# The app icon (the Dome, full bleed, no alpha): src-tauri/gen/ is not in git, so copy it in.
ICONSET=src-tauri/gen/apple/Assets.xcassets/AppIcon.appiconset
if [[ -d "$ICONSET" ]]; then
  cp src-tauri/icons/ios/*.png "$ICONSET"/
fi
# Health entitlement and Info.plist keys (Tauri merges Info.ios.plist on build).
ENT=$(ls src-tauri/gen/apple/*_iOS/*.entitlements 2>/dev/null | head -1 || true)
if [[ -n "$ENT" ]]; then
  cp src-tauri/Myday_iOS.entitlements "$ENT"
fi

# The xcodebuild path below skips Tauri's Info.ios.plist merge. Set every key from it, replacing
# an older value: a plain merge keeps the old one, so a reworded permission text never arrived.
INFO=src-tauri/gen/apple/myday_iOS/Info.plist
if [[ -f "$INFO" ]]; then
  python3 - "$INFO" src-tauri/Info.ios.plist <<'PY'
import plistlib, sys
with open(sys.argv[1], "rb") as f:
    info = plistlib.load(f)
with open(sys.argv[2], "rb") as f:
    ours = plistlib.load(f)
info.update(ours)
with open(sys.argv[1], "wb") as f:
    plistlib.dump(info, f)
PY
fi

# Built without `tauri ios build`, which insists on the simulator platform download: the Rust side
# is a static library, Xcode links and signs it.
build_rust() {
  npm run build >/dev/null
  bash scripts/prune-builds.sh || true
  (cd src-tauri && cargo rustc --target aarch64-apple-ios --lib --release --features tauri/custom-protocol --crate-type staticlib)
  mkdir -p src-tauri/gen/apple/Externals/arm64/release
  cp src-tauri/target/aarch64-apple-ios/release/libmyday_lib.a src-tauri/gen/apple/Externals/arm64/release/libapp.a
  sed -i '' -E 's/shellScript = "npm run -- tauri ios xcode-script.*";$/shellScript = "true\\n";/' src-tauri/gen/apple/myday.xcodeproj/project.pbxproj
}

case "${1:-device}" in
  device)
    build_rust
    # A phone over Wi-Fi shows as "available (paired)", not "connected"; DEVICE=<udid> picks one.
    DEVICE="${DEVICE:-$(xcrun devicectl list devices 2>/dev/null | grep -E 'connected|available \(paired\)' | grep physical | grep -Eo '[0-9A-F]{8}-[0-9A-F]{16}|[0-9A-F-]{36}' | head -1)}"
    [[ -n "$DEVICE" ]] || { echo "Connect the iPhone (Developer Mode on) and rerun." >&2; exit 1; }
    (cd src-tauri/gen/apple && xcodebuild -project myday.xcodeproj -scheme myday_iOS -configuration release \
      -destination "id=$DEVICE" -allowProvisioningUpdates -allowProvisioningDeviceRegistration \
      DEVELOPMENT_TEAM="$TEAM" CODE_SIGN_STYLE=Automatic -derivedDataPath build/dd build | tail -3)
    xcrun devicectl device install app --device "$DEVICE" src-tauri/gen/apple/build/dd/Build/Products/release-iphoneos/Myday.app
    echo "Installed. First time: Settings > General > VPN & Device Management > trust the developer."
    ;;
  testflight)
    # Archive, sign for App Store Connect and upload, all with one App Store Connect API key, so
    # neither Xcode's account nor a hand-made provisioning profile is needed. The key lives outside
    # the repo: ~/.appstoreconnect/private_keys/AuthKey_<id>.p8, with its ids in ~/.appstoreconnect/env
    # (ASC_KEY_ID=..., ASC_ISSUER_ID=...).
    [[ -f "$HOME/.appstoreconnect/env" ]] && source "$HOME/.appstoreconnect/env"
    : "${ASC_KEY_ID:?set ASC_KEY_ID and ASC_ISSUER_ID (or put them in ~/.appstoreconnect/env)}"
    : "${ASC_ISSUER_ID:?set ASC_ISSUER_ID}"
    KEY="$HOME/.appstoreconnect/private_keys/AuthKey_$ASC_KEY_ID.p8"
    [[ -f "$KEY" ]] || { echo "No $KEY" >&2; exit 1; }
    AUTH=(-allowProvisioningUpdates -authenticationKeyPath "$KEY" -authenticationKeyID "$ASC_KEY_ID" -authenticationKeyIssuerID "$ASC_ISSUER_ID")
    build_rust
    # The version testers see is the app's; the build number only has to grow with each upload.
    VERSION=$(node -e 'console.log(require("./src-tauri/tauri.conf.json").version)')
    BUILD="${BUILD:-$(date +%Y%m%d%H%M)}"
    /usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $VERSION" -c "Set :CFBundleVersion $BUILD" "$INFO"
    OUT=src-tauri/gen/apple/build/testflight
    rm -rf "$OUT" && mkdir -p "$OUT"
    cat > "$OUT/ExportOptions.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>method</key><string>app-store-connect</string>
  <key>destination</key><string>upload</string>
  <key>teamID</key><string>$TEAM</string>
  <key>signingStyle</key><string>automatic</string>
  <key>manageAppVersionAndBuildNumber</key><false/>
</dict></plist>
PLIST
    (cd src-tauri/gen/apple && xcodebuild -project myday.xcodeproj -scheme myday_iOS -configuration release \
      -destination 'generic/platform=iOS' -archivePath build/testflight/MyDay.xcarchive \
      DEVELOPMENT_TEAM="$TEAM" CODE_SIGN_STYLE=Automatic "${AUTH[@]}" archive | tail -3)
    (cd src-tauri/gen/apple && xcodebuild -exportArchive -archivePath build/testflight/MyDay.xcarchive \
      -exportOptionsPlist build/testflight/ExportOptions.plist -exportPath build/testflight/export "${AUTH[@]}" | tail -5)
    echo "Uploaded $VERSION ($BUILD). It shows in TestFlight after Apple processes it (10 to 30 minutes)."
    ;;
esac
