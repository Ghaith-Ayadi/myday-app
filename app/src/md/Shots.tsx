import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { md, type Shot } from "./api";
import { errText, hhmm } from "./ui";

/** A thumbnail that loads only once it scrolls into view. */
export function Thumb({ shot, onOpen, w = 128, label = true }: { shot: Shot; onOpen: () => void; w?: number; label?: boolean }) {
  const ref = useRef<HTMLButtonElement>(null);
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    let alive = true;
    const io = new IntersectionObserver(
      (es) => {
        if (es.some((e) => e.isIntersecting)) {
          io.disconnect();
          md.screenshotThumb(shot.path).then((s) => alive && setSrc(s));
        }
      },
      { rootMargin: "200px" },
    );
    io.observe(el);
    return () => {
      alive = false;
      io.disconnect();
    };
  }, [shot.path]);
  return (
    <button ref={ref} className="m-shot" style={{ width: w }} onClick={onOpen} aria-label={`Screenshot at ${hhmm(shot.at)}`}>
      {src && <img src={src} alt="" loading="lazy" />}
      {label && <span>{hhmm(shot.at)}</span>}
    </button>
  );
}

/**
 * Full size, with earlier and later (arrow keys), the OCR text and delete. Esc closes only the
 * lightbox. `head` adds a line above the picture (the side panel puts the app, title and label there).
 */
export function Lightbox({ shots, index, onClose, onDeleted, head }: { shots: Shot[]; index: number; onClose: () => void; onDeleted: (path: string) => void; head?: (shot: Shot) => ReactNode }) {
  const [i, setI] = useState(index);
  const [src, setSrc] = useState<string | null>(null);
  const [confirm, setConfirm] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const shot = shots[Math.min(i, shots.length - 1)];
  useEffect(() => {
    if (!shot) return;
    let alive = true;
    setSrc(null);
    setConfirm(false);
    md.screenshotThumb(shot.path).then((t) => alive && setSrc((s) => s ?? t));
    md.screenshotData(shot.path).then((s) => alive && s && setSrc(s));
    return () => {
      alive = false;
    };
  }, [shot?.path]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // A menu opened from the lightbox (the label pill) closes first.
      if (e.key === "Escape" && document.querySelector(".sp-menu")) return;
      if (e.key === "Escape") onClose();
      else if (e.key === "ArrowLeft") setI((x) => Math.max(0, x - 1));
      else if (e.key === "ArrowRight") setI((x) => Math.min(shots.length - 1, x + 1));
      else return;
      // Keep panels and the Day window's arrow keys out of it.
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onClose, shots.length]);
  if (!shot) return null;
  const del = async () => {
    try {
      await md.deleteScreenshot(shot.path);
      onDeleted(shot.path);
      if (shots.length <= 1) onClose();
      else setI((x) => Math.min(x, shots.length - 2));
    } catch (e) {
      setErr(errText(e));
    }
  };
  // A portal to <body>, so the modal centers on the window whatever panel it was opened from.
  return createPortal(
    <div className="m-lightbox" onClick={(e) => e.target === e.currentTarget && onClose()}>
      <div className="m-lb-card" role="dialog" aria-modal="true" aria-label="Screenshot">
        {head?.(shot)}
        <div className="m-lb-img">{src ? <img src={src} alt={`Screenshot at ${hhmm(shot.at)}`} /> : <div className="m-empty">Loading...</div>}</div>
        <div className="m-lb-bar">
          <button className="m-btn sm" disabled={i === 0} onClick={() => setI(i - 1)}>
            ‹ Earlier
          </button>
          <span className="m-num">{hhmm(shot.at)}</span>
          <span className="m-muted m-small">
            {i + 1} of {shots.length}
          </span>
          <button className="m-btn sm" disabled={i >= shots.length - 1} onClick={() => setI(i + 1)}>
            Later ›
          </button>
          <span style={{ marginLeft: "auto" }} />
          {confirm ? (
            <>
              <span className="m-small">Delete this screenshot? It cannot be undone.</span>
              <button className="m-btn sm danger" onClick={del}>
                Delete
              </button>
              <button className="m-btn ghost sm" onClick={() => setConfirm(false)}>
                Cancel
              </button>
            </>
          ) : (
            <button className="m-btn ghost sm" onClick={() => setConfirm(true)}>
              Delete this screenshot
            </button>
          )}
          <button className="m-btn ghost sm" onClick={onClose}>
            Close
          </button>
        </div>
        {shot.text && (
          <details className="m-ocr" style={{ margin: "0 14px 12px" }}>
            <summary>Text read on screen</summary>
            {shot.text}
          </details>
        )}
        {err && <div className="m-err" style={{ margin: "0 14px 12px" }}>{err}</div>}
      </div>
    </div>,
    document.body,
  );
}

