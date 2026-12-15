/**
 * The What's new card in the menu bar popover: the Right now card's look, laid on top of it. The
 * label says which version, Dismiss sits where Right now shows its time, the title is the release's
 * top one or two points (as many as fit on one line) and the text lists the next ones. There is no
 * footer, so the text has room. Clicking the card opens the What's new window.
 */
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { md } from "../md/api";
import { MydayMark } from "../md/ui";
import { cardText, cardTitle, notesFor, type Release } from "./notes";

const MARK = 18;
const GAP = 7;

type Props = { release: Release; leaving: boolean; onDismiss: () => void; onOpen: () => void };

export function WhatsNewCard({ release, leaving, onDismiss, onOpen }: Props) {
  const row = useRef<HTMLDivElement>(null);
  const [n, setN] = useState(release.points.length > 1 ? 2 : 1);

  // Two points in the title when both fit on one line, else one.
  useLayoutEffect(() => {
    const el = row.current;
    const b = el?.querySelector("b");
    if (!el || !b || release.points.length < 2) return;
    const measure = () => {
      const ctx = document.createElement("canvas").getContext("2d");
      if (!ctx) return;
      ctx.font = getComputedStyle(b).font;
      const room = el.clientWidth - MARK - GAP;
      setN(ctx.measureText(cardTitle(release.points, 2)).width <= room ? 2 : 1);
    };
    measure();
    document.fonts?.ready.then(measure).catch(() => undefined);
  }, [release]);

  const open = onOpen;

  return (
    <section
      className={`gj-block gj-wn ${leaving ? "leaving" : ""}`}
      role="button"
      tabIndex={0}
      aria-label={`What's new in MyDay ${release.label}`}
      onClick={open}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          open();
        }
      }}
    >
      <div className="gj-block-top">
        <span className="gj-label">New in MyDay {release.label}</span>
        <button
          className="gj-wn-dismiss"
          onClick={(e) => {
            e.stopPropagation();
            onDismiss();
          }}
          onKeyDown={(e) => e.stopPropagation()}
        >
          Dismiss
        </button>
      </div>
      <div className="gj-block-title" ref={row}>
        <MydayMark size={MARK} />
        <b>{cardTitle(release.points, n)}</b>
      </div>
      <p className="gj-wn-text">
        {cardText(release.points, n)} <span className="gj-wn-go">See what's new</span>
      </p>
    </section>
  );
}

/** What's new for this build, if it has notes the user has not seen; and how to put it away. */
export function useWhatsNew() {
  const [news, setNews] = useState<Release | null>(null);
  const [leaving, setLeaving] = useState(false);
  useEffect(() => {
    md.whatsNew()
      .then((s) => setNews(s.pending && s.version ? notesFor(s.version) : null))
      .catch(() => undefined);
  }, []);
  return {
    news,
    leaving,
    dismiss: () => {
      setLeaving(true);
      md.whatsNewSeen().catch(() => undefined);
      window.setTimeout(() => {
        setNews(null);
        setLeaving(false);
      }, 240);
    },
    open: () => {
      md.openWhatsNew().catch(() => undefined);
      setNews(null);
    },
  };
}
