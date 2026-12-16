/**
 * What every share layout draws with: the palette, the MyDay lockup, durations, and the per-day
 * helpers (hour mixes, logos, the app-or-category switch). Shared by the story layouts
 * (layouts.ts) and the post layouts (formats.ts).
 */
import type { Blk, Blk2, Cat, StoryDay } from "./data";

export type StoryOpts = { logo: boolean; proj: boolean };

export const LIGHT: Record<Cat, string> = { work: "#3d7be0", play: "#f2a531", sleep: "#3b3f8f", move: "#4fb286", people: "#ef6f5e", untracked: "#c9cac6" };
export const DARK: Record<Cat, string> = { work: "#5b93ee", play: "#f2a531", sleep: "#8a90e6", move: "#4fb286", people: "#f07f70", untracked: "#4a4c50" };
export const NAME: Record<Cat, string> = { work: "Work", play: "Play", sleep: "Sleep", move: "Move", people: "People", untracked: "Untracked" };
/** Story frame: content runs to 120px from the top and bottom edges. */
export const TOP = 120,
  BOT = 1800;
/** The heaviest weight used anywhere. */
export const W = 600;
/** The Dome, the MyDay logo (brand/dome/). */
export const DOME = "M22,76 L22,52 A28,28 0 0 1 78,52 L78,76 L63.2,76 L63.2,51 A3.8,3.8 0 0 0 55.6,51 L55.6,76 L44.4,76 L44.4,51 A3.8,3.8 0 0 0 36.8,51 L36.8,76 Z";
export const MONO = "MDS Mono";

/** Category stickers, for the app layouts when logos are off: a white glyph on the category color. */
export const GLYPH: Record<Cat, string> = {
  work: `<rect x="24" y="28" width="52" height="34" rx="5" fill="none" stroke="#fff" stroke-width="7"/><path d="M16 72h68" stroke="#fff" stroke-width="7" stroke-linecap="round"/>`,
  play: `<path d="M40 30 L70 50 L40 70 Z" fill="#fff" stroke="#fff" stroke-width="7" stroke-linejoin="round"/>`,
  sleep: `<path d="M60 22a29 29 0 1 0 20 46a25 25 0 0 1-20-46z" fill="#fff"/>`,
  move: `<path d="M20 66l18-18 12 12 28-28" fill="none" stroke="#fff" stroke-width="8" stroke-linecap="round" stroke-linejoin="round"/><path d="M62 30h18v18" fill="none" stroke="#fff" stroke-width="8" stroke-linecap="round" stroke-linejoin="round"/>`,
  people: `<circle cx="37" cy="40" r="10" fill="#fff"/><circle cx="64" cy="40" r="10" fill="#fff"/><path d="M19 74c2-12 9-18 18-18s16 6 18 18zM46 74c2-12 9-18 18-18s16 6 18 18z" fill="#fff"/>`,
  untracked: `<circle cx="50" cy="50" r="20" fill="none" stroke="#fff" stroke-width="7" stroke-dasharray="8 8"/>`,
};
export const catIcon = (c: Cat) => `<rect width="100" height="100" rx="23" fill="${LIGHT[c]}"/>${GLYPH[c]}`;

export const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
export const dur = (m: number) => {
  const h = Math.floor(m / 60),
    r = m % 60;
  return h ? (r ? `${h}h ${r}m` : `${h}h`) : `${r}m`;
};
export const clk = (m: number) => `${Math.floor(m / 60)}:${String(m % 60).padStart(2, "0")}`;

export function makeKit(sd: StoryDay, opts: StoryOpts) {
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
  return { B, B2, TOT, ATOT, CATAPPS, PTOT, ICON, date, LOGO, PROJ, APPN, hourMix, hourSegs, dom, svgIcon, icon, logos, proj1, mark, appMode, AB2, AATOT, aName, aIcon, aHas };
}
export type Kit = ReturnType<typeof makeKit>;
