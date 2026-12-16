import { MOD, THIS_MAC, isWindows } from "./platform";
import { isTvSource, TvAppIcon } from "./md/ui";
import { createContext, Fragment, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Glance } from "./md/Glance";
import { GlanceJournal } from "./md/glance/GlanceJournal";
import { GlanceApps, GlanceWeek } from "./md/glance/GlanceRange";
import { md, type Conversation, type DayView, type Entry } from "./md/api";
import { catColor, PMark } from "./md/ui";
import { AppLogo, SiteIcon } from "./md/logos";
import { FlyoutContext, useFlyoutState, useFlyRow, type FlyKind } from "./flyout";
import { api, inTauri, type Client, type Conditions, type Excluded, type PlayRule, type Rule, type Selector, type Status, type Summary, type Total, type UpdateState } from "./api";

/** What row actions need: the range on screen, its name, and a way to reload after a change. */
const RangeContext = createContext<{ start: number; end: number; label: string; refresh: () => void }>({
  start: 0,
  end: 0,
  label: "",
  refresh: () => {},
});

type View = "glance" | "day" | "week" | "settings";

/**
 * Which glance the popover shows: the Journal one (src/md/glance) or the legacy one (Glance.tsx).
 * `?glance=journal` or `?glance=legacy` in a preview, else localStorage myday-glance; the Journal glance
 * by default (shipped 24 Nov), the legacy one with myday-glance = "legacy".
 */
const journalGlance = (() => {
  try {
    const q = new URLSearchParams(location.search).get("glance");
    if (q) return q === "journal";
    return localStorage.getItem("myday-glance") !== "legacy";
  } catch {
    return true;
  }
})();

function startOfDay(d: Date) {
  const x = new Date(d);
  x.setHours(0, 0, 0, 0);
  return x;
}

function addDays(d: Date, n: number) {
  const x = new Date(d);
  x.setDate(x.getDate() + n);
  return x;
}

/** Monday of the week containing `d`. */
function startOfWeek(d: Date) {
  const x = startOfDay(d);
  return addDays(x, -((x.getDay() + 6) % 7));
}

function hm(ms: number) {
  const mins = Math.round(ms / 60_000);
  return { h: Math.floor(mins / 60), m: mins % 60 };
}

function fmt(ms: number) {
  const { h, m } = hm(ms);
  return h ? `${h}h ${m}m` : `${m}m`;
}

function clock(ts: number) {
  return new Date(ts).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });
}

const kept: { status: Status | null; side: "left" | "right" } = { status: null, side: "right" };

export default function App() {
  const [view, setView] = useState<View>("glance");
  const [offset, setOffset] = useState(0);
  // The popover is kept between glances and rebuilt (remounted) each time it hides: the last
  // status and side are kept here so it shows them at once.
  const [status, setStatusState] = useState<Status | null>(kept.status);
  const setStatus = (s: Status) => {
    kept.status = s;
    setStatusState(s);
  };
  const [summary, setSummary] = useState<Summary | null>(null);
  const [tick, setTick] = useState(0);
  const [side, setSide] = useState<"left" | "right">(kept.side);
  useEffect(() => {
    api.submenuSide().then((s) => {
      kept.side = s;
      setSide(s);
    });
    // Where submenus open is decided as the popover is placed, each time it shows.
    // The status is read again right away too, so "Tracking" and the app in front are current.
    return api.onGlanceShown((right) => {
      kept.side = right ? "right" : "left";
      setSide(kept.side);
      api.status().then(setStatus);
    });
  }, []);

  const range = useMemo(() => {
    const now = new Date();
    if (view === "week") {
      const start = addDays(startOfWeek(now), offset * 7);
      return { start, end: addDays(start, 7), buckets: 7 };
    }
    const start = addDays(startOfDay(now), offset);
    return { start, end: addDays(start, 1), buckets: 24 };
    // A week takes a few seconds to account, so it refreshes every minute, a day every 10 seconds.
  }, [view, offset, view === "week" ? Math.floor(tick / 6) : tick]);

  useEffect(() => {
    const id = window.setInterval(() => setTick((t) => t + 1), 10_000);
    return () => window.clearInterval(id);
  }, []);

  useEffect(() => {
    let alive = true;
    const load = () => api.status().then((s) => alive && setStatus(s));
    load();
    const id = window.setInterval(load, 2000);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, []);

  useEffect(() => {
    if (view === "settings" || view === "glance") return;
    let alive = true;
    api.summary(range.start.getTime(), range.end.getTime(), range.buckets).then((s) => alive && setSummary(s));
    return () => {
      alive = false;
    };
  }, [range, view]);

  const go = useCallback((v: View) => {
    if (v === "settings") {
      api.openSettings();
      return;
    }
    setView(v);
    setOffset(0);
    setSummary(null);
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (document.querySelector(".flyout")) window.dispatchEvent(new CustomEvent("uptime:close-flyout"));
        else api.closePopover();
      }
      else if (e.metaKey && e.key === "q") api.quit();
      else if (e.metaKey && e.key === ",") go("settings");
      else if (e.metaKey || e.altKey || e.ctrlKey) return;
      else if (e.key === "1") go("glance");
      else if (e.key === "2") go("week");
      else if (e.key === "3") go("day");
      else if (e.key === "ArrowLeft" && (view === "day" || view === "week")) setOffset((o) => o - 1);
      else if (e.key === "ArrowRight" && (view === "day" || view === "week")) setOffset((o) => Math.min(0, o + 1));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [go, view]);

  return (
    <div
      className={`stage ${inTauri ? "native" : "preview"} submenu-${side}${journalGlance ? " gj" : ""}`}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) {
          if (document.querySelector(".flyout")) window.dispatchEvent(new CustomEvent("uptime:close-flyout"));
          else api.closePopover();
        }
      }}
    >
    <div id="flyout-root" />
    <div className="pop">
      {view === "glance" ? (
        <GlanceWithFlyout status={status} journal={journalGlance} />
      ) : view === "settings" ? (
        <Settings status={status} />
      ) : journalGlance ? (
        <RangeGlance view={view} range={range} offset={offset} setOffset={setOffset} refresh={() => setTick((t) => t + 1)} />
      ) : (
        <Overview
          refresh={() => setTick((t) => t + 1)}
          view={view}
          range={range}
          offset={offset}
          setOffset={setOffset}
          summary={summary}
          status={status}
        />
      )}
      {journalGlance ? (
        <footer className="foot">
          <nav className="gj-seg" aria-label="View">
            {(
              [
                ["glance", "Today"],
                ["week", "Week"],
                ["day", "Apps"],
              ] as [View, string][]
            ).map(([v, name], i) => (
              <button key={v} className={view === v ? "on" : ""} onClick={() => go(v)} title={`${name} (${i + 1})`}>
                {name}
              </button>
            ))}
          </nav>
          <button className="gj-quit" onClick={() => api.quit()} title={`Quit MyDay (${MOD}Q)`}>
            Quit
          </button>
          <button className="gj-gear" onClick={() => go("settings")} title={`Settings (${MOD},)`} aria-label="Settings">
            <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" aria-hidden="true">
              <path d="M4 7h10M18 7h2M4 17h4M12 17h8" />
              <circle cx="16" cy="7" r="2.2" />
              <circle cx="10" cy="17" r="2.2" />
            </svg>
          </button>
        </footer>
      ) : (
        <footer className="foot">
          <div className="tabs">
            <button className={`tab ${view === "glance" ? "on" : ""}`} onClick={() => go("glance")}>
              Today <span className="k">1</span>
            </button>
            <button className={`tab ${view === "week" ? "on" : ""}`} onClick={() => go("week")}>
              Week <span className="k">2</span>
            </button>
            <button className={`tab ${view === "day" ? "on" : ""}`} onClick={() => go("day")}>
              Apps <span className="k">3</span>
            </button>
          </div>
          <button className={`tab ${view === "settings" ? "on" : ""}`} onClick={() => go("settings")}>
            Settings <span className="k">{MOD},</span>
          </button>
        </footer>
      )}
    </div>
    </div>
  );
}

