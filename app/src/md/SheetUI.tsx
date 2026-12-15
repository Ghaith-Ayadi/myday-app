import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";

const reduced = () => typeof window !== "undefined" && !!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

/** iOS sheet curve. Open a little slower than close, as UIKit does. */
const EASE = "cubic-bezier(0.32, 0.72, 0, 1)";
const OPEN_MS = 400;
const CLOSE_MS = 300;
/** How long a close takes before the sheet unmounts (with a little slack). */
export const sheetMs = () => (reduced() ? 200 : CLOSE_MS) + 40;

/**
 * State for a bottom sheet that animates out before it unmounts: `open(v)` shows it, `close()`
 * plays the slide down and then clears the value.
 */
export function useSheet<T>() {
  const [value, setValue] = useState<T | null>(null);
  const [closing, setClosing] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  const closingRef = useRef(false);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  return {
    value,
    closing,
    open: (v: T) => {
      window.clearTimeout(timer.current);
      closingRef.current = false;
      setClosing(false);
      setValue(v);
    },
    /** Replace the value without animating (e.g. a rename). */
    set: setValue,
    close: () => {
      if (closingRef.current) return;
      closingRef.current = true;
      setClosing(true);
      timer.current = window.setTimeout(() => {
        closingRef.current = false;
        setValue(null);
        setClosing(false);
      }, sheetMs());
    },
  };
}

/** The sheet's current vertical offset in px. */
function currentY(el: HTMLElement) {
  return new DOMMatrixReadOnly(getComputedStyle(el).transform).m42 || 0;
}

/** Sheet events in the app log (read with `devicectl ... --console`); off with localStorage.mydaySheetDebug = "0". */
function dbg(msg: string) {
  try {
    if (localStorage.getItem("mydaySheetDebug") === "0") return;
  } catch {
    /* no storage */
  }
  console.error(`[sheet] ${msg}`);
}

/**
 * Moves an element with a CSS transition, the way WebKit animates most reliably: jump to `from`
 * with transitions off, force a layout, then turn the transition on and set `to`.
 */
function move(el: HTMLElement, prop: "transform" | "opacity", from: string, to: string, ms: number) {
  el.style.transition = "none";
  el.style[prop] = from;
  void el.offsetHeight;
  el.style.transition = `${prop} ${ms}ms ${EASE}`;
  el.style[prop] = to;
}

const ty = (px: number) => `translate3d(0, ${px}px, 0)`;

/**
 * A bottom sheet in the iOS manner, rendered into <body> (away from scroll containers and the
 * pull-to-refresh handler). Only the sheet container's transform and the backdrop's opacity
 * change, written straight to the elements: the content is never moved or re-laid-out and no React
 * state changes while you drag. Drag the handle or header, or the content when it is scrolled to
 * the top: it follows the finger 1:1 (rubber band above the top); a flick or more than 30% down
 * closes, otherwise it springs back. Reduced motion: fades only.
 */
