/**
 * The menu bar glance in the Journal style (the Mac Day window and the iPhone home): warm paper,
 * the Dome, a one-line headline, the block you are in with its label shown quietly (a category chip
 * and a small "Change" that opens Work / Play / Other only when tapped; it never poses a question,
 * real asking is Quick check at the start and end of the day; an unsure block just says "unsure"),
 * the day as one
 * smoothed band, six small tiles and the top projects. Hovering a tile or a project opens the same
 * side panel as before (App.tsx's Flyout), so the drill-down into apps, sites, accounts and windows
 * is unchanged. The legacy glance (Glance.tsx) stays as it was; App.tsx picks one.
 */
import { MOD } from "../../platform";
import "@fontsource/bricolage-grotesque/latin-500.css";
import "@fontsource/bricolage-grotesque/latin-600.css";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Status } from "../../api";
import { useFlyRow } from "../../flyout";
import { md, type Card, type DayView, type PhoneData } from "../api";
import { cleanLabel, clock, dur, HOUR, MIN, moveSpans, settleWords, smooth, total, useSort } from "../home/shared";
import { AppIcon, asOf, cardTitle, catColor, catName, MydayMark, optimistic, ProjectMark, useAppIcons, useVisibleInterval } from "../ui";
import { useWhatsNew, WhatsNewCard } from "../../whatsnew/WhatsNewCard";
import { PAUSE_CHOICES, pausedWords } from "../pause";
import { CheckStack } from "./CheckStack";
import { PermsCard } from "./PermsCard";
import "./glance.css";

const TILES = ["work", "play", "sleep", "move", "people", "untracked"] as const;
const FIX = ["work", "play", "other"] as const;

/** The last day drawn, kept across the popover's remount on hide so it shows at once on the next click. */
const kept: { view: DayView | null; phone: PhoneData | null; paused: number } = { view: null, phone: null, paused: 0 };

