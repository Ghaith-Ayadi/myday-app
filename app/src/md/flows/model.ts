/**
 * The onboarding review page (#flows): the two ways in (start on the Mac, start on the iPhone),
 * each step as a frame of the real onboarding, and the checks run against those frames.
 *
 * A frame is the app itself in an iframe (`?flowframe&...`, see FlowFrame.tsx), staged through the
 * preview API in a sandbox, so it is the real component, never a copy, and touches nothing real.
 */
import type { Wearable } from "../api";
import { PERMS } from "../Onboarding";
import { MAC_STEPS as STEPS, PLACES_ON, watchStep, type MacStep, type PhoneStep } from "../onboardingFlow";

/** The phone step after Health and the watch question: Places while it is on, else pairing. */
const AFTER_WATCH = PLACES_ON ? "Places" : "Pair";
import { GUIDED } from "../phone/Wearables";

export type Health = "granted" | "denied" | "unknown";
export type Wear = "none" | "apple-watch" | "garmin" | "both";
export type Link = "paired" | "none";
export type Scenario = { health: Health; wear: Wear; link: Link };

export const DEFAULT_SCENARIO: Scenario = { health: "granted", wear: "none", link: "paired" };

export const MAC_NAME = "MacBook Pro";

export const OPTIONS = {
  health: [
    ["granted", "Granted"],
    ["denied", "Denied"],
    ["unknown", "Not asked yet"],
  ],
  wear: [
    ["none", "None seen"],
    ["apple-watch", "Apple Watch"],
    ["garmin", "Garmin"],
    ["both", "Both"],
  ],
  link: [
    ["paired", "Paired"],
    ["none", "No Mac / not paired"],
  ],
} as const;

export function wearables(w: Wear): Wearable[] {
  const now = Date.now();
  const watch: Wearable = { brand: "Apple Watch", guide: null, kinds: ["sleep", "steps", "workout"], last: now - 10 * 60_000 };
  const garmin: Wearable = { brand: "Garmin", guide: "garmin", kinds: ["sleep", "steps"], last: now - 2 * 3_600_000 };
  return w === "apple-watch" ? [watch] : w === "garmin" ? [garmin] : w === "both" ? [watch, garmin] : [];
}

export const wearNames = (w: Wear) => wearables(w).map((x) => x.brand);

/* ---------- frames ---------- */

/** What one frame runs: which screen, staged how, and which buttons to press once it shows. */
export type FrameParams = {
  ui: "mac" | "phone" | "phone-home" | "needs";
  /** Mac: the saved onboarding step to resume at (none = a fresh first run). */
  st?: MacStep;
  /** Mac permissions: the card in front (the ones before it are allowed). */
  pi?: number;
  /** Phone onboarding: the step it starts on. */
  start?: PhoneStep | "paired";
  /** The iPhone is paired (phone side). */
  pp?: boolean;
  /** An iPhone has paired with this Mac (the Mac's pairing card). */
  mp?: boolean;
  /** Button labels to press in order, each as soon as it shows. */
  clicks?: string[];
  paywall?: boolean;
};

export type Built = { kind: "frame"; id: string; device: "mac" | "phone"; title: string; trigger: string; choices: string[]; params: FrameParams; note?: string };
export type NotBuilt = { kind: "todo"; id: string; device: "mac" | "phone"; title: string; trigger: string; choices: string[]; sketch: string[] };
export type Skip = { kind: "skip"; id: string; title: string; text: string };
export type Divider = { kind: "divider"; id: string; title: string; text?: string };
export type Step = Built | NotBuilt | Skip | Divider;

export const MAC_SIZE = { w: 1180, h: 780 };
export const PHONE_SIZE = { w: 390, h: 844 };

/** The frame's address: this same page with `?flowframe` and the scenario. */
export function frameUrl(p: FrameParams, s: Scenario) {
  const q = new URLSearchParams();
  q.set("flowframe", "1");
  q.set("ui", p.ui);
  if (p.ui !== "mac") q.set("phone", "1");
  if (p.st) q.set("st", p.st);
  if (p.pi != null) q.set("pi", String(p.pi));
  if (p.start) q.set("start", p.start);
  if (p.pp) q.set("pp", "1");
  if (p.mp) q.set("mp", "1");
  if (p.clicks?.length) q.set("clicks", p.clicks.join("|"));
  if (p.paywall) q.set("paywall", "1");
  q.set("h", s.health);
  q.set("w", s.wear);
  q.set("l", s.link);
  return `${location.pathname}?${q.toString()}`;
}

