#!/usr/bin/env python3
"""Builds the site icons that ship inside MyDay, so lists show real logos without the app
ever asking a site for anything.

For every web domain in the catalog (crates/myday-core/data/catalog.jsonl) and in
scripts/site-icons-extra.txt (work sites outside the catalog) it asks the site for its icon
(apple-touch-icon, the icon the home page declares, favicon.ico), saying it is MyDay, shrinks it
to 64 x 64 PNG and writes src-tauri/data/site-icons.json:

    {"icons": ["data:image/png;base64,...", ...], "domains": {"github.com": 12, ...}, "none": [...]}

One picture is kept once however many domains use it (amazon.de, amazon.fr, ...): exact copies
always, and near copies too when Pillow and numpy are installed (`--finish` runs only that step).
Near-blank pictures are dropped, so those sites get the app's letter tile. "none" lists domains
that had no usable icon, so a later run doesn't ask them again (use --all for that).

Run it on the build machine (a Mac: it uses curl and sips), then commit the JSON:

    python3 scripts/site-icons.py            # only domains not asked yet
    python3 scripts/site-icons.py --all      # ask every domain again
    python3 scripts/site-icons.py --finish   # only dedupe and drop blanks (needs Pillow + numpy)

Standard library only. Takes a few minutes (8 sites at a time, 5 s limit per request).
"""
import base64
import concurrent.futures
import html.parser
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import urllib.parse

ROOT = pathlib.Path(__file__).resolve().parent.parent
CATALOG = ROOT / "crates/myday-core/data/catalog.jsonl"
EXTRA = ROOT / "scripts/site-icons-extra.txt"
OUT = ROOT / "src-tauri/data/site-icons.json"
SIZE = 64
UA = "MyDay-build (site icon pack; +https://trymyday.com/privacy)"


def domains():
    out = set()
    for line in CATALOG.read_text().splitlines():
        if line.strip():
            out.update(json.loads(line).get("match", {}).get("domains", []))
    if EXTRA.exists():
        out.update(l.split("#")[0].strip() for l in EXTRA.read_text().splitlines())
    return sorted({d.strip().lower().removeprefix("www.") for d in out if d.strip()})


def get(url):
    """Body of an https GET (redirects followed, https only), or None."""
    if not url.startswith("https://"):
        return None
    r = subprocess.run(
        ["curl", "-sSL", "--proto", "=https", "--proto-redir", "=https", "--max-redirs", "3", "--max-time", "5",
         "--max-filesize", "400000", "-A", UA, "-f", "--", url],
        capture_output=True,
    )
    return r.stdout if r.returncode == 0 and r.stdout else None


def is_image(b):
    return b[:4] == b"\x89PNG" or b[:2] == b"\xff\xd8" or b[:4] == b"\x00\x00\x01\x00" or b[:3] == b"GIF" or (len(b) > 12 and b[8:12] == b"WEBP") or b"<svg" in b[:300]


class IconLinks(html.parser.HTMLParser):
    def __init__(self):
        super().__init__()
        self.found = []

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        rel = (a.get("rel") or "").lower()
        if tag == "link" and "icon" in rel and a.get("href"):
            # Prefer apple-touch-icon (big), then any icon.
            self.found.append((0 if "apple" in rel else 1, a["href"]))


def to_png(raw, work):
    """`raw` as a SIZE x SIZE PNG, or None. sips on the Mac; Pillow elsewhere if installed."""
    src = work / "in"
    dst = work / "out.png"
    src.write_bytes(raw)
    if shutil.which("sips"):
        r = subprocess.run(["sips", "-s", "format", "png", "-z", str(SIZE), str(SIZE), str(src), "--out", str(dst)], capture_output=True)
        if r.returncode == 0 and dst.exists() and dst.stat().st_size > 0:
            return dst.read_bytes()
        return None
    try:
        from PIL import Image  # type: ignore
        im = Image.open(src).convert("RGBA")
        im = im.resize((SIZE, SIZE), Image.LANCZOS)
        im.save(dst, "PNG", optimize=True)
        return dst.read_bytes()
    except Exception:
        return None


