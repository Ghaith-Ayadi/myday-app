/**
 * The ask for people who downloaded MyDay (self-built copies get the GitHub one in Privacy.tsx):
 * share a picture of your day and tag us. Never before day 3, only on the second open of a day,
 * only on today. Sharing or × ends it for good; "Remind me later" hides it for a week.
 */
import { lazy, Suspense, useEffect, useState } from "react";
import { md } from "../api";
import { opensToday } from "../Privacy";
import { HANDLES } from "./social";

const ShareStory = lazy(() => import("./ShareStory"));
const WEEK_MS = 7 * 86_400_000;

export function ShareAsk({ date }: { date: string }) {
  const [show, setShow] = useState(false);
  const [open, setOpen] = useState(false);
  useEffect(() => {
    let alive = true;
    Promise.all([md.setupState().catch(() => null), md.getSetting("share_asked").catch(() => null), md.getSetting("share_remind_at").catch(() => null)]).then(([s, asked, at]) => {
      if (!alive || !s || s.self_built || asked) return;
      if ((s.days_since_first_run ?? 0) < 2 || opensToday() < 2) return;
      if (at && Date.now() < Number(at)) return;
      setShow(true);
    });
    return () => {
      alive = false;
    };
  }, []);
  const done = () => {
    setShow(false);
    md.setSetting("share_asked", "1").catch(() => undefined);
  };
  const later = () => {
    setShow(false);
    md.setSetting("share_remind_at", String(Date.now() + WEEK_MS)).catch(() => undefined);
  };
  return (
    <>
      {show && (
        <section className="hxa-claude hxa-shareask" aria-label="Share MyDay">
          <button className="hxa-claude-x" onClick={done} aria-label="Dismiss for good">
            ×
          </button>
          <div className="hxa-claude-text">
            <span className="hxa-claude-kicker">One person, zero ad budget</span>
            <h2>
              Your day looks good. <mark>Show someone?</mark>
            </h2>
            <p>MyDay only grows when people talk about it. Post a picture of your day and tag us. It shows categories and times, nothing private, unless you switch more on.</p>
            <div className="hxa-claude-acts">
              <button
                className="hxa-claude-cta"
                onClick={() => {
                  setOpen(true);
                  done();
                }}
              >
                Share my day <span aria-hidden="true">→</span>
              </button>
              <button className="hxa-claude-later" onClick={later}>
                Next week
              </button>
            </div>
          </div>
          <ul className="hxa-claude-qs hxa-shareask-tags" aria-label="Where to tag us">
            <li style={{ ["--i" as string]: 0 }}>
              <b>X</b> {HANDLES.x}
            </li>
            <li style={{ ["--i" as string]: 1 }}>
              <b>Instagram</b> {HANDLES.instagram}
            </li>
            <li style={{ ["--i" as string]: 2 }}>
              <b>LinkedIn</b> {HANDLES.hashtag}
            </li>
          </ul>
        </section>
      )}
      {open && (
        <Suspense fallback={null}>
          <ShareStory date={date} platform="mac" onClose={() => setOpen(false)} />
        </Suspense>
      )}
    </>
  );
}
