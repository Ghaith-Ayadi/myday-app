/**
 * MyDay's plans, in one readable place.
 *
 * The paywall is a plain build flag, not obfuscated: official releases are built with
 * VITE_MYDAY_PAYWALL=1 (and the Rust side with `--features paywall`). A copy built from the
 * GitHub repo leaves it off and is free forever, no grudge. MIT stays MIT.
 */
export const PAYWALL = import.meta.env.VITE_MYDAY_PAYWALL === "1" || new URLSearchParams(location.search).has("paywall"); // ?paywall shows it in a browser preview

export const TRIAL_DAYS = 27;
export const PRICE = "$12";
export const REPO_URL = "https://github.com/Ghaith-Ayadi/myday-app";
export const BUILD_GUIDE_URL = `${REPO_URL}#build-it-yourself`;
/** The privacy page's section on what each permission lets MyDay read: every "Learn more" goes there. */
export const PERMISSIONS_URL = "https://trymyday.com/privacy#permissions";
/** The site's step-by-step guide to the minus then plus fix, for all three permissions. */
export const FIX_PERMISSIONS_URL = "https://trymyday.com/guides/fix-permissions";
/** The privacy page's answer for one permission, where it has its own. */
export function permissionUrl(kind: string) {
  if (kind === "accessibility") return "https://trymyday.com/privacy#accessibility";
  if (kind === "full_disk_access") return "https://trymyday.com/privacy#full-disk-access";
  return PERMISSIONS_URL;
}

export type PlanState =
  | { kind: "free" } // built from source: no paywall at all
  | { kind: "trial"; daysLeft: number }
  | { kind: "ended" }
  | { kind: "subscribed"; renews: string };
