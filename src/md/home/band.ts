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

/**
 * The day in 10-minute slots, each taking the category that held most of it, then merged into
 * runs. Slivers under a slot disappear into their neighbours. `moves` are the day's workouts
 * (`moveSpans`): they show as Move where no device saw anything.
 */
export function smooth(ribbon: Piece[], start: number, end: number, slotMin = 10, moves: Span[] = []): Run[] {
  const slot = slotMin * MIN;
  const runs: Run[] = [];
  const parts = withMoves(ribbon, moves);
  for (let t = start; t < end; t += slot) {
    const acc = new Map<string, number>();
    for (const s of parts) {
      const o = Math.min(s.end, t + slot) - Math.max(s.start, t);
      if (o > 0) acc.set(s.category, (acc.get(s.category) ?? 0) + o);
    }
    let best = "untracked";
    let bms = 0;
    for (const [c, ms] of acc) if (c !== "untracked" && ms > bms) [best, bms] = [c, ms];
    if (bms < slot * 0.25) best = "untracked";
    const last = runs[runs.length - 1];
    if (last && last.category === best) last.end = t + slot;
    else runs.push({ start: t, end: t + slot, category: best });
  }
  // A lone slot between two of the same reads as noise: fold it in. Never into Away, though: ten
  // minutes of work between two away stretches is the one thing that happened there, and folding
  // it drew real work as time nobody can account for (8 Dec: 11:20, 12:50 and 17:10 went grey).
  for (let i = 1; i < runs.length - 1; i++) {
    const r = runs[i];
    const around = runs[i - 1].category;
    if (r.end - r.start <= slot && around === runs[i + 1].category && around !== "untracked") {
      runs[i - 1].end = runs[i + 1].end;
      runs.splice(i, 2);
      i--;
    }
  }
  return runs;
}
