import { useCallback, useEffect, useRef, useState, type HTMLAttributes, type PointerEvent, type ReactNode, type TouchEvent } from "react";
import { md, type Card, type DayView, type PermStatus, type PhoneState, type ProjectInfo, type ProjectOp, type Segment, type WeekDay, type BreakdownFilter, type CategoryDef, type RemoteOp, type RulesView } from "./api";
import { BottomSheet, Grab, useSheet } from "./SheetUI";
import { QuickCheckDeck } from "./QuickCheck";
import { PhoneTelemetry } from "./Telemetry";
import { durText as short } from "./bdText.ts";
import { SidePanel, type PanelTarget } from "./panel/SidePanel";
import { UsageLists } from "./UsageLists";
import { WeekBars } from "./Week";
import { WearablesNote } from "./phone/Wearables";
import { invalidateProjects, parseDate, WINDOW_CATS, AppIcon, cardTitle, catColor, catName, errText, fmtDur, hhmm, localDate, MydayMark, niceDate, ProjectMark, ScaleList, shiftDate, span, useAppIcons, useToast, useVisibleInterval, useVt, ViewToggle } from "./ui";

export const dayStartMs = (d: string) => parseDate(d).getTime();
/** The Mac shares entries for its last 14 days; older days are totals only. */
export const SHARED_DAYS = 14;
export const sharedFrom = () => shiftDate(localDate(new Date()), -(SHARED_DAYS - 1));

type PTab = "today" | "week" | "setup";

const ICONS: Record<PTab, string> = {
  today: "M4 6h16M4 12h16M4 18h10",
  week: "M5 20V10m5 10V4m5 16v-7m5 7V8",
  setup: "M12 8.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7ZM4 12h2m12 0h2M12 4v2m0 12v2",
};

/** The iPhone app (spec 5.7, 5.8): the same day, vertical, plus setup. */
export default function Phone() {
  const [tab, setTab] = useState<PTab>("today");
  const [date, setDate] = useState<string>(localDate(new Date()));
  const projectS = useSheet<{ name: string; week?: WeekDay[] }>();
  const bdS = useSheet<PanelTarget>();
  const project = projectS.value;
  const setProject = (v: { name: string; week?: WeekDay[] }) => projectS.open(v);
  const setBd = (v: PanelTarget) => bdS.open(v);
  const [cats, setCats] = useState<CategoryDef[]>([]);
  const [projects, setProjects] = useState<ProjectInfo[]>([]);
  const [tick, setTick] = useState(0);
  useEffect(() => {
    md.listCategories().then(setCats).catch(() => undefined);
    md.listProjects().then(setProjects).catch(() => undefined);
  }, [tick]);
  return (
    <div className="m m-phone">
      {tab === "today" && <Today date={date} setDate={setDate} onSetup={() => setTab("setup")} onBreakdown={setBd} tick={tick} />}
      {tab === "week" && (
        <PWeek
          onSetup={() => setTab("setup")}
          onOpenDay={(d) => {
            setDate(d);
            setTab("today");
          }}
          onProject={(name, week) => setProject({ name, week })}
        />
      )}
      {tab === "setup" && <Setup onProject={(name) => setProject({ name })} />}
      {project && (
        <ProjectSheet
          name={project.name}
          week={project.week}
          closing={projectS.closing}
          onClose={projectS.close}
          onRenamed={(n) => projectS.set((p) => (p ? { ...p, name: n } : p))}
          onEntries={(name) => {
            const today = localDate(new Date());
            const first = project.week?.[0]?.date ?? shiftDate(today, -6);
            const start = dayStartMs(first < sharedFrom() ? sharedFrom() : first);
            projectS.close();
            setBd({ title: name, filter: { project: name }, start, end: Math.min(Date.now(), dayStartMs(today) + 86_400_000), rangeLabel: "this week" });
          }}
        />
      )}
      {bdS.value && (
        <SidePanel
          mobile
          closing={bdS.closing}
          target={bdS.value}
          cats={cats}
          projects={projects}
          onClose={bdS.close}
          onChanged={() => setTick((n) => n + 1)}
        />
      )}
      <nav className="m-tabbar" aria-label="Tabs">
        {(["today", "week", "setup"] as PTab[]).map((t) => (
          <button key={t} className={tab === t ? "on" : ""} onClick={() => setTab(t)}>
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d={ICONS[t]} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
            </svg>
            {t === "today" ? "Today" : t === "week" ? "Week" : "Setup"}
          </button>
        ))}
      </nav>
    </div>
  );
}

/** Pull down at the top of the page to sync, then refetch. */
/**
 * Keeps the view current without a pull: on opening and every return to the foreground it reads
 * Health and visits and syncs with the Mac; while visible it re-renders as soon as new data from
 * the Mac has been applied (a cheap version check every 3 s), keeping the scroll position.
 */
export function useAutoSync(reload: () => void) {
  const version = useRef<number | null>(null);
  useEffect(() => {
    const kick = () => {
      md.refreshPhone().catch(() => undefined);
      md.syncNow().catch(() => undefined);
    };
    const onVis = () => document.visibilityState === "visible" && kick();
    kick();
    document.addEventListener("visibilitychange", onVis);
    const id = window.setInterval(async () => {
      if (document.visibilityState !== "visible") return;
      const v = await md.syncVersion().catch(() => null);
      if (v === null) return;
      if (version.current !== null && v !== version.current) reload();
      version.current = v;
    }, 3000);
    const every = window.setInterval(() => document.visibilityState === "visible" && md.syncNow().catch(() => undefined), 60_000);
    return () => {
      document.removeEventListener("visibilitychange", onVis);
      window.clearInterval(id);
      window.clearInterval(every);
    };
  }, [reload]);
}

export function usePull(onRefresh: () => Promise<void>) {
  const [pull, setPull] = useState(0);
  const [busy, setBusy] = useState(false);
  const startY = useRef<number | null>(null);
  const handlers = {
    onTouchStart: (e: TouchEvent) => {
      startY.current = window.scrollY <= 0 ? e.touches[0].clientY : null;
    },
    onTouchMove: (e: TouchEvent) => {
      if (startY.current == null) return;
      setPull(Math.max(0, Math.min(90, (e.touches[0].clientY - startY.current) * 0.5)));
    },
    onTouchEnd: async () => {
      const go = pull > 55;
      startY.current = null;
      setPull(0);
      if (go && !busy) {
        setBusy(true);
        await onRefresh().catch(() => undefined);
        setBusy(false);
      }
    },
  };
  const indicator = (
    <div className="m-pull" style={{ height: busy ? 28 : pull }}>
      {busy ? "Syncing..." : pull > 55 ? "Release to sync" : pull > 10 ? "Pull to sync" : ""}
    </div>
  );
  return { handlers, indicator, busy };
}

