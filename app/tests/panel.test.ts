import { test } from "node:test";
import assert from "node:assert/strict";
import {
  MIN,
  clockRange,
  dayEdges,
  decider,
  dur,
  entriesFromEvents,
  entriesFromWindows,
  foldSmall,
  isRange,
  keepOrder,
  kindOf,
  peopleState,
  mergeEntries,
  moverOf,
  pickableCategories,
  pillText,
  ruleScopes,
  sectionize,
  seedsByThing,
  selectTo,
  summarize,
  whenText,
  whyText,
  withMoved,
  type PEntry,
  type Seed,
} from "../src/md/panel/model.ts";
import type { CategoryDef, MdEvent, WindowDetail } from "../src/md/api.ts";

const CATS: CategoryDef[] = [
  { id: "work", name: "Work", color: "", kind: "exclusive", builtin: true },
  { id: "play", name: "Play", color: "", kind: "exclusive", builtin: true },
  { id: "other", name: "Other", color: "", kind: "exclusive", builtin: true },
  { id: "sleep", name: "Sleep", color: "", kind: "exclusive", builtin: true },
  { id: "unsorted", name: "Unsorted", color: "", kind: "exclusive", builtin: true },
  { id: "people", name: "People", color: "", kind: "overlay", builtin: true },
  { id: "chores", name: "Chores", color: "", kind: "exclusive", builtin: false },
];

const T0 = new Date(2026, 11, 9, 10, 0).getTime();
const at = (m: number) => T0 + m * MIN;

function win(id: number, a: number, b: number, o: Partial<WindowDetail["window"]> = {}, label: Partial<WindowDetail["label"]> = {}): WindowDetail {
  return {
    window: { id, device_id: "mac", bundle_id: "com.todesktop.230313mzl4w4u92", app_name: "Cursor", title: "model.ts", domain: null, project: "/Users/x/code/acme", account: null, start: at(a), end: at(b), utc_offset_min: 60, ...o },
    label: { category: "work", project: "Acme", confidence: 0.8, source: "rule", why: "Rule: folder ~/code/acme", ...label },
    url: null,
    screen_text: null,
  };
}

function entry(o: Partial<PEntry>): PEntry {
  return { key: "k", label: "x", app: "Cursor", bundle_id: "b", domain: null, title: null, project_folder: null, account: null, category: "work", project: null, source: "rule", why: "", ms: 0, window_ids: [], first: T0, last: T0, kind: "window", ...o };
}

test("durations never say 0m for time that exists", () => {
  assert.equal(dur(20_000), "<1m");
  assert.equal(dur(48 * MIN), "48m");
  assert.equal(dur(65 * MIN), "1h 5m");
  assert.equal(dur(120 * MIN), "2h");
});

test("clock ranges read with 'to' and end the day at 24:00", () => {
  assert.equal(clockRange(at(0), at(50)), "10:00 to 10:50");
  assert.equal(clockRange(at(0), at(900), at(840)), "10:00 to 24:00");
});

test("merged runs say how many times, not a fake range", () => {
  assert.equal(whenText({ first: at(7), last: at(775), ms: 30 * MIN, times: 4, window_ids: [1, 2, 3, 4], kind: "window" }), "4 times, 10:07 to 22:55");
  assert.equal(whenText({ first: at(0), last: at(30), ms: 30 * MIN, window_ids: [1], kind: "window" }), "10:00-10:30");
});

test("windows become entries clipped to the block, one per identity and label", () => {
  const es = entriesFromWindows(
    [win(1, -10, 20), win(2, 30, 40), win(3, 40, 50, { title: "README.md" }), win(4, 50, 70, {}, { category: "play", project: null })],
    at(0),
    at(60),
  );
  const model = es.find((e) => e.title === "model.ts" && e.category === "work")!;
  assert.equal(model.ms, 30 * MIN);
  assert.deepEqual(model.window_ids, [1, 2]);
  assert.equal(model.spans!.length, 2);
  assert.equal(model.times, 2);
  assert.equal(model.first, at(0));
  const play = es.find((e) => e.category === "play")!;
  assert.equal(play.ms, 10 * MIN);
  assert.equal(es[0], model);
});

