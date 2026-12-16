// The onboarding's branching (src/md/onboardingFlow.ts). Run with `npm test` (node --test).
import { test } from "node:test";
import assert from "node:assert/strict";
import { IPHONE_APP_URL, MAC_STEPS, macSteps, phoneSteps, PLACES_ON, watchStep } from "../src/md/onboardingFlow.ts";

const watch = { brand: "Apple Watch" };
const garmin = { brand: "Garmin" };

test("Health on and no watch or ring seen: ask", () => {
  assert.equal(watchStep("granted", []), "ask");
});

test("Health on and a device seen: skip, nothing said", () => {
  assert.equal(watchStep("granted", [watch]), "skip");
  assert.equal(watchStep("granted", [watch, garmin]), "skip");
});

test("Health denied, not asked or unavailable: skip, nothing to go on", () => {
  for (const h of ["denied", "unknown", "unavailable", null, undefined] as const) assert.equal(watchStep(h, []), "skip", String(h));
});

test("Health on but the device list could not be read: skip rather than guess", () => {
  assert.equal(watchStep("granted", null), "skip");
});

test("the watch step comes right after Health, only when asked", () => {
  const places = PLACES_ON ? ["location"] : [];
  assert.deepEqual(phoneSteps(true), ["hi", "pair", "health", "watch", ...places]);
  assert.deepEqual(phoneSteps(false), ["hi", "pair", "health", ...places]);
});

test("the Mac comes second, before any permission", () => {
  assert.equal(phoneSteps(true)[1], "pair");
  assert.ok(phoneSteps(true).indexOf("pair") < phoneSteps(true).indexOf("health"));
});

test("Places is pulled: setup does not ask for Location", () => {
  assert.equal(PLACES_ON, false);
  assert.ok(!phoneSteps(true).includes("location") && !phoneSteps(false).includes("location"));
});

test("Your iPhone is a Mac step right after permissions", () => {
  const steps = macSteps(false);
  assert.equal(steps.indexOf("iphone"), steps.indexOf("perms") + 1);
  assert.equal(steps.at(-1), "projects");
});

test("Windows walks no permissions and pairs no iPhone", () => {
  assert.deepEqual(macSteps(true), ["intro", "claude", "projects"]);
});

test("no level step and no Quick check in the Mac onboarding", () => {
  assert.ok(!MAC_STEPS.some((s) => /level|quick|check/i.test(s)));
});

test("the iPhone app link is the public TestFlight, https", () => {
  assert.match(IPHONE_APP_URL, /^https:\/\/testflight\.apple\.com\/join\/\w+$/);
});

test("onboarding never asks about app reports: the switch lives in Settings", () => {
  assert.ok(!MAC_STEPS.some((s) => /telemetry|report|share/i.test(s)));
});