/* ---------- day and week ---------- */

/** An app's breakdown, in a panel beside the popover, level with its row. */
/** Opens the main window with what a breakdown row names in its side panel, over the flyout's dates. */
type OpenKind = "app" | "site" | "project" | "category";
function useOpenInDay(range: { start: Date; end: Date }) {
  return (kind: OpenKind, value: string | null | undefined) => {
    if (!value) return;
    const d = range.start;
    const date = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
    const days = Math.max(1, Math.round((range.end.getTime() - range.start.getTime()) / 864e5));
    void md.openBreakdown(date, kind, value, days).catch(() => undefined);
  };
}

function Flyout({ item, kind, top, range, dayTotal }: { item: Total; kind: FlyKind; top: number; range: { start: Date; end: Date }; dayTotal: number }) {
  const fly = useContext(FlyoutContext);
  const ref = useRef<HTMLDivElement>(null);
  const [y, setY] = useState(top);
  const root = document.getElementById("flyout-root");
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    // Level with the row, moved up as far as needed to stay inside the window, re-placed whenever
    // the content (loaded after opening) changes its height.
    const place = () => {
      const stage = el.offsetParent as HTMLElement | null;
      const max = (stage?.clientHeight ?? window.innerHeight) - el.offsetHeight - 6;
      setY(Math.max(6, Math.min(top - 8, max)));
    };
    place();
    const ro = new ResizeObserver(place);
    ro.observe(el);
    return () => ro.disconnect();
  }, [top, item.key]);
  const openIn = useOpenInDay(range);
  const openHead = () => (kind === "app" ? openIn("app", item.key) : kind === "mdcat" || kind === "mode" ? openIn("category", item.key) : openIn("project", item.name));
  if (!root) return null;
  return createPortal(
    <div className="flyout" ref={ref} style={{ top: y }} onMouseEnter={fly.keep} onMouseLeave={fly.closeSoon}>
      <div
        className="fly-head link"
        role="button"
        tabIndex={0}
        title="Open in MyDay"
        onClick={() => openHead()}
        onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && openHead()}
      >
        {kind === "app" ? (
          <AppIcon bundleId={item.key} name={item.name} />
        ) : kind === "mdcat" ? (
          <span className="tile mode" style={{ background: catColor(item.key) }} />
        ) : kind === "mdproj" || kind === "client" ? (
          <PMark name={item.name} size={20} />
        ) : (
          <span className={`tile ${kind === "mode" ? `mode ${item.key}` : "client"}`}>{kind === "mode" ? "" : initial(item.name)}</span>
        )}
        <b>{item.name}</b>
        <span className="t">
          {fmt(item.ms)}
          {dayTotal > 0 && <em>{Math.round((item.ms / dayTotal) * 100)}%</em>}
        </span>
      </div>
      <div className="fly-body">
        {kind === "mdcat" || kind === "mdproj" ? (
          <DayBreakdown kind={kind} item={item} range={range} />
        ) : kind === "app" ? (
          <Breakdown app={item.key} appName={item.name} range={range} />
        ) : (
          <DayBreakdown kind={kind === "mode" ? "mdcat" : "mdproj"} item={item} range={range} />
        )}
      </div>
    </div>,
    root,
  );
}