test("a window with no title yet and one titled just the app's name are one row (Orca, Dec 15)", () => {
  const orca = { bundle_id: "com.stablyai.orca", app_name: "Orca", project: null };
  const es = entriesFromWindows([win(1, 0, 1, { ...orca, title: null }), win(2, 1, 20, { ...orca, title: "Orca" }), win(3, 30, 31, { ...orca, title: "" }), win(4, 31, 50, { ...orca, title: "Orca" })], at(0), at(60));
  assert.equal(es.length, 1);
  assert.equal(es[0].times, 4);
  assert.equal(es[0].ms, 40 * MIN);
  // A real title is still its own row.
  assert.equal(entriesFromWindows([win(1, 0, 10, { ...orca, title: "Orca" }), win(2, 10, 20, { ...orca, title: "myday: fix sleep" })], at(0), at(60)).length, 2);
});

test("an app's own category reads as its reason, not as MyDay's list", () => {
  assert.equal(
    whyText({ source: "catalog", why: "Orca calls itself a developer tool", confidence: 0.7 }, "Work"),
    "Work, because Orca calls itself a developer tool. MyDay was fairly sure (70%).",
  );
  assert.equal(whyText({ source: "catalog", why: "Cursor is building", confidence: 0.9 }, "Work"), "Work, from MyDay's list of apps and sites: Cursor is building.");
});

test("events become entries; overlapping samples count once", () => {
  const ev = (id: string, kind: string, a: number, b: number, label: string | null, source: string | null = null): MdEvent => ({ id, device_id: "p", kind, start: at(a), end: at(b), label, source });
  const es = entriesFromEvents(
    [ev("1", "phone.app", 0, 10, "Instagram|play", "com.burbn.instagram"), ev("2", "phone.app", 5, 15, "Instagram|play", "com.burbn.instagram"), ev("3", "tv.app", 20, 40, "YouTube"), ev("4", "call", 45, 50, null, "FaceTime"), ev("5", "health.sleep", 0, 60, null)],
    at(0),
    at(60),
  );
  const insta = es.find((e) => e.kind === "iphone")!;
  assert.equal(insta.ms, 15 * MIN);
  assert.equal(insta.app_id, "com.burbn.instagram");
  assert.equal(insta.category, "play");
  assert.equal(es.find((e) => e.kind === "tv")!.category, "play");
  const call = es.find((e) => e.kind === "call")!;
  assert.equal(call.label, "FaceTime");
  assert.equal(call.category, "people");
  assert.ok(!es.some((e) => e.kind === "sleep" && e.category !== "sleep"));
});

test("only relabelable rows get a mover", () => {
  assert.equal(moverOf(entry({ window_ids: [1] }), false), "windows");
  assert.equal(moverOf(entry({ kind: "iphone", app_id: "com.x" }), false), "iphone-rule");
  assert.equal(moverOf(entry({ kind: "iphone", app_id: "com.x" }), true), null);
  assert.equal(moverOf(entry({ kind: "tv", first: at(0), last: at(30), ms: 30 * MIN }), false), "tv-block");
  assert.equal(moverOf(entry({ kind: "tv", first: at(0), last: at(300), ms: 30 * MIN }), false), null);
  for (const kind of ["sleep", "steps", "place", "workout", "call"]) assert.equal(moverOf(entry({ kind }), false), null);
});

test("merging days adds the same key up", () => {
  const a = entry({ key: "a", ms: 10 * MIN, window_ids: [1] });
  const b = entry({ key: "a", ms: 5 * MIN, window_ids: [2], first: at(-1440), last: at(-1430) });
  const [m] = mergeEntries([[a], [b]]);
  assert.equal(m.ms, 15 * MIN);
  assert.deepEqual(m.window_ids, [1, 2]);
  assert.equal(m.first, at(-1440));
  assert.equal(a.ms, 10 * MIN, "inputs are not changed");
});

test("moved rows stay in place after a refresh, without doubles", () => {
  const moved = entry({ key: "old", window_ids: [1, 2], category: "play" });
  const fresh = [entry({ key: "new", window_ids: [2] }), entry({ key: "other", window_ids: [3] })];
  assert.deepEqual(
    withMoved(fresh, [moved]).map((e) => e.key),
    ["other", "old"],
  );
});

test("summary finds the top label and whether it is mixed", () => {
  const s = summarize([entry({ ms: 10 * MIN }), entry({ ms: 30 * MIN, project: "Acme" }), entry({ ms: 5 * MIN, project: "Acme" })]);
  assert.deepEqual(s.top, { category: "work", project: "Acme" });
  assert.equal(s.mixed, true);
  assert.equal(s.ms, 45 * MIN);
});

