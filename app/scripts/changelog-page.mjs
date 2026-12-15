#!/usr/bin/env node
// Writes trymyday.com's changelog page from the app's own release notes, so the site and
// Settings › Changelog never disagree.
//
//   node scripts/changelog-page.mjs > ../myday-site/changelog.html
//
// Sources: src/whatsnew/notes/<version>.json (released versions), src/whatsnew/changelog.json
// (versions from before notes existed) and src/whatsnew/notes/next.json (shown as "Coming next").
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const dir = path.join(root, "src/whatsnew/notes");
const read = (f) => JSON.parse(fs.readFileSync(f, "utf8"));

const byVersion = new Map();
for (const r of read(path.join(root, "src/whatsnew/changelog.json")).releases) byVersion.set(r.version, r);
for (const f of fs.readdirSync(dir)) {
  const m = f.match(/^(\d+\.\d+\.\d+)\.json$/);
  if (!m) continue;
  const n = read(path.join(dir, f));
  if (n.points?.length) byVersion.set(m[1], { version: m[1], date: n.date ?? null, points: n.points });
}
const cmp = (a, b) => {
  const pa = a.split(".").map(Number), pb = b.split(".").map(Number);
  for (let i = 0; i < 3; i++) if (pa[i] !== pb[i]) return pa[i] - pb[i];
  return 0;
};
const released = [...byVersion.values()].sort((a, b) => cmp(b.version, a.version));
const nextFile = path.join(dir, "next.json");
const next = fs.existsSync(nextFile) ? read(nextFile) : null;

const esc = (s) => String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
const KIND = { new: "New", better: "Better", fixed: "Fixed" };
const longDate = (d) => new Date(`${d}T12:00:00Z`).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });

function release({ id, title, when, points, soon }) {
  return `<article class="rel${soon ? " soon" : ""}" id="${esc(id)}">
  <header><h2>${esc(title)}</h2>${when ? `<span>${esc(when)}</span>` : ""}</header>
  <ul>
${points.map((p) => `    <li><span class="kind ${esc(p.kind)}">${KIND[p.kind] ?? ""}</span><div><b>${esc(p.title)}</b><p>${esc(p.body)}</p></div></li>`).join("\n")}
  </ul>
</article>`;
}

const articles = [
  next?.points?.length ? release({ id: "next", title: "Coming next", when: "In testing now", points: next.points, soon: true }) : "",
  ...released.map((r) => release({ id: `v${r.version}`, title: `MyDay ${r.version}`, when: r.date ? longDate(r.date) : null, points: r.points })),
].filter(Boolean);

