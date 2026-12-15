/**
 * Shared data shaping for the two home-screen explorations (home-a.html, home-b.html).
 * Nothing here is wired into the app yet: these pages exist so the options can be compared on
 * real data (through `?api=http://127.0.0.1:1432`) before one of them replaces the Day tab.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useBackfillRefresh } from "../Backfill";
import { md, type Card, type DayView, type Entry, type Segment } from "../api";
import { hostOf, siteNames } from "../logos";
import { errText, localDate, parseDate, shiftDate, useVisibleInterval } from "../ui";
import { sortDue, sourceChips, stamp, SORT_AGAIN_MS, type ChipKind } from "./chips";

export const MIN = 60_000;
export const HOUR = 60 * MIN;

/** "4h 10m", "4h", "49m", rounded to the minute. */
export function dur(ms: number) {
  const m = Math.round(Math.max(0, ms) / MIN);
  if (m < 1) return "<1m";
  const h = Math.floor(m / 60);
  const r = m % 60;
  return h ? (r ? `${h}h ${r}m` : `${h}h`) : `${m}m`;
}
/** "4.5 hours" style, for sentences. */
export function durWords(ms: number) {
  const m = Math.round(ms / MIN);
  if (m < 60) return `${m} minute${m === 1 ? "" : "s"}`;
  const h = Math.round((m / 60) * 2) / 2;
  return `${String(h).replace(".5", "½")} hour${h === 1 ? "" : "s"}`;
}
export { clock, settleWords, sortDue, sourceChips, SORT_AGAIN_MS, type ChipKind, type SourceChip } from "./chips";

/** A pill beside the date that is not a device chip: a warning, with its explanation. */
export type StatusPill = { text: string; why: string; warn?: boolean };

/**
 * The pills beside the chips (`sourceChips`: Computer, Phone, TV), for what a chip cannot say.
 * - On the iPhone: "Can't reach the Mac", with why, when its last sync reached no Mac; "Waiting
 *   for the Mac" when the Mac has not sent today yet. (A Mac view that is old is the Computer
 *   chip turning orange, and a quiet iPhone is the Phone chip: neither is said twice.)
 * - "still settling": a past day that can still change, where there is no chip to say so (the
 *   iPhone's own view of a day the Mac has not sent).
 */
export function statusPills(view: DayView, onPhone = false, now = Date.now()): StatusPill[] {
  const out: StatusPill[] = [];
  if (!view.is_today && view.day.settling && sourceChips(view, now, onPhone).length === 0) {
    out.push({ text: "still settling", why: "Data from the iPhone and Health can still arrive until tomorrow morning." });
  }
  if (onPhone) {
    const at = view.from_mac_at;
    const why = view.mac_unreachable;
    if (why && view.is_today) {
      // Says why instead of waiting in silence: the Mac moved to a new address, Local Network is
      // off, or the phone is on another network.
      const shown = at != null ? ` What you see is the Mac's view from ${stamp(at, now)}.` : "";
      out.push({ text: "Can't reach the Mac", why: `${why}${shown} Make sure both are on the same Wi-Fi, or scan the Mac's code again in Setup.`, warn: true });
    } else if (at == null && view.is_today && view.devices.some((d) => d.kind === "mac")) {
      out.push({ text: "Waiting for the Mac", why: "The Mac has not sent today yet, so this shows only what this iPhone saw (sleep, walks, places, phone time). It sends every 5 minutes while it is awake and online.", warn: true });
    }
  }
  return out;
}

/** The busy guard of the sort: one run at a time, whoever asked (a chip, opening the app, the menu bar). */
let sorting: Promise<boolean> | null = null;
/** No automatic sort before this time: a minute between asks, ten after one that failed. */
let nextAuto = 0;
function sortNow(ifOlderThanMs?: number): Promise<boolean> {
  if (!sorting) {
    sorting = md.settleNow(ifOlderThanMs).finally(() => {
      sorting = null;
    });
  }
  return sorting;
}

/** The chip a click or a run speaks on, and what it says meanwhile. */
type ChipNotes = Partial<Record<ChipKind, string>>;
const BUSY = new Set(["Sorting…", "Syncing…", "Reading…"]);