export type Item = { key: string; start: number; end: number; color: string; name: string; sub: string; card?: Card; seg?: Segment; lane?: string; laneId?: string };

export function itemsOf(v: DayView): Item[] {
  const d = v.day;
  const out: Item[] = [];
  for (const c of d.cards) {
    if (c.kind === "off" || c.kind === "break") continue;
    const apps = [...new Set(c.top.map((t) => t.app))].slice(0, 3).join(", ");
    out.push({ key: `c${c.start}`, start: c.start, end: c.end, color: catColor(c.category, v.categories), name: cardTitle(c), sub: ["Mac", apps].filter(Boolean).join(" · "), card: c });
  }
  for (const l of d.lanes) {
    if (l.id === "mac" || l.id === "places") continue;
    for (const s of l.segments) {
      if (s.end - s.start < 5 * 60_000) continue;
      // Estimated sleep comes from the Mac's activity, not from Health.
      const src = s.estimated ? null : l.id === "iphone" ? "Phone" : l.id === "tv" ? null : l.id === "body" ? "Health" : "Calendar";
      out.push({
        key: `${l.id}${s.start}`,
        start: s.start,
        end: s.end,
        color: catColor(s.category, v.categories),
        name: l.id === "iphone" ? `Phone · ${s.label}` : l.id === "tv" ? `TV · ${s.label}` : s.label,
        // A bundle id ("com.burbn.instagram") is not a name: the iPhone lane's title already says the app.
        sub: l.id === "iphone" ? "iPhone" : s.category === "sleep" ? (s.estimated ? (s.behind?.length ? "Estimated, may end too late" : s.doubtful ? "Estimated, over 10 hours" : "Estimated from your activity") : "Apple Health") : [s.detail, !src || s.detail?.includes(src) ? null : src].filter(Boolean).join(" · "),
        seg: s,
        lane: l.name,
        laneId: l.id,
      });
    }
  }
  return out.sort((a, b) => a.start - b.start);
}

/** When a long-press or swipe last flipped a block; the click the browser sends after it is ignored. */
let lastFlip = 0;

/**
 * Tap opens (the browser's own click, which iOS fires reliably even when the finger moves a
 * little); long-press or a swipe to the left runs `onFlip` (pointer events).
 */
export function useGesture(onTap: () => void, onFlip?: () => void) {
  const st = useRef<{ x: number; y: number; t: number | undefined; fired: boolean } | null>(null);
  const [dx, setDx] = useState(0);
  const end = () => {
    if (st.current) window.clearTimeout(st.current.t);
    st.current = null;
    setDx(0);
  };
  const bind = {
    onPointerDown: (e: PointerEvent<HTMLElement>) => {
      const s = { x: e.clientX, y: e.clientY, t: undefined as number | undefined, fired: false };
      if (onFlip)
        s.t = window.setTimeout(() => {
          s.fired = true;
          lastFlip = Date.now();
          setDx(0);
          onFlip();
        }, 550);
      st.current = s;
    },
    onPointerMove: (e: PointerEvent<HTMLElement>) => {
      const s = st.current;
      if (!s || s.fired) return;
      const mx = e.clientX - s.x;
      const my = e.clientY - s.y;
      if (Math.abs(mx) > 8 || Math.abs(my) > 8) window.clearTimeout(s.t);
      if (onFlip && mx < 0 && Math.abs(mx) > Math.abs(my)) setDx(Math.max(-90, mx));
    },
    onPointerUp: (e: PointerEvent<HTMLElement>) => {
      const s = st.current;
      if (!s) return;
      const mx = e.clientX - s.x;
      const my = e.clientY - s.y;
      const fired = s.fired;
      end();
      if (fired) return;
      if (onFlip && mx < -60 && Math.abs(mx) > Math.abs(my) * 1.5) {
        lastFlip = Date.now();
        onFlip();
      }
    },
    onPointerCancel: end,
    onClick: () => {
      if (Date.now() - lastFlip < 600) return;
      onTap();
    },
    onContextMenu: (e: { preventDefault: () => void }) => e.preventDefault(),
  };
  return { bind, dx };
}

/** The same gesture without state, for rows another component renders (To scale). */
const pressState = new WeakMap<object, { x: number; y: number; t?: number; fired: boolean }>();
function pressHandlers(onTap: () => void, onFlip?: () => void) {
  const key = {};
  return {
    onPointerDown: (e: PointerEvent<HTMLElement>) => {
      const s: { x: number; y: number; t?: number; fired: boolean } = { x: e.clientX, y: e.clientY, fired: false };
      if (onFlip)
        s.t = window.setTimeout(() => {
          s.fired = true;
          lastFlip = Date.now();
          onFlip();
        }, 550);
      pressState.set(key, s);
    },
    onPointerMove: (e: PointerEvent<HTMLElement>) => {
      const s = pressState.get(key);
      if (s && (Math.abs(e.clientX - s.x) > 8 || Math.abs(e.clientY - s.y) > 8)) window.clearTimeout(s.t);
    },
    onPointerUp: (e: PointerEvent<HTMLElement>) => {
      const s = pressState.get(key);
      pressState.delete(key);
      if (!s) return;
      window.clearTimeout(s.t);
      if (s.fired) return;
      const mx = e.clientX - s.x;
      const my = e.clientY - s.y;
      if (onFlip && mx < -60 && Math.abs(mx) > Math.abs(my) * 1.5) {
        lastFlip = Date.now();
        onFlip();
      }
    },
    onClick: () => {
      if (Date.now() - lastFlip < 600) return;
      onTap();
    },
    onPointerCancel: () => {
      const s = pressState.get(key);
      if (s) window.clearTimeout(s.t);
      pressState.delete(key);
    },
    onContextMenu: (e: { preventDefault: () => void }) => e.preventDefault(),
  };
}

export function flipTarget(c: Card, projects: ProjectInfo[]): { category: string; project: string | null } {
  if (c.category === "work") return { category: "play", project: null };
  const p = c.project ?? c.top.find((t) => t.project)?.project ?? projects.find((x) => !x.archived)?.name ?? null;
  return { category: "work", project: p };
}

