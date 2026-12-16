/**
 * The picture's shape per place it goes. Instagram keeps the 1080x1920 story (layouts.ts). The
 * feeds get their own shape (Ayadi, Dec 13): X a 16:9 landscape post, LinkedIn and Reddit a 4:5
 * portrait post, "Anywhere" a square.
 *
 * Every style is drawn for its shape, not fitted into it. In the wide shape the day runs left to
 * right: the color field becomes stripes, the core sample lies in its box, the totem is a row, the
 * word wall splits into AM and PM, the receipt is a ticket with a stub. The tall and square shapes
 * keep the day running down, re-proportioned, and drop what would not fit (the square receipt is
 * the short one with subtotals only, the lock screen shows fewer notifications).
 *
 * Same privacy rules as the stories: categories, times and totals always; app logos and names only
 * with `logo`, project names only with `proj`.
 */
import type { Blk, Cat, StoryDay } from "./data";
import { DARK, LIGHT, MONO, NAME, W, clk, dur, esc, makeKit, type StoryOpts } from "./kit";
import { storyHtml, type LayoutKey } from "./layouts";
import type { Network } from "./social";

export type Format = { w: number; h: number; ratio: string; story: boolean };

export const FORMATS: Record<Network, Format> = {
  instagram: { w: 1080, h: 1920, ratio: "9:16", story: true },
  x: { w: 1600, h: 900, ratio: "16:9", story: false },
  linkedin: { w: 1080, h: 1350, ratio: "4:5", story: false },
  reddit: { w: 1080, h: 1350, ratio: "4:5", story: false },
  other: { w: 1080, h: 1080, ratio: "1:1", story: false },
};

/** Margin of every post. */
const P = 56;
const INK = "#1b1c1d";
/** Rough width of a string in the mono face, per pixel of font size. */
const MONO_W = 0.6;
/** Rough width of a glyph in the condensed display face, per pixel of font size. */
const DISP_W = 0.47;

type Box = { a: number; b: number };
/** Keeps `box` if it overlaps nothing kept so far. */
const fits = (kept: Box[], box: Box, gap = 0) => kept.every((k) => box.b + gap <= k.a || box.a - gap >= k.b);