function Overview(props: {
  view: "day" | "week";
  range: { start: Date; end: Date; buckets: number };
  offset: number;
  setOffset: (f: (o: number) => number) => void;
  summary: Summary | null;
  status: Status | null;
  refresh: () => void;
}) {
  const { view, range, offset, setOffset, summary, status, refresh } = props;
  const now = new Date();
  const isCurrent = offset === 0;

  let label: string;
  let sub: string;
  if (view === "day") {
    label = isCurrent ? "Today" : offset === -1 ? "Yesterday" : range.start.toLocaleDateString([], { weekday: "long" });
    sub = range.start.toLocaleDateString([], { day: "numeric", month: "short" });
  } else {
    label = isCurrent ? "This week" : offset === -1 ? "Last week" : "Week";
    const last = addDays(range.end, -1);
    sub = `${range.start.toLocaleDateString([], { day: "numeric", month: "short" })} to ${last.toLocaleDateString([], { day: "numeric", month: "short" })}`;
  }

  const total = summary?.total_ms ?? 0;
  const t = hm(total);

  const ctx = { start: range.start.getTime(), end: range.end.getTime(), label: label === "Today" || label === "Yesterday" || label.startsWith("This") || label.startsWith("Last") ? label.toLowerCase() : label, refresh };
  // A new day or week closes the submenu.
  const { fly, flyout } = useFlyoutState(`${range.start.getTime()}-${range.end.getTime()}`);

  return (
    <RangeContext.Provider value={ctx}>
    <FlyoutContext.Provider value={flyout}>
      {fly && <Flyout item={fly.item} kind={fly.kind} top={fly.top} range={range} dayTotal={summary?.total_ms ?? 0} />}
      <div className="bar-top">
        <div className="when">
          <b>{label}</b>
          <span>{sub}</span>
        </div>
        <div className="nav">
          <button className="k" aria-label="Previous" onClick={() => setOffset((o) => o - 1)}>
            ←
          </button>
          <button className="k" aria-label="Next" disabled={isCurrent} onClick={() => setOffset((o) => Math.min(0, o + 1))}>
            →
          </button>
        </div>
      </div>

      <div className="hero">
        <div className="total">
          {t.h}
          <small>h</small>
          {String(t.m).padStart(2, "0")}
          <small>m</small>
        </div>
        <div className="delta">
          {isCurrent && <Live status={status} />}
          {summary && summary.play_ms > 0 && (
            <span className="split">
              {fmt(summary.work_ms)} work <i className="dot play" /> {fmt(summary.play_ms)} play
            </span>
          )}
          {view === "day" ? (
            <span>
              {summary?.first_at && summary.last_at ? `${clock(summary.first_at)} to ${summary.last_at >= range.end.getTime() ? "24:00" : clock(summary.last_at)}` : "Nothing yet"}
            </span>
          ) : (
            <WeekLine summary={summary} />
          )}
        </div>
      </div>

      <div className="chart">
        {view === "day" ? (
          <DayStrip buckets={summary?.buckets ?? new Array(24).fill(0)} play={summary?.play_buckets} currentHour={isCurrent ? now.getHours() : -1} />
        ) : (
          <WeekBars
            buckets={summary?.buckets ?? new Array(7).fill(0)}
            play={summary?.play_buckets}
            today={isCurrent ? (now.getDay() + 6) % 7 : -1}
            start={range.start}
          />
        )}
      </div>

      {status && !status.accessibility && isCurrent && <AccessibilityBanner />}

      <div className="scroll">
        {summary && summary.clients.some((c) => c.key !== "0") && (
          <List title="Projects" items={summary.clients} total={total} limit={6} kind="client" submenu />
        )}
        {summary && summary.play_ms > 0 && (
          <List
            title="Work and play"
            items={[
              { key: "work", name: "Work", ms: summary.work_ms },
              { key: "play", name: "Play", ms: summary.play_ms },
            ]}
            total={total}
            limit={2}
            kind="mode"
            submenu
          />
        )}
        <List title="Apps" items={summary?.apps ?? []} total={total} limit={6} submenu />
        <List title="Websites" items={summary?.sites ?? []} total={total} limit={5} kind="web" />
        {summary && summary.apps.length === 0 && (
          <p className="empty">
            {isCurrent ? "Tracking starts with your next click. Come back in a minute." : "Nothing tracked on this day."}
          </p>
        )}
      </div>
    </FlyoutContext.Provider>
    </RangeContext.Provider>
  );
}

function Live({ status }: { status: Status | null }) {
  if (!status) return null;
  if (!status.running) return <span className="live off"><i />Not tracking</span>;
  if (status.locked) return <span className="live off"><i />Screen locked</span>;
  if (!status.active) return <span className="live off"><i />Idle</span>;
  return (
    <span className="live" title={status.title ?? undefined}>
      <i />
      <span className="ellip">{status.domain ?? (status.project && status.title ? status.title : status.app_name)}</span>
    </span>
  );
}

function WeekLine({ summary }: { summary: Summary | null }) {
  if (!summary) return <span>&nbsp;</span>;
  const days = summary.buckets.filter((b) => b > 0);
  if (!days.length) return <span>Nothing yet</span>;
  const avg = days.reduce((a, b) => a + b, 0) / days.length;
  return <span>{fmt(avg)} a day</span>;
}

function DayStrip({ buckets, play, currentHour }: { buckets: number[]; play?: number[]; currentHour: number }) {
  const W = 312;
  const H = 40;
  const gap = 2;
  const bw = (W - gap * 23) / 24;
  const chartH = 28;
  return (
    <svg viewBox={`0 0 ${W} ${H}`} role="img" aria-label="Active time per hour">
      {buckets.map((ms, i) => {
        const h = Math.max(2, Math.min(1, ms / 3_600_000) * chartH);
        const ph = ms > 0 ? (Math.min(ms, play?.[i] ?? 0) / ms) * h : 0;
        return (
          <g key={i}>
            <rect x={i * (bw + gap)} y={chartH - h} width={bw} height={h} rx={1.5} className={i === currentHour ? "bar hi" : ms > 0 ? "bar" : "bar empty"}>
              <title>{`${String(i).padStart(2, "0")}:00  ${fmt(ms)}${play?.[i] ? `, ${fmt(play[i])} play` : ""}`}</title>
            </rect>
            {ph > 0 && <rect x={i * (bw + gap)} y={chartH - h} width={bw} height={Math.max(1.5, ph)} rx={1.5} className="bar play" pointerEvents="none" />}
          </g>
        );
      })}
      {[0, 6, 12, 18].map((h) => (
        <text key={h} x={h * (bw + gap)} y={H - 1}>
          {String(h).padStart(2, "0")}
        </text>
      ))}
      <text x={W} y={H - 1} textAnchor="end">
        24
      </text>
    </svg>
  );
}