function PBlock({ it, icons, info, pending, flash, onOpen, onFlip }: { it: Item; icons: Record<string, string>; info?: ProjectInfo; pending: boolean; flash: boolean; onOpen: () => void; onFlip?: () => void }) {
  const { bind, dx } = useGesture(onOpen, onFlip);
  const apps = it.card ? [...new Map(it.card.top.slice(0, 3).map((t) => [t.bundle_id, t])).values()] : [];
  return (
    <div className="m-swipe">
      {onFlip && dx < -10 && <div className="m-swipe-hint">{it.card?.category === "work" ? "Play" : "Work"}</div>}
      <button className={`m-pblock ${flash ? "flash" : ""}`} style={{ transform: dx ? `translateX(${dx}px)` : undefined }} {...bind}>
        <span className="t">{hhmm(it.start)}</span>
        <span className="b" style={{ background: it.color }} />
        <span className="n">
          <span className="m-rowx" style={{ gap: 6 }}>
            {it.card?.project && <ProjectMark name={it.card.project} info={info} size={16} />}
            <span className="m-ellip">{it.name}</span>
          </span>
          <small>
            {apps.length > 0 && (
              <span className="m-icons">
                {apps.map((t) => (
                  <AppIcon key={t.bundle_id} bundle={t.bundle_id} name={t.app} icons={icons} size={14} />
                ))}
              </span>
            )}
            {it.sub}
            {it.sub ? " · " : ""}
            {short(it.end - it.start)}
          </small>
          {pending && <span className="m-pending">Syncing with your Mac</span>}
        </span>
      </button>
    </div>
  );
}

