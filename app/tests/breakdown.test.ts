// The breakdown panel's words and grouping: run with `npm test`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { durText, sightings, whenText } from "../src/md/bdText.ts";
import { groupByDevice, intentTotals, MISC_KEY, MISC_UNDER } from "../src/md/things.ts";
import type { Entry } from "../src/md/api.ts";

const S = 1000;
const MIN = 60 * S;
/** A moment of Tuesday 8 Dec 2026, local time. */
const at = (h: number, m: number, s = 0, day = 8) => new Date(2026, 11, day, h, m, s).getTime();

let n = 0;
/** A window row as the Mac sends it: `ids` windows of one app, title and site added up. */
function win(app: string, title: string, ms: number, first: number, last: number, ids = 1, more: Partial<Entry> = {}): Entry {
  const window_ids = Array.from({ length: ids }, () => ++n);
  return { key: `${app}|${title}|${more.domain ?? ""}`, label: title, app, bundle_id: `test.${app.toLowerCase().replace(/\W/g, "")}`, domain: null, title, project_folder: null, account: null, category: "work", project: "Personal", source: "default", why: "", ms, window_ids, first, last, kind: "window", times: ids, ...more };
}
const site = (domain: string, title: string, ms: number, first: number, last: number, ids = 1) => win("Google Chrome", title, ms, first, last, ids, { domain, bundle_id: "com.google.Chrome" });

// a. A row of several sightings never prints first to last as if it were a span.

test("a row that adds up several sightings says how many, and from when to when", () => {
  // Eleven seconds of a calendar in four glances, twelve hours apart.
  const week = win("Notion Calendar", "Dec 7 to 13, 2026", 11 * S, at(10, 7, 28), at(22, 55, 49), 4);
  assert.equal(whenText(week), "4 times, 10:07 to 22:55");
  assert.doesNotMatch(whenText(week), /^\d\d:\d\d-\d\d:\d\d$/);
  const keep = win("Google Keep", "Google Keep", 1991 * S, at(13, 19, 47), at(17, 15, 24), 7);
  assert.equal(whenText(keep), "7 times, 13:19 to 17:15");
});

test("one continuous sighting prints a plain range, or one time inside a minute", () => {
  assert.equal(whenText(site("news.ycombinator.com", "A page read once", 58 * S, at(11, 10, 15), at(11, 11, 13))), "11:10-11:11");
  assert.equal(whenText(win("Framer", "Framer", 2 * S, at(18, 30, 4), at(18, 30, 6))), "18:30");
  // Three windows back to back are one sitting: the time fills the stretch.
  assert.equal(whenText(win("Code", "notes.md", 30 * MIN, at(9, 0), at(9, 30), 3)), "09:00-09:30");
});

test("a row whose count is not known never claims a span or a number", () => {
  // iPhone time from a Mac of before the count: 45 minutes somewhere in fifteen hours.
  const phone: Entry = { ...win("iPhone", "Instagram", 45 * MIN, at(8, 0), at(23, 0)), kind: "iphone", window_ids: [], times: undefined };
  assert.equal(sightings(phone), null);
  assert.equal(whenText(phone), "between 08:00 and 23:00");
  // The same row from a Mac that counts.
  assert.equal(whenText({ ...phone, times: 9 }), "9 times, 08:00 to 23:00");
  // Window rows of before the count are counted by their windows; 0 is "not said", like absent.
  const old = { ...win("Finder", "Finder", 24 * S, at(10, 19), at(23, 3), 7), times: 0 };
  assert.equal(sightings(old), 7);
  assert.equal(whenText(old), "7 times, 10:19 to 23:03");
  // One window with a pause inside: one sighting, and still no span.
  assert.equal(whenText(win("Code", "main.rs", 20 * MIN, at(10, 0), at(12, 0))), "between 10:00 and 12:00");
});

test("a list longer than a day names the day", () => {
  const glance = win("Finder", "Finder", 40 * S, at(10, 19, 0), at(10, 19, 40));
  assert.equal(whenText(glance, true), "Tue 10:19");
  assert.equal(whenText(win("Code", "main.rs", 30 * MIN, at(9, 0), at(9, 30)), true), "Tue 09:00-09:30");
  const week = win("Notion Calendar", "Dec 7 to 13, 2026", 11 * S, at(10, 7, 0, 7), at(22, 55, 0, 9), 11);
  assert.equal(whenText(week), "11 times, Mon 10:07 to Wed 22:55");
  assert.equal(whenText(week, true), "11 times, Mon 10:07 to Wed 22:55");
  // Across midnight in one sitting.
  assert.equal(whenText(win("Code", "main.rs", 20 * MIN, at(23, 50, 0, 8), at(0, 10, 0, 9))), "Tue 23:50 to Wed 00:10");
});

