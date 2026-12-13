// The day's band (src/md/home/band.ts). Run with `npm test` (node --test).
import { test } from "node:test";
import assert from "node:assert/strict";
import { moveSpans, smooth } from "../src/md/home/band.ts";

const MIN = 60_000;
/** Minutes after the start of the day. */
const seg = (from: number, to: number, category: string) => ({ start: from * MIN, end: to * MIN, category });
const runs = (ribbon: ReturnType<typeof seg>[], end: number) => smooth(ribbon, 0, end * MIN).map((r) => [r.start / MIN, r.end / MIN, r.category]);

test("a lone work slot between two away stretches stays work", () => {
  // Away, eight minutes of work, away again: the work is the one thing that happened.
  const got = runs([seg(0, 30, "untracked"), seg(30, 38, "work"), seg(38, 70, "untracked")], 70);
  assert.deepEqual(got, [
    [0, 30, "untracked"],
    [30, 40, "work"],
    [40, 70, "untracked"],
  ]);
});

test("a lone away slot between two work stretches still folds into them", () => {
  const got = runs([seg(0, 30, "work"), seg(30, 40, "untracked"), seg(40, 70, "work")], 70);
  assert.deepEqual(got, [[0, 70, "work"]]);
});

test("a lone slot of another category between two of the same still folds", () => {
  const got = runs([seg(0, 30, "work"), seg(30, 40, "play"), seg(40, 70, "work")], 70);
  assert.deepEqual(got, [[0, 70, "work"]]);
});

test("two slots of something else are not noise", () => {
  const got = runs([seg(0, 30, "work"), seg(30, 50, "play"), seg(50, 70, "work")], 70);
  assert.deepEqual(got, [
    [0, 30, "work"],
    [30, 50, "play"],
    [50, 70, "work"],
  ]);
});

test("a slot takes its biggest tracked category, and under a quarter of it is away", () => {
  // 4 min work + 3 min play in ten: work. Two minutes of anything in ten: away.
  const got = runs([seg(0, 4, "work"), seg(4, 7, "play"), seg(7, 10, "untracked"), seg(10, 12, "play"), seg(12, 20, "untracked")], 20);
  assert.deepEqual(got, [
    [0, 10, "work"],
    [10, 20, "untracked"],
  ]);
});

const withMoves = (ribbon: ReturnType<typeof seg>[], end: number, moves: { start: number; end: number }[]) => smooth(ribbon, 0, end * MIN, 10, moves).map((r) => [r.start / MIN, r.end / MIN, r.category]);
const workout = (from: number, to: number) => ({ start: from * MIN, end: to * MIN });

test("a workout over an away hour draws a Move run", () => {
  // At the Mac until 11:00, a workout 11:05 to 12:05 with every device left behind, back at 12:30.
  const ribbon = [seg(600, 660, "work"), seg(660, 750, "untracked"), seg(750, 780, "work")];
  assert.deepEqual(runs(ribbon, 780).slice(2), [
    [660, 750, "untracked"],
    [750, 780, "work"],
  ]);
  assert.deepEqual(withMoves(ribbon, 780, [workout(665, 725)]), [
    [0, 600, "untracked"],
    [600, 660, "work"],
    [660, 665, "untracked"],
    [665, 725, "move"],
    [725, 750, "untracked"],
    [750, 780, "work"],
  ]);
});

test("a workout while a Mac window is in front changes nothing", () => {
  const ribbon = [seg(0, 60, "work"), seg(60, 90, "untracked")];
  assert.deepEqual(withMoves(ribbon, 90, [workout(10, 50)]), runs(ribbon, 90));
  // Half at the Mac, half away: only the away half turns to Move.
  assert.deepEqual(withMoves(ribbon, 90, [workout(40, 80)]), [
    [0, 60, "work"],
    [60, 80, "move"],
    [80, 90, "untracked"],
  ]);
});

test("the workouts are the Body lane's Move pieces, not its sleep", () => {
  const body = { id: "body", segments: [{ ...seg(0, 420, "sleep"), label: "Sleep" }, { ...seg(665, 725, "move"), label: "Strength" }] };
  const mac = { id: "mac", segments: [{ ...seg(600, 660, "move"), label: "A window you marked Move" }] };
  assert.deepEqual(moveSpans([mac, body]).map((s) => [s.start / MIN, s.end / MIN, s.label]), [[665, 725, "Strength"]]);
  assert.deepEqual(moveSpans([mac]), []);
});

test("real work that straddles slots is not folded into the play around it", () => {
  // 12 Dec: Play until 09:56, work 09:56 to 10:15, Play again. Ten-minute slots split the work
  // 4 / 10 / 5 and the lone work slot was folded away; the work is drawn at its own edges now.
  const got = runs([seg(560, 596, "play"), seg(596, 615, "work"), seg(615, 640, "play")], 640);
  assert.deepEqual(got.slice(1), [
    [560, 596, "play"],
    [596, 615, "work"],
    [615, 640, "play"],
  ]);
});

test("a blip inside a stretch does not break it", () => {
  // Twenty minutes of work with a one-minute glance at a chat in the middle: one work run.
  const got = runs([seg(0, 9, "work"), seg(9, 10, "play"), seg(10, 20, "work")], 20);
  assert.deepEqual(got, [[0, 20, "work"]]);
});
