/**
 * The eight Instagram Story layouts, ported from the design (myday-share-story/layouts.html):
 * same layout math, colors and type, fed the real day. Each returns the HTML of one 1080x1920
 * story. Content runs between TOP and BOT. Type is capped at weight 600.
 *
 * Privacy: categories, times and totals always; app logos and names only with `logo`, project
 * names only with `proj`. Window titles and screenshots are never read (see data.ts).
 */
import type { Blk, Blk2, Cat, StoryDay } from "./data";
import { CATS } from "./data";

export type StoryOpts = { logo: boolean; proj: boolean };

export const LAYOUTS = [
  { k: "A", name: "Color field", why: "The whole screen is the day, with big totals inside the biggest block of each category." },
  { k: "B", name: "Time receipt", why: "Your day itemised like a till receipt, with a barcode made from your hours." },
  { k: "C", name: "git log --graph", why: "Each category is a branch lane and every switch is a merge." },
  { k: "D", name: "Word wall", why: "Twenty-four lines, one per hour, filled with the words of what you did." },
  { k: "E", name: "How I spent my 24h", why: "The day drilled out as a geological core, with field notes on the side." },
  { k: "F", name: "Sticker timeline", why: "A color strip of the day with stickers stuck on. More time, bigger sticker." },
  { k: "G", name: "Lock screen", why: "A giant 24:00 and one notification for each thing you did." },
  { k: "J", name: "Totem", why: "One column of tiles stacked through the day, each as tall as the time it took." },
] as const;
export type LayoutKey = (typeof LAYOUTS)[number]["k"];

const LIGHT: Record<Cat, string> = { work: "#3d7be0", play: "#f2a531", sleep: "#3b3f8f", move: "#4fb286", people: "#ef6f5e", untracked: "#c9cac6" };
const DARK: Record<Cat, string> = { work: "#5b93ee", play: "#f2a531", sleep: "#8a90e6", move: "#4fb286", people: "#f07f70", untracked: "#4a4c50" };
const NAME: Record<Cat, string> = { work: "Work", play: "Play", sleep: "Sleep", move: "Move", people: "People", untracked: "Untracked" };
/** Story frame: content runs to 120px from the top and bottom edges. */
const TOP = 120,
  BOT = 1800;
/** The heaviest weight used anywhere. */
const W = 600;
/** The Dome, the MyDay logo (brand/dome/). */
const DOME = "M22,76 L22,52 A28,28 0 0 1 78,52 L78,76 L63.2,76 L63.2,51 A3.8,3.8 0 0 0 55.6,51 L55.6,76 L44.4,76 L44.4,51 A3.8,3.8 0 0 0 36.8,51 L36.8,76 Z";
const MONO = "MDS Mono";

/** Category stickers, for the app layouts when logos are off: a white glyph on the category color. */
const GLYPH: Record<Cat, string> = {
  work: `<rect x="24" y="28" width="52" height="34" rx="5" fill="none" stroke="#fff" stroke-width="7"/><path d="M16 72h68" stroke="#fff" stroke-width="7" stroke-linecap="round"/>`,
  play: `<path d="M40 30 L70 50 L40 70 Z" fill="#fff" stroke="#fff" stroke-width="7" stroke-linejoin="round"/>`,
  sleep: `<path d="M60 22a29 29 0 1 0 20 46a25 25 0 0 1-20-46z" fill="#fff"/>`,
  move: `<path d="M20 66l18-18 12 12 28-28" fill="none" stroke="#fff" stroke-width="8" stroke-linecap="round" stroke-linejoin="round"/><path d="M62 30h18v18" fill="none" stroke="#fff" stroke-width="8" stroke-linecap="round" stroke-linejoin="round"/>`,
  people: `<circle cx="37" cy="40" r="10" fill="#fff"/><circle cx="64" cy="40" r="10" fill="#fff"/><path d="M19 74c2-12 9-18 18-18s16 6 18 18zM46 74c2-12 9-18 18-18s16 6 18 18z" fill="#fff"/>`,
  untracked: `<circle cx="50" cy="50" r="20" fill="none" stroke="#fff" stroke-width="7" stroke-dasharray="8 8"/>`,
};
const catIcon = (c: Cat) => `<rect width="100" height="100" rx="23" fill="${LIGHT[c]}"/>${GLYPH[c]}`;

const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
const dur = (m: number) => {
  const h = Math.floor(m / 60),
    r = m % 60;
  return h ? (r ? `${h}h ${r}m` : `${h}h`) : `${r}m`;
};
const clk = (m: number) => `${Math.floor(m / 60)}:${String(m % 60).padStart(2, "0")}`;