test("decider picks the reason behind most of the time, with the lowest confidence", () => {
  const d = decider([entry({ ms: 10 * MIN, source: "ai", why: "AI: x", confidence: 0.6 }), entry({ ms: 20 * MIN, source: "rule", why: "Rule: y", confidence: 1 })]);
  assert.equal(d?.source, "rule");
  assert.equal(whyText({ source: "ai", why: "AI: a code editor", confidence: 0.7 }, "Work"), "Work, MyDay's best guess: a code editor. MyDay was fairly sure (70%).");
  assert.equal(whyText({ source: "rule", why: "Rule: folder ~/acme", confidence: 1 }, "Acme"), "Acme, because of your rule: folder ~/acme.");
});

test("pills say the project, or Sort for unsorted time", () => {
  assert.equal(pillText({ category: "work", project: "Acme" }, CATS), "Acme");
  assert.equal(pillText({ category: "play", project: null }, CATS), "Play");
  assert.equal(pillText({ category: "unsorted", project: null }, CATS), "Sort");
});

test("the menu offers exclusive categories, Work Play Other first, never sleep or unsorted", () => {
  assert.deepEqual(
    pickableCategories(CATS).map((c) => c.id),
    ["work", "play", "other", "chores"],
  );
});

const seed = (key: string, ms: number, o: Partial<PEntry> = {}, device = "mac"): Seed => ({ key, name: key, sub: "", device, icon: { name: key }, entries: [entry({ key, ms, ...o })] });

test("two or more small things fold into one row with real times", () => {
  const rows = foldSmall("g", [seed("Cursor", 60 * MIN), seed("Loom", 2 * MIN), seed("Notion Calendar", 3 * MIN)]);
  assert.equal(rows.length, 2);
  const small = rows[1];
  assert.equal(small.name, "2 small things");
  assert.equal(small.sub, "Notion Calendar 3m · Loom 2m");
  assert.deepEqual(
    small.parts!.map((p) => p.name),
    ["Notion Calendar", "Loom"],
  );
  assert.equal(small.ms, 5 * MIN);
  const lone = foldSmall("g", [seed("Cursor", 60 * MIN), seed("Loom", 2 * MIN)]);
  assert.equal(lone.length, 2, "a lone short thing is a plain row");
  assert.equal(lone[1].small, false);
});

test("a site and its app are one thing, per device", () => {
  const seeds = seedsByThing([
    entry({ key: "1", app: "Google Chrome", domain: "youtube.com", ms: 10 * MIN, category: "play" }),
    entry({ key: "2", app: "YouTube", kind: "iphone", label: "YouTube", ms: 5 * MIN, category: "play" }),
    entry({ key: "3", app: "Google Chrome", domain: "www.youtube.com", ms: 3 * MIN, category: "play" }),
  ]);
  assert.equal(seeds.length, 2);
  assert.equal(seeds.find((s) => s.device === "mac")!.entries.length, 2);
  assert.equal(seeds[0].name, "YouTube");
});

test("unsorted things go first under Needs sorting", () => {
  const s = sectionize([seed("Cursor", 60 * MIN), seed("Weird", 15 * MIN, { category: "unsorted" })], "flat");
  assert.deepEqual(
    s.map((x) => x.title),
    ["Needs sorting", "Sorted"],
  );
});

test("devices get titles only when more than one has time", () => {
  assert.deepEqual(
    sectionize([seed("Cursor", 60 * MIN)], "devices").map((x) => x.title),
    [null],
  );
  assert.deepEqual(
    sectionize([seed("Cursor", 60 * MIN), seed("Instagram", 20 * MIN, {}, "iphone")], "devices").map((x) => x.title),
    ["On this Mac", "On iPhone"],
  );
});

test("a category groups by project with No project last", () => {
  const s = sectionize([seed("a", 10 * MIN), seed("b", 60 * MIN, { project: "Acme" }), seed("c", 30 * MIN, { project: "MyDay" })], "projects");
  assert.deepEqual(
    s.map((x) => x.title),
    ["Acme", "MyDay", "No project"],
  );
});

test("rule scopes come from what the entries share", () => {
  const site = ruleScopes([entry({ domain: "github.com", bundle_id: "com.google.Chrome", title: "PR 12", account: "Work" })]);
  assert.deepEqual(
    site.map((s) => s.key),
    ["site", "site-title", "site-account"],
  );
  const app = ruleScopes([entry({ bundle_id: "com.x", app: "Cursor", project_folder: "/Users/me/code/acme", title: "a.ts" })], { appName: () => "Cursor" });
  assert.deepEqual(
    app.map((s) => s.key),
    ["folder", "app", "title"],
  );
  assert.equal(app[0].label, "The folder ~/code/acme");
  assert.deepEqual(ruleScopes([entry({ bundle_id: "a" }), entry({ bundle_id: "b" })]), []);
  assert.deepEqual(ruleScopes([entry({ kind: "iphone" })]), []);
});