/** The picture for a place: the story itself for Instagram, a post drawn for its shape elsewhere. */
export function postHtml(k: LayoutKey, sd: StoryDay, opts: StoryOpts, f: Format): string {
  if (f.story) return storyHtml(k, sd, opts);
  const { B, TOT, CATAPPS, PTOT, ICON, date, LOGO, PROJ, hourSegs, dom, logos, proj1, mark, appMode, AB2, AATOT, aName, aIcon, aHas } = makeKit(sd, opts);
  const FW = f.w,
    FH = f.h;
  const wide = FW > FH,
    sq = FW === FH;
  const root = (style: string, inner: string) => `<div class="mds-story" style="width:${FW}px;height:${FH}px;${style}">${inner}</div>`;
  const cats = (list: Cat[]) => list.filter((c) => TOT[c] > 0);
  const projLine = () =>
    Object.entries(PTOT)
      .sort((p, q) => q[1] - p[1])
      .map(([k2, v]) => `${esc(k2)} ${dur(v)}`);

  /* A · Color field */
  function A() {
    const ink = (c: Cat) => (c === "play" ? INK : "#fff");
    const fill = (c: Cat) => (c === "untracked" ? "#2a2b2e" : LIGHT[c]);
    const biggest: Partial<Record<Cat, Blk>> = {};
    B.forEach((b) => {
      if (!biggest[b.c] || b.d > biggest[b.c]!.d) biggest[b.c] = b;
    });
    const order = cats(["sleep", "work", "people", "play", "move"]).sort((a, b) => TOT[b] - TOT[a]);
    let h = "";

    if (wide) {
      // The day as stripes, midnight to midnight, left to right. Totals stand in the widest stripe of each category.
      const T0 = 186,
        x = (m: number) => (m / 1440) * FW;
      B.forEach((b) => (h += `<div style="position:absolute;top:${T0}px;bottom:0;left:${x(b.s)}px;width:${x(b.e) - x(b.s) + 0.5}px;background:${fill(b.c)}"></div>`));
      for (let i = 3; i < 24; i += 3)
        h += `<div style="position:absolute;bottom:0;left:${x(i * 60)}px;display:flex;flex-direction:column;align-items:center;gap:8px;transform:translateX(-50%);font:500 20px var(--mono);color:#fff9">${String(i).padStart(2, "0")}<span style="width:2px;height:22px;background:#fff9"></span></div>`;
      order.forEach((c) => {
        const b = biggest[c]!;
        const bw = x(b.e) - x(b.s);
        const parts = dur(TOT[c]).split(" ");
        const longest = Math.max(...parts.map((p) => p.length));
        if (bw >= 130) {
          const fs = Math.round(Math.max(54, Math.min(250, (bw - 44) / (longest * DISP_W))));
          const small = fs < 110;
          const pl = PROJ && c === "work" && bw >= 220 ? projLine().slice(0, 3) : [];
          h += `<div style="position:absolute;left:${x(b.s) + 22}px;width:${bw - 30}px;bottom:74px;color:${ink(c)}">
            ${logos(CATAPPS[c].slice(0, Math.max(1, Math.floor((bw - 40) / 56))), 44, 10, "border-radius:22%;box-shadow:0 0 0 3px #fff6")}
            <div style="font:${W} ${small ? 19 : 24}px var(--mono);letter-spacing:.2em;text-transform:uppercase;margin:${small ? 10 : 14}px 0 ${small ? 8 : 14}px">${NAME[c]}</div>
            <div style="font:${W} ${fs}px/0.84 var(--display);font-variation-settings:'wdth' 75;letter-spacing:-.03em">${parts.join("<br>")}</div>
            ${pl.length ? `<div style="font:400 21px/1.35 var(--mono);opacity:.85;margin-top:14px;white-space:nowrap;overflow:hidden">${pl.join("<br>")}</div>` : ""}</div>`;
        } else if (bw >= 46) {
          // A narrow stripe: the total climbs it.
          const fs = Math.round(Math.min(66, bw * 0.62));
          h += `<div style="position:absolute;left:${x(b.s)}px;width:${bw}px;bottom:74px;display:flex;justify-content:center;color:${ink(c)}"><div style="writing-mode:vertical-rl;transform:rotate(180deg);white-space:nowrap;font:${W} ${fs}px/1 var(--display);font-variation-settings:'wdth' 75;letter-spacing:-.02em">${dur(TOT[c])}<span style="font:${W} ${Math.max(15, Math.round(fs * 0.3))}px var(--mono);letter-spacing:.2em;margin-top:14px">${NAME[c].toUpperCase()}</span></div></div>`;
        }
      });
      return root(
        "background:#1b1c1d",
        `${h}<div style="position:absolute;left:${P}px;right:${P}px;top:0;height:${T0}px;display:flex;justify-content:space-between;align-items:center;color:#fff">
        <div style="font:${W} 104px/0.86 var(--display);font-variation-settings:'wdth' 75;letter-spacing:-.02em;white-space:nowrap">How I spent my 24h.</div>
        <div style="display:flex;flex-direction:column;align-items:flex-end;gap:10px">${mark(64, "#fff")}<span style="font:500 22px var(--mono);opacity:.75">${date.short}</span></div></div>`,
      );
    }

    // Tall and square: the day runs down, edge to edge, under a short title.
    const T0 = sq ? 176 : 280,
      H = FH - T0,
      y = (m: number) => T0 + (m / 1440) * H,
      kf = H / 1410;
    B.forEach((b) => (h += `<div style="position:absolute;left:0;right:0;top:${y(b.s)}px;height:${y(b.e) - y(b.s) + 0.5}px;background:${fill(b.c)}"></div>`));
    for (let i = 3; i < 24; i += 3)
      h += `<div style="position:absolute;left:0;top:${y(i * 60)}px;display:flex;align-items:center;gap:10px;transform:translateY(-50%);font:500 21px var(--mono);color:#fff9"><span style="width:28px;height:2px;background:#fff9"></span>${String(i).padStart(2, "0")}</div>`;
    const kept: Box[] = [];
    order.forEach((c) => {
      const b = biggest[c]!;
      const bh = y(b.e) - y(b.s),
        mid = (y(b.s) + y(b.e)) / 2;
      const cap = c === order[0] ? 250 * Math.max(kf, 0.72) : 170 * Math.max(kf, 0.72);
      const fs = Math.round(Math.max(58, Math.min(cap, bh * 0.74)));
      const small = fs < 110;
      const pl = PROJ && c === "work" ? projLine().join(" · ") : "";
      const lh = fs * 0.82 + (small ? 30 : 44) + (pl ? 34 : 0);
      const box = { a: mid - lh / 2, b: mid + lh / 2 };
      if (box.a < T0 + 4 || box.b > FH - 8 || !fits(kept, box, 6)) {
        // A thin band: the total and its name on one line.
        const f2 = Math.round(Math.max(30, Math.min(56, bh * 0.8)));
        const b2 = { a: mid - f2 / 2, b: mid + f2 / 2 };
        if (bh < 26 || b2.b > FH - 8 || !fits(kept, b2, 4)) return;
        kept.push(b2);
        h += `<div style="position:absolute;right:${P}px;top:${mid}px;transform:translateY(-50%);display:flex;align-items:baseline;gap:14px;color:${ink(c)};white-space:nowrap"><span style="font:${W} 17px var(--mono);letter-spacing:.2em">${NAME[c].toUpperCase()}</span><span style="font:${W} ${f2}px/1 var(--display);font-variation-settings:'wdth' 75;letter-spacing:-.02em">${dur(TOT[c]).replace(" ", "&#8239;")}</span></div>`;
        return;
      }
      kept.push(box);
      h += `<div style="position:absolute;right:${P}px;left:120px;top:${mid}px;transform:translateY(-50%);display:flex;justify-content:flex-end;align-items:center;gap:26px;color:${ink(c)}">
      ${logos(CATAPPS[c].slice(0, 5), fs > 120 ? 60 : 44, 10, "border-radius:22%;box-shadow:0 0 0 3px #fff6")}
      <div style="text-align:right"><div style="font:${W} ${fs}px/0.82 var(--display);font-variation-settings:'wdth' 75;letter-spacing:-.03em;white-space:nowrap">${dur(TOT[c]).replace(" ", "&#8239;")}</div>
      <div style="font:${W} ${small ? 19 : 26}px var(--mono);letter-spacing:.2em;text-transform:uppercase;margin-top:${small ? 4 : 10}px">${NAME[c]}${pl ? `<div style="letter-spacing:0;text-transform:none;font-weight:400;font-size:22px;opacity:.85;margin-top:6px;white-space:nowrap;overflow:hidden">${pl}</div>` : ""}</div></div></div>`;
    });
    return root(
      "background:#1b1c1d",
      `${h}<div style="position:absolute;left:${P}px;right:${P}px;top:0;height:${T0}px;display:flex;justify-content:space-between;align-items:center;color:#fff">
      <div style="font:${W} ${sq ? 88 : 108}px/0.86 var(--display);font-variation-settings:'wdth' 75;letter-spacing:-.02em;white-space:nowrap">${sq ? "How I spent my 24h." : "How I spent<br>my 24h."}</div>
      <div style="display:flex;flex-direction:column;align-items:flex-end;gap:10px">${mark(sq ? 56 : 64, "#fff")}<span style="font:500 22px var(--mono);opacity:.75">${date.short}</span></div></div>`,
    );
  }

  /* B · Time receipt */
  function B_() {
    const pal = LIGHT;
    const grid = `<div style="position:absolute;inset:0;background:repeating-linear-gradient(90deg,#0000 0 118px,#ffffff14 118px 120px),repeating-linear-gradient(0deg,#0000 0 118px,#ffffff14 118px 120px)"></div>`;
    const line = (b: { t: string; c: Cat; d: number; apps: string[]; p: string }, fs: number, lh: number) => `<div style="display:flex;gap:12px;align-items:center;font:400 ${fs}px/${lh}px var(--mono)">
    <span style="width:13px;height:13px;background:${pal[b.c]};flex:none"></span>
    <span style="flex:none">${b.t}</span><span style="flex:none;font-weight:${W}">${NAME[b.c].toUpperCase()}</span>${logos(b.apps, fs, 4)}${PROJ && b.c === "work" && b.p ? `<span style="flex:0 1 auto;min-width:0;overflow:hidden;white-space:nowrap;text-overflow:ellipsis;opacity:.7;font-size:${fs - 5}px">${esc(b.p)}</span>` : ""}
    <span style="flex:1;min-width:16px;border-bottom:3px dotted #1b1c1d55;align-self:end;margin-bottom:${Math.round(lh * 0.3)}px"></span><span style="flex:none">${clk(b.d)}</span></div>`;
    const subs = (fs: number, lh: number, dots: boolean) =>
      (["work", "sleep", "play", "people", "move", "untracked"] as Cat[])
        .map(
          (c) =>
            `<div style="display:flex;gap:12px;align-items:center;font:400 ${fs}px/${lh}px var(--mono)">${dots ? `<span style="width:15px;height:15px;background:${pal[c]};flex:none"></span>` : ""}<span>${NAME[c].toUpperCase()}</span>${logos(CATAPPS[c].slice(0, 4), fs - 1, 4)}<span style="flex:1"></span><span>${clk(TOT[c])}</span></div>`,
        )
        .join("");
    const bars = (u: number, hpx: number) => {
      let s = "";
      for (let i = 0; i < 96; i++) {
        const c = dom(Math.floor(i / 4));
        const w = { work: 6, play: 2, sleep: 9, move: 4, people: 5, untracked: 1 }[c] * u;
        s += `<span style="width:${w}px;background:${INK};margin-right:${10 * u - w}px"></span>`;
      }
      return `<div style="display:flex;height:${hpx}px">${s}</div>`;
    };
    const strip = B.map((b) => `<div style="flex:${b.d} 0 0;background:${pal[b.c]}"></div>`).join("");
    const total = (fs: number) =>
      `<div style="display:flex;justify-content:space-between;font:${W} ${fs}px/1 var(--display);border-top:5px solid ${INK};border-bottom:5px solid ${INK};padding:14px 0;margin-top:12px"><span>TOTAL</span><span>24:00</span></div>`;
    const pad = (s: string, n: number) => s + " " + ".".repeat(Math.max(3, n - s.length));

    if (wide) {
      // A ticket: the day itemised in two columns, and a stub with the totals to tear off.
      const teeth = (n: number) => {
        const p: string[] = [];
        for (let i = 0; i <= n; i++) p.push(`${i % 2 ? 0 : 14}px ${(i / n) * 100}%`);
        for (let i = n; i >= 0; i--) p.push(`calc(100% - ${i % 2 ? 0 : 14}px) ${(i / n) * 100}%`);
        return `polygon(${p.join(",")})`;
      };
      const half = Math.ceil(B.length / 2);
      const col = (list: Blk[]) => `<div style="flex:1;min-width:0">${list.map((b) => line(b, 23, 35)).join("")}</div>`;
      const rows = Math.max(half, 6);
      const ph = 58 + 64 + 118 + 30 + 14 + rows * 35 + 62 + 54;
      return root(
        "background:#3d7be0",
        `${grid}<div style="position:absolute;left:76px;top:${Math.round((FH - ph) / 2)}px;width:${FW - 152}px;height:${ph}px;background:#fbfbf8;color:${INK};clip-path:${teeth(30)};transform:rotate(-1.2deg);padding:58px 70px 54px 76px;box-sizing:border-box;display:flex">
        <div style="flex:1;min-width:0;display:flex;flex-direction:column">
          <div style="display:flex;justify-content:space-between;align-items:center;height:64px">${mark(60, INK)}<div style="font:500 21px/1.35 var(--mono);text-align:right;white-space:nowrap">${date.upperYear} · 00:00-24:00<br>TILL 01 · CASHIER: YOU</div></div>
          <div style="font:${W} 98px/118px var(--display);font-variation-settings:'wdth' 75;letter-spacing:-.01em;white-space:nowrap">TIME RECEIPT</div>
          <div style="display:flex;height:16px;margin-bottom:14px">${strip}</div>
          <div style="border-top:3px dashed ${INK};padding-top:11px;display:flex;gap:56px;flex:1">${col(B.slice(0, half))}${col(B.slice(half))}</div>
          <div style="font:500 20px var(--mono);letter-spacing:.1em;border-top:3px dashed ${INK};padding-top:14px;display:flex;justify-content:space-between"><span>NO REFUNDS · SEE YOU TOMORROW</span><span>incl. detours during work ${clk(sd.detour)}</span></div>
        </div>
        <div style="width:356px;flex:none;margin-left:48px;padding-left:48px;border-left:4px dotted ${INK};display:flex;flex-direction:column;justify-content:space-between">
          <div>${subs(24, 38, true)}</div>
          <div>${total(54)}<div style="font:400 20px/1.5 var(--mono);margin:10px 0 16px;white-space:pre">${pad("CHANGE DUE", 23)} 0:00</div>${bars(0.37, 78)}</div>
        </div></div>`,
      );
    }

    const teeth = (n: number) => {
      const p: string[] = [];
      for (let i = 0; i <= n; i++) p.push(`${(i / n) * 100}% ${i % 2 ? 0 : 14}px`);
      for (let i = n; i >= 0; i--) p.push(`${(i / n) * 100}% calc(100% - ${i % 2 ? 0 : 14}px)`);
      return `polygon(${p.join(",")})`;
    };
    // Tall: the long items, in order, and one line for the short ones. Square: the short receipt, subtotals only.
    const maxLines = sq ? 0 : 11;
    let items = "";
    if (maxLines) {
      let list = B as { t: string; c: Cat; d: number; apps: string[]; p: string; s: number }[];
      if (B.length > maxLines) {
        const keep = new Set([...B].sort((a, b) => b.d - a.d).slice(0, maxLines - 1));
        const rest = B.filter((b) => !keep.has(b));
        list = B.filter((b) => keep.has(b));
        items = list.map((b) => line(b, 26, 39)).join("");
        items += `<div style="display:flex;gap:12px;align-items:center;font:400 26px/39px var(--mono)"><span style="width:13px;flex:none"></span><span style="flex:none">+ ${rest.length} SHORT ONES</span><span style="flex:1;border-bottom:3px dotted #1b1c1d55;align-self:end;margin-bottom:12px"></span><span style="flex:none">${clk(rest.reduce((s, b) => s + b.d, 0))}</span></div>`;
      } else items = list.map((b) => line(b, 26, 39)).join("");
    }
    const nLines = maxLines ? Math.min(B.length, maxLines) : 0;
    const pw = sq ? 760 : 860;
    const est = 54 + 100 + 127 + (nLines ? nLines * 39 + 27 : 0) + (6 * (sq ? 46 : 40) + 25) + 104 + (sq ? 84 : 0) + 116 + 45 + 48;
    const s = Math.min(1, (FH - 90) / est);
    return root(
      "background:#3d7be0",
      `${grid}<div style="position:absolute;left:${(FW - pw) / 2}px;top:${Math.round((FH - est * s) / 2)}px;width:${pw}px;transform:scale(${s.toFixed(4)}) rotate(-1.4deg);transform-origin:50% 0;background:#fbfbf8;color:${INK};clip-path:${teeth(sq ? 50 : 56)};padding:54px 60px 48px 92px;box-sizing:border-box">
     <div style="position:absolute;left:32px;top:44px;bottom:44px;width:18px;display:flex;flex-direction:column">${strip}</div>
     <div style="display:flex;justify-content:space-between;align-items:center">${mark(64, INK)}<div style="text-align:right;font:500 23px/1.35 var(--mono)">${date.upperYear}<br>00:00-24:00<br>TILL 01 · CASHIER: YOU</div></div>
     <div style="font:${W} 92px/0.9 var(--display);font-variation-settings:'wdth' 75;margin:24px 0 20px;letter-spacing:-.01em;white-space:nowrap">TIME RECEIPT</div>
     ${items ? `<div style="border-top:3px dashed ${INK};padding-top:12px">${items}</div>` : ""}
     <div style="border-top:3px dashed ${INK};margin-top:12px;padding-top:10px">${subs(sq ? 30 : 27, sq ? 46 : 40, sq)}</div>
     ${total(52)}
     ${sq ? `<div style="font:400 22px/1.5 var(--mono);margin-top:12px;white-space:pre">${pad("incl. detours during work", 30)} ${clk(sd.detour)}<br>${pad("CHANGE DUE", 30)} 0:00</div>` : ""}
     <div style="margin-top:20px">${bars(sq ? 0.63 : 0.73, 96)}</div>
     <div style="font:500 21px var(--mono);text-align:center;margin-top:12px;letter-spacing:.1em">NO REFUNDS · SEE YOU TOMORROW</div>
   </div>`,
    );
  }

  /* C · git log --graph */
  function C() {
    const pal = DARK;
    const hash = (b: Blk) => ((b.s * 2654435761) >>> 0).toString(16).padStart(8, "0").slice(0, 6);
    const stat = `${B.length} commits on <span style="color:#ececea">${date.slug}</span><br><span style="color:${pal.work}">+${dur(TOT.work)} work</span> · <span style="color:${pal.play}">${dur(TOT.play)} play</span> · <span style="color:${pal.sleep}">${dur(TOT.sleep)} sleep</span>`;
    const prompt = `<span style="color:#4fb286">~/day</span> <span style="color:#6b6d70">$</span> myday log --graph --today`;
    let svg = `<svg width="${FW}" height="${FH}" style="position:absolute;inset:0">`;

    if (wide) {
      // Branches run left to right: one lane per category, a merge at every switch.
      const x0 = 230,
        x1 = FW - P - 14,
        x = (m: number) => x0 + (m / 1440) * (x1 - x0);
      const lanes: Cat[] = ["sleep", "work", "play", "move", "people", "untracked"];
      const ly = (c: Cat) => 236 + lanes.indexOf(c) * 82;
      lanes.forEach((c) => {
        svg += `<line x1="${x0}" x2="${x1}" y1="${ly(c)}" y2="${ly(c)}" stroke="#ffffff10" stroke-width="2"/><text x="${P}" y="${ly(c) + 8}" fill="${pal[c]}" font-family="${MONO}" font-size="23">${c === "untracked" ? "idle" : c}</text>`;
      });
      for (let i = 0; i <= 24; i += 3)
        svg += `<line x1="${x(i * 60)}" x2="${x(i * 60)}" y1="${ly("untracked") + 44}" y2="${ly("untracked") + 56}" stroke="#6b6d70" stroke-width="2"/><text x="${x(i * 60)}" y="${ly("untracked") + 84}" fill="#6b6d70" font-family="${MONO}" font-size="20" text-anchor="middle">${String(i).padStart(2, "0")}:00</text>`;
      B.forEach((b, i) => {
        const yy = ly(b.c),
          dash = b.c === "untracked" ? ' stroke-dasharray="6 8"' : "";
        svg += `<line y1="${yy}" y2="${yy}" x1="${x(b.s)}" x2="${x(b.e)}" stroke="${pal[b.c]}" stroke-width="11" stroke-linecap="round"${dash}/>`;
        const n = B[i + 1];
        if (n) {
          const y2 = ly(n.c),
            xx = x(b.e);
          svg += `<path d="M${xx - 6} ${yy} C ${xx + 10} ${yy}, ${xx - 10} ${y2}, ${xx + 6} ${y2}" fill="none" stroke="${pal[n.c]}" stroke-width="5" opacity=".8"/>`;
        }
      });
      B.forEach((b) => {
        const yy = ly(b.c),
          bw = x(b.e) - x(b.s);
        svg += `<circle cx="${x(b.s)}" cy="${yy}" r="12" fill="#101113" stroke="${pal[b.c]}" stroke-width="5"/>`;
        const cw = 21 * MONO_W;
        const name = `${b.c}${PROJ && b.ps.length && b.c === "work" ? `(${proj1(b)})` : ""}:`;
        const shown = LOGO ? b.apps.filter((a) => ICON[a]).slice(0, 3) : [];
        const full = (6 + 1 + name.length + 1 + dur(b.d).length) * cw + shown.length * 32;
        let lx = x(b.s) + 4;
        const ty = yy - 24;
        if (bw >= full + 8) {
          shown.forEach((a, k2) => (svg += `<svg x="${lx + k2 * 32}" y="${ty - 21}" width="26" height="26" viewBox="0 0 100 100">${ICON[a]}</svg>`));
          lx += shown.length * 32;
          svg += `<text x="${lx}" y="${ty}" font-family="${MONO}" font-size="21"><tspan fill="#f2a53199">${hash(b)}</tspan><tspan fill="${pal[b.c]}" dx="10">${name}</tspan><tspan fill="#ececea" dx="10">${dur(b.d)}</tspan></text>`;
        } else if (bw >= dur(b.d).length * cw + 6) svg += `<text x="${lx}" y="${ty}" font-family="${MONO}" font-size="21" fill="#ececea">${dur(b.d)}</text>`;
      });
      svg += "</svg>";
      return root(
        "background:#101113;color:#ececea;font-family:var(--mono)",
        `${svg}<div style="position:absolute;left:${P}px;top:${P + 6}px;font:500 32px var(--mono)">${prompt}</div>
       <div style="position:absolute;left:${P}px;right:${P}px;bottom:${P - 8}px;display:flex;justify-content:space-between;align-items:center;border-top:2px solid #2a2b2e;padding-top:16px">
         <div style="font:400 23px/1.5 var(--mono);color:#9a9ca0">${stat}</div>${mark(58, "#ececea")}</div>`,
      );
    }

    const top = P + 130,
      bot = FH - 170,
      y = (m: number) => top + (m / 1440) * (bot - top);
    const lane: Record<Cat, number> = { sleep: 170, work: 240, play: 310, move: 380, people: 450, untracked: 520 };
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
      if (b.d >= 30 && yy - last > 30) {
        last = yy;
        let lx = 580;
        const shown = LOGO ? b.apps.filter((a) => ICON[a]).slice(0, 3) : [];
        if (shown.length) {
          shown.forEach((a, k2) => (svg += `<svg x="${lx + k2 * 32}" y="${yy - 14}" width="28" height="28" viewBox="0 0 100 100">${ICON[a]}</svg>`));
          lx += shown.length * 32 + 8;
        }
        svg += `<text x="${P - 16}" y="${yy + 8}" fill="#6b6d70" font-family="${MONO}" font-size="21">${b.t}</text>`;
        svg += `<text x="${lx}" y="${yy + 8}" font-family="${MONO}" font-size="22"><tspan fill="#f2a53199">${hash(b)}</tspan><tspan fill="${pal[b.c]}" dx="12">${b.c}${PROJ && b.ps.length && b.c === "work" ? `(${proj1(b)})` : ""}:</tspan><tspan fill="#ececea" dx="10">${dur(b.d)}</tspan></text>`;
      }
    });
    svg += "</svg>";
    return root(
      "background:#101113;color:#ececea;font-family:var(--mono)",
      `${svg}<div style="position:absolute;left:${P - 16}px;top:${P}px;font:500 30px var(--mono)">${prompt}</div>
     <div style="position:absolute;left:${P - 16}px;right:${P - 16}px;bottom:${P - 12}px;display:flex;justify-content:space-between;align-items:center;border-top:2px solid #2a2b2e;padding-top:14px">
       <div style="font:400 23px/1.5 var(--mono);color:#9a9ca0">${stat}</div>${mark(54, "#ececea")}</div>`,
    );
  }

  /* D · Word wall */
  function D() {
    const pal = DARK;
    const row = (h: number, left: number, width: number, top: number, rh: number) => `<div style="position:absolute;left:${left}px;width:${width}px;top:${top}px;height:${rh}px;display:flex;align-items:center;gap:14px">
      <span style="width:40px;flex:none;font:500 20px var(--mono);color:#6b6d70">${String(h).padStart(2, "0")}</span>
      <div style="flex:1;display:flex;height:${rh}px;overflow:hidden">${hourSegs(h)
        .map((s) => {
          const u = s.c === "untracked";
          return `<span style="flex:${s.m} 0 0;min-width:0;overflow:hidden;white-space:nowrap;font:${W} ${Math.round(rh * 1.2)}px/${rh + 2}px var(--display);font-variation-settings:'wdth' 75;letter-spacing:-.01em;${u ? "color:transparent;-webkit-text-stroke:1.5px #6b6d70" : `color:${pal[s.c]}`}">${(u ? "???? " : NAME[s.c].toUpperCase() + " ").repeat(10)}</span>`;
        })
        .join("")}</div></div>`;
    const legend = cats(["work", "sleep", "play", "people", "move"])
      .map((c) => `<span style="color:${pal[c]}">${dur(TOT[c])} ${c}</span>`)
      .join(" · ");
    const head = (right: string) =>
      `<div style="position:absolute;left:${P}px;right:${P}px;top:${P - 8}px;display:flex;justify-content:space-between;font:500 23px var(--mono);color:#9a9ca0"><span>${date.upper}</span><span>${right}</span></div>`;
    const foot = `<div style="position:absolute;left:${P}px;right:${P}px;bottom:${P - 14}px;display:flex;justify-content:space-between;align-items:center;gap:20px"><div style="font:500 ${wide ? 24 : 19}px var(--mono);white-space:nowrap">${legend}</div>${mark(wide ? 48 : 40, "#ececea")}</div>`;
    const top = P + 42;
    let rows = "";
    if (wide) {
      // Morning on the left, afternoon on the right: twelve lines each, twice the size.
      const gap = 56,
        cw = (FW - P * 2 - gap) / 2,
        rh = Math.floor((FH - top - 108) / 12);
      for (let h = 0; h < 24; h++) rows += row(h, P + (h < 12 ? 0 : cw + gap), cw, top + (h % 12) * rh, rh);
      rows += `<div style="position:absolute;left:${P + cw + gap / 2 - 1}px;top:${top + 6}px;height:${rh * 12 - 12}px;width:2px;background:#2a2b2e"></div>`;
      return root("background:#121314;color:#ececea", `${head("24 HOURS · ONE LINE EACH · AM | PM")}${rows}${foot}`);
    }
    const rh = Math.floor((FH - top - 96) / 24);
    for (let h = 0; h < 24; h++) rows += row(h, P, FW - P * 2, top + h * rh, rh);
    return root("background:#121314;color:#ececea", `${head("24 HOURS · ONE LINE EACH")}${rows}${foot}`);
  }

  /* E · Core sample */
  function E() {
    const pal = LIGHT;
    const flat = wide; // the core lies in its box
    const pat: Record<Cat, (c: string) => string> = {
      sleep: (c) => `repeating-linear-gradient(${flat ? 90 : 0}deg,${c} 0 5px,#2e3270 5px 7px)`,
      work: (c) => `repeating-linear-gradient(-45deg,${c} 0 10px,#2d62b8 10px 14px)`,
      play: (c) => `radial-gradient(circle,#c97f10 3.5px,#0000 4px) 0 0/18px 18px,${c}`,
      move: (c) => `repeating-linear-gradient(45deg,${c} 0 8px,#3a9670 8px 11px),${c}`,
      people: (c) => `repeating-linear-gradient(45deg,#0000 0 9px,#c94f3f 9px 11px),repeating-linear-gradient(-45deg,#0000 0 9px,#c94f3f 9px 11px),${c}`,
      untracked: () => `repeating-linear-gradient(${flat ? 0 : 90}deg,#d6d7d3 0 2px,#e4e5e1 2px 9px)`,
    };
    const NOTE: Record<Cat, string> = { sleep: "Sleep formation", work: "Deep-work bedrock", play: "Play sediment", move: "Movement vein", people: "Social deposit", untracked: "Unclassified fill" };
    const paper = `background:#e6e9ec;background-image:linear-gradient(#b9c4d055 2px,#0000 2px),linear-gradient(90deg,#b9c4d055 2px,#0000 2px);background-size:60px 60px;color:${INK}`;
    const legend = (["sleep", "work", "play", "move", "people", "untracked"] as Cat[])
      .map((c) => `<div style="display:flex;gap:10px;align-items:center"><span style="width:30px;height:30px;border:2px solid ${INK};background:${pat[c](pal[c])}"></span>${NAME[c]}</div>`)
      .join("");
    const noteBody = (b: Blk) =>
      `<div style="display:flex;gap:10px;align-items:center;font:${W} 23px var(--mono);letter-spacing:.04em">${b.t} · ${dur(b.d).toUpperCase()} ${logos(b.apps.slice(0, 3), 26, 4)}</div><div style="font:italic 400 22px var(--sans);color:#45474b;overflow:hidden;text-overflow:ellipsis">${NOTE[b.c]}${PROJ && b.c === "work" && b.ps.length ? `, ${proj1(b)}` : ""}</div>`;
    const meta = `${date.upper.split(" ")[0]} ${date.dotted}<br>DEPTH 00:00 → 24:00<br>SITE: ME`;

    if (wide) {
      const x0 = 96,
        x1 = FW - 96,
        x = (m: number) => x0 + (m / 1440) * (x1 - x0),
        cy = 372,
        th = 190;
      const layers = B.map((b) => `<div style="position:absolute;top:0;bottom:0;left:${x(b.s) - x0}px;width:${x(b.e) - x(b.s) + 0.5}px;background:${pat[b.c](pal[b.c])}"></div>`).join("");
      let scale = "";
      for (let h = 0; h <= 24; h++) {
        const xx = x(h * 60);
        scale += `<div style="position:absolute;top:${cy - (h % 3 ? 22 : 38)}px;left:${xx - 1}px;height:${h % 3 ? 14 : 30}px;width:2px;background:${INK}"></div>`;
        if (h % 3 === 0) scale += `<div style="position:absolute;top:${cy - 70}px;left:${xx - 40}px;width:80px;text-align:center;font:500 21px var(--mono)">${String(h).padStart(2, "0")}h</div>`;
      }
      // Field notes hang under the core, the longest layers first; a second row takes what the first can't.
      const rowY = [cy + th + 66, cy + th + 166];
      const rows: Box[][] = [[], []];
      const drops: number[] = [];
      let notes = "",
        lines = "";
      [...B]
        .filter((b) => b.d >= 35)
        .sort((p, q) => q.d - p.d)
        .forEach((b) => {
          const mid = (x(b.s) + x(b.e)) / 2;
          const nw = Math.max((b.t.length + dur(b.d).length + 3) * 23 * 0.64 + (LOGO ? Math.min(3, b.apps.filter((a2) => ICON[a2]).length) * 30 : 0), (NOTE[b.c].length + (PROJ && b.c === "work" && b.ps.length ? b.ps[0].length + 2 : 0)) * 11.5);
          const nx = Math.min(mid - 14, FW - P - nw);
          const box = { a: nx - 6, b: nx + nw };
          const r = fits(rows[0], box, 22) && drops.every((d) => d < box.a - 8 || d > box.b + 8) ? 0 : fits(rows[1], box, 22) && fits(rows[0], { a: mid - 10, b: mid + 10 }) ? 1 : -1;
          if (r < 0) return;
          rows[r].push(box);
          if (r === 1) drops.push(mid);
          const ny = rowY[r];
          lines += `<path d="M${mid} ${cy + th + 4} L${mid} ${ny - 12}" fill="none" stroke="${INK}" stroke-width="2"/><circle cx="${mid}" cy="${cy + th + 4}" r="5" fill="${INK}"/>`;
          notes += `<div style="position:absolute;left:${nx}px;top:${ny}px;white-space:nowrap">${noteBody(b)}</div>`;
        });
      return root(
        paper,
        `<div style="position:absolute;left:${P}px;right:${P}px;top:${P - 6}px;display:flex;justify-content:space-between;align-items:flex-start">
        <div style="font:${W} 100px/0.86 var(--display);font-variation-settings:'wdth' 75;letter-spacing:-.01em;white-space:nowrap">HOW I SPENT MY 24H</div>
        <div style="font:500 20px/1.45 var(--mono);text-align:right">${meta}</div></div>
      ${scale}
      <div style="position:absolute;left:${x0}px;top:${cy}px;width:${x1 - x0}px;height:${th}px;border:3px solid ${INK};border-radius:28px/${th / 2}px;overflow:hidden;box-sizing:border-box">${layers}
        <div style="position:absolute;inset:0;background:linear-gradient(180deg,#0006,#0000 25%,#fff4 45%,#0000 60%,#0007)"></div></div>
      <svg style="position:absolute;left:0;top:0" width="${FW}" height="${FH}">${lines}</svg>${notes}
      <div style="position:absolute;left:${P}px;right:${P}px;bottom:${P - 14}px;display:flex;justify-content:space-between;align-items:center">
        <div style="display:flex;gap:26px;font:500 20px var(--mono)">${legend}</div>${mark(54, INK)}</div>`,
      );
    }

    const top = P + (sq ? 170 : 210),
      bot = FH - 150,
      y = (m: number) => top + (m / 1440) * (bot - top),
      x0 = 250,
      w = sq ? 200 : 230;
    const layers = B.map((b) => `<div style="position:absolute;left:0;right:0;top:${y(b.s) - top}px;height:${y(b.e) - y(b.s) + 0.5}px;background:${pat[b.c](pal[b.c])}"></div>`).join("");
    let scale = "";
    for (let h = 0; h <= 24; h++) {
      const yy = y(h * 60);
      scale += `<div style="position:absolute;left:${x0 - (h % 3 ? 26 : 44)}px;top:${yy}px;width:${h % 3 ? 18 : 36}px;height:2px;background:${INK}"></div>`;
      if (h % 3 === 0) scale += `<div style="position:absolute;left:${x0 - 124}px;top:${yy - 13}px;width:66px;text-align:right;font:500 22px var(--mono);color:${INK}">${String(h).padStart(2, "0")}h</div>`;
    }
    // Notes for the longest layers first, so a crowded square keeps the ones that matter.
    const kept: { a: number; b: number; blk: Blk; mid: number }[] = [];
    [...B]
      .filter((b) => b.d >= 35)
      .sort((a, b) => b.d - a.d)
      .forEach((b) => {
        const mid = (y(b.s) + y(b.e)) / 2;
        const box = { a: mid - 30, b: mid + 30 };
        if (box.a < top - 20 || box.b > bot + 20 || !fits(kept, box, 4)) return;
        kept.push({ ...box, blk: b, mid });
      });
    const notes = kept
      .map(
        ({ blk: b, mid }) => `<svg style="position:absolute;left:${x0 + w}px;top:0" width="120" height="${FH}"><path d="M4 ${mid} L100 ${mid}" fill="none" stroke="${INK}" stroke-width="2"/><circle cx="4" cy="${mid}" r="5" fill="${INK}"/></svg>
    <div style="position:absolute;left:${x0 + w + 112}px;top:${mid - 28}px;width:${FW - (x0 + w + 112) - 30}px;white-space:nowrap;color:${INK}">${noteBody(b)}</div>`,
      )
      .join("");
    return root(
      paper,
      `<div style="position:absolute;left:${P}px;right:${P}px;top:${P - 6}px;display:flex;justify-content:space-between;align-items:flex-end">
      <div style="font:${W} ${sq ? 80 : 96}px/0.86 var(--display);font-variation-settings:'wdth' 75;letter-spacing:-.01em;white-space:nowrap">HOW I SPENT<br>MY 24H</div>
      <div style="font:500 20px/1.45 var(--mono);text-align:right">${meta}</div></div>
    ${scale}
    <div style="position:absolute;left:${x0}px;top:${top}px;width:${w}px;height:${bot - top}px;border:3px solid ${INK};border-radius:${w / 2}px/28px;overflow:hidden;box-sizing:border-box">${layers}
      <div style="position:absolute;inset:0;background:linear-gradient(90deg,#0006,#0000 25%,#fff4 45%,#0000 60%,#0007)"></div></div>
    ${notes}
    <div style="position:absolute;left:${P}px;right:${P}px;bottom:${P - 14}px;display:flex;justify-content:space-between;align-items:center">
      <div style="display:grid;grid-template-columns:repeat(6,auto);gap:10px 20px;font:500 19px var(--mono)">${legend}</div>${mark(52, INK)}</div>`,
    );
  }

  /* F · Sticker timeline */
  function F() {
    const pal = LIGHT;
    const fill = (c: Cat) => (c === "untracked" ? "#d8d9d4" : pal[c]);
    const apps = Object.keys(AATOT)
      .filter(aHas)
      .sort((p, q) => AATOT[q] - AATOT[p])
      .slice(0, wide ? 8 : sq ? 6 : 7);
    const head = `<div style="position:absolute;left:${P}px;right:${P}px;top:${P - 8}px;display:flex;justify-content:space-between;align-items:center">
     <div style="font:${W} ${wide ? 92 : 84}px/0.9 var(--display);font-variation-settings:'wdth' 75;color:${INK}">${date.upper}</div>${mark(60, INK)}</div>`;
    const sticker = (a: string, px: number, fs: number) => `<div style="background:#fff;padding:${Math.round(px * 0.07)}px;border-radius:${Math.round(px * 0.26)}px;box-shadow:0 10px 24px #0003;flex:none">${aIcon(a, px)}</div>
      <div style="font:${W} ${fs}px/0.95 var(--display);font-variation-settings:'wdth' 75;color:${INK};white-space:nowrap">${dur(AATOT[a])}<div style="font:500 ${Math.max(17, Math.round(fs * 0.45))}px var(--mono);letter-spacing:.06em">${aName(a).toUpperCase()}</div></div>`;
    let h = "";

    if (wide) {
      // The strip crosses the picture; stickers sit above and below it, each tied to its longest stretch.
      const x0 = P,
        x1 = FW - P,
        x = (m: number) => x0 + (m / 1440) * (x1 - x0),
        sy = 424,
        sh = 136;
      B.forEach((b) => (h += `<div style="position:absolute;top:${sy}px;height:${sh}px;left:${x(b.s)}px;width:${x(b.e) - x(b.s) + 0.5}px;background:${fill(b.c)}"></div>`));
      (
        [
          ["midnight", 0],
          ["6 am", 6],
          ["noon", 12],
          ["6 pm", 18],
          ["midnight", 24],
        ] as [string, number][]
      ).forEach(
        ([l, i]) =>
          (h += `<div style="position:absolute;top:${sy + sh + 10}px;left:${i === 0 ? x0 : i === 24 ? x1 - 200 : x(i * 60) - 100}px;width:200px;text-align:${i === 0 ? "left" : i === 24 ? "right" : "center"};font:${W} 21px var(--mono);color:${INK}">${l}</div>`),
      );
      const st = apps
        .map((a) => {
          const big = AB2.filter((b) => b.app === a).sort((p, q) => q.d - p.d)[0];
          const px = Math.round(Math.max(72, Math.min(150, 46 + AATOT[a] * 0.3)));
          const fs = px > 110 ? 46 : 38;
          const tw = Math.max(dur(AATOT[a]).length * fs * 0.45, aName(a).length * Math.max(17, fs * 0.45) * 0.66);
          return { a, px, fs, mid: (x(big.s) + x(big.e)) / 2, wd: px * 1.14 + 18 + tw };
        })
        .sort((p, q) => p.mid - q.mid);
      const rows: { o: (typeof st)[number]; x: number }[][] = [[], []];
      const right = [x0 - 30, x0 - 30];
      st.forEach((o, i) => {
        const r = i % 2;
        const sx = Math.max(o.mid - o.px / 2, right[r] + 34);
        rows[r].push({ o, x: sx });
        right[r] = sx + o.wd;
      });
      rows.forEach((row, r) => {
        const over = right[r] - x1;
        if (over > 0 && row.length) {
          // Pull the row back in from the right, keeping order and gaps.
          let lim = x1;
          for (let i = row.length - 1; i >= 0; i--) {
            row[i].x = Math.min(row[i].x, lim - row[i].o.wd);
            lim = row[i].x - 34;
          }
        }
        row.forEach(({ o, x: sx }) => {
          const cyy = r === 0 ? sy - 44 - o.px * 0.57 : sy + sh + 74 + o.px * 0.57 + 10;
          const rot = ((o.a.length * 37) % 14) - 7;
          const ax = sx + o.px * 0.57,
            ay = r === 0 ? cyy + o.px * 0.57 + 4 : cyy - o.px * 0.57 - 4;
          h += `<svg style="position:absolute;left:0;top:0" width="${FW}" height="${FH}"><path d="M${o.mid} ${r === 0 ? sy : sy + sh} L${ax} ${ay}" stroke="#1b1c1d66" stroke-width="3" stroke-dasharray="8 8" fill="none"/></svg>
          <div style="position:absolute;left:${sx}px;top:${cyy - o.px * 0.57}px;display:flex;gap:18px;align-items:center;transform:rotate(${rot}deg);transform-origin:${o.px * 0.57}px 50%">${sticker(o.a, o.px, o.fs)}</div>`;
        });
      });
      return root("background:#f3f3f0", `${h}${head}`);
    }

    const T0 = P + 120,
      H = FH - P - T0,
      y = (m: number) => T0 + (m / 1440) * H,
      kf = sq ? 0.7 : 0.84,
      sx0 = 150,
      sw = sq ? 230 : 270;
    B.forEach((b) => (h += `<div style="position:absolute;left:${sx0}px;width:${sw}px;top:${y(b.s)}px;height:${y(b.e) - y(b.s) + 0.5}px;background:${fill(b.c)}"></div>`));
    (
      [
        ["midnight", 0],
        ["6 am", 6],
        ["noon", 12],
        ["6 pm", 18],
        ["midnight", 24],
      ] as [string, number][]
    ).forEach(([l, i]) => (h += `<div style="position:absolute;left:24px;width:110px;text-align:right;top:${y(i * 60) - (i === 24 ? 24 : i === 0 ? 2 : 14)}px;font:${W} 22px var(--mono);color:${INK}">${l}</div>`));
    const st = apps
      .map((a) => {
        const big = AB2.filter((b) => b.app === a).sort((p, q) => q.d - p.d)[0];
        return { a, px: Math.round(Math.max(70, Math.min(180, 40 + AATOT[a] * 0.4)) * kf), mid: (y(big.s) + y(big.e)) / 2, cy: 0 };
      })
      .sort((p, q) => p.mid - q.mid);
    let last = T0 - 200,
      side = 0;
    st.forEach((o) => {
      o.cy = Math.max(o.mid, last + o.px / 2 + 18, T0 + o.px / 2 + 12);
      last = o.cy + o.px / 2 + 10;
    });
    const over = last - (FH - P + 10);
    if (over > 0) st.forEach((o) => (o.cy -= (over * (o.cy - T0)) / (last - T0)));
    st.forEach(({ a, px, mid, cy }) => {
      const rot = ((a.length * 37) % 20) - 10;
      const x = sx0 + sw + 50 + (side++ % 2) * 190;
      h += `<svg style="position:absolute;left:0;top:0" width="${FW}" height="${FH}"><path d="M${sx0 + sw} ${mid} L${x - 10} ${cy}" stroke="#1b1c1d66" stroke-width="3" stroke-dasharray="8 8" fill="none"/></svg>
    <div style="position:absolute;left:${x}px;top:${cy - px / 2 - 10}px;display:flex;gap:18px;align-items:center;transform:rotate(${rot}deg)">${sticker(a, px, Math.round(44 * Math.max(kf, 0.8)))}</div>`;
    });
    return root("background:#f3f3f0", `${h}${head}`);
  }

  /* G · Lock screen: one grouped notification per app (or category), in the order they first showed up */
  function G() {
    const pal = DARK;
    const max = wide ? 6 : sq ? 5 : 7;
    const topN = new Set(
      Object.keys(AATOT)
        .sort((p, q) => AATOT[q] - AATOT[p])
        .slice(0, max),
    );
    const seen: Record<string, 1> = {};
    const items = AB2.filter((b) => b.app && topN.has(b.app) && !seen[b.app] && (seen[b.app] = 1))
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
        return `<div style="display:flex;gap:22px;align-items:center;background:#ffffff1f;border-radius:34px;padding:${sq ? 16 : 19}px 26px">
      ${aIcon(a, sq ? 64 : 70)}<div style="flex:1;min-width:0"><div style="font:600 27px var(--sans);color:#fff">${aName(a)}</div>
      <div style="font:400 26px var(--sans);color:#ffffffdd;margin-top:2px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${msg}</div></div>
      <span style="width:12px;align-self:stretch;border-radius:6px;background:${pal[b.c]}"></span></div>`;
      })
      .join("");
    const seg = (b: Blk) => `<div style="flex:${b.d} 0 0;background:${b.c === "untracked" ? "#ffffff22" : pal[b.c]}"></div>`;
    const ribbon = B.map(seg).join("");
    if (wide) {
      // The clock takes the left half, the day's ribbon runs under it, notifications stack on the right.
      return root(
        "background:radial-gradient(70% 110% at 12% 0%,#3b3f8f,#0000 62%),radial-gradient(60% 90% at 100% 100%,#5a2a1f,#0000 60%),#0c0d12",
        `<div style="position:absolute;left:${P + 24}px;top:0;bottom:0;width:680px;display:flex;flex-direction:column;justify-content:center;color:#fff">
        <div style="font:600 34px var(--sans);opacity:.85;margin-left:8px">${date.long}</div>
        <div style="font:${W} 300px/0.98 var(--display);font-variation-settings:'wdth' 80;letter-spacing:-.04em;white-space:nowrap">24:00</div>
        <div style="height:16px;border-radius:8px;overflow:hidden;display:flex;margin:22px 0 0 8px;width:640px">${ribbon}</div>
        <div style="display:flex;justify-content:space-between;width:640px;margin:10px 0 0 8px;font:500 19px var(--mono);color:#ffffff8a"><span>00</span><span>06</span><span>12</span><span>18</span><span>24</span></div></div>
      <div style="position:absolute;left:820px;right:${P}px;top:0;bottom:0;display:flex;flex-direction:column;justify-content:center;gap:14px">${items}</div>
      <div style="position:absolute;left:${P + 32}px;bottom:${P - 6}px">${mark(52, "#fff")}</div>`,
      );
    }
    const cs = sq ? 190 : 230;
    return root(
      "background:radial-gradient(120% 70% at 20% 0%,#3b3f8f,#0000 60%),radial-gradient(90% 60% at 100% 100%,#5a2a1f,#0000 60%),#0c0d12",
      `<div style="position:absolute;left:0;right:0;top:${P - 6}px;text-align:center;color:#fff">
      <div style="font:600 ${sq ? 28 : 32}px var(--sans);opacity:.85">${date.long}</div>
      <div style="font:${W} ${cs}px/0.95 var(--display);font-variation-settings:'wdth' 80;letter-spacing:-.04em">24:00</div></div>
    <div style="position:absolute;left:26px;top:${P}px;bottom:${P}px;width:14px;border-radius:7px;overflow:hidden;display:flex;flex-direction:column">${ribbon}</div>
    <div style="position:absolute;left:70px;right:${P}px;top:${P + cs + (sq ? 44 : 64)}px;bottom:${P + 50}px;display:flex;flex-direction:column;justify-content:center;gap:${sq ? 11 : 14}px">${items}</div>
    <div style="position:absolute;right:${P}px;bottom:${P - 22}px">${mark(sq ? 44 : 50, "#fff")}</div>`,
    );
  }

  /* J · Totem: tiles stacked through the day, each as big as the time it took */
  function J() {
    const pal = LIGHT;
    const col = (c: Cat) => (c === "untracked" ? "#e1e1dc" : pal[c]);
    const head = `<div style="position:absolute;left:${P}px;right:${P}px;top:${P - 8}px;display:flex;justify-content:space-between;align-items:center">
      <div style="font:${W} ${wide ? 92 : 84}px/0.9 var(--display);font-variation-settings:'wdth' 75;color:${INK}">${date.upper}</div>${mark(60, INK)}</div>`;
    const label = (b: (typeof AB2)[number]) => (appMode && b.app ? aName(b.app) : NAME[b.c]);
    let h = "";
    if (wide) {
      // The totem lies down: a row of tiles, each as wide as the time it took.
      const x0 = P,
        x1 = FW - P,
        x = (m: number) => x0 + (m / 1440) * (x1 - x0),
        ty = 262,
        th = 400;
      const above: Box[] = [],
        below: Box[] = [];
      AB2.forEach((b) => {
        const l = x(b.s),
          ww = x(b.e) - l;
        const inner = appMode && b.app && ww >= 30 ? aIcon(b.app, Math.min(ww - 10, 150), "filter:drop-shadow(0 6px 10px #0003)") : "";
        h += `<div style="position:absolute;top:${ty}px;height:${th}px;left:${l + 1}px;width:${Math.max(ww - 2, 1)}px;border-radius:${Math.min(28, ww / 2)}px;background:${col(b.c)};display:flex;align-items:center;justify-content:center;overflow:hidden">${inner}</div>`;
      });
      [...AB2]
        .filter((b) => b.d >= 25)
        .sort((a, b) => b.d - a.d)
        .forEach((b) => {
          const mid = (x(b.s) + x(b.e)) / 2;
          const dw = dur(b.d).length * 30 * DISP_W + 10,
            nm = label(b),
            nw = nm.length * 15 + 10;
          const db = { a: mid - dw / 2, b: mid + dw / 2 };
          if (db.a >= x0 - 6 && db.b <= x1 + 6 && fits(above, db, 8)) {
            above.push(db);
            h += `<div style="position:absolute;left:${mid - 150}px;width:300px;text-align:center;top:${ty - 46}px;font:${W} 30px var(--display);font-variation-settings:'wdth' 80;color:${INK};white-space:nowrap">${dur(b.d)}</div>`;
          }
          const nb = { a: mid - nw / 2, b: mid + nw / 2 };
          if (nb.a >= x0 - 6 && nb.b <= x1 + 6 && fits(below, nb, 10)) {
            below.push(nb);
            h += `<div style="position:absolute;left:${mid - 150}px;width:300px;text-align:center;top:${ty + th + 12}px;font:${W} 26px var(--display);color:${INK};white-space:nowrap">${nm}</div>`;
          }
        });
      const totals = cats(["work", "sleep", "play", "people", "move"])
        .map((c) => `<span style="display:inline-flex;align-items:center;gap:10px"><span style="width:16px;height:16px;border-radius:5px;background:${pal[c]}"></span>${NAME[c]} ${dur(TOT[c])}</span>`)
        .join("");
      return root(
        "background:#fbfbf8",
        `${h}${head}<div style="position:absolute;left:${P}px;right:${P}px;bottom:${P - 6}px;display:flex;gap:34px;font:500 23px var(--mono);color:${INK}">${totals}</div>`,
      );
    }
    const T0 = P + 120,
      H = FH - P - T0,
      y = (m: number) => T0 + (m / 1440) * H,
      cx = sq ? 330 : 310,
      cw = sq ? 400 : 440;
    AB2.forEach((b) => {
      const t = y(b.s),
        hh = y(b.e) - t;
      const inner = appMode && b.app && hh >= 30 ? aIcon(b.app, Math.min(hh - 10, 150), "filter:drop-shadow(0 6px 10px #0003)") : "";
      h += `<div style="position:absolute;left:${cx}px;width:${cw}px;top:${t + 1}px;height:${Math.max(hh - 2, 1)}px;border-radius:${Math.min(28, hh / 2)}px;background:${col(b.c)};display:flex;align-items:center;justify-content:center;overflow:hidden">${inner}</div>`;
    });
    const kept: Box[] = [];
    [...AB2]
      .filter((b) => b.d >= 30)
      .sort((a, b) => b.d - a.d)
      .forEach((b) => {
        const mid = (y(b.s) + y(b.e)) / 2;
        const box = { a: mid - 17, b: mid + 17 };
        if (!fits(kept, box, 2)) return;
        kept.push(box);
        h += `<div style="position:absolute;left:40px;width:${cx - 70}px;text-align:right;top:${mid - 17}px;font:${W} 30px var(--display);font-variation-settings:'wdth' 80;color:${INK}">${dur(b.d)}</div>
      <div style="position:absolute;left:${cx + cw + 30}px;right:30px;top:${mid - 17}px;font:${W} 28px var(--display);color:${INK};white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${label(b)}</div>`;
      });
    return root("background:#fbfbf8", `${h}${head}`);
  }

  const fns: Record<LayoutKey, () => string> = { A, B: B_, C, D, E, F, G, J };
  return fns[k]();
}
