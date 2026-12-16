import { THE_MAC } from "../platform";
import { useCallback, useEffect, useState } from "react";
import { inTauri } from "../api";
import { md, type Card, type DayView, type PhoneData, type ProjectInfo, type QuickCheckView } from "./api";
import { EstimatedTag, useBackfillRefresh } from "./Backfill";
import { SidePanel, type PanelTarget } from "./panel/SidePanel";
import { UsageLists } from "./UsageLists";
import { SupportAsk } from "./Privacy";
import { CardTitle } from "./CardTitle";
import { Help, Replay } from "./Shots";
import { SettingsPage } from "./settings/SettingsPage";
import { quickCheckDue, QuickCheckModal } from "./QuickCheck";
import {
  asOf,
  AppIcon,
  ProjectMark,
  useAppIcons,
  cardTitle,
  catColor,
  catName,
  errText,
  fmtDur,
  localDate,
  niceDate,
  parseDate,
  pickTotals,
  ScaleList,
  shiftDate,
  span,
  Timeline,
  Totals,
  useToast,
  useVt,
  useVisibleInterval,
  ViewToggle,
  type Pick,
} from "./ui";
import { Week } from "./Week";
import { ShareButton } from "./share/ShareButton";

type Tab = "day" | "week" | "settings";
const TABS: [Tab, string][] = [
  ["day", "Day"],
  ["week", "Week"],
  ["settings", "Settings"],
];

