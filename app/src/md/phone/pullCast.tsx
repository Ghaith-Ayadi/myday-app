/**
 * Pull to refresh on the iPhone, told with the brand: pulling opens a little room above the band and
 * widens its unsorted stretch (sorted until → now) while the Dome in the header opens its eyes. On
 * release the devices that really sync show up as chips with a spinner, then hand their new minutes
 * to the cast (Work, People, Play), who jump into the gap; the real new blocks land there and the
 * band eases back. A pill in the header tells the result for a moment: "+14 min sorted", "Up to
 * date". The standing times are the chips under the band (Computer, Phone, TV; home/chips.ts).
 *
 * Everything is driven by the real sync (md.refreshPhone, md.syncNow and md.syncStatus), never by
 * fake timers standing in for work.
 *
 * Motion (see ./motion.ts): the finger moves the page and the band by writing `transform` straight
 * to the elements, so a pull never re-renders React or lays the page out again. React renders only
 * the steps of the story (chips, cast, landing). Releases are springs that start from the finger's
 * speed.
 */
import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, useSyncExternalStore, type RefObject } from "react";
import { md, type DayView } from "../api";
import { MIN } from "../home/shared";
import workArt from "../assets/cast/work.svg";
import peopleArt from "../assets/cast/people.svg";
import playArt from "../assets/cast/play.svg";
import { gesture, reducedMotion, rubber, spring, velocityTracker } from "./motion";

export const BRAND_ORANGE = "#FF6A1A";

/** Timings from the prototype (v5). */
export const T = { gap: 260, pop: 220, flight: 560, stagger: 200, dotGap: 60, jump: 680, settle: 700, winkClose: 110, winkHold: 300, winkOpen: 170 };
/** Finger travel that triggers a sync (the page itself moves less: it rubber-bands). */
const TRIGGER = 72;
/** How far the page rubber-bands at most. */
const STRETCH = 170;
/** Springs, bouncier than the defaults on purpose: the page catches at the hold with a little
 * overshoot, and settles home with a visible give. */
const CATCH = { stiffness: 320, damping: 20 };
const SETTLE = { stiffness: 210, damping: 19 };
/** The room the page holds open while the devices sync. */
export const HOLD = 50;
/** A chip keeps its spinner at least this long, so a fast sync still reads as a check-in. */
const MIN_SPIN = 520;

const sleep = (ms: number) => new Promise<void>((r) => window.setTimeout(r, ms));
/** Pull events in the app log (read with `devicectl device process launch --console`); off with localStorage.mydayPullDebug = "0". */
function dbg(msg: string) {
  try {
    if (localStorage.getItem("mydayPullDebug") === "0") return;
  } catch {
    /* no storage */
  }
  console.error(`[pull] ${msg}`);
}
if (typeof window !== "undefined") dbg(`start reduce=${reducedMotion()} ua=${navigator.userAgent.slice(0, 60)}`);

/* ------------------------------------------------------------------------------------------- */
/* The header's state: what a pull just did, for a moment                                       */

export type PillTone = "idle" | "warn" | "solid" | "fail";
export type HeaderPill = { text: string; tone: PillTone };
type HeaderState = {
  /** The pill a sync shows for a moment ("+14 min sorted", "Up to date", "Couldn't sync"). The
   * standing times are the chips under the band (Computer, Phone, TV), not the header. */
  over: HeaderPill | null;
};
let hs: HeaderState = { over: null };
const subs = new Set<() => void>();
export function setHeader(p: Partial<HeaderState>) {
  hs = { ...hs, ...p };
  subs.forEach((f) => f());
}
const subscribe = (cb: () => void) => {
  subs.add(cb);
  return () => {
    subs.delete(cb);
  };
};
export const useHeader = () => useSyncExternalStore(subscribe, () => hs);

/* ------------------------------------------------------------------------------------------- */
/* The Dome's eyes: their own little store, painted straight into the SVG every frame            */

type Eyes = {
  /** 0 closed (the plain logo) to 1 wide open. */
  open: number;
  /** Where the pupils look, -1 left to 1 right. */
  look: number;
  /** The right eye closed for a wink. */
  wink: boolean;
};
let eyes: Eyes = { open: 0, look: 0, wink: false };
const eyeSubs = new Set<() => void>();
export function setEyes(p: Partial<Eyes>) {
  eyes = { ...eyes, ...p };
  eyeSubs.forEach((f) => f());
}

/** The Dome; `t` is where the legs' arches top out: 51 at rest, 61 with the eyes open (shorter legs). */
const domePath = (t: number) =>
  `M22,76 L22,52 A28,28 0 0 1 78,52 L78,76 L63.2,76 L63.2,${t} A3.8,3.8 0 0 0 55.6,${t} L55.6,76 L44.4,76 L44.4,${t} A3.8,3.8 0 0 0 36.8,${t} L36.8,76 Z`;
