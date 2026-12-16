/**
 * The iPhone app in the Journal style of the Mac home (home-a.html): the day told as a short story,
 * the category tiles under the headline, one calm band you can scrub with a finger, then morning to
 * night. Touch instead of hover: touching or scrubbing the band shows its card under it; a moment
 * opens the same edit sheet as before, and a long-press or a swipe left still flips Work and Play.
 * Day, Week and Month sit in a floating pill at the bottom, in reach of the thumb.
 */
import "@fontsource/bricolage-grotesque/latin-500.css";
import "@fontsource/bricolage-grotesque/latin-600.css";
import { DomeEyes, SortedPill, usePullCast } from "./pullCast";
import { gesture, spring, velocityTracker, whenIdle } from "./motion";
import "../home/home.css";
import "./phone-home.css";
import { createPortal } from "react-dom";
import { Component, memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ComponentType, type PointerEvent as RPointerEvent, type ReactNode, type RefObject } from "react";
import { md, type BreakdownFilter, type CategoryDef, type DayView, type Entry, type PhoneState, type ProjectInfo, type WeekDay } from "../api";
import { BottomSheet, Grab, useSheet } from "../SheetUI";
import { QuickCheckDeck } from "../QuickCheck";
import { SidePanel, type PanelTarget } from "../panel/SidePanel";
import { WeekBars } from "../Week";
import { Month } from "../home/Month";
import { AppIcon, catColor, catName, errText, localDate, MydayMark, niceDate, parseDate, ProjectMark, SiteAvatar, shiftDate, useAppIcons, useToast, useVisibleInterval, WINDOW_CATS } from "../ui";
import { attentionAll, ChipIcon, clock, cleanLabel, dur, HOUR, MIN, momentMs, moments, moveSpans, partOfDay, people, sleepSpan, smooth, sourceChips, statusPills, total, weekday, type Moment, type Run, type Thing } from "../home/shared";
import PhoneOnboarding, { needsOnboarding } from "./PhoneOnboarding";
import { LateSleepNote } from "./Wearables";
import { BlockSheet, dayStartMs, EmptyHelp, flipTarget, itemsOf, ProjectSheet, RulesSheet, Setup, SHARED_DAYS, sharedFrom, useAutoSync, useGesture, type Item } from "../Phone";

/** The Share button lives on its own branch until it merges; without it, nothing is imported. */
type ShareProps = { date: string; platform: "ios" | "mac"; className?: string; label?: string };
const shareMods = import.meta.glob<{ ShareButton: ComponentType<ShareProps> }>("../share/ShareButton.tsx", { eager: true });
const ShareButton = Object.values(shareMods)[0]?.ShareButton;

type Tab = "day" | "week" | "month" | "setup";
const PERIODS: [Tab, string][] = [
  ["day", "Day"],
  ["week", "Week"],
  ["month", "Month"],
];

function shiftMonth(date: string, n: number) {
  const d = parseDate(date);
  return localDate(new Date(d.getFullYear(), d.getMonth() + n, 1));
}
function mondayOf(date: string) {
  const d = parseDate(date);
  return shiftDate(date, -((d.getDay() + 6) % 7));
}
const initials = (n: string) =>
  n
    .split(/\s+/)
    .map((w) => w[0])
    .slice(0, 2)
    .join("");

/** First launch (not paired, never finished) shows onboarding; Setup can open its pairing step again. */
export default function PhoneHome() {
  const [ob, setOb] = useState<null | false | "hi" | "pair">(null);
  useEffect(() => {
    needsOnboarding().then((n) => setOb(n ? "hi" : false));
  }, []);
  if (ob === null) return <div className="hx px" />;
  if (ob) return <PhoneOnboarding start={ob} onDone={() => setOb(false)} />;
  return <PhoneApp onGuide={() => setOb("pair")} />;
}

/** One page of the pager that fails to draw shows a line instead of taking the app down with it
 * (Dec 10: one day's page threw, React unmounted everything and the screen went black). The error
 * goes to the crash report and the breadcrumbs like any other. */
class PageGuard extends Component<{ what: string; children: ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  componentDidCatch(e: unknown) {
    const msg = e instanceof Error ? `${e.name}: ${e.message}` : String(e);
    md.telemetryCrumb(`page failed: ${this.props.what}: ${msg}`).catch(() => undefined);
    window.dispatchEvent(new ErrorEvent("error", { message: `page ${this.props.what.split(" ")[0]}: ${msg}`, error: e }));
  }
  componentDidUpdate(prev: { what: string }) {
    if (prev.what !== this.props.what && this.state.failed) this.setState({ failed: false });
  }
  render() {
    return this.state.failed ? <p className="px-page-failed">This day couldn't be shown. Swipe to another day, or pull to refresh.</p> : this.props.children;
  }
}