/**
 * What the chips do when clicked, and the automatic sort behind the Computer chip. Each chip
 * fetches its own device and speaks on itself (Ayadi, 10 Dec: clicking the Phone chip made the
 * Computer chip say "Sorting…"; every chip used to run the Computer's sort and show it there):
 * - computer: `run("computer")` sorts the day, fetching every late source, "Sorting…" meanwhile
 *   ("Couldn't fetch" for 2 s when it failed).
 * - phone: fetches what the iPhone has handed over (its app time from macOS, a sync round),
 *   "Syncing…" meanwhile. The Mac cannot wake the iPhone, so when the chip's time has not moved
 *   it says "Open MyDay on the iPhone" for a few seconds instead of pretending.
 * - tv: reads every TV now, "Reading…" meanwhile.
 *
 * It also sorts again by itself when the app is opened: each time the day is loaded while its
 * window is visible (on opening, on coming back to the front, and each minute it stays there),
 * a sort runs if the last one is more than 10 minutes old (Ayadi, 8 Dec: "every time the user
 * opens the app, sort again if the last time the app was opened was more than 10 min ago". It
 * goes by the last sort, not the last open, so opening every few minutes cannot put it off for
 * ever). The Mac decides (it knows the last sort whatever day is on screen), runs never stack,
 * and a failed one waits ten minutes before the next automatic try.
 */