function WeekBars({ buckets, play, today, start }: { buckets: number[]; play?: number[]; today: number; start: Date }) {
  const W = 312;
  const H = 104;
  const top = 14;
  const chartH = 72;
  const gap = 10;
  const bw = (W - gap * 6) / 7;
  const max = Math.max(...buckets, 3_600_000);
  const worked = buckets.filter((b) => b > 0);
  const avg = worked.length ? worked.reduce((a, b) => a + b, 0) / worked.length : 0;
  const avgY = top + chartH - (avg / max) * chartH;
  return (
    <svg viewBox={`0 0 ${W} ${H}`} role="img" aria-label="Active time per day">
      {buckets.map((ms, i) => {
        const h = Math.max(2, (ms / max) * chartH);
        const day = addDays(start, i);
        return (
          <g key={i}>
            <rect x={i * (bw + gap)} y={top + chartH - h} width={bw} height={h} rx={2} className={i === today ? "bar hi" : ms > 0 ? "bar" : "bar empty"}>
              <title>{`${day.toLocaleDateString([], { weekday: "short" })}  ${fmt(ms)}${play?.[i] ? `, ${fmt(play[i])} play` : ""}`}</title>
            </rect>
            {ms > 0 && (play?.[i] ?? 0) > 0 && (
              <rect x={i * (bw + gap)} y={top + chartH - h} width={bw} height={Math.max(1.5, (Math.min(ms, play![i]) / ms) * h)} rx={2} className="bar play" pointerEvents="none" />
            )}
            <text x={i * (bw + gap) + bw / 2} y={H - 2} textAnchor="middle">
              {day.toLocaleDateString([], { weekday: "narrow" })}
            </text>
          </g>
        );
      })}
      {avg > 0 && (
        <>
          <line x1={0} x2={W} y1={avgY} y2={avgY} className="avg" />
          <text x={0} y={avgY - 4}>
            avg {fmt(avg)}
          </text>
        </>
      )}
    </svg>
  );
}

function List({
  title,
  items,
  total,
  limit,
  kind = "app",
  submenu,
  nested,
  parentApp,
  parentName,
  onOpen,
}: {
  /** In a flyout: a click on a row opens it in the main window's side panel. */
  onOpen?: (it: Total) => void;
  title: string;
  items: Total[];
  total: number;
  limit: number;
  /** span: a time span (Sleep, Move, People, Untracked in the Today glance), no icon, no actions. */
  kind?: "app" | "web" | "project" | "account" | "title" | "client" | "mode" | "span";
  /** Rows open a submenu beside the popover with the item's breakdown. */
  submenu?: boolean;
  nested?: boolean;
  /** For lists inside an app's breakdown: deletes and rules stay within that app. */
  parentApp?: string;
  parentName?: string;
}) {
  const [menu, setMenu] = useState<string | null>(null);
  const flyKind: FlyKind = kind === "client" ? "client" : kind === "mode" ? "mode" : "app";
  const flyRow = useFlyRow(nested);
  const [all, setAll] = useState(false);
  if (!items.length) return null;
  const shown = all ? items : items.slice(0, limit);
  const max = items[0]?.ms || 1;
  return (
    <section className={nested ? "sec nested" : "sec"}>
      <div className="sec-h">
        <span>{title}</span>
        {items.length > limit && (
          <button className="more" onClick={() => setAll((a) => !a)}>
            {all ? "Less" : `All ${items.length}`}
          </button>
        )}
      </div>
      {shown.map((it) => (
        <Fragment key={it.key}>
        {(() => {
          const r = flyRow(it, flyKind, !!submenu);
          return (
        <div
          className={`row ${submenu ? "link sub" : onOpen ? "link" : ""} ${r.isOpen || menu === it.key ? "open" : ""} ${kind === "title" || kind === "span" ? "notile" : ""}`}
          title={kind === "title" ? `${it.name}: open in MyDay` : onOpen ? "Open in MyDay" : undefined}
          {...r.props}
          onClick={r.props.onClick ?? (onOpen ? () => onOpen(it) : undefined)}
        >
          {kind === "title" || kind === "span" ? null : kind === "mode" ? (
            <span className={`tile mode ${it.key}`} />
          ) : kind === "client" ? (
            it.key === "No project" ? <span className="tile client none">?</span> : <PMark name={it.name} size={20} />
          ) : kind === "app" || kind === "account" ? (
            <AppIcon bundleId={kind === "account" ? it.key.split("|")[0] : it.key} name={kind === "account" && it.app ? it.app : it.name} />
          ) : (
            kind === "web" ? <SiteIcon domain={it.key} size={20} /> : <span className={`tile ${kind}`}><FolderIcon /></span>
          )}
          <span className="name">
            <span>
              {it.name}
              {it.app && <span className="sub"> {it.app}</span>}
            </span>
            <span className="share">
              <i style={{ width: `${(it.ms / max) * 100}%` }} />
            </span>
          </span>
          <span className="t">
            {fmt(it.ms)}
            {(kind === "app" || kind === "client" || kind === "mode") && total > 0 && <em>{Math.round((it.ms / total) * 100)}%</em>}
          </span>
          {kind === "client" || kind === "mode" || kind === "span" ? <span /> : <button
            className="dots"
            aria-label={`Actions for ${it.name}`}
            onClick={(e) => {
              e.stopPropagation();
              setMenu((m) => (m === it.key ? null : it.key));
            }}
          >
            ⋯
          </button>}
          {submenu && <span className="chev">›</span>}
        </div>
          );
        })()}
        {menu === it.key && (
          <RowActions item={it} kind={kind} selector={selectorFor(it, kind, parentApp)} parentName={parentName} onDone={() => setMenu(null)} />
        )}

        </Fragment>
      ))}
    </section>
  );
}

const CLAUDE = "com.anthropic.claudefordesktop";


