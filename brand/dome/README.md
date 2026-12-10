# MyDay brand: the Dome (Nov 23 2026)

- Logo: the Dome, a solid dome with two slots cut from the bottom (reads as a lowercase m and a sunrise). NOT a clock or ring.
- Brand orange #FF6A1A. Orange is an accent; lead with dark (#0E0E10 / #17171A), never big orange fills.
- Type: Bricolage Grotesque ExtraBold (800), tight tracking (-0.045em). Wordmark = orange Dome + "MyDay".
- Category colors: Work #2F5BFF, Sleep #3E2F9E, Play #FFB020, People #F0408C, Move #16B26A, Away #8E95A3.
- Menu bar: menubar/dome-menubar-template.svg (black, real cut-outs, template image). Color option uses the orange version. Static, it does not fill through the day.
- App icon: icon/icon-mac-1024 (macOS squircle with shadow, 824px body), icon-mac-dark-1024 (dark variant), icon-ios-1024 (full bleed).
- Characters: cast-pebble/ and cast-dome-eyes/ (one of them ships; pick pending).

## In the app

- `src/md/ui.tsx`: `DOME_PATH`, `DOME_VIEWBOX`, `BRAND_ORANGE`, and `MydayMark` (the orange Dome; `animate` rises and fades in).
- `src-tauri/src/menubar.rs`: the menu bar icon (template or orange), static.
- `src-tauri/icons/`: app icons generated from `icon/icon-mac-1024.png` (`npx tauri icon`); `icons/ios/` from `icon/icon-ios-1024.png`, flattened to no alpha, copied into the Xcode AppIcon set by `scripts/ios-setup.sh`. `icons/tray.png` is `menubar/dome-menubar-template@2x.png`.
