/** The words of a breakdown row: how long, and when. Pure, so the tests read them. */
import type { Entry } from "./api";

const MIN = 60_000;

/** A duration in a list: time under a minute reads "<1m" (never "0m" for time that was spent), the rest in hours and minutes. */
export function durText(ms: number): string {
  if (ms <= 0) return "0m";
  if (ms < MIN) return "<1m";
  const m = Math.round(ms / MIN);
  const h = Math.floor(m / 60);
  return h ? `${h}h ${String(m % 60).padStart(2, "0")}m` : `${m}m`;
}

type Seen = Pick<Entry, "first" | "last" | "ms" | "window_ids" | "times" | "kind">;

/**
 * How many separate sightings a row adds up: what its Mac counted, else its windows. Null when
 * nothing says (iPhone time or calls from a Mac of before the count).
 */
export function sightings(e: Pick<Entry, "window_ids" | "times" | "kind">): number | null {
  if (e.times && e.times > 0) return e.times;
  return (e.kind ?? "window") === "window" ? Math.max(1, e.window_ids.length) : null;
}

const hm = (ts: number) => {
  const d = new Date(ts);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
};
const weekday = (ts: number) => new Date(ts).toLocaleDateString("en-GB", { weekday: "short" });

/**
 * When a row happened. A row adds up every sighting of one thing, so its first and last moments
 * are a span only when the time fills them: "10:25-10:27" for one sitting, "4 times, 10:25 to
 * 18:46" for several, "between 10:25 and 18:46" when the count is not known. `withDay` names the
 * day too, for a list longer than a day.
 */
export function whenText(e: Seen, withDay = false): string {
  const sameDay = new Date(e.first).toDateString() === new Date(e.last).toDateString();
  const from = `${withDay || !sameDay ? `${weekday(e.first)} ` : ""}${hm(e.first)}`;
  const to = `${sameDay ? "" : `${weekday(e.last)} `}${hm(e.last)}`;
  // Under a minute of the stretch unaccounted for: one sitting, even when it is several windows back to back.
  if (e.last - e.first - e.ms < MIN) return !sameDay ? `${from} to ${to}` : hm(e.first) === hm(e.last) ? from : `${from}-${to}`;
  const n = sightings(e);
  return n != null && n > 1 ? `${n} times, ${from} to ${to}` : `between ${from} and ${to}`;
}