function selectorFor(it: Total, kind: string, parentApp?: string): Selector {
  switch (kind) {
    case "app":
      return { app: it.key };
    case "web":
      return { domain: it.key, app: parentApp };
    case "project":
      return { project: it.key, app: parentApp };
    case "account": {
      const i = it.key.indexOf("|");
      return { app: it.key.slice(0, i), account: it.key.slice(i + 1) };
    }
    default:
      return { app: parentApp, title: it.name === "No title" ? "" : it.name };
  }
}

/** How a rule made from a row reads in Settings. */
function ruleLabel(it: Total, kind: string, parentName?: string) {
  const within = parentName ? ` in ${parentName}` : "";
  switch (kind) {
    case "app":
      return it.name;
    case "web":
      return `${it.name}${within}`;
    case "project":
      return `Folder ${it.key.replace(/^\/Users\/[^/]+/, "~")}${within}`;
    case "account":
      return `${it.app ?? parentName ?? "App"} account ${it.name}`;
    default:
      return `"${it.name}"${within}`;
  }
}

/** Pick or type a client; makes a rule from the row. */
function AssignPanel({ label, when, onDone, onCancel }: { label: string; when: Conditions; onDone: () => void; onCancel: () => void }) {
  const [clients, setClients] = useState<string[]>([]);
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    md.listProjects().then((ps) => setClients(ps.filter((p) => !p.archived).map((p) => p.name))).catch(() => undefined);
  }, []);
  // A rule in the same engine as the Today tab, so the row moves there too.
  const save = async (client: string) => {
    const project = client.trim();
    if (!project) return;
    try {
      if (!clients.includes(project)) await md.projectOp({ op: "add", name: project });
      await md.addCategoryRule(when, "work", project);
      onDone();
    } catch (e) {
      setError(String(e));
    }
  };
  return (
    <div className="actions confirm assign">
      <span>
        Time matching <b>{label}</b> goes to:
      </span>
      {clients.length > 0 && (
        <div className="chips">
          {clients.map((c) => (
            <button key={c} className="chip" onClick={() => save(c)}>
              {c}
            </button>
          ))}
        </div>
      )}
      <form
        className="actions-row"
        onSubmit={(e) => {
          e.preventDefault();
          save(name);
        }}
      >
        <input autoFocus className="field" placeholder="New project" value={name} onChange={(e) => setName(e.target.value)} />
        <button className="btn" type="submit" disabled={!name.trim()}>
          Add
        </button>
        <button className="btn ghost" type="button" onClick={onCancel}>
          Cancel
        </button>
      </form>
      {error && <span className="err">{error}</span>}
    </div>
  );
}

/** Delete this row's time (on screen, or all of it) or stop recording the app. */
function RowActions({ item, kind, selector, parentName, onDone }: { item: Total; kind: string; selector: Selector; parentName?: string; onDone: () => void }) {
  const range = useContext(RangeContext);
  const [confirm, setConfirm] = useState<null | "range" | "all">(null);
  const [assigning, setAssigning] = useState(false);
  const canAssign = !(kind === "title" && selector.title === "");
  const [busy, setBusy] = useState(false);

  const run = async (scope: "range" | "all") => {
    setBusy(true);
    await api.deleteTime(selector, scope === "range" ? { start: range.start, end: range.end } : undefined);
    setBusy(false);
    onDone();
    range.refresh();
  };

  if (assigning) {
    return (
      <AssignPanel
        label={ruleLabel(item, kind, parentName)}
        when={selector as Conditions}
        onDone={() => {
          onDone();
          range.refresh();
        }}
        onCancel={() => setAssigning(false)}
      />
    );
  }
  if (confirm) {
    return (
      <div className="actions confirm">
        <span>
          {confirm === "range" ? `Delete ${fmt(item.ms)} of ${item.name} from ${range.label}?` : `Delete all recorded time for ${item.name}?`}{" "}
          This cannot be undone.
        </span>
        <div className="actions-row">
          <button className="btn danger" disabled={busy} onClick={() => run(confirm)}>
            Delete
          </button>
          <button className="btn ghost" onClick={() => setConfirm(null)}>
            Cancel
          </button>
        </div>
      </div>
    );
  }
  return (
    <div className="actions">
      {canAssign && (
        <button className="action" onClick={() => setAssigning(true)}>
          Assign to project…
        </button>
      )}
      {canAssign && (
        <button
          className="action"
          onClick={async () => {
            await md.addCategoryRule(selector as Conditions, "play", null);
            onDone();
            range.refresh();
          }}
        >
          Mark as play
        </button>
      )}
      <button className="action" onClick={() => setConfirm("range")}>
        Delete from {range.label}
      </button>
      <button className="action" onClick={() => setConfirm("all")}>
        Delete all time
      </button>
      {kind === "app" && (
        <button
          className="action"
          onClick={async () => {
            await api.setExcluded(item.key, item.name, true);
            onDone();
            range.refresh();
          }}
        >
          Stop recording {item.name}
        </button>
      )}
    </div>
  );
}

/** An app's or a client's breakdown for the range, shown in its submenu. */
function Breakdown({ app, appName, range }: { app: string; appName: string; range: { start: Date; end: Date } }) {
  const [s, setS] = useState<Summary | null>(null);
  const openIn = useOpenInDay(range);
  useEffect(() => {
    let alive = true;
    api.summary(range.start.getTime(), range.end.getTime(), 1, app).then((x) => alive && setS(x));
    return () => {
      alive = false;
    };
  }, [app, range]);
  if (!s) return <p className="loading">…</p>;
  const total = s.total_ms;
  const hasAny = s.apps.length || s.accounts.length || s.projects.length || s.titles.length || s.sites.length;
  if (!hasAny) return <p className="loading">Nothing more to show.</p>;
  const p = { nested: true, parentApp: app, parentName: appName, total };
  const toApp = () => openIn("app", app);
  return (
    <>
      {s.clients.some((c) => c.key !== "No project") && <List {...p} title="Projects" items={s.clients} limit={4} kind="client" onOpen={(it) => openIn("project", it.name)} />}
      <List {...p} title="Accounts" items={s.accounts.map((a) => ({ ...a, app: app ? undefined : a.app }))} limit={4} kind="account" onOpen={toApp} />
      <List {...p} title="Projects" items={s.projects} limit={4} kind="project" onOpen={toApp} />
      <List {...p} title="Websites" items={s.sites} limit={5} kind="web" onOpen={(it) => openIn("site", it.key)} />
      <List {...p} title={app === CLAUDE ? "Sessions" : "Windows"} items={s.titles} limit={6} kind="title" onOpen={toApp} />
    </>
  );
}

