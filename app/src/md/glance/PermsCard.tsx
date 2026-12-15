/**
 * The missing permissions card in the menu bar popover. Shown when MyDay needs a permission macOS
 * does not grant right now: most often right after an update, when System Settings
 * still shows MyDay switched on but macOS no longer trusts the new copy. Each permission has its own
 * Allow, and the card says how to fix the stale switch: remove MyDay with the minus button and add it
 * back. When macOS's own list shows the switch on (`stale`), the card says that outright instead of
 * asking to allow something the person can see is allowed (a tester, 9 Dec). "Later" puts the card and the menu bar dot away for a day. It checks again every 30 s while
 * the popover is open (every 4 s after an Allow), so it leaves as soon as macOS says yes.
 */
import { useCallback, useEffect, useState } from "react";
import { md, type PermissionCheck } from "../api";
import { useVisibleInterval } from "../ui";
import { FIX_PERMISSIONS_URL, PERMISSIONS_URL, permissionUrl } from "../plan";

type Kind = PermissionCheck["missing"][number];
const NAME: Record<Kind, string> = { screen_recording: "Screen Recording", accessibility: "Accessibility", full_disk_access: "Full Disk Access" };
const WHAT: Record<Kind, string> = {
  screen_recording: "Window titles and what's on screen",
  accessibility: "See what's on your screen",
  full_disk_access: "Your activity on iPhone and this computer",
};
/** "Later" hides the card this long. */
const LATER_HOURS = 24;

export function PermsCard() {
  const [check, setCheck] = useState<PermissionCheck | null>(null);
  const [asked, setAsked] = useState<Kind[]>([]);
  const [leaving, setLeaving] = useState(false);

  const load = useCallback(() => {
    md.permissionCheck()
      .then(setCheck)
      .catch(() => undefined);
  }, []);
  useEffect(load, [load]);
  useVisibleInterval(load, asked.length ? 4_000 : 30_000, [load, asked.length]);
  useEffect(() => {
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  }, [load]);

  if (!check || check.snoozed || check.missing.length === 0) return null;
  const { missing } = check;
  // Switched on in System Settings but not trusted: a grant left from the copy before an update.
  // The person sees "already allowed", so the card says so and leads with the fix.
  const stale = check.stale ?? [];
  const allStale = stale.length === missing.length;

  const allow = async (k: Kind) => {
    setAsked((a) => (a.includes(k) ? a : [...a, k]));
    try {
      await md.requestPermission(k);
    } finally {
      load();
    }
  };
  const later = () => {
    setLeaving(true);
    md.permissionSnooze(LATER_HOURS)
      .catch(() => undefined)
      .finally(() => window.setTimeout(load, 240));
  };

  return (
    <section className={`gj-block gj-perms ${leaving ? "leaving" : ""}`} aria-label="MyDay is missing permissions">
      <div className="gj-block-top">
        <span className="gj-label">
          <i className="gj-perms-dot" />
          MyDay needs {missing.length === 1 ? "a permission" : `${missing.length} permissions`}
        </span>
        <button className="gj-wn-dismiss" onClick={later} title="Hide this for a day">
          Later
        </button>
      </div>
      <div className="gj-block-title">
        <b>
          {allStale
            ? "Switched on, but macOS stopped trusting MyDay"
            : missing.length === 1
              ? `Allow ${NAME[missing[0]]} again`
              : `Allow ${missing.map((k) => NAME[k]).join(" and ").replace(/ and (?=.* and )/g, ", ")}`}
        </b>
      </div>
      <ul className="gj-perms-list">
        {missing.map((k) => (
          <li key={k}>
            <span>
              {NAME[k]}
              <small>{stale.includes(k) ? "On in System Settings, but not trusted" : WHAT[k]}</small>
            </span>
            <button onClick={() => allow(k)}>{asked.includes(k) ? "Open again" : stale.includes(k) ? "Open" : "Allow"}</button>
          </li>
        ))}
      </ul>
      <p className="gj-perms-help">
        {stale.length > 0 ? (
          <>
            The switch is left over from the version before the update, so turning it off and on does nothing. In {stale.length === 1 ? "that pane" : "each pane"}, select MyDay, click <b>−</b> to remove it, then <b>+</b> and add MyDay from Applications, and reopen MyDay.
          </>
        ) : (
          <>
            After an update macOS can leave MyDay switched on but stop trusting it. Switching it off and on won't fix that: select MyDay in the list, click <b>−</b> to remove it, then click <b>+</b> and add MyDay from Applications, and reopen MyDay.
          </>
        )}
        {asked.includes("screen_recording") && " If macOS offers Quit & Reopen, choose it."}{" "}
        <button className="gj-perms-more" onClick={() => md.openLink(FIX_PERMISSIONS_URL).catch(() => undefined)}>
          Step-by-step guide
        </button>{" "}
        <button className="gj-perms-more" onClick={() => md.openLink(missing.length === 1 ? permissionUrl(missing[0]) : PERMISSIONS_URL).catch(() => undefined)}>
          Learn more
        </button>{" "}
        <button className="gj-perms-more" onClick={() => md.openDayView("settings/permissions").catch(() => undefined)}>
          All permissions
        </button>
      </p>
    </section>
  );
}