function Today({ date, setDate, onSetup, onBreakdown, tick }: { date: string; setDate: (d: string) => void; onSetup: () => void; onBreakdown: (t: PanelTarget) => void; tick: number }) {
  const [view, setView] = useState<DayView | null>(null);
  const [phone, setPhone] = useState<PhoneState | null>(null);
  const [projects, setProjects] = useState<ProjectInfo[]>([]);
  const [vt, setVt] = useVt("myday-phone-vt");
  const [err, setErr] = useState<string | null>(null);
  const sheetS = useSheet<Item>();
  const quickS = useSheet<true>();
  const sheet = sheetS.value;
  const setSheet = (it: Item) => sheetS.open(it);
  const [pendingLocal, setPendingLocal] = useState<Set<number>>(new Set());
  const [flash, setFlash] = useState<string | null>(null);
  const [toast, setToast] = useToast();
  const today = localDate(new Date());
  const detailed = date >= sharedFrom();
  const openBd = (title: string, filter: BreakdownFilter, color?: string) => {
    if (!detailed) {
      setToast(`Entries are shared for ${SHARED_DAYS} days; older days are totals only.`);
      return;
    }
    const start = dayStartMs(date);
    onBreakdown({ title, filter, color, start, end: Math.min(Date.now(), start + 86_400_000), rangeLabel: date === today ? "today" : date === shiftDate(today, -1) ? "yesterday" : niceDate(date) });
  };
  const load = useCallback(async () => {
    try {
      const v = await md.day(date);
      setView(v);
      setErr(null);
      // The Mac's relabeled day has arrived for cards it no longer marks pending.
      setPendingLocal((p) => (p.size ? new Set([...p].filter((s) => v.day.cards.some((c) => c.start === s && c.pending))) : p));
    } catch (e) {
      setErr(errText(e));
    }
    md.phoneState().then(setPhone).catch(() => undefined);
  }, [date]);
  useEffect(() => {
    load();
  }, [load, tick]);
  useEffect(() => {
    md.refreshPhone().then(load).catch(() => undefined);
    md.listProjects().then(setProjects).catch(() => undefined);
  }, []);
  useVisibleInterval(load, 60_000, [load]);
  useAutoSync(load);
  const swipe = useRef<{ x: number; y: number } | null>(null);
  const headerSwipe = {
    onPointerDown: (e: PointerEvent<HTMLElement>) => (swipe.current = { x: e.clientX, y: e.clientY }),
    onPointerUp: (e: PointerEvent<HTMLElement>) => {
      const s0 = swipe.current;
      swipe.current = null;
      if (!s0) return;
      const dx = e.clientX - s0.x;
      if (Math.abs(dx) < 60 || Math.abs(dx) < Math.abs(e.clientY - s0.y) * 1.5) return;
      if (dx > 0) setDate(shiftDate(date, -1));
      else if (date < today) setDate(shiftDate(date, 1));
    },
  };
  const { handlers, indicator } = usePull(async () => {
    await md.refreshPhone().catch(() => undefined);
    await md.syncNow().catch(() => undefined);
    await new Promise((r) => setTimeout(r, 800));
    await load();
  });
  const icons = useAppIcons(view?.day.cards.flatMap((c) => c.top.slice(0, 4).map((t) => t.bundle_id)) ?? []);

  /** Sends a fix to the Mac and shows the card as pending until the relabeled day comes back. */
  const fix = useCallback(
    async (c: Card, category: string, project: string | null, always: boolean, windowIds?: number[]) => {
      setPendingLocal((p) => new Set(p).add(c.start));
      setFlash(`c${c.start}`);
      window.setTimeout(() => setFlash(null), 700);
      try {
        await md.fixBlock({ start: c.start, end: c.end, windowIds: windowIds ?? c.window_ids, category, project, always, span: false });
        setToast(`Moved to ${catName(category, view?.categories)}${project ? ` · ${project}` : ""}`);
        md.syncNow().catch(() => undefined);
      } catch (e) {
        setPendingLocal((p) => {
          const n = new Set(p);
          n.delete(c.start);
          return n;
        });
        setErr(errText(e));
      }
      for (const ms of [5000, 20_000, 50_000]) window.setTimeout(load, ms);
      if (project && !projects.some((p) => p.name === project)) md.listProjects().then(setProjects).catch(() => undefined);
    },
    [load, projects, setToast, view?.categories],
  );

  const d = view?.day;
  const exclusive = d ? d.totals.filter((t) => !t.overlay && t.key !== "untracked" && t.ms > 0) : [];
  const overlays = d ? d.totals.filter((t) => t.overlay && t.ms > 0) : [];
  const sum = exclusive.reduce((a, t) => a + t.ms, 0) || 1;
  const items = view ? itemsOf(view) : [];
  const info = (n?: string | null) => (n ? projects.find((p) => p.name === n) ?? view?.projects.find((p) => p.name === n) : undefined);
  const isPending = (it: Item) => !!it.card && (it.card.pending || pendingLocal.has(it.card.start));
  const flipOf = (it: Item) => (it.card && (it.card.category === "work" || it.card.category === "play") ? () => {
    const t = flipTarget(it.card!, projects);
    fix(it.card!, t.category, t.project, false);
  } : undefined);

  return (
    <div className="scroller" {...handlers}>
      {indicator}
      <div className="m-dayhead" {...headerSwipe}>
      <div className="m-between m-small m-muted">
        <span>{niceDate(date, true)}</span>
        <span className="m-rowx" style={{ gap: 4 }}>
          <button className="m-btn ghost sm" onClick={() => setDate(shiftDate(date, -1))} aria-label="Previous day">
            ‹
          </button>
          <button className="m-btn ghost sm" disabled={date >= today} onClick={() => setDate(shiftDate(date, 1))} aria-label="Next day">
            ›
          </button>
        </span>
      </div>
      <h1>{date === today ? "Today" : date === shiftDate(today, -1) ? "Yesterday" : niceDate(date).split(" ")[0]}</h1>
      </div>
      {err && <div className="m-err">{err}</div>}
      {!view && !err && <div className="m-empty">Loading your day...</div>}
      {phone && (!phone.paired || phone.health !== "granted") && items.length === 0 && <EmptyHelp phone={phone} onSetup={onSetup} />}
      {d && (
        <>
          {exclusive.length > 0 && (
            <div className="m-phtot">
              {exclusive.map((t) => (
                <span key={t.key} style={{ width: `${(t.ms / sum) * 100}%`, background: catColor(t.key, view!.categories) }} />
              ))}
            </div>
          )}
          <div className="m-phleg">
            {[...exclusive, ...overlays].map((t) =>
              WINDOW_CATS(t.key) ? (
                <button key={t.key} className="m-rowx m-legbtn" style={{ gap: 4 }} onClick={() => openBd(t.name, { category: t.key }, catColor(t.key, view!.categories))}>
                  <span className="m-sw" style={{ background: catColor(t.key, view!.categories) }} />
                  {t.name} <span className="m-num" style={{ color: "var(--fg)" }}>{fmtDur(t.ms)}</span> ›
                </button>
              ) : (
                <span key={t.key} className="m-rowx" style={{ gap: 4 }}>
                  <span className="m-sw" style={{ background: catColor(t.key, view!.categories) }} />
                  {t.name} <span className="m-num" style={{ color: "var(--fg)" }}>{fmtDur(t.ms)}</span>
                  {t.overlay && <span className="m-faint">on top</span>}
                </span>
              ),
            )}
          </div>
          {view && view.unsure_blocks > 0 && date === today && (
            <button className="m-qc-cta" onClick={() => quickS.open(true)}>
              <span className="m-unsure">{view.unsure_blocks} unsure</span> Quick check: swipe to settle them ›
            </button>
          )}
          {d.settling && (
            <div className="m-settle">
              <span className="m-dot" style={{ background: "var(--play)" }} />
              Settling: data may still arrive until tomorrow morning{phone?.last_sync ? `. Updated ${hhmm(phone.last_sync)}` : ""}.
            </div>
          )}
          {phone && !phone.paired && items.length > 0 && (
            <div className="m-nudge">
              <b style={{ color: "var(--fg)" }}>MyDay is best with the Mac app.</b> The Mac sees your work; this iPhone adds sleep, walks, places and phone time. Pair them in Setup.
            </div>
          )}
          <div className="m-between" style={{ marginTop: 10 }}>
            <span className="m-small m-muted">{items.some((i) => i.card) ? "Tap a block to fix it · hold or swipe left to flip Work and Play" : "Day"}</span>
            <ViewToggle value={vt} onChange={setVt} />
          </div>
          {items.length === 0 && phone?.paired && phone.health === "granted" && <div className="m-empty">Nothing yet today. Pull down to sync with your Mac.</div>}
          {vt === "scale" ? (
            <div style={{ marginTop: 8 }}>
              <ScaleList
                k={0.55}
                min={34}
                from={d.start}
                items={items.map((it) => ({
                  key: it.key,
                  start: it.start,
                  end: it.end,
                  color: it.color,
                  title: it.name,
                  sub: isPending(it) ? "Syncing with your Mac" : it.sub,
                  className: flash === it.key ? "flash" : "",
                  bind: { ...pressHandlers(() => setSheet(it), flipOf(it)), role: "button", tabIndex: 0, style: undefined } as HTMLAttributes<HTMLElement>,
                }))}
              />
            </div>
          ) : (
            <div style={{ marginTop: 4 }}>
              {items.map((it) => (
                <PBlock key={it.key} it={it} icons={icons} info={info(it.card?.project)} pending={isPending(it)} flash={flash === it.key} onOpen={() => setSheet(it)} onFlip={flipOf(it)} />
              ))}
            </div>
          )}
        </>
      )}
      {d && d.projects.length > 0 && (
        <>
          <div className="m-group">Projects</div>
          <div className="m-list">
            {d.projects.map((p) => (
              <button className="it m-rowbtn" key={p.key} onClick={() => openBd(p.name, p.name === "No project" ? { project: p.name, category: "work" } : { project: p.name })}>
                <span className="m-rowx" style={{ gap: 8 }}>
                  <ProjectMark name={p.name} info={info(p.name)} />
                  {p.name}
                </span>
                <span className="m-num">{fmtDur(p.ms)} ›</span>
              </button>
            ))}
          </div>
        </>
      )}
      {d && detailed && d.elapsed_ms > 0 && <UsageLists start={d.start} end={Math.min(Date.now(), d.end)} refresh={tick} onOpen={(t) => openBd(t.title, t.filter)} />}
      {d && !detailed && <p className="m-small m-muted">Entries are shared for {SHARED_DAYS} days; this day shows totals only. The details stay on your Mac.</p>}
      {quickS.value && view && (
        <BottomSheet closing={quickS.closing} onClose={quickS.close} label="Quick check" className="m-sheet-plain">
          <Grab />
          <div className="m-sheet-body">
            <QuickCheckDeck mobile cats={view.categories} projects={projects} initial={null} onChanged={() => load()} onClose={quickS.close} />
          </div>
        </BottomSheet>
      )}
      {sheet && view && (
        <BlockSheet
          it={view ? itemsOf(view).find((x) => x.key === sheet.key) ?? sheet : sheet}
          onRenamed={() => {
            load();
            md.syncNow().catch(() => undefined);
          }}
          view={view}
          projects={projects}
          closing={sheetS.closing}
          onClose={sheetS.close}
        />
      )}
      {toast && <div className="m-toast" style={{ bottom: "calc(84px + env(safe-area-inset-bottom, 0px))" }}>{toast}</div>}
    </div>
  );
}

/** A block on the phone: the side panel in its sheet (changes go to the Mac). */
export function BlockSheet({
  it,
  view,
  projects,
  onClose,
  closing,
  onRenamed,
  onSent,
}: {
  it: Item;
  view: DayView;
  projects: ProjectInfo[];
  onClose: () => void;
  onRenamed: () => void;
  onSent?: () => void;
  closing: boolean;
}) {
  return (
    <SidePanel
      mobile
      closing={closing}
      target={{ start: it.start, end: it.end, card: it.card, seg: it.seg, lane: it.laneId, title: it.card ? undefined : it.name }}
      view={view}
      cats={view.categories}
      projects={projects}
      onClose={onClose}
      onChanged={onRenamed}
      onSent={onSent}
    />
  );
}

