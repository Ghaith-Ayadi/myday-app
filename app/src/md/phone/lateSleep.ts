/**
 * The words of the late-sleep notice on the iPhone. A wearable's app (Garmin Connect, Whoop) sends
 * a night to Apple Health when iOS lets it run in the background, which takes Background App
 * Refresh. When last night is not in Health by late morning, MyDay says so once, quietly, with the
 * cause first and the brand's guide. No React here, so the tests can read it.
 */

/** What `late_sleep` answers (myday_core::wearables::LateSleep). */
export type LateSleep = {
  brand: string;
  /** The brand's guide slug on trymyday.com/guides/, if it has one. */
  guide: string | null;
  /** The wearable's app as Apple Health names it ("Connect"). */
  app: string;
  cause: "wearable_app" | "low_power" | "refresh_off" | "refresh_restricted";
};

/** Same base as Wearables.tsx. */
const GUIDES_URL = "https://trymyday.com/guides/";

/** The brand's guide at its Background App Refresh part, or the guides' own for a brand without one. */
export function lateSleepGuide(n: LateSleep): string {
  return n.guide ? `${GUIDES_URL}${n.guide}.html#background-refresh` : `${GUIDES_URL}#background-refresh`;
}

/**
 * "Connect, your Garmin app," the first time (always before a verb, hence the closing comma) and
 * "Connect" after; "the Whoop app" when the app is named like the brand.
 */
function appNames(n: LateSleep): [first: string, then: string] {
  const app = n.app.trim();
  if (!app || app.toLowerCase().includes(n.brand.toLowerCase())) return [`the ${n.brand} app`, `the ${n.brand} app`];
  return [`${app}, your ${n.brand} app,`, app];
}

const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

export type LateSleepCopy = {
  title: string;
  body: string;
  /** Opens the brand's guide. */
  guide: { label: string; url: string };
  /** MyDay's page in the Settings app, only where the switch to turn on is this iPhone's own. */
  settings: boolean;
};

export function lateSleepCopy(n: LateSleep): LateSleepCopy {
  const [first, then] = appNames(n);
  const until = `For now it arrives when you open ${then}.`;
  const body =
    n.cause === "low_power"
      ? `Low Power Mode pauses Background App Refresh, so ${first} can't send your night to Apple Health. ${until}`
      : n.cause === "refresh_off"
        ? `Background App Refresh looks off on this iPhone, so ${first} can't send your night to Apple Health. Turn it on in Settings, under General. ${until}`
        : n.cause === "refresh_restricted"
          ? `Background App Refresh is restricted on this iPhone, so ${first} can't send your night to Apple Health. ${until}`
          : `${cap(first)} needs Background App Refresh on to send your night to Apple Health. ${until}`;
  return {
    title: "Last night's sleep isn't in yet",
    body,
    // Low Power Mode and a restriction are not switches the guide turns on: there it is "the guide".
    guide: { label: n.cause === "low_power" || n.cause === "refresh_restricted" ? "Read the guide" : "How to turn it on", url: lateSleepGuide(n) },
    settings: n.cause === "refresh_off",
  };
}
