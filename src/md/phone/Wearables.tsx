/**
 * Watches, rings and bands in Apple Health. Once Health is on, the iPhone asks Health who wrote
 * sleep, steps or workouts lately. A wearable seen there is done. None seen while Health is on
 * usually means the watch or ring is not shared with Health yet (Garmin, Whoop, Oura and the rest
 * each have a switch for it in their own app), so this asks, with a guide per brand on
 * trymyday.com. Used in the onboarding's Apple Health card, in Setup on the iPhone, and (without
 * the list) in Settings › Devices and sync on the Mac.
 */
import { useCallback, useEffect, useState } from "react";
import { md, type LateSleep, type Wearable } from "../api";
import { lateSleepCopy } from "./lateSleep";
import "./wearables.css";

export const GUIDES_URL = "https://trymyday.com/guides/";
/** Same order and slugs as myday_core::wearables::GUIDED. */
export const GUIDED: { brand: string; slug: string }[] = [
  { brand: "Garmin", slug: "garmin" },
  { brand: "Whoop", slug: "whoop" },
  { brand: "Oura", slug: "oura" },
  { brand: "Coros", slug: "coros" },
  { brand: "Fitbit", slug: "fitbit" },
  { brand: "Xiaomi", slug: "xiaomi" },
  { brand: "Huawei", slug: "huawei" },
];

const open = (slug?: string) => void md.openLink(slug ? `${GUIDES_URL}${slug}.html` : `${GUIDES_URL}#wearables`).catch(() => undefined);

/** The wearables writing to Health; null until known (or when Health is off). */
export function useWearables(healthOn: boolean): Wearable[] | null {
  const [list, setList] = useState<Wearable[] | null>(null);
  useEffect(() => {
    if (!healthOn) return setList(null);
    let live = true;
    md.healthDevices()
      .then((l) => live && setList(l))
      .catch(() => live && setList(null));
    return () => {
      live = false;
    };
  }, [healthOn]);
  return list;
}

/** One chip per guided brand, then "Something else". */
export function GuideChips({ className = "m-chip big" }: { className?: string }) {
  return (
    <div className="wear-chips">
      {GUIDED.map((g) => (
        <button key={g.slug} className={className} onClick={() => open(g.slug)}>
          {g.brand}
        </button>
      ))}
      <button className={className} onClick={() => open()}>
        Something else
      </button>
    </div>
  );
}

/**
 * Whether last night's sleep is late (asked when the day opens and each time the app comes back
 * on screen), and the "Don't show again" that turns the notice off for good.
 */
function useLateSleep(active: boolean): [LateSleep | null, () => void] {
  const [late, setLate] = useState<LateSleep | null>(null);
  useEffect(() => {
    if (!active) return setLate(null);
    let live = true;
    const ask = () =>
      md
        .lateSleep()
        .then((n) => live && setLate(n))
        .catch(() => live && setLate(null));
    const onShow = () => document.visibilityState === "visible" && ask();
    ask();
    document.addEventListener("visibilitychange", onShow);
    return () => {
      live = false;
      document.removeEventListener("visibilitychange", onShow);
    };
  }, [active]);
  const never = useCallback(() => {
    setLate(null);
    md.setSetting("late_sleep_notice", "off").catch(() => undefined);
  }, []);
  return [late, never];
}

/**
 * On the iPhone's day: one quiet note when a watch or ring's night has not reached Apple Health
 * by late morning. The cause first (Background App Refresh for the wearable's app), the brand's
 * guide, and "Don't show again", which is kept with the app's settings.
 */
export function LateSleepNote({ active }: { active: boolean }) {
  const [late, never] = useLateSleep(active);
  if (!late) return null;
  const c = lateSleepCopy(late);
  const go = (url: string) => void md.openLink(url).catch(() => undefined);
  return (
    <aside className="late-sleep" role="note" aria-label={c.title}>
      <b>{c.title}</b>
      <p>{c.body}</p>
      <div className="late-sleep-acts">
        <button className="go" onClick={() => go(c.guide.url)}>
          {c.guide.label}
        </button>
        {c.settings && (
          <button className="go" onClick={() => go("app-settings:")}>
            Open Settings
          </button>
        )}
        <button className="never" onClick={never}>
          Don't show again
        </button>
      </div>
    </aside>
  );
}

function names(list: Wearable[]) {
  const n = list.map((w) => w.brand);
  return n.length <= 1 ? n.join("") : `${n.slice(0, -1).join(", ")} and ${n[n.length - 1]}`;
}

/**
 * On the iPhone, under Apple Health: the wearables seen, or the ask to share one with Health.
 * `ok` and `note` are the class names of the surrounding screen's lines.
 */
export function WearablesNote({ healthOn, ok, note }: { healthOn: boolean; ok: string; note: string }) {
  const list = useWearables(healthOn);
  if (!healthOn || list === null) return null;
  if (list.length > 0) return <p className={ok}>{names(list)} {list.length === 1 ? "shares" : "share"} with Apple Health.</p>;
  return (
    <div className="wear-ask">
      <p className={note}>
        <b>Wear a watch or ring?</b> We don't see one in Apple Health yet. Turn on sharing with Apple Health in its own app and MyDay gets your sleep and workouts from it.
      </p>
      <GuideChips />
    </div>
  );
}