export function dateFromHash() {
  const m = location.hash.match(/^#day\/(\d{4}-\d{2}-\d{2})/);
  return m ? m[1] : null;
}

/** A breakdown deep link: #day/<YYYY-MM-DD>/app/<bundle id> (also site, project, category). */
type BdLink = { date: string; kind: "app" | "site" | "project" | "category"; value: string };
function bdFromHash(): BdLink | null {
  const m = location.hash.match(/^#day\/(\d{4}-\d{2}-\d{2})\/(app|site|project|category)\/(.+)$/);
  if (!m) return null;
  try {
    return { date: m[1], kind: m[2] as BdLink["kind"], value: decodeURIComponent(m[3]) };
  } catch {
    return null;
  }
}
function bdLinkOf(t: PanelTarget): Omit<BdLink, "date"> | null {
  const f = t.filter;
  if (!f) return null;
  if (f.app) return { kind: "app", value: f.app };
  if (f.domain) return { kind: "site", value: f.domain };
  if (f.project) return { kind: "project", value: f.project };
  if (f.category) return { kind: "category", value: f.category };
  return null;
}

/** The Day window: the main product (spec 5.2 to 5.6). */
export default function DayApp() {
  const [date, setDate] = useState<string | null>(dateFromHash);
  const [tab, setTab] = useState<Tab>(() => {
    try {
      if (bdFromHash()) return "day";
      const t = sessionStorage.getItem("myday-tab");
      return t === "week" || t === "settings" ? t : t === "rules" || t === "sources" || t === "privacy" ? "settings" : "day";
    } catch {
      return "day";
    }
  });
  useEffect(() => {
    md.telemetryBump(`screen.${tab}`);
  }, [tab]);
  useEffect(() => {
    const on = () => setDate(dateFromHash());
    window.addEventListener("hashchange", on);
    return () => window.removeEventListener("hashchange", on);
  }, []);
  useEffect(() => {
    try {
      sessionStorage.setItem("myday-tab", tab);
    } catch {
      /* ignore */
    }
  }, [tab]);

  const today = localDate(new Date());
  const cur = date ?? today;
  const go = (d: string | null) => {
    location.hash = !d || d === today ? "day" : `day/${d}`;
  };

  // Left and Right move a day (a week in Week); T goes to today. Not while typing or with a panel open.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey) return;
      if (tab !== "day" && tab !== "week") return;
      const el = e.target as HTMLElement | null;
      if (el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.tagName === "SELECT" || el.isContentEditable)) return;
      if (document.querySelector(".m-panel, .m-modal-scrim, .m-lightbox")) return;
      const step = tab === "week" ? 7 : 1;
      if (e.key === "ArrowLeft") go(shiftDate(cur, -step));
      else if (e.key === "ArrowRight" && cur < today) go(shiftDate(cur, step) > today ? today : shiftDate(cur, step));
      else if (e.key === "t" || e.key === "T") go(null);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  return (
    <div className="m m-win">
      <header className={`m-titlebar ${inTauri ? "" : "web"}`} data-tauri-drag-region>
        <nav className="m-tabs" aria-label="Sections">
          {TABS.map(([id, name]) => (
            <button key={id} className={tab === id ? "on" : ""} onClick={() => setTab(id)}>
              {name}
            </button>
          ))}
        </nav>
        {(tab === "day" || tab === "week") && (
          <div className="m-datenav" data-tauri-drag-region>
            <button onClick={() => go(shiftDate(cur, tab === "week" ? -7 : -1))} aria-label="Previous" title="Previous (Left arrow)">
              ‹ {tab === "week" ? "Prev week" : niceDate(shiftDate(cur, -1)).split(" ")[0]}
            </button>
            <span className="m-cur">{cur === today && tab === "day" ? `Today, ${niceDate(cur).replace(/^\w+ /, "")}` : niceDate(cur)}</span>
            <button onClick={() => go(shiftDate(cur, tab === "week" ? 7 : 1))} disabled={cur >= today} aria-label="Next" title="Next (Right arrow)">
              {tab === "week" ? "Next week" : niceDate(shiftDate(cur, 1)).split(" ")[0]} ›
            </button>
            {tab === "day" && <ShareButton date={cur} platform="mac" label="Share" />}
            {cur !== today && (
              <button onClick={() => go(null)} style={{ color: "var(--fg)" }} title="Today (T)">
                Today
              </button>
            )}
          </div>
        )}
      </header>
      <main className={`m-body${tab === "day" ? " day" : ""}`}>
        {tab === "day" && <DayTab date={date} />}
        {tab === "week" && (
          <Week
            date={cur}
            onOpenDay={(d) => {
              go(d);
              setTab("day");
            }}
          />
        )}
        {tab === "settings" && <SettingsPage place={null} />}
      </main>
    </div>
  );
}

function DayTab({ date }: { date: string | null }) {
  const [view, setView] = useState<DayView | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [panel, setPanel] = useState<PanelTarget | null>(null);
  const [sel, setSel] = useState<string | null>(null);
  const [bd, setBd] = useState<PanelTarget | null>(null);
  // Deep links open a breakdown directly; an open breakdown keeps its link in the address.
  useEffect(() => {
    const openFromHash = () => {
      const l = bdFromHash();
      if (!l || !view || l.date !== view.date) return;
      const d = view.day;
      const rangeLabel = view.is_today ? "today" : niceDate(view.date);
      const filter = l.kind === "app" ? { app: l.value } : l.kind === "site" ? { domain: l.value } : l.kind === "project" ? (l.value === "No project" ? { project: l.value, category: "work" } : { project: l.value }) : { category: l.value };
      const title = l.kind === "category" ? catName(l.value, view.categories) : l.value;
      setBd({ title, filter, start: d.start, end: d.end, rangeLabel, ...(l.kind === "category" ? { color: catColor(l.value, view.categories) } : {}) });
    };
    openFromHash();
    window.addEventListener("hashchange", openFromHash);
    return () => window.removeEventListener("hashchange", openFromHash);
  }, [view?.date, !!view]);
  useEffect(() => {
    if (!view) return;
    const l = bd ? bdLinkOf(bd) : null;
    const want = l ? `#day/${view.date}/${l.kind}/${encodeURIComponent(l.value)}` : bdFromHash() ? (view.is_today ? "#day" : `#day/${view.date}`) : null;
    if (want && location.hash !== want) history.replaceState(null, "", want);
  }, [bd, view?.date]);
  const [usageTick, setUsageTick] = useState(0);
  const [quick, setQuick] = useState<{ initial: QuickCheckView | null } | null>(null);
  useEffect(() => {
    // Opens by itself once per mode (morning, evening) per day, when there is something to ask.
    let alive = true;
    quickCheckDue()
      .then((v) => alive && v && setQuick({ initial: v }))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, []);
  const [vt, setVt] = useVt();
  const [now, setNow] = useState(Date.now());
  const [toast, setToast] = useToast();
  const icons = useAppIcons(view?.day.cards.flatMap((c) => c.top.slice(0, 3).map((t) => t.bundle_id)) ?? []);

  const [phoneData, setPhoneData] = useState<PhoneData | null>(null);
  const load = useCallback(() => {
    setNow(Date.now());
    md.phoneData()
      .then(setPhoneData)
      .catch(() => setPhoneData(null));
    md.day(date)
      .then((v) => {
        setView(v);
        setErr(null);
      })
      .catch((e) => setErr(errText(e)));
  }, [date]);
  useEffect(load, [load]);
  useVisibleInterval(load, 60_000, [load]);
  const dayKey = date ?? localDate(new Date());
  const bf = useBackfillRefresh(parseDate(dayKey).getTime(), parseDate(shiftDate(dayKey, 1)).getTime());
  useEffect(() => {
    if (bf > 0) load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bf]);

  if (err && !view) return <div className="m-err">Could not load the day: {err}</div>;
  if (!view) return <div className="m-empty">Loading the day...</div>;

  const d = view.day;
  const cats = view.categories;
  const open = (t: PanelTarget, key?: string) => {
    setPanel(t);
    setSel(key ?? null);
  };
  const onPick = ({ seg, lane }: Pick) => open({ start: seg.start, end: seg.end, title: lane === "ribbon" ? undefined : seg.label, add: seg.category === "untracked", lane, seg }, `${lane}:${seg.start}`);
  const exclusive = d.totals.filter((t) => !t.overlay);
  const order = ["work", "play", "sleep", "move", "people"];
  const totals = [...pickTotals(d.totals, order), ...exclusive.filter((t) => !order.includes(t.key) && t.key !== "untracked" && t.ms > 0), ...pickTotals(d.totals, ["untracked"])];
  const maxP = Math.max(1, ...d.projects.map((p) => p.ms));
  const emptyDay = d.elapsed_ms === 0;

  return (
    <>
      {quick && <QuickCheckModal cats={cats} projects={view.projects} initial={quick.initial} onChanged={load} onClose={() => setQuick(null)} />}
      <SupportAsk compact />

      <h4 className="m-h4">
        {view.is_today ? "Today" : niceDate(view.date, true)}
        {d.settling && (
          <span className="m-tag warn" title="Data from the iPhone and Health may still arrive until tomorrow morning">
            Settling
          </span>
        )}
        <EstimatedTag ms={view.estimated_ms} />
        <span className="m-right m-rowx" style={{ gap: 6 }}>
          {view.unsure_blocks > 0 && (
            <button className="m-btn sm" onClick={() => setQuick({ initial: null })} title="Ask about the blocks the engines are unsure of">
              Review {view.unsure_blocks} unsure <span className="m-muted">· {fmtDur(view.unsure_ms)}</span>
            </button>
          )}
          <button className="m-btn sm" onClick={() => open({ start: d.start + Math.max(0, Math.min(d.elapsed_ms, d.length_ms) - 3_600_000), end: d.start + Math.min(d.elapsed_ms || d.length_ms, d.length_ms), add: true })}>
            Add a block
          </button>
        </span>
      </h4>
      <Totals
        totals={totals}
        cats={cats}
        onPick={(t) => setBd({ title: t.name, color: catColor(t.key, cats), filter: { category: t.key }, start: d.start, end: d.end, rangeLabel: view.is_today ? "today" : niceDate(view.date) })}
      />

      {emptyDay ? (
        <div className="m-empty">This day has not started yet.</div>
      ) : (
        <>
          <Timeline
            day={d}
            cats={cats}
            now={view.is_today ? now : null}
            onPick={onPick}
            sel={panel ? sel : null}
            laneLabel={(l) => (l.id === "iphone" && phoneData ? <PhoneLaneLabel data={phoneData} onAllowed={load} /> : null)}
          />
          <div className="m-legend">
            {cats
              .filter((c) => c.id !== "untracked" && (c.builtin || d.totals.some((t) => t.key === c.id && t.ms > 0)))
              .map((c) => (
                <span key={c.id}>
                  <span className="m-sw" style={{ background: catColor(c.id, cats) }} />
                  {c.name}
                </span>
              ))}
            <span className="m-faint">Day ribbon: one exclusive category at a time · Move and People ride on top · hatched = estimated · click an empty stretch to add a block</span>
          </div>
          <Replay start={d.start} end={Math.min(d.end, d.start + d.elapsed_ms)} />
        </>
      )}

      {/* Under the graph: Sessions on the left; Projects, Apps, Sites and Devices on the right. */}
      <div className="m-daygrid">
        <div>
          <h4 className="m-h4">
            Sessions <ViewToggle value={vt} onChange={setVt} />
          </h4>
          {d.cards.length === 0 && <div className="m-empty">No sessions yet.</div>}
          {vt === "list" ? (
            <div style={{ marginBottom: 18 }}>
              {d.cards.map((c) => (
                <CardRow key={c.start} c={c} dayEnd={d.end} icons={icons} info={c.project ? view.projects.find((p) => p.name === c.project) : undefined} onOpen={() => open({ start: c.start, end: c.end, title: cardTitle(c), card: c }, `card:${c.start}`)} onRenamed={load} />
              ))}
            </div>
          ) : (
            <div style={{ marginBottom: 18 }}>
              <ScaleList
                k={0.35}
                min={34}
                items={d.cards
                  .filter((c) => c.kind !== "off")
                  .map((c) => ({
                    key: c.start,
                    start: c.start,
                    end: c.end,
                    color: catColor(c.category, cats),
                    title: cardTitle(c),
                    sub: c.top.slice(0, 3).map((t) => t.label).join(", ") || (c.kind === "break" ? `Away from ${THE_MAC}` : ""),
                    onClick: () => open({ start: c.start, end: c.end, title: cardTitle(c), card: c }),
                  }))}
              />
            </div>
          )}
        </div>
        <div className="m-daycol">
          <section>
            <h4 className="m-h4">Projects</h4>
            {d.projects.length === 0 && <div className="m-empty">No project time on this day.</div>}
            <div className="m-list">
              {d.projects.map((p) => (
                <button className="it m-rowbtn" key={p.key} onClick={() => setBd({ title: p.name, filter: p.name === "No project" ? { project: p.name, category: "work" } : { project: p.name }, start: d.start, end: d.end, rangeLabel: view.is_today ? "today" : niceDate(view.date) })}>
                  <div>
                    <span className="m-rowx" style={{ gap: 8 }}>
                      <ProjectMark name={p.name} info={view.projects.find((x) => x.name === p.name)} />
                      {p.name}
                    </span>
                    <div className="m-bar">
                      <i style={{ width: `${(p.ms / maxP) * 100}%`, background: p.name === "No project" ? "var(--other)" : view.projects.find((x) => x.name === p.name)?.color || "var(--work)" }} />
                    </div>
                  </div>
                  <span className="m-num">{fmtDur(p.ms)}</span>
                </button>
              ))}
            </div>
          </section>
          {!emptyDay && (
            <UsageLists
              start={d.start}
              end={d.end}
              refresh={usageTick}
              onOpen={(t) => setBd({ ...t, start: d.start, end: d.end, rangeLabel: view.is_today ? "today" : niceDate(view.date) })}
            />
          )}
          {view.devices.length > 0 && (
            <section>
              <h4 className="m-h4">Devices</h4>
              <div className="m-list m-small">
                {view.devices.map((dv) => (
                  <div className="it" key={dv.id}>
                    <span className="m-rowx" style={{ gap: 8 }}>
                      <span className={`m-dot ${dv.last_seen && Date.now() - dv.last_seen < 15 * 60_000 ? "" : "off"}`} />
                      {dv.name}
                      <span className="m-muted">{dv.kind}</span>
                    </span>
                    <span className="m-muted">{dv.last_seen ? `seen ${new Date(dv.last_seen).toLocaleString("en-GB", { weekday: "short", hour: "2-digit", minute: "2-digit" })}` : "not seen yet"}</span>
                  </div>
                ))}
              </div>
            </section>
          )}
          <details className="m-fold">
          <summary className="m-h4">Lanes, and what feeds them</summary>
          <div className="m-list m-small">
            {[
              ["Mac", "front app, URL, title, idle", "This Mac"],
              ["iPhone", "Screen Time steps by category", "Full Disk Access"],
              ["Body", "sleep, workouts, steps; hatched = estimated", "iPhone app"],
              ["People", "calendar, calls, mic in use", "Calendar · calls"],
            ].map(([n, d2, lv]) => (
              <div className="it" key={n}>
                <span>
                  <b>{n}</b> · {d2}
                </span>
                <span className="m-muted">{lv}</span>
              </div>
            ))}
          </div>
          </details>
          <p className="m-small m-muted" style={{ margin: 0 }}>
            Totals always come from windows, never from cards. Fixing a card fixes its windows.
          </p>
        </div>
      </div>

      {bd && (
        <SidePanel
          target={bd}
          view={view}
          cats={cats}
          projects={view.projects}
          onClose={() => setBd(null)}
          onChanged={() => {
            load();
            setUsageTick((n) => n + 1);
          }}
        />
      )}
      {panel && (
        <SidePanel
          target={panel.card ? { ...panel, card: d.cards.find((c) => c.start === panel.card!.start) ?? panel.card } : panel}
          view={view}
          cats={cats}
          projects={view.projects}
          onClose={() => {
            setPanel(null);
            setSel(null);
          }}
          onChanged={() => {
            load();
            setToast("Saved");
          }}
        />
      )}
      {toast && <div className="m-toast">{toast}</div>}
    </>
  );
}

/** The iPhone lane says how fresh it is, since iOS syncs Screen Time to the Mac on its own schedule. */
function PhoneLaneLabel({ data, onAllowed }: { data: PhoneData; onAllowed: () => void }) {
  if (!data.readable)
    return (
      <span className="m-lane-phone nofda" title="MyDay reads the iPhone's Screen Time from this Mac, which needs Full Disk Access.">
        <span className="m-rowx" style={{ gap: 4 }}>
          iPhone
          <button
            className="m-lane-allow"
            onClick={async () => {
              await md.requestPermission("full_disk_access").catch(() => undefined);
              onAllowed();
            }}
          >
            Allow
          </button>
        </span>
        <span className="m-lane-asof">needs Full Disk Access</span>
      </span>
    );
  const tip = `iPhone app time comes from your iPhone's Screen Time, which iOS syncs to this Mac while the phone is unlocked on the same Wi-Fi (usually within minutes, longer when it's locked or asleep).${data.last_sync ? ` Last synced ${asOf(data.last_sync)}.` : ""}`;
  return (
    <span className="m-lane-phone">
      <span>
        iPhone
        {data.latest && <span className="m-lane-asof">as of {asOf(data.latest)}</span>}
      </span>
      <Help text={tip} />
    </span>
  );
}

function CardRow({ c, dayEnd, icons, info, onOpen, onRenamed }: { c: Card; dayEnd: number; icons: Record<string, string>; info?: ProjectInfo; onOpen: () => void; onRenamed: () => void }) {
  const away = c.kind === "break" || c.kind === "off";
  const tops = c.top.slice(0, 3).map((t) => t.label);
  const apps = [...new Map(c.top.slice(0, 3).map((t) => [t.bundle_id, t])).values()];
  return (
    <div className={`m-sess ${away ? "away" : ""}`} role="button" tabIndex={0} onClick={onOpen} onKeyDown={(e) => e.target === e.currentTarget && (e.key === "Enter" || e.key === " ") && (e.preventDefault(), onOpen())}>
      <span className="t">
        {span(c.start, c.end, dayEnd)}
        <span className="m-faint" style={{ display: "block" }}>{fmtDur(c.end - c.start)}</span>
      </span>
      <span className="n">
        {c.project && (
          <span style={{ marginRight: 6 }}>
            <ProjectMark name={c.project} info={info} size={16} />
          </span>
        )}
        <b>{away ? cardTitle(c) : <CardTitle card={c} onSaved={onRenamed} />}</b>
        {away && <span className="m-detour">{c.kind === "off" ? "off" : "break"}</span>}
        {c.detours.slice(0, 3).map((d) => (
          <span key={d.start} className="m-detour">
            detour · {d.label} {fmtDur(d.end - d.start)}
          </span>
        ))}
        {c.detours.length > 3 && <span className="m-detour">+{c.detours.length - 3} detours</span>}
        {c.unsure_ms >= 60_000 && <span className="m-unsure">unsure {fmtDur(c.unsure_ms)}</span>}
        <small>
          {apps.length > 0 && (
            <span className="m-icons">
              {apps.map((t) => (
                <AppIcon key={t.bundle_id} bundle={t.bundle_id} name={t.app} icons={icons} size={14} />
              ))}
            </span>
          )}
          {tops.length ? tops.join(", ") : away ? `Away from ${THE_MAC}` : ""}

        </small>
      </span>
    </div>
  );
}
