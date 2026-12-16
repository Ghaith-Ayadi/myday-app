/** Time another source owns: sleep, the TV, the iPhone, away from every screen, estimated days. */
import { THE_MAC, YOUR_MAC } from "../../platform";
import { useState, type ReactNode } from "react";
import { md, type BlockDetail, type MdEvent } from "../api";
import { asOf, errText } from "../ui";
import { TimeRange, fromInput, toInput } from "./AddTime";
import { clockRange, dur, fullStop, hhmm, type PEntry } from "./model";
import { sleepWords, type Night } from "../sleepSource";

/** Where a night came from, and what you can do about it. */
export function SleepNote({
  start,
  end,
  seg,
  events,
  added,
  phone,
  dayStart,
  dayEnd,
  mobile,
  onChanged,
}: {
  start: number;
  end: number;
  /** The night's segment: with the estimator's evidence (`uses`, `behind`, `doubtful`) in newer builds. */
  seg: ({ estimated?: boolean; detail?: string | null } & Partial<Omit<Night, "start" | "end">>) | null;
  events: MdEvent[];
  added: BlockDetail["added"];
  phone: boolean;
  dayStart: number;
  dayEnd: number;
  mobile: boolean;
  onChanged: (what: string) => void;
}) {
  const health = events.find((e) => e.kind === "health.sleep" && !e.estimated && e.end > start && e.start < end);
  const mine = (added ?? []).find((a) => a.category === "sleep" && a.end > start && a.start < end);
  const estimated = !health && !mine && (seg?.estimated ?? true);
  const [editing, setEditing] = useState(false);
  const [from, setFrom] = useState(toInput(start, dayEnd));
  const [to, setTo] = useState(toInput(end, dayEnd));
  const [err, setErr] = useState<string | null>(null);
  const run = async (f: () => Promise<unknown>, what: string) => {
    setErr(null);
    try {
      await f();
      setEditing(false);
      onChanged(what);
    } catch (e) {
      setErr(`That did not save: ${fullStop(errText(e))} Nothing changed.`);
    }
  };
  const addSleep = (a: number, b: number) => md.addBlock({ start: a, end: b, category: "sleep", project: null, note: "Sleep" });
  const writer = (seg?.detail ?? health?.source ?? "").trim();
  // An estimate says what it rests on: each device's last and first use, and whose sync is late.
  const words = estimated ? sleepWords({ start, end, estimate_from: seg?.estimate_from, behind: seg?.behind ?? undefined, uses: seg?.uses ?? undefined, doubtful: seg?.doubtful }, clockRange(start, end, dayEnd), phone) : null;
  const times = (
    <TimeRange from={from} to={to} setFrom={setFrom} setTo={setTo} dayStart={dayStart} dayEnd={dayEnd} />
  );
  const save = (f: (a: number, b: number) => Promise<unknown>) => {
    const a = fromInput(from, dayStart, dayEnd);
    const b = fromInput(to, dayStart, dayEnd);
    if (!(b > a)) return setErr("The end has to be after the start.");
    run(() => f(a, b), `Sleep set to ${clockRange(a, b, dayEnd)}.`);
  };
  return (
    <div className="sp-note">
      <div>
        {mine ? (
          <p>
            <b>Added by you</b>, {clockRange(start, end, dayEnd)}.
          </p>
        ) : health ? (
          <p>
            <b>From Apple Health</b>
            {writer && !/apple health/i.test(writer) ? `, written by ${writer}` : ""}. {clockRange(start, end, dayEnd)}.
          </p>
        ) : (
          <p>
            <span className="sp-tag sp-lab">estimate</span>
            {words!.sub}. MyDay counts it as sleep.
          </p>
        )}
        {words?.note && <p className="sp-sec" style={{ marginTop: 4 }}>{words.note}</p>}
        {estimated && (
          <p className="sp-sec" style={{ marginTop: 4 }}>
            Wear a watch or ring? Its app needs Background App Refresh on, so last night reaches Apple Health by morning.
          </p>
        )}
        {editing && <div style={{ marginTop: 8 }}>{times}</div>}
        {err && <p className="sp-sec" role="alert">{err}</p>}
        {!mobile && (estimated || mine) && (
          <div className="sp-acts">
            {editing ? (
              <>
                <button className="sp-btn primary" onClick={() => save(mine ? async (a, b) => (await md.removeOverride(mine.id), addSleep(a, b)) : addSleep)}>
                  Save times
                </button>
                <button className="sp-btn ghost" onClick={() => setEditing(false)}>
                  Cancel
                </button>
              </>
            ) : (
              <>
                {estimated && (
                  <button className="sp-btn" onClick={() => run(() => addSleep(start, end), "Saved: you slept then.")}>
                    Yes, I slept
                  </button>
                )}
                <button className="sp-btn" onClick={() => setEditing(true)}>
                  Change times
                </button>
                {mine && (
                  <button className="sp-btn ghost" onClick={() => run(() => md.removeOverride(mine.id), "Taken off: that was not sleep.")}>
                    This was not sleep
                  </button>
                )}
              </>
            )}
          </div>
        )}
        {health && !mine && <p className="sp-sec" style={{ marginTop: 4 }}>Apple Health has the last word on its own nights: change it in the Health app.</p>}
      </div>
    </div>
  );
}

