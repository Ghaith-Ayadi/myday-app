/**
 * The What's new window: the release's featured image, then its points in order of how notable they
 * are. The first two are told at length, the rest as a tight list. Opened from the card in the menu
 * bar popover or from Settings > Updates.
 */
import "@fontsource/bricolage-grotesque/latin-500.css";
import "@fontsource/bricolage-grotesque/latin-600.css";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { md } from "../md/api";
import { MydayMark } from "../md/ui";
import { CTA_ACTIONS, notesFor, RELEASES_URL, type Point, type PointKind, type Release } from "./notes";
import "./whatsnew.css";

const KIND: Record<PointKind, string> = { new: "New", better: "Better", fixed: "Fixed" };
/** How many points get the long telling. */
const LEAD = 2;

/** A point's button. Each action opens the place that does it; the import starts right here. */
function Cta({ p, small }: { p: Point; small?: boolean }) {
  const [state, setState] = useState<"idle" | "busy" | "done" | "error">("idle");
  if (!p.cta || !CTA_ACTIONS.includes(p.cta.action)) return null;
  const { label, action } = p.cta;
  const run = async () => {
    setState("busy");
    try {
      if (action === "backfill") await md.backfillRerun();
      else if (action === "find-projects") await md.openSettingsAt("find-projects");
      else if (action === "permissions") await md.openDayView("settings/permissions");
      else await md.openDayView("settings/claude");
      setState("done");
    } catch {
      setState("error");
    }
  };
  if (action === "backfill" && state === "done")
    return <span className={`wn-cta-done${small ? " sm" : ""}`}>✓ Started. It runs in the background; Month fills in as it goes.</span>;
  return (
    <button className={`wn-cta${small ? " sm" : ""}`} onClick={run} disabled={state === "busy"}>
      {state === "error" ? "Try again" : label} <span aria-hidden="true">→</span>
    </button>
  );
}

/** A point's text, three lines at most, with "Read more" when there is more (Ayadi, Dec 10). */
function Body({ text }: { text: string }) {
  const ref = useRef<HTMLParagraphElement>(null);
  const [open, setOpen] = useState(false);
  const [long, setLong] = useState(false);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || open) return;
    const check = () => setLong(el.scrollHeight > el.clientHeight + 1);
    check();
    const ro = new ResizeObserver(check);
    ro.observe(el);
    return () => ro.disconnect();
  }, [text, open]);
  return (
    <>
      <p ref={ref} className={`wn-body${open ? "" : " clamp"}`}>
        {text}
      </p>
      {long && !open && (
        <button className="wn-more" onClick={() => setOpen(true)}>
          Read more
        </button>
      )}
    </>
  );
}

/** A point's screenshot, when it has one. */
function Shot({ p }: { p: Point }) {
  if (!p.imageUrl) return null;
  return (
    <figure className="wn-shot">
      <img src={p.imageUrl} alt={p.image_alt ?? ""} loading="lazy" />
    </figure>
  );
}

export default function WhatsNewWindow() {
  const [release, setRelease] = useState<Release | null | undefined>(undefined);

  useEffect(() => {
    md.whatsNew()
      .then((s) => setRelease((s.version && notesFor(s.version)) || null))
      .catch(() => setRelease(null));
  }, []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" || e.key === "Enter" || (e.metaKey && e.key === "w")) md.closeWhatsNew().catch(() => undefined);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  if (release === undefined) return <div className="wn" />;
  if (release === null)
    return (
      <div className="wn">
        <div className="wn-drag" data-tauri-drag-region />
        <p className="wn-empty">This version has no notes yet.</p>
      </div>
    );

  const lead = release.points.slice(0, LEAD);
  const rest = release.points.slice(LEAD);
  return (
    <div className="wn">
      <div className="wn-drag" data-tauri-drag-region />
      <main className="wn-main">
        <header className="wn-head" data-tauri-drag-region>
          <span className="wn-brand">
            <MydayMark size={22} />
            MyDay
          </span>
          <h1>
            What's new in <mark>{release.label}</mark>
          </h1>
        </header>

        {release.imageUrl && (
          <figure className="wn-hero">
            <img src={release.imageUrl} alt={release.image_alt ?? ""} />
          </figure>
        )}

        <ol className="wn-lead">
          {lead.map((p, i) => (
            <li key={p.title} style={{ ["--i" as string]: i }}>
              <div>
                <span className={`wn-kind ${p.kind}`}>{KIND[p.kind]}</span>
                <h2>{p.title}</h2>
                <Body text={p.body} />
                <Cta p={p} />
              </div>
              <Shot p={p} />
            </li>
          ))}
        </ol>

        {rest.length > 0 && (
          <section className="wn-rest">
            <h3>Also in this version</h3>
            <ol>
              {rest.map((p, i) => (
                <li key={p.title} style={{ ["--i" as string]: i + LEAD }}>
                  <span className={`wn-dot ${p.kind}`} title={KIND[p.kind]} />
                  <div>
                    <h4>
                      {p.title} <span className={`wn-kind sm ${p.kind}`}>{KIND[p.kind]}</span>
                    </h4>
                    <Body text={p.body} />
                    <Cta p={p} small />
                    <Shot p={p} />
                  </div>
                </li>
              ))}
            </ol>
          </section>
        )}
      </main>

      <footer className="wn-foot">
        <button className="wn-link" onClick={() => md.openLink(RELEASES_URL)}>
          Every release
        </button>
        <button className="wn-btn" onClick={() => md.closeWhatsNew().catch(() => undefined)}>
          Got it
        </button>
      </footer>
    </div>
  );
}
