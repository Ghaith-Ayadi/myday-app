/**
 * Pausing tracking: the `paused_until` setting holds the moment tracking starts again (Unix ms,
 * 0 = not paused). "Until I turn it back on" stores a moment far ahead (the end of year 9999), so the
 * capture loop, the sync and every reader keep their plain `now < paused_until` check.
 */

/** "Until I turn it back on": 31 Dec 9999. */
export const PAUSE_FOREVER = 253_402_300_799_000;

const MIN = 60_000;

/** The next local midnight after `from`. */
function endOfDay(from: Date) {
  return new Date(from.getFullYear(), from.getMonth(), from.getDate() + 1).getTime();
}
/** The next Monday 00:00 after `from` (weeks start on Monday everywhere in MyDay). */
function endOfWeek(from: Date) {
  const daysLeft = 7 - ((from.getDay() + 6) % 7);
  return new Date(from.getFullYear(), from.getMonth(), from.getDate() + daysLeft).getTime();
}

/** The choices in the Pause menu, each giving the moment tracking resumes. */
export const PAUSE_CHOICES: { key: string; label: string; until: (now: number) => number }[] = [
  { key: "15m", label: "For 15 minutes", until: (n) => n + 15 * MIN },
  { key: "30m", label: "For half an hour", until: (n) => n + 30 * MIN },
  { key: "1h", label: "For 1 hour", until: (n) => n + 60 * MIN },
  { key: "2h", label: "For 2 hours", until: (n) => n + 120 * MIN },
  { key: "today", label: "For today", until: (n) => endOfDay(new Date(n)) },
  { key: "week", label: "For this week", until: (n) => endOfWeek(new Date(n)) },
  { key: "forever", label: "Until I turn it back on", until: () => PAUSE_FOREVER },
];

function hm(ts: number) {
  const d = new Date(ts);
  return `${d.getHours()}:${String(d.getMinutes()).padStart(2, "0")}`;
}

/** "Paused until 15:30", "until midnight", "until 9:00 tomorrow", "until Monday", "until you resume". */
export function pausedWords(until: number, now = Date.now()) {
  if (until >= PAUSE_FOREVER) return "Paused until you resume";
  const midnight = endOfDay(new Date(now));
  if (until < midnight) return `Paused until ${hm(until)}`;
  if (until === midnight) return "Paused until midnight";
  if (until < midnight + 24 * 60 * MIN) return `Paused until ${hm(until)} tomorrow`;
  const d = new Date(until);
  const day = d.toLocaleDateString("en-GB", { weekday: "long" });
  return d.getHours() === 0 && d.getMinutes() === 0 ? `Paused until ${day}` : `Paused until ${day} ${hm(until)}`;
}
