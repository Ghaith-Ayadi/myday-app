// The chips beside the date (src/md/home/chips.ts). Run with `npm test` (node --test).
import { test } from "node:test";
import assert from "node:assert/strict";
import { settleWords, sortDue, sourceChips, SORT_AGAIN_MS, STALE } from "../src/md/home/chips.ts";
import type { DayView } from "../src/md/api.ts";

const MIN = 60_000;
const HOUR = 60 * MIN;
/** A time on 8 Dec 2026, local. */
const at = (h: number, m = 0) => new Date(2026, 11, 8, h, m).getTime();
const NOW = at(21, 3);

type Src = NonNullable<DayView["sources"]>[number];
const src = (kind: Src["kind"], name: string, t: number): Src => ({ kind, name, at: t });
const MAC = { id: "mac-1", kind: "mac", name: "Studio Mac", last_seen: NOW };

function day(over: Partial<DayView> = {}, settling = true): DayView {
  const start = at(0);
  return {
    date: "2026-12-08",
    day: { start, end: start + 24 * HOUR, length_ms: 24 * HOUR, ribbon: [], lanes: [], totals: [], projects: [], cards: [], settling, elapsed_ms: NOW - start },
    categories: [],
    projects: [],
    unsure_blocks: 0,
    unsure_ms: 0,
    is_today: true,
    devices: [MAC],
    ...over,
  } as DayView;
}

const texts = (v: DayView, onPhone = false, now = NOW) => sourceChips(v, now, onPhone).map((c) => c.text);
const chip = (v: DayView, kind: string, onPhone = false, now = NOW) => sourceChips(v, now, onPhone).find((c) => c.kind === kind)!;

test("three chips in order, each with its own time", () => {
  const v = day({
    sorted_at: at(21, 1),
    sources: [src("computer", "Studio Mac", at(21, 1)), src("phone", "Pocket iPhone", at(20, 53)), src("phone_apps", "iPhone app time", at(20, 7)), src("tv", "Den TV", at(20, 40))],
  });
  assert.deepEqual(texts(v), ["Computer · sorted 21:01", "Phone · synced 20:53", "TV · synced 20:40"]);
  assert.deepEqual(
    sourceChips(v, NOW).map((c) => c.warn),
    [false, false, false],
  );
});

test("app time is a note on the Phone chip, never a time of its own", () => {
  // 8 Dec: the one pill read "Sorted until 20:07" at 21:03 because iOS last sent app time at 20:07.
  const v = day({ sorted_at: at(21, 1), sources: [src("phone", "Pocket iPhone", at(20, 53)), src("phone_apps", "iPhone app time", at(20, 7))] });
  assert.equal(texts(v).some((t) => t.includes("20:07")), false);
  assert.equal(chip(v, "phone").why, "Pocket iPhone last synced with this Mac at 20:53. App time up to 20:07; iOS sends it about hourly.");
  assert.equal(chip(v, "phone").warn, false);
});

test("no chip for a device the person does not have", () => {
  // A Mac alone: one chip.
  assert.deepEqual(texts(day({ sorted_at: at(21, 1), sources: [src("computer", "Studio Mac", at(21, 1))] })), ["Computer · sorted 21:01"]);
  // No TV in use: no TV chip.
  assert.deepEqual(texts(day({ sorted_at: at(21, 1), sources: [src("phone", "Pocket iPhone", at(20, 53))] })), ["Computer · sorted 21:01", "Phone · synced 20:53"]);
  // No iPhone app, but macOS hands over the iPhone's app time: still a phone.
  const appsOnly = day({ sorted_at: at(21, 1), sources: [src("phone_apps", "iPhone app time", at(20, 7))] });
  assert.deepEqual(texts(appsOnly), ["Computer · sorted 21:01", "Phone · synced 20:07"]);
  assert.equal(chip(appsOnly, "phone").warn, false);
});

test("a chip turns orange only when its device is clearly stale", () => {
  const v = (phone: number, tv: number, sorted: number) => day({ sorted_at: sorted, sources: [src("phone", "Pocket iPhone", phone), src("tv", "Den TV", tv)] });
  // Just inside each limit: all fine.
  const ok = v(NOW - STALE.phone, NOW - STALE.tv, NOW - STALE.computer);
  assert.deepEqual(sourceChips(ok, NOW).map((c) => c.warn), [false, false, false]);
  // Just past it.
  const late = v(NOW - STALE.phone - 1, NOW - STALE.tv - 1, NOW - STALE.computer - 1);
  assert.deepEqual(sourceChips(late, NOW).map((c) => c.warn), [true, true, true]);
  // A phone 40 minutes quiet (lying on the desk) is not a warning; the old pill's limit was 30.
  assert.equal(chip(v(NOW - 40 * MIN, NOW, NOW), "phone").warn, false);
  // Stale: the note says what to do, in place of the app time note.
  const stale = day({ sorted_at: NOW, sources: [src("phone", "Pocket iPhone", at(17, 56)), src("phone_apps", "iPhone app time", at(20, 7))] });
  assert.equal(chip(stale, "phone").text, "Phone · synced 17:56");
  assert.equal(chip(stale, "phone").why, "Pocket iPhone last synced with this Mac at 17:56. Open MyDay on the iPhone to send the rest.");
});

