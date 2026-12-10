#!/usr/bin/env bash
# Cross-builds the unsigned Windows installer from Linux (no Windows machine, no GitHub minutes).
#   bash scripts/build-windows.sh 1.1.0
# Needs: rustup target x86_64-pc-windows-gnu, mingw-w64 (x86_64-w64-mingw32-gcc), nsis (makensis),
# and on the build machine libayatana-appindicator3-dev (the Tauri CLI checks for it on Linux hosts).
# The GNU linker can't export the cdylib's symbols (the cdylib is only for mobile), so the lib is
# built as rlib for this build only; Cargo.toml is restored afterwards.
set -euo pipefail
VERSION="${1:-1.1.0}"
cd "$(dirname "$0")/.."
cp src-tauri/Cargo.toml /tmp/myday-Cargo.toml.bak
trap 'cp /tmp/myday-Cargo.toml.bak src-tauri/Cargo.toml' EXIT
sed -i 's/crate-type = \["staticlib", "cdylib", "rlib"\]/crate-type = ["rlib"]/' src-tauri/Cargo.toml
npx tauri build --target x86_64-pc-windows-gnu --bundles nsis --config "{\"version\":\"$VERSION\"}"
ls -la src-tauri/target/x86_64-pc-windows-gnu/release/bundle/nsis/