process.stdout.write(`<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>MyDay changelog</title>
<meta name="description" content="Every MyDay update: what's new, what got better, what got fixed.">
<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Bricolage+Grotesque:opsz,wght@12..96,500;12..96,600;12..96,700;12..96,800&family=Inter:wght@400;500;600&family=JetBrains+Mono:wght@400;500;600&display=swap">
<style>
:root {
  --bg: #f6f6f5; --surface: #ffffff; --sunk: #efefed; --fg: #1b1c1d; --muted: #66686c; --faint: #a3a5a8; --line: #e2e2df;
  --live: #22a35a; --focus: #2f6fe0; --orange: #ff6a1a; --orange-ink: #c24a06; --orange-bg: #fff0e6;
  --sleep: #3b3f8f; --work: #3d7be0; --play: #f2a531; --move: #4fb286; --people: #ef6f5e; --future: #191b2e;
  --display: "Bricolage Grotesque", "Inter", system-ui, sans-serif;
  --sans: "Inter", -apple-system, system-ui, sans-serif;
  --mono: "JetBrains Mono", ui-monospace, Menlo, monospace;
  color-scheme: light;
}
@media (prefers-color-scheme: dark) { :root:not([data-theme="light"]) {
  --bg: #121314; --surface: #1b1c1e; --sunk: #232427; --fg: #ececea; --muted: #9a9ca0; --faint: #6b6d70; --line: #2c2d30;
  --live: #34c26f; --focus: #6b9cff; --orange: #ff7a33; --orange-ink: #ff9a5c; --orange-bg: #3a2214;
  --sleep: #8a90e6; --work: #5b93ee; --people: #f07f70; --future: #ffffff; color-scheme: dark } }
:root[data-theme="dark"] {
  --bg: #121314; --surface: #1b1c1e; --sunk: #232427; --fg: #ececea; --muted: #9a9ca0; --faint: #6b6d70; --line: #2c2d30;
  --live: #34c26f; --focus: #6b9cff; --orange: #ff7a33; --orange-ink: #ff9a5c; --orange-bg: #3a2214;
  --sleep: #8a90e6; --work: #5b93ee; --people: #f07f70; --future: #ffffff; color-scheme: dark }
:root { padding-top: env(safe-area-inset-top, 0px); padding-bottom: env(safe-area-inset-bottom, 0px) }
* { box-sizing: border-box }
html, body { overflow-x: clip }
body { margin: 0; background: var(--bg); color: var(--fg); font-family: var(--sans); font-size: 16px; line-height: 1.6; -webkit-font-smoothing: antialiased }
a { color: inherit }
:focus-visible { outline: 2px solid var(--focus); outline-offset: 3px; border-radius: 6px }
.wrap { max-width: 860px; margin: 0 auto; padding-left: max(20px, env(safe-area-inset-left, 0px)); padding-right: max(20px, env(safe-area-inset-right, 0px)) }
h1, h2 { font-family: var(--display); margin: 0; text-wrap: balance; letter-spacing: -.035em }
.nav { border-bottom: 1px solid var(--line) }
.nav .wrap { display: flex; align-items: center; justify-content: space-between; height: 62px; gap: 16px; max-width: 1080px }
.brand { display: inline-flex; align-items: center; gap: 9px; font-family: var(--display); font-weight: 800; font-size: 21px; letter-spacing: -.03em; text-decoration: none }
.brand svg { width: 30px; height: 30px }
.back { font-size: 14.5px; color: var(--muted); text-decoration: none } .back:hover { color: var(--fg) }
.hero { padding-block: 72px 40px }
.hero h1 { font-weight: 800; font-size: clamp(48px, 8vw, 104px); line-height: .9; letter-spacing: -.05em }
.hero p { color: var(--muted); font-size: clamp(17px, 1.6vw, 20px); max-width: 52ch; margin: 18px 0 0 }
.rels { display: grid; gap: 18px; padding-bottom: 96px }
.rel { background: var(--surface); border: 1px solid var(--line); border-radius: 22px; padding: 26px 28px }
.rel.soon { background: transparent; border-style: dashed }
.rel header { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: baseline; gap: 6px 16px; margin-bottom: 16px }
.rel h2 { font-weight: 700; font-size: 28px }
.rel header span { color: var(--muted); font-size: 14.5px }
.rel ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 14px }
.rel li { display: grid; grid-template-columns: 64px minmax(0, 1fr); gap: 14px; align-items: start }
.rel li b { font-weight: 600 }
.rel li p { margin: 2px 0 0; color: var(--muted); font-size: 15px; max-width: 62ch }
.kind { font: 600 11.5px/1 var(--sans); border-radius: 6px; padding: 5px 0; text-align: center; margin-top: 3px }
.kind.new { background: var(--orange-bg); color: var(--orange-ink) }
.kind.better { background: color-mix(in srgb, var(--live) 16%, transparent); color: var(--live) }
.kind.fixed { background: var(--sunk); color: var(--muted) }
@media (max-width: 560px) { .rel { padding: 20px } .rel li { grid-template-columns: minmax(0, 1fr); gap: 6px } .kind { justify-self: start; padding: 5px 8px } }
footer { border-top: 1px solid var(--line); padding-block: 32px; font-size: 13.5px; color: var(--muted) }
footer .wrap { display: flex; flex-wrap: wrap; gap: 10px 24px; justify-content: space-between; max-width: 1080px }
footer a { text-decoration: none } footer a:hover { color: var(--fg) }
</style>
</head>
<body>
<nav class="nav"><div class="wrap">
  <a class="brand" href="index.html"><svg class="ring" viewBox="0 0 100 100" aria-hidden="true"></svg>MyDay</a>
  <a class="back" href="index.html">← Back to MyDay</a>
</div></nav>

<main class="wrap">
<section class="hero">
  <h1>Changelog</h1>
  <p>Every MyDay update. The app installs them on its own, backs up your data first, and shows the latest two in Settings.</p>
</section>
<div class="rels">
${articles.join("\n")}
</div>
</main>

<footer><div class="wrap"><span><a href="mailto:hello@trymyday.com">hello@trymyday.com</a> · © 2026 Pedantic Design LLC · trymyday.com</span><span><a href="index.html">MyDay</a> · <a href="how-it-works.html">How it works</a> · <a href="privacy.html">Privacy</a> · <a href="guides/index.html">Guides</a></span></div></footer>

<script>
(function () {
  const hourCat = ['sleep','sleep','sleep','sleep','sleep','sleep','sleep','move','work','work','work','work','people','work','work','play','work','move','people','play','play','play','play','sleep'];
  const NS = 'http://www.w3.org/2000/svg', nowH = new Date().getHours() + 1;
  document.querySelectorAll('svg.ring').forEach(svg => {
    for (let i = 0; i < 24; i++) {
      const r = document.createElementNS(NS, 'rect');
      [['x', 16], ['y', 16], ['width', 68], ['height', 68], ['rx', 22], ['fill', 'none'], ['pathLength', 240], ['stroke-width', 10], ['stroke-dasharray', '7.8 232.2'], ['stroke-dashoffset', -(13.3956 + 10 * i)]].forEach(([k, v]) => r.setAttribute(k, v));
      if (i < nowH) r.style.stroke = 'var(--' + hourCat[i] + ')'; else { r.style.stroke = 'var(--future)'; r.setAttribute('opacity', .2); }
      svg.appendChild(r);
    }
  });
})();
</script>
</body>
</html>
`);