test("a Mac that has not sorted yet says so, and an older time says its day", () => {
  const never = day({ sorted_at: null, sources: [] });
  assert.deepEqual(texts(never), ["Computer · not sorted yet"]);
  assert.equal(chip(never, "computer").warn, true);
  const old = day({ sorted_at: NOW, sources: [src("phone", "Pocket iPhone", new Date(2026, 11, 7, 22, 10).getTime())] });
  assert.equal(chip(old, "phone").text, "Phone · synced yesterday 22:10");
  const older = day({ sorted_at: NOW, sources: [src("phone", "Pocket iPhone", new Date(2026, 10, 21, 18, 5).getTime())] });
  assert.equal(chip(older, "phone").text, "Phone · synced 21 Nov 18:05");
});

test("several TVs make one chip, the latest read, with the others in its note", () => {
  const v = day({ sorted_at: NOW, sources: [src("tv", "Den TV", at(20, 10)), src("tv", "Attic TV", at(20, 40))] });
  assert.equal(chip(v, "tv").text, "TV · synced 20:40");
  assert.equal(chip(v, "tv").why, "Attic TV was last read at 20:40. MyDay reads it every 15 minutes while it is on. Also Den TV at 20:10.");
});

test("on the iPhone: the Mac's view, the phone's own last sync, the TV the Mac read", () => {
  const v = day({
    from_mac_at: at(21, 0),
    phone_synced_at: at(21, 2),
    sorted_at: at(20, 51),
    sources: [src("computer", "Studio Mac", at(20, 51)), src("phone", "Pocket iPhone", at(20, 53)), src("phone_apps", "iPhone app time", at(20, 7)), src("tv", "Den TV", at(20, 40))],
  });
  // The Computer chip is when the Mac made the view on screen; the Phone chip is the phone's own
  // knowledge, fresher than what the Mac's view says about it.
  assert.deepEqual(texts(v, true), ["Computer · sorted 21:00", "Phone · synced 21:02", "TV · synced 20:40"]);
  assert.equal(chip(v, "computer", true).why, "Your day as Studio Mac sorted it at 21:00. It sends a fresh one every 5 minutes while it is awake and on this Wi-Fi.");
  assert.equal(chip(v, "phone", true).why, "This iPhone last synced with the Mac at 21:02. App time up to 20:07; iOS sends it about hourly.");
  // A Mac view more than 15 minutes old is the Computer chip turning orange (no pill beside it).
  const behind = day({ from_mac_at: NOW - STALE.macView - 1, phone_synced_at: NOW });
  assert.equal(chip(behind, "computer", true).warn, true);
  // No Mac view yet: no Computer chip (the "Waiting for the Mac" pill says it).
  assert.deepEqual(texts(day({ phone_synced_at: at(21, 2) }), true), ["Phone · synced 21:02"]);
});

test("a view from a Mac of before the chips still shows", () => {
  // On the iPhone: no `sources`, no `sorted_at`; the phone's own two times are enough.
  const old = day({ sorted_until: at(20, 7), settle: [{ name: "Pocket iPhone", at: at(20, 53) }], from_mac_at: at(21, 0), phone_synced_at: at(21, 2) });
  assert.deepEqual(texts(old, true), ["Computer · sorted 21:00", "Phone · synced 21:02"]);
  // On a Mac (its own build always has them): the devices list stands in for the phone.
  const mac = day({ devices: [MAC, { id: "iphone-1", kind: "iphone", name: "Pocket iPhone", last_seen: at(20, 53) }] });
  assert.deepEqual(texts(mac), ["Computer · not sorted yet", "Phone · synced 20:53"]);
  assert.equal(settleWords(old, NOW), "sorted until 20:07");
});

test("a settled past day has no chips; one still settling has", () => {
  const past = (settling: boolean) => day({ is_today: false, sorted_at: settling ? at(21, 1) : null, sources: settling ? [src("phone", "Pocket iPhone", at(20, 53))] : [] }, settling);
  assert.deepEqual(texts(past(false)), []);
  assert.deepEqual(texts(past(true)), ["Computer · sorted 21:01", "Phone · synced 20:53"]);
  assert.equal(settleWords(past(false), NOW), "settled");
});

test("the menu bar's footer follows the chips", () => {
  assert.equal(settleWords(day({ sorted_at: at(21, 1), sources: [] }), NOW), "sorted 21:01");
  assert.equal(settleWords(day({ sorted_at: null, sources: [] }), NOW), "not sorted yet");
});

test("opening the app sorts again after 10 minutes, and when there was no sort", () => {
  assert.equal(SORT_AGAIN_MS, 10 * MIN);
  assert.equal(sortDue(null, NOW), true);
  assert.equal(sortDue(undefined, NOW), true);
  assert.equal(sortDue(NOW - 9 * MIN, NOW), false);
  assert.equal(sortDue(NOW - 10 * MIN, NOW), false);
  assert.equal(sortDue(NOW - 10 * MIN - 1, NOW), true);
  // A clock that was set back cannot hold the next sort off.
  assert.equal(sortDue(NOW + HOUR, NOW), true);
});

test("each chip carries the time it shows, so a click can tell whether its device moved", () => {
  // 10 Dec: a click on the Phone chip ran the Computer's sort and said "Sorting…" on Computer.
  // The Phone chip now fetches the phone alone and compares its own time before and after.
  const v = day({ sorted_at: at(21, 1), sources: [src("phone", "Pocket iPhone", at(20, 53)), src("tv", "Den TV", at(20, 40))] });
  assert.deepEqual(
    sourceChips(v, NOW).map((c) => [c.kind, c.at]),
    [["computer", at(21, 1)], ["phone", at(20, 53)], ["tv", at(20, 40)]],
  );
  assert.equal(chip(day({ sources: [] }), "computer").at, null);
  assert.equal(chip(day({ from_mac_at: at(21, 0), phone_synced_at: at(20, 50) }), "phone", true).at, at(20, 50));
});