const EYE_X = [40.6, 59.4];

/**
 * The header logo. At rest it is the plain Dome: the eyes sit under lids in the logo's own orange.
 * The lids lift with the pull; the right one closes on its own for a wink. React renders it once;
 * the eyes are moved by writing the SVG attributes directly.
 */
export function DomeEyes({ size = 28 }: { size?: number }) {
  const id = useId().replace(/:/g, "");
  const body = useRef<SVGPathElement>(null);
  const eyeG = useRef<(SVGGElement | null)[]>([]);
  const pupil = useRef<(SVGCircleElement | null)[]>([]);
  const lid = useRef<(SVGRectElement | null)[]>([]);
  useEffect(() => {
    let cur = { l: 0, r: 0, look: 0 };
    let raf = 0;
    let last = 0;
    const goal = () => ({ l: eyes.open, r: eyes.wink ? 0 : eyes.open, look: eyes.look });
    const paint = () => {
      const open = Math.max(cur.l, cur.r);
      body.current?.setAttribute("d", domePath(51 + 10 * open));
      EYE_X.forEach((cx, i) => {
        const o = i === 0 ? cur.l : cur.r;
        eyeG.current[i]?.setAttribute("visibility", open > 0.01 ? "visible" : "hidden");
        pupil.current[i]?.setAttribute("cx", String(cx + cur.look * 2.3));
        lid.current[i]?.setAttribute("height", String(14 * (1 - o)));
      });
    };
    // Lids close in about 110ms and open in about 170ms (the wink's timings); the pupils glide.
    const step = (now: number) => {
      const dt = Math.min(250, now - last);
      last = now;
      const g = goal();
      const lidTo = (a: number, b: number) => (b > a ? Math.min(b, a + dt / T.winkOpen) : Math.max(b, a - dt / T.winkClose));
      const n = { l: lidTo(cur.l, g.l), r: lidTo(cur.r, g.r), look: cur.look + (g.look - cur.look) * Math.min(1, dt / 90) };
      if (Math.abs(n.look - g.look) < 0.01) n.look = g.look;
      cur = n;
      paint();
      raf = n.l !== g.l || n.r !== g.r || n.look !== g.look ? requestAnimationFrame(step) : 0;
    };
    const onChange = () => {
      if (reducedMotion()) {
        cur = goal();
        paint();
        return;
      }
      if (!raf) {
        last = performance.now();
        raf = requestAnimationFrame(step);
      }
    };
    eyeSubs.add(onChange);
    onChange();
    return () => {
      eyeSubs.delete(onChange);
      cancelAnimationFrame(raf);
    };
  }, []);
  return (
    <svg className="px-dome" width={(size * 60) / 58} height={size} viewBox="20 20 60 58" aria-hidden="true">
      <defs>
        {EYE_X.map((cx, i) => (
          <clipPath key={cx} id={`${id}e${i}`}>
            <circle cx={cx} cy={42} r={6.3} />
          </clipPath>
        ))}
      </defs>
      <path ref={body} d={domePath(51)} fill={BRAND_ORANGE} />
      {EYE_X.map((cx, i) => (
        <g
          key={cx}
          clipPath={`url(#${id}e${i})`}
          visibility="hidden"
          ref={(el) => {
            eyeG.current[i] = el;
          }}
        >
          <circle cx={cx} cy={42} r={6.3} fill="#fff" />
          <circle
            cx={cx}
            cy={42.8}
            r={2.9}
            fill="#1b1c1d"
            ref={(el) => {
              pupil.current[i] = el;
            }}
          />
          <rect
            x={cx - 7}
            y={35}
            width={14}
            height={14}
            fill={BRAND_ORANGE}
            ref={(el) => {
              lid.current[i] = el;
            }}
          />
        </g>
      ))}
    </svg>
  );
}

/** The header pill, there while a sync has something to say: its width eases between texts while the text crossfades. */
export function SortedPill() {
  const h = useHeader();
  const p = h.over;
  const ghost = useRef<HTMLSpanElement>(null);
  const [w, setW] = useState<number | undefined>(undefined);
  useLayoutEffect(() => {
    if (ghost.current) setW(ghost.current.offsetWidth);
  }, [p?.text]);
  if (!p) return null;
  return (
    <span className={`px-sorted ${p.tone}`} style={{ width: w }} aria-live="polite">
      <span className="ghost" ref={ghost} aria-hidden="true">
        {p.text}
      </span>
      <span key={p.text} className="txt">
        {p.text}
      </span>
    </span>
  );
}