function Sheet({ onClose, closing, label = "Details", children }: { onClose: () => void; closing: boolean; label?: string; children: ReactNode }) {
  return (
    <BottomSheet closing={closing} onClose={onClose} label={label} className="m-sheet-plain">
      <Grab />
      <div className="m-sheet-body">{children}</div>
    </BottomSheet>
  );
}

/** What is missing for the day to fill, with the way to fix it. */
export function EmptyHelp({ phone, onSetup }: { phone: PhoneState; onSetup: () => void }) {
  return (
    <div className="m-nudge" style={{ marginTop: 12, display: "grid", gap: 10 }}>
      <MydayMark size={40} />
      {!phone.paired && (
        <div>
          <b style={{ color: "var(--fg)" }}>Pair with your Mac to see your day.</b> The Mac labels your work, apps and sites; this iPhone shows it here and adds sleep, walks and places.
        </div>
      )}
      {phone.health !== "granted" && phone.health !== "unavailable" && (
        <div>
          <b style={{ color: "var(--fg)" }}>Allow Health</b> to add sleep, workouts and steps.
        </div>
      )}
      {phone.location !== "granted" && phone.location !== "unavailable" && (
        <div>
          <b style={{ color: "var(--fg)" }}>Allow Location (Always)</b> so places show up.
        </div>
      )}
      <div>
        <button className="m-btn sm" onClick={onSetup}>
          Open Setup
        </button>
      </div>
    </div>
  );
}

function PWeek({ onSetup, onOpenDay, onProject }: { onSetup: () => void; onOpenDay: (d: string) => void; onProject: (name: string, week: WeekDay[]) => void }) {
  const [days, setDays] = useState<WeekDay[] | null>(null);
  const [date, setDate] = useState(localDate(new Date()));
  const [phone, setPhone] = useState<PhoneState | null>(null);
  const [infos, setInfos] = useState<ProjectInfo[]>([]);
  useEffect(() => {
    md.week(date).then(setDays).catch(() => setDays([]));
    md.phoneState().then(setPhone).catch(() => undefined);
    md.listProjects().then(setInfos).catch(() => undefined);
  }, [date]);
  const projects = new Map<string, number>();
  days?.forEach((d) => d.projects.forEach((p) => projects.set(p.name, (projects.get(p.name) ?? 0) + p.ms)));
  const max = Math.max(1, ...projects.values());
  return (
    <div className="scroller">
      <div className="m-between m-small m-muted">
        <span>{days?.length ? `${niceDate(days[0].date)} to ${niceDate(days[days.length - 1].date)}` : ""}</span>
        <span className="m-rowx" style={{ gap: 4 }}>
          <button className="m-btn ghost sm" onClick={() => setDate(shiftDate(date, -7))} aria-label="Previous week">
            ‹
          </button>
          <button className="m-btn ghost sm" disabled={date >= localDate(new Date())} onClick={() => setDate(shiftDate(date, 7))} aria-label="Next week">
            ›
          </button>
        </span>
      </div>
      <h1>Week</h1>
      {phone && !phone.paired && <EmptyHelp phone={phone} onSetup={onSetup} />}
      {days && <WeekBars days={days} onOpenDay={onOpenDay} />}
      <div className="m-xs m-faint" style={{ marginTop: 6 }}>
        Tap a day to open it.
      </div>
      <div className="m-group">Work by project</div>
      {projects.size === 0 && <div className="m-empty">No project time this week.</div>}
      <div className="m-list">
        {[...projects]
          .sort((a, b) => b[1] - a[1])
          .map(([n, ms]) => (
            <button className="it m-rowbtn" key={n} onClick={() => days && onProject(n, days)}>
              <div>
                <span className="m-rowx" style={{ gap: 8 }}>
                  <ProjectMark name={n} info={infos.find((x) => x.name === n)} />
                  {n}
                </span>
                <div className="m-bar">
                  <i style={{ width: `${(ms / max) * 100}%`, background: infos.find((x) => x.name === n)?.color || (n === "No project" ? "var(--other)" : "var(--work)") }} />
                </div>
              </div>
              <span className="m-num">{fmtDur(ms)} ›</span>
            </button>
          ))}
      </div>
    </div>
  );
}

const SWATCHES = ["#4766d1", "#179c8f", "#c2410c", "#d1528a", "#7a62c2", "#e08a2c", "#5b8a3a", "#6b6d70"];

