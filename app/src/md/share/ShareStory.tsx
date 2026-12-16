/**
 * "Share your day": a full-screen picker of the eight story styles with live previews, two privacy
 * toggles (both off by default), and the hand-off: the iOS share sheet or Instagram Stories on the
 * iPhone, Save PNG or the share menu on the Mac. The image is drawn on the device.
 */
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import { createPortal } from "react-dom";
import { inTauri } from "../../api";
import { md, type DayView } from "../api";
import { buildStoryDay } from "./data";
import { FORMATS, postHtml } from "./formats";
import { LAYOUTS, type StoryOpts } from "./layouts";
import { installStoryStyles, storyPng } from "./render";
import { caption, composeUrl, type Network } from "./social";
import "./share.css";
/**
 * The Meta App ID Instagram needs for a direct Stories hand-off (source_application). Empty until
 * MyDay has one: the Instagram button then opens the share sheet, where Instagram is one tap.
 */
const INSTAGRAM_APP_ID = "";

type Platform = "ios" | "mac";

const NETS: [Network, string][] = [
  ["x", "X"],
  ["linkedin", "LinkedIn"],
  ["instagram", "Instagram"],
  ["reddit", "Reddit"],
  ["other", "Anywhere"],
];

export default function ShareStory({ date, platform, onClose }: { date: string; platform: Platform; onClose: () => void }) {
  const [view, setView] = useState<DayView | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [opts, setOpts] = useState<StoryOpts>({ logo: false, proj: false });
  const [idx, setIdx] = useState(0);
  const [busy, setBusy] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  // Where it's going picks the words (and on the Mac, the button); the words stay editable.
  const [net, setNet] = useState<Network>("x");
  const [text, setText] = useState(() => caption("x"));
  const [size, setSize] = useState({ w: 270, h: 480 });
  const stage = useRef<HTMLDivElement>(null);
  const track = useRef<HTMLDivElement>(null);

  useEffect(() => {
    installStoryStyles();
    md.day(date)
      .then(setView)
      .catch((e) => setErr(String(e?.message ?? e)));
  }, [date]);

  const sd = useMemo(() => (view ? buildStoryDay(view) : null), [view]);
  // Instagram keeps the 9:16 story; X, LinkedIn, Reddit and Anywhere get their own shape.
  const fmt = FORMATS[net];

  // The biggest frame of the format's shape that fits the stage.
  useEffect(() => {
    const el = stage.current;
    if (!el) return;
    const fit = () => {
      const W = el.clientWidth,
        H = el.clientHeight - 72;
      let h = Math.max(200, H),
        w = (h * fmt.w) / fmt.h;
      if (w > W * 0.84) {
        w = W * 0.84;
        h = (w * fmt.h) / fmt.w;
      }
      setSize({ w: Math.floor(w), h: Math.floor(h) });
    };
    fit();
    const ro = new ResizeObserver(fit);
    ro.observe(el);
    return () => ro.disconnect();
  }, [fmt]);

  const go = (i: number) => {
    const t = track.current;
    const n = Math.max(0, Math.min(LAYOUTS.length - 1, i));
    if (t) t.scrollTo({ left: n * t.clientWidth, behavior: "smooth" });
    setIdx(n);
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
      else if (e.key === "ArrowLeft") go(idx - 1);
      else if (e.key === "ArrowRight") go(idx + 1);
      else return;
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });

  const layout = LAYOUTS[idx];
  const fileName = `MyDay ${date} ${layout.name}`.replace(/[^\w .()-]+/g, " ").replace(/\s+/g, " ").trim() + ".png";

  const pick = (n: Network) => {
    setNet(n);
    setText(caption(n));
    setNote(null);
  };

  async function send(mode: "sheet" | "instagram" | "save" | "share" | "compose", e?: MouseEvent<HTMLButtonElement>) {
    if (!sd || busy) return;
    const r = e?.currentTarget.getBoundingClientRect();
    setNote(null);
    setBusy("Drawing your day...");
    try {
      const png = await storyPng(postHtml(layout.k, sd, opts, fmt), fmt.w, fmt.h);
      if (!inTauri) {
        const a = document.createElement("a");
        a.href = `data:image/png;base64,${png}`;
        a.download = fileName;
        a.click();
        setNote("Downloaded.");
        return;
      }
      setBusy(mode === "save" || mode === "compose" ? "Saving..." : "Opening...");
      // Web composers can't take a picture: save it (Finder shows it), put the words in, they drag it in.
      const res = await invoke<string>("share_story", {
        png,
        name: fileName,
        mode: mode === "compose" ? "save" : mode,
        link: text,
        instagramAppId: INSTAGRAM_APP_ID || null,
        anchor: r ? { x: r.left, y: r.top, w: r.width, h: r.height } : null,
      });
      if (mode === "compose" && (net === "x" || net === "linkedin" || net === "reddit")) {
        await md.openLink(composeUrl(net, text));
        setNote(net === "reddit" ? "The title is in. Drag the picture from Downloads into Reddit, then paste the rest (it's on your clipboard) as the first comment." : `The words are in the post. Drag the picture from Downloads into ${net === "x" ? "X" : "LinkedIn"}, and you're done.`);
      } else if (mode === "save") setNote(`Saved to Downloads: ${res.split("/").pop()}. The words are on your clipboard.`);
      else if (res !== "cancelled") setNote(mode === "instagram" ? "The words are on your clipboard. Add a link sticker with trymyday.com and tag @trymyday." : "The words are on your clipboard: paste them under the picture.");
    } catch (x) {
      setErr(String((x as Error)?.message ?? x));
    } finally {
      setBusy(null);
    }
  }

  const scale = size.w / fmt.w;
  // On the body: the Journal's top bar blurs what's behind it, which would trap a fixed overlay inside the bar.
  return createPortal(
    <div className={`mds-share ${platform}`} role="dialog" aria-modal="true" aria-label="Share your day">
      <div className="mds-top">
        <button className="mds-x" onClick={onClose} aria-label="Close">
          ✕
        </button>
        <div className="mds-title">Share your day</div>
        <div className="mds-count">
          {idx + 1}/{LAYOUTS.length}
        </div>
      </div>

      <div className="mds-cols">
      <div className="mds-prev">
      <div className="mds-stage" ref={stage}>
        {err && <div className="mds-err">{err}</div>}
        {!sd && !err && <div className="mds-wait">Loading your day...</div>}
        {sd && (
          <div
            className="mds-track"
            ref={track}
            onScroll={(e) => {
              const t = e.currentTarget;
              const i = Math.round(t.scrollLeft / Math.max(1, t.clientWidth));
              if (i !== idx) setIdx(i);
            }}
          >
            {LAYOUTS.map((l, i) => (
              <div className="mds-slide" key={l.k}>
                <button className="mds-frame" style={{ width: size.w, height: size.h }} onClick={() => go(i)} aria-label={`${l.name} style`} tabIndex={-1}>
                  {Math.abs(i - idx) <= 1 ? (
                    <div className="mds-scale" style={{ width: fmt.w, height: fmt.h, transform: `scale(${scale})` }} dangerouslySetInnerHTML={{ __html: postHtml(l.k, sd, opts, fmt) }} />
                  ) : null}
                </button>
                <div className="mds-name">
                  <b>{l.name}</b>
                  <span>{l.why}</span>
                </div>
              </div>
            ))}
          </div>
        )}
        {sd && idx > 0 && (
          <button className="mds-nav prev" onClick={() => go(idx - 1)} aria-label="Previous style">
            ‹
          </button>
        )}
        {sd && idx < LAYOUTS.length - 1 && (
          <button className="mds-nav next" onClick={() => go(idx + 1)} aria-label="Next style">
            ›
          </button>
        )}
      </div>

      <div className="mds-dots" aria-hidden="true">
        {LAYOUTS.map((l, i) => (
          <span key={l.k} className={i === idx ? "on" : ""} />
        ))}
      </div>

      </div>
      <div className="mds-side">
      <div className="mds-sec">Where it's going</div>
      <div className="mds-nets" role="radiogroup" aria-label="Where it's going">
        {NETS.map(([k, name]) => (
          <button key={k} role="radio" aria-checked={net === k} className={net === k ? "on" : ""} onClick={() => pick(k)}>
            {name}
          </button>
        ))}
      </div>
      <div className="mds-shape">
        {fmt.ratio} · {fmt.w} × {fmt.h}
      </div>
      <div className="mds-sec">Style</div>
      <div className="mds-styles" role="radiogroup" aria-label="Style">
        {LAYOUTS.map((l, i) => (
          <button key={l.k} role="radio" aria-checked={i === idx} className={i === idx ? "on" : ""} onClick={() => go(i)}>
            {l.name}
          </button>
        ))}
      </div>
      <div className="mds-sec">What it shows</div>
      <div className="mds-toggles">
        <Toggle on={opts.logo} label="App logos" onChange={(logo) => setOpts((o) => ({ ...o, logo }))} />
        <Toggle on={opts.proj} label="Project names" onChange={(proj) => setOpts((o) => ({ ...o, proj }))} />
      </div>
      <div className="mds-sec">What the post says</div>
      <label className="mds-cap">
        <textarea value={text} onChange={(e) => setText(e.target.value)} rows={4} spellCheck aria-label="What the post says" />
      </label>

      <div className="mds-actions">
        {platform === "ios" ? (
          <>
            <button className="mds-btn" disabled={!sd || !!busy} onClick={(e) => send("sheet", e)}>
              {net === "instagram" ? "Share..." : "Save or send..."}
            </button>
            {net === "instagram" ? (
              <button className="mds-btn primary" disabled={!sd || !!busy} onClick={(e) => send("instagram", e)}>
                Instagram Stories
              </button>
            ) : (
              <button className="mds-btn primary" disabled={!sd || !!busy} onClick={(e) => send("sheet", e)}>
                {net === "x" ? "Post on X" : net === "linkedin" ? "Post on LinkedIn" : net === "reddit" ? "Post on Reddit" : "Share..."}
              </button>
            )}
          </>
        ) : (
          <>
            <button className="mds-btn" disabled={!sd || !!busy} onClick={(e) => send("save", e)}>
              Save PNG
            </button>
            {net === "x" || net === "linkedin" || net === "reddit" ? (
              <button className="mds-btn primary" disabled={!sd || !!busy} onClick={(e) => send("compose", e)}>
                {net === "x" ? "Post on X" : net === "linkedin" ? "Post on LinkedIn" : "Post on Reddit"}
              </button>
            ) : (
              <button className="mds-btn primary" disabled={!sd || !!busy} onClick={(e) => send("share", e)}>
                {net === "instagram" ? "AirDrop to my iPhone" : "Share..."}
              </button>
            )}
          </>
        )}
      </div>
      <div className="mds-foot" aria-live="polite">
        {busy ?? note ?? "Only categories and times, unless you switch on logos or projects. Drawn on this device, nothing is sent to us."}
      </div>
      </div>
      </div>
    </div>,
    document.body,
  );
}

function Toggle({ on, label, onChange }: { on: boolean; label: string; onChange: (on: boolean) => void }) {
  return (
    <button className={`mds-tog${on ? " on" : ""}`} role="switch" aria-checked={on} onClick={() => onChange(!on)}>
      <span className="mds-knob" />
      {label}
    </button>
  );
}
