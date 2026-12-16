/**
 * Option A, "Journal": the day told as a short story. A sticky header with Day / Week / Month and
 * the date stepper; a hero with the headline sentence and the category tiles; one calm band for the
 * whole day that expands into every lane; then what you did, morning to night, with a rail beside it.
 */
import { isWindows } from "../../platform";
import "@fontsource/bricolage-grotesque/latin-500.css";
import "@fontsource/bricolage-grotesque/latin-600.css";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { inTauri } from "../../api";
import { SidePanel, type PanelTarget } from "../panel/SidePanel";
import { SupportAsk } from "../Privacy";
import { ShareAsk } from "../share/ShareAsk";
import { ShareButton } from "../share/ShareButton";
import { quickCheckDue, QuickCheckDeck, QuickCheckModal } from "../QuickCheck";
import { placeOf, SettingsPage, type Place } from "../settings/SettingsPage";
import { BackfillNote, EstimatedTag, useBackfill } from "../Backfill";
import { ClaudeBanner } from "./ClaudeBanner";
import { TvBanner } from "./TvBanner";
import { RulesWalkCard } from "./RulesWalk";
import { PermsChip } from "./PermsChip";
import { Week } from "../Week";
import { AppIcon, catColor, catName, localDate, MydayMark, niceDate, parseDate, ProjectMark, SiteAvatar, shiftDate, useAppIcons } from "../ui";
import { md, type DayView, type QuickCheckView, type Segment } from "../api";
import { Month } from "./Month";
import "./home.css";
import { Moon, Night, tone, WinCard, type CardItem } from "./DayParts";
import { DeviceMark } from "./DeviceMark";
import {
  attentionAll,
  ChipIcon,
  clock,
  cleanLabel,
  dur,
  MIN,
  moveSpans,
  people,
  sleepSpan,
  nights,
  smooth,
  sourceChips,
  statusPills,
  total,
  useHome,
  useSort,
  type Run,
  type Thing,
} from "./shared";

type View = "day" | "calendar" | "settings" | "check";
/** Views an older build may have left in sessionStorage: the gear menu's pages, now in Settings. */
// Preview only: ?top=1 keeps the first top bar (day on the left, Dome in the middle).
// ?top=2 keeps the second (logo left, day pill first on the right, chips). The default is v3: tabs, a divider, then Devices and the day.
const TOP_Q = new URLSearchParams(location.search).get("top");
const TOP_V1 = TOP_Q === "1";
// ?top=3 keeps the third (tabs, divider, Devices, day on the right). The default is v4: logo, day and Devices on
// the left; Settings, Calendar and to check as underlined tabs on the right (Ayadi, Dec 10).
const TOP_V = TOP_Q === "1" || TOP_Q === "2" || TOP_Q === "3" ? TOP_Q : "4";
const TOP_POPUP = TOP_V !== "4";

const OLD_VIEWS: Record<string, string> ={ rules: "rules", sources: "sources", privacy: "claude" };

function shiftMonth(date: string, n: number) {
  const d = parseDate(date);
  return localDate(new Date(d.getFullYear(), d.getMonth() + n, 1));
}
function mondayOf(date: string) {
  const d = parseDate(date);
  return shiftDate(date, -((d.getDay() + 6) % 7));
}

/** macOS menu bar style: "Wed 9. Dec" (Ayadi, 9 Dec). */
function macDay(date: string): string {
  const d = parseDate(date);
  const y = d.getFullYear() === new Date().getFullYear() ? "" : ` ${d.getFullYear()}`;
  return `${d.toLocaleDateString("en-GB", { weekday: "short" })} ${d.getDate()}. ${d.toLocaleDateString("en-GB", { month: "short" })}${y}`;
}

