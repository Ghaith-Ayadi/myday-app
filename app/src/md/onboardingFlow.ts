/**
 * The onboarding's branching, kept free of React and the app so the screens (Onboarding.tsx,
 * phone/PhoneOnboarding.tsx), the review page (#flows) and the tests (tests/onboarding.test.ts)
 * all use the same rules.
 */

/** Where to get MyDay for iPhone: the public TestFlight until the App Store link replaces it. */
export const IPHONE_APP_URL = "https://testflight.apple.com/join/YP2PfDhr";

/** The Mac's onboarding, in order (Onboarding.tsx walks these). The iPhone is its own step after
 *  permissions. No telemetry step: app reports are on, with their switch in Settings › Privacy
 *  (Ayadi, 15 Dec: a checkbox in onboarding asks people to turn it off). */
export const MAC_STEPS = ["intro", "claude", "perms", "iphone", "projects"] as const;
export type MacStep = (typeof MAC_STEPS)[number];

/** The steps one platform walks through: Windows asks for no permissions and pairs no iPhone. */
export function macSteps(windows: boolean): MacStep[] {
  return windows ? MAC_STEPS.filter((s) => s !== "perms" && s !== "iphone") : [...MAC_STEPS];
}

export type HealthStatus = "unknown" | "granted" | "denied" | "unavailable";

/**
 * After Apple Health on the iPhone: ask "Do you wear a watch or ring?" only when Health is on and
 * no watch, ring or band writes to it. One already seen is done, so nothing more is said; with
 * Health off or unknown there is nothing to go on, so nothing is asked.
 */
export function watchStep(health: HealthStatus | null | undefined, wearables: readonly unknown[] | null | undefined): "ask" | "skip" {
  if (health !== "granted" || !wearables) return "skip";
  return wearables.length === 0 ? "ask" : "skip";
}

/** Hello, then the Mac straight away: MyDay is a Mac app with an iPhone companion, and the phone
 *  says so before it asks for anything (Ayadi, 14 Dec, after launch day brought more iPhone
 *  downloads than Mac ones). */
export const PHONE_STEPS = ["hi", "pair", "health", "watch", "location"] as const;

/** Places is pulled until it is reworked (Ayadi, 8 Dec), so setup doesn't ask for Location. Turn
 *  this back on with the Places lane (PLACES_SHOWN in myday-core). */
export const PLACES_ON = false;
export type PhoneStep = (typeof PHONE_STEPS)[number];

/** The iPhone's onboarding, with the watch question only when it is asked. */
export function phoneSteps(askWatch: boolean): PhoneStep[] {
  return PHONE_STEPS.filter((s) => (askWatch || s !== "watch") && (PLACES_ON || s !== "location"));
}
