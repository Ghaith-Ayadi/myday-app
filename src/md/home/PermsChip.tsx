/**
 * The red "2 Permissions" chip in the main window's top bar, right of "11 to check": shown while
 * macOS refuses a permission MyDay needs (most often right after an update signed differently,
 * when System Settings still shows MyDay switched on but macOS no longer trusts it). A click opens
 * Settings › Permissions. Same check as the menu bar's missing permissions card
 * (`permission_check`, which asks macOS itself), and shown even when that card was put off with
 * "Later": time MyDay can't read turns Unsorted, so this never hides. Checks every 30 s and on focus.
 */
import { useCallback, useEffect, useState } from "react";
import { md } from "../api";
import { useVisibleInterval } from "../ui";

export function PermsChip({ onOpen }: { onOpen: () => void }) {
  const [n, setN] = useState(0);
  const load = useCallback(() => {
    md.permissionCheck()
      .then((c) => setN(c.missing.length))
      .catch(() => undefined);
  }, []);
  useEffect(load, [load]);
  useVisibleInterval(load, 30_000, [load]);
  useEffect(() => {
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  }, [load]);
  if (n === 0) return null;
  return (
    <button className="hxa-chip perms" onClick={onOpen} title="macOS is refusing what MyDay needs to read your day. Open Settings › Permissions.">
      <i /> {n} {n === 1 ? "Permission" : "Permissions"}
    </button>
  );
}