export default function HomeA() {
  // Dark by default in the Day window too, so the quick check and Settings match the home instead of
  // following the Mac's appearance (Ayadi, Dec 10). Only the preview's ?theme=light keeps light.
  useEffect(() => {
    if (document.documentElement.dataset.theme !== "light") document.documentElement.dataset.theme = "dark";
  }, []);
  const [tab, setTab]= useState<View>(() => {
    try {
      const t = sessionStorage.getItem("hx-tab") ?? "day";
      if (t in OLD_VIEWS) return "settings";
      // Week and Month are one Calendar page since 9 Dec.
      return t === "week" || t === "month" || t === "calendar" ? "calendar" : t === "settings" ? "settings" : t === "check" && !TOP_POPUP ? "check" : "day";
    } catch {
      return "day";
    }
  });
  /** Where Settings should land: a section, and a project or Find my projects. */
  const [place, setPlace] = useState<Place | null>(null);
  const openSettings = (where = "general") => {
    setPlace(placeOf(where));
    setTab("settings");
  };
  useEffect(() => {
    md.telemetryBump(`screen.${tab}`);
  }, [tab]);
  // ⌘, opens Settings, like any Mac app.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key === ",") {
        e.preventDefault();
        openSettings("general");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  // "#day/view/<tab>" (from What's new, the menu bar or ⌘,) opens that view, then the hash goes back
  // to the day. "settings/<place>" lands on a section of Settings; "privacy" and "sources" are the
  // old pages, now sections of Settings.
  /** "#day/view/check" (the glance's "Open in MyDay"): today, with the Quick check deck open. */
  const [checkAsked, setCheckAsked] = useState(0);
  useEffect(() => {
    const on = () => {
      // A breakdown link from the menu bar (see DayHome) needs the Day tab.
      if (/^#day\/\d{4}-\d{2}-\d{2}\/(app|site|project|category)\//.test(location.hash)) setTab("day");
      const m = location.hash.match(/^#day\/view\/(month|week|calendar|settings|privacy|sources|check)(?:\/(.+))?$/);
      if (!m) return;
      if (m[1] === "check") {
        setTab("day");
        setCheckAsked((n) => n + 1);
      } else if (m[1] === "month" || m[1] === "week" || m[1] === "calendar") setTab("calendar");
      else openSettings(m[1] === "settings" ? (m[2] ?? "general") : m[1]);
      history.replaceState(null, "", "#day");
    };
    on();
    window.addEventListener("hashchange", on);
    return () => window.removeEventListener("hashchange", on);
  }, []);
  useEffect(() => {
    try {
      sessionStorage.setItem("hx-tab", tab);
    } catch {
      /* ignore */
    }
    window.scrollTo({ top: 0 });
  }, [tab]);
  const stepper = useMemo(() => (d: string, dir: -1 | 1) => shiftDate(d, dir), []);
  const home = useHome(stepper, tab === "day");
  // Once the last 4 weeks are in (and found something), point at Calendar, once, 3 s after it's ready.
  const bf = useBackfill();
  const bfDays = bf?.state === "done" ? bf.counts?.windows_written ?? 0 : 0;
  const [coach, setCoach] = useState(false);
  const monthBtn = useRef<HTMLButtonElement | null>(null);
  const [coachX, setCoachX] = useState<number | null>(null);
  useEffect(() => {
    if (bfDays <= 0) return;
    let alive = true;
    let t = 0;
    md.getSetting("month_coach_seen")
      .catch(() => null)
      .then((v) => {
        if (alive && v !== "1") t = window.setTimeout(() => alive && setCoach(true), 3000);
      });
    return () => {
      alive = false;
      window.clearTimeout(t);
    };
  }, [bfDays]);
  useEffect(() => {
    const b = monthBtn.current;
    if (coach && b) setCoachX(b.offsetLeft + b.offsetWidth / 2);
  }, [coach]);
  const doneCoach = () => {
    setCoach(false);
    md.setSetting("month_coach_seen", "1").catch(() => undefined);
  };
  const { view, cur, today, go, reload } = home;
  const [panel, setPanel] = useState<PanelTarget | null>(null);
  const [quick, setQuickRaw] = useState<{ initial: QuickCheckView | null; n: number } | null>(null);
  // To check is a page of its own, a tab like Calendar and Settings, not a popup (Ayadi, Dec 10). ?top=1..3 keep the popup.
  const setQuick = (q: { initial: QuickCheckView | null } | null) => {
    setQuickRaw((old) => (q ? { initial: q.initial, n: (old?.n ?? 0) + 1 } : null));
    if (q && !TOP_POPUP) setTab("check");
  };
  useEffect(() => {
    if (!checkAsked) return;
    go(null);
    setQuick({ initial: null });
  }, [checkAsked]);
  useEffect(() => {
    let alive = true;
    quickCheckDue()
      .then((v) => alive && v && setQuick({ initial: v }))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, []);

  const label = cur === today ? "Today" : cur === shiftDate(today, -1) ? "Yesterday" : macDay(cur);
  const atEnd = cur >= today;
  // The Calendar page steps its week and its month on their own; both start at the day you were on.
  const [calWeek, setCalWeek] = useState(cur);
  const [calMonth, setCalMonth] = useState(cur);
  const openCalendar = () => {
    setCalWeek(cur);
    setCalMonth(cur);
    setTab("calendar");
    if (coach) doneCoach();
  };
  const openDay = (d: string) => {
    go(d === today ? null : d);
    setTab("day");
  };

  return (
    <div className="hx hx-a m">
      <header className={`hxa-top${inTauri ? " app" : ""}`} data-tauri-drag-region>
        <div className={`hxa-top-in${TOP_V1 ? "" : ` v2 v${TOP_V}`}`} data-tauri-drag-region>
          {/* Top bar v2 (Ayadi, Dec 10): logo far left, the day as a pill with the other buttons on the right. ?top=1 shows v1. */}
          {!TOP_V1 && (
            <button className="hxa-dome hxa-dome-left" onClick={() => (setTab("day"), go(null))} title="Today (T)" aria-label="MyDay, today">
              <MydayMark size={30} />
              {(TOP_V === "3" || TOP_V === "4") && <span className="hxa-word">MyDay</span>}
            </button>
          )}
          {TOP_V1 && (
          <div className="hxa-left">
            {tab !== "settings" && (
              // Both arrows on the left of the day: ← earlier, → later (Ayadi, 9 Dec).
              <div className="hxa-picker">
                <span className="hxa-step">
                  <button className="hxa-arrow" onClick={() => go(stepper(cur, -1))} disabled={tab !== "day"} aria-label="Earlier" title="Earlier (Left arrow)">
                    ←
                  </button>
                  <button className="hxa-arrow" onClick={() => go(stepper(cur, 1) > today ? null : stepper(cur, 1))} disabled={atEnd || tab !== "day"} aria-label="Later" title="Later (Right arrow)">
                    →
                  </button>
                </span>
                <button className="hxa-when" onClick={() => (tab === "day" ? go(null) : setTab("day"))} title={tab === "day" ? "Back to today (T)" : "Back to the day"}>
                  <b>{label}</b>
                </button>
              </div>
            )}
          </div>
          )}

          {/* The Dome in the middle takes you to today (Ayadi, 9 Dec). */}
          {TOP_V1 && (
          <button className="hxa-dome" onClick={() => (setTab("day"), go(null))} title="Today (T)" aria-label="MyDay, today">
            <MydayMark size={30} />
          </button>
          )}

          {/* Empty space in the bar drags the window: Tauri only drags from an element that carries the attribute itself. */}
          <div className="hxa-actions" data-tauri-drag-region>
            {/* v4: the same bar on every tab; the arrows take you back to the day (Ayadi, Dec 10). */}
            {!TOP_V1 && (TOP_V === "4" || tab !== "settings") && (
              <span className="hxa-daypill" data-tauri-drag-region>
                <button onClick={() => (setTab("day"), go(stepper(cur, -1)))} disabled={TOP_V !== "4" && tab !== "day"} aria-label="Earlier" title="Earlier (Left arrow)">
                  ←
                </button>
                <button className="hxa-daypill-when" onClick={() => (tab === "day" ? go(null) : setTab("day"))} title={tab === "day" ? "Back to today (T)" : "Back to the day"}>
                  {label}
                </button>
                <button onClick={() => (setTab("day"), go(stepper(cur, 1) > today ? null : stepper(cur, 1)))} disabled={atEnd || (TOP_V !== "4" && tab !== "day")} aria-label="Later" title="Later (Right arrow)">
                  →
                </button>
              </span>
            )}
            {view && view.unsure_blocks > 0 && (
              <button className={`hxa-chip ask${(TOP_POPUP ? quick : tab === "check") ? " on" : ""}`} onClick={() => (tab === "check" ? setTab("day") : setQuick({ initial: null }))} title="Answer what MyDay was unsure about">
                <i /> {view.unsure_blocks} to check
              </button>
            )}
            {/* v3: tabs, then this divider, then Devices and the day (Ayadi, Dec 10). */}
            {(TOP_V === "3" || TOP_V === "4") && <span className="hxa-vdiv" aria-hidden="true" />}
            <span className="hxa-o-perms">
              <PermsChip onOpen={() => openSettings("permissions")} />
            </span>
            {/* The devices and how fresh each one is, in a menu of their own (Ayadi, Dec 10). */}
            {view && (
              <span className="hxa-o-dev">
                <DevicesMenu view={view} reload={reload} />
              </span>
            )}
            {/* Share is back: the story picker for the day on screen (it went missing with the Journal home). */}
            {tab === "day" && <ShareButton date={cur} platform="mac" className="hxa-chip hxa-share" label="Share" />}
            {/* Week and Month live together on one Calendar page (Ayadi, 9 Dec). */}
            <span className="hxa-calwrap">
              <button
                ref={monthBtn}
                className={`hxa-chip hxa-cal${tab === "calendar" ? " on" : ""}${coach ? " coached" : ""}`}
                onClick={() => (tab === "calendar" ? setTab("day") : openCalendar())}
                title="Week and Month"
              >
                Calendar
              </button>
              {coach && coachX != null && (
              <div
                className="hxa-coach"
                role="dialog"
                aria-label="Your last 4 weeks are in"
                style={{ left: coachX - 230, ["--arrow" as string]: "230px" }}
                onClick={openCalendar}
              >
                <button
                  className="hxa-coach-x"
                  aria-label="Dismiss"
                  onClick={(e) => {
                    e.stopPropagation();
                    doneCoach();
                  }}
                >
                  ×
                </button>
                <b>You've been busy 😉</b>
                <span>We also have your last 28 days analyzed. Open Calendar to see them.</span>
              </div>
            )}
            </span>
            <button className={`hxa-chip hxa-settings${tab === "settings" ? " on" : ""}`} onClick={() => (tab === "settings" ? setTab("day") : openSettings(place?.section ?? "general"))} title="Settings (⌘,)">
              Settings
            </button>
          </div>


        </div>
      </header>

      <main className="hxa-main">
        {tab === "day" && <DayHome home={home} panel={panel} setPanel={setPanel} />}
        {tab === "calendar" && (
          <section className="hxa-calpage">
            <div className="hxa-calnote">
              <BackfillNote />
            </div>
            <div className="hxa-calcol">
              <CalHead
                title={weekTitle(calWeek, today)}
                onPrev={() => setCalWeek(shiftDate(calWeek, -7))}
                onNext={() => setCalWeek(shiftDate(calWeek, 7))}
                atEnd={shiftDate(mondayOf(calWeek), 7) > today}
                onToday={() => setCalWeek(today)}
              />
              <div className="hxa-sheet-body">
                <Week date={calWeek} onOpenDay={openDay} bare />
              </div>
            </div>
            <div className="hxa-calcol">
              <CalHead
                title={monthTitle(calMonth)}
                onPrev={() => setCalMonth(shiftMonth(calMonth, -1))}
                onNext={() => setCalMonth(shiftMonth(calMonth, 1))}
                atEnd={shiftMonth(calMonth, 1) > today}
                onToday={() => setCalMonth(today)}
              />
              <Month date={calMonth} onOpenDay={openDay} bare />
            </div>
          </section>
        )}
        {tab === "check" && (
          <section className="hxa-checkpage">
            {view ? (
              <QuickCheckDeck key={quick?.n ?? 0} cats={view.categories} projects={view.projects} initial={quick?.initial ?? null} onChanged={reload} onClose={() => setTab("day")} />
            ) : (
              <div className="m-empty">Loading...</div>
            )}
          </section>
        )}
        {tab === "settings" && <SettingsPage place={place} unsure={view?.unsure_blocks} onQuickCheck={() => setQuick({ initial: null })} />}
      </main>

      {TOP_POPUP && quick && view && <QuickCheckModal cats={view.categories} projects={view.projects} initial={quick.initial} onChanged={reload} onClose={() => setQuick(null)} />}
    </div>
  );
}

function weekTitle(date: string, today: string) {
  const m = mondayOf(date);
  if (m === mondayOf(today)) return "This week";
  if (m === mondayOf(shiftDate(today, -7))) return "Last week";
  const st = parseDate(m);
  const e = parseDate(shiftDate(m, 6));
  return `${st.getDate()}${st.getMonth() === e.getMonth() ? "" : ` ${st.toLocaleDateString("en-GB", { month: "short" })}`} to ${e.getDate()} ${e.toLocaleDateString("en-GB", { month: "short" })}`;
}

function monthTitle(date: string) {
  const d = parseDate(date);
  return d.toLocaleDateString("en-GB", { month: "long", year: d.getFullYear() === new Date().getFullYear() ? undefined : "numeric" });
}

/** A half of the Calendar page: its title between its own arrows. */
function CalHead({ title, onPrev, onNext, atEnd, onToday }: { title: string; onPrev: () => void; onNext: () => void; atEnd: boolean; onToday: () => void }) {
  return (
    <div className="hxa-calhead">
      <button className="hxa-arrow" onClick={onPrev} aria-label="Earlier">
        ←
      </button>
      <button className="hxa-when" onClick={onToday} title="Back to now">
        <b>{title}</b>
      </button>
      <button className="hxa-arrow" onClick={onNext} disabled={atEnd} aria-label="Later">
        →
      </button>
    </div>
  );
}

/** "Devices" in the header: each device with when it last synced, and a click syncs it. */
function DevicesMenu({ view, reload }: { view: DayView; reload: () => Promise<DayView | null> }) {
  const sort = useSort(view, reload);
  const [open, setOpen] = useState(false);
  const wrap = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => !wrap.current?.contains(e.target as Node) && setOpen(false);
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    document.addEventListener("mousedown", away);
    document.addEventListener("keydown", esc);
    return () => {
      document.removeEventListener("mousedown", away);
      document.removeEventListener("keydown", esc);
    };
  }, [open]);
  const chips = sourceChips(view, Date.now());
  const pills = statusPills(view);
  const warn = chips.some((c) => c.warn && !sort.notes[c.kind]) || pills.some((p) => p.warn);
  return (
    <span className="hxa-calwrap" ref={wrap}>
      <button className={`hxa-chip hxj-devbtn${open ? " on" : ""}`} onClick={() => setOpen((v) => !v)} aria-expanded={open} aria-haspopup="menu" title="Your devices and when each one last synced">
        <i className={warn ? "warn" : ""} />
        Devices
      </button>
      {open && (
        <div className="hxj-devmenu" role="menu">
          {chips.length === 0 && <p className="hxj-devnone">Nothing left to sync for this day.</p>}
          {chips.map((c) => {
            // Each row speaks on itself: a click on the Phone says "Syncing…" there, not on Computer.
            const note = sort.notes[c.kind];
            const [name, ...rest] = c.text.split(" · ");
            const status = note ?? rest.join(" · ");
            return (
              <button key={c.kind} type="button" role="menuitem" className={`hxj-devrow${c.warn && !note ? " warn" : ""}${sort.busy(c.kind) ? " busy" : ""}`} title={c.why} onClick={() => sort.run(c.kind)}>
                <span className="ico">
                  <ChipIcon kind={c.kind} />
                </span>
                <span className="n">
                  <b>{name}</b>
                  <small>{status}</small>
                </span>
                <i className="dot" />
              </button>
            );
          })}
          {pills.map((p) => (
            <p key={p.text} className={`hxj-devnote${p.warn ? " warn" : ""}`} title={p.why}>
              {p.text}
            </p>
          ))}
          <EstimatedTag ms={view.estimated_ms} />
          {chips.length > 0 && <p className="hxj-devhint">Click a device to sync it now.</p>}
        </div>
      )}
    </span>
  );
}

function DayHome({ home, panel, setPanel }: { home: ReturnType<typeof useHome>; panel: PanelTarget | null; setPanel: (p: PanelTarget | null) => void }) {
  // Whether a TV is added: screen-free time then gets a nudge to add one (null until known).
  const [hasTv, setHasTv] = useState<boolean | null>(null);
  useEffect(() => {
    md.tvStatus()
      .then((r) => setHasTv(r.tvs.length > 0))
      .catch(() => setHasTv(null));
  }, []);
  const { view, entries, err, now, reload } = home;
  const [bd, setBd] = useState<PanelTarget | null>(null);
  const icons = useAppIcons(view?.day.cards.flatMap((c) => c.top.slice(0, 4).map((t) => t.bundle_id)).concat(entries.map((e) => e.bundle_id)) ?? []);
  // The workouts go in too, so one away from every device shows as Move instead of Away.
  const runs = useMemo(() => (view ? smooth(view.day.ribbon, view.day.start, Math.min(view.day.end, view.day.start + view.day.elapsed_ms), 10, moveSpans(view.day.lanes)) : []), [view]);
  const things = useMemo(() => attentionAll(entries, view), [entries, view]);
  // "#day/<date>/<app|site|project|category>/<value>[/<days>]": a row clicked in the menu bar's
  // breakdown opens here, in the side panel (Ayadi, Dec 7: nothing in the glance's sub-window was
  // clickable). Read once the day it names has loaded; the hash then goes back to the day.
  // "#day/<date>/block/<HHMM-HHMM>" opens that stretch the way a click on the band does (the
  // session card when one starts there); "#day/<date>/add/<HHMM-HHMM>" opens Add time on it.
  useEffect(() => {
    const open = () => {
      const m = location.hash.match(/^#day\/(\d{4}-\d{2}-\d{2})\/(app|site|project|category|block|add)\/([^/]+)(?:\/(\d{1,2}))?$/);
      if (!m || !view || m[1] !== view.date) return;
      const span = m[3].match(/^(\d{2})(\d{2})-(\d{2})(\d{2})$/);
      if (m[2] === "block" || m[2] === "add") {
        if (!span) return;
        const at = (h: string, mm: string) => view.day.start + (Number(h) * 60 + Number(mm)) * 60_000;
        const start = at(span[1], span[2]);
        const end = at(span[3], span[4]);
        const card = m[2] === "block" ? view.day.cards.find((c) => c.start === start && c.kind !== "off" && c.kind !== "break") : undefined;
        setBd(null);
        // The band's own piece when one matches, as a click on it would give.
        const seg = view.day.ribbon.find((x) => x.start === start && x.end === end);
        setPanel(card ? { start: card.start, end: card.end, card } : seg ? { start, end, lane: "ribbon", seg, add: seg.category === "untracked" } : { start, end, add: m[2] === "add" });
        history.replaceState(null, "", view.is_today ? "#day" : `#day/${view.date}`);
        return;
      }
      let value = "";
      try {
        value = decodeURIComponent(m[3]);
      } catch {
        return;
      }
      const days = Math.max(1, Number(m[4] ?? 1));
      const dd = view.day;
      const end = days > 1 ? dd.start + days * 864e5 : dd.end;
      const label = days > 1 ? `${days} days from ${niceDate(view.date)}` : view.is_today ? "today" : niceDate(view.date);
      const kind = m[2];
      const filter = kind === "app" ? { app: value } : kind === "site" ? { domain: value } : kind === "project" ? (value === "No project" ? { project: value, category: "work" } : { project: value }) : { category: value };
      const title = kind === "category" ? catName(value, view.categories) : value;
      setPanel(null);
      setBd({ title, filter, start: dd.start, end, rangeLabel: label, ...(kind === "category" ? { color: catColor(value, view.categories) } : {}) });
      history.replaceState(null, "", view.is_today ? "#day" : `#day/${view.date}`);
    };
    open();
    window.addEventListener("hashchange", open);
    return () => window.removeEventListener("hashchange", open);
  }, [view?.date, !!view]);

  if (err && !view) return <div className="hx-msg">Could not load the day: {err}</div>;
  if (!view) return <div className="hx-msg">Opening your day…</div>;

  const d = view.day;
  const cats = view.categories;
  const ppl = people(view);
  const sl = sleepSpan(view);
  const range = view.is_today ? "today" : niceDate(view.date);
  const openCat = (key: string) => setBd({ title: catName(key, cats), color: catColor(key, cats), filter: { category: key }, start: d.start, end: d.end, rangeLabel: range });
  // A timeline block opens its own time. (The category cards above open the whole day.)
  const openBlock = (key: string, start: number, end: number) => setBd({ title: catName(key, cats), color: catColor(key, cats), start, end });
  const openThing = (t: Thing) => !t.tv && setBd({ title: t.name, filter: t.domain ? { domain: t.domain } : { app: t.bundle! }, start: d.start, end: d.end, rangeLabel: range });
  const openProject = (name: string) => setBd({ title: name, filter: name === "No project" ? { project: name, category: "work" } : { project: name }, start: d.start, end: d.end, rangeLabel: range });

  const apps = things.filter((t) => !t.domain);
  const sites = things.filter((t) => !!t.domain);
  const laneMs = (id: string) => d.lanes.find((l) => l.id === id)?.segments.reduce((a, s) => a + (s.end - s.start), 0) ?? 0;
  // One row per lane: a reinstall or a new build can leave the same Mac or iPhone in the device
  // list twice (a bare "mac" beside "Ayadi's MBP"), and both rows would show the whole lane.
  const oneOf = (kind: string) => {
    const all = view.devices.filter((dv) => (kind === "iphone" ? dv.kind === "iphone" : dv.kind !== "iphone" && dv.kind !== "tv"));
    const named = all.filter((dv) => dv.name.trim().toLowerCase() !== dv.kind.toLowerCase());
    const pool = named.length ? named : all;
    // This Mac has no last_seen of its own; otherwise the one heard from last.
    return pool.find((dv) => dv.last_seen == null) ?? [...pool].sort((a, b) => (b.last_seen ?? 0) - (a.last_seen ?? 0))[0];
  };
  const devItems: CardItem[] = [
    ...(["mac", "iphone"] as const).flatMap((kind) => {
      const dv = oneOf(kind);
      if (!dv) return [];
      const phone = kind === "iphone";
      const ms = laneMs(kind);
      return [{ key: kind, name: dv.name, sub: dv.last_seen ? `seen ${clock(dv.last_seen)}` : isWindows ? "this PC" : "this Mac", ms, color: "var(--work)", mark: (z: number) => <DeviceMark kind={phone ? "phone" : "mac"} size={z} /> }];
    }),
    ...(laneMs("tv") >= MIN ? [{ key: "tv", name: "TV", sub: "from the TV's history", ms: laneMs("tv"), color: "var(--play)", mark: (z: number) => <DeviceMark kind="tv" size={z} /> }] : []),
  ].sort((a, b) => b.ms - a.ms);
  const thingItem = (t: Thing): CardItem => ({
    key: t.key,
    name: t.name,
    sub: catName(t.category, cats),
    ms: t.ms,
    color: tone(t.category, catColor(t.category, cats)),
    mark: (z: number) => (t.domain ? <SiteAvatar domain={t.domain} size={z} /> : <AppIcon bundle={t.bundle!} name={t.name} icons={icons} size={z} />),
    onOpen: t.tv ? undefined : () => openThing(t),
  });
  const workMs = total(view, "work");
  const playThings = things.filter((t) => t.category === "play").slice(0, 4);
  const elseMs = total(view, "other") + total(view, "untracked") + total(view, "unsorted");

  return (
    <>
      {d.elapsed_ms === 0 ? (
        <p className="hxa-empty">This day has not started yet.</p>
      ) : (
        <Band
          view={view}
          runs={runs}
          now={view.is_today ? now : null}
          onCat={(c, start, end) => openBlock(c, start, end)}
          onSeg={(lane, seg) => setPanel({ start: seg.start, end: seg.end, title: lane === "ribbon" ? undefined : cleanLabel(seg.label), add: seg.category === "untracked", lane, seg })}
        />
      )}

      {/* The bento: one row, Work wider for its projects (Ayadi, Dec 10: "do better at the spacing"). */}
      <div className="hxj-bento">
        <button className="hxj-tile wide work" style={{ ["--c" as string]: "var(--work)" }} onClick={() => openCat("work")}>
          <span className="k">Work</span>
          <span className="big">{dur(workMs)}</span>
          <span className="foot">
            {d.projects.slice(0, 3).map((p) => (
              <span
                key={p.key}
                className="chip"
                role="button"
                tabIndex={0}
                title={`${p.name}, ${dur(p.ms)}`}
                onClick={(e) => {
                  e.stopPropagation();
                  openProject(p.name);
                }}
              >
                <ProjectMark name={p.name} info={view.projects.find((x) => x.name === p.name)} size={20} />
                <b>{p.name}</b>
                <small>{dur(p.ms)}</small>
              </span>
            ))}
          </span>
        </button>
        <button className="hxj-tile" style={{ ["--c" as string]: "var(--play)" }} onClick={() => openCat("play")}>
          <span className="k">Play</span>
          <span className="big">{dur(total(view, "play"))}</span>
          <span className="foot logos">
            {playThings.map((t) => (
              <span
                key={t.key}
                title={`${t.name}, ${dur(t.ms)}`}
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
        </button>
        <button className="hxj-tile" style={{ ["--c" as string]: "var(--people)" }} onClick={() => openCat("people")}>
          <span className="k">People</span>
          <span className="big">{dur(ppl.total)}</span>
          <span className="foot">
            {ppl.callCount > 0 ? `${ppl.callCount} call${ppl.callCount === 1 ? "" : "s"}, ${dur(ppl.calls)}` : ppl.who.length > 0 ? ppl.who.slice(0, 2).map((p) => p.name).join(", ") : "No one yet"}
          </span>
        </button>
        <button className="hxj-tile" style={{ ["--c" as string]: "var(--sleep)" }} onClick={() => openCat("sleep")}>
          <span className="k">Sleep</span>
          <span className="big">{dur(total(view, "sleep"))}</span>
          <span className="foot">
            {sl ? (
              <>
                <Moon size={13} color="var(--sleep)" /> {clock(sl.start)} → {clock(sl.end)}
              </>
            ) : (
              "No sleep seen"
            )}
          </span>
        </button>
        <div className="hxj-tile quiet" style={{ ["--c" as string]: "var(--soft)" }}>
          <span className="k">Everything else</span>
          <span className="big">{dur(elseMs)}</span>
          <span className="foot chips">
            {/* Chips like Work's (Ayadi, Dec 10): Screen-free and Unsorted, and Other when it has time. */}
            <span className="chip" title="Time away from every screen: no device saw you">
              <i className="sw" style={{ ["--c" as string]: "var(--faint)" }} />
              <b>Screen-free</b>
              <small>{dur(total(view, "untracked"))}</small>
            </span>
            <button className="chip" onClick={() => openCat("unsorted")} title="Time MyDay could not place yet. Click to sort it">
              <i className="sw" style={{ ["--c" as string]: catColor("unsorted", cats) }} />
              <b>Unsorted</b>
              <small>{dur(total(view, "unsorted"))}</small>
            </button>
            {total(view, "other") >= MIN && (
              <button className="chip" onClick={() => openCat("other")}>
                <i className="sw" style={{ ["--c" as string]: "var(--other)" }} />
                <b>Other</b>
                <small>{dur(total(view, "other"))}</small>
              </button>
            )}
            {/* Screen-free might be TV time: the one screen MyDay can't see until it's added (a tester, 8 Dec). */}
            {hasTv === false && total(view, "untracked") >= 30 * 60_000 && (
              <button className="link" onClick={() => (location.hash = "day/view/settings/devices")}>
                Watching TV? Add your TV
              </button>
            )}
          </span>
        </div>
      </div>

      {/* The nudges, when they have something to say, between the numbers and the cards. */}
      <div className="hxj-notes">
        {view.is_today && <SupportAsk compact />}
        {view.is_today && <ShareAsk date={view.date} />}
        <ClaudeBanner project={d.projects[0]?.name} />
        <TvBanner />
        {/* Step 1 of the rules walkthrough opens the biggest part of the day, Unsorted first when it has time. */}
        <RulesWalkCard
          enough={["work", "play", "other", "unsorted"].reduce((a, k) => a + total(view, k), 0) >= 30 * 60_000}
          onStart={() => openCat(total(view, "unsorted") >= 10 * 60_000 ? "unsorted" : ["work", "play", "other"].reduce((a, k) => (total(view, k) > total(view, a) ? k : a), "work"))}
        />
      </div>

      <div className="hxj-cards">
        <WinCard
          title="Projects"
          total={dur(d.projects.reduce((a, p) => a + p.ms, 0))}
          empty="No work yet."
          items={d.projects.map((p) => ({ key: p.key, name: p.name, sub: workMs > 0 ? `${Math.round((100 * p.ms) / workMs)}% of work` : undefined, ms: p.ms, color: "var(--work)", mark: (z: number) => <ProjectMark name={p.name} info={view.projects.find((x) => x.name === p.name)} size={z} />, onOpen: () => openProject(p.name) }))}
        />
        <WinCard title="Apps" total={`${apps.length} app${apps.length === 1 ? "" : "s"}`} empty="No apps yet." items={apps.map(thingItem)} />
        <WinCard title="Sites" total={`${sites.length} site${sites.length === 1 ? "" : "s"}`} empty="No sites yet." items={sites.map(thingItem)} />
        <WinCard title="Devices" total={`${devItems.length} device${devItems.length === 1 ? "" : "s"}`} empty="No devices yet." items={devItems} />
      </div>

      {bd && <SidePanel target={bd} view={view} cats={cats} projects={view.projects} onClose={() => setBd(null)} onChanged={reload} />}
      {panel && <SidePanel target={panel.card ? { ...panel, card: d.cards.find((c) => c.start === panel.card!.start) ?? panel.card } : panel} view={view} cats={cats} projects={view.projects} onClose={() => setPanel(null)} onChanged={reload} />}
    </>
  );
}

/* ------------------------------------------------------------------------------------------- */
/* The band, and the lanes under it                                                             */

/** A hover card. `x` is the pointer; `top` and `bottom` are the hovered mark's edges, all in viewport pixels. */
type Tip = { x: number; top: number; bottom: number; color: string; title: string; when: string; items: { label: string; ms: number }[]; hint?: string };

/**
 * The band's hover card. It lives in a fixed layer at the end of the page root, not inside the band:
 * the band animates in (opacity and transform, held by fill-mode), which makes it its own stacking
 * context, so a card inside it, whatever its z-index, was painted under the cards that come after
 * it (Projects, the story). It sits just under (or, without room, just over) the hovered mark and
 * never on the band itself, so it cannot be read as describing the block it happens to cover.
 */
function BandTip({ tip, host }: { tip: Tip; host: Element }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const { width: w, height: h } = el.getBoundingClientRect();
    const vw = window.innerWidth, vh = window.innerHeight, pad = 8, gap = 10;
    const left = Math.min(Math.max(tip.x - 22, pad), vw - w - pad);
    const below = tip.bottom + gap;
    const above = tip.top - gap - h;
    const top = below + h <= vh - pad || above < pad ? Math.min(below, vh - h - pad) : above;
    setPos((p) => (p && p.left === left && p.top === top ? p : { left, top }));
  }, [tip]);
  return createPortal(
    <div
      ref={ref}
      className="hxa-tip"
      style={{ left: pos?.left ?? 0, top: pos?.top ?? 0, visibility: pos ? undefined : "hidden", ["--c" as string]: tip.color }}
      role="tooltip"
    >
      <b>{tip.title}</b>
      <span className="when">{tip.when}</span>
      {tip.items.length > 0 && (
        <ul>
          {tip.items.map((it) => (
            <li key={it.label}>
              <span>{it.label}</span>
              <em>{dur(it.ms)}</em>
            </li>
          ))}
        </ul>
      )}
      {tip.hint && <small>{tip.hint}</small>}
    </div>,
    host,
  );
}

/**
 * Whether a People title reads like a call. Whole words, the same list as the engine's
 * `catalog::title_is_call`, so "Being Called" or "callback" are not calls. The engine has already
 * decided the window is People; this only names the stretch.
 */
const CALL_WORDS = new Set(["call", "calls", "calling", "huddle", "meeting", "facetime", "appel", "appels"]);
function titleIsCall(title: string) {
  return title.toLowerCase().split(/[^\p{L}\p{N}]+/u).some((w) => CALL_WORDS.has(w));
}

/** Neighbouring segments of one category, less than a few minutes apart, read as one stretch. */
type Stretch = { start: number; end: number; category: string; segs: Segment[] };
function stretches(segs: Segment[], gap = 3 * MIN): Stretch[] {
  const out: Stretch[] = [];
  for (const s of [...segs].sort((a, b) => a.start - b.start)) {
    const last = out[out.length - 1];
    if (last && last.category === s.category && s.start - last.end <= gap) {
      last.end = Math.max(last.end, s.end);
      last.segs.push(s);
    } else out.push({ start: s.start, end: s.end, category: s.category, segs: [s] });
  }
  return out;
}
function topLabels(segs: Segment[], n = 4) {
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

/**
 * What a band block was spent on. The ribbon cannot say, its segments only carry the category
 * ("Work"), so listing them gave a card titled Work whose one line was "Work". The Mac's part is
 * the story's cards under the block, by their time in its category; the phone's and the TV's are
 * their own lanes' apps, since the block counts those devices too.
 */
function runItems(view: DayView, r: Run, n = 4) {
  const m = new Map<string, number>();
  const add = (label: string, ms: number) => m.set(label, (m.get(label) ?? 0) + ms);
  const over = (a: number, b: number) => Math.min(b, r.end) - Math.max(a, r.start);
  for (const c of view.day.cards) {
    const o = over(c.start, c.end);
    const inCat = c.by_category.find(([k]) => k === r.category)?.[1] ?? 0;
    if (o > 0 && inCat > 0 && c.end > c.start) add(cleanLabel(c.name) || "Untitled", (inCat * o) / (c.end - c.start));
  }
  for (const l of view.day.lanes) {
    if (l.id !== "iphone" && l.id !== "tv") continue;
    for (const g of l.segments) {
      const o = over(g.start, g.end);
      if (o > 0 && g.category === r.category) add(`${cleanLabel(g.label) || "Untitled"} on ${l.name}`, o);
    }
  }
  return [...m]
    .filter(([, ms]) => ms >= MIN)
    .sort((a, b) => b[1] - a[1])
    .slice(0, n)
    .map(([label, ms]) => ({ label, ms }));
}

function Band({ view, runs, now, onCat, onSeg }: { view: DayView; runs: Run[]; now: number | null; onCat: (c: string, start: number, end: number) => void; onSeg: (lane: string, seg: Segment) => void }) {
  const d = view.day;
  const cats = view.categories;
  const [open, setOpen] = useState(() => {
    try {
      return localStorage.getItem("hx-lanes") === "1";
    } catch {
      return false;
    }
  });
  useEffect(() => {
    try {
      localStorage.setItem("hx-lanes", open ? "1" : "0");
    } catch {
      /* ignore */
    }
  }, [open]);
  const [tip, setTip] = useState<Tip | null>(null);
  const box = useRef<HTMLDivElement>(null);
  // The strip's width in pixels, so a block knows how much of its project chips it can show.
  const trackEl = useRef<HTMLDivElement>(null);
  const [trackW, setTrackW] = useState(1100);
  useEffect(() => {
    const el = trackEl.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setTrackW(el.clientWidth));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const pct = (t: number) => ((t - d.start) / d.length_ms) * 100;
  const pplLane = d.lanes.find((l) => l.id === "people");
  const pips = useMemo(() => stretches(pplLane?.segments ?? [], 8 * MIN), [pplLane]);
  // The time under the pointer, shown on a vertical line over the band (the hour labels are gone, Dec 10).
  const [at, setAt] = useState<number | null>(null);
  const trackMove = (e: React.MouseEvent) => {
    const r = (e.currentTarget as Element).getBoundingClientRect();
    setAt(Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)));
  };
  /** A work stretch is named by its biggest project; anything else by its category. */
  const runName = (r: Run) => {
    if (r.category === "untracked") return catName("away", cats);
    if (r.category !== "work") return catName(r.category, cats);
    const by = new Map<string, number>();
    for (const c of d.cards) {
      if (c.category !== "work" || !c.project || c.project === "No project") continue;
      const o = Math.min(c.end, r.end) - Math.max(c.start, r.start);
      if (o > 0) by.set(c.project, (by.get(c.project) ?? 0) + o);
    }
    return [...by].sort((a, b) => b[1] - a[1])[0]?.[0] ?? catName("work", cats);
  };
  /**
   * The projects a work block holds, when it holds more than one for real (Ayadi, Dec 10, option 2
   * of the "Kestrel 3h 30m" block: the block says Work and each project gets a chip, like the bento).
   * Each card under the block gives its own time per project, in proportion to its overlap. A
   * project counts with 10 minutes and a tenth of the block's project time; one alone names the
   * block as before.
   */
  const runProjects = (r: Run): [string, number][] => {
    if (r.category !== "work") return [];
    const by = new Map<string, number>();
    for (const c of d.cards) {
      if (c.category !== "work" || c.end <= c.start) continue;
      const o = Math.min(c.end, r.end) - Math.max(c.start, r.start);
      if (o <= 0) continue;
      const own: [string, number][] = c.projects && c.projects.length > 0 ? c.projects : c.project && c.project !== "No project" ? [[c.project, c.end - c.start]] : [];
      for (const [p, ms] of own) if (p !== "No project") by.set(p, (by.get(p) ?? 0) + (ms * o) / (c.end - c.start));
    }
    const total = [...by.values()].reduce((a, b) => a + b, 0);
    const real = [...by].filter(([, ms]) => ms >= 10 * MIN && ms >= total / 10).sort((a, b) => b[1] - a[1]);
    return real.length >= 2 ? real : [];
  };
  // The workouts under a Move run: what its card lists, and the time a click opens (the workout's
  // own, like its row in the story, not the run's ten-minute slots).
  const workouts = useMemo(() => moveSpans(d.lanes), [d.lanes]);
  const under = (r: Run) => workouts.filter((s) => s.end > r.start && s.start < r.end);

  const show = (e: React.MouseEvent, t: Omit<Tip, "x" | "top" | "bottom">) => {
    const r = (e.currentTarget as Element).getBoundingClientRect();
    setTip({ ...t, x: e.clientX, top: r.top, bottom: r.bottom });
  };
  // The card is fixed to the viewport: a scroll would leave it behind, so it goes.
  useEffect(() => {
    if (!tip) return;
    const off = () => setTip(null);
    window.addEventListener("scroll", off, true);
    window.addEventListener("resize", off);
    return () => {
      window.removeEventListener("scroll", off, true);
      window.removeEventListener("resize", off);
    };
  }, [tip != null]);
  const when = (a: number, b: number) => `${clock(a)} to ${clock(b)} · ${dur(b - a)}`;

  return (
    <section className={`hxa-band${open ? " open" : ""}`} aria-label="The day, midnight to midnight" ref={box} onMouseLeave={() => setTip(null)}>
      {/* Takes no room (Ayadi, Dec 10): the time under the pointer floats right above the strip, and
          the lanes button shows on hover as an overlay under its right end, over what comes next. */}
      <div className="hxa-band-head">
        {at != null && (
          <span className="hxj-hvt" style={{ left: `${at * 100}%`, transform: `translateX(${at < 0.04 ? -8 : at > 0.96 ? -92 : -50}%)` }}>
            {clock(d.start + at * d.length_ms)}
          </span>
        )}
        <button className="hxa-expand" onClick={() => setOpen((v) => !v)} aria-expanded={open}>
          {open ? "Hide the lanes" : `Show all ${d.lanes.length} lanes`}
          <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
            <path d="M3 4.5 6 7.5 9 4.5" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
          </svg>
        </button>
      </div>

      <div className="pips" onMouseLeave={() => setTip(null)}>
        {pips.map((s) => (
          <i
            key={s.start}
            style={{ left: `${pct(s.start)}%`, width: `max(8px, ${pct(s.end) - pct(s.start)}%)` }}
            onMouseMove={(e) => show(e, { color: "var(--people)", title: s.segs.some((x) => titleIsCall(x.label)) ? "On a call" : "With people", when: when(s.start, s.end), items: topLabels(s.segs, 3), hint: "Click for the detail" })}
            onClick={() => onSeg("people", { ...s.segs[0], start: s.start, end: s.end })}
          />
        ))}
      </div>
      <div
        className="track"
        ref={trackEl}
        onMouseMove={trackMove}
        onMouseLeave={() => {
          setTip(null);
          setAt(null);
        }}
      >
        {runs.map((r) => {
          const w = pct(r.end) - pct(r.start);
          const inside = d.ribbon.filter((s) => s.end > r.start && s.start < r.end && s.category === r.category);
          return (
            <button
              key={r.start}
              className={`run ${r.category}${r.category === "sleep" ? " night" : ""}${inside.length > 0 && inside.every((s) => s.estimated) ? " est" : ""}`}
              style={{ left: `${pct(r.start)}%`, width: `${w}%`, ["--c" as string]: tone(r.category, catColor(r.category, cats)) }}
              onMouseMove={(e) =>
                show(e, {
                  color: r.category === "untracked" ? "var(--faint)" : catColor(r.category, cats),
                  title: r.category === "untracked" ? "Screen-free: no device saw you" : catName(r.category, cats),
                  when: when(r.start, r.end),
                  items: r.category === "untracked" || r.category === "sleep" ? [] : r.category === "move" ? under(r).map((s) => ({ label: workoutTitle(s.label), ms: s.end - s.start })) : runProjects(r).length >= 2 ? runProjects(r).map(([label, ms]) => ({ label, ms })) : runItems(view, r),
                  hint: r.category === "untracked" ? "Click to add what you were doing" : inside.length > 0 && inside.every((s) => s.estimated) ? "Estimated from your history. Click for this block" : "Click for this block",
                })
              }
              onClick={() => {
                if (r.category === "untracked") return onSeg("ribbon", { start: r.start, end: r.end, category: "untracked", label: "" });
                const w = r.category === "move" ? under(r) : [];
                if (w.length > 0) return onCat("move", Math.min(...w.map((s) => s.start)), Math.max(...w.map((s) => s.end)));
                onCat(r.category, r.start, r.end);
              }}
            >
              {r.category === "sleep" ? (
                <Night
                  width={w}
                  label={
                    <>
                      {/* The sleep inside the box, as the Sleep tile counts it: the box is smoothed over
                          short wakes and phone checks, so its span runs a few minutes longer. */}
                      {catName("sleep", cats)} <em>{dur(inside.reduce((a, s) => a + Math.min(s.end, r.end) - Math.max(s.start, r.start), 0) || r.end - r.start)}</em>
                    </>
                  }
                />
              ) : (
                w > 7 &&
                r.category !== "untracked" &&
                (() => {
                  const mixed = runProjects(r);
                  if (mixed.length < 2)
                    return (
                      <span>
                        {runName(r)} <em>{dur(r.end - r.start)}</em>
                      </span>
                    );
                  // Chips that don't fit wrap onto a hidden second line, so a short block shows the
                  // biggest projects whole and never half a chip. The hover card lists every
                  // project with its time, whatever the chips have room for.
                  // Wide enough for names and times, names only, or the project marks alone.
                  // A chip is about 31 px plus 8.5 px a character, 5 px apart; the top two must fit whole.
                  const px = (w / 100) * trackW - 34;
                  const need = (withTime: boolean) => mixed.slice(0, 2).reduce((a, [p, ms]) => a + 31 + 8.5 * p.length + (withTime ? 7.5 * dur(ms).length + 4 : 0), 5);
                  const show = px >= need(true) ? "time" : px >= need(false) ? "name" : "mark";
                  return (
                    <span className={`mx ${show}`}>
                      <span className="mx-head">
                        {catName("work", cats)} <em>{dur(r.end - r.start)}</em>
                      </span>
                      <span className="mx-chips">
                        {mixed.map(([p, ms]) => (
                          <span className="mx-chip" key={p} aria-label={`${p}, ${dur(ms)}`}>
                            <ProjectMark name={p} info={view.projects.find((x) => x.name === p)} size={show === "mark" ? 16 : 14} />
                            {show !== "mark" && p}
                            {show === "time" && <em>{dur(ms)}</em>}
                          </span>
                        ))}
                      </span>
                    </span>
                  );
                })()
              )}
            </button>
          );
        })}
        {at != null && (
          <div className="hxj-hv" style={{ left: `${at * 100}%` }} />
        )}
        {now && now < d.end && (
          <div className="now" style={{ left: `${pct(now)}%` }}>
            <span>now</span>
          </div>
        )}
      </div>

      {open && (
        <div className="hxa-lanes" onMouseLeave={() => setTip(null)}>
          {d.lanes.map((l) => {
            const body = l.id === "body";
            // Body: each night is one bar with its wake-ups marked inside (not one bar per Health
            // sample), and under it the steps of each awake hour.
            const ns = body ? nights(l.segments) : [];
            const st = stretches(body ? l.segments.filter((s) => s.category !== "sleep") : l.segments);
            const steps = body ? (d.steps ?? []).filter((h) => !ns.some((n) => n.start < h.end && n.end > h.start)) : [];
            return (
              <div className="lane" key={l.id}>
                <span className="lname">
                  {l.name}
                  <small>{st.length + ns.length === 0 ? "nothing yet" : dur(l.segments.reduce((a, s) => a + (s.end - s.start), 0))}</small>
                </span>
                <div className="ltrack">
                  {steps.map((h) => (
                    <i
                      key={`steps${h.start}`}
                      className="steps"
                      style={{ left: `${pct(h.start)}%`, width: `${pct(h.end) - pct(h.start)}%`, ["--h" as string]: stepLevel(h.count) }}
                      onMouseMove={(e) => show(e, { color: catColor("move", cats), title: `${h.count.toLocaleString("en-GB")} steps`, when: `${clock(h.start)} to ${clock(h.end)}`, items: [] })}
                    />
                  ))}
                  {ns.map((n) => (
                    <button
                      key={`night${n.start}`}
                      className={`seg night${n.estimated ? " est" : ""}`}
                      style={{ left: `${pct(n.start)}%`, width: `max(3px, ${pct(n.end) - pct(n.start)}%)`, ["--c" as string]: catColor("sleep", cats) }}
                      onMouseMove={(e) =>
                        show(e, {
                          color: catColor("sleep", cats),
                          title: `Sleep${n.estimated ? ", estimated" : ""}`,
                          when: `${clock(n.start)} to ${clock(n.end)} · ${dur(n.asleep)} asleep`,
                          items: n.wakes.map((w) => ({ label: `Awake at ${clock(w.start)}`, ms: w.end - w.start })),
                          hint: "Click for the detail",
                        })
                      }
                      onClick={() => onSeg(l.id, { ...n.segs[0], start: n.start, end: n.end, label: "Sleep" })}
                    >
                      {n.wakes.map((w) => (
                        <i key={w.start} className="wake" style={{ left: `${((w.start - n.start) / (n.end - n.start)) * 100}%`, width: `${((w.end - w.start) / (n.end - n.start)) * 100}%` }} />
                      ))}
                    </button>
                  ))}
                  {st.map((s) => (
                    <button
                      key={s.start}
                      className={`seg${s.segs.some((x) => x.estimated) ? " est" : ""}`}
                      style={{ left: `${pct(s.start)}%`, width: `max(3px, ${pct(s.end) - pct(s.start)}%)`, ["--c" as string]: catColor(s.category, cats) }}
                      onMouseMove={(e) =>
                        show(e, {
                          color: catColor(s.category, cats),
                          title: `${l.name} · ${catName(s.category, cats)}${s.segs.some((x) => x.estimated) ? ", estimated" : ""}`,
                          when: when(s.start, s.end),
                          items: topLabels(s.segs),
                          hint: "Click for the detail",
                        })
                      }
                      onClick={() => onSeg(l.id, { ...s.segs[0], start: s.start, end: s.end, label: s.segs.length === 1 ? s.segs[0].label : (topLabels(s.segs, 1)[0]?.label ?? "") })}
                    />
                  ))}
                  {now && now < d.end && <div className="lnow" style={{ left: `${pct(now)}%` }} />}
                </div>
              </div>
            );
          })}
        </div>
      )}


      {tip && box.current && <BandTip tip={tip} host={box.current.closest(".hx") ?? document.body} />}
    </section>
  );
}

/** How tall an hour's steps stand in the Body lane: none, a quarter under 500, half under 1,000,
 *  three quarters under 2,000, full from 2,000. */
function stepLevel(n: number) {
  return n <= 0 ? 0 : n < 500 ? 0.25 : n < 1000 ? 0.5 : n < 2000 ? 0.75 : 1;
}

/** "Strength workout" from Health's "Strength"; "Workout" stays as it is. */
function workoutTitle(label: string) {
  const l = cleanLabel(label) || "Workout";
  return /workout/i.test(l) ? l : `${l} workout`;
}