export function BottomSheet({
  closing,
  onClose,
  label,
  className = "",
  children,
  footer,
}: {
  closing: boolean;
  onClose: () => void;
  label: string;
  className?: string;
  children: ReactNode;
  footer?: ReactNode;
}) {
  const sheet = useRef<HTMLDivElement>(null);
  const scrim = useRef<HTMLDivElement>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  // Open: start below the screen, then slide up. Runs before paint, so it never flashes.
  useLayoutEffect(() => {
    const el = sheet.current;
    const sc = scrim.current;
    if (!el || !sc) return;
    if (reduced()) {
      // Reduce Motion: in place at once (the stylesheet starts it below the screen), then fade.
      el.style.transform = ty(0);
      move(el, "opacity", "0", "1", 200);
      move(sc, "opacity", "0", "1", 200);
      dbg("open (reduced motion)");
    } else {
      const h = el.getBoundingClientRect().height || window.innerHeight;
      move(el, "transform", ty(h), ty(0), OPEN_MS);
      move(sc, "opacity", "0", "1", OPEN_MS);
      dbg(`open h=${Math.round(h)}`);
    }
    // Failsafe: a sheet can never stay hidden. If it is not in place after the slide, snap it.
    const failsafe = window.setTimeout(() => {
      if (!sheet.current || sheet.current.dataset.closing === "1") return;
      const y = currentY(sheet.current);
      const op = Number(getComputedStyle(sheet.current).opacity);
      if (Math.abs(y) > 1 || op < 0.99) {
        dbg(`failsafe snap y=${Math.round(y)} opacity=${op}`);
        sheet.current.style.transition = "none";
        sheet.current.style.transform = ty(0);
        sheet.current.style.opacity = "1";
        if (scrim.current) {
          scrim.current.style.transition = "none";
          scrim.current.style.opacity = "1";
        }
      }
    }, OPEN_MS + 200);
    const prev = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    return () => {
      window.clearTimeout(failsafe);
      document.body.style.overflow = prev;
    };
  }, []);

  // Close: from wherever the sheet is (mid-drag included) down past the bottom.
  useEffect(() => {
    const el = sheet.current;
    const sc = scrim.current;
    if (!closing || !el || !sc) return;
    el.dataset.closing = "1";
    if (reduced()) {
      move(el, "opacity", getComputedStyle(el).opacity, "0", 200);
      move(sc, "opacity", getComputedStyle(sc).opacity, "0", 200);
      return;
    }
    const y = currentY(el);
    const h = el.getBoundingClientRect().height || window.innerHeight;
    move(el, "transform", ty(y), ty(h + 40), CLOSE_MS);
    move(sc, "opacity", getComputedStyle(sc).opacity, "0", CLOSE_MS);
    dbg(`close from y=${Math.round(y)}`);
  }, [closing]);

  // Drag. Touch events, not pointer events: WKWebView lets a touchmove stop native scrolling only
  // if the gesture's first move is cancelled, so the sheet decides on that first move.
  useEffect(() => {
    const el = sheet.current;
    const sc = scrim.current;
    if (!el || !sc) return;
    type Drag = { y0: number; last: number; t: number; v: number; state: "maybe" | "drag" | "scroll"; scroller: HTMLElement | null; handle: boolean; h: number };
    let d: Drag | null = null;
    const onStart = (e: TouchEvent) => {
      const t = e.target as HTMLElement;
      if (e.touches.length !== 1 || t.closest("input, textarea, select")) return;
      const handle = !!t.closest("[data-sheet-drag]");
      const y = e.touches[0].clientY;
      d = { y0: y, last: y, t: performance.now(), v: 0, state: "maybe", scroller: handle ? null : (t.closest(".m-sheet-body, .m-bd-scroll") as HTMLElement | null), handle, h: el.getBoundingClientRect().height || 1 };
    };
    const onMove = (e: TouchEvent) => {
      if (!d || d.state === "scroll" || el.dataset.closing === "1") return;
      const y = e.touches[0].clientY;
      if (d.state === "maybe") {
        const down = y - d.y0 > 0;
        const atTop = !d.scroller || d.scroller.scrollTop <= 0;
        if (d.handle || (atTop && down)) {
          d.state = "drag";
          // Freeze where it is: no transition while the finger leads.
          const at = currentY(el);
          el.style.transition = "none";
          sc.style.transition = "none";
          el.style.transform = ty(at);
          d.y0 = y - at;
          dbg("drag start");
        } else {
          d.state = "scroll";
          return;
        }
      }
      e.preventDefault();
      const now = performance.now();
      d.v = (y - d.last) / Math.max(1, now - d.t);
      d.last = y;
      d.t = now;
      const raw = y - d.y0;
      const offset = raw >= 0 ? raw : -Math.sqrt(-raw) * 3;
      el.style.transform = ty(offset);
      sc.style.opacity = String(Math.max(0, 1 - Math.max(0, offset) / d.h));
    };
    const onEnd = () => {
      if (!d) return;
      const g = d;
      d = null;
      if (g.state !== "drag") return;
      const y = currentY(el);
      dbg(`drag end y=${Math.round(y)} v=${g.v.toFixed(2)}`);
      if (y > g.h * 0.3 || g.v > 0.5) {
        onCloseRef.current();
      } else {
        move(el, "transform", ty(y), ty(0), 350);
        move(sc, "opacity", sc.style.opacity || "1", "1", 350);
      }
    };
    // The page under the scrim stays still: iOS rubber-bands the page now, and a drag on the scrim
    // would otherwise scroll it.
    const still = (e: TouchEvent) => e.preventDefault();
    sc.addEventListener("touchmove", still, { passive: false });
    el.addEventListener("touchstart", onStart, { passive: true });
    el.addEventListener("touchmove", onMove, { passive: false });
    el.addEventListener("touchend", onEnd);
    el.addEventListener("touchcancel", onEnd);
    return () => {
      sc.removeEventListener("touchmove", still);
      el.removeEventListener("touchstart", onStart);
      el.removeEventListener("touchmove", onMove);
      el.removeEventListener("touchend", onEnd);
      el.removeEventListener("touchcancel", onEnd);
    };
  }, []);

  return createPortal(
    <div className="m-sheet-wrap">
      <div ref={scrim} className="m-sheet-scrim" onClick={() => onCloseRef.current()} />
      <div ref={sheet} className={`m-sheet ${className}`} role="dialog" aria-modal="true" aria-label={label}>
        {children}
        {footer}
      </div>
    </div>,
    document.body,
  );
}

/** The grab handle at the top of a sheet; drag it down to close. */
export function Grab() {
  return <div className="m-sheet-grab" data-sheet-drag aria-hidden="true" />;
}