/** The iPhone's own onboarding, as the scenario plays it. `macFirst`: the Mac is showing its code. */
function phoneSteps(s: Scenario, macFirst: boolean): Step[] {
  const out: Step[] = [];
  out.push({
    kind: "frame",
    id: "p-hi",
    device: "phone",
    title: "iPhone · Hi",
    trigger: macFirst ? "MyDay opened on the iPhone for the first time, installed from the Mac's TestFlight code." : "MyDay opened on the iPhone for the first time: not paired, phone_onboarding not done.",
    choices: ["Let's set it up →", "Later (skips the whole onboarding)"],
    params: { ui: "phone", start: "hi" },
  });
  const ask = watchStep(s.health, wearables(s.wear)) === "ask";
  out.push({
    kind: "frame",
    id: "p-health",
    device: "phone",
    title: "iPhone · Apple Health",
    trigger: "Let's set it up.",
    choices: s.health === "granted" ? ["Continue →"] : s.health === "denied" ? ["Open Settings", "Not now"] : ["Allow Apple Health (iOS sheet)", "Not now"],
    params: { ui: "phone", start: "health" },
    note:
      s.health !== "granted"
        ? `Health is not on, so MyDay cannot see a watch or ring: the next step is ${AFTER_WATCH}.`
        : ask
          ? "Health is on and nothing writes to it from a watch or ring: Continue asks about one."
          : `Health is on and ${wearNames(s.wear).join(" and ")} writes to it: seen is done, Continue goes to ${AFTER_WATCH}.`,
  });
  if (ask) {
    out.push({
      kind: "frame",
      id: "p-watch",
      device: "phone",
      title: "iPhone · Do you wear a watch or ring?",
      trigger: "Continue from Health, with Health on and no watch, ring or band writing to it.",
      choices: ["Yes, I wear one → brand guides", `No → ${AFTER_WATCH}`],
      params: { ui: "phone", start: "health", clicks: ["Continue"] },
    });
    out.push({
      kind: "frame",
      id: "p-watch-yes",
      device: "phone",
      title: "iPhone · Watch guides",
      trigger: "Yes, I wear one.",
      choices: ["A brand chip opens its guide on trymyday.com", `Continue → ${AFTER_WATCH}`],
      params: { ui: "phone", start: "health", clicks: ["Continue", "Yes, I wear one"] },
    });
  } else
    out.push({
      kind: "skip",
      id: "p-watch",
      title: "No watch question",
      text: s.health === "granted" ? `${wearNames(s.wear).join(" and ")} already ${s.wear === "both" ? "share" : "shares"} with Apple Health: nothing more is said.` : "Health is not on, so there is nothing to go on: nothing is asked.",
    });
  if (PLACES_ON)
    out.push({
      kind: "frame",
      id: "p-location",
      device: "phone",
      title: "iPhone · Places",
      trigger: ask ? "Answered the watch question." : "Continue (or Not now) from Apple Health.",
      choices: ["Allow Location (iOS asks twice: While Using, then Always)", "Not now"],
      params: { ui: "phone", start: "location" },
    });
  if (macFirst)
    out.push({
      kind: "todo",
      id: "p-pair-macfirst",
      device: "phone",
      title: "iPhone · Pair, knowing the Mac waits",
      trigger: "The phone was installed from the Mac's onboarding.",
      choices: ["Scan the QR code", "Type the recovery phrase"],
      sketch: ["Your Mac is showing a code.", "Point the camera at it.", "(no 'Get MyDay for Mac' step: you already have it)"],
    });
  out.push({
    kind: "frame",
    id: "p-pair",
    device: "phone",
    title: "iPhone · Pair with your Mac",
    trigger: PLACES_ON ? "Next from Places." : ask ? "Answered the watch question." : "Continue (or Not now) from Apple Health.",
    choices: ["Scan the QR code (camera)", "No camera handy? Type the recovery phrase", "Carry on without a Mac", "Get MyDay for Mac at trymyday.com / send the link to my Mac"],
    params: { ui: "phone", start: "pair" },
    note: "Step 2 points at Settings › Devices and sync; during the Mac's onboarding the code is on its Bring your iPhone step.",
  });
  return out;
}

/** The Mac's "Bring your iPhone" step, waiting or paired. */
function macPhone(id: string, paired: boolean, trigger: string): Built {
  return {
    kind: "frame",
    id,
    device: "mac",
    title: paired ? "Mac · Your iPhone, paired" : "Mac · Bring your iPhone",
    trigger,
    choices: paired ? ["Next: your projects →"] : ["Scan this Mac's code from the iPhone", "Get it from TestFlight (link)", "Skip, I'll pair later →", "I don't have an iPhone (quiet)"],
    params: { ui: "mac", st: "iphone", mp: paired },
  };
}

