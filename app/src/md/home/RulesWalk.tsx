import { useEffect, useState } from "react";
import { md } from "../api";

/** The rules walkthrough (a tester, 8 Dec): people fixed rows one by one and never found rules. The
 *  `rules_walk` setting is unset until it is offered, "on" while it runs (the breakdown panel shows
 *  steps 2 and 3), "done" once a rule is made or it is dismissed. */
export const WALK_KEY = "rules_walk";

export function useRulesWalk(): [string | null | undefined, (v: string) => void] {
  const [v, setV] = useState<string | null | undefined>(undefined);
  useEffect(() => {
    let alive = true;
    md.getSetting(WALK_KEY)
      .catch(() => null)
      .then((x) => alive && setV(x ?? null));
    const on = () => md.getSetting(WALK_KEY).catch(() => null).then((x) => alive && setV(x ?? null));
    window.addEventListener("myday-walk", on);
    return () => {
      alive = false;
      window.removeEventListener("myday-walk", on);
    };
  }, []);
  const set = (x: string) => {
    setV(x);
    md.setSetting(WALK_KEY, x)
      .catch(() => undefined)
      .then(() => window.dispatchEvent(new Event("myday-walk")));
  };
  return [v, set];
}

/** Step 1, on the home: what the walk is, and "Show me", which opens the biggest part of the day. */
export function RulesWalkCard({ onStart, enough }: { onStart: () => void; enough: boolean }) {
  const [walk, setWalk] = useRulesWalk();
  if (!enough || walk !== null) return null;
  return (
    <section className="hxa-walk" aria-label="Teach MyDay how you work">
      <button className="hxa-claude-x" onClick={() => setWalk("done")} aria-label="Dismiss">
        ×
      </button>
      <span className="hxa-walk-kicker">30 seconds</span>
      <h2>Teach MyDay how you work</h2>
      <ol>
        <li>Open a part of your day.</li>
        <li>Move one thing that is in the wrong place.</li>
        <li>Make it a rule, so MyDay does it on its own from then on.</li>
      </ol>
      <div className="hxa-claude-acts">
        <button
          className="hxa-claude-cta"
          onClick={() => {
            setWalk("on");
            onStart();
          }}
        >
          Show me <span aria-hidden="true">→</span>
        </button>
        <button className="hxa-claude-later" onClick={() => setWalk("done")}>
          Not now
        </button>
      </div>
    </section>
  );
}

/** Steps 2 and 3, at the top of the breakdown panel while the walk is on. */
export function RulesWalkStep({ moved, ruleMade }: { moved: boolean; ruleMade: boolean }) {
  const [walk, setWalk] = useRulesWalk();
  const [finished, setFinished] = useState(false);
  useEffect(() => {
    if (walk === "on" && ruleMade) {
      setFinished(true);
      setWalk("done");
    }
  }, [walk, ruleMade]);
  if (finished)
    return (
      <div className="m-walk done" role="status">
        <b>That's it.</b> MyDay sorts time like this on its own now. Your rules are in Settings, Rules, with what whole kinds of apps count as.
        <button className="m-walk-x" onClick={() => setFinished(false)} aria-label="Close">
          ×
        </button>
      </div>
    );
  if (walk !== "on") return null;
  return (
    <div className="m-walk" role="status">
      <span className="m-walk-n">{moved ? "3 of 3" : "2 of 3"}</span>
      {moved ? (
        <span>
          Moved. Now press <b>Make it a rule</b> on it, so time like this goes there by itself.
        </span>
      ) : (
        <span>
          Find something in the wrong place, click its label on the right, and pick where it belongs.
        </span>
      )}
      <button className="m-walk-x" onClick={() => setWalk("done")} aria-label="Stop the walkthrough">
        ×
      </button>
    </div>
  );
}