function PhoneApp({ onGuide }: { onGuide: () => void }) {
  const today = localDate(new Date());
  const [tab, setTab] = useState<Tab>("day");
  const [date, setDate] = useState(today);
  const projectS = useSheet<{ name: string; week?: WeekDay[] }>();
  const bdS = useSheet<PanelTarget>();
  const rulesS = useSheet<true>();
  const menuS = useSheet<true>();
  const [cats, setCats] = useState<CategoryDef[]>([]);
  const [projects, setProjects] = useState<ProjectInfo[]>([]);
  const [tick, setTick] = useState(0);
  const [unsure, setUnsure] = useState(0);
  const [quickAsk, setQuickAsk] = useState(0);
  useEffect(() => {
    md.listCategories().then(setCats).catch(() => undefined);
    md.listProjects().then(setProjects).catch(() => undefined);
  }, [tick]);
  useEffect(() => {
    window.scrollTo({ top: 0 });
  }, [tab]);
  // Where the app is, for a crash report if it ends without one (Dec 10: going to the day before
  // closed MyDay and iOS kept nothing).
  useEffect(() => {
    md.telemetryCrumb(`${tab} ${date}`).catch(() => undefined);
  }, [tab, date]);

  const step = (d: string, dir: -1 | 1) => (tab === "month" ? shiftMonth(d, dir) : tab === "week" ? shiftDate(d, dir * 7) : shiftDate(d, dir));
  const go = (d: string) => setDate(d > today ? today : d);
  // Swipe anywhere on the page, like turning a page: the days (weeks, months) on either side are
  // already rendered with their data just off screen, so the page follows the finger and the next
  // one is simply there. Places that already use a sideways drag keep it: the band, the project
  // chips, the blocks, inputs.
  //
  // The finger writes the track's transform directly, never React state, so a swipe re-renders
  // nothing; the release is a spring that starts from the finger's speed. React renders once, when
  // the turn has landed.
  const mainRef = useRef<HTMLElement>(null);
  const trackRef = useRef<HTMLDivElement>(null);
  const turning = useRef<1 | -1 | null>(null);
  const stopTurn = useRef<() => void>(() => undefined);
  /** A release spring is running (it holds a gesture until it lands). */
  const springing = useRef(false);
  const width = () => window.innerWidth || 390;
  const atEnd = tab === "month" ? shiftMonth(date, 1) > today : tab === "week" ? shiftDate(mondayOf(date), 7) > today : date >= today;
  const pagerState = useRef({ tab, atEnd, date });
  pagerState.current = { tab, atEnd, date };
  /** The turn has landed: the neighbour becomes the page (same component, data and all). */
  const landed = useRef<() => void>(() => undefined);
  landed.current = () => {
    const dir = turning.current;
    turning.current = null;
    springing.current = false;
    gesture.end();
    if (!dir) return;
    go(step(date, dir));
    window.scrollTo(0, 0);
  };
  // The new page is in place before paint: the track comes back to the middle with it.
  useLayoutEffect(() => {
    if (trackRef.current) trackRef.current.style.transform = "";
    document.querySelectorAll<HTMLElement>(".px-page.prev, .px-page.next").forEach((el) => (el.style.top = ""));
  }, [date, tab]);
  useEffect(() => {
    const main = mainRef.current;
    if (!main) return;
    let sw: { x: number; y: number; horiz: boolean | null; dx: number } | null = null;
    let at = 0;
    const vt = velocityTracker();
    const setX = (x: number) => {
      at = x;
      if (trackRef.current) trackRef.current.style.transform = x ? `translate3d(${x}px, 0, 0)` : "";
    };
    const onStart = (e: TouchEvent) => {
      const el = e.target as HTMLElement;
      sw = null;
      if (turning.current || pagerState.current.tab === "setup" || e.touches.length !== 1 || el.closest(".track, .projs, .px-swipe, .hxa-lanes, input, textarea")) return;
      sw = { x: e.touches[0].clientX, y: e.touches[0].clientY, horiz: null, dx: 0 };
    };
    const onMove = (e: TouchEvent) => {
      const s0 = sw;
      if (!s0) return;
      const dx = e.touches[0].clientX - s0.x;
      const dy = e.touches[0].clientY - s0.y;
      if (s0.horiz === null && Math.hypot(dx, dy) > 10) {
        s0.horiz = Math.abs(dx) > Math.abs(dy) * 1.2;
        if (s0.horiz) {
          // Caught mid-spring: the finger takes the page from where it is.
          if (springing.current) {
            stopTurn.current();
            springing.current = false;
            gesture.end();
          }
          gesture.start();
          vt.reset();
          // The neighbours show their top wherever this page is scrolled to.
          const top = `${window.scrollY}px`;
          document.querySelectorAll<HTMLElement>(".px-page.prev, .px-page.next").forEach((p) => (p.style.top = top));
        }
      }
      if (!s0.horiz) return;
      s0.dx = dx;
      // Past the newest day the page only gives a little, like the end of a list.
      const x = dx < 0 && pagerState.current.atEnd ? -Math.min(80, -dx / 4) : dx;
      vt.add(x);
      setX(x);
    };
    const onEnd = () => {
      const s0 = sw;
      sw = null;
      if (!s0 || !s0.horiz) return;
      const v = vt.get();
      const w = width();
      // Where a flick at this speed would coast to decides the turn, as on iOS.
      const projected = at + v * 0.2;
      const dir: 1 | -1 = projected < 0 ? 1 : -1;
      const turn = Math.abs(projected) > w * 0.5 && !(dir === 1 && pagerState.current.atEnd);
      const to = turn ? -dir * w : 0;
      turning.current = turn ? dir : null;
      springing.current = true;
      stopTurn.current = spring({
        from: at,
        to,
        velocity: v,
        stiffness: 420,
        damping: 33,
        precision: 0.6,
        onUpdate: setX,
        onDone: () => landed.current(),
      });
    };
    main.addEventListener("touchstart", onStart, { passive: true });
    main.addEventListener("touchmove", onMove, { passive: true });
    main.addEventListener("touchend", onEnd);
    main.addEventListener("touchcancel", onEnd);
    return () => {
      main.removeEventListener("touchstart", onStart);
      main.removeEventListener("touchmove", onMove);
      main.removeEventListener("touchend", onEnd);
      main.removeEventListener("touchcancel", onEnd);
    };
  }, []);

  // The app's one refresh loop: a minute's tick, the Mac's syncs and coming back to the app. It
  // bumps `live`, and only the page on screen reloads (after any gesture under way).
  const [live, setLive] = useState(0);
  const bump = useCallback(() => whenIdle(() => setLive((n) => n + 1)), []);
  useVisibleInterval(bump, 60_000, [bump]);
  useAutoSync(bump);
  const onSetup = useCallback(() => setTab("setup"), []);
  const bdRef = useRef(bdS);
  bdRef.current = bdS;
  const onBreakdown = useCallback((t: PanelTarget) => {
    md.telemetryCrumb("side panel open").catch(() => undefined);
    bdRef.current.open(t);
  }, []);
  const label =
    tab === "week"
      ? (() => {
          const m = mondayOf(date);
          const s = parseDate(m);
          const e = parseDate(shiftDate(m, 6));
          return mondayOf(today) === m ? "This week" : `${s.getDate()}${s.getMonth() === e.getMonth() ? "" : ` ${s.toLocaleDateString("en-GB", { month: "short" })}`} to ${e.getDate()} ${e.toLocaleDateString("en-GB", { month: "short" })}`;
        })()
      : tab === "month"
        ? parseDate(date).toLocaleDateString("en-GB", { month: "long", year: parseDate(date).getFullYear() === new Date().getFullYear() ? undefined : "numeric" })
        : date === today
          ? "Today"
          : date === shiftDate(today, -1)
            ? "Yesterday"
            : weekday(date);
  const dd = parseDate(date);
  const sub = tab === "day" ? `${dd.toLocaleDateString("en-GB", { weekday: "short" })}, ${dd.getDate()} ${dd.toLocaleDateString("en-GB", { month: "short" })}` : tab === "week" ? "Monday to Sunday" : `${new Date(parseDate(date).getFullYear(), parseDate(date).getMonth() + 1, 0).getDate()} days`;
  const openDay = (d: string) => {
    setDate(d);
    setTab("day");
  };

  return (
    <div className="hx px m m-phone">
      <header className="px-top">
        {tab === "setup" ? (
          <button className="px-back" onClick={() => setTab("day")}>
            <span aria-hidden="true">‹</span> Your day
          </button>
        ) : (
          <button className="px-when" onClick={() => setDate(today)} aria-label={`MyDay, ${tab === "day" ? sub : label}. Back to today`}>
            <DomeEyes size={30} />
            <span className="px-word">
              <b>MyDay</b>
              <small>{tab === "day" ? sub : label}</small>
            </span>
          </button>
        )}
        <div className="px-actions">
          {tab === "day" && <SortedPill />}
          {/* Today gives the room to the sorted pill: a swipe still turns to yesterday. */}
          {tab !== "setup" && !(tab === "day" && atEnd) && (
            <span className="px-arrows">
              <button className="px-arrow" onClick={() => go(step(date, -1))} aria-label="Earlier">
                ‹
              </button>
              <button className="px-arrow" onClick={() => go(step(date, 1))} disabled={atEnd} aria-label="Later">
                ›
              </button>
            </span>
          )}
          {tab === "day" && (ShareButton ? <ShareButton date={date} platform="ios" className="px-round" /> : import.meta.env.DEV ? <ShareStandIn /> : null)}
          <button className={`px-round${menuS.value || tab === "setup" ? " on" : ""}`} onClick={() => menuS.open(true)} aria-label="Settings">
            <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <path d="M4 7h10M18 7h2M4 17h4M12 17h8" />
              <circle cx="16" cy="7" r="2.2" />
              <circle cx="10" cy="17" r="2.2" />
            </svg>
          </button>
        </div>
      </header>

      <main className="px-main px-pager" ref={mainRef}>
        {tab === "setup" ? (
          <div className="px-setup">
            <Setup onProject={(name) => projectS.open({ name })} onGuide={onGuide} />
          </div>
        ) : (
          <div className="px-track" ref={trackRef}>
            {([-1, 0, 1] as const).map((k) => {
              const d = k === 0 ? date : step(date, k);
              if (k === 1 && atEnd) return null;
              const peek = k !== 0;
              return (
                <section key={`${tab}:${d}`} className={`px-page${peek ? (k < 0 ? " prev" : " next") : ""}`} aria-hidden={peek || undefined}>
                  <PageGuard what={`${tab} ${d}`}>
                  {tab === "day" && <PDay date={d} peek={peek} onSetup={onSetup} onBreakdown={onBreakdown} tick={tick} quickAsk={peek ? 0 : quickAsk} onUnsure={setUnsure} live={live} />}
                  {tab === "week" && <PWeekJ date={d} onOpenDay={openDay} onProject={(name, week) => projectS.open({ name, week })} />}
                  {tab === "month" && (
                    <div className="px-month">
                      <Month date={d} onOpenDay={openDay} />
                    </div>
                  )}
                  </PageGuard>
                </section>
              );
            })}
          </div>
        )}
      </main>

      {/* Content fades out before it passes under the floating Day / Week / Month bar (Dec 15). */}
      {tab !== "setup" && <div className="px-foot-fade" aria-hidden="true" />}
      {tab !== "setup" && (
        <div className="px-foot">
          <nav className="px-dock" aria-label="Period">
            {PERIODS.map(([id, name]) => (
              <button key={id} className={tab === id ? "on" : ""} onClick={() => setTab(id)}>
                {name}
              </button>
            ))}
          </nav>
          {tab === "day" && unsure > 0 && (
            <button className="px-check" onClick={() => setQuickAsk((n) => n + 1)}>
              <i /> {unsure} to check
            </button>
          )}
        </div>
      )}

      {menuS.value && (
        <BottomSheet closing={menuS.closing} onClose={menuS.close} label="Settings" className="m-sheet-plain">
          <Grab />
          <div className="m-sheet-body px-menu">
            <div className="px-menu-brand">
              <MydayMark size={30} />
              <b>MyDay</b>
            </div>
            <button
              onClick={() => {
                menuS.close();
                rulesS.open(true);
              }}
            >
              <b>Rules</b>
              <small>What gets sorted where</small>
            </button>
            <button
              onClick={() => {
                menuS.close();
                setTab("setup");
              }}
            >
              <b>Sources and pairing</b>
              <small>Your Mac, Health and projects</small>
            </button>
          </div>
        </BottomSheet>
      )}
      {rulesS.value && <RulesSheet closing={rulesS.closing} onClose={rulesS.close} />}
      {projectS.value && (
        <ProjectSheet
          name={projectS.value.name}
          week={projectS.value.week}
          closing={projectS.closing}
          onClose={projectS.close}
          onRenamed={(n) => projectS.set((p) => (p ? { ...p, name: n } : p))}
          onEntries={(name) => {
            const first = projectS.value?.week?.[0]?.date ?? shiftDate(today, -6);
            const start = dayStartMs(first < sharedFrom() ? sharedFrom() : first);
            projectS.close();
            bdS.open({ title: name, filter: { project: name }, start, end: Math.min(Date.now(), dayStartMs(today) + 86_400_000), rangeLabel: "this week" });
          }}
        />
      )}
      {bdS.value && <SidePanel mobile closing={bdS.closing} target={bdS.value} cats={cats} projects={projects} onClose={bdS.close} onChanged={() => setTick((n) => n + 1)} />}
    </div>
  );
}

