// What an estimated night rests on, in words: each device's last use before it and first use
// after it, a plain note when a device had not synced up to the wake (so the night may end too
// late), and one when it runs over 10 hours. Pure, for the sleep panels on the Mac and the iPhone
// (BlockParts SleepSource) and for tests/sleepSource.test.ts.

export type Behind = { device: string; since: number };
export type DeviceUse = { device: string; last?: number | null; first?: number | null };

/** The night as the estimator gave it; the optional fields are missing in days from older builds. */
export type Night = { start: number; end: number; estimate_from?: string[]; behind?: Behind[]; uses?: DeviceUse[]; level?: number; doubtful?: boolean };

export type SleepWords = {
  /** The line under "Estimated from your activity". */
  sub: string;
  /** Said under the panel when a device is behind or the night is over 10 hours, else null. */
  note: string | null;
};

const clock = (ts: number) => {
  const d = new Date(ts);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
};

/** The iPhone's app time and its own motion are both the iPhone. */
const deviceName: Record<string, string> = { mac: "Mac", iphone: "iPhone", motion: "iPhone" };

/**
 * The words for an estimated night. `quiet` is its time ("01:17-07:49", "until 07:49"), used for
 * nights from older builds; `phone` says whether this is the iPhone's app.
 */
export function sleepWords(n: Night, quiet: string, phone: boolean): SleepWords {
  const uses = n.uses ?? [];
  const behind = n.behind ?? [];
  const notes: string[] = [];
  // Whose sync is late, one plain sentence each: the iPhone's (its app time or its own motion),
  // and the Mac's (only the iPhone waits on the Mac).
  const phoneSince = Math.min(...behind.filter((b) => b.device !== "mac").map((b) => b.since));
  if (Number.isFinite(phoneSince)) notes.push(`Your iPhone hasn't synced with the Mac since ${clock(phoneSince)}, so this may end too late.`);
  const mac = behind.find((b) => b.device === "mac");
  if (mac) notes.push(`Your Mac hasn't synced with this iPhone since ${clock(mac.since)}, so this may end too late.`);
  if (n.doubtful) notes.push("Over 10 hours, probably missing data from a device.");
  const note = notes.length ? notes.join(" ") : null;
  if (!uses.length) {
    // A night from an older build says nothing of its devices.
    return { sub: `No ${phone ? "Mac or iPhone" : "Mac"} use ${quiet}`, note };
  }
  const pick = (k: "last" | "first", better: (a: number, b: number) => boolean) =>
    uses.reduce<DeviceUse | null>((best, u) => (u[k] != null && (best == null || better(u[k]!, best[k]!)) ? u : best), null);
  const last = pick("last", (a, b) => a > b);
  const first = pick("first", (a, b) => a < b);
  const parts = [
    last ? `Last use: ${deviceName[last.device] ?? last.device} ${clock(last.last!)}` : null,
    first ? `First use: ${deviceName[first.device] ?? first.device} ${clock(first.first!)}` : null,
  ].filter(Boolean);
  return { sub: parts.length ? parts.join(" · ") : `Quiet ${quiet}`, note };
}