export function useSort(view: DayView | null, reload: () => Promise<unknown> | void) {
  const [notes, setNotes] = useState<ChipNotes>({});
  const alive = useRef(true);
  const timers = useRef<Partial<Record<ChipKind, number>>>({});
  const viewRef = useRef(view);
  viewRef.current = view;
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      Object.values(timers.current).forEach((t) => window.clearTimeout(t));
    };
  }, []);
  const say = (kind: ChipKind, s: string | null, forMs?: number) => {
    if (!alive.current) return;
    window.clearTimeout(timers.current[kind]);
    setNotes((n) => ({ ...n, [kind]: s ?? undefined }));
    if (s && forMs) timers.current[kind] = window.setTimeout(() => alive.current && setNotes((n) => ({ ...n, [kind]: undefined })), forMs);
  };
  /** The time a chip shows in a view (the one just loaded when `reload` hands it back). */
  const chipAt = (v: unknown, kind: ChipKind) => {
    const dv = v && typeof v === "object" && "day" in v ? (v as DayView) : viewRef.current;
    return dv ? (sourceChips(dv, Date.now()).find((c) => c.kind === kind)?.at ?? null) : null;
  };
  const go = async (auto: boolean, show: boolean) => {
    if (sorting && auto) return;
    if (show) say("computer", "Sorting…");
    try {
      const ran = await sortNow(auto ? SORT_AGAIN_MS : undefined);
      if (ran || !auto) await reload();
      say("computer", null);
    } catch {
      if (auto) nextAuto = Date.now() + SORT_AGAIN_MS;
      say("computer", show ? "Couldn't fetch" : null, 2000);
    }
  };
  const phone = async () => {
    const before = chipAt(viewRef.current, "phone");
    say("phone", "Syncing…");
    // A Mac build without `phone_fetch` fails here: the reload still shows what has arrived.
    await md.phoneFetch().catch(() => undefined);
    const after = chipAt(await reload(), "phone");
    if (after != null && (before == null || after > before)) say("phone", null);
    else say("phone", "Open MyDay on the iPhone", 4000);
  };
  const tv = async () => {
    say("tv", "Reading…");
    try {
      await md.tvRefresh(true);
      await reload();
      say("tv", null);
    } catch {
      say("tv", "Couldn't read", 2000);
    }
  };
  const run = (kind: ChipKind = "computer") => {
    if (notes[kind] && BUSY.has(notes[kind]!)) return;
    if (kind === "phone") void phone();
    else if (kind === "tv") void tv();
    else void go(false, true);
  };
  // Coming to the front without having been hidden (another app was over it): load the day,
  // which is what asks for a sort below.
  useEffect(() => {
    const onFocus = () => void reload();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  useEffect(() => {
    if (!view || document.visibilityState !== "visible") return;
    const now = Date.now();
    // Today's view carries the last sort; a settled past day does not, and the Mac is asked.
    const known = view.sorted_at !== undefined && (view.is_today || view.day.settling);
    if (known && !sortDue(view.sorted_at, now)) return;
    if (now < nextAuto) return;
    nextAuto = now + MIN;
    void go(true, known);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view]);
  const busy = (kind: ChipKind) => !!notes[kind] && BUSY.has(notes[kind]!);
  return { notes, busy, run };
}

/** The small glyph before a chip's text: a laptop, a phone, a TV, drawn in the text's colour. */
export function ChipIcon({ kind }: { kind: ChipKind }) {
  const stroke = { fill: "none", stroke: "currentColor", strokeWidth: 1.4, strokeLinecap: "round" as const, strokeLinejoin: "round" as const };
  if (kind === "phone")
    return (
      <svg className="hxa-pill-ico" width="9" height="13" viewBox="0 0 9 13" aria-hidden="true">
        <rect x="0.7" y="0.7" width="7.6" height="11.6" rx="1.8" {...stroke} />
        <rect x="3" y="9.6" width="3" height="1" rx="0.5" fill="currentColor" />
      </svg>
    );
  if (kind === "tv")
    return (
      <svg className="hxa-pill-ico" width="15" height="13" viewBox="0 0 15 13" aria-hidden="true">
        <rect x="0.7" y="0.7" width="13.6" height="8.6" rx="1.6" {...stroke} />
        <path d="M4.5 12.3h6" {...stroke} />
      </svg>
    );
  return (
    <svg className="hxa-pill-ico" width="16" height="13" viewBox="0 0 16 13" aria-hidden="true">
      <rect x="2.7" y="0.7" width="10.6" height="8" rx="1.5" {...stroke} />
      <path d="M0.8 11.6h14.4" {...stroke} />
    </svg>
  );
}

export const cleanLabel = (s: string) =>
  s
    .replace(/‎/g, "")
    .replace(/^(Google Chrome|Safari|Arc|Firefox|Brave Browser|Microsoft Edge) · /, "")
    .replace(/^Claude · Thread: /, "")
    .trim();

/** The day from the hash (#2026-11-21), arrow keys and T to move, refreshed every minute. */
export function useHome(step: (date: string, dir: -1 | 1) => string = (d, dir) => shiftDate(d, dir), keys = true) {
  const read = () => {
    const m = location.hash.match(/(\d{4}-\d{2}-\d{2})/);
    return m ? m[1] : null;
  };
  const [date, setDate] = useState<string | null>(read);
  const [view, setView] = useState<DayView | null>(null);
  const [entries, setEntries] = useState<Entry[]>([]);
  const [err, setErr] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now());
  const today = localDate(new Date());
  const cur = date ?? today;

  useEffect(() => {
    const on = () => setDate(read());
    window.addEventListener("hashchange", on);
    return () => window.removeEventListener("hashchange", on);
  }, []);
  const go = useCallback(
    (d: string | null) => {
      // In the app the Day window lives at #day (and #day/<date>); the preview pages use a bare date.
      const base = location.hash.startsWith("#day") ? "day" : "";
      location.hash = !d || d >= today ? base : base ? `${base}/${d}` : d;
      if (!d || d >= today) setDate(null);
    },
    [today],
  );
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!keys || e.metaKey || e.ctrlKey || e.altKey) return;
      const el = e.target as HTMLElement | null;
      if (el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.tagName === "SELECT" || el.isContentEditable)) return;
      if (document.querySelector(".m-panel, .m-modal-scrim, .m-lightbox")) return;
      if (e.key === "ArrowLeft") go(step(cur, -1));
      else if (e.key === "ArrowRight" && cur < today) go(step(cur, 1));
      else if (e.key === "t" || e.key === "T") go(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [cur, today, go, step, keys]);

  /** Resolves with the new view (null when it could not load). */
  const load = useCallback((): Promise<DayView | null> => {
    setNow(Date.now());
    return md
      .day(date)
      .then((v) => {
        setView(v);
        setErr(null);
        md.breakdown(v.day.start, v.day.end)
          .then(setEntries)
          .catch(() => setEntries([]));
        return v;
      })
      .catch((e) => {
        setErr(errText(e));
        return null;
      });
  }, [date]);
  useEffect(() => {
    load();
  }, [load]);
  useVisibleInterval(load, 60_000, [load]);
  // A backfilled day arriving for the day on screen: reload it (throttled).
  const bf = useBackfillRefresh(parseDate(cur).getTime(), parseDate(shiftDate(cur, 1)).getTime());
  useEffect(() => {
    if (bf > 0) load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bf]);
  return { view, entries, err, now, cur, today, go, reload: load };
}

export function weekday(date: string) {
  return parseDate(date).toLocaleDateString("en-GB", { weekday: "long" });
}
export function longDate(date: string) {
  return parseDate(date).toLocaleDateString("en-GB", { day: "numeric", month: "long" });
}

// The band (the ribbon in 10-minute slots) lives in band.ts, free of React so it can be tested.
export { moveSpans, smooth, type Run } from "./band";

