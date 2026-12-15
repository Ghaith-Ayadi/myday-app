/**
 * The day, shaped for the share-story images: blocks per category (B) and per app (B2), totals,
 * and app identities with their logos. Built from the real DayView (ribbon, Move/People lanes,
 * cards and their top apps). Only categories, times, app names and project names are read:
 * never window titles, page titles, message content or screenshots.
 */
import type { Card, DayView, Segment, Top } from "../api";
import { siCursor } from "simple-icons";
import { BUNDLE_LOGO, DOMAIN_LOGO, LOGOS } from "../logoData";
import { STORY_ICONS } from "./storyIcons";

export const CATS = ["work", "play", "sleep", "move", "people", "untracked"] as const;
export type Cat = (typeof CATS)[number];

/** A stretch of one category, app and project (minutes from midnight). */
export type Blk2 = { s: number; e: number; d: number; t: string; c: Cat; app?: string; p?: string; note?: string };
/** A stretch of one category, with the apps and projects inside it. */
export type Blk = { s: number; e: number; d: number; t: string; c: Cat; apps: string[]; ps: string[]; p: string };

export type StoryDay = {
  B2: Blk2[];
  B: Blk[];
  TOT: Record<Cat, number>;
  /** Minutes per app key. */
  ATOT: Record<string, number>;
  CATAPPS: Record<Cat, string[]>;
  /** Work minutes per project. */
  PTOT: Record<string, number>;
  /** Display name per app key. */
  APPN: Record<string, string>;
  /** 100x100 SVG body per app key, for apps with a known logo. */
  ICON: Record<string, string>;
  /** Minutes of detours inside work sessions. */
  detour: number;
  date: { short: string; long: string; upper: string; upperYear: string; dotted: string; slug: string };
};

const WD = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MO = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

function dateLabels(iso: string) {
  const [y, m, d] = iso.split("-").map(Number);
  const wd = WD[new Date(y, m - 1, d).getDay()];
  const short = `${wd.slice(0, 3)} ${d} ${MO[m - 1].slice(0, 3)}`;
  return {
    short,
    long: `${wd} ${d} ${MO[m - 1]}`,
    upper: short.toUpperCase(),
    upperYear: `${short} ${y}`.toUpperCase(),
    dotted: `${String(d).padStart(2, "0")}.${String(m).padStart(2, "0")}.${y}`,
    slug: short.toLowerCase().replace(/ /g, "-"),
  };
}

// ---- App identity and logos ------------------------------------------------------------------

/** The design's own logos (storyIcons.ts), by bundle id, site and app name. */
const DESIGN_BUNDLE: Record<string, string> = {
  "com.microsoft.VSCode": "vscode",
  "com.microsoft.VSCodeInsiders": "vscode",
  "com.anthropic.claudefordesktop": "claude",
  "com.anthropic.claude": "claude",
  "com.microsoft.Excel": "excel",
  "com.microsoft.Office.Excel": "excel",
  "us.zoom.xos": "zoom",
  "us.zoom.videomeetings": "zoom",
  "net.whatsapp.WhatsApp": "whatsapp",
  "desktop.WhatsApp": "whatsapp",
  "com.netflix.Netflix": "netflix",
  "com.google.ios.youtube": "youtube",
  "com.garmin.connect.mobile": "garmin",
  "com.apple.Health": "health",
};
const DESIGN_DOMAIN: Record<string, string> = {
  "youtube.com": "youtube",
  "netflix.com": "netflix",
  "claude.ai": "claude",
  "whatsapp.com": "whatsapp",
  "zoom.us": "zoom",
};
const DESIGN_NAME: Record<string, string> = {
  "visual studio code": "vscode",
  "vs code": "vscode",
  code: "vscode",
  claude: "claude",
  "microsoft excel": "excel",
  excel: "excel",
  zoom: "zoom",
  "zoom.us": "zoom",
  whatsapp: "whatsapp",
  netflix: "netflix",
  youtube: "youtube",
  garmin: "garmin",
  "garmin connect": "garmin",
  health: "health",
};
const DESIGN_APPN: Record<string, string> = {
  vscode: "VS Code",
  claude: "Claude",
  excel: "Excel",
  zoom: "Zoom",
  whatsapp: "WhatsApp",
  netflix: "Netflix",
  youtube: "YouTube",
  garmin: "Garmin",
  health: "Apple Health",
};
const SITE_NAME: Record<string, string> = {
  "youtube.com": "YouTube",
  "github.com": "GitHub",
  "mail.google.com": "Gmail",
  "docs.google.com": "Google Docs",
  "x.com": "X",
  "twitter.com": "X",
  "reddit.com": "Reddit",
  "linkedin.com": "LinkedIn",
  "instagram.com": "Instagram",
  "facebook.com": "Facebook",
  "news.ycombinator.com": "Hacker News",
  "netflix.com": "Netflix",
  "notion.so": "Notion",
  "figma.com": "Figma",
  "chatgpt.com": "ChatGPT",
  "claude.ai": "Claude",
};

