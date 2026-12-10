#!/usr/bin/env bash
# Keeps a Cargo build folder from growing without limit.
#
# Each time a crate's inputs change (code, features, profile, a dependency's version) Cargo writes
# a new copy of it under a new hash and never deletes the old one. This keeps the newest KEEP
# copies of each crate and deletes the rest.
#
#   scripts/prune-builds.sh                 this checkout's src-tauri/target
#   scripts/prune-builds.sh <target>...     the build folders named
#   scripts/prune-builds.sh --dry-run ...   say what would go, delete nothing
#
#   PRUNE_KEEP=3        copies of each crate to keep
#   PRUNE_GRACE_MIN=20  never delete a copy touched in the last 20 minutes (a build may be using it)
#
# Both Cargo layouts are understood:
#   <profile>/build/<crate>/<hash>/                    a folder per crate, a folder per copy
#   <profile>/{build,.fingerprint,incremental}/<crate>-<hash>/   and  <profile>/deps/*-<hash>.*
# A crate is matched by its whole name, so "tauri" never sweeps up "tauri-utils".
# It runs before every build the scripts make, and from the Mac's cleanup job for builds they
# do not make (cargo test, cargo check).
set -uo pipefail

KEEP="${PRUNE_KEEP:-3}"
GRACE_MIN="${PRUNE_GRACE_MIN:-20}"
DRY=0
TARGETS=()
for a in "$@"; do
  case "$a" in
    --dry-run) DRY=1 ;;
    *) TARGETS+=("$a") ;;
  esac
done
if [[ ${#TARGETS[@]} -eq 0 ]]; then
  TARGETS=("$(cd "$(dirname "$0")/.." && pwd)/src-tauri/target")
fi

kb() { du -sk "$1" 2>/dev/null | cut -f1; }
human() { awk -v k="$1" 'BEGIN { if (k >= 1048576) printf "%.1f GB", k / 1048576; else printf "%d MB", k / 1024 }'; }

# Reads "mtime<TAB>path" lines for everything one or two levels inside a build, .fingerprint or
# incremental folder ($base), and prints the paths of the copies to delete.
pick() {
  awk -F '\t' -v base="$1" -v keep="$KEEP" -v cutoff="$2" '
    function hex16(s) { return length(s) == 16 && s ~ /^[0-9a-f]+$/ }
    function hash(s)  { return length(s) >= 13 && length(s) <= 16 && s ~ /^[0-9a-z]+$/ && s ~ /[0-9]/ }
    {
      rel = substr($2, length(base) + 2)
      n = split(rel, part, "/")
      if (n == 1) { top[part[1]] = $1 + 0; next }
      if (n == 2 && hex16(part[2])) { nested[part[1]] = 1; u = part[1] "/" part[2]; group[u] = "n:" part[1]; sub2[u] = $1 + 0 }
      # A copy is as new as the newest thing directly inside it.
      if (n == 3 && hex16(part[2])) { u = part[1] "/" part[2]; if ($1 + 0 > inner[u]) inner[u] = $1 + 0 }
    }
    END {
      for (u in group) { m = sub2[u]; if (inner[u] > m) m = inner[u]; when[u] = m }
      # The older layout: <crate>-<hash> beside each other.
      for (d in top) {
        if (d in nested) continue
        i = match(d, /-[0-9a-z]+$/)
        if (!i) continue
        h = substr(d, i + 1)
        if (!hash(h)) continue
        group[d] = "f:" substr(d, 1, i - 1); when[d] = top[d]
      }
      for (u in group) {
        g = group[u]
        list[g] = list[g] sprintf("%015d\t%s\n", when[u], u)
      }
      for (g in list) {
        m = split(list[g], rows, "\n")
        # Newest first: a small insertion sort.
        for (a = 2; a < m; a++) { v = rows[a]; b = a - 1; while (b >= 1 && rows[b] < v) { rows[b + 1] = rows[b]; b-- } rows[b + 1] = v }
        for (a = keep + 1; a < m; a++) {
          split(rows[a], f, "\t")
          if (f[1] + 0 < cutoff) print base "/" f[2]
        }
      }
    }'
}

# The older layout keeps the built libraries as loose files in deps/: lib<crate>-<hash>.rlib and
# friends. Keep the files of the newest KEEP hashes of each crate.
pick_deps() {
  awk -F '\t' -v keep="$KEEP" -v cutoff="$2" '
    function hex16(s) { return length(s) == 16 && s ~ /^[0-9a-f]+$/ }
    {
      n = split($2, seg, "/"); file = seg[n]
      stem = file; sub(/\..*$/, "", stem)
      i = match(stem, /-[0-9a-f]+$/)
      if (!i || !hex16(substr(stem, i + 1))) next
      name = substr(stem, 1, i - 1); sub(/^lib/, "", name)
      key = name "\t" substr(stem, i + 1)
      if ($1 + 0 > when[key]) when[key] = $1 + 0
      files[key] = files[key] $2 "\n"
    }
    END {
      for (k in when) { split(k, p, "\t"); list[p[1]] = list[p[1]] sprintf("%015d\t%s\n", when[k], k) }
      for (g in list) {
        m = split(list[g], rows, "\n")
        for (a = 2; a < m; a++) { v = rows[a]; b = a - 1; while (b >= 1 && rows[b] < v) { rows[b + 1] = rows[b]; b-- } rows[b + 1] = v }
        for (a = keep + 1; a < m; a++) {
          split(rows[a], f, "\t")
          if (f[1] + 0 < cutoff) printf "%s", files[f[2] "\t" f[3]]
        }
      }
    }'
}

for target in "${TARGETS[@]}"; do
  [[ -d "$target" ]] || continue
  target="$(cd "$target" && pwd -P)"
  [[ -f "$target/CACHEDIR.TAG" || -d "$target/debug" || -d "$target/release" ]] || {
    echo "prune-builds: $target does not look like a Cargo build folder, left alone" >&2
    continue
  }
  before=$(kb "$target")
  cutoff=$(( $(date +%s) - GRACE_MIN * 60 ))
  list="$(mktemp)"
  while IFS= read -r base; do
    case "$(basename "$base")" in
      deps)
        find "$base" -mindepth 1 -maxdepth 1 -type f -exec stat -f '%m%t%N' {} + 2>/dev/null | pick_deps "$base" "$cutoff" >> "$list"
        ;;
      *)
        find "$base" -mindepth 1 -maxdepth 3 -type d -exec stat -f '%m%t%N' {} + 2>/dev/null | pick "$base" "$cutoff" >> "$list"
        ;;
    esac
  done < <(find "$target" -maxdepth 3 -type d \( -name build -o -name incremental -o -name .fingerprint -o -name deps \) -not -path '*/build/*' 2>/dev/null)

  count=$(grep -c . "$list" || true)
  if [[ "$DRY" == 1 ]]; then
    echo "prune-builds: would remove $count old copies from $target ($(human "$before") now)"
  else
    while IFS= read -r p; do
      # Only ever delete inside the build folder this run was given.
      [[ -n "$p" && "$p" == "$target"/* ]] || continue
      rm -rf "$p"
      # A crate folder left with no copies in it is only clutter.
      case "$(basename "$(dirname "$p")")" in
        build|deps|incremental|.fingerprint) ;;
        *) rmdir "$(dirname "$p")" 2>/dev/null || true ;;
      esac
    done < "$list"
    echo "prune-builds: removed $count old copies, kept the newest $KEEP of each: $target $(human "$before") -> $(human "$(kb "$target")")"
  fi
  rm -f "$list"
done
