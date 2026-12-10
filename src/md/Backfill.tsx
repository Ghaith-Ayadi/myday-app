/**
 * History backfill on the front end: one shared live status, the first-run loader, the small
 * "filling in past days" note, and a throttled refresh for views that show a backfilled range.
 */
import { useEffect, useRef, useState } from "react";
import "@fontsource/bricolage-grotesque/latin-500.css";
import "@fontsource/bricolage-grotesque/latin-600.css";
import "./backfill.css";
import { md, onBackfillProgress, type BackfillStatus } from "./api";
import { parseDate } from "./ui";

// One status for the whole window: the first subscriber fetches it and starts listening.
let current: BackfillStatus | null = null;
let sawRunning = false;
const subs = new Set<(s: BackfillStatus, fresh: string[]) => void>();
let stop: (() => void) | null = null;

function push(s: BackfillStatus) {
  const had = new Set(current?.done_dates ?? []);
  const fresh = s.done_dates.filter((d) => !had.has(d));
  if (s.state === "running" || s.state === "pending") sawRunning = true;
  current = s;
  subs.forEach((f) => f(s, fresh));
}

function start() {
  if (stop) return;
  const un = onBackfillProgress(push);
  let alive = true;
  md.backfillStatus()
    .then((s) => alive && push(s))
    .catch(() => undefined);
  stop = () => {
    alive = false;
    un();
  };
}

function subscribe(f: (s: BackfillStatus, fresh: string[]) => void) {
  subs.add(f);
  start();
  return () => {
    subs.delete(f);
    if (!subs.size) {
      stop?.();
      stop = null;
    }
  };
}

/** The live backfill status, or null until the first answer. */
export function useBackfill(): BackfillStatus | null {
  const [s, setS] = useState<BackfillStatus | null>(current);
  useEffect(() => subscribe((x) => setS(x)), []);
  return s;
}

const active = (s: BackfillStatus | null) => !!s && (s.state === "running" || s.state === "pending");

/**
 * A counter that goes up (at most every `every` ms, 3 s by default) when a day inside [from, to)
 * finishes importing, and once when the run ends. Put it in a data effect's dependencies to refresh
 * that view. Heavy views (Week, Month) pass a longer `every`.
 */
export function useBackfillRefresh(from: number, to: number, every = 3000): number {
  const [tick, setTick] = useState(0);
  const range = useRef({ from, to });
  range.current = { from, to };
  useEffect(() => {
    let timer: number | null = null;
    let last = 0;
    let prev = current?.state;
    const bump = () => {
      timer = null;
      last = Date.now();
      setTick((t) => t + 1);
    };
    const off = subscribe((s, fresh) => {
      const inside = fresh.some((d) => {
        const t = parseDate(d).getTime();
        return t >= range.current.from && t < range.current.to;
      });
      const ended = prev !== s.state && s.state === "done" && sawRunning;
      prev = s.state;
      if (!inside && !ended) return;
      if (timer != null) return;
      timer = window.setTimeout(bump, ended ? 0 : Math.max(0, every - (Date.now() - last)));
    });
    return () => {
      off();
      if (timer != null) window.clearTimeout(timer);
    };
  }, []);
  return tick;
}

const iso = (y: number, m: number, d: number) => `${y}-${String(m + 1).padStart(2, "0")}-${String(d).padStart(2, "0")}`;

/** Start and end (ms) of the week holding a YYYY-MM-DD date, Monday first. */
export function weekSpan(date: string): [number, number] {
  const d = parseDate(date);
  const mon = new Date(d.getFullYear(), d.getMonth(), d.getDate() - ((d.getDay() + 6) % 7));
  return [mon.getTime(), new Date(mon.getFullYear(), mon.getMonth(), mon.getDate() + 7).getTime()];
}

/** Start and end (ms) of the calendar weeks that cover a month. */
export function monthSpan(date: string): [number, number] {
  const d = parseDate(date);
  const last = new Date(d.getFullYear(), d.getMonth() + 1, 0).getDate();
  return [weekSpan(iso(d.getFullYear(), d.getMonth(), 1))[0], weekSpan(iso(d.getFullYear(), d.getMonth(), last))[1]];
}

/**
 * True for a day the history import hasn't reached yet, while it runs. Week and Month show those
 * days as loading instead of empty.
 */
export function usePendingDay(): (date: string) => boolean {
  const s = useBackfill();
  return (date) => {
    // Today is recorded live, so it is never waiting on the import.
    if (!active(s) || date >= localToday() || s!.done_dates.includes(date)) return false;
    if (s!.range_start == null || s!.range_end == null) return s!.state === "pending";
    const t = parseDate(date).getTime();
    return t >= s!.range_start && t < s!.range_end;
  };
}

const localToday = () => {
  const d = new Date();
  return iso(d.getFullYear(), d.getMonth(), d.getDate());
};

/** The line on top of Week and Month while past days are still being read. */
export function BackfillNote() {
  const s = useBackfill();
  if (!active(s)) return null;
  return (
    <p className="m-bf-note" role="status" aria-live="polite">
      <span className="m-bf-dot pulse" aria-hidden="true" />
      <span>
        <b>Still reading your history.</b> Days that are loading fill in on their own ({s!.days_done} of {s!.days_total || 28} done).
      </span>
    </p>
  );
}

/** "estimated" tag for a day that has imported time. */
export function EstimatedTag({ ms, className }: { ms?: number; className?: string }) {
  if (!ms || ms <= 0) return null;
  return (
    <span className={`m-est-tag${className ? ` ${className}` : ""}`} title="Part of this day was estimated from your app and browser history, before MyDay was installed.">
      estimated
    </span>
  );
}