/** A thing you did, with the away time before it and the short bits folded into it. */
export type Moment = { card: Card; title: string; category: string; awayBefore: number; little: Card[] };
export function moments(cards: Card[]): Moment[] {
  const out: Moment[] = [];
  let away = 0;
  for (const c of cards) {
    const len = c.end - c.start;
    if (c.kind === "off" || (c.kind === "break" && c.category === "away")) {
      away += len;
      continue;
    }
    const title = cleanLabel(c.name || "Untitled");
    const prev = out[out.length - 1];
    // Same intent again within the hour, or a blip under 4 minutes: it belongs to the moment before.
    if (prev && len < 4 * MIN) {
      prev.little.push(c);
      away += len;
      continue;
    }
    if (prev && prev.title === title && away < HOUR) {
      prev.little.push(c);
      prev.card = { ...prev.card, end: c.end };
      away = 0;
      continue;
    }
    out.push({ card: c, title, category: c.category === "away" ? "other" : c.category, awayBefore: away, little: [] });
    away = 0;
  }
  return out;
}
export const momentMs = (m: Moment) => m.card.end - m.card.start;

export function partOfDay(ts: number) {
  const h = new Date(ts).getHours();
  if (h < 5) return "Night";
  if (h < 12) return "Morning";
  if (h < 17) return "Afternoon";
  if (h < 21) return "Evening";
  return "Late";
}

const BROWSERS = new Set(["com.google.Chrome", "com.apple.Safari", "company.thebrowser.Browser", "org.mozilla.firefox", "com.brave.Browser", "com.microsoft.edgemac"]);
/** Where attention went: sites instead of "Chrome", apps otherwise, biggest first. */
export type Thing = { key: string; name: string; ms: number; bundle?: string; domain?: string; category: string; tv?: boolean };
export function attention(entries: Entry[]): Thing[] {
  const m = new Map<string, Thing & { cats: Map<string, number> }>();
  for (const e of entries) {
    const isSite = !!e.domain && BROWSERS.has(e.bundle_id);
    const key = isSite ? `s:${hostOf(e.domain!)}` : `a:${e.bundle_id}`;
    const t = m.get(key) ?? {
      key,
      name: isSite ? siteName(hostOf(e.domain!)) : cleanLabel(e.app) || e.bundle_id,
      ms: 0,
      ...(isSite ? { domain: hostOf(e.domain!) } : { bundle: e.bundle_id }),
      category: e.category,
      cats: new Map(),
    };
    t.ms += e.ms;
    t.cats.set(e.category, (t.cats.get(e.category) ?? 0) + e.ms);
    m.set(key, t);
  }
  return [...m.values()]
    .map(({ cats, ...t }) => ({ ...t, category: [...cats].sort((a, b) => b[1] - a[1])[0]?.[0] ?? t.category }))
    .filter((t) => t.name && t.ms >= MIN)
    .sort((a, b) => b.ms - a.ms);
}

/** The day's TV time as things ("YouTube on TV"), from the TV lane (it is not in the Mac's breakdown). */
export function tvThings(view: DayView | null | undefined): Thing[] {
  const by = new Map<string, Thing & { cats: Map<string, number> }>();
  for (const s of view?.day.lanes.find((l) => l.id === "tv")?.segments ?? []) {
    const app = s.label.replace(/ on TV$/i, "").trim();
    if (!app) continue;
    const t = by.get(app) ?? { key: `tv:${app}`, name: `${app} on TV`, ms: 0, bundle: `tv.${app}`, category: s.category, tv: true, cats: new Map() };
    const len = s.end - s.start;
    t.ms += len;
    t.cats.set(s.category, (t.cats.get(s.category) ?? 0) + len);
    by.set(app, t);
  }
  return [...by.values()].map(({ cats, ...t }) => ({ ...t, category: [...cats].sort((a, b) => b[1] - a[1])[0]?.[0] ?? t.category })).filter((t) => t.ms >= MIN);
}

/** Mac apps and sites plus TV apps, biggest first. */
export function attentionAll(entries: Entry[], view: DayView | null | undefined): Thing[] {
  return [...attention(entries), ...tvThings(view)].sort((a, b) => b.ms - a.ms);
}

/** "YouTube" for youtube.com, "Localhost" for a port, the host otherwise. */
function siteName(host: string) {
  const known = siteNames(host)[0];
  if (known) return known;
  if (host.startsWith("localhost")) return `Localhost ${host.split(":")[1] ?? ""}`.trim();
  const bare = host.replace(/\.(com|fr|org|net|io|co|app)$/, "");
  return bare.includes(".") ? host : bare.charAt(0).toUpperCase() + bare.slice(1);
}

