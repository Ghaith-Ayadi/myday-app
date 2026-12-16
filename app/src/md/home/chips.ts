/**
 * The chips beside the date: Computer, Phone, TV. One for each device the day is built from, each
 * with the last time it reported, and the Computer one with when the day was last sorted. Plain
 * data in, plain data out (no React, no app imports), so `npm test` can run it:
 * tests/chips.test.ts.
 *
 * They replace the single "Sorted until 20:07" pill (Ayadi, 8 Dec: "these should be 3 chips.
 * Computer, Phone, and TV if it's used. each should say the last time the sync happened. and the
 * computer one says when the sorting happens"). That pill showed the oldest time of all sources,
 * so the iPhone's app time, which iOS sends about hourly by design, held it an hour back all day.
 */
import type { DayView } from "../api";

const MIN = 60_000;
const HOUR = 60 * MIN;

export type ChipKind = "computer" | "phone" | "tv";
export type SourceChip = {
  kind: ChipKind;
  /** "Computer · sorted 21:01". */
  text: string;
  /** One or two plain sentences: the tooltip on the Mac, the note under a tapped chip on the iPhone. */
  why: string;
  /** Clearly stale: the orange tint. */
  warn: boolean;
  /** The time the chip shows (Unix ms), null for "not sorted yet": a click compares it after. */
  at: number | null;
};

/** Opening the app sorts the day again when the last sort is older than this. */
export const SORT_AGAIN_MS = 10 * MIN;

/**
 * When a chip turns orange. Each is a few missed turns of what normally keeps that device fresh:
 * - computer: the Mac sorts whenever its window is opened after 10 minutes, so 30 is three missed.
 * - macView (on the iPhone): the Mac sends its view every 5 minutes, so 15 is three missed.
 * - phone: the iPhone syncs when it is opened and when iOS wakes it (a place, Health, the hourly
 *   wake), so 2 hours is two missed hourly wakes. 30 minutes, the old pill's limit, was orange
 *   most of the day for a phone lying on the desk.
 * - tv: a TV in use is read every 15 minutes, so 45 is three missed.
 */
export const STALE = { computer: 30 * MIN, macView: 15 * MIN, phone: 2 * HOUR, tv: 45 * MIN };

export function clock(ts: number) {
  const d = new Date(ts);
  return `${d.getHours()}:${String(d.getMinutes()).padStart(2, "0")}`;
}

/** "15:20" today, "yesterday 22:10", else "21 Nov 18:05". */
export function stamp(ts: number, now = Date.now()) {
  const d = new Date(ts);
  const days = Math.round((new Date(now).setHours(0, 0, 0, 0) - new Date(ts).setHours(0, 0, 0, 0)) / (24 * HOUR));
  if (days <= 0) return clock(ts);
  if (days === 1) return `yesterday ${clock(ts)}`;
  return `${d.getDate()} ${d.toLocaleString("en", { month: "short" })} ${clock(ts)}`;
}

/** Whether opening the app should sort again: never sorted, or more than 10 minutes ago. */
export function sortDue(sortedAt: number | null | undefined, now: number) {
  return sortedAt == null || now - sortedAt > SORT_AGAIN_MS || sortedAt > now;
}

/** Whether a day shows chips at all: today, and a past day while late data can still arrive. */
const live = (view: DayView) => view.is_today || view.day.settling;

/**
 * The chips for a day, in order: Computer, Phone, TV. None on a settled past day, and none for a
 * device the person does not have. `onPhone`: the iPhone shows the Mac's view of the day, so its
 * Computer chip is when the Mac made that view, and its Phone chip is its own last sync.
 *
 * A view from a Mac of before the chips has no `sources`: the Computer chip still works on the
 * iPhone (the phone knows when the view arrived), the Phone chip falls back to the devices list
 * on the Mac, and there is no TV chip.
 */