/** One project: its blocks this week (today and yesterday in detail, older days as totals) and its settings. */
export function ProjectSheet({ name, week, onClose, closing, onRenamed, onEntries }: { name: string; week?: WeekDay[]; onClose: () => void; closing: boolean; onRenamed: (n: string) => void; onEntries: (name: string) => void }) {
  const [info, setInfo] = useState<ProjectInfo | null>(null);
  const [cards, setCards] = useState<{ date: string; card: Card }[] | null>(null);
  const [rename, setRename] = useState(name);
  const [err, setErr] = useState<string | null>(null);
  const load = useCallback(() => {
    md.listProjects()
      .then((l) => setInfo(l.find((p) => p.name === name) ?? { name, color: null, icon: null, logo: null, archived: false }))
      .catch(() => undefined);
  }, [name]);
  useEffect(load, [load]);
  useEffect(() => {
    if (!week) return;
    const dates = week.filter((w) => w.elapsed_ms > 0 && w.date >= sharedFrom()).map((w) => w.date);
    Promise.all(dates.map((d) => md.day(d).then((v) => v.day.cards.filter((c) => c.project === name).map((card) => ({ date: d, card }))).catch(() => [])))
      .then((r) => setCards(r.flat().sort((a, b) => b.card.start - a.card.start)))
      .catch(() => setCards([]));
  }, [week, name]);
  const op = async (o: ProjectOp) => {
    setErr(null);
    try {
      await md.projectOp(o);
      invalidateProjects();
      if (o.op === "rename" && o.newName) onRenamed(o.newName);
      else load();
    } catch (e) {
      setErr(errText(e));
    }
  };
  const today = localDate(new Date());
  const older = (week ?? []).filter((d) => d.date < sharedFrom() && d.elapsed_ms > 0);
  return (
    <Sheet onClose={onClose} closing={closing}>
      <div className="m-rowx" style={{ gap: 10 }}>
        <ProjectMark name={name} info={info} size={28} />
        <div className="m-sheet-title m-grow">{name}</div>
        {info?.archived && <span className="m-tag">Archived</span>}
      </div>
      <button className="m-btn" style={{ marginTop: 12 }} onClick={() => onEntries(name)}>
        Entries this week, to reclassify ›
      </button>
      {week && (
        <>
          <div className="m-group">This week</div>
          {cards === null && <div className="m-empty">Loading...</div>}
          {cards?.map(({ date, card }) => (
            <div className="m-sheet-row" key={card.start}>
              <span className="m-sw" style={{ background: catColor(card.category) }} />
              <span className="m-grow" style={{ minWidth: 0 }}>
                <span className="m-ellip" style={{ display: "block" }}>{cardTitle(card)}</span>
                <span className="m-xs m-muted">
                  {date === today ? "Today" : date === shiftDate(today, -1) ? "Yesterday" : niceDate(date)} · {span(card.start, card.end)}
                </span>
              </span>
              <span className="m-num m-small">{fmtDur(card.end - card.start)}</span>
            </div>
          ))}
          {cards?.length === 0 && <div className="m-small m-muted">No blocks this week.</div>}
          {older.length > 0 && (
            <>
              <p className="m-xs m-muted" style={{ margin: "10px 0 4px" }}>
                Older than {SHARED_DAYS} days: totals only.
              </p>
              {older.map((d) => {
                const ms = d.projects.find((p) => p.name === name)?.ms ?? 0;
                return (
                  <div className="m-sheet-row" key={d.date}>
                    <span className="m-grow">{niceDate(d.date)}</span>
                    <span className="m-num m-small">{ms ? fmtDur(ms) : "none"}</span>
                  </div>
                );
              })}
            </>
          )}
        </>
      )}
      {name !== "No project" && (
        <>
          <div className="m-group">Name</div>
          <div className="m-rowx">
            <input className="m-input m-grow" value={rename} onChange={(e) => setRename(e.target.value)} />
            <button className="m-btn" disabled={!rename.trim() || rename.trim() === name} onClick={() => op({ op: "rename", name, newName: rename.trim() })}>
              Rename
            </button>
          </div>
          <div className="m-group">Color</div>
          <div className="m-rowx m-wrap" style={{ gap: 8 }}>
            {SWATCHES.map((c) => (
              <button key={c} className={`m-swatchbtn ${info?.color === c ? "on" : ""}`} style={{ background: c }} aria-label={`Color ${c}`} onClick={() => op({ op: "color", name, color: c })} />
            ))}
          </div>
          {info?.logo && <p className="m-xs m-muted">This project has a logo, so the color shows only on bars.</p>}
          <div style={{ marginTop: 16 }}>
            <button className="m-btn" onClick={() => op({ op: "archive", name, archived: !info?.archived })}>
              {info?.archived ? "Unarchive" : "Archive"}
            </button>
            <span className="m-xs m-muted" style={{ marginLeft: 8 }}>
              Archived projects leave the fix lists; their time stays.
            </span>
          </div>
        </>
      )}
      {err && <div className="m-err" style={{ marginTop: 8 }}>{err}</div>}
    </Sheet>
  );
}

/** Setup's project list: add, and open one to rename, recolor or archive. */
function ProjectsGroup({ onProject }: { onProject: (name: string) => void }) {
  const [list, setList] = useState<ProjectInfo[]>([]);
  const [name, setName] = useState("");
  const [showArchived, setShowArchived] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const load = () => md.listProjects().then(setList).catch(() => undefined);
  useEffect(() => {
    load();
  }, []);
  const shown = list.filter((p) => showArchived || !p.archived);
  const archived = list.filter((p) => p.archived).length;
  return (
    <>
      <div className="m-group">Projects</div>
      {shown.map((p) => (
        <button className="m-cell m-rowbtn" key={p.name} onClick={() => onProject(p.name)}>
          <span className="m-rowx" style={{ gap: 10 }}>
            <ProjectMark name={p.name} info={p} size={22} />
            {p.name}
            {p.archived && <span className="m-tag">Archived</span>}
          </span>
          <span className="m-muted">›</span>
        </button>
      ))}
      <div className="m-rowx" style={{ marginTop: 8 }}>
        <input className="m-input m-grow" placeholder="New project" value={name} onChange={(e) => setName(e.target.value)} />
        <button
          className="m-btn"
          disabled={!name.trim()}
          onClick={async () => {
            setErr(null);
            try {
              await md.projectOp({ op: "add", name: name.trim() });
              setName("");
              load();
            } catch (e) {
              setErr(errText(e));
            }
          }}
        >
          Add
        </button>
      </div>
      {archived > 0 && (
        <button className="m-btn ghost sm" style={{ marginTop: 6 }} onClick={() => setShowArchived((v) => !v)}>
          {showArchived ? "Hide archived" : `Show ${archived} archived`}
        </button>
      )}
      {err && <div className="m-err">{err}</div>}
    </>
  );
}

function permLabel(s: PermStatus | "unavailable" | "granted" | "unknown") {
  return s === "granted" ? "On" : s === "denied" ? "Denied in Settings" : s === "unavailable" ? "Not available" : "Off";
}