export function storyHtml(k: LayoutKey, sd: StoryDay, opts: StoryOpts): string {
  const { B, B2, TOT, ATOT, CATAPPS, PTOT, ICON, date } = sd;
  const LOGO = opts.logo,
    PROJ = opts.proj;
  const APPN = (a: string) => esc(sd.APPN[a] ?? a);

  function hourMix(h: number) {
    const o: Partial<Record<Cat, number>> = {};
    B.forEach((b) => {
      const s = Math.max(b.s, h * 60),
        e = Math.min(b.e, h * 60 + 60);
      if (e > s) o[b.c] = (o[b.c] ?? 0) + (e - s);
    });
    return o;
  }
  function hourSegs(h: number) {
    const r: { c: Cat; m: number }[] = [];
    B.forEach((b) => {
      const s = Math.max(b.s, h * 60),
        e = Math.min(b.e, h * 60 + 60);
      if (e > s) r.push({ c: b.c, m: e - s });
    });
    return r;
  }
  const dom = (h: number): Cat => {
    const m = hourMix(h);
    return ((Object.keys(m) as Cat[]).sort((a, b) => (m[b] ?? 0) - (m[a] ?? 0))[0] ?? "untracked") as Cat;
  };

  const svgIcon = (body: string | undefined, px: number, extra = "") =>
    body ? `<svg width="${px}" height="${px}" viewBox="0 0 100 100" style="flex:none;display:block;${extra}" aria-hidden="true">${body}</svg>` : "";
  const icon = (a: string, px: number, extra = "") => svgIcon(ICON[a], px, extra);
  /** Small logos beside a category's numbers: only with logos on, only apps Myday has a logo for. */
  const logos = (apps: string[], px: number, gap = 8, extra = "") => {
    const has = LOGO ? apps.filter((a) => ICON[a]) : [];
    return has.length ? `<span style="display:inline-flex;gap:${gap}px;vertical-align:middle">${has.map((a) => icon(a, px, extra)).join("")}</span>` : "";
  };
  const proj1 = (b: Blk) => esc(b.ps[0] ?? "");

  /** The MyDay lockup: the orange Dome and the wordmark, `px` tall, the word in `fg`. */
  function mark(px: number, fg: string) {
    const dome = Math.round(px * 0.72);
    return `<div style="display:flex;align-items:center;gap:${Math.round(px * 0.16)}px;flex:none;color:${fg}"><svg width="${Math.round((dome * 60) / 56)}" height="${dome}" viewBox="20 22 60 56" aria-hidden="true" style="flex:none"><path d="${DOME}" fill="#FF6A1A"/></svg><span style="font:${W} ${Math.round(px * 0.62)}px/1 var(--display);letter-spacing:-.045em;white-space:nowrap">MyDay</span></div>`;
  }

  /*
   * The app layouts (F, G, J) lead with apps. With logos off, or with no app Myday has a logo for,
   * they lead with categories instead: a sticker per category, no app names.
   */
  const appMode = LOGO && Object.keys(ATOT).some((a) => ICON[a]);
  const AB2: Blk2[] = appMode ? B2 : B.map((b) => ({ s: b.s, e: b.e, d: b.d, t: b.t, c: b.c, app: b.c === "untracked" ? undefined : `cat:${b.c}` }));
  const AATOT: Record<string, number> = {};
  AB2.forEach((b) => b.app && (AATOT[b.app] = (AATOT[b.app] ?? 0) + b.d));
  const aName = (a: string) => (a.startsWith("cat:") ? NAME[a.slice(4) as Cat] : APPN(a));
  const aIcon = (a: string, px: number, extra = "") => (a.startsWith("cat:") ? svgIcon(catIcon(a.slice(4) as Cat), px, extra) : icon(a, px, extra));
  const aHas = (a: string) => a.startsWith("cat:") || !!ICON[a];

  /* A · Color field */
  function A() {
    const T0 = TOP + 250,
      H = BOT - 20 - T0,
      y = (m: number) => T0 + (m / 1440) * H;
    let h = "";
    const biggest: Partial<Record<Cat, Blk>> = {};
    B.forEach((b) => {
      if (!biggest[b.c] || b.d > biggest[b.c]!.d) biggest[b.c] = b;
    });
    B.forEach((b) => {
      h += `<div style="position:absolute;left:0;right:0;top:${y(b.s)}px;height:${y(b.e) - y(b.s) + 0.5}px;background:${b.c === "untracked" ? "#2a2b2e" : LIGHT[b.c]}"></div>`;
    });
    for (let i = 3; i < 24; i += 3)
      h += `<div style="position:absolute;left:0;top:${y(i * 60)}px;display:flex;align-items:center;gap:10px;transform:translateY(-50%);font:500 22px var(--mono);color:#fff9"><span style="width:28px;height:2px;background:#fff9"></span>${String(i).padStart(2, "0")}</div>`;
    (["sleep", "work", "people", "play", "move"] as Cat[]).forEach((c) => {
      const b = biggest[c];
      if (!b || TOT[c] <= 0) return;
      const ink = c === "play" ? "#1b1c1d" : "#fff";
      const bh = y(b.e) - y(b.s);
      const fs = c === "sleep" ? 230 : Math.max(64, Math.min(150, Math.round(bh * 0.8)));
      const projs =
        PROJ && c === "work"
          ? Object.entries(PTOT)
              .sort((p, q) => q[1] - p[1])
              .map(([k2, v]) => `${esc(k2)} ${dur(v)}`)
              .join(" · ")
          : "";
      h += `<div style="position:absolute;right:64px;left:120px;top:${(y(b.s) + y(b.e)) / 2}px;transform:translateY(-50%);display:flex;justify-content:flex-end;align-items:center;gap:26px;color:${ink}">
      ${logos(CATAPPS[c], fs > 120 ? 60 : 44, 10, "border-radius:22%;box-shadow:0 0 0 3px #fff6")}
      <div style="text-align:right"><div style="font:${W} ${fs}px/0.82 var(--display);font-variation-settings:'wdth' 75;letter-spacing:-.03em">${dur(TOT[c]).replace(" ", "&#8239;")}</div>
      <div style="font:${W} ${fs < 120 ? 19 : 26}px var(--mono);letter-spacing:.2em;text-transform:uppercase;margin-top:${fs < 120 ? 4 : 10}px">${NAME[c]}${projs ? `<div style="letter-spacing:0;text-transform:none;font-weight:400;font-size:22px;opacity:.85;margin-top:6px">${projs}</div>` : ""}</div></div></div>`;
    });
    return `<div class="mds-story" style="background:#1b1c1d">${h}
    <div style="position:absolute;left:64px;right:64px;top:${TOP + 16}px;display:flex;justify-content:space-between;align-items:flex-end;color:#fff">
      <div style="font:${W} 108px/0.86 var(--display);font-variation-settings:'wdth' 75;letter-spacing:-.02em">How I spent<br>my 24h.</div>
      <div style="display:flex;flex-direction:column;align-items:flex-end;gap:10px">${mark(64, "#fff")}<span style="font:500 22px var(--mono);opacity:.75">${date.short}</span></div></div></div>`;
  }

  /* B · Time receipt */
  function B_() {
    const pal = LIGHT;
    const teeth = (n: number) => {
      const p: string[] = [];
      for (let i = 0; i <= n; i++) p.push(`${(i / n) * 100}% ${i % 2 ? 0 : 14}px`);
      for (let i = n; i >= 0; i--) p.push(`${(i / n) * 100}% calc(100% - ${i % 2 ? 0 : 14}px)`);
      return `polygon(${p.join(",")})`;
    };
    const lines = B.map(
      (b) => `<div style="display:flex;gap:12px;align-items:center;font:400 26px/39px var(--mono)">
    <span style="width:13px;height:13px;background:${pal[b.c]};flex:none"></span>
    <span style="flex:none">${b.t}</span><span style="flex:none;font-weight:${W}">${NAME[b.c].toUpperCase()}</span>${logos(b.apps, 26, 4)}${PROJ && b.c === "work" && b.p ? `<span style="flex:0 1 auto;min-width:0;overflow:hidden;white-space:nowrap;text-overflow:ellipsis;opacity:.7;font-size:21px">${esc(b.p)}</span>` : ""}
    <span style="flex:1;border-bottom:3px dotted #1b1c1d55;align-self:end;margin-bottom:12px"></span><span style="flex:none">${clk(b.d)}</span></div>`,
    ).join("");
    const sub = (["work", "sleep", "play", "people", "move", "untracked"] as Cat[])
      .map(
        (c) =>
          `<div style="display:flex;gap:12px;align-items:center;font:400 27px/40px var(--mono)"><span>${NAME[c].toUpperCase()}</span>${logos(CATAPPS[c], 26, 4)}<span style="flex:1"></span><span>${clk(TOT[c])}</span></div>`,
      )
      .join("");
    let bars = "";
    for (let i = 0; i < 96; i++) {
      const c = dom(Math.floor(i / 4));
      const w = { work: 6, play: 2, sleep: 9, move: 4, people: 5, untracked: 1 }[c];
      bars += `<span style="width:${w}px;background:#1b1c1d;margin-right:${10 - w}px"></span>`;
    }
    const strip = B.map((b) => `<div style="flex:${b.d} 0 0;background:${pal[b.c]}"></div>`).join("");
    const pad = (s: string, n: number) => s + " " + ".".repeat(Math.max(3, n - s.length));
    return `<div class="mds-story" style="background:#3d7be0">
   <div style="position:absolute;inset:0;background:repeating-linear-gradient(90deg,#0000 0 118px,#ffffff14 118px 120px),repeating-linear-gradient(0deg,#0000 0 118px,#ffffff14 118px 120px)"></div>
   <div style="position:absolute;left:110px;top:${TOP + 20}px;width:860px;background:#fbfbf8;color:#1b1c1d;clip-path:${teeth(56)};transform:rotate(-1.4deg);padding:54px 60px 48px 92px;box-sizing:border-box">
     <div style="position:absolute;left:32px;top:44px;bottom:44px;width:18px;display:flex;flex-direction:column">${strip}</div>
     <div style="display:flex;justify-content:space-between;align-items:center">${mark(64, "#1b1c1d")}<div style="text-align:right;font:500 23px/1.35 var(--mono)">${date.upperYear}<br>00:00-24:00<br>TILL 01 · CASHIER: YOU</div></div>
     <div style="font:${W} 92px/0.9 var(--display);font-variation-settings:'wdth' 75;margin:24px 0 20px;letter-spacing:-.01em">TIME RECEIPT</div>
     <div style="border-top:3px dashed #1b1c1d;padding-top:12px">${lines}</div>
     <div style="border-top:3px dashed #1b1c1d;margin-top:12px;padding-top:10px">${sub}</div>
     <div style="display:flex;justify-content:space-between;font:${W} 52px/1 var(--display);border-top:5px solid #1b1c1d;border-bottom:5px solid #1b1c1d;padding:14px 0;margin-top:12px"><span>TOTAL</span><span>24:00</span></div>
     <div style="font:400 22px/1.5 var(--mono);margin-top:12px;white-space:pre">${pad("incl. detours during work", 34)} ${clk(sd.detour)}<br>${pad("CHANGE DUE", 34)} 0:00</div>
     <div style="display:flex;height:96px;margin-top:20px">${bars}</div>
     <div style="font:500 21px var(--mono);text-align:center;margin-top:12px;letter-spacing:.1em">NO REFUNDS · SEE YOU TOMORROW</div>
   </div></div>`;
  }

  /* C · git log --graph */
  function C() {
    const pal = DARK,
      top = TOP + 150,
      bot = BOT - 110,
      y = (m: number) => top + (m / 1440) * (bot - top);
    const lane: Record<Cat, number> = { sleep: 170, work: 240, play: 310, move: 380, people: 450, untracked: 520 };
    let svg = `<svg width="1080" height="1920" style="position:absolute;inset:0">`;
    (Object.entries(lane) as [Cat, number][]).forEach(([c, x]) => {
      svg += `<line x1="${x}" x2="${x}" y1="${top}" y2="${bot}" stroke="#ffffff10" stroke-width="2"/><text x="${x}" y="${top - 30}" fill="${pal[c]}" font-family="${MONO}" font-size="18" text-anchor="middle">${c === "untracked" ? "idle" : c.slice(0, 5)}</text>`;
    });
    B.forEach((b, i) => {
      const x = lane[b.c],
        dash = b.c === "untracked" ? ' stroke-dasharray="6 8"' : "";
      svg += `<line x1="${x}" x2="${x}" y1="${y(b.s)}" y2="${y(b.e)}" stroke="${pal[b.c]}" stroke-width="11" stroke-linecap="round"${dash}/>`;
      const n = B[i + 1];
      if (n) {
        const x2 = lane[n.c],
          yy = y(b.e);
        svg += `<path d="M${x} ${yy - 6} C ${x} ${yy + 10}, ${x2} ${yy - 10}, ${x2} ${yy + 6}" fill="none" stroke="${pal[n.c]}" stroke-width="5" opacity=".8"/>`;
      }
    });
    let last = -99;
    B.forEach((b) => {
      const x = lane[b.c],
        yy = y(b.s);
      svg += `<circle cx="${x}" cy="${yy}" r="12" fill="#101113" stroke="${pal[b.c]}" stroke-width="5"/>`;
      if (b.d >= 30 && yy - last > 26) {
        last = yy;
        const hash = ((b.s * 2654435761) >>> 0).toString(16).padStart(8, "0").slice(0, 6);
        let lx = 580;
        const shown = LOGO ? b.apps.filter((a) => ICON[a]).slice(0, 3) : [];
        if (shown.length) {
          shown.forEach((a, k2) => {
            svg += `<svg x="${lx + k2 * 32}" y="${yy - 14}" width="28" height="28" viewBox="0 0 100 100">${ICON[a]}</svg>`;
          });
          lx += shown.length * 32 + 8;
        }
        svg += `<text x="40" y="${yy + 8}" fill="#6b6d70" font-family="${MONO}" font-size="21">${b.t}</text>`;
        svg += `<text x="${lx}" y="${yy + 8}" font-family="${MONO}" font-size="22"><tspan fill="#f2a53199">${hash}</tspan><tspan fill="${pal[b.c]}" dx="12">${b.c}${PROJ && b.ps.length && b.c === "work" ? `(${proj1(b)})` : ""}:</tspan><tspan fill="#ececea" dx="10">${dur(b.d)}</tspan></text>`;
      }
    });
    svg += "</svg>";
    return `<div class="mds-story" style="background:#101113;color:#ececea;font-family:var(--mono)">${svg}
   <div style="position:absolute;left:40px;top:${TOP + 30}px;font:500 30px var(--mono)"><span style="color:#4fb286">~/day</span> <span style="color:#6b6d70">$</span> myday log --graph --today</div>
   <div style="position:absolute;left:40px;right:40px;top:${BOT - 86}px;display:flex;justify-content:space-between;align-items:center;border-top:2px solid #2a2b2e;padding-top:14px">
     <div style="font:400 23px/1.5 var(--mono);color:#9a9ca0">${B.length} commits on <span style="color:#ececea">${date.slug}</span><br><span style="color:${pal.work}">+${dur(TOT.work)} work</span> · <span style="color:${pal.play}">${dur(TOT.play)} play</span> · <span style="color:${pal.sleep}">${dur(TOT.sleep)} sleep</span></div>
     ${mark(54, "#ececea")}</div></div>`;
  }

  /* D · Word wall */
  function D() {
    const pal = DARK;
    let rows = "";
    const top = TOP + 64,
      rh = Math.floor((BOT - 60 - top) / 24);
    for (let h = 0; h < 24; h++) {
      const segs = hourSegs(h);
      rows += `<div style="position:absolute;left:40px;right:40px;top:${top + h * rh}px;height:${rh}px;display:flex;align-items:center;gap:14px">
      <span style="width:40px;flex:none;font:500 20px var(--mono);color:#6b6d70">${String(h).padStart(2, "0")}</span>
      <div style="flex:1;display:flex;height:${rh}px;overflow:hidden">${segs
        .map((s) => {
          const u = s.c === "untracked";
          return `<span style="flex:${s.m} 0 0;min-width:0;overflow:hidden;white-space:nowrap;font:${W} ${Math.round(rh * 1.2)}px/${rh + 2}px var(--display);font-variation-settings:'wdth' 75;letter-spacing:-.01em;${u ? "color:transparent;-webkit-text-stroke:1.5px #6b6d70" : `color:${pal[s.c]}`}">${(u ? "???? " : NAME[s.c].toUpperCase() + " ").repeat(8)}</span>`;
        })
        .join("")}</div></div>`;
    }
    const legend = (["work", "sleep", "play", "people", "move"] as Cat[])
      .filter((c) => TOT[c] > 0)
      .map((c) => `<span style="color:${pal[c]}">${dur(TOT[c])} ${c}</span>`)
      .join(" · ");
    return `<div class="mds-story" style="background:#121314;color:#ececea">
    <div style="position:absolute;left:40px;right:40px;top:${TOP + 12}px;display:flex;justify-content:space-between;font:500 23px var(--mono);color:#9a9ca0"><span>${date.upper}</span><span>24 HOURS · ONE LINE EACH</span></div>
    ${rows}
    <div style="position:absolute;left:40px;right:40px;top:${BOT - 50}px;display:flex;justify-content:space-between;align-items:center;gap:20px">
      <div style="font:500 21px var(--mono);white-space:nowrap">${legend}</div>${mark(40, "#ececea")}</div></div>`;
  }

  /* E · Core sample */
  function E() {
    const pal = LIGHT,
      top = TOP + 230,
      bot = BOT - 110,
      y = (m: number) => top + (m / 1440) * (bot - top),
      x0 = 290,
      w = 240;
    const pat: Record<Cat, (c: string) => string> = {
      sleep: (c) => `repeating-linear-gradient(0deg,${c} 0 5px,#2e3270 5px 7px)`,
      work: (c) => `repeating-linear-gradient(-45deg,${c} 0 10px,#2d62b8 10px 14px)`,
      play: (c) => `radial-gradient(circle,#c97f10 3.5px,#0000 4px) 0 0/18px 18px,${c}`,
      move: (c) => `repeating-linear-gradient(45deg,${c} 0 8px,#3a9670 8px 11px),${c}`,
      people: (c) => `repeating-linear-gradient(45deg,#0000 0 9px,#c94f3f 9px 11px),repeating-linear-gradient(-45deg,#0000 0 9px,#c94f3f 9px 11px),${c}`,
      untracked: () => `repeating-linear-gradient(90deg,#d6d7d3 0 2px,#e4e5e1 2px 9px)`,
    };
    const NOTE: Record<Cat, string> = { sleep: "Sleep formation", work: "Deep-work bedrock", play: "Play sediment", move: "Movement vein", people: "Social deposit", untracked: "Unclassified fill" };
    const layers = B.map((b) => `<div style="position:absolute;left:0;right:0;top:${y(b.s) - top}px;height:${y(b.e) - y(b.s) + 0.5}px;background:${pat[b.c](pal[b.c])}"></div>`).join("");
    let scale = "";
    for (let h = 0; h <= 24; h++) {
      const yy = y(h * 60);
      scale += `<div style="position:absolute;left:${x0 - (h % 3 ? 26 : 44)}px;top:${yy}px;width:${h % 3 ? 18 : 36}px;height:2px;background:#1b1c1d"></div>`;
      if (h % 3 === 0) scale += `<div style="position:absolute;left:${x0 - 124}px;top:${yy - 13}px;width:66px;text-align:right;font:500 22px var(--mono);color:#1b1c1d">${String(h).padStart(2, "0")}h</div>`;
    }
    let notes = "",
      last = 0;
    B.filter((b) => b.d >= 35).forEach((b) => {
      const mid = (y(b.s) + y(b.e)) / 2;
      const ly = Math.max(mid, last + 62);
      if (ly > bot + 10) return;
      last = ly;
      notes += `<svg style="position:absolute;left:${x0 + w}px;top:0" width="120" height="1920"><path d="M4 ${mid} L60 ${mid} L100 ${ly}" fill="none" stroke="#1b1c1d" stroke-width="2"/><circle cx="4" cy="${mid}" r="5" fill="#1b1c1d"/></svg>
    <div style="position:absolute;left:${x0 + w + 110}px;top:${ly - 28}px;width:440px;white-space:nowrap;color:#1b1c1d"><div style="display:flex;gap:10px;align-items:center;font:${W} 23px var(--mono);letter-spacing:.04em">${b.t} · ${dur(b.d).toUpperCase()} ${logos(b.apps, 26, 4)}</div><div style="font:italic 400 22px var(--sans);color:#45474b;overflow:hidden;text-overflow:ellipsis">${NOTE[b.c]}${PROJ && b.c === "work" && b.ps.length ? `, ${proj1(b)}` : ""}</div></div>`;
    });
    const legend = (["sleep", "work", "play", "move", "people", "untracked"] as Cat[])
      .map((c) => `<div style="display:flex;gap:10px;align-items:center"><span style="width:30px;height:30px;border:2px solid #1b1c1d;background:${pat[c](pal[c])}"></span>${NAME[c]}</div>`)
      .join("");
    return `<div class="mds-story" style="background:#e6e9ec;background-image:linear-gradient(#b9c4d055 2px,#0000 2px),linear-gradient(90deg,#b9c4d055 2px,#0000 2px);background-size:60px 60px;color:#1b1c1d">
    <div style="position:absolute;left:64px;right:64px;top:${TOP + 14}px;display:flex;justify-content:space-between;align-items:flex-end">
      <div style="font:${W} 92px/0.86 var(--display);font-variation-settings:'wdth' 75;letter-spacing:-.01em">HOW I SPENT<br>MY 24H</div>
      <div style="font:500 20px/1.45 var(--mono);text-align:right">${date.upper.split(" ")[0]} ${date.dotted}<br>DEPTH 00:00 → 24:00<br>SITE: ME</div></div>
    ${scale}
    <div style="position:absolute;left:${x0}px;top:${top}px;width:${w}px;height:${bot - top}px;border:3px solid #1b1c1d;border-radius:${w / 2}px/28px;overflow:hidden;box-sizing:border-box">${layers}
      <div style="position:absolute;inset:0;background:linear-gradient(90deg,#0006,#0000 25%,#fff4 45%,#0000 60%,#0007)"></div></div>
    ${notes}
    <div style="position:absolute;left:64px;right:64px;top:${BOT - 80}px;display:flex;justify-content:space-between;align-items:center">
      <div style="display:grid;grid-template-columns:repeat(6,auto);gap:10px 22px;font:500 19px var(--mono)">${legend}</div>${mark(52, "#1b1c1d")}</div></div>`;
  }

  /* F · Sticker timeline */
  function F() {
    const pal = LIGHT,
      T0 = TOP + 130,
      H = BOT - 20 - T0,
      y = (m: number) => T0 + (m / 1440) * H;
    let h = "";
    B.forEach((b) => {
      h += `<div style="position:absolute;left:150px;width:280px;top:${y(b.s)}px;height:${y(b.e) - y(b.s) + 0.5}px;background:${b.c === "untracked" ? "#d8d9d4" : pal[b.c]}"></div>`;
    });
    (
      [
        ["midnight", 0],
        ["6 am", 6],
        ["noon", 12],
        ["6 pm", 18],
        ["midnight", 24],
      ] as [string, number][]
    ).forEach(([l, i]) => (h += `<div style="position:absolute;left:24px;width:110px;text-align:right;top:${y(i * 60) - 14}px;font:${W} 22px var(--mono);color:#1b1c1d">${l}</div>`));
    const apps = Object.keys(AATOT)
      .filter(aHas)
      .sort((p, q) => AATOT[q] - AATOT[p])
      .slice(0, 8);
    const st = apps
      .map((a) => {
        const big = AB2.filter((b) => b.app === a).sort((p, q) => q.d - p.d)[0];
        return { a, px: Math.max(70, Math.min(180, 40 + AATOT[a] * 0.4)), mid: (y(big.s) + y(big.e)) / 2, cy: 0 };
      })
      .sort((p, q) => p.mid - q.mid);
    let last = T0 - 200,
      side = 0;
    st.forEach((o) => {
      o.cy = Math.max(o.mid, last + o.px / 2 + 18);
      last = o.cy + o.px / 2 + 10;
    });
    const over = last - (BOT - 10);
    if (over > 0) st.forEach((o) => (o.cy -= (over * (o.cy - T0)) / (last - T0)));
    st.forEach(({ a, px, mid, cy }) => {
      const rot = ((a.length * 37) % 20) - 10;
      const x = 480 + (side++ % 2) * 200;
      h += `<svg style="position:absolute;left:0;top:0" width="1080" height="1920"><path d="M430 ${mid} L${x - 10} ${cy}" stroke="#1b1c1d66" stroke-width="3" stroke-dasharray="8 8" fill="none"/></svg>
    <div style="position:absolute;left:${x}px;top:${cy - px / 2 - 10}px;display:flex;gap:18px;align-items:center;transform:rotate(${rot}deg)">
      <div style="background:#fff;padding:10px;border-radius:32px;box-shadow:0 10px 24px #0003">${aIcon(a, px)}</div>
      <div style="font:${W} 44px/0.95 var(--display);font-variation-settings:'wdth' 75;color:#1b1c1d;white-space:nowrap">${dur(AATOT[a])}<div style="font:500 20px var(--mono);letter-spacing:.06em">${aName(a).toUpperCase()}</div></div></div>`;
    });
    return `<div class="mds-story" style="background:#f3f3f0">${h}
   <div style="position:absolute;left:40px;right:40px;top:${TOP + 14}px;display:flex;justify-content:space-between;align-items:center">
     <div style="font:${W} 84px/0.9 var(--display);font-variation-settings:'wdth' 75;color:#1b1c1d">${date.upper}</div>${mark(60, "#1b1c1d")}</div></div>`;
  }

  /* G · Lock screen: one grouped notification per app (or category), in the order they first showed up */
  function G() {
    const pal = DARK;
    const top9 = new Set(
      Object.keys(AATOT)
        .sort((p, q) => AATOT[q] - AATOT[p])
        .slice(0, 9),
    );
    const seen: Record<string, 1> = {};
    const items = AB2.filter((b) => b.app && top9.has(b.app) && !seen[b.app] && (seen[b.app] = 1))
      .map((b) => {
        const a = b.app!;
        const bs = AB2.filter((x) => x.app === a),
          d = AATOT[a],
          n = bs.length;
        const notes = [...new Set(bs.map((x) => x.note).filter(Boolean))].map((x) => esc(x!));
        const src = a === "garmin" ? " Synced from Garmin." : a === "health" ? " From Apple Health." : "";
        const msg = {
          sleep: `Slept ${dur(d)}.${src}`,
          move: notes.length ? `${notes.join(" · ")} · ${dur(d)}` : `${dur(d)} on the move`,
          work: `${dur(d)} of work across ${n} session${n > 1 ? "s" : ""}`,
          play: `${dur(d)}${n > 1 ? ` over ${n} visits` : ""}`,
          people: a.startsWith("cat:") ? `${dur(d)} with people` : `Call · ${dur(d)}`,
          untracked: dur(d),
        }[b.c];
        return `<div style="display:flex;gap:22px;align-items:center;background:#ffffff1f;border-radius:36px;padding:20px 26px">
      ${aIcon(a, 70)}<div style="flex:1;min-width:0"><div style="font:600 27px var(--sans);color:#fff">${aName(a)}</div>
      <div style="font:400 26px var(--sans);color:#ffffffdd;margin-top:2px">${msg}</div></div>
      <span style="width:12px;align-self:stretch;border-radius:6px;background:${pal[b.c]}"></span></div>`;
      })
      .join("");
    const ribbon = B.map((b) => `<div style="flex:${b.d} 0 0;background:${b.c === "untracked" ? "#ffffff22" : pal[b.c]}"></div>`).join("");
    return `<div class="mds-story" style="background:radial-gradient(120% 70% at 20% 0%,#3b3f8f,#0000 60%),radial-gradient(90% 60% at 100% 100%,#5a2a1f,#0000 60%),#0c0d12">
    <div style="position:absolute;left:0;right:0;top:${TOP + 10}px;text-align:center;color:#fff">
      <div style="font:600 32px var(--sans);opacity:.85">${date.long}</div>
      <div style="font:${W} 250px/0.95 var(--display);font-variation-settings:'wdth' 80;letter-spacing:-.04em">24:00</div></div>
    <div style="position:absolute;left:26px;top:${TOP + 40}px;bottom:${1920 - BOT + 20}px;width:14px;border-radius:7px;overflow:hidden;display:flex;flex-direction:column">${ribbon}</div>
    <div style="position:absolute;left:70px;right:56px;top:${TOP + 330}px;display:flex;flex-direction:column;gap:14px">${items}</div>
    <div style="position:absolute;right:56px;top:${BOT - 70}px">${mark(52, "#fff")}</div></div>`;
  }

  /* J · Totem: one column of tiles stacked through the day, each as tall as the time it took */
  function J() {
    const pal = LIGHT,
      T0 = TOP + 130,
      H = BOT - 20 - T0,
      y = (m: number) => T0 + (m / 1440) * H;
    let h = "";
    AB2.forEach((b) => {
      const t = y(b.s),
        hh = y(b.e) - t;
      const col = b.c === "untracked" ? "#e1e1dc" : pal[b.c];
      const inner = appMode && b.app && hh >= 30 ? aIcon(b.app, Math.min(hh - 10, 150), "filter:drop-shadow(0 6px 10px #0003)") : "";
      h += `<div style="position:absolute;left:300px;width:440px;top:${t + 1}px;height:${Math.max(hh - 2, 1)}px;border-radius:${Math.min(28, hh / 2)}px;background:${col};display:flex;align-items:center;justify-content:center;overflow:hidden">${inner}</div>`;
      if (b.d >= 35) {
        const mid = (t + y(b.e)) / 2;
        h += `<div style="position:absolute;left:40px;width:230px;text-align:right;top:${mid - 17}px;font:${W} 30px var(--display);font-variation-settings:'wdth' 80;color:#1b1c1d">${dur(b.d)}</div>
      <div style="position:absolute;left:770px;right:30px;top:${mid - 17}px;font:${W} 28px var(--display);color:#1b1c1d;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${appMode && b.app ? aName(b.app) : NAME[b.c]}</div>`;
      }
    });
    return `<div class="mds-story" style="background:#fbfbf8">${h}
    <div style="position:absolute;left:40px;right:40px;top:${TOP + 14}px;display:flex;justify-content:space-between;align-items:center">
      <div style="font:${W} 84px/0.9 var(--display);font-variation-settings:'wdth' 75;color:#1b1c1d">${date.upper}</div>${mark(60, "#1b1c1d")}</div></div>`;
  }

  const fns: Record<LayoutKey, () => string> = { A, B: B_, C, D, E, F, G, J };
  return fns[k]();
}

export { CATS };