export function macFlow(s: Scenario): Step[] {
  const out: Step[] = [];
  out.push({ kind: "divider", id: "d-mac", title: "On the Mac", text: "MyDay for Mac, first run." });
  out.push({ kind: "frame", id: "m-welcome", device: "mac", title: "Mac · Welcome", trigger: "First launch (after a 1.4 s splash of the Dome).", choices: ["Find out where today went →"], params: { ui: "mac" } });
  out.push({
    kind: "frame",
    id: "m-primer",
    device: "mac",
    title: "Mac · Four short steps",
    trigger: "Find out where today went.",
    choices: ["Let's go →", "Back"],
    params: { ui: "mac", clicks: ["Find out where today went"] },
  });
  out.push({
    kind: "frame",
    id: "m-entry",
    device: "mac",
    title: "Mac · Before we start (paywall builds only)",
    trigger: "Let's go, in a build with VITE_MYDAY_PAYWALL=1. Today's builds skip this.",
    choices: ["Start the trial", "Build it yourself"],
    params: { ui: "mac", paywall: true, clicks: ["Find out where today went", "Let's go"] },
  });
  out.push({ kind: "frame", id: "m-claude", device: "mac", title: "Mac · Ask Claude", trigger: "Let's go.", choices: ["Not now (default)", "Connect Claude (shows the MCP config to copy)"], params: { ui: "mac", st: "claude" } });
  PERMS.forEach((p, i) =>
    out.push({
      kind: "frame",
      id: `m-perm-${p.kind}`,
      device: "mac",
      title: `Mac · ${p.name}`,
      trigger: i === 0 ? "Next: permissions." : "Allowed or skipped the card before.",
      choices: ["Allow (macOS prompt or System Settings)", "Skip", "Skip the rest"],
      params: { ui: "mac", st: "perms", pi: i },
    }),
  );
  out.push({ kind: "frame", id: "m-perms-done", device: "mac", title: "Mac · Permissions, done", trigger: "Every card allowed or skipped.", choices: ["Next: your iPhone →"], params: { ui: "mac", st: "perms", pi: PERMS.length } });
  out.push(macPhone("m-phone", false, "Next: your iPhone (or Skip the rest). Windows skips it."));
  out.push({ kind: "divider", id: "d-phone", title: "Meanwhile, on the iPhone", text: "Installed from the TestFlight link; the Mac waits on its pairing code." });
  out.push(...phoneSteps(s, true));
  if (s.link === "paired") {
    out.push({ kind: "frame", id: "p-paired", device: "phone", title: "iPhone · Paired", trigger: "Scanned the Mac's code.", choices: ["See my day →"], params: { ui: "phone", start: "paired", pp: true } });
    out.push({ kind: "divider", id: "d-back", title: "Back on the Mac" });
    out.push(macPhone("m-phone-done", true, "The Mac sees the phone (checked every 2 s)."));
    out.push({
      kind: "todo",
      id: "m-phone-result",
      device: "mac",
      title: "Mac · What the iPhone found",
      trigger: "The phone just paired.",
      choices: ["Continue"],
      sketch: [
        `Health: ${s.health === "granted" ? "on" : s.health === "denied" ? "off" : "not asked"}`,
        s.health !== "granted" ? "Watch: unknown" : s.wear === "none" ? "Watch: none seen (guide link)" : `Watch: ${wearNames(s.wear).join(", ")}`,
        "Places: on / off",
      ],
    });
  } else {
    out.push({ kind: "divider", id: "d-back", title: "Back on the Mac", text: "No phone scanned the code." });
    out.push({ kind: "skip", id: "m-no-iphone", title: "Skip, I'll pair later / I don't have an iPhone", text: "Either goes on to projects; I don't have an iPhone is saved as iphone = skipped in onboarding_perms." });
  }
  out.push({
    kind: "frame",
    id: "m-projects",
    device: "mac",
    title: "Mac · Your projects",
    trigger: "Next: your projects. The scan of the last 4 weeks started at the first step.",
    choices: ["Keep, rename, merge or toss each", "I don't do projects", "Next →"],
    params: { ui: "mac", st: "projects" },
  });
  out.push({
    kind: "frame",
    id: "m-telemetry",
    device: "mac",
    title: "Mac · One last question",
    trigger: "Kept the projects (or skipped them).",
    choices: ["Crash reports (unticked)", "Usage numbers (unticked)", "Open my day →"],
    params: { ui: "mac", st: "telemetry" },
    note: "Straight into the day after this: no Quick check in onboarding.",
  });
  return out;
}