/** Stands in for the Share button in the dev preview until the share branch is merged here. */
function ShareStandIn() {
  return (
    <button className="px-round" aria-label="Share your day" title="Share arrives with the share branch">
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <path d="M12 15V3M7.5 7.5 12 3l4.5 4.5" />
        <path d="M8 10.5H6.5A1.5 1.5 0 0 0 5 12v7.5A1.5 1.5 0 0 0 6.5 21h11a1.5 1.5 0 0 0 1.5-1.5V12a1.5 1.5 0 0 0-1.5-1.5H16" />
      </svg>
    </button>
  );
}

/* ------------------------------------------------------------------------------------------- */
/* The day                                                                                      */

const PDay = memo(function PDay({
  date,
  onSetup,
  onBreakdown,
  tick,
  quickAsk,
  onUnsure,
  peek = false,
  live,
}: {
  date: string;
  onSetup: () => void;
  onBreakdown: (t: PanelTarget) => void;
  tick: number;
  /** Bumped by the header's "to check" chip. */
  quickAsk: number;
  onUnsure: (n: number) => void;
  /** Rendered just off screen beside the page, ready for a swipe: loads once, stays quiet. */
  peek?: boolean;
  /** Bumped by the app's refresh loop: the page on screen reloads. */
  live: number;
}) {
  const peekRef = useRef(peek);
  peekRef.current = peek;
  const [view, setView] = useState<DayView | null>(null);
  const [phone, setPhone] = useState<PhoneState | null>(null);
  const [projects, setProjects] = useState<ProjectInfo[]>([]);
  const [entries, setEntries] = useState<Entry[]>([]);
  const [err, setErr] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now());
  const sheetS = useSheet<Item>();
  const quickS = useSheet<true>();
  useEffect(() => {
    if (quickAsk > 0) quickS.open(true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [quickAsk]);
  const [pendingLocal, setPendingLocal] = useState<Set<number>>(new Set());
  const [flash, setFlash] = useState<string | null>(null);
  const [toast, setToast] = useToast();
  const [allThings, setAllThings] = useState(false);
  const today = localDate(new Date());
  const detailed = date >= sharedFrom();
  const range = date === today ? "today" : date === shiftDate(today, -1) ? "yesterday" : niceDate(date);

  const openBd = (title: string, filter: BreakdownFilter, color?: string) => {
    if (!detailed) {
      setToast(`Entries are shared for ${SHARED_DAYS} days; older days are totals only.`);
      return;
    }
    const start = dayStartMs(date);
    onBreakdown({ title, filter, color, start, end: Math.min(Date.now(), start + 86_400_000), rangeLabel: range });
  };

  /** Set while a pull-to-refresh is on stage: the page's own refreshes wait for its new day. */
  const castBusy = useRef(false);
  const trackRef = useRef<HTMLDivElement | null>(null);
  const load = useCallback(async () => {
    if (castBusy.current) return;
    try {
      if (!peekRef.current) md.telemetryCrumb(`day ${date}: loading`).catch(() => undefined);
      const v = await md.day(date);
      if (!peekRef.current) md.telemetryCrumb(`day ${date}: loaded`).catch(() => undefined);
      // A day that comes back mid-gesture waits for the finger to lift: no re-render under it.
      await new Promise<void>((r) => whenIdle(r));
      if (castBusy.current) return;
      setNow(Date.now());
      setView(v);
      if (!peekRef.current) onUnsure(v.is_today ? v.unsure_blocks : 0);
      setErr(null);
      setPendingLocal((p) => (p.size ? new Set([...p].filter((s) => v.day.cards.some((c) => c.start === s && c.pending))) : p));
      if (date >= sharedFrom())
        md.breakdown(v.day.start, Math.min(Date.now(), v.day.end))
          .then(setEntries)
          .catch(() => setEntries([]));
      else setEntries([]);
    } catch (e) {
      setErr(errText(e));
    }
    md.phoneState().then(setPhone).catch(() => undefined);
  }, [date]);
  useEffect(() => {
    load();
  }, [load, tick]);
  useEffect(() => {
    if (!peekRef.current) md.refreshPhone().then(load).catch(() => undefined);
    md.listProjects().then(setProjects).catch(() => undefined);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  // A neighbour that becomes the page reports its unsure blocks to the header.
  useEffect(() => {
    if (!peek && view) onUnsure(view.is_today ? view.unsure_blocks : 0);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [peek]);
  // The app's one refresh loop (PhoneHome) bumps `live`; only the page on screen reloads for it.
  // A neighbour loaded once when it mounted and stays quiet, so a swipe never starts a sync.
  const seenLive = useRef(live);
  useEffect(() => {
    if (live === seenLive.current) return;
    seenLive.current = live;
    if (!peekRef.current) load();
  }, [live, load]);
  const [pillOpen, setPillOpen] = useState<string | null>(null);
  const afterCast = useCallback(() => {
    setNow(Date.now());
    load();
  }, [load]);
  const cast = usePullCast({ view, date, setView, onDone: afterCast, busy: castBusy, trackRef, enabled: !peek });

  /** Sends a fix to the Mac and shows the card as pending until the relabeled day comes back. */
  const fix = useCallback(
    async (start: number, end: number, ids: number[], category: string, project: string | null, always: boolean) => {
      setPendingLocal((p) => new Set(p).add(start));
      setFlash(`c${start}`);
      window.setTimeout(() => setFlash(null), 700);
      try {
        await md.fixBlock({ start, end, windowIds: ids, category, project, always, span: false });
        setToast(`Moved to ${catName(category, view?.categories)}${project ? ` · ${project}` : ""}`);
        md.syncNow().catch(() => undefined);
      } catch (e) {
        setPendingLocal((p) => {
          const n = new Set(p);
          n.delete(start);
          return n;
        });
        setErr(errText(e));
      }
      for (const ms of [5000, 20_000, 50_000]) window.setTimeout(load, ms);
      if (project && !projects.some((p) => p.name === project)) md.listProjects().then(setProjects).catch(() => undefined);
    },
    [load, projects, setToast, view?.categories],
  );

  /** A change made in the side panel reached the Mac: the card waits for the relabeled day, as after `fix`. */
  const markSent = useCallback(
    (start: number) => {
      setPendingLocal((p) => new Set(p).add(start));
      md.syncNow().catch(() => undefined);
      for (const ms of [5000, 20_000, 50_000]) window.setTimeout(load, ms);
    },
    [load],
  );

  const items = useMemo(() => (view ? itemsOf(view) : []), [view]);
  const ms = useMemo(() => (view ? moments(view.day.cards) : []), [view]);
  const runs = useMemo(() => (view ? smooth(view.day.ribbon, view.day.start, Math.min(view.day.end, view.day.start + view.day.elapsed_ms), 10, moveSpans(view.day.lanes)) : []), [view]);
  const things = useMemo(() => attentionAll(entries, view), [entries, view]);
  const icons = useAppIcons((view?.day.cards.flatMap((c) => c.top.slice(0, 4).map((t) => t.bundle_id)) ?? []).concat(entries.map((e) => e.bundle_id)));
  const info = (n?: string | null) => (n ? (projects.find((p) => p.name === n) ?? view?.projects.find((p) => p.name === n)) : undefined);

  if (err && !view) return <div className="px-msg">Could not load the day: {err}</div>;
  if (!view) return <div className="px-msg">Opening your day…</div>;

  const d = view.day;
  // The chips (Computer, Phone, TV) and, after them, the warnings a chip cannot say. A tap on
  // one shows its note underneath; pulling down is what syncs.
  const chips = sourceChips(view, now, true);
  const pills = statusPills(view, true, now);
  const openPill = chips.find((c) => `chip:${c.kind}` === pillOpen) ?? pills.find((p) => p.text === pillOpen);
  const cats = view.categories;
  const ppl = people(view);
  const sl = sleepSpan(view);
  const openCat = (key: string) => {
    if (WINDOW_CATS(key)) return openBd(catName(key, cats), { category: key }, catColor(key, cats));
    if (key === "sleep") {
      const it = items.find((x) => x.seg?.category === "sleep");
      if (it) sheetS.open(it);
      return;
    }
    if (key === "people") return document.getElementById("px-people")?.scrollIntoView({ behavior: "smooth", block: "center" });
  };
  const openThing = (t: Thing) => !t.tv && openBd(t.name, t.domain ? { domain: t.domain } : { app: t.bundle! });
  const openProject = (name: string) => openBd(name, name === "No project" ? { project: name, category: "work" } : { project: name });
  const itemOf = (start: number) => items.find((x) => x.key === `c${start}`);
  const isPending = (start: number) => pendingLocal.has(start) || !!d.cards.find((c) => c.start === start)?.pending;
  /** The block's own windows: a moment may have folded short bits in, which stay as they are. */
  const flipOf = (m: Moment) => {
    const c = itemOf(m.card.start)?.card;
    if (!c || (c.category !== "work" && c.category !== "play")) return undefined;
    return () => {
      const t = flipTarget(c, projects);
      fix(c.start, c.end, c.window_ids, t.category, t.project, false);
    };
  };

  // The story: Mac moments, iPhone stretches and Health workouts, by part of the day. Sleep sits where you woke up.
  type Entry_ = { m: Moment } | { it: Item } | { sleep: { start: number; end: number; estimated: boolean } };
  const seq: { at: number; e: Entry_ }[] = ms.map((m) => ({ at: m.card.start, e: { m } }));
  for (const it of items) if (it.seg && it.seg.category !== "sleep" && !it.key.startsWith("people")) seq.push({ at: it.start, e: { it } });
  if (sl) seq.push({ at: sl.end - 1, e: { sleep: sl } });
  // Newest first: the latest part of the day on top, Night at the bottom, so new activity lands at the top.
  seq.sort((a, b) => b.at - a.at);
  const groups: { part: string; items: Entry_[]; ms: number }[] = [];
  for (const { at, e } of seq) {
    const p = partOfDay(at);
    if (groups[groups.length - 1]?.part !== p) groups.push({ part: p, items: [], ms: 0 });
    const g = groups[groups.length - 1];
    g.items.push(e);
    if ("m" in e) g.ms += momentMs(e.m);
  }

  const playThings = things.filter((t) => t.category === "play").slice(0, 4);
  const hasCards = d.cards.some((c) => c.kind !== "off" && c.kind !== "break");

  return (
    <div className="px-pullwrap" ref={cast.wrapRef}>
      {cast.space}

      {d.elapsed_ms === 0 ? <p className="hxa-empty">This day has not started yet.</p> : <PBand view={view} runs={runs} now={view.is_today ? now : null} items={items} onCat={openCat} onItem={(it) => sheetS.open(it)} trackRef={trackRef} bandRef={cast.bandRef} repaint={cast.repaint} busy={cast.active} />}

      <section className="px-hero">
        {chips.length + pills.length > 0 && (
          <p className="hxa-kicker">
            {chips.map((c) => (
              <button key={c.kind} type="button" className={`hxa-settling px-chip-src${c.warn ? " warn" : ""}`} onClick={() => setPillOpen((o) => (o === `chip:${c.kind}` ? null : `chip:${c.kind}`))} aria-expanded={pillOpen === `chip:${c.kind}`}>
                <ChipIcon kind={c.kind} />
                {c.text}
              </button>
            ))}
            {pills.map((p) => (
              <button key={p.text} type="button" className={`hxa-settling${p.warn ? " warn" : ""}`} onClick={() => setPillOpen((o) => (o === p.text ? null : p.text))} aria-expanded={pillOpen === p.text}>
                {p.text}
              </button>
            ))}
          </p>
        )}
        {openPill && <p className="px-pill-why">{openPill.why}</p>}
      </section>

      <LateSleepNote active={view.is_today && !peek} />

      {err && <div className="m-err">{err}</div>}
      {phone && (!phone.paired || phone.health !== "granted") && items.length === 0 && <EmptyHelp phone={phone} onSetup={onSetup} />}

      <div className="px-bento">
        <button className="hxa-tile work wide" onClick={() => openCat("work")}>
          <span className="k">Work</span>
          <span className="big">{dur(total(view, "work"))}</span>
          {d.projects.length > 0 && (
            <span className="projs">
              {d.projects.slice(0, 4).map((p) => (
                <span
                  key={p.key}
                  className="proj"
                  role="button"
                  tabIndex={0}
                  onClick={(e) => {
                    e.stopPropagation();
                    openProject(p.name);
                  }}
                >
                  <ProjectMark name={p.name} info={info(p.name)} size={22} />
                  <span>
                    <b>{p.name}</b>
                    <small>{dur(p.ms)}</small>
                  </span>
                </span>
              ))}
            </span>
          )}
        </button>
        <button className="hxa-tile play" onClick={() => openCat("play")}>
          <span className="k">Play</span>
          <span className="big">{dur(total(view, "play"))}</span>
          {playThings.length > 0 && (
            <span className="logos">
              {playThings.map((t) => (
                <span
                  key={t.key}
                  role="button"
                  tabIndex={0}
                  onClick={(e) => {
                    e.stopPropagation();
                    openThing(t);
                  }}
                >
                  {t.domain ? <SiteAvatar domain={t.domain} size={22} /> : <AppIcon bundle={t.bundle!} name={t.name} icons={icons} size={22} />}
                </span>
              ))}
            </span>
          )}
        </button>
        <button className="hxa-tile people" onClick={() => openCat("people")}>
          <span className="k">People</span>
          <span className="big">{dur(ppl.total)}</span>
          <span className="faces">
            {ppl.who.slice(0, 3).map((p, i) => (
              <i key={p.name} style={{ zIndex: 9 - i }}>
                {initials(p.name)}
              </i>
            ))}
            {ppl.callCount > 0 && (
              <small>
                {ppl.callCount} call{ppl.callCount === 1 ? "" : "s"}
              </small>
            )}
          </span>
        </button>
        <button className="hxa-tile sleep" onClick={() => openCat("sleep")}>
          <span className="k">Sleep</span>
          <span className="big">{dur(total(view, "sleep"))}</span>
          {sl && (
            <span className="sl">
              <span className="moon" aria-hidden="true" /> {clock(sl.start)} → {clock(sl.end)}
            </span>
          )}
        </button>
        <div className="hxa-tile quiet">
          <span className="k">Everything else</span>
          <span className="row">
            <button onClick={() => openCat("other")}>
              <b>{dur(total(view, "other"))}</b> other
            </button>
            <span>
              <b>{dur(total(view, "untracked"))}</b> screen-free
            </span>
          </span>
          {!view.day.lanes.some((l) => l.id === "tv") && total(view, "untracked") >= 30 * 60_000 && <span className="hxa-tvnudge m-xs">Some of it TV? Add your TV in MyDay on your Mac.</span>}
        </div>
      </div>

      {phone && !phone.paired && items.length > 0 && (
        <div className="m-nudge px-nudge">
          <b style={{ color: "var(--ink)" }}>You need the Mac app first.</b> Without it, MyDay can't see your work. This iPhone adds your sleep and steps. Pair them in Settings.
        </div>
      )}

      <section className="px-story" aria-label="How the day went">
        {groups.length === 0 && <p className="hxa-empty">Nothing yet. Pull down to sync with your Mac.</p>}
        {hasCards && groups.length > 0 && <p className="px-hint">Tap to fix a block. Hold it, or swipe it left, to flip Work and Play.</p>}
        {groups.map((g, i) => (
          <div className="hxa-part" key={g.part + i}>
            <h2>
              {g.part}
              {g.ms > 0 && <span>{dur(g.ms)}</span>}
            </h2>
            <ol>
              {g.items.map((e) =>
                "sleep" in e ? (
                  <li className="hxa-sleep" key="sleep">
                    <span className="t">{clock(e.sleep.end)}</span>
                    <button className="body" onClick={() => openCat("sleep")}>
                      <span className="moon" aria-hidden="true" />
                      <span>
                        <b>Woke up</b> after {dur(e.sleep.end - e.sleep.start)}
                        <small>
                          {clock(e.sleep.start)} to {clock(e.sleep.end)}
                          {e.sleep.estimated && ", estimated from your activity"}
                        </small>
                      </span>
                    </button>
                  </li>
                ) : "it" in e ? (
                  <LaneRow key={e.it.key} it={e.it} onOpen={() => sheetS.open(e.it)} />
                ) : (
                  <MomentRow
                    key={e.m.card.start}
                    m={e.m}
                    view={view}
                    sleep={sl}
                    icons={icons}
                    info={info(e.m.card.project)}
                    pending={isPending(e.m.card.start)}
                    flash={flash === `c${e.m.card.start}`}
                    onOpen={() => {
                      const it = itemOf(e.m.card.start);
                      if (it) sheetS.open(it);
                    }}
                    onFlip={flipOf(e.m)}
                  />
                ),
              )}
            </ol>
          </div>
        ))}
      </section>

      {d.projects.length > 0 && (
        <section className="hxa-card px-card">
          <h3>Projects</h3>
          <div className="hxa-list">
            {d.projects.map((p) => (
              <button key={p.key} className="hxa-row" onClick={() => openProject(p.name)}>
                <ProjectMark name={p.name} info={info(p.name)} size={26} />
                <span className="n">{p.name}</span>
                <span className="v">{dur(p.ms)}</span>
              </button>
            ))}
          </div>
        </section>
      )}

      {things.length > 0 && (
        <section className="hxa-card px-card">
          <h3>
            Apps and sites <span>{things.length}</span>
          </h3>
          {!allThings ? (
            <div className="hxa-logos px-logos">
              {things.slice(0, 8).map((t) => (
                <button key={t.key} className="hxa-logo" onClick={() => openThing(t)}>
                  {t.domain ? <SiteAvatar domain={t.domain} size={36} /> : <AppIcon bundle={t.bundle!} name={t.name} icons={icons} size={36} />}
                  <span className="n">{t.name}</span>
                  <span className="v">{dur(t.ms)}</span>
                </button>
              ))}
            </div>
          ) : (
            <div className="hxa-list">
              {things.map((t) => (
                <button key={t.key} className="hxa-row sm" onClick={() => openThing(t)}>
                  {t.domain ? <SiteAvatar domain={t.domain} size={22} /> : <AppIcon bundle={t.bundle!} name={t.name} icons={icons} size={22} />}
                  <span className="n">{t.name}</span>
                  <span className="v">{dur(t.ms)}</span>
                </button>
              ))}
            </div>
          )}
          {things.length > 8 && (
            <button className="hxa-more" onClick={() => setAllThings((v) => !v)}>
              {allThings ? "Show the top 8" : `Show all ${things.length}`}
            </button>
          )}
        </section>
      )}

      {ppl.who.length > 0 && (
        <section className="hxa-card px-card" id="px-people">
          <h3>People</h3>
          <div className="hxa-faces">
            {ppl.who.slice(0, 10).map((p) => (
              <span key={p.name} className="hxa-face">
                <i>{initials(p.name)}</i>
                {p.name}
              </span>
            ))}
          </div>
          {ppl.callCount > 0 && (
            <p className="hxa-foot">
              {ppl.callCount} call{ppl.callCount === 1 ? "" : "s"}, {dur(ppl.calls)} in all
            </p>
          )}
        </section>
      )}
      {!detailed && <p className="hxa-note px-note">Entries are shared for {SHARED_DAYS} days; this day shows totals only. The details stay on your Mac.</p>}

      {quickS.value && (
        <QuickPage closing={quickS.closing}>
          <QuickCheckDeck mobile cats={cats} projects={projects} initial={null} onChanged={() => load()} onClose={quickS.close} onCount={(n) => !peekRef.current && onUnsure(n)} />
        </QuickPage>
      )}
      {sheetS.value && (
        <BlockSheet
          it={items.find((x) => x.key === sheetS.value!.key) ?? sheetS.value}
          onRenamed={() => {
            load();
            md.syncNow().catch(() => undefined);
          }}
          view={view}
          projects={projects}
          closing={sheetS.closing}
          onClose={sheetS.close}
          onSent={() => {
            // The card waits for the Mac's relabeled day, as a fix from the list does.
            const c = sheetS.value?.card;
            if (c) markSent(c.start);
          }}
        />
      )}
      {toast && <div className="m-toast" style={{ bottom: "calc(96px + env(safe-area-inset-bottom, 0px))" }}>{toast}</div>}
    </div>
  );
});

/**
 * Quick check as its own page, not a sheet: it covers the app and slides in from the right, like a
 * pushed screen, and slides back out on Close. Rendered into <body>, away from the pager.
 */
function QuickPage({ closing, children }: { closing: boolean; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const prev = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    // Start off screen, then slide in (transform only).
    el.style.transition = "none";
    el.style.transform = "translate3d(100%, 0, 0)";
    void el.offsetHeight;
    el.style.transition = "";
    el.style.transform = "";
    return () => {
      document.body.style.overflow = prev;
    };
  }, []);
  return createPortal(
    <div ref={ref} className={`px-qc-page${closing ? " closing" : ""}`} role="dialog" aria-modal="true" aria-label="Quick check">
      {children}
    </div>,
    document.body,
  );
}

/* ------------------------------------------------------------------------------------------- */
/* The band: touch or scrub it and the card under it says what that stretch was                */

type Pick = { color: string; title: string; when: string; items: { label: string; ms: number; open?: () => void }[]; action?: { label: string; run: () => void }; at: number; from: number; to: number };

function topLabels(segs: { label: string; start: number; end: number }[], n = 4) {
  const m = new Map<string, number>();
  for (const s of segs) {
    const l = cleanLabel(s.label) || "Untitled";
    m.set(l, (m.get(l) ?? 0) + (s.end - s.start));
  }
  return [...m]
    .sort((a, b) => b[1] - a[1])
    .slice(0, n)
    .map(([label, ms]) => ({ label, ms }));
}

function PBand({
  view,
  runs,
  now,
  items,
  onCat,
  onItem,
  trackRef,
  bandRef,
  repaint,
  busy,
}: {
  view: DayView;
  runs: Run[];
  now: number | null;
  items: Item[];
  onCat: (c: string) => void;
  onItem: (it: Item) => void;
  trackRef: RefObject<HTMLDivElement | null>;
  /** The band's section: the pull paints its warp onto it (pullCast.paintBand). */
  bandRef: RefObject<HTMLElement | null>;
  /** Re-applies a pull's warp after the band renders, so a day landing mid-pull keeps it. */
  repaint: () => void;
  /** A sync is on stage: the band does not take touches. */
  busy: boolean;
}) {
  const d = view.day;
  const cats = view.categories;
  const [open, setOpen] = useState(false);
  const [pick, setPick] = useState<Pick | null>(null);
  const track = trackRef;
  const scrub = useRef(false);
  const pct = (t: number) => ((t - d.start) / d.length_ms) * 100;
  // Everything renders at its resting place on the clock; a pull moves it with transforms
  // (pullCast.paintBand), reading each element's time from data-s / data-e.
  const px = pct;
  useLayoutEffect(() => {
    repaint();
  });
  const when = (a: number, b: number) => `${clock(a)} to ${clock(b)} · ${dur(b - a)}`;
  const pplLane = d.lanes.find((l) => l.id === "people");
  useEffect(() => {
    setPick(null);
  }, [view.date]);

  const pickRun = (r: Run, at: number) => {
    // The blocks inside the stretch, each one a row that opens it; else the ribbon's labels. A
    // Move stretch lists its workouts, which open like their rows in the story.
    const blocks = items
      .filter((it) => it.end > r.start && it.start < r.end && (r.category === "move" ? it.seg?.category === "move" : it.card?.category === r.category))
      .map((it) => ({ label: cleanLabel(it.name), ms: Math.min(it.end, r.end) - Math.max(it.start, r.start), open: () => onItem(it) }))
      .sort((a, b) => b.ms - a.ms)
      .slice(0, 5);
    const inside = d.ribbon.filter((s) => s.end > r.start && s.start < r.end && s.category === r.category);
    const name = catName(r.category, cats);
    setPick({
      at,
      from: r.start,
      to: r.end,
      color: r.category === "untracked" ? "var(--faint)" : catColor(r.category, cats),
      title: r.category === "untracked" ? "Screen-free: no device saw you" : name,
      when: when(r.start, r.end),
      items: r.category === "untracked" || r.category === "sleep" ? [] : blocks.length ? blocks : topLabels(inside),
      action: r.category === "untracked" || r.category === "move" ? undefined : { label: r.category === "sleep" ? "Open your sleep" : `All your ${name.toLowerCase()} this day`, run: () => onCat(r.category) },
    });
  };
  const atX = (clientX: number) => {
    const r = track.current!.getBoundingClientRect();
    const t = d.start + ((clientX - r.left) / r.width) * d.length_ms;
    const run = runs.find((x) => t >= x.start && t < x.end);
    if (run) pickRun(run, t);
  };
  const bind = {
    onPointerDown: (e: RPointerEvent<HTMLDivElement>) => {
      if (busy) return;
      scrub.current = true;
      atX(e.clientX);
    },
    onPointerMove: (e: RPointerEvent<HTMLDivElement>) => scrub.current && atX(e.clientX),
    onPointerUp: () => (scrub.current = false),
    onPointerCancel: () => (scrub.current = false),
    onPointerLeave: () => (scrub.current = false),
  };

  return (
    <section ref={bandRef} className={`hxa-band px-band${open ? " open" : ""}`} aria-label="The day, midnight to midnight">
      <div className="hxa-band-head">
        <span className="px-band-title">Your 24 hours</span>
        <button className="hxa-expand" onClick={() => setOpen((v) => !v)} aria-expanded={open}>
          {open ? "Hide the lanes" : `All ${d.lanes.length} lanes`}
          <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
            <path d="M3 4.5 6 7.5 9 4.5" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
          </svg>
        </button>
      </div>
      <div className="pips">
        {(pplLane?.segments ?? []).map((s, i) => (
          // Two people segments can start at the same moment (two calls, a call and a message).
          <i key={`${s.start}:${i}`} data-s={s.start} data-e={s.end} data-slide="" style={{ left: `${px(s.start)}%`, width: `max(6px, ${px(s.end) - px(s.start)}%)` }} />
        ))}
      </div>
      <div className={`track${busy ? " busy" : ""}`} ref={track} {...bind}>
        {runs.map((r) => {
          const w = px(r.end) - px(r.start);
          const on = pick && pick.from === r.start && pick.to === r.end;
          return (
            <span key={r.start} data-s={r.start} data-e={r.end} className={`run ${r.category}${on ? " on" : ""}`} style={{ left: `${px(r.start)}%`, width: `${w}%`, ["--c" as string]: catColor(r.category, cats) }}>
              {w > 16 && r.category !== "untracked" && <span>{dur(r.end - r.start)}</span>}
            </span>
          );
        })}
        {view.is_today && <div className="px-gap" />}
        {now && now < d.end && <div className="now" data-s={now} data-base="translateX(-1px)" style={{ left: `${px(now)}%` }} />}
        {pick && !busy && <div className="px-cursor" style={{ left: `${pct(pick.at)}%` }} />}
      </div>
      <div className="hours">
        {[0, 6, 12, 18].map((hh) => (
          <span key={hh} data-s={d.start + (hh / 24) * d.length_ms} data-fade="" data-base={hh === 0 ? "" : "translateX(-50%)"} style={{ left: `${px(d.start + (hh / 24) * d.length_ms)}%` }}>
            {hh === 0 ? "midnight" : hh === 12 ? "noon" : `${hh}:00`}
          </span>
        ))}
        <span style={{ left: "100%" }} className="end">
          24:00
        </span>
      </div>

      {pick ? (
        <div className="px-pick" style={{ ["--c" as string]: pick.color }}>
          <div className="px-pick-head">
            <b>{pick.title}</b>
            <button onClick={() => setPick(null)} aria-label="Close">
              ×
            </button>
          </div>
          <span className="when">{pick.when}</span>
          {pick.items.length > 0 && (
            <ul>
              {pick.items.map((it) => (
                <li key={it.label}>
                  {it.open ? (
                    <button onClick={it.open}>
                      <span>{it.label}</span>
                      <em>{dur(it.ms)} ›</em>
                    </button>
                  ) : (
                    <>
                      <span>{it.label}</span>
                      <em>{dur(it.ms)}</em>
                    </>
                  )}
                </li>
              ))}
            </ul>
          )}
          {pick.action && (
            <button className="px-pick-go" onClick={pick.action.run}>
              {pick.action.label} ›
            </button>
          )}
        </div>
      ) : null}

      {open && (
        <div className="hxa-lanes">
          {d.lanes.map((l) => (
            <div className="lane" key={l.id}>
              <span className="lname">
                {l.name}
                <small>{l.segments.length === 0 ? "nothing yet" : dur(l.segments.reduce((a, s) => a + (s.end - s.start), 0))}</small>
              </span>
              <div className="ltrack">
                {l.segments.map((s, i) => (
                  <button
                    key={`${s.start}:${i}`}
                    className={`seg${s.estimated ? " est" : ""}`}
                    style={{ left: `${pct(s.start)}%`, width: `max(3px, ${pct(s.end) - pct(s.start)}%)`, ["--c" as string]: catColor(s.category, cats) }}
                    onClick={() => {
                      // The Mac lane opens its block; the other lanes open their stretch when it is long enough to list.
                      const it = l.id === "mac" ? items.find((x) => x.card && x.start <= s.start && x.end > s.start) : items.find((x) => x.key === `${l.id}${s.start}`);
                      setPick({
                        at: s.start,
                        from: -1,
                        to: -1,
                        color: catColor(s.category, cats),
                        title: `${l.name} · ${catName(s.category, cats)}${s.estimated ? ", estimated" : ""}`,
                        when: when(s.start, s.end),
                        items: topLabels([s]),
                        action: it ? { label: it.card ? "Open the block" : "Open", run: () => onItem(it) } : undefined,
                      });
                    }}
                  />
                ))}
                {now && now < d.end && <div className="lnow" style={{ left: `${pct(now)}%` }} />}
              </div>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}

/* ------------------------------------------------------------------------------------------- */

function MomentRow({
  m,
  view,
  icons,
  info,
  sleep,
  pending,
  flash,
  onOpen,
  onFlip,
}: {
  m: Moment;
  view: DayView;
  icons: Record<string, string>;
  info?: ProjectInfo;
  sleep: { start: number; end: number } | null;
  pending: boolean;
  flash: boolean;
  onOpen: () => void;
  onFlip?: () => void;
}) {
  const { bind, dx } = useGesture(onOpen, onFlip);
  const c = m.card;
  const len = momentMs(m);
  const apps = [...new Map(c.top.map((t) => [t.bundle_id, t])).values()].slice(0, 4);
  const what = c.top
    .slice(0, 3)
    .map((t) => cleanLabel(t.label))
    .filter((s) => s && s.toLowerCase() !== m.title.toLowerCase());
  const slept = sleep && sleep.end > c.start - m.awayBefore && sleep.start < c.start;
  const flipTo = c.category === "work" ? "play" : "work";
  return (
    <>
      <li className="hxa-moment px-moment" style={{ ["--c" as string]: catColor(m.category, view.categories), ["--f" as string]: catColor(flipTo, view.categories) }}>
        <span className="t">{clock(c.start)}</span>
        <div className="px-swipe">
          {onFlip && dx < -10 && <span className="px-flip">{catName(flipTo, view.categories)}</span>}
          <button className={`body${flash ? " flash" : ""}`} style={{ ["--grow" as string]: Math.min(1, len / (2 * HOUR)), transform: dx ? `translateX(${dx}px)` : undefined }} {...bind}>
            <span className="title">{m.title}</span>
            <span className="len">{dur(len)}</span>
            <span className="meta">
              {apps.length > 0 && (
                <span className="apps">
                  {apps.map((t) => (
                    <AppIcon key={t.bundle_id} bundle={t.bundle_id} name={cleanLabel(t.app)} icons={icons} size={16} />
                  ))}
                </span>
              )}
              {c.project && (
                <span className="proj">
                  <ProjectMark name={c.project} info={info} size={14} /> {c.project}
                </span>
              )}
              {!c.project && what.length > 0 && <span className="what">{what.join(" · ")}</span>}
            </span>
            {pending ? (
              <span className="m-pending">Syncing with your Mac</span>
            ) : (
              (c.detours.length > 0 || m.little.length > 0 || c.unsure_ms >= MIN) && (
                <span className="extra">
                  {[
                    c.unsure_ms >= MIN && `unsure about ${dur(c.unsure_ms)}`,
                    c.detours.length > 0 && `${c.detours.length} detour${c.detours.length === 1 ? "" : "s"}`,
                    m.little.length > 0 && `${m.little.length} short bit${m.little.length === 1 ? "" : "s"}`,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              )
            )}
          </button>
        </div>
      </li>
      {/* Newest first: the time away sits below the block it came before. */}
      {m.awayBefore >= 15 * MIN && !slept && (
        <li className="hxa-gap">
          <span>{m.awayBefore > 4 * HOUR ? `Off for ${dur(m.awayBefore)}` : `Away for ${dur(m.awayBefore)}`}</span>
        </li>
      )}
    </>
  );
}

/** An iPhone stretch, a workout or a calendar event: lighter than a Mac moment. */
function LaneRow({ it, onOpen }: { it: Item; onOpen: () => void }) {
  const phone = it.key.startsWith("iphone");
  return (
    <li className="hxa-moment px-lane" style={{ ["--c" as string]: it.color }}>
      <span className="t">{clock(it.start)}</span>
      <button className="px-lane-body" onClick={onOpen}>
        <span className="ic" aria-hidden="true">
          {phone ? (
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
              <rect x="6.5" y="2.5" width="11" height="19" rx="2.5" />
              <path d="M11 18.5h2" />
            </svg>
          ) : (
            <i />
          )}
        </span>
        <span className="n">
          {phone ? it.name.replace(/^Phone · /, "") : it.name}
          <small>{phone ? "on your iPhone" : it.sub || it.lane}</small>
        </span>
        <span className="v">{dur(it.end - it.start)}</span>
      </button>
    </li>
  );
}

/* ------------------------------------------------------------------------------------------- */
/* The week                                                                                     */

function PWeekJ({ date, onOpenDay, onProject }: { date: string; onOpenDay: (d: string) => void; onProject: (name: string, week: WeekDay[]) => void }) {
  const [days, setDays] = useState<WeekDay[] | null>(null);
  const [infos, setInfos] = useState<ProjectInfo[]>([]);
  useEffect(() => {
    setDays(null);
    md.week(date).then(setDays).catch(() => setDays([]));
    md.listProjects().then(setInfos).catch(() => undefined);
  }, [date]);
  const projects = new Map<string, number>();
  days?.forEach((d) => d.projects.forEach((p) => projects.set(p.name, (projects.get(p.name) ?? 0) + p.ms)));
  const max = Math.max(1, ...projects.values());
  const counted = (days ?? []).filter((x) => x.elapsed_ms > 0);
  const sum = (k: string) => counted.reduce((a, x) => a + (x.totals.find((t) => t.key === k)?.ms ?? 0), 0);
  return (
    <>
      <section className="px-hero px-sheet-hero">
        <h1>
          {counted.length ? (
            <>
              <mark style={{ ["--mk" as string]: "var(--work)" }}>{dur(sum("work"))}</mark> of work
            </>
          ) : (
            "A quiet week"
          )}
        </h1>
        {counted.length > 0 && (
          <p className="hxa-lede">
            Over {counted.length} day{counted.length === 1 ? "" : "s"}, with {dur(sum("play"))} of play and {dur(sum("people"))} with people. Every day adds up to 24 hours.
          </p>
        )}
      </section>
      <Panel>{days ? <WeekBars days={days} onOpenDay={onOpenDay} /> : <p className="px-msg">Adding up the week…</p>}</Panel>
      <p className="px-hint">Tap a day to open it.</p>
      {projects.size > 0 && (
        <section className="hxa-card px-card">
          <h3>Work by project</h3>
          <div className="hxa-list">
            {[...projects]
              .sort((a, b) => b[1] - a[1])
              .map(([n, ms]) => (
                <button className="hxa-row px-wrow" key={n} onClick={() => days && onProject(n, days)}>
                  <ProjectMark name={n} info={infos.find((x) => x.name === n)} size={26} />
                  <span className="n">
                    {n}
                    <i style={{ width: `${(ms / max) * 100}%`, background: infos.find((x) => x.name === n)?.color || (n === "No project" ? "var(--other)" : "var(--work)") }} />
                  </span>
                  <span className="v">{dur(ms)}</span>
                </button>
              ))}
          </div>
        </section>
      )}
    </>
  );
}

function Panel({ children }: { children: ReactNode }) {
  return <div className="hxa-sheet-body px-panel">{children}</div>;
}
