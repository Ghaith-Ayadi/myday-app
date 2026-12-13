/** The support ask for self-built copies. (The old Privacy and AI page is now part of Settings, src/md/settings.) */
import { useEffect, useState } from "react";
import { md, type SetupState } from "./api";

const REPO = "https://github.com/Ghaith-Ayadi/myday-app";
const POST = "I'm using MyDay. I examined the code and I certify they can't see your data.";

const DAY_MS = 86_400_000;

/** How many times the main window has opened today on this Mac, counting this one (kept in
 *  localStorage as "YYYY-MM-DD:n", bumped once per load). */
let opens: number | null = null;
export function opensToday() {
  if (opens != null) return opens;
  const d = new Date();
  const today = `${d.getFullYear()}-${d.getMonth() + 1}-${d.getDate()}`;
  try {
    const [day, n] = (localStorage.getItem("md-opens") ?? "").split(":");
    opens = day === today ? Number(n) + 1 : 1;
    localStorage.setItem("md-opens", `${today}:${opens}`);
  } catch {
    opens = 1;
  }
  return opens;
}

function GitHubMark() {
  return (
    <svg width="14" height="14" viewBox="0 0 16 16" aria-hidden="true" fill="currentColor">
      <path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0016 8c0-4.42-3.58-8-8-8z" />
    </svg>
  );
}

/** Spec 18, Q93: a self-built copy asks to star or share, never in the first days. Star, post or
 *  "Not now" ends it for good; "Remind me later" hides it until tomorrow or next week. */
export function SupportAsk({ compact }: { compact?: boolean }) {
  const [setup, setSetup] = useState<SetupState | null>(null);
  const [text, setText] = useState(POST);
  const [gone, setGone] = useState(false);
  const [later, setLater] = useState(false);
  useEffect(() => {
    md.setupState()
      .then(setSetup)
      .catch(() => undefined);
  }, []);
  if (!setup || !setup.self_built || setup.support_asked || gone) return null;
  // Never on the first day: from the second time MyDay opens on the second day of use (Ayadi, 9 Dec).
  if (compact && ((setup.days_since_first_run ?? 0) < 1 || opensToday() < 2)) return null;
  if (!compact && (setup.days_since_first_run ?? 0) < 1) return null;
  if (setup.support_remind_at && Date.now() < setup.support_remind_at) return null;
  const done = () => {
    setGone(true);
    md.setSetting("support_asked", "1").catch(() => undefined);
  };
  const remind = (ms: number) => {
    setGone(true);
    md.setSetting("support_remind_at", String(Date.now() + ms)).catch(() => undefined);
  };

  if (compact)
    // A card on the Day tab, like the Claude one; the full ask with the editable post lives in Settings › Updates and about.
    return (
      <section className="hxa-claude hxa-gh" aria-label="Star MyDay on GitHub">
        <button className="hxa-claude-x" onClick={done} aria-label="Dismiss for good">
          ×
        </button>
        <div className="hxa-claude-text">
          <span className="hxa-claude-kicker">
            <i aria-hidden="true">
              <GitHubMark />
            </i>{" "}
            Built from source
          </span>
          <h2>
            You built MyDay yourself <span aria-hidden="true">🥳</span>
          </h2>
          <p>If you trust the code, a star or a post helps the next person trust it too.</p>
          <div className="hxa-claude-acts">
            <button
              className="hxa-claude-cta"
              onClick={() => {
                md.openLink(REPO);
                done();
              }}
            >
              <GitHubMark /> Star on GitHub
            </button>
            <button
              className="hxa-claude-later"
              onClick={() => {
                md.openLink(`https://x.com/intent/post?text=${encodeURIComponent(text)}`);
                done();
              }}
            >
              Post on X
            </button>
            {later ? (
              <>
                <button className="hxa-claude-later" onClick={() => remind(DAY_MS)}>
                  Tomorrow
                </button>
                <button className="hxa-claude-later" onClick={() => remind(7 * DAY_MS)}>
                  Next week
                </button>
              </>
            ) : (
              <button className="hxa-claude-later" onClick={() => setLater(true)}>
                Remind me later
              </button>
            )}
          </div>
        </div>
      </section>
    );
  return (
    <div className="m-card ask" style={{ marginBottom: 18 }}>
      <div className="m-between">
        <b>You built MyDay yourself. Thank you.</b>
        <span className="m-rowx" style={{ gap: 4 }}>
          {later ? (
            <>
              <span className="m-small m-muted">Remind me</span>
              <button className="m-btn sm" onClick={() => remind(DAY_MS)}>
                Tomorrow
              </button>
              <button className="m-btn sm" onClick={() => remind(7 * DAY_MS)}>
                Next week
              </button>
            </>
          ) : (
            <button className="m-btn ghost sm" onClick={() => setLater(true)}>
              Remind me later
            </button>
          )}
          <button className="m-btn ghost sm" onClick={done} aria-label="Dismiss for good">
            Not now
          </button>
        </span>
      </div>
      <p className="m-small" style={{ margin: "4px 0 10px" }}>
        If you read the code and trust it, a star or a post helps others trust it too.
      </p>
      {!compact && <textarea className="m-input" rows={2} value={text} onChange={(e) => setText(e.target.value)} aria-label="Post text" />}
      <div className="m-rowx m-wrap" style={{ marginTop: 8 }}>
        <button
          className="m-btn"
          onClick={() => {
            md.openLink(REPO);
            done();
          }}
        >
          Star the repo
        </button>
        <button
          className="m-btn"
          onClick={() => {
            md.openLink(`https://x.com/intent/post?text=${encodeURIComponent(text)}`);
            done();
          }}
        >
          Post on X
        </button>
        {compact && <span className="m-small m-muted">The post says: "{text}" (you can edit it on X)</span>}
      </div>
    </div>
  );
}