export function phoneFlow(s: Scenario): Step[] {
  const out: Step[] = [{ kind: "divider", id: "d-phone0", title: "On the iPhone", text: "MyDay installed on the iPhone first, no Mac app yet." }];
  out.push(...phoneSteps(s, false));
  if (s.link === "paired") {
    out.push({ kind: "divider", id: "d-mac1", title: "Then on the Mac", text: "Got the Mac app from trymyday.com. Its onboarding runs as in Start on Mac, up to Bring your iPhone." });
    out.push({ kind: "frame", id: "pm-welcome", device: "mac", title: "Mac · Welcome", trigger: "First launch on the Mac.", choices: ["Same steps as Start on Mac: Claude, permissions"], params: { ui: "mac" } });
    out.push(macPhone("pm-phone", false, "Bring your iPhone: the pairing code shows inside onboarding (the phone's steps point at Settings instead)."));
    out.push({ kind: "frame", id: "pp-paired", device: "phone", title: "iPhone · Paired", trigger: "Scanned the Mac's code.", choices: ["See my day →"], params: { ui: "phone", start: "paired", pp: true } });
    out.push(macPhone("pm-phone-done", true, "The Mac sees the phone."));
  } else {
    out.push({
      kind: "frame",
      id: "p-alone",
      device: "phone",
      title: "iPhone · Phone only",
      trigger: "Carry on without a Mac.",
      choices: ["The day from Health, places and Screen Time on this phone", "Its note points to the Mac app; Setup › Pair reopens pairing"],
      params: { ui: "phone", start: "pair", clicks: ["Carry on without a Mac"] },
    });
    out.push({
      kind: "todo",
      id: "p-alone-explain",
      device: "phone",
      title: "iPhone · What phone-only means",
      trigger: "Carry on without a Mac.",
      choices: ["Got it", "Send me the Mac link"],
      sketch: ["Phone only, for now", "You get: sleep, workouts, places.", "You miss: apps, sites, projects (the Mac).", "Pair any time: Setup › Pair with your Mac"],
    });
  }
  return out;
}

/* ---------- checks ---------- */

export type Check = {
  id: string;
  name: string;
  /** Wanted before it was built: "Not built" while it fails, "now passes" once it does. */
  desired?: boolean;
  scenario?: Partial<Scenario>;
  params?: FrameParams;
  /** A check on the rendered frame (it is retried until it passes or times out). */
  dom?: (d: Document) => boolean;
  /** A check on the flow logic alone, no frame. */
  logic?: () => boolean;
};

const text = (d: Document) => d.body?.textContent ?? "";
const has = (d: Document, sel: string) => !!d.querySelector(sel);
const button = (d: Document, label: string) => [...d.querySelectorAll("button")].some((b) => (b.textContent ?? "").trim().startsWith(label));
const onPlaces = (d: Document) => text(d).includes("Places, not a") && !text(d).includes("Do you wear");
const onPair = (d: Document) => text(d).includes("One code on the Mac, one scan here") && !text(d).includes("Do you wear");
/** On the step after Health and the watch question. */
const onAfterWatch = PLACES_ON ? onPlaces : onPair;