/* ------------------------------------------------------------------------------------------- */
/* The band's warp: [day 0..sorted][unsorted gap][future], the gap widened by the pull           */

export type Gap = { su: number; nw: number };
/** The band mid-pull: `k` 0 (the plain clock) to 1 (the widest gap); `hide` empties the gap. `W` is the track's width in px. */
export type Warp = Gap & { k: number; hide: boolean; W: number };

/** Today's unsorted stretch: from the time the day is sorted until (or the Mac's view) to now. */
export function gapOf(view: DayView, now: number): Gap | null {
  if (!view.is_today) return null;
  const d = view.day;
  const nw = Math.max(d.start, Math.min(now, d.end));
  const raw = view.sorted_until ?? view.from_mac_at ?? nw - 30 * MIN;
  return { su: Math.max(d.start, Math.min(raw, nw)), nw };
}

/** Time to percent across the band. With k = 0 it is the plain clock; k = 1 is the widest gap. */
export function warpPct(d: { start: number; end: number }, g: Gap | null, k: number) {
  const len = Math.max(1, d.end - d.start);
  const pct = (t: number) => ((t - d.start) / len) * 100;
  if (!g || k <= 0) return pct;
  const A = pct(g.su);
  const G = pct(g.nw) - A;
  const F = 100 - A - G;
  const G2 = G + (Math.max(G, 50) - G) * k;
  const F2 = F + (Math.min(F, 4) - F) * k;
  const A2 = Math.max(0, 100 - G2 - F2);
  return (t: number) => {
    if (t <= g.su) return g.su > d.start ? (A2 * (t - d.start)) / (g.su - d.start) : 0;
    if (t <= g.nw) return A2 + (g.nw > g.su ? (G2 * (t - g.su)) / (g.nw - g.su) : 0);
    return A2 + G2 + (d.end > g.nw ? (F2 * (Math.min(t, d.end) - g.nw)) / (d.end - g.nw) : 0);
  };
}

/**
 * Paints the warp onto the band the band rendered at rest. Every timed element carries its time in
 * `data-s` (and `data-e` for a stretch); it is moved with `translateX` and stretched with `scaleX`
 * from its resting place, never re-laid out. `data-base` is a transform it keeps (centering). A
 * stretch that crosses into the gap stops at "sorted until" while the gap is empty, so the gap
 * reads as room. Only the hatched gap itself is sized, to keep its stripes straight.
 */
export function paintBand(section: HTMLElement | null, day: { start: number; end: number; length_ms?: number }, w: Warp | null) {
  if (!section) return;
  const track = section.querySelector<HTMLElement>(".track");
  if (!track) return;
  const on = !!w && (w.k > 0.0005 || w.hide);
  track.classList.toggle("warping", on);
  const W = w?.W || track.clientWidth;
  const len = Math.max(1, day.length_ms ?? day.end - day.start);
  const rest = (t: number) => ((t - day.start) / len) * W;
  const f = w ? warpPct(day, w, Math.max(0, Math.min(1, w.k))) : null;
  const to = (t: number) => (f ? (f(t) / 100) * W : rest(t));
  section.querySelectorAll<HTMLElement>("[data-s]").forEach((el) => {
    const base = el.dataset.base ?? "";
    if (!on || !w) {
      el.style.transform = base;
      el.style.opacity = "";
      return;
    }
    const s = Number(el.dataset.s);
    if (el.dataset.e == null || el.dataset.slide != null) {
      el.style.transform = `translate3d(${to(s) - rest(s)}px, 0, 0) ${base}`;
      el.style.opacity = el.dataset.fade != null && w.k > 0 && s > w.nw ? "0" : "";
      return;
    }
    const e = Number(el.dataset.e);
    const end = w.hide && s < w.su && e > w.su ? w.su : e;
    const rw = Math.max(0.5, rest(e) - rest(s));
    const tw = Math.max(0, to(end) - to(s));
    el.style.transform = `translate3d(${to(s) - rest(s)}px, 0, 0) scaleX(${tw / rw})`;
    el.style.opacity = w.hide && s >= w.su ? "0" : "";
  });
  // Hour labels squeezed together by the warp (midnight and 6:00 before a wide gap) would overlap:
  // the later one fades until there is room again.
  if (on && w) {
    let last: number | null = null;
    section.querySelectorAll<HTMLElement>(".hours span[data-s]").forEach((el) => {
      if (el.style.opacity === "0") return;
      const x = to(Number(el.dataset.s));
      if (last != null && x - last < 72) el.style.opacity = "0";
      else last = x;
    });
  }
  const end = section.querySelector<HTMLElement>(".hours .end");
  if (end) end.style.opacity = on && w && w.k > 0 ? "0" : "";
  const gapEl = section.querySelector<HTMLElement>(".px-gap");
  if (gapEl) {
    if (!on || !w) {
      gapEl.style.opacity = "0";
    } else {
      gapEl.style.opacity = "1";
      gapEl.style.left = `${to(w.su)}px`;
      gapEl.style.width = `${Math.max(0, to(w.nw) - to(w.su))}px`;
      gapEl.classList.toggle("open", w.hide);
    }
  }
}

