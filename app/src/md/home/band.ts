/**
 * The day's band: the ribbon without the confetti. Plain data in, plain data out (no React, no
 * app imports), so `npm test` can run it: tests/band.test.ts.
 */
import type { Lane, Segment } from "../api";

const MIN = 60_000;

export type Run = { start: number; end: number; category: string };
export type Span = { start: number; end: number };
type Piece = Pick<Segment, "start" | "end" | "category">;

/** The day's workouts: the Body lane's Move pieces (Apple Health, or time you marked as Move). */
export function moveSpans(lanes: Pick<Lane, "id" | "segments">[]): Segment[] {
  return (lanes.find((l) => l.id === "body")?.segments ?? []).filter((s) => s.category === "move" && s.end > s.start);
}

/**
 * Move is an overlay: it rides on whatever the devices saw. A workout away from every device
 * rides on nothing, so the band drew it as Away, and an hour at the gym read as an hour nobody
 * can account for. Here the untracked time under a workout becomes "move", so it can win its slot
 * like any category. Time a device did see keeps its own category: a workout logged while a Mac
 * window was in front changes nothing.
 */
function withMoves(ribbon: Piece[], moves: Span[]): Piece[] {
  if (moves.length === 0) return ribbon;
  const sorted = [...moves].sort((a, b) => a.start - b.start);
  const out: Piece[] = [];
  for (const s of ribbon) {
    if (s.category !== "untracked") {
      out.push(s);
      continue;
    }
    let at = s.start;
    for (const m of sorted) {
      const a = Math.max(m.start, at);
      const b = Math.min(m.end, s.end);
      if (b <= a) continue;
      if (a > at) out.push({ start: at, end: a, category: "untracked" });
      out.push({ start: a, end: b, category: "move" });
      at = b;
    }
    if (at < s.end) out.push({ start: at, end: s.end, category: "untracked" });
  }
  return out;
}

/** A stretch of one category this long or longer is drawn at its real edges, never smoothed. */
const SOLID_SLOTS = 1.5;
/** Other things shorter than this inside a stretch do not break it (a glance at a chat). */
const BLIP = 2 * MIN;

/**
 * Stretches of one category that are long enough to be real: pieces of the same category joined
 * across interruptions shorter than `BLIP`, kept when they last `SOLID_SLOTS` slots or more.
 * Untracked never counts.
 */
function solids(parts: Piece[], slot: number): Run[] {
  const out: Run[] = [];
  let cur: Run | null = null;
  const close = () => {
    if (cur && cur.category !== "untracked" && cur.end - cur.start >= slot * SOLID_SLOTS) out.push(cur);
  };
  for (const p of [...parts].sort((a, b) => a.start - b.start)) {
    if (p.end <= p.start) continue;
    if (cur && p.category === cur.category && p.start - cur.end < BLIP) {
      cur.end = Math.max(cur.end, p.end);
      continue;
    }
    // A short piece of something else may only be a blip inside the current stretch.
    if (cur && p.category !== cur.category && p.end - p.start < BLIP) continue;
    close();
    cur = { start: p.start, end: p.end, category: p.category };
  }
  close();
  return out;
}

/** `from`..`to` in slots, each taking the category that held most of it (the last may be short). */
function slots(parts: Piece[], from: number, to: number, slot: number): Run[] {
  const runs: Run[] = [];
  for (let t = from; t < to; t += slot) {
    const e = Math.min(t + slot, to);
    const acc = new Map<string, number>();
    for (const s of parts) {
      const o = Math.min(s.end, e) - Math.max(s.start, t);
      if (o > 0) acc.set(s.category, (acc.get(s.category) ?? 0) + o);
    }
    let best = "untracked";
    let bms = 0;
    for (const [c, ms] of acc) if (c !== "untracked" && ms > bms) [best, bms] = [c, ms];
    if (bms < (e - t) * 0.25) best = "untracked";
    runs.push({ start: t, end: e, category: best });
  }
  return runs;
}

/**
 * The day as runs of one category. A stretch of one category that lasts a slot and a half or
 * more (`solids`) is drawn at its real edges; the time between such stretches goes in
 * `slotMin`-minute slots, each taking the category that held most of it, so slivers disappear
 * into their neighbours. `moves` are the day's workouts (`moveSpans`): they show as Move where no
 * device saw anything.
 *
 * Why the solid stretches (12 Dec): 19 minutes of work from 09:56 to 10:15 straddled three
 * slots, lost two of them to the Play around it and then the third as a "lone slot", so real
 * work was drawn as Play.
 */
export function smooth(ribbon: Piece[], start: number, end: number, slotMin = 10, moves: Span[] = []): Run[] {
  const slot = slotMin * MIN;
  const parts = withMoves(ribbon, moves)
    .map((p) => ({ ...p, start: Math.max(p.start, start), end: Math.min(p.end, end) }))
    .filter((p) => p.end > p.start);
  const solid = solids(parts, slot);
  const pieces: (Run & { solid?: boolean })[] = [];
  let at = start;
  for (const s of solid) {
    if (s.start > at) pieces.push(...slots(parts, at, s.start, slot));
    pieces.push({ ...s, solid: true });
    at = s.end;
  }
  if (at < end) pieces.push(...slots(parts, at, end, slot));
  // Join neighbours of one category.
  const runs: (Run & { solid?: boolean })[] = [];
  for (const p of pieces) {
    const last = runs[runs.length - 1];
    if (last && last.category === p.category) {
      last.end = p.end;
      last.solid = last.solid || p.solid;
    } else runs.push({ ...p });
  }
  // A lone short run between two of the same reads as noise: fold it in. Never a solid stretch,
  // and never into Away: ten minutes of work between two away stretches is the one thing that
  // happened there (8 Dec: 11:20, 12:50 and 17:10 went grey).
  for (let i = 1; i < runs.length - 1; i++) {
    const r = runs[i];
    const around = runs[i - 1].category;
    if (!r.solid && r.end - r.start <= slot && around === runs[i + 1].category && around !== "untracked") {
      runs[i - 1].end = runs[i + 1].end;
      runs[i - 1].solid = runs[i - 1].solid || runs[i + 1].solid;
      runs.splice(i, 2);
      i--;
    }
  }
  return runs.map(({ start, end, category }) => ({ start, end, category }));
}
