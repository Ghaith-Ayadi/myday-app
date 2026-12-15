#!/usr/bin/env bash
# Checks the packages MyDay is built from against the public advisory databases.
#   scripts/audit-deps.sh            prints what it finds, exits 0
#   scripts/audit-deps.sh --strict   exits 1 when a package has a known vulnerability with a fix
# npm: `npm audit` on what ships (not the build tools). Rust: `cargo audit` when it is installed,
# else every crate version in the lockfiles is looked up at osv.dev (crate names and versions only).
set -uo pipefail
cd "$(dirname "$0")/.."
STRICT=0
[[ "${1:-}" == "--strict" ]] && STRICT=1
FOUND=0

echo "npm (what ships):"
if NPM=$(npm audit --omit=dev --json 2>/dev/null); then :; fi
if [[ -n "${NPM:-}" ]]; then
  COUNT=$(printf '%s' "$NPM" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("metadata",{}).get("vulnerabilities",{}).get("total",0))' 2>/dev/null || echo "?")
  echo "  $COUNT known vulnerabilities"
  [[ "$COUNT" != "0" && "$COUNT" != "?" ]] && FOUND=1
else
  echo "  could not run npm audit (offline?)"
fi

echo "Rust:"
if command -v cargo-audit >/dev/null 2>&1; then
  for lock in $(git ls-files '*Cargo.lock'); do
    (cd "$(dirname "$lock")" && cargo audit --quiet) || FOUND=1
  done
else
  python3 - $(git ls-files '*Cargo.lock') <<'PY' || FOUND=1
import json, re, sys, urllib.request
crates = {}
for lock in sys.argv[1:]:
    cur = {}
    for line in list(open(lock)) + ["[[package]]"]:
        line = line.strip()
        if line == "[[package]]":
            if cur.get("source", "").startswith("registry+"):
                crates[(cur["name"], cur["version"])] = True
            cur = {}
        else:
            m = re.match(r'(\w+) = "(.*)"', line)
            if m:
                cur[m.group(1)] = m.group(2)
items = sorted(crates)
def get(url, body=None):
    req = urllib.request.Request(url, data=body, headers={"Content-Type": "application/json", "User-Agent": "dependency-audit"})
    return json.load(urllib.request.urlopen(req, timeout=60))
try:
    hits = {}
    for i in range(0, len(items), 500):
        chunk = items[i:i + 500]
        body = json.dumps({"queries": [{"package": {"ecosystem": "crates.io", "name": n}, "version": v} for n, v in chunk]}).encode()
        for (n, v), r in zip(chunk, get("https://api.osv.dev/v1/querybatch", body).get("results", [])):
            ids = [x["id"] for x in r.get("vulns", []) if x["id"].startswith("RUSTSEC-")]
            if ids:
                hits[(n, v)] = ids
except Exception as e:
    print(f"  could not reach osv.dev ({e})")
    sys.exit(0)
fixable = 0
print(f"  {len(items)} crate versions checked")
for (n, v), ids in sorted(hits.items()):
    for vid in ids:
        d = get("https://api.osv.dev/v1/vulns/" + vid)
        summary = d.get("summary", "")
        fixed = sorted({e["fixed"] for a in d.get("affected", []) for r in a.get("ranges", []) for e in r.get("events", []) if e.get("fixed")})
        notice = "unmaintained" in summary.lower() or "unsound" in summary.lower()
        kind = "notice" if notice or not fixed else "FIX AVAILABLE"
        if kind == "FIX AVAILABLE":
            fixable += 1
        print(f"  {kind}: {n} {v}  {vid}  {summary}" + (f"  (fixed in {', '.join(fixed)})" if fixed else ""))
if not hits:
    print("  no known advisories")
sys.exit(1 if fixable else 0)
PY
fi

if [[ $FOUND == 1 ]]; then
  echo "Some packages have known vulnerabilities with a fix: see above."
  [[ $STRICT == 1 ]] && exit 1
fi
exit 0