/* ------------------------------------------------------------------------------------------- */
/* The sync, the chips, the cast                                                                 */

type ChipId = "phone" | "mac" | "tv";
type Chip = { id: ChipId; name: string; done: boolean; fail?: boolean };
type CastCat = "work" | "people" | "play";
type Cast = { cat: CastCat; mins: number; lit: boolean };
type Flight = { chip: number; cast: number; delay: number };
type Phase = "idle" | "pull" | "sync" | "hand" | "jump" | "land";

const ART: Record<CastCat, string> = { work: workArt, people: peopleArt, play: playArt };
const CAST_CATS: CastCat[] = ["work", "people", "play"];
/** Which lanes of the day each device fills. */
const LANES: Record<ChipId, string[]> = { mac: ["mac"], phone: ["iphone", "body", "places"], tv: ["tv"] };

const shortName = (n: string) => n.replace(/^.*?['’]s\s+/, "").trim() || n;

function chipsFor(v: DayView): Chip[] {
  const out: Chip[] = [{ id: "phone", name: shortName(v.devices.find((d) => d.kind === "iphone")?.name ?? "iPhone"), done: false }];
  const mac = v.devices.find((d) => d.kind === "mac");
  if (mac || v.from_mac_at != null) out.unshift({ id: "mac", name: shortName(mac?.name ?? "Mac"), done: false });
  const tv = v.devices.find((d) => d.kind === "tv");
  if (tv || v.day.lanes.some((l) => l.id === "tv" && l.segments.length > 0)) out.push({ id: "tv", name: shortName(tv?.name ?? "TV"), done: false });
  return out;
}

/** Milliseconds of `cat` in these segments that fall inside [from, to]. */
const msIn = (segs: { start: number; end: number; category: string }[], cat: string, from: number, to: number) =>
  segs.reduce((a, s) => (s.category === cat ? a + Math.max(0, Math.min(s.end, to) - Math.max(s.start, from)) : a), 0);
const laneMs = (v: DayView, ids: string[], cat: string, from: number, to: number) =>
  v.day.lanes.filter((l) => ids.includes(l.id)).reduce((a, l) => a + msIn(l.segments, cat, from, to), 0);

/**
 * Nudges the sync and waits for the round to finish: true only when a round came back. An error, or
 * no round in 8 s, is false: a Mac that never answers must not get a check mark (a tester, 8 Dec:
 * "mac ✓" while the Mac had not heard from his iPhone for 10 hours).
 */
async function syncRound(): Promise<boolean> {
  const s0 = await md.syncStatus().catch(() => null);
  await md.syncNow().catch(() => undefined);
  const until = Date.now() + 8000;
  while (Date.now() < until) {
    await sleep(400);
    const s = await md.syncStatus().catch(() => null);
    if (!s) continue;
    // A round that finished without reaching the Mac still stamps last_sync, with the reason in
    // last_error (unreachable, a key problem): that round is a failure too.
    if (s.last_sync != null && s.last_sync !== s0?.last_sync) return !s.last_error;
    if (s.last_error && s.last_error !== s0?.last_error) return false;
  }
  // No round finished in time: the Mac did not answer.
  return false;
}

const ChipIcon = ({ id }: { id: ChipId }) => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    {id === "mac" && (
      <>
        <rect x="4" y="5" width="16" height="11" rx="1.8" />
        <path d="M2 19h20" />
      </>
    )}
    {id === "phone" && (
      <>
        <rect x="7" y="2.5" width="10" height="19" rx="2.4" />
        <path d="M11 18.5h2" />
      </>
    )}
    {id === "tv" && (
      <>
        <rect x="2.5" y="5" width="19" height="12.5" rx="1.8" />
        <path d="M8 21h8" />
      </>
    )}
  </svg>
);

/**
 * The pull on the day page. `busy` is set while a sync is on stage, so the page's own refreshes
 * wait and the new blocks arrive with the cast.

/**
 * The pull on the day page. `busy` is set while a sync is on stage, so the page's own refreshes
 * wait and the new blocks arrive with the cast. Returns the refs to put on the page (`wrapRef`, the
 * content the finger moves) and on the band (`bandRef`), the room above the band (`space`), and
 * `repaint`, which the band calls after it renders so a new day keeps the warp.
 */
export function usePullCast({
  view,
  date,
  setView,
  onDone,
  busy,
  trackRef,
  enabled,
}: {
  view: DayView | null;
  date: string;
  setView: (v: DayView) => void;
  onDone: () => void;
  busy: RefObject<boolean>;
  trackRef: RefObject<HTMLDivElement | null>;
  enabled: boolean;
}) {
  const [phase, setPhase] = useState<Phase>("idle");
  const [chips, setChips] = useState<Chip[]>([]);
  const [cast, setCast] = useState<Cast[]>([]);
  const [flights, setFlights] = useState<Flight[]>([]);
  const viewRef = useRef(view);
  viewRef.current = view;
  const enabledRef = useRef(enabled);
  enabledRef.current = enabled;
  const alive = useRef(true);
  /** True from the finger's claim until the band is back at rest. */
  const holding = useRef(false);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      if (holding.current) {
        holding.current = false;
        gesture.end();
      }
    };
  }, []);

  const wrapRef = useRef<HTMLDivElement>(null);
  const bandRef = useRef<HTMLElement | null>(null);
  const spaceRef = useRef<HTMLDivElement>(null);
  const chipRow = useRef<HTMLDivElement>(null);
  const castRow = useRef<HTMLDivElement>(null);
  const chipEls = useRef<(HTMLSpanElement | null)[]>([]);
  const charEls = useRef<(HTMLSpanElement | null)[]>([]);
  const dotEls = useRef<(HTMLElement | null)[]>([]);
  const chipPos = useRef<{ x: number; y: number }[]>([]);

  // The pull's live values, written to the page directly.
  const pullPx = useRef(0);
  const warp = useRef<Warp | null>(null);
  const stopAnim = useRef<() => void>(() => undefined);
  const paint = () => {
    const v = viewRef.current;
    if (v) paintBand(bandRef.current, v.day, warp.current);
  };
  const setPull = (px: number) => {
    pullPx.current = px;
    const el = wrapRef.current;
    if (el) el.style.transform = Math.abs(px) > 0.05 ? `translate3d(0, ${px}px, 0)` : "";
  };
  const setK = (k: number) => {
    if (!warp.current) return;
    warp.current = { ...warp.current, k };
    paint();
  };
  /** Springs the page to `px` and the band to `k` together, from the finger's speed (px/s). */
  const glide = (px: number, k: number, velocity: number, opts: { stiffness?: number; damping?: number } = {}) =>
    new Promise<void>((resolve) => {
      stopAnim.current();
      const p0 = pullPx.current;
      const k0 = warp.current?.k ?? 0;
      const span = px - p0;
      stopAnim.current = spring({
        from: 0,
        to: 1,
        velocity: Math.abs(span) > 1 ? velocity / span : 0,
        precision: 0.002,
        ...opts,
        onUpdate: (t) => {
          // The page may overshoot home by a few px: that give is the spring you feel.
          setPull(p0 + span * t);
          setK(Math.max(0, Math.min(1, k0 + (k - k0) * t)));
        },
        onDone: resolve,
      });
    });
  /** The band and the page are back at rest: hand the page back to its own refreshes. */
  const rest = () => {
    warp.current = null;
    paint();
    setPull(0);
    if (holding.current) {
      holding.current = false;
      gesture.end();
    }
  };

  const release = useCallback(
    async (velocity: number) => {
      const before = viewRef.current;
      if (!before) return;
      busy.current = true;
      const reduced = reducedMotion();
      setPhase("sync");
      void glide(HOLD, 1, velocity, CATCH);
      setEyes({ open: 1, look: 0 });
      setHeader({ over: null });
      const list = chipsFor(before);
      setChips(list);
      const t0 = Date.now();
      const done = async (id: ChipId, fail = false) => {
        const wait = MIN_SPIN - (Date.now() - t0);
        if (wait > 0) await sleep(wait);
        if (!alive.current) return;
        setChips((cs) => cs.map((c) => (c.id === id ? { ...c, done: !fail, fail } : c)));
        // The Dome glances at the device that just checked in.
        const i = list.findIndex((c) => c.id === id);
        setEyes({ look: list.length < 2 ? 0 : -1 + (2 * i) / (list.length - 1) });
      };
      const phoneP = md
        .refreshPhone()
        .catch(() => undefined)
        .then(() => done("phone"));
      const macP = list.some((c) => c.id !== "phone")
        ? syncRound().then(async (ok) => {
            if (list.some((c) => c.id === "mac")) await done("mac", !ok);
            if (list.some((c) => c.id === "tv")) {
              await sleep(180);
              await done("tv", !ok);
            }
            return ok;
          })
        : Promise.resolve(true);
      const [, ok] = await Promise.all([phoneP, macP]);
      const after = await md.day(date).catch(() => null);
      if (!alive.current) return;

      const finish = async () => {
        setChips([]);
        setCast([]);
        setFlights([]);
        setEyes({ open: 0, look: 0, wink: false });
        if (warp.current) warp.current = { ...warp.current, hide: false };
        await glide(0, 0, 0, SETTLE);
        if (!alive.current) return;
        rest();
        setPhase("idle");
        busy.current = false;
        onDone();
      };
      const flash = (p: HeaderPill, ms: number) => {
        setHeader({ over: p });
        window.setTimeout(() => {
          if (hs.over?.text === p.text) setHeader({ over: null });
        }, ms);
      };

      if (!ok || !after) {
        if (after) setView(after);
        flash({ text: "Couldn't sync", tone: "fail" }, 2000);
        await finish();
        return;
      }

      // The cast carries the unsorted stretch: the minutes from "sorted until" to now, per category, as
      // they stand after the sync. Diffing the day before and after alone almost never shows anyone on
      // a real phone, because the page already refreshes itself every minute and on every Mac sync.
      const win = gapOf(before, t0);
      const winEnd = Date.now();
      const deltas = win ? CAST_CATS.map((cat) => ({ cat, ms: msIn(after.day.ribbon, cat, win.su, winEnd) })).filter((x) => x.ms >= MIN) : [];
      const sortedGain = before.sorted_until != null && after.sorted_until != null ? Math.round((after.sorted_until - before.sorted_until) / MIN) : 0;
      // What the sync itself brought in, for the pill: the day's tracked time before and after.
      const tracked = (v: DayView) => CAST_CATS.reduce((a, cat) => a + msIn(v.day.ribbon, cat, v.day.start, v.day.end), 0);
      const newMin = Math.round((tracked(after) - tracked(before)) / MIN);
      const wink = () => {
        window.setTimeout(() => setEyes({ wink: true }), 150);
        window.setTimeout(() => setEyes({ wink: false }), 150 + T.winkClose + T.winkHold);
      };
      const tell = () => {
        if (sortedGain <= 0 && newMin <= 0) return flash({ text: "Up to date", tone: "idle" }, 1600);
        setHeader({ over: { text: sortedGain > 0 ? `+${sortedGain} min sorted` : `+${newMin} min synced`, tone: "solid" } });
        wink();
        window.setTimeout(() => setHeader({ over: { text: "Up to date", tone: "solid" } }), 2000);
        window.setTimeout(() => setHeader({ over: null }), 3200);
      };

      dbg(`synced ok=${ok} cast=${deltas.map((x) => `${x.cat}:${Math.round(x.ms / MIN)}m`).join(",") || "none"} su=${win ? new Date(win.su).toTimeString().slice(0, 5) : "-"} sortedGain=${sortedGain} newMin=${newMin} reduce=${reduced}`);
      // Reduce Motion: the same cast, told with fades only. The chips give way, the characters
      // fade in already lit with their minutes, then fade out as the new blocks appear.
      if (reduced && deltas.length > 0 && before.is_today) {
        setChips([]);
        setCast(deltas.map((x) => ({ cat: x.cat, mins: Math.round(x.ms / MIN), lit: true })));
        setPhase("hand");
        await sleep(1600);
        if (!alive.current) return;
        setCast([]);
        setView(after);
        setPhase("land");
        tell();
        await finish();
        return;
      }
      // Nothing new, or a past day: no cast, the blocks simply swap in.
      if (deltas.length === 0 || !before.is_today) {
        setView(after);
        tell();
        await finish();
        return;
      }

      // Handoff: the chips fade up, the cast pops in greyed out, the minutes fly from the devices.
      const sources = (cat: CastCat) => {
        const got = win ? list.map((c, i) => ({ i, ms: laneMs(after, LANES[c.id], cat, win.su, winEnd) })).filter((x) => x.ms > 0) : [];
        if (got.length) return got.map((x) => x.i);
        const mac = list.findIndex((c) => c.id === "mac");
        return [mac >= 0 ? mac : 0];
      };
      const fl: Flight[] = [];
      deltas.forEach((dlt, ci) => sources(dlt.cat).forEach((chip) => fl.push({ chip, cast: ci, delay: fl.length * T.stagger })));
      setCast(deltas.map((x) => ({ cat: x.cat, mins: Math.round(x.ms / MIN), lit: false })));
      setFlights(fl);
      setPhase("hand");
      deltas.forEach((_, ci) => {
        const last = Math.max(...fl.filter((f) => f.cast === ci).map((f) => f.delay));
        window.setTimeout(() => setCast((cs) => cs.map((c, j) => (j === ci ? { ...c, lit: true } : c))), T.pop + last + 2 * T.dotGap + T.flight);
      });
      await sleep(T.pop + Math.max(...fl.map((f) => f.delay)) + 2 * T.dotGap + T.flight + 380);
      if (!alive.current) return;

      // Everyone jumps into the gap at once; the real blocks land there.
      setPhase("jump");
      await sleep(T.jump);
      if (!alive.current) return;
      setCast([]);
      setFlights([]);
      setChips([]);
      // The new day renders straight into the widened gap (the band repaints it before paint).
      if (warp.current) warp.current = { ...warp.current, hide: false };
      setView(after);
      setPhase("land");
      tell();
      await sleep(240);
      if (!alive.current) return;
      // The band eases back to the clock, the room above it closes.
      setEyes({ open: 0, look: 0 });
      await glide(0, 0, 0, SETTLE);
      if (!alive.current) return;
      rest();
      setPhase("idle");
      busy.current = false;
      onDone();
      // eslint-disable-next-line react-hooks/exhaustive-deps
    },
    [busy, date, onDone, setView],
  );
  const releaseRef = useRef(release);
  releaseRef.current = release;

  // The finger. Native listeners, not React's: a touchmove can stop iOS from scrolling (and
  // rubber-banding) the page only if it is cancelled, and only if the first move is, so the pull
  // decides on that first move. Every move after writes transforms and nothing else.
  useEffect(() => {
    const el = wrapRef.current;
    if (!el) return;
    let s: { x: number; y: number; claimed: boolean | null; dy: number } | null = null;
    const vt = velocityTracker();
    const onStart = (e: TouchEvent) => {
      s = null;
      if (enabledRef.current) dbg(`touchstart scrollY=${Math.round(window.scrollY)} busy=${busy.current} reduce=${reducedMotion()}`);
      if (!enabledRef.current || busy.current || e.touches.length !== 1 || window.scrollY > 0 || !viewRef.current) return;
      const t = e.target as HTMLElement;
      if (t.closest("input, textarea, .track")) return;
      s = { x: e.touches[0].clientX, y: e.touches[0].clientY, claimed: null, dy: 0 };
    };
    const onMove = (e: TouchEvent) => {
      if (!s) return;
      const dx = e.touches[0].clientX - s.x;
      const dy = e.touches[0].clientY - s.y;
      if (s.claimed === null) {
        dbg(`first move dx=${Math.round(dx)} dy=${Math.round(dy)} scrollY=${Math.round(window.scrollY)} cancelable=${e.cancelable}`);
        if (dy > 0 && dy >= Math.abs(dx) && window.scrollY <= 0) {
          s.claimed = true;
          stopAnim.current();
          holding.current = true;
          gesture.start();
          const v = viewRef.current!;
          const g = gapOf(v, Date.now());
          const W = trackRef.current?.clientWidth ?? 0;
          warp.current = g && W ? { ...g, k: 0, hide: !reducedMotion(), W } : null;
          vt.reset();
        } else {
          s = null;
          return;
        }
      }
      e.preventDefault();
      s.dy = Math.max(0, dy);
      const px = rubber(s.dy, STRETCH);
      vt.add(px);
      setPull(px);
      const k = Math.min(1, s.dy / TRIGGER);
      setK(reducedMotion() ? 0 : k);
      setEyes({ open: k });
    };
    const onEnd = () => {
      const g = s;
      s = null;
      if (!g?.claimed) return;
      dbg(`release dy=${Math.round(g.dy)} v=${Math.round(vt.get())} sync=${g.dy >= TRIGGER}`);
      if (g.dy >= TRIGGER) {
        void releaseRef.current(vt.get());
        return;
      }
      setEyes({ open: 0 });
      void glide(0, 0, vt.get()).then(() => {
        if (!busy.current) rest();
      });
    };
    el.addEventListener("touchstart", onStart, { passive: true });
    el.addEventListener("touchmove", onMove, { passive: false });
    el.addEventListener("touchend", onEnd);
    el.addEventListener("touchcancel", onEnd);
    return () => {
      el.removeEventListener("touchstart", onStart);
      el.removeEventListener("touchmove", onMove);
      el.removeEventListener("touchend", onEnd);
      el.removeEventListener("touchcancel", onEnd);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view == null]);

  // Where each chip sits, kept from before the chips fade so the minutes can leave from there.
  useLayoutEffect(() => {
    const row = chipRow.current;
    if (!row || !chips.length) return;
    chipPos.current = chips.map((_, i) => {
      const el = chipEls.current[i];
      return el ? { x: row.offsetLeft + el.offsetLeft + el.offsetWidth / 2, y: row.offsetTop + el.offsetTop + el.offsetHeight / 2 } : { x: 0, y: 0 };
    });
  }, [chips]);

  const charCenter = (i: number) => {
    const row = castRow.current;
    const el = charEls.current[i];
    if (!row || !el) return null;
    return { x: row.offsetLeft + el.offsetLeft + el.offsetWidth / 2, y: row.offsetTop + el.offsetTop + el.offsetHeight / 2 };
  };

  // The minutes fly: small dots from each device to the categories its minutes went to.
  useLayoutEffect(() => {
    if (phase !== "hand") return;
    const anims: Animation[] = [];
    flights.forEach((f, i) => {
      const a = chipPos.current[f.chip];
      const b = charCenter(f.cast);
      if (!a || !b) return;
      const mx = (a.x + b.x) / 2;
      const my = Math.min(a.y, b.y) - 20;
      for (let j = 0; j < 3; j++) {
        const el = dotEls.current[i * 3 + j];
        if (!el?.animate) continue;
        anims.push(
          el.animate(
            [
              { transform: `translate(${a.x}px, ${a.y}px) scale(.5)`, opacity: 0 },
              { transform: `translate(${a.x}px, ${a.y}px) scale(1)`, opacity: 1, offset: 0.08 },
              { transform: `translate(${mx}px, ${my}px) scale(1)`, opacity: 1, offset: 0.5 },
              { transform: `translate(${b.x}px, ${b.y}px) scale(.4)`, opacity: 0 },
            ],
            { duration: T.flight, delay: T.pop + f.delay + j * T.dotGap, easing: "cubic-bezier(.45, 0, .3, 1)", fill: "both" },
          ),
        );
      }
    });
    return () => anims.forEach((x) => x.cancel());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [phase, flights]);

  // The jump: every character arcs into the middle of the gap and is gone.
  useLayoutEffect(() => {
    if (phase !== "jump") return;
    const sp = spaceRef.current;
    const tr = trackRef.current;
    const v = viewRef.current;
    const w = warp.current;
    if (!sp || !tr || !v || !w) return;
    const s = sp.getBoundingClientRect();
    const t = tr.getBoundingClientRect();
    const at = warpPct(v.day, w, 1)((w.su + w.nw) / 2);
    const x = t.left - s.left + (t.width * at) / 100;
    const y = t.top - s.top + t.height / 2;
    const anims: Animation[] = [];
    cast.forEach((_, i) => {
      const el = charEls.current[i];
      const c = charCenter(i);
      if (!el?.animate || !c) return;
      const dx = x - c.x;
      const dy = y - c.y;
      anims.push(
        el.animate(
          [
            { transform: "translate(0, 0) scale(1)", opacity: 1 },
            { transform: `translate(${dx * 0.45}px, ${Math.min(0, dy * 0.2) - 34}px) scale(.95)`, opacity: 1, offset: 0.45 },
            { transform: `translate(${dx}px, ${dy}px) scale(.3)`, opacity: 0 },
          ],
          { duration: T.jump, easing: "cubic-bezier(.33, 0, .45, 1)", fill: "forwards" },
        ),
      );
    });
    return () => anims.forEach((a) => a.cancel());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [phase]);

  const handing = phase === "hand" || phase === "jump";
  const space = (
    <div className={`px-pull ${phase}`} ref={spaceRef} style={{ height: HOLD, top: -HOLD }} aria-live="polite">
      {chips.length > 0 && (
        <div className={`px-chips${handing ? " gone" : ""}`} ref={chipRow}>
          {chips.map((c, i) => (
            <span
              key={c.id}
              className={`px-chip${c.done ? " done" : ""}${c.fail ? " fail" : ""}`}
              ref={(el) => {
                chipEls.current[i] = el;
              }}
            >
              <ChipIcon id={c.id} />
              <span className="n">{c.name}</span>
              <i className="st" aria-label={c.fail ? "not reached" : c.done ? "synced" : "syncing"} />
            </span>
          ))}
        </div>
      )}
      {cast.length > 0 && (
        <div className="px-cast" ref={castRow}>
          {cast.map((c, i) => (
            <span
              key={c.cat}
              className={`px-char ${c.cat}${c.lit ? " lit" : ""}`}
              style={{ animationDelay: `${i * 60}ms` }}
              ref={(el) => {
                charEls.current[i] = el;
              }}
            >
              <img src={ART[c.cat]} alt={c.cat} />
              <b>+{c.mins}m</b>
            </span>
          ))}
        </div>
      )}
      {phase === "hand" &&
        flights.flatMap((f, i) =>
          [0, 1, 2].map((j) => (
            <i
              key={`${i}.${j}`}
              className={`px-dot ${cast[f.cast]?.cat ?? ""}`}
              ref={(el) => {
                dotEls.current[i * 3 + j] = el;
              }}
            />
          )),
        )}
    </div>
  );

  return { wrapRef, bandRef, space, repaint: paint, phase, active: phase !== "idle" };
}
