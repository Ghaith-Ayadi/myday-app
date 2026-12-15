/**
 * Settings › Permissions: the three macOS permissions MyDay needs, each with its state as macOS
 * answers now (not the switch in System Settings, which can stay on after an update signed
 * differently while macOS refuses MyDay), one line on why, and, when off, how to allow it. The red
 * "2 Permissions" chip in the main window and the menu bar's missing permissions card land here.
 * Checks again every 10 s while shown (4 s after an Allow) and on focus, so a row turns On by itself.
 */
import { useCallback, useEffect, useState } from "react";
import { md, type PermissionCheck } from "../api";
import { FIX_PERMISSIONS_URL, permissionUrl } from "../plan";
import { useVisibleInterval } from "../ui";

type Kind = PermissionCheck["missing"][number];

const ROWS: { kind: Kind; name: string; mac: string; why: string; without: string }[] = [
  {
    kind: "accessibility",
    name: "See what's on your screen",
    mac: "Accessibility",
    why: "Which Claude project, Slack workspace or terminal folder you are in, and today's Screen Time totals.",
    without: "Without it, that time can't be sorted and shows as Unsorted.",
  },
  {
    kind: "screen_recording",
    name: "Window titles and screenshots",
    mac: "Screen Recording",
    why: "Which document, chat or tab you were in, read by OCR on this Mac.",
    without: "Without it, MyDay only knows the app, not what you did in it.",
  },
  {
    kind: "full_disk_access",
    name: "Your activity on iPhone and this computer",
    mac: "Full Disk Access",
    why: "Per-app time from every device signed in to your Apple ID, as macOS keeps it.",
    without: "Without it, your iPhone app time is missing.",
  },
];

export function PermissionsSection() {
  const [check, setCheck] = useState<PermissionCheck | null>(null);
  const [asked, setAsked] = useState(false);
  const load = useCallback(() => {
    md.permissionCheck()
      .then(setCheck)
      .catch(() => undefined);
  }, []);
  useEffect(load, [load]);
  useVisibleInterval(load, asked ? 4_000 : 10_000, [load, asked]);
  useEffect(() => {
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  }, [load]);

  if (!check) return <div className="m-empty">Checking with macOS...</div>;
  const on = (k: Kind) => (check.state ? check.state[k] : !check.missing.includes(k));
  const allow = (k: Kind) => {
    setAsked(true);
    md.requestPermission(k)
      .catch(() => undefined)
      .finally(load);
  };

  return (
    <div className="m-level m-perms">
      {ROWS.map((r) => {
        const ok = on(r.kind);
        return (
          <div className="m-source" key={r.kind}>
            <div>
              {r.name} <span className="m-tag">{r.mac}</span>
              <div className="d">
                {r.why} {r.without}
              </div>
              {!ok && (
                <div className="d m-perms-fix">
                  If MyDay isn't in System Settings › Privacy & Security › {r.mac}, click Allow. If it is, switching it off and on again won't fix it: macOS stopped trusting this copy of MyDay. Select MyDay, click <b>−</b> to remove it, then click <b>+</b> and add MyDay from Applications, and reopen MyDay.{" "}
                  <button className="m-link" onClick={() => md.openLink(FIX_PERMISSIONS_URL).catch(() => undefined)}>
                    Step-by-step guide
                  </button>{" "}
                  <button className="m-link" onClick={() => md.openLink(permissionUrl(r.kind)).catch(() => undefined)}>
                    Learn more
                  </button>
                </div>
              )}
            </div>
            <div className="m-rowx">
              <span className={`m-status ${ok ? "ok" : "warn"}`}>{ok ? "On" : "Off"}</span>
              {!ok && (
                <>
                  <button className="m-btn sm" onClick={() => allow(r.kind)}>
                    Allow
                  </button>
                  <button className="m-btn sm ghost" onClick={() => md.openPrivacyPane(r.kind).catch(() => undefined)}>
                    Open System Settings
                  </button>
                </>
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
}