export function Setup({ onProject, onGuide }: { onProject: (name: string) => void; onGuide?: () => void }) {
  const rulesS = useSheet<true>();
  const [st, setSt] = useState<PhoneState | null>(null);
  const [phrase, setPhrase] = useState("");
  const [showPhrase, setShowPhrase] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [msg, setMsg] = useState<string | null>(null);
  const load = useCallback(() => {
    md.phoneState()
      .then(setSt)
      .catch((e) => setErr(errText(e)));
  }, []);
  useEffect(load, [load]);
  const act = async (f: () => Promise<unknown>, ok?: string) => {
    setErr(null);
    try {
      await f();
      if (ok) setMsg(ok);
    } catch (e) {
      setErr(errText(e));
    }
    load();
  };
  if (!st) return <div className="scroller">{err ? <div className="m-err">{err}</div> : <div className="m-empty">Loading...</div>}</div>;
  return (
    <div className="scroller">
      <h1>Setup</h1>
      {!st.paired && (
        <div className="m-nudge">
          <b style={{ color: "var(--fg)" }}>MyDay is best with the Mac app.</b> On its own, this iPhone sees sleep, walks, places and phone time. With the Mac, your whole day.
        </div>
      )}
      <div className="m-group">This iPhone</div>
      <div className="m-cell">
        <div>
          Apple Health
          <div className="d">Sleep, workouts, steps, mindful minutes</div>
        </div>
        {st.health === "granted" ? (
          <span className="m-status ok">On</span>
        ) : (
          <button className="m-btn sm" disabled={st.health === "unavailable"} onClick={() => (st.health === "denied" ? md.openLink("app-settings:") : act(() => md.requestHealth()))}>
            {st.health === "denied" ? "Open Settings" : "Allow"}
          </button>
        )}
      </div>
      {st.health === "granted" && (
        <div className="m-cell wear-cell">
          <WearablesNote healthOn ok="wear-line" note="wear-line" />
        </div>
      )}
      <div className="m-cell">
        <div>
          Location: Always
          <div className="d">Visits only, not a GPS trail</div>
        </div>
        {st.location === "granted" ? (
          <span className="m-status ok">On</span>
        ) : (
          <button className="m-btn sm" disabled={st.location === "unavailable"} onClick={() => (st.location === "denied" ? md.openLink("app-settings:") : act(() => md.requestLocation()))}>
            {st.location === "denied" ? "Open Settings" : "Allow"}
          </button>
        )}
      </div>
      <div className="m-cell">
        <div>
          Screen Time
          <div className="d">Usage by category in 15 min steps</div>
        </div>
        <span className={`m-status ${st.screen_time === "granted" ? "ok" : ""}`}>{st.screen_time === "unavailable" ? "Coming soon" : permLabel(st.screen_time)}</span>
      </div>

      <div className="m-group">Your Mac</div>
      {st.paired ? (
        <>
          <div className="m-cell">
            <div>
              {st.mac_name ?? "Mac"}
              <div className="d">Paired{st.fingerprint ? ` · fingerprint ${st.fingerprint}` : ""}</div>
            </div>
            <span className="m-dot" />
          </div>
          {st.peers
            .filter((p) => p !== st.mac_name)
            .map((p) => (
              <div className="m-cell" key={p}>
                <div>{p}</div>
                <span className="m-status">peer</span>
              </div>
            ))}
        </>
      ) : (
        <>
          <div className="m-cell">
            <div>
              Pair with your Mac
              <div className="d">On the Mac: MyDay, Settings, Devices and sync, Pair an iPhone, then scan the code.</div>
            </div>
            <button
              className="m-btn sm primary"
              onClick={() =>
                act(async () => {
                  const payload = await md.scanPairing();
                  if (payload) await md.pair(payload);
                }, "Paired.")
              }
            >
              Scan code
            </button>
          </div>
          {onGuide && (
            <button className="m-cell m-rowbtn" onClick={onGuide}>
              <div>
                Show me how, step by step
                <div className="d">Where the code is on the Mac, or where to get MyDay for Mac</div>
              </div>
              <span className="m-muted">›</span>
            </button>
          )}
          <div className="m-cell" style={{ gridTemplateColumns: "1fr" }}>
            {showPhrase ? (
              <div>
                <div className="d" style={{ marginBottom: 6 }}>
                  Or type the Mac's recovery phrase
                </div>
                <textarea className="m-input" rows={3} value={phrase} onChange={(e) => setPhrase(e.target.value)} placeholder="twelve words" autoCapitalize="none" autoCorrect="off" spellCheck={false} />
                <button className="m-btn sm" style={{ marginTop: 6 }} disabled={phrase.trim().split(/\s+/).length < 12} onClick={() => act(() => md.pairPhrase(phrase.trim()), "Paired.")}>
                  Pair with phrase
                </button>
              </div>
            ) : (
              <button className="m-btn ghost sm" style={{ justifySelf: "start" }} onClick={() => setShowPhrase(true)}>
                Use a recovery phrase instead
              </button>
            )}
          </div>
        </>
      )}

      <ProjectsGroup onProject={onProject} />
      <button className="m-cell m-rowbtn" onClick={() => rulesS.open(true)}>
        <div>
          Rules and exclusions
          <div className="d">Project rules, play rules, apps never recorded</div>
        </div>
        <span className="m-muted">›</span>
      </button>
      {rulesS.value && <RulesSheet onClose={rulesS.close} closing={rulesS.closing} />}

      <div className="m-group">Sync · with your Mac on the same Wi-Fi, encrypted by MyDay</div>
      <div className="m-cell">
        <div>
          Last sync
          <div className="d">{st.last_sync ? new Date(st.last_sync).toLocaleString("en-GB", { weekday: "short", hour: "2-digit", minute: "2-digit" }) : "Never"}</div>
        </div>
        <button className="m-btn sm" onClick={() => act(() => md.syncNow(), "Syncing now.")}>
          Sync now
        </button>
      </div>
      {msg && <div className="m-small" style={{ color: "var(--live)", marginTop: 8 }}>{msg}</div>}
      {err && <div className="m-err" style={{ marginTop: 8 }}>{err}</div>}

      <PhoneTelemetry />
      <p className="m-xs m-faint" style={{ marginTop: 18 }}>Device {st.device_id}</p>
    </div>
  );
}

type CondField = "domain" | "title" | "account" | "project" | "app";
const COND_FIELDS: [CondField, string, string][] = [
  ["domain", "Site", "github.com"],
  ["title", "Title contains", "standup"],
  ["account", "Account", "Slack workspace or Chrome profile"],
  ["project", "Folder", "/Users/you/code/acme"],
  ["app", "App id", "com.tinyspeck.slackmacgap"],
];

/** One condition for a new rule: a field and its value. */
function CondInput({ field, setField, value, setValue }: { field: CondField; setField: (f: CondField) => void; value: string; setValue: (v: string) => void }) {
  return (
    <div className="m-rowx" style={{ gap: 6 }}>
      <select className="m-input" value={field} onChange={(e) => setField(e.target.value as CondField)}>
        {COND_FIELDS.map(([f, l]) => (
          <option key={f} value={f}>
            {l}
          </option>
        ))}
      </select>
      <input className="m-input m-grow" placeholder={COND_FIELDS.find((c) => c[0] === field)![2]} value={value} onChange={(e) => setValue(e.target.value)} autoCapitalize="none" autoCorrect="off" spellCheck={false} />
    </div>
  );
}

function whenText(w: { app?: string | null; domain?: string | null; account?: string | null; project?: string | null; title?: string | null }) {
  return [w.domain, w.title && `"${w.title}"`, w.account && `account ${w.account}`, w.project && `folder ${w.project.replace(/^\/Users\/[^/]+/, "~")}`, w.app].filter(Boolean).join(" · ");
}

