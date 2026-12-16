/**
 * The side panel's data shaping, kept pure so it can be tested on its own (tests/panel.test.ts):
 * entries from windows and events, rows and sections, small things folded,
 * rule scopes and the plain-words "why". No runtime imports: helpers that need the rest of the app
 * (app names, title cleanup) are passed in.
 */
import type { BreakdownFilter, Card, CategoryDef, Entry, MdEvent, Segment, Source, WindowDetail } from "../api";
import { deviceOf, thingKey, thingName } from "../things.ts";

export const MIN = 60_000;
/** Things under this much time fold into one "N small things" row. */
export const SMALL_UNDER = 10 * MIN;

export type Label = { category: string; project: string | null };
/** A breakdown entry, plus the exact runs it was seen in when the panel knows them (a block). */
export type PEntry = Entry & {
  spans?: [number, number][];
  estimated?: boolean;
  /** How sure the label is (0 to 1), when the panel knows. */
  confidence?: number;
  /** Steps and other counted events. */
  value?: number;
  /** The place or workout's source line. */
  detail?: string | null;
};

/* ---------- words and numbers ---------- */

/** Durations and "when" come from bdText (the words the trunk's tests pin down): "<1m", "4 times, 10:07 to 22:55". */
export { whenText, sightings } from "../bdText.ts";

/**
 * Durations as the Home tiles write them, so a panel and the tile that opened it read the same:
 * "4h 10m", "4h", "49m", and "<1m" for anything under a minute.
 */
export function dur(ms: number) {
  const m = Math.round(Math.max(0, ms) / 60_000);
  if (m < 1) return "<1m";
  const h = Math.floor(m / 60);
  const r = m % 60;
  return h ? (r ? `${h}h ${r}m` : `${h}h`) : `${m}m`;
}