/**
 * The Today glance's flyout body: what made up a total or a project today, grouped like the Apps
 * tab (apps, websites, accounts, windows); for Sleep, Move, People and Untracked, the spans.
 */
function DayBreakdown({ kind, item, range }: { kind: "mdcat" | "mdproj"; item: Total; range: { start: Date; end: Date } }) {
  const [entries, setEntries] = useState<Entry[] | null>(null);
  const [day, setDay] = useState<DayView | null>(null);
  const lane = kind === "mdcat" && ["sleep", "move", "people", "untracked"].includes(item.key);
  const openIn = useOpenInDay(range);
  const toSelf = () => (kind === "mdcat" ? openIn("category", item.key) : openIn("project", item.key));
  useEffect(() => {
    let alive = true;
    if (lane) md.day(null).then((v) => alive && setDay(v)).catch(() => undefined);
    else
      md.breakdown(range.start.getTime(), range.end.getTime(), kind === "mdproj" ? (item.key === "No project" ? { project: item.key, category: "work" } : { project: item.key }) : { category: item.key })
        .then((e) => alive && setEntries(e))
        .catch(() => alive && setEntries([]));
    return () => {
      alive = false;
    };
  }, [kind, item.key, range, lane]);
  if (lane) {
    if (!day) return <p className="loading">…</p>;
    const d = day.day;
    // On-and-off pieces of one thing (gaps under 10 min) come grouped from the day as one row:
    // its span, and its active time, which is what the tile counts.
    const laneName = (id: string) => d.lanes.find((l) => l.id === id)?.name ?? id;
    const rows: Conversation[] =
      item.key === "untracked"
        ? d.ribbon.filter((x) => x.category === "untracked").map((x) => ({ ...x, lane: "", active_ms: x.end - x.start, bursts: [[x.start, x.end]] }))
        : (d.when ??
            d.lanes.flatMap((l) => l.segments.map((x) => ({ ...x, lane: l.id, active_ms: x.end - x.start, bursts: [[x.start, x.end]] as [number, number][] })))
          ).filter((x) => x.lane !== "mac" && x.category === item.key && (item.key !== "move" || x.lane !== "places"));
    const plain = (t: string | null | undefined) => (t ?? "").replace(/[\u200e\u200f\u202a-\u202e]/g, "").trim();
    const src = (x: Conversation) => {
      if (item.key === "untracked") return "";
      if (item.key === "sleep") return x.estimated ? "estimated" : plain(x.detail) || laneName(x.lane);
      const label = plain(x.label);
      const from = plain(x.detail) || laneName(x.lane);
      return from === label ? label : [label, from].filter(Boolean).join(" · ");
    };
    const items: Total[] = rows
      .sort((a, b) => a.start - b.start)
      .map((x) => {
        const what = [src(x), x.bursts.length > 1 ? `${fmt(x.active_ms)} active · ${x.bursts.length} bursts` : ""].filter(Boolean).join(" · ");
        return { key: `${x.lane}|${x.start}|${x.label}`, name: `${clock(x.start)} to ${x.end >= d.end ? "24:00" : clock(x.end)}${what ? ` · ${what}` : ""}`, ms: x.active_ms };
      });
    if (!items.length) return <p className="loading">Nothing today.</p>;
    return <List nested title={item.key === "untracked" ? "Gaps" : "When"} items={items} total={item.ms} limit={8} kind="span" onOpen={toSelf} />;
  }
  if (!entries) return <p className="loading">…</p>;
  if (!entries.length) return <p className="loading">Nothing more to show.</p>;
  const sum = (key: (e: Entry) => string | null, name: (e: Entry) => string, app?: (e: Entry) => string) => {
    const m = new Map<string, Total>();
    for (const e of entries) {
      const k = key(e);
      if (!k) continue;
      const t = m.get(k) ?? { key: k, name: name(e), ms: 0, app: app?.(e) };
      t.ms += e.ms;
      m.set(k, t);
    }
    return [...m.values()].sort((a, b) => b.ms - a.ms);
  };
  const total = entries.reduce((a, e) => a + e.ms, 0);
  const p = { nested: true, total };
  // A window opens the app it was in (its longest one, should a title appear in two apps).
  const appOfTitle = new Map<string, { bundle: string; ms: number }>();
  for (const e of entries) {
    const t = e.title || e.domain || e.label;
    const was = appOfTitle.get(t);
    if (e.bundle_id && (!was || e.ms > was.ms)) appOfTitle.set(t, { bundle: e.bundle_id, ms: e.ms });
  }
  return (
    <>
      <List {...p} title="Apps" items={sum((e) => e.bundle_id, (e) => e.app)} limit={6} kind="app" onOpen={(it) => openIn("app", it.key)} />
      <List {...p} title="Websites" items={sum((e) => e.domain, (e) => e.domain ?? "")} limit={5} kind="web" onOpen={(it) => openIn("site", it.key)} />
      <List {...p} title="Accounts" items={sum((e) => (e.account ? `${e.bundle_id}|${e.account}` : null), (e) => e.account ?? "", (e) => e.app)} limit={4} kind="account" onOpen={(it) => openIn("app", it.key.split("|")[0])} />
      <List {...p} title="Windows" items={sum((e) => e.title || e.domain || e.label, (e) => e.title || e.domain || e.label)} limit={6} kind="title" onOpen={(it) => (appOfTitle.get(it.key) ? openIn("app", appOfTitle.get(it.key)!.bundle) : toSelf())} />
    </>
  );
}