export const CHECKS: Check[] = [
  { id: "no-level-step", name: "No level step: Let's go opens Ask Claude", params: { ui: "mac", clicks: ["Find out where today went", "Let's go"] }, dom: (d) => button(d, "Next: permissions") && !has(d, '[aria-label="Level"]') },
  { id: "no-quick-check", name: "No Quick check step in the Mac onboarding", logic: () => !STEPS.some((s) => /quick|check/i.test(s)) },
  { id: "last-step-opens-day", name: "The last Mac step goes straight to the day", params: { ui: "mac", st: "telemetry" }, dom: (d) => button(d, "Open my day") && ![...d.querySelectorAll("footer button")].some((b) => /quick check/i.test(b.textContent ?? "")) },
  { id: "phone-after-perms", name: "Bring your iPhone is its own step, right after permissions", logic: () => STEPS.indexOf("iphone") === STEPS.indexOf("perms") + 1 },
  { id: "no-iphone-perm", name: "The permissions list does not ask for the iPhone too", logic: () => PERMS.every((p) => p.kind !== "iphone") },
  { id: "mac-asks-iphone", name: "The Mac shows its pairing code on the iPhone step", params: { ui: "mac", st: "iphone" }, dom: (d) => text(d).includes("Scan me with your iPhone") && has(d, ".m-qr svg") },
  { id: "mac-get-app", name: "Mac links to the iPhone app (TestFlight)", params: { ui: "mac", st: "iphone" }, dom: (d) => button(d, "Get it from TestFlight") },
  {
    id: "mac-copy-matches",
    name: "Mac copy names the phone's button (Scan the QR code, not Pair with your Mac)",
    desired: true,
    params: { ui: "mac", st: "iphone" },
    dom: (d) => text(d).includes("Scan the QR code") && !text(d).includes("tap Pair with your Mac"),
  },
  {
    id: "mac-skips",
    name: "Not paired: Skip, I'll pair later, and a quiet \"I don't have an iPhone\"",
    scenario: { link: "none" },
    params: { ui: "mac", st: "iphone" },
    dom: (d) => [...d.querySelectorAll("button.ghost")].some((b) => b.textContent?.trim() === "I don't have an iPhone") && button(d, "Skip, I'll pair later") && !button(d, "Next: your projects"),
  },
  { id: "mac-pair-waits", name: "Mac pairing card waits for the phone", scenario: { link: "none" }, params: { ui: "mac", st: "iphone" }, dom: (d) => text(d).includes("Waiting for your iPhone") },
  { id: "mac-pair-flips", name: "Mac pairing card flips to Paired when the phone scans", params: { ui: "mac", st: "iphone", mp: true }, dom: (d) => text(d).includes("Paired with") && button(d, "Next: your projects") },
  {
    id: "watch-question",
    name: "Health on, no device seen → \"Do you wear a watch or ring?\" (Yes / No)",
    desired: true,
    scenario: { health: "granted", wear: "none" },
    params: { ui: "phone", start: "health", clicks: ["Continue"] },
    dom: (d) => text(d).includes("Do you wear a watch or ring?") && button(d, "Yes, I wear one") && button(d, "No"),
  },
  {
    id: "watch-yes-chips",
    name: "Yes → the brand guide chips and Continue",
    scenario: { health: "granted", wear: "none" },
    params: { ui: "phone", start: "health", clicks: ["Continue", "Yes, I wear one"] },
    dom: (d) => d.querySelectorAll(".wear-chips button").length === GUIDED.length + 1 && button(d, "Continue") && text(d).includes("sharing with Apple Health"),
  },
  { id: "watch-no", name: `No → straight on to ${AFTER_WATCH}`, scenario: { health: "granted", wear: "none" }, params: { ui: "phone", start: "health", clicks: ["Continue", "No"] }, dom: onAfterWatch },
  ...(["apple-watch", "garmin", "both"] as Wear[]).map(
    (w): Check => ({
      id: `seen-${w}`,
      name: `Health on, ${wearNames(w).join(" and ")} seen → no question, nothing said`,
      scenario: { health: "granted", wear: w },
      params: { ui: "phone", start: "health", clicks: ["Continue"] },
      dom: (d) => onAfterWatch(d) && !text(d).includes("shares with Apple Health"),
    }),
  ),
  {
    id: "health-denied",
    name: "Health denied → Open Settings; Not now skips the watch question",
    scenario: { health: "denied" },
    params: { ui: "phone", start: "health", clicks: ["Not now"] },
    dom: onAfterWatch,
  },
  { id: "health-unknown", name: "Health not asked → Not now skips the watch question", scenario: { health: "unknown" }, params: { ui: "phone", start: "health", clicks: ["Not now"] }, dom: onAfterWatch },
  { id: "pair-carry-on", name: "Phone pairing offers Carry on without a Mac", params: { ui: "phone", start: "pair" }, dom: (d) => button(d, "Scan the QR code") && button(d, "Carry on without a Mac") },
  { id: "carry-on-home", name: "Carry on without a Mac lands on the phone's day", scenario: { link: "none" }, params: { ui: "phone", start: "pair", clicks: ["Carry on without a Mac"] }, dom: (d) => !has(d, ".pob") && has(d, ".hx") },
  { id: "paired-names-mac", name: "Paired screen names the Mac", params: { ui: "phone", start: "paired", pp: true }, dom: (d) => text(d).includes(`Paired with ${MAC_NAME}`) },
  { id: "first-launch", name: "First launch on the phone shows onboarding", params: { ui: "needs" }, dom: (d) => d.body.dataset.needs === "true" },
  { id: "paired-skips", name: "A paired phone skips onboarding", params: { ui: "needs", pp: true }, dom: (d) => d.body.dataset.needs === "false" },
];