export function GlanceJournal({ status }: { status: Status | null }) {
  const [view, setView] = useState<DayView | null>(kept.view);
  const [phone, setPhone] = useState<PhoneData | null>(kept.phone);
  const [paused, setPaused] = useState(kept.paused);
  const [now, setNow] = useState(Date.now());
  const [fixMsg, setFixMsg] = useState<string | null>(null);
  /** The choice shown right away, keyed by the block's start, until the saved day comes back. */
  const [chosen, setChosen] = useState<{ start: number; category: string } | null>(null);
  const [changing, setChanging] = useState(false);
  /** The check cards are open in place of the headline and the block. */
  const [checking, setChecking] = useState(false);

  const load = useCallback(() => {
    setNow(Date.now());
    md.day(null)
      .then((v) => {
        kept.view = v;
        setView(v);
      })
      .catch(() => undefined);
    md.phoneData()
      .then((p) => {
        kept.phone = p;
        setPhone(p);
      })
      .catch(() => setPhone(null));
    md.getSetting("paused_until")
      .then((v) => {
        kept.paused = Number(v) || 0;
        setPaused(kept.paused);
      })
      .catch(() => undefined);
  }, []);
  useEffect(load, [load]);
  useVisibleInterval(load, 30_000, [load]);
  // Opening the menu bar's popover is opening the app: the day is sorted again when the last
  // sort is more than 10 minutes old, as in the Day window.
  useSort(view, load);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey && (e.key === "o" || e.key === "O")) {
        e.preventDefault();
        md.openDay();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  useEffect(() => {
    if (!fixMsg) return;
    const t = window.setTimeout(() => setFixMsg(null), 3200);
    return () => window.clearTimeout(t);
  }, [fixMsg]);

  const isPaused = paused > now;
  const setPause = async (until: number) => {
    kept.paused = until;
    setPaused(until);
    setNow(Date.now());
    await md.setSetting("paused_until", String(until));
  };

  const d = view?.day;
  const cats = view?.categories;
  // The last block with windows (a session, not a break): the one "is this right?" acts on.
  const last: Card | undefined = d ? [...d.cards].reverse().find((c) => c.window_ids.length > 0 && c.kind !== "break" && c.kind !== "off") : undefined;
  const lastLive = !!last && last.end >= now - 5 * MIN;
  const icons = useAppIcons(last?.top.slice(0, 4).map((t) => t.bundle_id) ?? []);
  const runs = useMemo(() => (d ? smooth(d.ribbon, d.start, Math.min(d.end, d.start + d.elapsed_ms), 10, moveSpans(d.lanes)) : []), [d]);
  const flyRow = useFlyRow();
  const wn = useWhatsNew();

  const live = !!status?.running && status.active && !status.locked && !isPaused;
  const state = isPaused ? pausedWords(paused, now) : !status ? "" : !status.running ? "Not tracking" : status.locked ? "Screen locked" : !status.active ? "Idle" : "Tracking";
  // The dot's tooltip: the state, and what it sees right now when live.
  const dotTip = [state, live && status?.app_name ? [status.app_name, status.domain || (status.title ? cleanLabel(status.title) : null)].filter(Boolean).join(" · ") : null].filter(Boolean).join(": ");
  const nowWhat = live && status?.app_name ? [status.app_name, status.domain || (status.title ? cleanLabel(status.title) : null)].filter(Boolean).join(" · ") : null;

  const fix = (category: string) => {
    if (!last) return;
    const project = category === "work" ? last.project ?? last.top.find((t) => t.project)?.project ?? null : null;
    const before = chosen;
    optimistic(
      () => {
        setChosen({ start: last.start, category });
        setChanging(false);
        setFixMsg(`Moved to ${catName(category, cats)}${project ? `, ${project}` : ""}`);
      },
      async () => {
        await md.fixBlock({ start: last.start, end: last.end, windowIds: last.window_ids, category, project, always: false, span: true });
        load();
      },
      () => setChosen(before),
      () => setFixMsg("Could not change it"),
    );
  };
  const shownCat = last && chosen?.start === last.start ? chosen.category : last?.category;
  // "unsure" only where Quick check could ask: at least 3 minutes of unsure time (Ayadi, Dec 1: it
  // never asks about less). Shorter doubts would say "unsure" here while "to check" stays hidden.
  const unsure = !!last && !(chosen?.start === last.start) && last.unsure_ms >= 3 * 60_000;

  const len = d ? d.length_ms : 24 * HOUR;
  const pct = (t: number) => (d ? ((t - d.start) / len) * 100 : 0);

  return (
    <div className="gj-card">
      <header className="gj-head">
        <button className="gj-brand" onClick={() => md.openDay()} title={`Open MyDay (${MOD}O)`}>
          <MydayMark size={20} />
          <span>MyDay</span>
        </button>
        <div className="gj-head-r">
          {view && view.unsure_blocks > 0 && !checking && (
            <button className="gj-ask" onClick={() => setChecking(true)} title="Check what MyDay was unsure about, right here">
              <i /> {view.unsure_blocks} to check
            </button>
          )}
          <PauseMenu paused={isPaused} words={isPaused ? state : null} onPick={setPause} />
        </div>
      </header>

      <div className="gj-scroll">
        {checking && view && (
          <CheckStack
            cats={view.categories}
            projects={view.projects}
            onChanged={load}
            onClose={() => {
              setChecking(false);
              load();
            }}
          />
        )}

        {!checking && <PermsCard />}

        {(() => {
          if (checking) return null;
          const rightNow = last && (
              <section className="gj-block" style={{ ["--c" as string]: catColor(shownCat ?? last.category, cats) }}>
                <div className="gj-block-top">
                  <span className="gj-label">
                    <i className={`gj-dot ${live ? "on" : isPaused ? "paused" : ""}`} title={dotTip || undefined} aria-label={state || undefined} role="status" />
                    {lastLive ? "Right now" : "Last block"}
                  </span>
                  <span className="gj-len">
                    {clock(last.start)} to {lastLive ? "now" : clock(last.end)} · {dur((lastLive ? now : last.end) - last.start)}
                  </span>
                </div>
                <div className="gj-block-title">
                  {last.project && <ProjectMark name={last.project} info={view?.projects.find((x) => x.name === last.project)} size={18} />}
                  <b>{cardTitle(last)}</b>
                </div>
                <div className="gj-block-meta">
                  <span className="apps">
                    {[...new Map(last.top.map((t) => [t.bundle_id, t])).values()].slice(0, 3).map((t) => (
                      <AppIcon key={t.bundle_id} bundle={t.bundle_id} name={t.app} icons={icons} size={16} />
                    ))}
                  </span>
                  <span className="what">{lastLive && nowWhat ? nowWhat : last.top.slice(0, 2).map((t) => cleanLabel(t.label)).join(", ")}</span>
                </div>
                <div className="gj-fix" role="group" aria-label="Category of this block">
                  {fixMsg ? (
                    <span className="gj-done">{fixMsg}</span>
                  ) : changing ? (
                    FIX.map((c) => (
                      <button key={c} className={shownCat === c ? "on" : ""} style={{ ["--c" as string]: catColor(c, cats) }} onClick={() => fix(c)}>
                        <i />
                        {catName(c, cats)}
                      </button>
                    ))
                  ) : (
                    <>
                      <span className="gj-cat" style={{ ["--c" as string]: catColor(shownCat ?? last.category, cats) }}>
                        <i />
                        {catName(shownCat ?? last.category, cats)}
                      </span>
                      {unsure && <span className="gj-unsure">unsure</span>}
                      <button className="gj-change" onClick={() => setChanging(true)} title="Change the category of this block">
                        Change
                      </button>
                    </>
                  )}
                </div>
              </section>
          );
          const news = wn.news && <WhatsNewCard release={wn.news} leaving={wn.leaving} onDismiss={wn.dismiss} onOpen={wn.open} />;
          if (!news) return rightNow;
          // What's new lies on top of Right now; dismissed, it slides off and Right now is there under it.
          if (wn.leaving)
            return (
              <div className="gj-wn-over">
                {rightNow}
                {news}
              </div>
            );
          return (
            <div className="gj-wn-deck">
              {last && <div className="gj-behind" style={{ ["--c" as string]: catColor(shownCat ?? last.category, cats) }} />}
              {news}
            </div>
          );
        })()}

        {d && d.elapsed_ms > 0 && (
          <section className="gj-band" aria-label="Your day so far">
            <div className="track">
              {runs.map((r) => (
                <span
                  key={r.start}
                  className={`run ${r.category === "untracked" ? "untracked" : ""}`}
                  style={{ left: `${pct(r.start)}%`, width: `${((r.end - r.start) / len) * 100}%`, ["--c" as string]: catColor(r.category, cats) }}
                  title={`${catName(r.category, cats)}, ${clock(r.start)} to ${clock(r.end)}`}
                />
              ))}
              {view?.is_today && now < d.end && <span className="now" style={{ left: `${pct(now)}%` }} />}
            </div>
            <div className="hours">
              {["0", "6", "12", "18", "24"].map((x, i) => (
                <span key={x} style={{ left: `${i * 25}%` }}>
                  {x === "0" ? "midnight" : x === "12" ? "noon" : x === "24" ? "" : x}
                </span>
              ))}
            </div>
          </section>
        )}

        {d && view && (
          <section className="gj-tiles">
            {TILES.map((k) => {
              const ms = total(view, k);
              const name = k === "untracked" ? "Away" : catName(k, cats);
              const r = flyRow({ key: k, name, ms }, "mdcat");
              return (
                <button key={k} className={`gj-tile ${r.isOpen ? "open" : ""} ${ms < MIN ? "zero" : ""}`} style={{ ["--c" as string]: catColor(k === "untracked" ? "away" : k, cats) }} {...r.props}>
                  <span className="lbl">{name}</span>
                  <span className="val">{ms < MIN ? "0m" : dur(ms)}</span>
                </button>
              );
            })}
          </section>
        )}

        {d && d.projects.length > 0 && (
          <section className="gj-projects">
            <h2>Projects</h2>
            {d.projects.slice(0, 4).map((p) => {
              const r = flyRow({ key: p.name, name: p.name, ms: p.ms }, "mdproj");
              const max = d.projects[0].ms || 1;
              return (
                <div key={p.key} className={`gj-proj ${r.isOpen ? "open" : ""}`} {...r.props}>
                  <ProjectMark name={p.name} info={view?.projects.find((x) => x.name === p.name)} size={18} />
                  <span className="n">{p.name}</span>
                  <span className="bar">
                    <i style={{ width: `${Math.max(6, (p.ms / max) * 100)}%` }} />
                  </span>
                  <span className="v">{dur(p.ms)}</span>
                </div>
              );
            })}
          </section>
        )}

        {phone?.readable && phone.latest && now - phone.latest > 30 * MIN && (
          <p className="gj-note" title="iOS syncs Screen Time to this Mac while the iPhone is unlocked on the same Wi-Fi.">
            iPhone as of {asOf(phone.latest)}
          </p>
        )}
        {!view && <p className="gj-note">Opening your day…</p>}
        {view && view.devices.length > 0 && (
          <p className="gj-note">
            {view.devices.length} device{view.devices.length === 1 ? "" : "s"} · {settleWords(view)}
          </p>
        )}
      </div>

      <div className="gj-actions">
        <button className="gj-btn primary" onClick={() => md.openDay()}>
          Open MyDay <kbd>{MOD}O</kbd>
        </button>
      </div>
    </div>
  );
}

/** The header's Pause button: a menu of how long, and Resume while paused. */
function PauseMenu({ paused, words, onPick }: { paused: boolean; words: string | null; onPick: (until: number) => void }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", onDown, true);
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [open]);
  const pick = (until: number) => {
    setOpen(false);
    onPick(until);
  };
  return (
    <div className="gj-pause" ref={ref}>
      <button className={`gj-pause-btn ${paused ? "on" : ""} ${open ? "open" : ""}`} onClick={() => setOpen((o) => !o)} aria-haspopup="menu" aria-expanded={open} title={words ?? "Pause tracking"}>
        {paused ? "Paused" : "Pause"}
        <svg width="9" height="9" viewBox="0 0 10 10" aria-hidden="true">
          <path d="M2 3.5 5 6.5 8 3.5" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </button>
      {open && (
        <div className="gj-pause-menu" role="menu">
          {paused && (
            <>
              <p className="gj-pause-note">{words}</p>
              <button role="menuitem" className="resume" onClick={() => pick(0)}>
                Resume now
              </button>
              <hr />
            </>
          )}
          {PAUSE_CHOICES.map((c) => (
            <button key={c.key} role="menuitem" onClick={() => pick(c.until(Date.now()))}>
              {c.label}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