export function sourceChips(view: DayView, now: number, onPhone = false): SourceChip[] {
  if (!live(view)) return [];
  const out: SourceChip[] = [];
  const at = (ts: number) => stamp(ts, now);
  const src = view.sources ?? [];
  const mac = view.devices.find((d) => d.kind === "mac");
  const apps = src.find((s) => s.kind === "phone_apps");
  const appNote = apps ? ` App time up to ${at(apps.at)}; iOS sends it about hourly.` : "";

  // Computer
  if (onPhone) {
    const t = view.from_mac_at;
    if (t != null) {
      out.push({
        kind: "computer",
        text: `Computer · sorted ${at(t)}`,
        why: `Your day as ${mac?.name ?? "the Mac"} sorted it at ${at(t)}. It sends a fresh one every 5 minutes while it is awake and on this Wi-Fi.`,
        warn: view.is_today && now - t > STALE.macView,
        at: t,
      });
    }
  } else {
    const t = view.sorted_at;
    out.push(
      t != null
        ? { kind: "computer", text: `Computer · sorted ${at(t)}`, why: `MyDay fetched everything and sorted this day at ${at(t)}. It sorts again when you open it after 10 minutes; click to sort now.`, warn: now - t > STALE.computer, at: t }
        : { kind: "computer", text: "Computer · not sorted yet", why: "This day has not been sorted on this computer yet. Click to sort now.", warn: true, at: null },
    );
  }

  // Phone
  const phone = src.find((s) => s.kind === "phone");
  if (onPhone) {
    const t = view.phone_synced_at ?? phone?.at;
    if (t != null) {
      const warn = now - t > STALE.phone;
      out.push({ kind: "phone", text: `Phone · synced ${at(t)}`, why: `This iPhone last synced with the Mac at ${at(t)}.${warn ? " Pull down to sync now." : appNote}`, warn, at: t });
    }
  } else if (phone) {
    const warn = now - phone.at > STALE.phone;
    out.push({ kind: "phone", text: `Phone · synced ${at(phone.at)}`, why: `${phone.name} last synced with this Mac at ${at(phone.at)}.${warn ? " Open MyDay on the iPhone to send the rest." : appNote}`, warn, at: phone.at });
  } else if (apps) {
    // No iPhone app paired, but macOS hands over the iPhone's app time by itself.
    out.push({ kind: "phone", text: `Phone · synced ${at(apps.at)}`, why: `App time from your iPhone, up to ${at(apps.at)}. iOS sends it to this Mac about hourly.`, warn: false, at: apps.at });
  } else if (view.sources === undefined) {
    const d = view.devices.filter((d) => d.kind === "iphone" && d.last_seen != null).sort((a, b) => (b.last_seen ?? 0) - (a.last_seen ?? 0))[0];
    if (d?.last_seen != null) {
      const warn = now - d.last_seen > STALE.phone;
      out.push({ kind: "phone", text: `Phone · synced ${at(d.last_seen)}`, why: `${d.name} last synced with this Mac at ${at(d.last_seen)}.${warn ? " Open MyDay on the iPhone to send the rest." : ""}`, warn, at: d.last_seen });
    }
  }

  // TV: one chip, the TV read most recently; the others are named in the note.
  const tvs = src.filter((s) => s.kind === "tv").sort((a, b) => b.at - a.at);
  if (tvs.length) {
    const tv = tvs[0];
    const others = tvs.length > 1 ? ` Also ${tvs.slice(1).map((s) => `${s.name} at ${at(s.at)}`).join(", ")}.` : "";
    out.push({ kind: "tv", text: `TV · synced ${at(tv.at)}`, why: `${tv.name} was last read ${onPhone ? "by the Mac " : ""}at ${at(tv.at)}. MyDay reads it every 15 minutes while it is on.${others}`, warn: now - tv.at > STALE.tv, at: tv.at });
  }
  return out;
}

/** The sort in a few lowercase words, for the menu bar's footer: "sorted 21:01". */
export function settleWords(view: DayView, now = Date.now()) {
  if (!live(view)) return "settled";
  if (view.sorted_at != null) return `sorted ${stamp(view.sorted_at, now)}`;
  if (view.sources !== undefined) return "not sorted yet";
  // A view from before the chips.
  const su = view.sorted_until;
  if (su != null) return Math.min(now, view.day.end) - su < 2 * MIN ? "up to date" : `sorted until ${clock(su)}`;
  return "still settling";
}
