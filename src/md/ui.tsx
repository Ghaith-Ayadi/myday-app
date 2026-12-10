import { useEffect, useState, type HTMLAttributes, type ReactNode } from "react";
import { AppLogo, Monogram, SiteIcon, tvBrandTile } from "./logos";
import { md, type Card, type CategoryDef, type Day, type DTotal, type ProjectInfo, type Segment } from "./api";

export const MIN = 60_000;
export const HOUR = 60 * MIN;
const BUILTIN = ["work", "play", "sleep", "move", "people", "other", "unsorted", "untracked"];

export function fmtDur(ms: number) {
  const m = Math.round(Math.max(0, ms) / MIN);
  const h = Math.floor(m / 60);
  return h ? `${h}h ${String(m % 60).padStart(2, "0")}m` : `${m}m`;
}

export function hhmm(ts: number) {
  const d = new Date(ts);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

/** "09:15-12:30", with 24:00 for the end of a day. */
export function span(a: number, b: number, dayEnd?: number) {
  return `${hhmm(a)}-${dayEnd != null && b >= dayEnd ? "24:00" : hhmm(b)}`;
}

export function localDate(d: Date) {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}
export function parseDate(s: string) {
  const [y, m, d] = s.split("-").map(Number);
  return new Date(y, m - 1, d);
}
export function shiftDate(s: string, n: number) {
  const d = parseDate(s);
  return localDate(new Date(d.getFullYear(), d.getMonth(), d.getDate() + n));
}
export function niceDate(s: string, long = false) {
  return parseDate(s).toLocaleDateString("en-GB", long ? { weekday: "long", day: "numeric", month: "long" } : { weekday: "short", day: "numeric", month: "short" });
}

/** A category's color: the theme token for built-ins (so dark mode works), the stored color otherwise. */
export function catColor(id: string, cats?: CategoryDef[]) {
  if (id === "away") return "var(--untracked)";
  if (BUILTIN.includes(id)) return `var(--${id})`;
  return cats?.find((c) => c.id === id)?.color ?? "var(--other)";
}
export function catName(id: string, cats?: CategoryDef[]) {
  // Time no device saw: away from every screen (a tester, 8 Dec).
  if (id === "away") return "Screen-free";
  return cats?.find((c) => c.id === id)?.name ?? id.charAt(0).toUpperCase() + id.slice(1);
}

export function cap(s: string) {
  return s ? s.charAt(0).toUpperCase() + s.slice(1) : s;
}

/** "Morning · Myday", "Evening · Away". */
/** The session's intent ("Building Myday", "Watching a movie"); the time already says when. */
export function cardTitle(c: Card) {
  return c.name || (c.kind === "play_session" ? "Play session" : "Untitled");
}

export function initials(name: string) {
  const w = name.replace(/^Google /, "").split(/\s+/).filter(Boolean);
  return w.length > 1 ? (w[0][0] + w[1][0]).toUpperCase() : (w[0] ?? "?").slice(0, 2).replace(/^./, (c) => c.toUpperCase());
}

/* ---------- view toggle, remembered ---------- */

export type Vt = "list" | "scale";
export function useVt(key = "myday-vt"): [Vt, (v: Vt) => void] {
  const [v, setV] = useState<Vt>(() => {
    try {
      return (localStorage.getItem(key) as Vt) || "list";
    } catch {
      return "list";
    }
  });
  return [
    v,
    (n: Vt) => {
      setV(n);
      try {
        localStorage.setItem(key, n);
      } catch {
        /* private window */
      }
    },
  ];
}

export function ViewToggle({ value, onChange }: { value: Vt; onChange: (v: Vt) => void }) {
  return (
    <span className="m-vt" role="group" aria-label="View">
      <button className={value === "list" ? "on" : ""} onClick={() => onChange("list")}>
        List
      </button>
      <button className={value === "scale" ? "on" : ""} onClick={() => onChange("scale")}>
        To scale
      </button>
    </span>
  );
}

export function Toggle({ on, onChange, label, disabled }: { on: boolean; onChange: (v: boolean) => void; label: string; disabled?: boolean }) {
  return <button className="m-toggle" aria-pressed={on} aria-label={label} disabled={disabled} onClick={() => onChange(!on)} />;
}

/* ---------- totals ---------- */

/** Categories whose time comes from windows, so they can be opened as a breakdown. */
export const WINDOW_CATS = (id: string) => !["sleep", "move", "people", "untracked"].includes(id);

export function Totals({
  totals,
  cats,
  compact,
  hideZeroCustom = true,
  onPick,
  rowProps,
}: {
  totals: DTotal[];
  cats?: CategoryDef[];
  compact?: boolean;
  hideZeroCustom?: boolean;
  onPick?: (t: DTotal) => void;
  /** Extra handlers per total (the popover's hover flyout) and whether it is the open one. */
  rowProps?: (t: DTotal) => { open: boolean; props: HTMLAttributes<HTMLElement> };
}) {
  const shown = totals.filter((t) => !hideZeroCustom || t.ms > 0 || ["work", "play", "sleep", "move", "people", "untracked"].includes(t.key));
  return (
    <div className={`m-totals ${compact ? "compact" : ""}`}>
      {shown.map((t) => {
        const can = !!onPick && WINDOW_CATS(t.key) && t.ms > 0;
        const body = (
          <>
            <div className="l">
              <span className="m-sw" style={{ background: catColor(t.key, cats) }} />
              {t.name}
              {t.overlay && <small>on top</small>}
              {can && <span className="m-total-go">›</span>}
            </div>
            <div className="v">{fmtDur(t.ms)}</div>
          </>
        );
        if (rowProps) {
          const r = rowProps(t);
          return (
            <div className={`m-total m-total-fly ${r.open ? "open" : ""}`} key={t.key} {...r.props}>
              {body}
            </div>
          );
        }
        return can ? (
          <button className="m-total m-total-btn" key={t.key} onClick={() => onPick!(t)} title={`See everything in ${t.name}`}>
            {body}
          </button>
        ) : (
          <div className="m-total" key={t.key}>
            {body}
          </div>
        );
      })}
    </div>
  );
}

/** Totals in the fixed order Work, Play, Sleep, Move, People (and Untracked). */
export function pickTotals(totals: DTotal[], keys = ["work", "play", "sleep", "move", "people", "untracked"]) {
  return keys.map((k) => totals.find((t) => t.key === k) ?? { key: k, name: cap(k), ms: 0, overlay: k === "move" || k === "people" });
}

/* ---------- timeline ---------- */

export type Pick = { seg: Segment; lane: string };

function pct(day: { start: number; end: number }, t: number) {
  return ((Math.min(Math.max(t, day.start), day.end) - day.start) / (day.end - day.start)) * 100;
}

function Segs({ day, segs, lane, cats, onPick, sel }: { day: Day; segs: Segment[]; lane: string; cats?: CategoryDef[]; onPick?: (p: Pick) => void; sel?: string | null }) {
  return (
    <>
      {segs.map((s, i) => {
        const key = `${lane}:${s.start}`;
        const untracked = s.category === "untracked";
        return (
          <button
            key={i}
            className={`m-seg ${s.estimated ? "est" : ""} ${untracked ? "untracked" : ""} ${sel === key ? "sel" : ""}`}
            style={{ left: `${pct(day, s.start)}%`, width: `${Math.max(0, pct(day, s.end) - pct(day, s.start))}%`, background: catColor(s.category, cats) }}
            title={`${span(s.start, s.end, day.end)} · ${s.label}${s.detail ? ` · ${s.detail}` : ""}${s.estimated ? " (estimated)" : ""}${untracked ? " · click to add a block" : ""}`}
            aria-label={`${s.label} ${span(s.start, s.end, day.end)}`}
            onClick={() => onPick?.({ seg: s, lane })}
          />
        );
      })}
    </>
  );
}

export function Timeline({
  day,
  cats,
  now,
  onPick,
  sel,
  laneLabel,
}: {
  day: Day;
  cats?: CategoryDef[];
  now: number | null;
  onPick: (p: Pick) => void;
  sel?: string | null;
  /** Replaces a lane's plain name (e.g. the iPhone lane's "as of"). */
  laneLabel?: (lane: { id: string; name: string }) => ReactNode | null;
}) {
  const len = day.end - day.start;
  const ticks = [0, 3, 6, 9, 12, 15, 18, 21, 24];
  const futureFrom = day.start + day.elapsed_ms;
  return (
    <div className="m-tl-wrap">
      <div className="m-tl">
        <div className="m-hours">
          <span />
          <div className="h">
            {ticks.map((h) => (
              <span key={h}>{String(h).padStart(2, "0")}</span>
            ))}
          </div>
        </div>
        <div className="m-tl-row">
          <span className="lab">
            <b>Day</b>
          </span>
          <div className="m-track ribbon">
            <Segs day={day} segs={day.ribbon} lane="ribbon" cats={cats} onPick={onPick} sel={sel} />
            {futureFrom < day.end && <div className="m-futurefill" style={{ left: `${pct(day, futureFrom)}%` }} />}
          </div>
        </div>
        {day.lanes.map((l) => (
          <div className="m-tl-row" key={l.id}>
            <span className="lab">{laneLabel?.(l) ?? l.name}</span>
            <div className="m-track">
              <Segs day={day} segs={l.segments} lane={l.id} cats={cats} onPick={onPick} sel={sel} />
            </div>
          </div>
        ))}
        {now != null && now > day.start && now < day.end && (
          <div className="m-now" style={{ left: `calc(var(--lab-w) + (100% - var(--lab-w)) * ${(now - day.start) / len})` }} title={`Now ${hhmm(now)}`} />
        )}
      </div>
    </div>
  );
}

/** The thin 24 h ribbon for the popover, the phone and onboarding. */
export function Strip({ day, cats, height = 14, onPick }: { day: Day; cats?: CategoryDef[]; height?: number; onPick?: (p: Pick) => void }) {
  return (
    <div className="m-track strip" style={{ height }}>
      <Segs day={day} segs={day.ribbon.filter((s) => s.category !== "untracked")} lane="ribbon" cats={cats} onPick={onPick} />
    </div>
  );
}

export function HourTicks({ marks = [0, 6, 12, 18, 24] }: { marks?: number[] }) {
  return (
    <div className="m-hours">
      <span />
      <div className="h">
        {marks.map((h) => (
          <span key={h}>{h}</span>
        ))}
      </div>
    </div>
  );
}

/* ---------- to scale ---------- */

export type ScaleItem = { start: number; end: number; color: string; title: ReactNode; sub?: ReactNode; right?: ReactNode; onClick?: () => void; key?: string | number; bind?: HTMLAttributes<HTMLElement>; className?: string };

/** Height follows duration (k px per minute) with a minimum so the text fits; gaps are drawn as untracked. */
export function ScaleList({ items, k, min, from }: { items: ScaleItem[]; k: number; min: number; from?: number }) {
  let end = from ?? (items.length ? items[0].start : 0);
  const out: ReactNode[] = [];
  items.forEach((it, i) => {
    if (it.start > end) {
      const g = ((it.start - end) / MIN) * k;
      out.push(
        <div key={`g${i}`} className="m-sgap" style={{ height: g }}>
          {g >= 16 ? `${fmtDur(it.start - end)} untracked` : ""}
        </div>,
      );
    }
    const ht = Math.max(min, ((it.end - it.start) / MIN) * k);
    const Tag = it.onClick ? "button" : "div";
    out.push(
      <Tag key={it.key ?? i} {...it.bind} className={`m-sblk ${ht < 40 ? "mini" : ""} ${it.className ?? ""}`} style={{ ["--c" as string]: it.color, height: ht }} onClick={it.onClick}>
        <span className="t">{hhmm(it.start)}</span>
        <span className="n">
          <b>{it.title}</b>
          {it.sub && <small>{it.sub}</small>}
        </span>
        <span className="r">{it.right ?? fmtDur(it.end - it.start)}</span>
      </Tag>,
    );
    end = Math.max(end, it.end);
  });
  return <div className="m-scale">{out}</div>;
}

/* ---------- misc ---------- */

export function useVisibleInterval(fn: () => void, ms: number, deps: unknown[] = []) {
  useEffect(() => {
    let id: number | undefined;
    const start = () => {
      window.clearInterval(id);
      id = window.setInterval(() => document.visibilityState === "visible" && fn(), ms);
    };
    const onVis = () => {
      if (document.visibilityState === "visible") fn();
    };
    start();
    document.addEventListener("visibilitychange", onVis);
    return () => {
      window.clearInterval(id);
      document.removeEventListener("visibilitychange", onVis);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);
}

export function useToast(): [string | null, (s: string) => void] {
  const [msg, setMsg] = useState<string | null>(null);
  useEffect(() => {
    if (!msg) return;
    const id = window.setTimeout(() => setMsg(null), 2600);
    return () => window.clearTimeout(id);
  }, [msg]);
  return [msg, setMsg];
}

export function errText(e: unknown) {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong.";
}

/* ---------- optimistic answers ---------- */

/** True when the person asked the OS for less motion. */
export function prefersReducedMotion() {
  return typeof window !== "undefined" && !!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
}

/**
 * The one pattern for every answer chip and card: `apply` moves the UI right now (card out, choice
 * shown), the `save` runs in the background, and when it fails `undo` puts everything back and
 * `onError` gets a short message. Never await the save before the UI moves.
 */
export function optimistic(apply: () => void, save: () => Promise<unknown>, undo: () => void, onError: (msg: string) => void): void {
  apply();
  save().catch((e) => {
    undo();
    onError(errText(e));
  });
}

/* ---------- logos and icons ---------- */

/** Packages that are TV apps (Android TV), as the engine stores them for `tv.app` events. */
const TV_PACKAGE = /^(com\.google\.android\.youtube\.tv(unplugged)?|com\.netflix\.ninja|com\.plexapp\.android|com\.disney\.disneyplus|com\.amazon\.amazonvideo\.livingroom)$|\.(livingroom|gtv|atv)$/;

/** True for anything from the TV lane: a card app named "<App> on TV", a TV package, or the lane's "TV · " rows. */
export function isTvSource(bundle: string | null | undefined, name: string | null | undefined): boolean {
  return !!name && (name.endsWith(" on TV") || name.startsWith("TV · ")) ? true : !!bundle && TV_PACKAGE.test(bundle);
}

/** A device glyph for TV time (a screen on a stand), the size of an app icon. */
export function TvIcon({ size = 22, title = "TV" }: { size?: number; title?: string }) {
  return (
    <span className="m-ico m-tvico" style={{ width: size, height: size, flex: "none" }} title={title}>
      <svg width={size * 0.68} height={size * 0.68} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <rect x="3" y="4.5" width="18" height="12" rx="2.2" />
        <path d="M9 20h6M12 16.5V20" />
      </svg>
    </span>
  );
}

/** A TV app: its brand logo with a small TV badge in the corner; the plain TV icon when the app is unknown. */
export function TvAppIcon({ name, size = 22 }: { name: string; size?: number }) {
  const tile = tvBrandTile(name, size);
  if (!tile) return <TvIcon size={size} title={name} />;
  const b = Math.max(9, Math.round(size * 0.46));
  return (
    <span className="m-tvapp" style={{ width: size, height: size }} title={`${name} (TV)`}>
      {tile}
      <span className="m-tvbadge" style={{ width: b, height: b }}>
        <svg width={b * 0.72} height={b * 0.72} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <rect x="3" y="4.5" width="18" height="12" rx="2.2" />
          <path d="M9 20h6" />
        </svg>
      </span>
    </span>
  );
}

/** A chevron for previous and next controls, drawn to sit optically centered in a round button. */
export function ChevronIcon({ dir, size = 16 }: { dir: "left" | "right"; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={dir === "left" ? "M14.5 6 8.5 12l6 6" : "M9.5 6l6 6-6 6"} />
    </svg>
  );
}

/** Corners pointing out: "open full size". */
export function ExpandIcon({ size = 14 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M14 4h6v6M10 20H4v-6M20 4l-7 7M4 20l7-7" />
    </svg>
  );
}

/** The Dome, the MyDay logo: a solid dome with two slots cut from the bottom (brand/dome/). */
export const DOME_PATH =
  "M22,76 L22,52 A28,28 0 0 1 78,52 L78,76 L63.2,76 L63.2,51 A3.8,3.8 0 0 0 55.6,51 L55.6,76 L44.4,76 L44.4,51 A3.8,3.8 0 0 0 36.8,51 L36.8,76 Z";
/** The Dome's viewBox: 60 wide, 56 tall. */
export const DOME_VIEWBOX = "20 22 60 56";
/** Brand orange: an accent, never a big fill. */
export const BRAND_ORANGE = "#FF6A1A";

/** The MyDay mark, the Dome in brand orange. With `animate` it rises and fades in (about 0.5 s);
 *  reduced motion shows it still. `live` is kept for callers; the Dome no longer fills through the day. */
export function MydayMark({ size = 56, animate = false }: { size?: number; animate?: boolean; live?: boolean }) {
  return (
    <svg className={`m-mark ${animate ? "anim" : ""}`} width={size} height={size} viewBox={DOME_VIEWBOX} aria-hidden="true">
      <path d={DOME_PATH} fill={BRAND_ORANGE} />
    </svg>
  );
}

/** An app's icon (from app_icons, cached) or its initials. */
export function AppIcon({ bundle, name, icons, size = 22 }: { bundle: string; name: string; icons: Record<string, string>; size?: number }) {
  if (isTvSource(bundle, name)) return <TvAppIcon name={name} size={size} />;
  const src = icons[bundle];
  if (!src) return <AppLogo bundle={bundle} size={size} title={name} />;
  return (
    <span className="m-ico" style={{ width: size, height: size, flex: "none", background: "none" }} title={name}>
      <img src={src} alt="" style={{ width: size, height: size }} />
    </span>
  );
}

/** A site's logo: bundled brand, cached favicon, else a monogram. */
export function SiteAvatar({ domain, size = 22 }: { domain: string; size?: number }) {
  return <SiteIcon domain={domain} size={size} />;
}

/** The "No project" mark: a dashed empty square, the same size and corners as a project mark. */
export function NoProjectMark({ size = 18 }: { size?: number }) {
  return (
    <span className="m-pmark nop" style={{ width: size, height: size }} title="No project">
      <svg width={size * 0.8} height={size * 0.8} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeDasharray="3.2 3.4" aria-hidden="true">
        <rect x="3.5" y="3.5" width="17" height="17" rx="4.5" />
      </svg>
    </span>
  );
}

/** A project's logo, or its initial on its color (the same monogram look as sites without a logo). */
export function ProjectMark({ name, info, size = 18 }: { name: string; info?: { color?: string | null; logo?: string | null; icon?: string | null } | null; size?: number }) {
  if (info?.logo) return <img className="m-pmark" src={info.logo} alt="" style={{ width: size, height: size }} />;
  if (name === "No project" && !info?.icon) return <NoProjectMark size={size} />;
  const label = info?.icon || name.trim()[0]?.toUpperCase() || "?";
  return <Monogram letter={label} color={info?.color || "var(--work)"} size={size} title={name} />;
}

/** Loads icons for these bundle ids (cached across the app). */
export function useAppIcons(bundles: string[]) {
  const [icons, setIcons] = useState<Record<string, string>>({});
  const key = [...new Set(bundles)].sort().join("|");
  useEffect(() => {
    let alive = true;
    if (!key) return;
    md.appIcons(key.split("|")).then((r) => alive && setIcons(r));
    return () => {
      alive = false;
    };
  }, [key]);
  return icons;
}

/* ---------- project looks, shared ---------- */

let projectsPromise: Promise<ProjectInfo[]> | null = null;
/** Forget the cached project list (after a rename, color or logo change). */
export function invalidateProjects() {
  projectsPromise = null;
}
/** Project looks by name, loaded once and shared by every chip. */
export function useProjectInfos(): Record<string, ProjectInfo> {
  const [m, setM] = useState<Record<string, ProjectInfo>>({});
  useEffect(() => {
    let alive = true;
    projectsPromise ??= md.listProjects().catch(() => []);
    projectsPromise.then((l) => alive && setM(Object.fromEntries(l.map((p) => [p.name, p]))));
    return () => {
      alive = false;
    };
  }, []);
  return m;
}

/** The mark for a project chip (logo, icon or colored initial), looked up by name. */
export function PMark({ name, size = 14 }: { name: string; size?: number }) {
  const infos = useProjectInfos();
  return <ProjectMark name={name} info={infos[name]} size={size} />;
}

/** The swatch for an answer: the project's mark for work with a project, else the category color. */
export function AnswerMark({ category, project, cats, size = 14 }: { category: string; project: string | null; cats?: CategoryDef[]; size?: number }) {
  if (project) return <PMark name={project} size={size} />;
  return <span className="m-sw" style={{ background: catColor(category, cats) }} />;
}

/** "17:29" today, "yesterday 23:52", else "Fri 20 Nov 17:29". */
export function asOf(ts: number) {
  const d = new Date(ts);
  const today = localDate(new Date());
  const day = localDate(d);
  if (day === today) return hhmm(ts);
  if (day === shiftDate(today, -1)) return `yesterday ${hhmm(ts)}`;
  return `${niceDate(day)} ${hhmm(ts)}`;
}

/** The nearest element between `el` and `stop` that can still scroll by `dy` (and sideways by `dx`). */
function canScroll(el: Element | null, stop: Element, dx: number, dy: number) {
  for (let n = el; n && n !== stop.parentElement; n = n.parentElement) {
    const st = getComputedStyle(n);
    if (dy && /(auto|scroll)/.test(st.overflowY) && n.scrollHeight > n.clientHeight + 1) {
      if (dy < 0 ? n.scrollTop > 0 : n.scrollTop + n.clientHeight < n.scrollHeight - 1) return true;
    }
    if (dx && /(auto|scroll)/.test(st.overflowX) && n.scrollWidth > n.clientWidth + 1) {
      if (dx < 0 ? n.scrollLeft > 0 : n.scrollLeft + n.clientWidth < n.scrollWidth - 1) return true;
    }
  }
  return false;
}

/**
 * While a side panel is open the page behind it does not move: a wheel or trackpad scroll (momentum
 * included) over the panel scrolls only the panel and stops at its ends; over the scrim it does nothing.
 * The page keeps its position, unlike locking its overflow.
 */
export function usePanelWheel() {
  useEffect(() => {
    const onWheel = (e: WheelEvent) => {
      const t = e.target as Element | null;
      if (!t || e.ctrlKey) return;
      const panel = t.closest?.(".m-panel");
      if (panel) {
        if (!canScroll(t, panel, e.deltaX, e.deltaY)) e.preventDefault();
      } else if (t.closest?.(".m-scrim")) e.preventDefault();
    };
    document.addEventListener("wheel", onWheel, { passive: false });
    return () => document.removeEventListener("wheel", onWheel);
  }, []);
}