def icon(domain):
    with tempfile.TemporaryDirectory() as t:
        work = pathlib.Path(t)
        tries = [f"https://{domain}/apple-touch-icon.png", f"https://{domain}/apple-touch-icon-precomposed.png"]
        for url in tries:
            b = get(url)
            if b and is_image(b) and b"<svg" not in b[:300]:
                png = to_png(b, work)
                if png:
                    return png
        page = get(f"https://{domain}/")
        if page:
            p = IconLinks()
            try:
                p.feed(page.decode("utf-8", "ignore"))
            except Exception:
                pass
            for _, href in sorted(p.found):
                url = urllib.parse.urljoin(f"https://{domain}/", href)
                b = get(url)
                if b and is_image(b) and b"<svg" not in b[:300]:
                    png = to_png(b, work)
                    if png:
                        return png
        b = get(f"https://{domain}/favicon.ico")
        if b and is_image(b):
            return to_png(b, work)
    return None


def load():
    """The pack as ({domain: data URL}, set of domains without an icon); reads the flat format too."""
    if not OUT.exists():
        return {}, set()
    raw = json.loads(OUT.read_text() or "{}")
    if "icons" in raw:
        return {d: raw["icons"][i] for d, i in raw.get("domains", {}).items()}, set(raw.get("none", []))
    return dict(raw), set()


def decode(url):
    return base64.b64decode(url.split(",", 1)[1])


def finish(flat, none):
    """Shares one picture between the domains that use the same (or, with Pillow, nearly the same)
    one, and drops near-blank pictures. Returns the pack to write."""
    groups = {}  # picture -> domains, exact copies first
    for d, u in sorted(flat.items()):
        groups.setdefault(u, []).append(d)
    pics = list(groups)
    try:
        import io
        import numpy as np
        from PIL import Image
    except ImportError:
        print("  (no Pillow/numpy: exact copies only, blanks kept)")
        np = None
    if np is not None:
        def look(u):
            im = Image.open(io.BytesIO(decode(u))).convert("RGBA")
            bg = Image.new("RGBA", im.size, (255, 255, 255, 255))
            bg.alpha_composite(im)
            return np.asarray(bg.convert("RGB").resize((16, 16), Image.LANCZOS), dtype=np.float32)
        looks = []
        keep = []
        for u in pics:
            try:
                a = look(u)
            except Exception:
                none.update(groups[u])
                continue
            # Near-blank: one flat colour (a white square, a broken transparent icon).
            if a.std() < 6:
                none.update(groups[u])
                continue
            looks.append(a)
            keep.append(u)
        # Near copies: the same logo resized or re-encoded by another country site. Strict, so two
        # different logos are never merged: a mean difference under 4 of 255 per pixel.
        merged = list(range(len(keep)))
        stack = np.stack(looks) if looks else np.zeros((0, 16, 16, 3))
        for i in range(len(keep)):
            if merged[i] != i:
                continue
            diff = np.abs(stack[i + 1:] - stack[i]).mean(axis=(1, 2, 3))
            for j in np.nonzero(diff < 4)[0]:
                k = i + 1 + int(j)
                if merged[k] == k:
                    merged[k] = i
        final = {}
        for k, u in enumerate(keep):
            final.setdefault(keep[merged[k]], []).extend(groups[u])
        groups = final
    icons, domains = [], {}
    for u, ds in sorted(groups.items(), key=lambda g: min(g[1])):
        icons.append(u)
        for d in ds:
            domains[d] = len(icons) - 1
            none.discard(d)
    return {"icons": icons, "domains": dict(sorted(domains.items())), "none": sorted(none - set(domains))}


def main():
    flat, none = load()
    if "--all" in sys.argv:
        flat, none = {}, set()
    if "--finish" not in sys.argv:
        todo = [d for d in domains() if d not in flat and d not in none]
        print(f"{len(todo)} domains to ask, {len(flat)} already have an icon")
        done = 0
        with concurrent.futures.ThreadPoolExecutor(8) as ex:
            for d, png in zip(todo, ex.map(icon, todo)):
                done += 1
                if png:
                    flat[d] = "data:image/png;base64," + base64.b64encode(png).decode()
                else:
                    none.add(d)
                if done % 50 == 0:
                    print(f"  {done}/{len(todo)}")
    pack = finish(flat, none)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(pack, separators=(",", ":")) + "\n")
    size = os.path.getsize(OUT) / 1e6
    print(f"{len(pack['icons'])} distinct icons for {len(pack['domains'])} domains, {len(pack['none'])} without one, {size:.1f} MB -> {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