/** The Today tab with the same flyout as the Apps tab, over today's day. */
/** The Apps and Week tabs in the Journal style, with the same side panel as the legacy ones. */
function RangeGlance(props: { view: "day" | "week"; range: { start: Date; end: Date }; offset: number; setOffset: (f: (o: number) => number) => void; refresh: () => void }) {
  const { view, range, offset, setOffset, refresh } = props;
  const label = view === "day" ? (offset === 0 ? "today" : offset === -1 ? "yesterday" : range.start.toLocaleDateString([], { weekday: "long" })) : offset === 0 ? "this week" : offset === -1 ? "last week" : "that week";
  const ctx = { start: range.start.getTime(), end: range.end.getTime(), label, refresh };
  const { fly, flyout } = useFlyoutState(`${view}-${range.start.getTime()}-${range.end.getTime()}`);
  return (
    <RangeContext.Provider value={ctx}>
      <FlyoutContext.Provider value={flyout}>
        {fly && <Flyout item={fly.item} kind={fly.kind} top={fly.top} range={range} dayTotal={0} />}
        {view === "day" ? <GlanceApps offset={offset} setOffset={setOffset} /> : <GlanceWeek offset={offset} setOffset={setOffset} />}
      </FlyoutContext.Provider>
    </RangeContext.Provider>
  );
}

function GlanceWithFlyout({ status, journal }: { status: Status | null; journal: boolean }) {
  const today = startOfDay(new Date());
  const range = useMemo(() => ({ start: today, end: addDays(today, 1) }), [today.getTime()]);
  const { fly, flyout } = useFlyoutState(String(today.getTime()));
  const elapsed = Math.max(1, Date.now() - today.getTime());
  return (
    <FlyoutContext.Provider value={flyout}>
      {fly && <Flyout item={fly.item} kind={fly.kind} top={fly.top} range={range} dayTotal={elapsed} />}
      {journal ? <GlanceJournal status={status} /> : <Glance status={status} />}
    </FlyoutContext.Provider>
  );
}

export function AppIcon({ bundleId, name }: { bundleId: string; name: string }) {
  const [src, setSrc] = useState<string | null>(null);
  const tv = isTvSource(bundleId, name);
  useEffect(() => {
    if (tv) return;
    let alive = true;
    api.appIcon(bundleId).then((s) => alive && setSrc(s));
    return () => {
      alive = false;
    };
  }, [bundleId]);
  // Never a letter: the bundled brand logo for the app, else a neutral app glyph.
  if (tv) return <TvAppIcon size={20} name={name} />;
  return src ? <img className="icon" src={src} alt="" /> : <AppLogo bundle={bundleId} size={20} title={name} />;
}

/** A client's logo, or its icon (or initial) on its color. */
export function ClientTile({ id, name, look }: { id: number; name: string; look?: Client }) {
  const [found, setFound] = useState<Client | undefined>(look);
  useEffect(() => {
    if (look) {
      setFound(look);
      return;
    }
    let alive = true;
    api.clients().then((cs) => alive && setFound(cs.find((c) => c.id === id)));
    return () => {
      alive = false;
    };
  }, [id, look]);
  const c = look ?? found;
  if (c?.logo) return <img className="tile client logo" src={c.logo} alt="" />;
  const style = c?.color ? { background: c.color, color: "#fff" } : undefined;
  return (
    <span className="tile client" style={style}>
      {c?.icon || initial(name)}
    </span>
  );
}

function FolderIcon() {
  return (
    <svg width="11" height="11" viewBox="0 0 16 16" aria-hidden="true">
      <path d="M1.5 4.5a1 1 0 0 1 1-1h3.6l1.5 1.5h5.9a1 1 0 0 1 1 1v6.5a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1z" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinejoin="round" />
    </svg>
  );
}

function initial(name: string) {
  const clean = name.replace(/^(www\.|google |microsoft )/i, "");
  return clean.charAt(0).toUpperCase();
}

function AccessibilityBanner() {
  return (
    <div className="banner">
      <div>
        <b>See window titles</b>
        <span>Allow MyDay in Accessibility so time can be split by document and tab.</span>
      </div>
      <button
        className="btn"
        onClick={async () => {
          const ok = await api.requestAccessibility();
          if (!ok) api.openPrivacySettings("accessibility");
        }}
      >
        Allow
      </button>
    </div>
  );
}

/* ---------- settings ---------- */

function Settings({ status }: { status: Status | null }) {
  const [autostart, setAutostart] = useState<boolean | null>(null);
  useEffect(() => {
    api.autostartEnabled().then(setAutostart);
  }, []);

  return (
    <div className="set">
      <div className="bar-top">
        <div className="when">
          <b>Settings</b>
        </div>
      </div>

      <h3>Tracking</h3>
      <Row
        label="Open at login"
        hint="Tracking starts when you log in."
        control={
          <Switch
            on={!!autostart}
            onChange={async (v) => setAutostart(await api.setAutostart(v))}
            disabled={autostart === null}
          />
        }
      />
      <Row
        label="Status"
        hint={status?.last_error ?? (status?.running ? "Sampling every 2 seconds. Idle after 5 minutes." : "Starting…")}
        control={<span className={`pill ${status?.running && !status.last_error ? "ok" : "warn"}`}>{status?.running ? "Running" : "Stopped"}</span>}
      />

      <h3>Permissions</h3>
      <Row
        label="Accessibility"
        hint="Window titles, so time splits by document and tab."
        control={
          status?.accessibility ? (
            <span className="pill ok">Allowed</span>
          ) : (
            <button className="btn" onClick={() => api.openPrivacySettings("accessibility")}>
              Open settings
            </button>
          )
        }
      />
      <Row
        label="Automation"
        hint="Tab addresses in Safari, Chrome, Arc, Brave and Edge. macOS asks once per browser."
        control={
          <button className="btn ghost" onClick={() => api.openPrivacySettings("automation")}>
            Review
          </button>
        }
      />

      <h3>Data</h3>
      <Row
        label="Database"
        hint={`One SQLite file on ${THIS_MAC}. Nothing leaves it.`}
        control={
          <button className="btn ghost" onClick={() => api.revealDatabase()}>
            {isWindows ? "Show in Explorer" : "Show in Finder"}
          </button>
        }
      />
      <code className="code">{status?.db_path ?? ""}</code>

      <h3>Rules</h3>
      <Rules />

      <h3>Play</h3>
      <PlayRules />

      <h3>Not recorded</h3>
      <ExcludedApps />

      <h3>Updates</h3>
      <Updates />

      <div className="set-foot">
        <button className="btn ghost" onClick={() => api.quit()}>
          Quit MyDay <span className="k">{MOD}Q</span>
        </button>
      </div>
    </div>
  );
}

