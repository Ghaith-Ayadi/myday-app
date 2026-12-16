import { THIS_MAC } from "../../platform";
import { useEffect, useState } from "react";
import { siClaude } from "simple-icons";
import { md } from "../api";

/** "Hey, we know you have Claude.": shown above the bento when Claude is on this Mac and MyDay isn't
 *  one of its MCP servers yet. Connect opens Privacy, where the config to paste lives. Dismissed for good. */
export function ClaudeBanner({ project }: { project?: string | null }) {
  const [show, setShow] = useState(false);
  useEffect(() => {
    let alive = true;
    Promise.all([md.claudeStatus().catch(() => null), md.getSetting("claude_banner_dismissed").catch(() => null)]).then(([s, dismissed]) => {
      if (alive) setShow(!!s?.installed && !s.connected && dismissed !== "1");
    });
    return () => {
      alive = false;
    };
  }, []);
  if (!show) return null;
  const dismiss = () => {
    setShow(false);
    md.setSetting("claude_banner_dismissed", "1").catch(() => undefined);
  };
  const qs = ["Where did my Tuesday go?", `How much ${project || "client work"} this week?`, "When do I focus best?"];
  return (
    <section className="hxa-claude" aria-label="Connect Claude">
      <button className="hxa-claude-x" onClick={dismiss} aria-label="Dismiss">
        ×
      </button>
      <div className="hxa-claude-text">
        <span className="hxa-claude-kicker">
          <svg className="hxa-claude-logo" viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
            <path d={siClaude.path} fill={`#${siClaude.hex}`} />
          </svg>
          Psst
        </span>
        <h2>
          Hey, we know you have <mark>Claude</mark>.
        </h2>
        <p>Plug MyDay into it and just ask. It reads your days on {THIS_MAC}; nothing goes anywhere until you connect it.</p>
        <div className="hxa-claude-acts">
          <button className="hxa-claude-cta" onClick={() => (location.hash = "day/view/settings/claude")}>
            Connect MCP <span aria-hidden="true">→</span>
          </button>
          <button className="hxa-claude-later" onClick={dismiss}>
            Not now
          </button>
        </div>
      </div>
      <ul className="hxa-claude-qs" aria-label="Things you could ask">
        {qs.map((q, i) => (
          <li key={q} style={{ ["--i" as string]: i }}>
            {q}
          </li>
        ))}
      </ul>
    </section>
  );
}