/** The screenshots of a range: loaded once, with a lightbox; `onChange` after a delete. */
export function useShots(start: number, end: number, enabled = true) {
  const [shots, setShots] = useState<Shot[] | null>(null);
  const load = useCallback(() => {
    if (!enabled) return;
    md.screenshots(start, end)
      .then(setShots)
      .catch(() => setShots([]));
  }, [start, end, enabled]);
  useEffect(load, [load]);
  const drop = (path: string) => setShots((s) => (s ? s.filter((x) => x.path !== path) : s));
  return { shots, reload: load, drop };
}

/** Replay the day: scrub through its screenshots (thumbnails only), or play them at about 8 fps. */
export function Replay({ start, end }: { start: number; end: number }) {
  const { shots, drop } = useShots(start, end);
  const [open, setOpen] = useState(false);
  const [i, setI] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [src, setSrc] = useState<string | null>(null);
  const [big, setBig] = useState<number | null>(null);
  const n = shots?.length ?? 0;
  const cur = shots?.[Math.min(i, Math.max(0, n - 1))];
  useEffect(() => {
    if (!open || !cur) return;
    let alive = true;
    md.screenshotThumb(cur.path).then((s) => alive && s && setSrc(s));
    // Warm the next few so playback stays smooth.
    shots?.slice(i + 1, i + 4).forEach((s) => md.screenshotThumb(s.path));
    return () => {
      alive = false;
    };
  }, [open, cur?.path]);
  useEffect(() => {
    if (!playing) return;
    const id = window.setInterval(() => setI((x) => (x + 1 >= n ? (setPlaying(false), x) : x + 1)), 125);
    return () => window.clearInterval(id);
  }, [playing, n]);
  if (!shots || n === 0) return null;
  return (
    <details className="m-fold m-replay" open={open} onToggle={(e) => setOpen((e.target as HTMLDetailsElement).open)}>
      <summary className="m-h4">
        Replay <span className="m-muted" style={{ textTransform: "none", letterSpacing: 0, fontWeight: 400 }}>· {n} screenshots</span>
        <Help text="Scrub through the day's screenshots: drag the slider or use the arrow keys on it, or press Play. Click the frame for full size. Thumbnails only; kept 3 days, never synced." />
      </summary>
      {open && cur && (
        <div className="m-replay-body">
          <button className="m-replay-frame" onClick={() => setBig(i)} aria-label="Open full size">
            {src && <img src={src} alt="" />}
            <span>{hhmm(cur.at)}</span>
          </button>
          <div className="m-replay-ctl">
            <button className="m-btn sm" onClick={() => (i >= n - 1 ? (setI(0), setPlaying(true)) : setPlaying(!playing))}>
              {playing ? "Pause" : "Play"}
            </button>
            <input
              type="range"
              min={0}
              max={n - 1}
              value={i}
              onChange={(e) => {
                setPlaying(false);
                setI(Number(e.target.value));
              }}
              aria-label="Scrub through the day"
              className="m-scrub"
            />
            <span className="m-num m-small">{hhmm(cur.at)}</span>
          </div>
        </div>
      )}
      {big != null && <Lightbox shots={shots} index={big} onClose={() => setBig(null)} onDeleted={drop} />}
    </details>
  );
}

/** A small "?" whose tooltip holds a section's explanation. */
export function Help({ text }: { text: string }) {
  return (
    <span className="m-help" title={text} aria-label={text} role="img" tabIndex={0}>
      ?
    </span>
  );
}