export function hhmm(ts: number) {
  const d = new Date(ts);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

/** "13:45 to 14:35"; an end at the day's end reads 24:00. */
export function clockRange(a: number, b: number, dayEnd?: number) {
  return `${hhmm(a)} to ${dayEnd != null && b >= dayEnd ? "24:00" : hhmm(b)}`;
}

const WORDS = ["No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten"];
export const countWord = (n: number) => WORDS[n] ?? String(n);
export const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

export function catName(id: string, cats: CategoryDef[]) {
  if (id === "away" || id === "untracked") return "Screen-free";
  return cats.find((c) => c.id === id)?.name ?? id.charAt(0).toUpperCase() + id.slice(1);
}

/** "Work · Acme", "Play". */
export const labelName = (l: Label, cats: CategoryDef[]) => `${catName(l.category, cats)}${l.project ? ` · ${l.project}` : ""}`;
/** What a label pill says: the project when there is one, "Sort" for unsorted time. */
export const pillText = (l: Label, cats: CategoryDef[]) => (l.category === "unsorted" ? "Sort" : (l.project ?? catName(l.category, cats)));

export const labelKey = (l: Label) => `${l.category}\u001f${l.project ?? ""}`;
export const sameLabel = (a: Label, b: Label) => a.category === b.category && (a.project ?? null) === (b.project ?? null);
export const labelOf = (e: Label): Label => ({ category: e.category, project: e.project ?? null });

/** The categories a label can be moved to, in menu order (Work, Play, Other, then yours). */
export function pickableCategories(cats: CategoryDef[]) {
  const skip = new Set(["sleep", "untracked", "unsorted", "away"]);
  const order = ["work", "play", "other"];
  return cats
    .filter((c) => c.kind === "exclusive" && !skip.has(c.id))
    .sort((a, b) => (order.indexOf(a.id) + 1 || 99) - (order.indexOf(b.id) + 1 || 99));
}

/* ---------- entries ---------- */

/** The title as it tells windows apart: a window with no title yet (the first second of a new
 * window) and one titled just the app's name ("Orca" in Orca) are the same thing, so they are one
 * row, never two rows that both read "Orca". */
export function titleKey(w: { title?: string | null; app_name: string }): string {
  const t = (w.title ?? "").trim();
  return t.toLowerCase() === w.app_name.trim().toLowerCase() ? "" : t;
}

/** A block's windows as entries: one per window identity and label, clipped to the block, with each run kept. */
export function entriesFromWindows(ws: WindowDetail[], start: number, end: number): PEntry[] {
  const out = new Map<string, PEntry>();
  for (const { window: w, label, estimated } of [...ws].sort((a, b) => a.window.start - b.window.start)) {
    const a = Math.max(w.start, start);
    const b = Math.min(w.end, end);
    if (b <= a) continue;
    const key = [w.bundle_id, titleKey(w), w.domain ?? "", w.project ?? "", w.account ?? "", label.category, label.project ?? ""].join("\u001f");
    const e = out.get(key);
    if (e) {
      e.ms += b - a;
      e.window_ids.push(w.id);
      e.first = Math.min(e.first, a);
      e.last = Math.max(e.last, b);
      e.spans!.push([a, b]);
      e.times = e.spans!.length;
      e.estimated ||= !!estimated;
    } else
      out.set(key, {
        key,
        label: [w.app_name, w.title ?? w.domain ?? ""].filter(Boolean).join(" · "),
        app: w.app_name,
        bundle_id: w.bundle_id,
        domain: w.domain,
        title: w.title,
        project_folder: w.project,
        account: w.account,
        category: label.category,
        project: label.project,
        source: label.source,
        why: label.why,
        confidence: label.confidence,
        ms: b - a,
        window_ids: [w.id],
        first: a,
        last: b,
        kind: "window",
        spans: [[a, b]],
        times: 1,
        estimated: !!estimated,
      });
  }
  return [...out.values()].sort((x, y) => y.ms - x.ms);
}

/** Event kinds as entry kinds (the same names the Mac's breakdown uses). */
const EVENT_KIND: Record<string, string> = {
  "phone.app": "iphone",
  "phone.usage": "iphone",
  "phone.chat": "call",
  "tv.app": "tv",
  call: "call",
  "mic.in_use": "call",
  "calendar.event": "calendar",
  "place.visit": "place",
  "health.workout": "workout",
  "health.steps": "steps",
  "health.sleep": "sleep",
};

/** Screen Time categories as the day reads them (day.rs). */
export function usageCategory(label: string) {
  const l = label.toLowerCase();
  if (l.includes("product") || l.includes("work") || l.includes("developer")) return "work";
  if (l.includes("social") || l.includes("game") || l.includes("entertain")) return "play";
  return "other";
}

/** Union of intervals, in ms. */
function covered(iv: [number, number][]) {
  const s = [...iv].sort((x, y) => x[0] - y[0]);
  let ms = 0;
  let cur: [number, number] | null = null;
  for (const [a, b] of s) {
    if (cur && a <= cur[1]) cur[1] = Math.max(cur[1], b);
    else {
      if (cur) ms += cur[1] - cur[0];
      cur = [a, b];
    }
  }
  return cur ? ms + cur[1] - cur[0] : ms;
}

/**
 * A block's events as entries: iPhone and TV apps, calls, places, workouts and steps, one row per
 * kind and name, clipped to the block; overlapping samples count once.
 */
export function entriesFromEvents(events: MdEvent[], start: number, end: number): PEntry[] {
  const out = new Map<string, PEntry>();
  for (const ev of events) {
    const kind = EVENT_KIND[ev.kind] ?? (ev.kind.startsWith("calendar.") ? "calendar" : null);
    if (!kind) continue;
    const a = Math.max(ev.start, start);
    const b = Math.min(ev.end, end);
    if (b <= a && kind !== "steps") continue;
    const [raw, cat] = (ev.label ?? "").split("|").map((x) => x.trim());
    const src = ev.source?.trim() || null;
    const name =
      kind === "iphone" ? raw || src || "iPhone app"
      : kind === "tv" ? raw || "TV"
      : kind === "call" ? (ev.kind === "mic.in_use" ? src || raw || "Microphone" : raw && raw.toLowerCase() !== "call" ? raw : src || "Call")
      : kind === "steps" ? "Steps"
      : kind === "place" ? raw || "A place"
      : kind === "workout" ? raw || "Workout"
      : kind === "sleep" ? "Sleep"
      : raw || "Calendar";
    const category = cat || (ev.kind === "phone.usage" ? usageCategory(raw) : kind === "call" || kind === "calendar" ? "people" : kind === "workout" || kind === "steps" ? "move" : kind === "sleep" ? "sleep" : kind === "tv" ? "play" : "other");
    const key = `${kind}\u001f${name}\u001f${category}`;
    const e = out.get(key);
    if (e) {
      if (b > a) e.spans!.push([a, b]);
      e.first = Math.min(e.first, a);
      e.last = Math.max(e.last, b);
      e.value = (e.value ?? 0) + (ev.value ?? 0);
    } else
      out.set(key, {
        key,
        label: name,
        app: name,
        bundle_id: ev.kind === "phone.app" && src ? src : `myday.${kind}`,
        domain: null,
        title: name,
        project_folder: null,
        account: null,
        category,
        project: null,
        source: "catalog",
        why: kind === "iphone" ? "iPhone Screen Time" : kind === "tv" ? "TV app time" : ev.kind === "phone.chat" ? "A chat app on the iPhone" : kind === "call" ? "A call" : "",
        ms: 0,
        window_ids: [],
        first: a,
        last: Math.max(a, b),
        kind,
        // Screen Time by category names no app, so it takes no app rule.
        app_id: ev.kind === "phone.app" ? src : null,
        spans: b > a ? [[a, b]] : [],
        value: ev.value ?? 0,
        detail: kind === "workout" || kind === "place" ? src : null,
      });
  }
  for (const e of out.values()) {
    e.ms = covered(e.spans ?? []);
    e.times = e.spans?.length ?? 0;
  }
  return [...out.values()].sort((x, y) => y.ms - x.ms);
}

/** Entries of several days as one list: the same window identity and label adds up. */
export function mergeEntries(lists: PEntry[][]): PEntry[] {
  const out = new Map<string, PEntry>();
  for (const list of lists)
    for (const e of list) {
      const o = out.get(e.key);
      if (!o) {
        out.set(e.key, { ...e, window_ids: [...e.window_ids], spans: e.spans ? [...e.spans] : undefined });
        continue;
      }
      o.ms += e.ms;
      o.window_ids = [...new Set([...o.window_ids, ...e.window_ids])];
      o.first = Math.min(o.first, e.first);
      o.last = Math.max(o.last, e.last);
      if (o.spans || e.spans) o.spans = [...(o.spans ?? []), ...(e.spans ?? [])];
      o.times = (o.times || o.window_ids.length) + (e.times || e.window_ids.length);
    }
  return [...out.values()].sort((x, y) => y.ms - x.ms);
}

/**
 * How an entry can be relabeled, if at all: a Mac window is fixed by its windows; an iPhone app
 * gets a rule for the app (made on the Mac); a TV app that ran in one stretch gets a block over
 * that stretch. Sleep, steps, places, workouts and calls keep their source's say.
 */
export type Mover = "windows" | "iphone-rule" | "tv-block";
export function moverOf(e: PEntry, mobile: boolean): Mover | null {
  const k = e.kind ?? "window";
  if (k === "window") return e.window_ids.length ? "windows" : null;
  if (k === "iphone") return e.app_id && !mobile ? "iphone-rule" : null;
  if (k === "tv") return !mobile && e.last - e.first <= e.ms + 2 * MIN ? "tv-block" : null;
  return null;
}

/** Fresh entries with the moved rows put back where they were (their windows are not shown twice). */
export function withMoved(fresh: PEntry[], moved: PEntry[]): PEntry[] {
  if (!moved.length) return fresh;
  const ids = new Set(moved.flatMap((e) => e.window_ids));
  const keys = new Set(moved.map((e) => e.key));
  return [...fresh.filter((e) => !keys.has(e.key) && !e.window_ids.some((id) => ids.has(id))), ...moved];
}

/* ---------- labels over many entries ---------- */

export type Summary = { top: Label | null; parts: { label: Label; ms: number }[]; mixed: boolean; ms: number };

/** The label with the most time, every label with its time, and whether they disagree. */
export function summarize(entries: Pick<PEntry, "category" | "project" | "ms">[]): Summary {
  const m = new Map<string, { label: Label; ms: number }>();
  for (const e of entries) {
    const k = labelKey(e);
    const o = m.get(k) ?? { label: labelOf(e), ms: 0 };
    o.ms += e.ms;
    m.set(k, o);
  }
  const parts = [...m.values()].sort((a, b) => b.ms - a.ms);
  return { top: parts[0]?.label ?? null, parts, mixed: parts.length > 1, ms: parts.reduce((a, p) => a + p.ms, 0) };
}

/** The source and reason that decided most of these entries' time, with how sure it was. */
export function decider(entries: PEntry[]): { source: Source; why: string; confidence: number } | null {
  const m = new Map<string, { source: Source; why: string; ms: number; conf: number }>();
  for (const e of entries) {
    const k = `${e.source}\u001f${e.why}`;
    const o = m.get(k) ?? { source: e.source, why: e.why, ms: 0, conf: 1 };
    o.ms += e.ms;
    if (e.confidence != null) o.conf = Math.min(o.conf, e.confidence);
    m.set(k, o);
  }
  const best = [...m.values()].sort((a, b) => b.ms - a.ms)[0];
  return best ? { source: best.source, why: best.why, confidence: best.conf } : null;
}

/* ---------- rows and sections ---------- */

export type Icon = { domain?: string | null; bundle?: string; name: string; kind?: string };
/** One thing before grouping: a site with its app, an app, an iPhone app, a file of an app. */
/** `group`: the label it is filed under, when not its own (a row moved this session stays where it was). */
export type Seed = { key: string; name: string; sub: string; device: string; icon: Icon; entries: PEntry[]; group?: Label; part?: PartId };
/** `parts`: only on a small-things row, the things it holds, largest first, each a row of its own. */
export type Row = Seed & { ms: number; small: boolean; parts?: Row[] };
export type Section = { key: string; title: string | null; project?: string | null; device?: string; part?: PartId; hours?: string; ms: number; rows: Row[] };

/* ---------- parts of the day ---------- */

export type PartId = "night" | "morning" | "afternoon" | "evening" | "late" | "spread";
/** The day's chapters, by local hour: [id, name, from, to, the words for "most of it, ..."]. */
export const PARTS: { id: PartId; name: string; from: number; to: number; hours: string; most: string }[] = [
  { id: "night", name: "Night", from: 0, to: 6, hours: "before 6:00", most: "in the night" },
  { id: "morning", name: "Morning", from: 6, to: 12, hours: "6:00 to noon", most: "in the morning" },
  { id: "afternoon", name: "Afternoon", from: 12, to: 18, hours: "noon to 18:00", most: "in the afternoon" },
  { id: "evening", name: "Evening", from: 18, to: 22, hours: "18:00 to 22:00", most: "after dinner" },
  { id: "late", name: "Late", from: 22, to: 24, hours: "after 22:00", most: "late in the evening" },
];
const SPREAD = { id: "spread" as const, name: "Here and there", hours: "across the day" };

const hourOf = (t: number) => {
  const d = new Date(t);
  return d.getHours() + d.getMinutes() / 60;
};
/** The part a moment falls in. */
export const partAt = (t: number): PartId => (PARTS.find((p) => hourOf(t) >= p.from && hourOf(t) < p.to) ?? PARTS[4]).id;

/**
 * The chapter of an entry: the part holding 60% or more of its time (from its spans, else its
 * first moment). Time spread over several parts is "Here and there".
 */
export function partOf(e: PEntry): PartId {
  const spans = e.spans?.length ? e.spans : [[e.first, Math.max(e.first + 1, e.last)] as [number, number]];
  const by = new Map<PartId, number>();
  let all = 0;
  for (const [a, b] of spans) {
    // Walk the span hour by hour so a long one counts in each part it crosses.
    for (let t = a; t < b; ) {
      const next = Math.min(b, new Date(t).setMinutes(60, 0, 0));
      by.set(partAt(t), (by.get(partAt(t)) ?? 0) + (next - t));
      all += next - t;
      t = next;
    }
  }
  const top = [...by].sort((x, y) => y[1] - x[1])[0];
  return !top || top[1] >= all * 0.6 ? (top?.[0] ?? partAt(e.first)) : "spread";
}

export const partName = (id: PartId) => (id === "spread" ? SPREAD.name : PARTS.find((p) => p.id === id)!.name);

/** "most of it, after dinner": the biggest stretch of a day's band, merged over gaps under 30 minutes. */
export function biggestStretch(band: { start: number; end: number }[]): { start: number; end: number; words: string } | null {
  const runs: { start: number; end: number; ms: number }[] = [];
  for (const s of [...band].sort((a, b) => a.start - b.start)) {
    const last = runs.at(-1);
    if (last && s.start - last.end < 30 * 60_000) {
      last.end = Math.max(last.end, s.end);
      last.ms += s.end - s.start;
    } else runs.push({ start: s.start, end: s.end, ms: s.end - s.start });
  }
  const all = runs.reduce((a, r) => a + r.ms, 0);
  const top = runs.sort((a, b) => b.ms - a.ms)[0];
  if (!top || runs.length < 2 || top.ms < all * 0.4) return null;
  const words = PARTS.find((p) => p.id === partAt((top.start + top.end) / 2))!.most;
  return { start: top.start, end: top.end, words: top.ms >= all * 0.5 ? `most of it, ${words}` : words };
}

const DEVICE_TITLE: Record<string, string> = { mac: "On this Mac", iphone: "On iPhone", tv: "On the TV", calls: "Calls", calendar: "Calendar", places: "Places", workouts: "Workouts", sleep: "Sleep", added: "Added by you", none: "Nothing recorded" };
export const deviceTitle = (id: string) => DEVICE_TITLE[id] ?? id;

const msOf = (es: { ms: number }[]) => es.reduce((a, e) => a + e.ms, 0);

/** "Notion Calendar 3m · Loom 2m · 2 more". */
export function smallText(parts: { name: string; ms: number }[], shown = 3) {
  const head = parts.slice(0, shown).map((p) => `${p.name} ${dur(p.ms)}`);
  return [...head, ...(parts.length > shown ? [`${parts.length - shown} more`] : [])].join(" · ");
}

/** Rows of one group, biggest first; two or more things under ten minutes fold into one row. */
export function foldSmall(groupKey: string, seeds: Seed[], under = SMALL_UNDER, order?: Map<string, number>): Row[] {
  const sorted = seeds.map((s) => ({ ...s, ms: msOf(s.entries), small: false }) as Row).sort((a, b) => b.ms - a.ms);
  const rows = order ? keepOrder(sorted, order) : sorted;
  const small = rows.filter((r) => r.ms < under);
  if (small.length < 2) return rows;
  const parts = small;
  const row: Row = {
    key: `small\u001f${groupKey}`,
    name: `${small.length} small things`,
    sub: smallText(parts),
    device: small[0].device,
    icon: { name: "Small things", kind: "small" },
    entries: small.flatMap((r) => r.entries),
    ms: msOf(small),
    small: true,
    parts,
  };
  return [...rows.filter((r) => r.ms >= under), row];
}

/** Entries as things (a site and its app are one thing), per device. */
export function seedsByThing(entries: PEntry[], sub: (es: PEntry[]) => string = () => ""): Seed[] {
  const by = new Map<string, PEntry[]>();
  for (const e of entries) {
    const k = `${deviceOf(e).id}\u001f${thingKey(e)}\u001f${labelKey(e)}`;
    by.set(k, [...(by.get(k) ?? []), e]);
  }
  return [...by].map(([key, es]) => {
    const thing = key.split("\u001f")[1];
    const name = thingName(thing, es);
    const site = es.find((e) => e.domain);
    const top = [...es].sort((x, y) => y.ms - x.ms)[0];
    return { key, name, sub: sub(es), device: deviceOf(top).id, icon: { domain: site?.domain ?? null, bundle: top.bundle_id, name, kind: top.kind ?? "window" }, entries: es };
  });
}

/** Each entry a row of its own (an app's files, a site's pages), per device. */
export function seedsByEntry(entries: PEntry[], name: (e: PEntry) => string, sub: (e: PEntry) => string = () => ""): Seed[] {
  return entries.map((e) => ({ key: e.key, name: name(e), sub: sub(e), device: deviceOf(e).id, icon: { domain: e.domain, bundle: e.bundle_id, name: e.app, kind: e.kind ?? "window" }, entries: [e] }));
}

/** The label a seed sits under: the one with most of its time. */
const seedLabel = (s: Seed) => s.group ?? summarize(s.entries).top ?? { category: "other", project: null };

export type Grouping = "devices" | "projects" | "parts" | "flat";

/**
 * Seeds into titled sections. Unsorted things go first under "Needs sorting" (when the rest has a
 * label). "projects" groups Work by project with "No project" last; "devices" titles each device
 * only when more than one has time; "flat" is one untitled list.
 */
export function sectionize(seeds: Seed[], how: Grouping, under = SMALL_UNDER, order?: Map<string, number>): Section[] {
  const unsorted = seeds.filter((s) => seedLabel(s).category === "unsorted");
  const rest = seeds.filter((s) => seedLabel(s).category !== "unsorted");
  const out: Section[] = [];
  const sortTitle = unsorted.length && rest.length;
  if (unsorted.length) out.push({ key: "unsorted", title: sortTitle ? "Needs sorting" : null, ms: msOf(unsorted.flatMap((s) => s.entries)), rows: foldSmall("unsorted", unsorted, under, order) });
  const push = (key: string, title: string | null, list: Seed[], extra: Partial<Section> = {}) =>
    list.length && out.push({ key, title, ms: msOf(list.flatMap((s) => s.entries)), rows: foldSmall(key, list, under, order), ...extra });

  if (how === "projects" && rest.some((s) => seedLabel(s).project)) {
    const by = new Map<string, Seed[]>();
    for (const s of rest) {
      const p = seedLabel(s).project ?? "";
      by.set(p, [...(by.get(p) ?? []), s]);
    }
    const order = [...by].sort((a, b) => (a[0] === "" ? 1 : b[0] === "" ? -1 : msOf(b[1].flatMap((s) => s.entries)) - msOf(a[1].flatMap((s) => s.entries))));
    for (const [p, list] of order) push(`p:${p}`, p || "No project", list, { project: p || null });
    return out;
  }
  if (how === "parts") {
    // Chapters of the day, in order; inside each, things in the order they happened.
    const ids: PartId[] = [...PARTS.map((p) => p.id), "spread"];
    const firstOf = (x: Seed) => Math.min(...x.entries.map((e) => e.first));
    for (const id of ids) {
      const list = rest.filter((x) => (x.part ?? "spread") === id).sort((a, b) => firstOf(a) - firstOf(b));
      if (order) for (const x of list) if (!order.has(x.key)) order.set(x.key, order.size);
      const rows = foldSmall(`part:${id}`, list, under, order);
      const shown = order ? rows : [...rows.filter((r) => !r.small).sort((a, b) => firstOf(a) - firstOf(b)), ...rows.filter((r) => r.small)];
      if (list.length) out.push({ key: `part:${id}`, title: partName(id), part: id, hours: id === "spread" ? SPREAD.hours : PARTS.find((p) => p.id === id)!.hours, ms: msOf(list.flatMap((x) => x.entries)), rows: shown });
    }
    return out;
  }
  if (how === "devices") {
    const by = new Map<string, Seed[]>();
    for (const s of rest) by.set(s.device, [...(by.get(s.device) ?? []), s]);
    const order = [...by].sort((a, b) => msOf(b[1].flatMap((s) => s.entries)) - msOf(a[1].flatMap((s) => s.entries)));
    const titled = order.length > 1;
    for (const [d, list] of order) push(`d:${d}`, titled ? deviceTitle(d) : sortTitle ? "Sorted" : null, list, { device: d });
    return out;
  }
  push("all", sortTitle ? "Sorted" : null, rest);
  return out;
}

/** Text as the end of a sentence, with one full stop. */
export const fullStop = (t: string) => `${t.trim().replace(/\.+$/, "")}.`;


/* ---------- rules ---------- */

export type Scope = { key: string; label: string; subject: string; hint: string; when: { app?: string; domain?: string; account?: string; project?: string; title?: string } };

const tilde = (p: string) => p.replace(/^\/Users\/[^/]+/, "~");
const one = <T>(xs: T[]) => (new Set(xs).size === 1 ? xs[0] : null);
const hostOf = (d: string) => d.replace(/^https?:\/\//, "").replace(/^www\./, "").split("/")[0];

/**
 * What "Every time for ..." can match, widest first, from what all these entries share: a site
 * (all of it, its pages with this title, or in this profile), or an app (in a folder, an account,
 * all of it, or titles with this text). Empty when the entries have nothing in common to name.
 */
export function ruleScopes(entries: PEntry[], h: { appName?: (bundle: string) => string; title?: (e: PEntry) => string } = {}): Scope[] {
  const ws = entries.filter((e) => (e.kind ?? "window") === "window");
  if (!ws.length || ws.length !== entries.length) return [];
  const domain = one(ws.map((e) => e.domain));
  const bundle = one(ws.map((e) => e.bundle_id));
  const account = one(ws.map((e) => e.account));
  const folder = one(ws.map((e) => e.project_folder));
  const title = ws.length === 1 ? (h.title?.(ws[0]) ?? ws[0].title ?? "").trim() : "";
  const app = bundle ? (h.appName?.(bundle) ?? ws[0].app) : "";
  const out: Scope[] = [];
  if (domain) {
    const host = hostOf(domain);
    out.push({ key: "site", label: `The site ${host}`, subject: host, hint: `Everything on ${host}.`, when: { domain } });
    if (title && title !== host) out.push({ key: "site-title", label: `Only pages with "${title}"`, subject: `${host} pages with "${title}"`, hint: `Just these pages on ${host}.`, when: { domain, title } });
    if (account) out.push({ key: "site-account", label: `${host} in your ${account} profile`, subject: `${host} in ${account}`, hint: `Leaves your other profiles alone.`, when: { domain, account } });
    return out;
  }
  if (!bundle || ws.some((e) => e.domain)) return out;
  if (folder) out.push({ key: "folder", label: `The folder ${tilde(folder)}`, subject: `the folder ${tilde(folder)}`, hint: `Any app working in this folder.`, when: { project: folder } });
  if (account) out.push({ key: "account", label: `${app} in ${account}`, subject: `${app} in ${account}`, hint: `Leaves your other ${app} accounts alone.`, when: { app: bundle, account } });
  out.push({ key: "app", label: `All of ${app}`, subject: app, hint: `Everything in ${app}.`, when: { app: bundle } });
  if (title && title !== app) out.push({ key: "title", label: `${app} titles with "${title}"`, subject: `"${title}" in ${app}`, hint: `Only windows whose title has this.`, when: { app: bundle, title } });
  return out;
}

/* ---------- why, in words ---------- */

/** "Rule: Slack workspace Acme" without the "Rule:". */
export const bare = (why: string) => why.replace(/^(Your edit|Edit|Rule|AI|Ai|Learned|Classifier|Catalog|Default)\s*:\s*/i, "").replace(/\.$/, "") || why;

export function sureWords(c: number) {
  const pct = Math.round(Math.max(0, Math.min(1, c)) * 100);
  return `${c >= 0.9 ? "very sure" : c >= 0.7 ? "fairly sure" : c >= 0.5 ? "not very sure" : "unsure"} (${pct}%)`;
}

/** Whether a "why" is an app's own App Store category, not MyDay's list. */
export const declaredWhy = (why: string | null | undefined) => / calls itself (a|an|this) /.test(why ?? "");

/** One plain sentence for why time got its label: "Acme, because of your rule: folder ~/code/acme." */
export function whyText(d: { source: Source; why: string; confidence: number }, label: string, humanize: (s: string) => string = (s) => s) {
  const why = humanize(bare(d.why));
  const reason = why && why.toLowerCase() !== d.source && why !== "Your edit" ? why : "";
  const sure = ` MyDay was ${sureWords(d.confidence)}.`;
  switch (d.source) {
    case "edit":
      return `${label}, because you set it.`;
    case "rule":
      return `${label}, because of your rule${reason ? `: ${reason}` : ""}.`;
    case "learned":
      return `${label}, learned from your changes${reason ? `: ${reason}` : ""}.${sure}`;
    case "ai":
      return `${label}, MyDay's best guess${reason ? `: ${reason}` : ""}.${sure}`;
    case "classifier":
      return `${label}, from patterns in your past days${reason ? `: ${reason}` : ""}.${sure}`;
    case "catalog":
      // An app on no list that says what it is ("Orca calls itself a developer tool").
      if (declaredWhy(d.why)) return `${label}, because ${bare(d.why).split("; ")[0]}.${sure}`;
      return `${label}, from MyDay's list of apps and sites${reason ? `: ${reason}` : ""}.`;
    default:
      return `${label} by default: nothing else said otherwise.`;
  }
}

/** Who decides, highest first: the first one that has something to say wins. */
export const DECIDERS: [Source, string][] = [
  ["edit", "Your own changes"],
  ["rule", "Your rules"],
  ["ai", "MyDay's guess from what is on screen"],
  ["learned", "What MyDay learned from your changes"],
  ["classifier", "Patterns in your past days"],
  ["catalog", "MyDay's list of apps and sites"],
  ["default", "The default"],
];

/* ---------- selection ---------- */

/** A click on `key` in `order`: shift selects the range from the anchor, otherwise it toggles. */
export function selectTo(sel: ReadonlySet<string>, order: string[], key: string, anchor: string | null, range: boolean): Set<string> {
  const n = new Set(sel);
  const i = order.indexOf(key);
  const a = anchor ? order.indexOf(anchor) : -1;
  if (range && a >= 0 && i >= 0) {
    const on = !sel.has(key) || sel.has(anchor!);
    for (let x = Math.min(a, i); x <= Math.max(a, i); x++) on ? n.add(order[x]) : n.delete(order[x]);
    return n;
  }
  n.has(key) ? n.delete(key) : n.add(key);
  return n;
}

/* ---------- days ---------- */

/** Local midnights cutting [start, end) into days: [start, d1, d2, ..., end]. */
export function dayEdges(start: number, end: number): number[] {
  const out = [start];
  const d = new Date(start);
  for (let x = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1).getTime(); x < end; ) {
    out.push(x);
    const n = new Date(x);
    x = new Date(n.getFullYear(), n.getMonth(), n.getDate() + 1).getTime();
  }
  out.push(end);
  return out;
}

/* ---------- targets ---------- */

/**
 * What the panel shows: a stretch of the day (a band block, a journal card, a lane segment, a gap
 * to add time to), or a total over a range (a category, project, app or site; a day or a week).
 */
export type PanelTarget = {
  start: number;
  end: number;
  title?: string;
  /** A total: what to break down. Absent for a stretch of the day. */
  filter?: BreakdownFilter;
  color?: string;
  /** "today", "Mon 7 Dec to Sun 13 Dec": what "Delete from ..." says. */
  rangeLabel?: string;
  card?: Card;
  lane?: string;
  seg?: Segment;
  /** Open with the Add time form. */
  add?: boolean;
};

export type TargetKind = "block" | "category" | "project" | "app" | "site";
export function kindOf(t: Pick<PanelTarget, "filter">): TargetKind {
  const f = t.filter;
  if (!f) return "block";
  if (f.domain) return "site";
  if (f.app) return "app";
  if (f.project) return "project";
  return "category";
}
/** More than a day: rows name their day, the header draws day bars. */
export const isRange = (t: Pick<PanelTarget, "start" | "end">) => t.end - t.start > 26 * 3_600_000;

/** First-seen order: a row keeps its place across refreshes; new rows follow, biggest first. */
export function keepOrder<T extends { key: string; ms: number }>(rows: T[], order: Map<string, number>): T[] {
  for (const r of [...rows].sort((a, b) => b.ms - a.ms)) if (!order.has(r.key)) order.set(r.key, order.size);
  return [...rows].sort((a, b) => order.get(a.key)! - order.get(b.key)!);
}

/** Per day totals of a multi-day list, for honest day bars: [{start, ms}]. */
export function dayTotals(edges: number[], lists: PEntry[][]) {
  return lists.map((l, i) => ({ start: edges[i], end: edges[i + 1], ms: l.reduce((a, e) => a + e.ms, 0) }));
}

/** People added over a block (removable), and whether anything already puts People there (a call). */
export function peopleState(added: { id: string; category: string; start: number; end: number }[] | undefined, lanes: { id: string; segments: { start: number; end: number }[] }[], start: number, end: number) {
  const ids = (added ?? []).filter((a) => a.category === "people").map((a) => a.id);
  const len = Math.max(1, end - start);
  const overlap = (lanes.find((l) => l.id === "people")?.segments ?? []).reduce((s0, g) => s0 + Math.max(0, Math.min(g.end, end) - Math.max(g.start, start)), 0);
  return { ids, on: ids.length > 0 || overlap >= len / 2 };
}

/** Local midnight before `ts`, and the one after. */
export function dayOf(ts: number) {
  const d = new Date(ts);
  return { start: new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime(), end: new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1).getTime() };
}