// c. Under a minute reads "<1m", never "0m".

test("time under a minute reads <1m, never 0m", () => {
  assert.equal(durText(2 * S), "<1m");
  assert.equal(durText(29 * S), "<1m");
  assert.equal(durText(59 * S), "<1m");
  assert.equal(durText(60 * S), "1m");
  assert.equal(durText(89 * S), "1m");
  assert.equal(durText(133 * S), "2m");
  assert.equal(durText(1991 * S), "33m");
  assert.equal(durText(75 * MIN), "1h 15m");
  // Only no time at all is 0m.
  assert.equal(durText(0), "0m");
  for (const ms of [1, 500, 2 * S, 31 * S]) assert.notEqual(durText(ms), "0m");
});

// b. Misc opens into its things, largest first, each with its own windows.

/** One project's day as a real one looked: one long thing and a dozen short ones. */
function day(): Entry[] {
  return [
    win("Google Keep", "Google Keep", 1991 * S, at(13, 19, 47), at(17, 15, 24), 7),
    win("Notion Calendar", "Dec 6 to 12, 2026", 133 * S, at(10, 25, 54), at(18, 46, 8), 4),
    win("Notion Calendar", "Dec 7 to 13, 2026", 11 * S, at(10, 7, 28), at(22, 55, 49), 4),
    win("Notion Calendar", "Sam // Lina", 2 * S, at(18, 46, 10), at(18, 46, 12)),
    site("loom.com", "Record a video", 71 * S, at(21, 48), at(22, 3), 5),
    win("Loom", "Loom Recorder Settings", 50 * S, at(21, 45), at(22, 1), 7),
    win("Finder", "Finder", 24 * S, at(10, 19), at(23, 3), 7),
    site("eu.posthog.com", "Settings", 14 * S, at(23, 12), at(23, 23), 2),
    win("UserNotificationCenter", "UserNotificationCenter", 4 * S, at(21, 47, 1), at(21, 47, 5)),
  ];
}

test("Misc holds its things apart, largest first, each with its own windows", () => {
  const [mac] = groupByDevice(day());
  assert.deepEqual(mac.things.map((t) => t.name), ["Google Keep"]);
  const misc = mac.misc!;
  assert.equal(misc.key, MISC_KEY);
  const parts = misc.parts!;
  // Things, not windows: the calendar's three windows are one thing, the Loom site and app one thing.
  assert.deepEqual(parts.map((t) => [t.name, t.ms / S]), [["Notion Calendar", 146], ["Loom", 121], ["Finder", 24], ["Posthog", 14], ["UserNotificationCenter", 4]]);
  for (let i = 1; i < parts.length; i++) assert.ok(parts[i - 1].ms >= parts[i].ms, "largest first");
  for (const p of parts) assert.ok(p.ms < MISC_UNDER);
  // Each thing opens into its own windows, largest first, and names how it was used.
  assert.deepEqual(parts[0].entries.map((e) => e.title), ["Dec 6 to 12, 2026", "Dec 7 to 13, 2026", "Sam // Lina"]);
  assert.deepEqual(parts[1].entries.map((e) => e.title), ["Record a video", "Loom Recorder Settings"]);
  assert.deepEqual(parts[1].via, ["Google Chrome", "Loom app"]);
  assert.equal(parts[1].domain, "loom.com");
  // The row adds up to its things, lists them in that order, and holds nothing else.
  assert.equal(misc.ms, parts.reduce((a, t) => a + t.ms, 0));
  assert.deepEqual(misc.via, parts.map((t) => t.name));
  assert.deepEqual(misc.entries, parts.flatMap((t) => t.entries));
  assert.equal(mac.ms, day().reduce((a, e) => a + e.ms, 0));
});

test("one short thing alone is a row of its own, not a Misc of one", () => {
  const [mac] = groupByDevice(day().slice(0, 2));
  assert.equal(mac.misc, null);
  assert.deepEqual(mac.things.map((t) => t.name), ["Google Keep", "Notion Calendar"]);
});

test("the intent chips still count the things inside Misc", () => {
  const totals = intentTotals([...day(), site("news.ycombinator.com", "Hacker News", 28 * S, at(11, 19), at(15, 31), 4), site("reddit.com", "Reddit", 10 * S, at(12, 0), at(12, 0, 10))]);
  const social = totals.find((i) => i.id === "social")!;
  assert.equal(social.ms, 38 * S);
  assert.equal(totals.reduce((a, i) => a + i.ms, 0), day().reduce((a, e) => a + e.ms, 0) + 38 * S);
});
