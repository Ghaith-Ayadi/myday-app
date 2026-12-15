// The words for an estimated night (src/md/sleepSource.ts). Run with `npm test` (node --test).
import { test } from "node:test";
import assert from "node:assert/strict";
import { sleepWords } from "../src/md/sleepSource.ts";

/** Today at hh:mm, local. */
const at = (hm: string) => {
  const [h, m] = hm.split(":").map(Number);
  const d = new Date(2026, 11, 9, h, m);
  return d.getTime();
};

test("a night says each side's device: last use before, first use after", () => {
  const w = sleepWords(
    { start: at("01:17"), end: at("07:49"), uses: [{ device: "mac", last: at("01:17"), first: at("11:27") }, { device: "motion", last: null, first: at("07:49") }], level: 3 },
    "01:17-07:49",
    true,
  );
  assert.equal(w.sub, "Last use: Mac 01:17 · First use: iPhone 07:49");
  assert.equal(w.note, null);
});

test("an iPhone behind says so plainly, with the time it stopped", () => {
  const w = sleepWords(
    { start: at("01:17"), end: at("11:27"), uses: [{ device: "mac", last: at("01:17"), first: at("11:27") }], behind: [{ device: "iphone", since: at("01:10") }], doubtful: true },
    "01:17-11:27",
    true,
  );
  assert.equal(w.sub, "Last use: Mac 01:17 · First use: Mac 11:27");
  assert.equal(w.note, "Your iPhone hasn't synced with the Mac since 01:10, so this may end too late. Over 10 hours, probably missing data from a device.");
});

test("the iPhone waiting on the Mac names the Mac", () => {
  const w = sleepWords({ start: at("23:00"), end: at("07:00"), uses: [{ device: "motion", last: at("23:00"), first: at("07:00") }], behind: [{ device: "mac", since: at("22:30") }] }, "23:00-07:00", true);
  assert.equal(w.note, "Your Mac hasn't synced with this iPhone since 22:30, so this may end too late.");
});

test("a night from an older build keeps the old line", () => {
  assert.deepEqual(sleepWords({ start: at("01:17"), end: at("11:27") }, "01:17-11:27", true), { sub: "No Mac or iPhone use 01:17-11:27", note: null });
  assert.equal(sleepWords({ start: 0, end: 1 }, "until 07:00", false).sub, "No Mac use until 07:00");
});

test("no wording ever mentions browser history", () => {
  const w = sleepWords({ start: at("01:17"), end: at("11:27"), uses: [{ device: "iphone", last: at("01:00"), first: null }], behind: [{ device: "motion", since: at("01:00") }], doubtful: true }, "x", true);
  assert.ok(!/browser history/i.test(`${w.sub} ${w.note}`));
  assert.equal(w.sub, "Last use: iPhone 01:00");
});
