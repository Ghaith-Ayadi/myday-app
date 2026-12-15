import { useEffect, useState } from "react";
import { md, type TvPrompt } from "../api";
import { TV_GUIDE_URL } from "../Sources";

/** "Do you have an Android TV?": asked above the bento on the person's second day, a week after a
 *  "Not now", then monthly, with "Never ask again" from the third ask on (the app decides when:
 *  `tv_prompt`). Never shown once a TV is added, and never beside the Claude card. Until someone
 *  says yes and clicks "Look for my TV", MyDay does not look for TVs at all. */
export function TvBanner() {
  const [ask, setAsk] = useState<TvPrompt | null>(null);
  useEffect(() => {
    let alive = true;
    Promise.all([md.tvPrompt().catch(() => null), md.claudeStatus().catch(() => null), md.getSetting("claude_banner_dismissed").catch(() => null)]).then(([p, claude, dismissed]) => {
      // One card at a time: the Claude card first, this one on a later visit.
      const claudeCard = !!claude?.installed && !claude.connected && dismissed !== "1";
      if (alive && p?.show && !claudeCard) setAsk(p);
    });
    return () => {
      alive = false;
    };
  }, []);
  if (!ask) return null;
  const answer = (a: "yes" | "later" | "never") => {
    setAsk(null);
    md.tvPromptAnswer(a).catch(() => undefined);
    if (a === "yes") location.hash = "day/view/settings/devices";
  };
  return (
    <section className="hxa-claude hxa-tv" aria-label="Android TV">
      <button className="hxa-claude-x" onClick={() => answer("later")} aria-label="Not now">
        ×
      </button>
      <div className="hxa-claude-text">
        <span className="hxa-claude-kicker">
          <i aria-hidden="true">▶</i> One question
        </span>
        <h2>
          Do you have an <mark>Android TV</mark> or Google TV?
        </h2>
        <p>MyDay can read which app was on screen from the TV itself, over your Wi-Fi, so an evening on the couch lands on your day. App names and times only, and nothing leaves this computer.</p>
        <div className="hxa-claude-acts">
          <button className="hxa-claude-cta" onClick={() => answer("yes")}>
            Yes, set it up <span aria-hidden="true">→</span>
          </button>
          <button className="hxa-claude-later" onClick={() => answer("later")}>
            Not now
          </button>
          <button className="hxa-claude-later" onClick={() => md.openLink(TV_GUIDE_URL).catch(() => undefined)}>
            How it works ↗
          </button>
          {ask.can_never && (
            <button className="hxa-claude-later" onClick={() => answer("never")}>
              Never ask again
            </button>
          )}
        </div>
      </div>
    </section>
  );
}