function Rules() {
  const [view, setView] = useState<{ rules: Rule[]; clients: { id: number; name: string }[]; default_client: number | null } | null>(null);
  const load = () => api.listRules().then(setView);
  useEffect(() => {
    load();
  }, []);
  if (!view) return null;
  const { rules } = view;
  return (
    <>
      {rules.map((r, i) => (
        <div className="srow rule" key={r.id}>
          <div className="l">
            <span>{r.client}</span>
            <span className="hint">{r.label}</span>
          </div>
          <div className="rule-ctl">
            <button className="k" aria-label="Move up" disabled={i === 0} onClick={async () => { await api.moveRule(r.id, true); load(); }}>↑</button>
            <button className="k" aria-label="Move down" disabled={i === rules.length - 1} onClick={async () => { await api.moveRule(r.id, false); load(); }}>↓</button>
            <button className="k" aria-label="Remove rule" onClick={async () => { await api.removeRule(r.id); load(); }}>×</button>
          </div>
        </div>
      ))}
      <div className="srow rule">
        <div className="l">
          <span>Everything else</span>
          <span className="hint">Time no rule matches</span>
        </div>
        <select
          className="select"
          value={view.default_client ?? ""}
          onChange={async (e) => {
            await api.setDefaultClient(e.target.value === "" ? null : Number(e.target.value));
            load();
          }}
        >
          <option value="">Unassigned</option>
          {view.clients.map((c) => (
            <option key={c.id} value={c.id}>
              {c.name}
            </option>
          ))}
        </select>
      </div>
      <p className="set-note">
        {rules.length
          ? "Checked top to bottom; the first match wins. Changes apply to all past time too."
          : "No rules yet. Use ⋯, Assign to project, on any row."}
      </p>
    </>
  );
}

function PlayRules() {
  const [rules, setRules] = useState<PlayRule[] | null>(null);
  const load = () => api.listPlay().then(setRules);
  useEffect(() => {
    load();
  }, []);
  if (!rules) return null;
  return (
    <>
      {rules.map((r) => (
        <div className="srow rule" key={r.id}>
          <div className="l">
            <span>{r.label}</span>
          </div>
          <div className="rule-ctl">
            <button className="k" aria-label="Remove" onClick={async () => { await api.removePlay(r.id); load(); }}>×</button>
          </div>
        </div>
      ))}
      <p className="set-note">
        {rules.length ? "Time matching these is play: kept out of projects and shown apart. Add more with ⋯, Mark as play." : "Nothing counts as play. Use ⋯, Mark as play, on any row."}
      </p>
    </>
  );
}

function ExcludedApps() {
  const [list, setList] = useState<Excluded[] | null>(null);
  useEffect(() => {
    api.excludedApps().then(setList);
  }, []);
  if (!list) return null;
  if (!list.length) return <p className="set-note">Every app is recorded. To stop one, use ⋯ on its row.</p>;
  return (
    <>
      {list.map((e) => (
        <div className="srow" key={e.bundle_id}>
          <div className="l with-icon">
            <AppIcon bundleId={e.bundle_id} name={e.name} />
            <span>{e.name}</span>
          </div>
          <button className="btn ghost" onClick={async () => setList(await api.setExcluded(e.bundle_id, e.name, false))}>
            Record again
          </button>
        </div>
      ))}
      <p className="set-note">Time recorded before an app was excluded stays until you delete it.</p>
    </>
  );
}

function Updates() {
  const [u, setU] = useState<UpdateState | null>(null);
  useEffect(() => {
    let alive = true;
    const load = () => api.updateState().then((s) => alive && setU(s));
    load();
    const id = window.setInterval(load, 1000);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, []);
  if (!u) return null;
  const busy = u.phase === "checking" || u.phase === "downloading" || u.phase === "restarting";
  const source = u.phase === "source";
  const hint =
    source
      ? "Built from source: this copy does not update itself."
      : u.phase === "available"
      ? `Version ${u.available} is ready: install it from Settings.`
      : u.phase === "checking"
      ? "Checking…"
      : u.phase === "downloading"
        ? `Downloading ${u.available}…`
        : u.phase === "restarting"
          ? `${u.available} installed. Restarts when this closes.`
          : u.phase === "error"
            ? `Check failed: ${u.error ?? "unknown error"}`
            : u.checked_at
              ? `Up to date. Checked ${new Date(u.checked_at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false })}.`
              : "Not checked yet.";
  return (
    <Row
      label={`Version ${u.version}`}
      hint={hint}
      control={
        <button className="btn ghost" disabled={busy || source} onClick={() => api.checkForUpdates()}>
          Check for updates
        </button>
      }
    />
  );
}

function Row({ label, hint, control }: { label: string; hint?: string; control: React.ReactNode }) {
  return (
    <div className="srow">
      <div className="l">
        <span>{label}</span>
        {hint && <span className="hint">{hint}</span>}
      </div>
      {control}
    </div>
  );
}

function Switch({ on, onChange, disabled }: { on: boolean; onChange: (v: boolean) => void; disabled?: boolean }) {
  return (
    <button
      role="switch"
      aria-checked={on}
      disabled={disabled}
      className={`switch ${on ? "on" : ""}`}
      onClick={() => onChange(!on)}
    >
      <i />
    </button>
  );
}