const host = (d: string) => d.trim().toLowerCase().replace(/^https?:\/\//, "").replace(/^www\./, "").split("/")[0];
function byDomain<T>(map: Record<string, T>, domain: string): T | undefined {
  const parts = host(domain).split(".");
  for (let i = 0; i < parts.length - 1; i++) {
    const hit = map[parts.slice(i).join(".")];
    if (hit) return hit;
  }
  return undefined;
}

/** A logos-set mark on the same white rounded tile the design's logos use. */
function tile(name: string): string | undefined {
  const l = LOGOS[name];
  if (!l) return undefined;
  return `<rect width="100" height="100" rx="23" fill="#ffffff"/><svg x="16" y="16" width="68" height="68" viewBox="0 0 ${l.w} ${l.h}" preserveAspectRatio="xMidYMid meet">${l.body}</svg>`;
}

type Ident = { key: string; name: string; icon?: string };

/** Who an app is: a key, a display name, and its logo when Myday knows one. */
function identify(name: string, bundle?: string | null, domain?: string | null): Ident | null {
  const n = (name || "").trim();
  if (domain) {
    const d = byDomain(DESIGN_DOMAIN, domain);
    if (d) return { key: d, name: DESIGN_APPN[d], icon: STORY_ICONS[d] };
    const l = byDomain(DOMAIN_LOGO, domain);
    const nm = byDomain(SITE_NAME, domain) ?? host(domain);
    if (l) return { key: `logo:${l}`, name: nm, icon: tile(l) };
    return { key: `site:${host(domain)}`, name: nm };
  }
  if (bundle === "com.todesktop.230313mzl4w4u92" || n.toLowerCase() === "cursor")
    return { key: "si:cursor", name: "Cursor", icon: `<rect width="100" height="100" rx="23" fill="#ffffff"/><svg x="20" y="20" width="60" height="60" viewBox="0 0 24 24"><path fill="#${siCursor.hex}" d="${siCursor.path}"/></svg>` };
  const dk = (bundle && DESIGN_BUNDLE[bundle]) || DESIGN_NAME[n.toLowerCase()];
  if (dk) return { key: dk, name: DESIGN_APPN[dk], icon: STORY_ICONS[dk] };
  const lk = (bundle && BUNDLE_LOGO[bundle]) || [n.toLowerCase(), `${n.toLowerCase()}-icon`].find((k) => LOGOS[k]);
  if (lk) return { key: `logo:${lk}`, name: n || lk, icon: tile(lk) };
  if (!n && !bundle) return null;
  return { key: `app:${bundle || n}`, name: n || bundle || "App" };
}

// ---- Building the day -------------------------------------------------------------------------

const toCat = (c: string): Cat => (CATS as readonly string[]).includes(c) ? (c as Cat) : "untracked";
const clk = (m: number) => `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;

/**
 * Absorbs the shortest blocks into a neighbour until none is shorter than `minD` and there are at
 * most `maxN`, so a real day (with its one-minute flips) reads like the design's.
 */
function smooth<T extends { s: number; e: number; d: number; c: Cat }>(arr: T[], same: (a: T, b: T) => boolean, absorb: (into: T, from: T) => void, minD: number, maxN: number) {
  const coalesce = () => {
    for (let i = arr.length - 1; i > 0; i--)
      if (same(arr[i - 1], arr[i])) {
        absorb(arr[i - 1], arr[i]);
        arr.splice(i, 1);
      }
  };
  coalesce();
  while (arr.length > 1) {
    let k = 0;
    for (let i = 1; i < arr.length; i++) if (arr[i].d < arr[k].d) k = i;
    if (arr.length <= maxN && arr[k].d >= minD) break;
    const prev = arr[k - 1],
      next = arr[k + 1];
    let into: T;
    if (!prev) into = next;
    else if (!next) into = prev;
    else if (prev.c === arr[k].c && next.c !== arr[k].c) into = prev;
    else if (next.c === arr[k].c && prev.c !== arr[k].c) into = next;
    else into = prev.d >= next.d ? prev : next;
    absorb(into, arr[k]);
    arr.splice(k, 1);
    coalesce();
  }
}

export function buildStoryDay(view: DayView): StoryDay {
  const day = view.day;
  const L = Math.max(60, Math.round(day.length_ms / 60_000));
  const scale = 1440 / L;
  const minuteOf = (t: number) => (t - day.start) / 60_000;
  const cat: Cat[] = new Array(L).fill("untracked");
  const app: (string | undefined)[] = new Array(L).fill(undefined);
  const proj: (string | undefined)[] = new Array(L).fill(undefined);
  const note: (string | undefined)[] = new Array(L).fill(undefined);
  const idents: Record<string, Ident> = {};
  const remember = (i: Ident | null) => {
    if (!i) return undefined;
    idents[i.key] = idents[i.key] ?? i;
    return i.key;
  };
  /** Each minute a segment covers by at least half. */
  const eachMinute = (s: Segment | { start: number; end: number }, f: (m: number) => void) => {
    const a = Math.max(0, minuteOf(s.start)),
      b = Math.min(L, minuteOf(s.end));
    for (let m = Math.floor(a); m < Math.ceil(b); m++) {
      const cover = Math.min(b, m + 1) - Math.max(a, m);
      if (cover >= 0.5) f(m);
    }
  };

  // Ribbon: the category with most seconds in each minute. Future minutes stay untracked.
  const counts: Record<string, number>[] = Array.from({ length: L }, () => ({}));
  for (const s of day.ribbon) {
    const a = Math.max(0, minuteOf(s.start)),
      b = Math.min(L, minuteOf(s.end));
    for (let m = Math.floor(a); m < Math.ceil(b); m++) {
      const cover = Math.min(b, m + 1) - Math.max(a, m);
      if (cover > 0) counts[m][s.category] = (counts[m][s.category] ?? 0) + cover;
    }
  }
  counts.forEach((c, m) => {
    let best = "untracked",
      v = 0;
    for (const [k, x] of Object.entries(c)) if (x > v) (best = k), (v = x);
    cat[m] = toCat(best);
  });

  // Sleep from Health gets the Health mark; Move and People ride on top of everything but sleep.
  const lane = (id: string) => day.lanes.find((l) => l.id === id)?.segments ?? [];
  for (const s of lane("body")) {
    if (s.category === "sleep" && !s.estimated) {
      const k = remember(identify("Health", "com.apple.Health"));
      eachMinute(s, (m) => cat[m] === "sleep" && (app[m] = k));
    }
    if (s.category === "move") {
      const k = remember(/garmin/i.test(s.detail ?? "") ? identify("Garmin") : identify("Health", "com.apple.Health"));
      const label = s.label && s.label !== "health.workout" ? s.label : undefined;
      eachMinute(s, (m) => {
        if (cat[m] === "sleep") return;
        cat[m] = "move";
        app[m] = k;
        note[m] = label;
      });
    }
  }
  for (const s of lane("people"))
    eachMinute(s, (m) => {
      if (cat[m] === "sleep" || cat[m] === "move") return;
      cat[m] = "people";
      app[m] = undefined;
    });

  // Apps and projects from the work and play sessions: the session's top app of that category.
  for (const c of day.cards as Card[]) {
    if (c.kind !== "session" && c.kind !== "play_session") continue;
    const per: Partial<Record<Cat, { k?: string; p?: string }>> = {};
    for (const cc of ["work", "play"] as Cat[]) {
      const t = c.top.find((x) => x.category === cc) as (Top & { domain?: string | null }) | undefined;
      if (!t) continue;
      const p = cc === "work" ? t.project ?? c.project ?? undefined : undefined;
      per[cc] = { k: remember(identify(t.app, t.bundle_id, t.domain)), p: p && p !== "No project" ? p : undefined };
    }
    eachMinute(c, (m) => {
      const hit = per[cat[m]];
      if (!hit) return;
      app[m] = app[m] ?? hit.k;
      proj[m] = proj[m] ?? hit.p;
    });
  }
  // iPhone apps where no session named one.
  for (const s of lane("iphone")) {
    // Screen Time category totals ("Social, News"), not apps.
    if ((s.detail ?? "").startsWith("≥")) continue;
    const k = remember(identify(s.label));
    eachMinute(s, (m) => cat[m] === toCat(s.category) && !app[m] && (app[m] = k));
  }

  // Runs of the same category, app and project, then smoothed.
  const B2: Blk2[] = [];
  for (let m = 0; m < L; m++) {
    const l = B2[B2.length - 1];
    if (l && l.c === cat[m] && l.app === app[m] && l.p === proj[m]) {
      l.e = m + 1;
      l.d++;
      l.note = l.note ?? note[m];
    } else B2.push({ s: m, e: m + 1, d: 1, t: "", c: cat[m], app: app[m], p: proj[m], note: note[m] });
  }
  smooth(
    B2,
    (a, b) => a.c === b.c && a.app === b.app && a.p === b.p,
    (into, from) => {
      into.s = Math.min(into.s, from.s);
      into.e = Math.max(into.e, from.e);
      into.d = into.e - into.s;
      into.note = into.note ?? from.note;
    },
    4,
    30,
  );
  // To the design's 1440-minute day (days the clocks change are 23 or 25 hours).
  if (scale !== 1) {
    for (const b of B2) {
      b.s = Math.round(b.s * scale);
      b.e = Math.round(b.e * scale);
      b.d = b.e - b.s;
    }
  }
  B2.forEach((b) => (b.t = clk(b.s)));

  const B: Blk[] = B2.map((b) => ({ s: b.s, e: b.e, d: b.d, t: b.t, c: b.c, apps: b.app ? [b.app] : [], ps: b.p ? [b.p] : [], p: "" }));
  smooth(
    B,
    (a, b) => a.c === b.c,
    (into, from) => {
      into.s = Math.min(into.s, from.s);
      into.e = Math.max(into.e, from.e);
      into.d = into.e - into.s;
      const first = into.s === from.s ? from : into;
      const second = first === from ? into : from;
      into.apps = [...new Set([...first.apps, ...second.apps])];
      into.ps = [...new Set([...first.ps, ...second.ps])];
    },
    6,
    18,
  );
  B.forEach((b) => {
    b.t = clk(b.s);
    b.p = b.ps.join(", ");
  });

  const TOT = Object.fromEntries(CATS.map((c) => [c, 0])) as Record<Cat, number>;
  B.forEach((b) => (TOT[b.c] += b.d));
  const ATOT: Record<string, number> = {};
  B2.forEach((b) => b.app && (ATOT[b.app] = (ATOT[b.app] ?? 0) + b.d));
  const CATAPPS = Object.fromEntries(
    CATS.map((c) => [c, Object.keys(ATOT).filter((a) => B2.some((b) => b.app === a && b.c === c)).sort((a, b) => ATOT[b] - ATOT[a])]),
  ) as Record<Cat, string[]>;
  const PTOT: Record<string, number> = {};
  B2.forEach((b) => b.p && b.c === "work" && (PTOT[b.p] = (PTOT[b.p] ?? 0) + b.d));

  const APPN: Record<string, string> = {};
  const ICON: Record<string, string> = {};
  for (const [k, i] of Object.entries(idents)) {
    APPN[k] = i.name;
    if (i.icon) ICON[k] = i.icon;
  }

  let detour = 0;
  for (const c of day.cards) if (c.category === "work") for (const d of c.detours) detour += Math.max(0, d.end - d.start);

  return { B2, B, TOT, ATOT, CATAPPS, PTOT, APPN, ICON, detour: Math.round(detour / 60_000), date: dateLabels(view.date) };
}