test("shift selects a range from the anchor", () => {
  const order = ["a", "b", "c", "d"];
  assert.deepEqual([...selectTo(new Set(["a"]), order, "c", "a", true)].sort(), ["a", "b", "c"]);
  assert.deepEqual([...selectTo(new Set(["a"]), order, "a", "a", false)], []);
});

test("days are cut at local midnight", () => {
  const s = new Date(2026, 11, 7, 0, 0).getTime();
  const e = new Date(2026, 11, 10, 0, 0).getTime();
  assert.equal(dayEdges(s, e).length, 4);
});

test("Screen Time by category and phone chats are rows too; only a real app takes an app rule", () => {
  const ev = (id: string, kind: string, label: string, source: string | null): MdEvent => ({ id, device_id: "p", kind, start: at(0), end: at(20), label, source });
  const es = entriesFromEvents([ev("1", "phone.usage", "Social, News", null), ev("2", "phone.usage", "Productivity", null), ev("3", "phone.chat", "WhatsApp", "net.whatsapp.WhatsApp")], at(0), at(60));
  const social = es.find((e) => e.label === "Social, News")!;
  assert.equal(social.kind, "iphone");
  assert.equal(social.category, "play");
  assert.equal(social.app_id, null);
  assert.equal(moverOf(social, false), null);
  assert.equal(es.find((e) => e.label === "Productivity")!.category, "work");
  const chat = es.find((e) => e.label === "WhatsApp")!;
  assert.equal(chat.kind, "call");
  assert.equal(chat.category, "people");
});

test("targets: a filter names the kind, a range is more than a day", () => {
  assert.equal(kindOf({}), "block");
  assert.equal(kindOf({ filter: { domain: "github.com" } }), "site");
  assert.equal(kindOf({ filter: { app: "com.x" } }), "app");
  assert.equal(kindOf({ filter: { project: "Acme" } }), "project");
  assert.equal(kindOf({ filter: { category: "work" } }), "category");
  assert.equal(isRange({ start: 0, end: 24 * 60 * MIN }), false);
  assert.equal(isRange({ start: 0, end: 7 * 24 * 60 * MIN }), true);
});

test("rows keep their first-seen place; new rows follow, biggest first", () => {
  const order = new Map<string, number>();
  assert.deepEqual(keepOrder([{ key: "a", ms: 1 }, { key: "b", ms: 5 }], order).map((r) => r.key), ["b", "a"]);
  assert.deepEqual(keepOrder([{ key: "a", ms: 9 }, { key: "c", ms: 2 }, { key: "b", ms: 1 }], order).map((r) => r.key), ["b", "a", "c"]);
});

test("People is on when added, or when a call covers half the block", () => {
  const lanes = [{ id: "people", segments: [{ start: at(0), end: at(40) }] }];
  assert.deepEqual(peopleState([], lanes, at(0), at(60)), { ids: [], on: true });
  assert.deepEqual(peopleState([], lanes, at(30), at(90)), { ids: [], on: false });
  assert.deepEqual(peopleState([{ id: "x", category: "people", start: at(30), end: at(90) }], [], at(30), at(90)), { ids: ["x"], on: true });
});

test("an iPhone app's logo comes from the site it is named after", async () => {
  const { domainOfName } = await import("../src/md/sites.ts");
  assert.equal(domainOfName("Instagram"), "instagram.com");
  assert.equal(domainOfName("youtube"), "youtube.com");
  assert.equal(domainOfName("Some Game"), null);
  assert.equal(dur(0), "<1m");
});

test("a day reads in chapters: each entry sits in the part of the day holding most of its time", async () => {
  const { partOf, biggestStretch } = await import("../src/md/panel/model.ts");
  const at = (h: number, m = 0) => new Date(2026, 11, 8, h, m).getTime();
  const e = (a: number, b: number) => ({ first: a, last: b, spans: [[a, b]] }) as never;
  assert.equal(partOf(e(at(10, 40), at(10, 52))), "morning");
  assert.equal(partOf(e(at(19, 15), at(20, 5))), "evening");
  assert.equal(partOf(e(at(22, 5), at(23, 8))), "late");
  // An hour in the morning and an hour in the evening: here and there.
  assert.equal(partOf({ first: at(9), last: at(21), spans: [[at(9), at(10)], [at(20), at(21)]] } as never), "spread");
  const big = biggestStretch([
    { start: at(10, 40), end: at(10, 52) },
    { start: at(19, 15), end: at(20, 5) },
    { start: at(20, 5), end: at(20, 40) },
  ]);
  assert.equal(big?.words, "most of it, after dinner");
});
