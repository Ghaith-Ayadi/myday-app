/**
 * Motion on the iPhone, done the way WebKit keeps it smooth: a gesture writes `transform` straight
 * to the element on every move (no React state, no layout), and a release hands the finger's speed
 * to a spring, so a flick travels and a slow drag settles. React renders only when a gesture ends.
 *
 * `gesture` counts the gestures under way: the page's own reloads wait for them (`whenIdle`), so a
 * sync landing mid-swipe never re-renders the page under the finger.
 */

let active = 0;
let waiting: (() => void)[] = [];

export const gesture = {
  start() {
    active++;
  },
  end() {
    active = Math.max(0, active - 1);
    if (active === 0 && waiting.length) {
      const run = waiting;
      waiting = [];
      // After the frame that ends the gesture, so its last write is on screen first.
      requestAnimationFrame(() => run.forEach((f) => f()));
    }
  },
  get busy() {
    return active > 0;
  },
};

/** Runs `fn` now, or once no gesture is under way. Several waits for the same function run it once. */
export function whenIdle(fn: () => void) {
  if (active === 0) return fn();
  if (!waiting.includes(fn)) waiting.push(fn);
}

export const reducedMotion = () => typeof window !== "undefined" && !!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

/** Finger speed from the last ~100ms of moves, in px per second. */
export function velocityTracker() {
  let pts: { t: number; x: number }[] = [];
  return {
    reset() {
      pts = [];
    },
    add(x: number) {
      const t = performance.now();
      pts.push({ t, x });
      while (pts.length > 2 && t - pts[0].t > 100) pts.shift();
    },
    get() {
      if (pts.length < 2) return 0;
      const a = pts[0];
      const b = pts[pts.length - 1];
      const dt = b.t - a.t;
      return dt > 0 ? ((b.x - a.x) / dt) * 1000 : 0;
    },
  };
}

export type SpringOpts = {
  from: number;
  to: number;
  /** Starting speed in units per second (the finger's, for a release). */
  velocity?: number;
  /** iOS-like defaults: quick, a touch of overshoot on a fast release, none on a slow one. */
  stiffness?: number;
  damping?: number;
  /** Settles when within this of `to` and slower than ten of these per second. */
  precision?: number;
  onUpdate: (x: number) => void;
  onDone?: () => void;
};

/**
 * A damped spring stepped once per frame. Returns a stop function; stopping leaves the value where
 * it is (a new gesture picks it up from there).
 */
export function spring({ from, to, velocity = 0, stiffness = 380, damping = 34, precision = 0.5, onUpdate, onDone }: SpringOpts) {
  if (reducedMotion()) {
    onUpdate(to);
    onDone?.();
    return () => undefined;
  }
  let x = from;
  let v = velocity;
  let last = performance.now();
  let raf = 0;
  let stopped = false;
  const step = (now: number) => {
    if (stopped) return;
    // Small fixed steps keep a stiff spring stable even when a frame comes late.
    let dt = Math.min(0.064, (now - last) / 1000);
    last = now;
    while (dt > 0) {
      const h = Math.min(dt, 1 / 240);
      const a = -stiffness * (x - to) - damping * v;
      v += a * h;
      x += v * h;
      dt -= h;
    }
    if (Math.abs(x - to) < precision && Math.abs(v) < precision * 10) {
      onUpdate(to);
      onDone?.();
      return;
    }
    onUpdate(x);
    raf = requestAnimationFrame(step);
  };
  raf = requestAnimationFrame(step);
  return () => {
    stopped = true;
    cancelAnimationFrame(raf);
  };
}

/** iOS's rubber band: the further past the edge, the less each point of finger travel moves it. */
export const rubber = (d: number, dim: number, c = 0.55) => (d <= 0 ? 0 : (1 - 1 / ((d * c) / dim + 1)) * dim);