/** People from the People lane: names from chat and call titles, plus time on calls. */
export type Person = { name: string; ms: number; via: string };
export function people(view: DayView) {
  const lane = view.day.lanes.find((l) => l.id === "people");
  const byName = new Map<string, Person>();
  let calls = 0;
  let callCount = 0;
  let lastCallEnd = 0;
  for (const s of lane?.segments ?? []) {
    const label = cleanLabel(s.label);
    const len = s.end - s.start;
    if (/\bcall\b/i.test(label)) {
      calls += len;
      if (s.start - lastCallEnd > 10 * MIN) callCount++;
      lastCallEnd = s.end;
      continue;
    }
    const m = label.match(/^(.+?)\s*\|\s*(Messenger|WhatsApp|Instagram|Slack|Telegram)/i);
    // The Mac's labels come without the unread count ("(1) Sam"), but a day the iPhone kept
    // from an older Mac may still carry it: the same person must stay one row.
    const name = m ? m[1].replace(/^\(\d{1,3}\+?\)\s+/, "").replace(/\s+/g, " ").trim() : null;
    const via = m ? m[2] : label;
    if (!name || name.length > 40) continue;
    const key = name.toLocaleLowerCase();
    const p = byName.get(key) ?? { name, ms: 0, via };
    p.ms += len;
    byName.set(key, p);
  }
  const total = view.day.totals.find((t) => t.key === "people")?.ms ?? 0;
  return { total, calls, callCount, who: [...byName.values()].sort((a, b) => b.ms - a.ms) };
}

/** Health writes sleep as many stage samples (core, deep, REM) with the awake bits left out. A
 *  wake-up under this is not shown at all. */
export const WAKE_MIN = 10 * MIN;
/** Sleep pieces further apart than this are two separate sleeps (a night and a nap); anything
 *  shorter is one night with a wake-up in it. */
export const SLEEP_SPLIT = 2 * HOUR;
export type Night = { start: number; end: number; estimated: boolean; asleep: number; wakes: { start: number; end: number }[]; segs: Segment[] };
/** The day's sleep as nights: pieces less than SLEEP_SPLIT apart are one night, and the gaps of
 *  WAKE_MIN or more inside it are its wake-ups. */
export function nights(segs: Segment[]): Night[] {
  const out: Night[] = [];
  for (const s of segs.filter((x) => x.category === "sleep").sort((a, b) => a.start - b.start)) {
    const n = out[out.length - 1];
    if (n && s.start - n.end < SLEEP_SPLIT) {
      if (s.start - n.end >= WAKE_MIN) n.wakes.push({ start: n.end, end: s.start });
      n.asleep += Math.max(0, s.end - Math.max(s.start, n.end));
      n.end = Math.max(n.end, s.end);
      n.estimated = n.estimated && !!s.estimated;
      n.segs.push(s);
    } else out.push({ start: s.start, end: s.end, estimated: !!s.estimated, asleep: s.end - s.start, wakes: [], segs: [s] });
  }
  return out;
}

/** The main sleep of the day: its longest night. */
export function sleepSpan(view: DayView) {
  const all = nights(view.day.lanes.find((l) => l.id === "body")?.segments ?? []);
  const n = all.sort((a, b) => b.asleep - a.asleep)[0];
  return n ? { start: n.start, end: n.end, estimated: n.estimated } : null;
}

export const total = (view: DayView, key: string) => view.day.totals.find((t) => t.key === key)?.ms ?? 0;

/** The headline: what the day was mostly about, in a few words. */
export function headline(view: DayView): { lead: string; mark: string; tail: string; color: string } {
  const work = total(view, "work");
  const play = total(view, "play");
  const ppl = total(view, "people");
  const top = view.day.projects.filter((p) => p.name !== "No project")[0];
  const awake = work + play + ppl + total(view, "other") + total(view, "move");
  const tail = total(view, "sleep") > 8.5 * HOUR ? ", after a long sleep." : view.is_today ? ", so far." : ".";
  if (awake < 30 * MIN) return { lead: "A quiet ", mark: "start", tail: view.is_today ? " to the day." : ".", color: "var(--sleep)" };
  if (work >= play && work >= ppl && top && top.ms > work * 0.45) return { lead: "Mostly ", mark: top.name, tail, color: "var(--work)" };
  if (work >= play && work >= ppl) return { lead: "A ", mark: "working", tail: ` ${weekday(view.date)}${tail}`, color: "var(--work)" };
  if (ppl > play) return { lead: "A day ", mark: "with people", tail, color: "var(--people)" };
  return { lead: "An ", mark: "easy", tail: ` ${weekday(view.date)}${tail}`, color: "var(--play)" };
}

export const CATS = ["work", "play", "people", "move", "sleep", "other"] as const;

export function useMemoView<T>(view: DayView | null, fn: (v: DayView) => T, deps: unknown[] = []): T | null {
  // eslint-disable-next-line react-hooks/exhaustive-deps
  return useMemo(() => (view ? fn(view) : null), [view, ...deps]);
}