/** The Mac's rules and exclusions, edited from the phone: each change is sent to the Mac. */
export function RulesSheet({ onClose, closing }: { onClose: () => void; closing: boolean }) {
  const [v, setV] = useState<RulesView | null>(null);
  const [msg, setMsg] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [cats, setCats] = useState<CategoryDef[]>([]);
  const [pField, setPField] = useState<CondField>("domain");
  const [pValue, setPValue] = useState("");
  const [pProject, setPProject] = useState("");
  const [yField, setYField] = useState<CondField>("domain");
  const [yValue, setYValue] = useState("");
  const load = useCallback(() => {
    md.rulesView().then(setV).catch((e) => setErr(errText(e)));
  }, []);
  useEffect(() => {
    load();
    md.listCategories().then(setCats).catch(() => undefined);
  }, [load]);
  const send = async (o: RemoteOp, text: string) => {
    setErr(null);
    try {
      await md.remoteOp(o);
      setMsg(`Sent to your Mac: ${text}. It shows here once the Mac has applied it.`);
      window.setTimeout(load, 10_000);
      window.setTimeout(load, 40_000);
    } catch (e) {
      setErr(errText(e));
    }
  };
  const waiting = v && !v.category_rules && !v.project_rules && !v.play_rules && !v.excluded;
  const projects = (v?.projects ?? []).filter((p) => !p.archived);
  return (
    <Sheet onClose={onClose} closing={closing}>
      <div className="m-sheet-title">Rules and exclusions</div>
      <p className="m-small m-muted" style={{ margin: "4px 0 0" }}>
        These live on your Mac. Changes made here are sent to it and apply on every device.
      </p>
      {!v && !err && <div className="m-empty">Loading...</div>}
      {waiting && (
        <div className="m-nudge">
          <b style={{ color: "var(--fg)" }}>Waiting for your Mac.</b> Its rules appear here after the first sync. Pair in Setup, then pull to refresh on Today.
        </div>
      )}
      {msg && <div className="m-small" style={{ color: "var(--live)", marginTop: 10 }}>{msg}</div>}
      {err && <div className="m-err" style={{ marginTop: 10 }}>{err}</div>}
      {v && !waiting && (
        <>
          <div className="m-group">Category rules</div>
          {(v.category_rules ?? []).length === 0 && <div className="m-small m-muted">None yet. Make one from a block or a breakdown with "Make this a rule".</div>}
          {(v.category_rules ?? []).map((r) => (
            <div className="m-sheet-row" key={r.id}>
              <span className="m-sw" style={{ background: catColor(r.category, cats) }} />
              <span className="m-grow" style={{ minWidth: 0 }}>
                <span className="m-ellip" style={{ display: "block" }}>{r.label || whenText(r.when)}</span>
                <span className="m-xs m-muted">
                  {catName(r.category, cats)}
                  {r.project ? ` · ${r.project}` : ""}
                </span>
              </span>
              <button className="m-btn sm danger" onClick={() => send({ op: "category_rule_remove", data: { id: r.id } }, `remove the rule ${r.label}`)}>
                Remove
              </button>
            </div>
          ))}

          <div className="m-group">Project rules</div>
          {(v.project_rules ?? []).map((r) => (
            <div className="m-sheet-row" key={r.id}>
              <ProjectMark name={r.client} info={v.projects?.find((p) => p.name === r.client)} size={18} />
              <span className="m-grow" style={{ minWidth: 0 }}>
                <span className="m-ellip" style={{ display: "block" }}>{r.label || whenText(r)}</span>
                <span className="m-xs m-muted">→ {r.client}</span>
              </span>
              <button className="m-btn sm danger" onClick={() => send({ op: "project_rule_remove", data: { id: r.id } }, `remove the rule ${r.label}`)}>
                Remove
              </button>
            </div>
          ))}
          <div className="m-card" style={{ marginTop: 8, display: "grid", gap: 8 }}>
            <span className="m-small">New project rule: time matching</span>
            <CondInput field={pField} setField={setPField} value={pValue} setValue={setPValue} />
            <div className="m-rowx" style={{ gap: 6 }}>
              <span className="m-small">goes to</span>
              <input className="m-input m-grow" list="m-rule-projects" placeholder="Project" value={pProject} onChange={(e) => setPProject(e.target.value)} />
              <datalist id="m-rule-projects">
                {projects.map((p) => (
                  <option key={p.name} value={p.name} />
                ))}
              </datalist>
              <button
                className="m-btn primary"
                disabled={!pValue.trim() || !pProject.trim()}
                onClick={() => {
                  const label = pField === "project" ? `Folder ${pValue.trim()}` : pValue.trim();
                  send({ op: "project_rule_add", data: { project: pProject.trim(), when: { [pField]: pValue.trim() }, label } }, `${label} goes to ${pProject.trim()}`);
                  setPValue("");
                }}
              >
                Add
              </button>
            </div>
          </div>

          <div className="m-group">Counts as play</div>
          {(v.play_rules ?? []).map((r) => (
            <div className="m-sheet-row" key={r.id}>
              <span className="m-sw" style={{ background: "var(--play)" }} />
              <span className="m-grow m-ellip">{r.label || whenText(r)}</span>
              <button className="m-btn sm danger" onClick={() => send({ op: "play_remove", data: { id: r.id } }, `${r.label} no longer counts as play`)}>
                Remove
              </button>
            </div>
          ))}
          <div className="m-card" style={{ marginTop: 8, display: "grid", gap: 8 }}>
            <span className="m-small">New play rule: time matching</span>
            <CondInput field={yField} setField={setYField} value={yValue} setValue={setYValue} />
            <div className="m-rowx" style={{ justifyContent: "flex-end" }}>
              <button
                className="m-btn primary"
                disabled={!yValue.trim()}
                onClick={() => {
                  send({ op: "play_add", data: { when: { [yField]: yValue.trim() }, label: yValue.trim() } }, `${yValue.trim()} counts as play`);
                  setYValue("");
                }}
              >
                Add
              </button>
            </div>
          </div>

          <div className="m-group">Time no rule matches</div>
          <div className="m-rowx" style={{ gap: 6 }}>
            <select
              className="m-input m-grow"
              value={v.default_project ?? ""}
              onChange={(e) => {
                const name = e.target.value || null;
                setV({ ...v, default_project: name });
                send({ op: "default_project", data: { name } }, name ? `unmatched work goes to ${name}` : "unmatched work stays without a project");
              }}
            >
              <option value="">Leave it without a project</option>
              {projects.map((p) => (
                <option key={p.name} value={p.name}>
                  Goes to {p.name}
                </option>
              ))}
            </select>
          </div>

          <div className="m-group">Never recorded</div>
          {(v.excluded ?? []).length === 0 && <div className="m-small m-muted">Every app and website is recorded. Stop one from a breakdown's ··· menu.</div>}
          {(v.excluded ?? []).map((x) => (
            <div className="m-sheet-row" key={x.bundle_id}>
              <span className="m-grow">
                {x.name}
                <span className="m-xs m-muted" style={{ display: "block" }}>{x.bundle_id.startsWith("site:") ? "Website" : x.bundle_id}</span>
              </span>
              <button className="m-btn sm" onClick={() => send({ op: "exclude", data: { bundle_id: x.bundle_id, name: x.name, excluded: false } }, `record ${x.name} again`)}>
                Record again
              </button>
            </div>
          ))}
        </>
      )}
    </Sheet>
  );
}