/** An info note with a ×: once closed it stays closed (kept on this device). */
function Hint({ id, children }: { id: string; children: ReactNode }) {
  const key = `myday-panel-hint-${id}`;
  const [gone, setGone] = useState(() => {
    try {
      return localStorage.getItem(key) === "1";
    } catch {
      return false;
    }
  });
  const [fading, setFading] = useState(false);
  if (gone) return null;
  const close = () => {
    try {
      localStorage.setItem(key, "1");
    } catch {
      /* no storage: it hides for now */
    }
    setFading(true);
    window.setTimeout(() => setGone(true), 180);
  };
  return (
    <div className={`sp-note sp-hint${fading ? " gone" : ""}`}>
      {children}
      <button className="sp-hint-x" aria-label="Dismiss" title="Dismiss" onClick={close}>
        <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" aria-hidden="true">
          <path d="M6 6l12 12M18 6 6 18" />
        </svg>
      </button>
    </div>
  );
}

export function TvNote() {
  return (
    <Hint id="tv">
      <p className="sp-sec">MyDay sees which app was on the TV, not what played.</p>
    </Hint>
  );
}

export function IphoneNote({ syncedAt }: { syncedAt: number | null }) {
  return (
    <Hint id="iphone">
      <p className="sp-sec">
        From your iPhone's Screen Time{syncedAt ? `, last synced ${asOf(syncedAt)}` : ""}. A label for an iPhone app is a rule for that app, made on your Mac.
      </p>
    </Hint>
  );
}

export function PhoneNote() {
  return (
    <Hint id="phone">
      <p className="sp-sec">Your Mac applies changes and sends the day back, usually in under a minute. Screenshots stay on the Mac.</p>
    </Hint>
  );
}

export function EstimatedNote() {
  return (
    <Hint id="estimated">
      <p className="sp-sec">
        <span className="sp-tag sp-lab">estimated</span>
        MyDay estimated this from your app and browser history before it was installed.
      </p>
    </Hint>
  );
}

const AWAY_NAME: Record<string, string> = { locked: "Mac locked", sleep: "Mac asleep", idle: "No keyboard or mouse" };

/** Why time is Away, in the Mac's own words: stretches of a minute or more (shorter ones explain nothing). */
export function AwayRows({ away, dayEnd }: { away: NonNullable<BlockDetail["away"]>; dayEnd: number }) {
  const list = away.filter((a) => a.end - a.start >= 60_000);
  if (!list.length) return null;
  return (
    <section className="sp-section" aria-label={`What ${THE_MAC} saw`}>
      <div className="sp-sh">
        <span className="sp-lab">What {THE_MAC} saw</span>
      </div>
      <div className="sp-list">
        {list.map((a) => (
          <div className="sp-row" key={`${a.kind}:${a.start}`}>
            <span className="sp-ic" aria-hidden="true">
              <span className="sp-swatch" style={{ width: 10, height: 10, background: "var(--untracked)", boxShadow: "inset 0 0 0 1px var(--line)" }} />
            </span>
            <span className="sp-open">
              <span className="sp-name">{AWAY_NAME[a.kind] ?? `Away from ${THE_MAC}`}</span>
              <span className="sp-num sp-sec">{clockRange(a.start, a.end, dayEnd)}</span>
            </span>
            <span />
            <span className="sp-num">{dur(a.end - a.start)}</span>
          </div>
        ))}
      </div>
    </section>
  );
}

/** A stretch another source owns names the Mac's windows in one quiet line. */
export function MacAlso({ entries }: { entries: PEntry[] }) {
  const total = entries.reduce((a, e) => a + e.ms, 0);
  if (total < 60_000) return null;
  const by = new Map<string, number>();
  for (const e of entries) by.set(e.app, (by.get(e.app) ?? 0) + e.ms);
  const top = [...by].sort((a, b) => b[1] - a[1]);
  return (
    <p className="sp-sec sp-also">
      Also on {YOUR_MAC}: {top.slice(0, 3).map(([n]) => n).join(", ")}
      {top.length > 3 ? ` and ${top.length - 3} more` : ""}, <span className="sp-num">{dur(total)}</span>
    </p>
  );
}

/** "Nothing was recorded here. MyDay was paused from 9:10 to 9:40." when the Mac says so. */
export function emptyText(away: BlockDetail["away"]) {
  const paused = (away ?? []).find((a) => a.kind === "paused");
  return paused ? `Nothing was recorded here. MyDay was paused from ${hhmm(paused.start)} to ${hhmm(paused.end)}.` : "Nothing was recorded here.";
}
