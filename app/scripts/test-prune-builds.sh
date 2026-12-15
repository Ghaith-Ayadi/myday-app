#!/usr/bin/env bash
# Checks scripts/prune-builds.sh against a made-up build folder in both Cargo layouts.
#   bash scripts/test-prune-builds.sh
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
T="$(mktemp -d)/target"
trap 'rm -rf "$(dirname "$T")"' EXIT
fail=0
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }
# age <minutes> <path>: make a folder that was last touched that many minutes ago.
age() { mkdir -p "$2"; touch -t "$(date -v-"$1"M +%Y%m%d%H%M.%S)" "$2"; }
count() { find "$1" -mindepth 1 -maxdepth 1 | wc -l | tr -d ' '; }

mkdir -p "$T/debug" && touch "$T/CACHEDIR.TAG"
N="$T/debug/build"
# A folder per crate: five copies of "tauri", five of "tauri-utils", two of "objc2-user-notifications".
for i in 1 2 3 4 5; do
  age $((i * 100)) "$N/tauri/000000000000000$i"
  age $((i * 100)) "$N/tauri-utils/000000000000000$i"
done
age 100 "$N/objc2-user-notifications/aaaaaaaaaaaaaaa1"
age 200 "$N/objc2-user-notifications/aaaaaaaaaaaaaaa2"
# An old copy that a recent build wrote into counts as recent.
age 900 "$N/serde/0000000000000009"; age 1 "$N/serde/0000000000000009/out"
for i in 1 2 3; do age $((i * 100)) "$N/serde/000000000000000$i"; done
# Four old copies and one made a minute ago: the fresh one is never deleted, whatever its rank.
for i in 1 2 3 4; do age $((i * 100)) "$N/fresh/000000000000000$i"; done
# The older layout, in another profile.
O="$T/aarch64-apple-ios/release"
for i in 1 2 3 4 5; do
  age $((i * 100)) "$O/build/tauri-00000000000000a$i"
  age $((i * 100)) "$O/build/tauri-utils-00000000000000a$i"
  age $((i * 100)) "$O/.fingerprint/tauri-00000000000000a$i"
  age $((i * 100)) "$O/incremental/myday_lib-0abcdefghijk$i"
  mkdir -p "$O/deps"
  for ext in rlib rmeta d; do
    f="$O/deps/libtauri-00000000000000a$i.$ext"; touch -t "$(date -v-$((i * 100))M +%Y%m%d%H%M.%S)" "$f"
  done
  f="$O/deps/libtauri_utils-00000000000000a$i.rlib"; touch -t "$(date -v-$((i * 100))M +%Y%m%d%H%M.%S)" "$f"
done

PRUNE_KEEP=3 bash "$HERE/prune-builds.sh" --dry-run "$T" >/dev/null
check "a dry run deletes nothing" '[ "$(count "$N/tauri")" = 5 ]'

PRUNE_KEEP=3 bash "$HERE/prune-builds.sh" "$T" >/dev/null
check "a folder per crate: three copies of tauri are kept" '[ "$(count "$N/tauri")" = 3 ]'
check "the newest three, not any three" '[ -d "$N/tauri/0000000000000001" ] && [ -d "$N/tauri/0000000000000003" ] && [ ! -d "$N/tauri/0000000000000004" ]'
check "a crate with a hyphen in its name is pruned too" '[ "$(count "$N/tauri-utils")" = 3 ]'
check "a crate with fewer than three copies is left alone" '[ "$(count "$N/objc2-user-notifications")" = 2 ]'
check "an old copy a build just wrote into is kept" '[ -d "$N/serde/0000000000000009" ] && [ ! -d "$N/serde/0000000000000003" ]'
check "older layout: tauri keeps three" '[ "$(ls -d "$O"/build/tauri-0* | wc -l | tr -d " ")" = 3 ]'
check "older layout: tauri-utils keeps three of its own" '[ "$(ls -d "$O"/build/tauri-utils-* | wc -l | tr -d " ")" = 3 ]'
check "fingerprints keep three" '[ "$(count "$O/.fingerprint")" = 3 ]'
check "incremental keeps three" '[ "$(count "$O/incremental")" = 3 ]'
check "deps keeps the files of three copies of tauri" '[ "$(ls "$O"/deps/libtauri-* | wc -l | tr -d " ")" = 9 ]'
check "deps keeps three of tauri_utils" '[ "$(ls "$O"/deps/libtauri_utils-* | wc -l | tr -d " ")" = 3 ]'

for i in 6 7 8 9; do age 1 "$N/fresh/000000000000001$i"; done
PRUNE_KEEP=3 bash "$HERE/prune-builds.sh" "$T" >/dev/null
check "copies touched in the last 20 minutes are never deleted" '[ "$(ls -d "$N"/fresh/00000000000000?? | grep -c 1.$)" = 4 ]'
check "the old ones beside them are" '[ ! -d "$N/fresh/0000000000000001" ]'

mkdir -p "$(dirname "$T")/notes/debug-notes"
out="$(bash "$HERE/prune-builds.sh" "$(dirname "$T")/notes" 2>&1 || true)"
check "a folder that is not a build folder is left alone" '[[ "$out" == *"left alone"* ]]'
exit $fail
