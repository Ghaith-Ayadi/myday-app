#!/usr/bin/env bash
# One build folder for every checkout of MyDay on this computer. Each checkout (worktree) otherwise
# grows its own src-tauri/target, several GB each. This links this checkout's build folder to a
# shared one, so a second checkout reuses what the first one built.
#
#   scripts/share-target.sh            link this checkout to the shared build folder
#   scripts/share-target.sh --status   say what this checkout uses, and how big it is
#
# The shared folder is $MYDAY_TARGET_DIR, or ~/Library/Caches/myday-target. The first checkout
# that runs this gives its own build folder to be the shared one, so nothing is rebuilt.
# Two checkouts building at the same moment wait for each other, and a release build should be
# made from one checkout at a time (the finished app lands in the shared folder too).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SHARED="${MYDAY_TARGET_DIR:-$HOME/Library/Caches/myday-target}"
T="$ROOT/src-tauri/target"

size() { du -sh "$1" 2>/dev/null | cut -f1; }

if [[ "${1:-}" == "--status" ]]; then
  if [[ -L "$T" ]]; then
    echo "shared: $T -> $(readlink "$T") ($(size "$T/"))"
  elif [[ -d "$T" ]]; then
    echo "its own: $T ($(size "$T"))"
  else
    echo "none yet: $T"
  fi
  exit 0
fi

if [[ -L "$T" ]]; then
  echo "Already linked: $T -> $(readlink "$T")"
  exit 0
fi
if [[ -d "$T" ]]; then
  if [[ -e "$SHARED" ]]; then
    echo "This checkout has its own build folder ($(size "$T")) and a shared one exists at $SHARED." >&2
    echo "Delete this checkout's folder, then run this again:  rm -rf \"$T\"" >&2
    exit 1
  fi
  mkdir -p "$(dirname "$SHARED")"
  mv "$T" "$SHARED"
  echo "This checkout's build folder is now the shared one: $SHARED ($(size "$SHARED"))"
else
  mkdir -p "$SHARED"
fi
ln -s "$SHARED" "$T"
echo "Linked: $T -> $SHARED"
