// The late-sleep notice's words (src/md/phone/lateSleep.ts). Run with `npm test` (node --test).
import { test } from "node:test";
import assert from "node:assert/strict";
import { lateSleepCopy, lateSleepGuide, type LateSleep } from "../src/md/phone/lateSleep.ts";

const garmin = (cause: LateSleep["cause"] = "wearable_app"): LateSleep => ({ brand: "Garmin", guide: "garmin", app: "Connect", cause });

test("the cause leads: Background App Refresh for the wearable's app, by name", () => {
  const c = lateSleepCopy(garmin());
  assert.equal(c.title, "Last night's sleep isn't in yet");
  assert.equal(c.body, "Connect, your Garmin app, needs Background App Refresh on to send your night to Apple Health. For now it arrives when you open Connect.");
  assert.deepEqual(c.guide, { label: "How to turn it on", url: "https://trymyday.com/guides/garmin.html#background-refresh" });
  assert.equal(c.settings, false, "MyDay cannot open another app's settings");
});

test("an app named like its brand is not said twice", () => {
  const c = lateSleepCopy({ brand: "Whoop", guide: "whoop", app: "WHOOP", cause: "wearable_app" });
  assert.equal(c.body, "The Whoop app needs Background App Refresh on to send your night to Apple Health. For now it arrives when you open the Whoop app.");
});

test("when MyDay is refused too, the iPhone's own switch or Low Power Mode is the cause", () => {
  const off = lateSleepCopy(garmin("refresh_off"));
  assert.match(off.body, /^Background App Refresh looks off on this iPhone, so Connect, your Garmin app, can't send your night to Apple Health\. Turn it on in Settings, under General\./);
  assert.equal(off.settings, true);
  const low = lateSleepCopy(garmin("low_power"));
  assert.match(low.body, /^Low Power Mode pauses Background App Refresh, so Connect, your Garmin app, can't send/);
  assert.equal(low.settings, false);
  assert.equal(low.guide.label, "Read the guide");
  assert.equal(off.guide.label, "How to turn it on");
  const restricted = lateSleepCopy(garmin("refresh_restricted"));
  assert.match(restricted.body, /^Background App Refresh is restricted on this iPhone/);
  assert.equal(restricted.settings, false);
});

test("a brand without a guide of its own gets the guides' Background App Refresh part", () => {
  assert.equal(lateSleepGuide({ brand: "Polar", guide: null, app: "Polar Flow", cause: "wearable_app" }), "https://trymyday.com/guides/#background-refresh");
});

test("the words carry no long dashes", () => {
  for (const cause of ["wearable_app", "low_power", "refresh_off", "refresh_restricted"] as const) {
    const c = lateSleepCopy(garmin(cause));
    assert.doesNotMatch(c.title + c.body + c.guide.label, new RegExp(`[${String.fromCharCode(0x2013, 0x2014)}]`));
  }
});
