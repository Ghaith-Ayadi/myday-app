import { useCallback, useRef, useState, type ReactNode, type TouchEvent } from "react";
import "@fontsource/bricolage-grotesque/latin-600.css";
import "./contribute.css";
import type { CategoryDef, ProjectInfo } from "./api";
import { answerText, windowCats, projectNames, type DeckAnswer, type DeckChoice, type DeckData } from "./deckModel";
import { useCheckDeck, type DeckCtl, type DeckView } from "./useCheckDeck";
import { catColor, prefersReducedMotion } from "./ui";

/**
 * The card both "I want to contribute more" and Quick check show: one moment, what MyDay says about
 * it plainly, Right or Wrong, and the same keys. The host owns the deck (which card, saving the
 * answer); the answer state machine and keys live in useCheckDeck (shared with the menu bar
 * popover's stack); this owns the card face and the way it leaves.
 */

export { answerText, windowCats, projectNames };
export type { DeckAnswer, DeckChoice, DeckData };

const bucket = (c: number) => (c >= 0.8 ? "sure" : c >= 0.5 ? "fairly" : "unsure");
const BUCKET_NAME = { sure: "Sure", fairly: "Fairly sure", unsure: "Unsure" };

export const DECK_KEYS: [string, string][] = [
  ["→ or K", "Right"],
  ["← or J", "Wrong, pick the answer"],
  ["S", "Skip"],
  ["Z", "Back one card"],
  ["M", "Show more around it"],
  ["T", "How MyDay decided"],
  ["1-4", "Category"],
  ["5-9", "Project (for Work)"],
  ["P", "People"],
  ["U", "Can't tell"],
  ["N", "Add a note"],
  ["Enter", "Save the answer"],
];


type Props = {
  data: DeckData;
  cats: CategoryDef[];
  projects: ProjectInfo[];
  /** Called the moment an answer is picked (the card is already leaving); save behind it. */
  onAnswer: (a: DeckAnswer) => void;
  /** An answer of a custom card (`DeckData.custom`); `typed` is the text of its field. */
  onChoose?: (id: string, typed?: string) => void;
  /** Z: back one card, when the host has one. */
  onBack?: () => void;
  /** Escape with nothing of the card to close (the host's modal closes itself). */
  onEscape?: () => void;
  /** First look at every key; return true when it was the host's (screenshots, the rule toggle). */
  onKey?: (e: KeyboardEvent) => boolean;
  /** Screenshots and the like, inside the card under its facts. */
  media?: ReactNode;
  /** Under the buttons (the rule toggle); gets what the answer would be. */
  foot?: (choice: { category: string; project: string | null } | null) => ReactNode;
  /** The note field (the deck has one; Quick check does not). */
  notes?: boolean;
  /** Tighter, for a modal or a sheet. */
  compact?: boolean;
  /** The shortcuts line under the card (the Mac). */
  keys?: boolean;
};

/** The card. Everything it shows for one card is `data`; its own state resets when `data.id` changes. */
export function DeckCard({ data, cats, projects, onAnswer, onChoose, onBack, onEscape, onKey, media, foot, notes = true, compact, keys }: Props) {
  const [ghosts, setGhosts] = useState<{ id: number; data: DeckData; view: DeckView; dir: "right" | "wrong" | "skip" }[]>([]);
  const touch = useRef<number | null>(null);
  const seq = useRef(0);
  const custom = data.custom;

  const leave = useCallback((dir: "right" | "wrong" | "skip", d: DeckData, v: DeckView) => {
    if (prefersReducedMotion()) return;
    const id = ++seq.current;
    setGhosts((g) => [...g, { id, data: d, view: v, dir }]);
    window.setTimeout(() => setGhosts((g) => g.filter((x) => x.id !== id)), 260);
  }, []);
  const { view, ctl, ruleChoice } = useCheckDeck({ data, cats, projects, onAnswer, onChoose, onBack, onEscape, onKey, onLeave: leave, notes });

  const swipe = (e: TouchEvent) => {
    const from = touch.current;
    touch.current = null;
    if (from == null) return;
    const dx = e.changedTouches[0].clientX - from;
    if (dx > 90) ctl.sayRight();
    else if (dx < -90) ctl.sayWrong();
  };

  return (
    <div className={`m-deck${compact ? " compact" : ""}`}>
      <div className="mc-stack">
        {ghosts.map((g) => (
          <div key={g.id} className={`mc-ghost ${g.dir}`} aria-hidden="true" ref={(el) => el?.setAttribute("inert", "")}>
            <Face data={g.data} view={g.view} ctl={ctl} live={false} media={media} />
          </div>
        ))}
        <div onTouchStart={(e) => (touch.current = e.touches[0].clientX)} onTouchEnd={swipe}>
          <Face data={data} view={view} ctl={ctl} live media={media} foot={foot?.(ruleChoice)} />
        </div>
      </div>
      {keys && (
        <div className="mc-keyline">
          {custom ? "← or → answer · 1-9 pick · S skip · T how it decided" : "→ right · ← wrong · U can't tell · P people · M more · S skip"}
          {onBack ? " · Z back" : ""}
        </div>
      )}
    </div>
  );
}

function Face({ data, view, ctl, live, media, foot }: { data: DeckData; view: DeckView; ctl: DeckCtl; live: boolean; media?: ReactNode; foot?: ReactNode }) {
  const { fix, more, why, note } = view;
  const { cats, wcats, names } = ctl;
  const guess = data.guess;
  const custom = data.custom;
  const conf = data.confidence;
  const b = conf == null ? null : bucket(conf);
  const click = (f: () => void) => (live ? f : undefined);
  return (
    <article className="mc-card">
      <div className="mc-head">
        {b && <span className={`mc-chip ${b}`}>{BUCKET_NAME[b].toUpperCase()}</span>}
        <span className="mc-when">{data.when}</span>
        {data.count && <span className="mc-count">{data.count}</span>}
      </div>
      <div className="mc-body">
        <div className="mc-app">{data.app}</div>
        <h1 className={`mc-title${data.title ? "" : " none"}`}>{data.title || "No window title"}</h1>
        {data.facts.length > 0 && (
          <dl className="mc-facts">
            {data.facts.map((f) => (
              <div key={f.k}>
                <dt>{f.k}</dt>
                <dd>{f.v}</dd>
              </div>
            ))}
          </dl>
        )}
        {live ? media : media ? <div className="m-qc-shot" /> : null}
        {!!data.context?.length && (
          <button className="mc-link" onClick={click(() => ctl.toggle("more"))} aria-expanded={more}>
            {more ? "Hide" : "Show more"}: 30 min before and after {live && <span className="mc-k">M</span>}
          </button>
        )}
        {more && (
          <ul className="mc-ctx">
            {data.context?.map((c, n) => (
              <li key={n} className={c.here ? "here" : ""}>
                <span className="mc-t">{c.start}</span>
                <span className="mc-a">
                  {c.app}
                  {c.title ? ` · ${c.title}` : ""}
                </span>
                <span className="mc-m">{Math.max(0.1, Math.round(c.minutes * 10) / 10)} min</span>
                <span className="mc-l">{c.here ? "this card" : c.label}</span>
              </li>
            ))}
          </ul>
        )}
      </div>

      <div className="mc-says">
        <div className="mc-says-h">{custom ? "MyDay asks" : "MyDay says"}</div>
        <div className="mc-says-a">
          {custom ? (
            <b>{custom.says}</b>
          ) : guess ? (
            <>
              <i className="mc-sw" style={{ background: catColor(guess.category, cats) }} />
              <b>{answerText(guess, cats)}</b>
            </>
          ) : (
            <span className="mc-muted">No answer yet</span>
          )}
          {b && !custom && <span className={`mc-conf ${b}`}>{BUCKET_NAME[b].toLowerCase()}</span>}
        </div>
        {(data.why || data.source) && (
          <>
            <button className="mc-link" onClick={click(() => ctl.toggle("why"))} aria-expanded={why}>
              {why ? "Hide" : "Show"} how it decided {live && <span className="mc-k">T</span>}
            </button>
            {why && (
              <p className="mc-why">
                {data.source && <b>{data.source}. </b>}
                {data.why}
              </p>
            )}
          </>
        )}
      </div>

      {custom ? (
        <div className="mc-fix">
          <div className="mc-opts">
            {custom.choices.map((c, n) => (
              <button key={c.id} className={`mc-opt${c.id === custom.right ? " yes" : ""}`} onClick={click(() => ctl.choose(c.id))}>
                {c.category && <i className="mc-sw" style={{ background: catColor(c.category, cats) }} />}
                {c.label}
                {live && n < 9 && <span className="mc-k">{n + 1}</span>}
              </button>
            ))}
            {custom.input && <input className="mc-input" placeholder={custom.input} aria-label={custom.input} onChange={(e) => ctl.setTyped(e.target.value)} />}
          </div>
          <div className="mc-actions plain">
            <button className="mc-btn" onClick={click(ctl.skip)}>
              Skip {live && <span className="mc-k">S</span>}
            </button>
            {custom.input && (
              <button className="mc-btn go" onClick={click(() => ctl.choose("typed"))}>
                Save
              </button>
            )}
          </div>
        </div>
      ) : (
        <>
          <div className="mc-actions">
            <button className="mc-btn bad" onClick={click(ctl.sayWrong)}>
              {/* No arrow in the label: "← Wrong" read as a browser Back button (a tester). The key sits in a chip, like Skip's. */}
              {guess ? "Wrong" : "Pick the answer"} {live && <span className="mc-k">←</span>}
            </button>
            <button className="mc-btn" onClick={click(ctl.skip)}>
              Skip {live && <span className="mc-k">S</span>}
            </button>
            <button className="mc-btn good" disabled={!guess} onClick={click(ctl.sayRight)}>
              Right {live && <span className="mc-k">→</span>}
            </button>
          </div>
          {fix && (
            <div className="mc-fix">
              <div className="mc-fix-h">What is it really?</div>
              <div className="mc-opts">
                {wcats.map((c, n) => (
                  <button key={c.id} className={`mc-opt${fix.category === c.id ? " on" : ""}`} onClick={click(() => ctl.pick(c.id))}>
                    <i className="mc-sw" style={{ background: catColor(c.id, cats) }} />
                    {c.name}
                    {live && <span className="mc-k">{n + 1}</span>}
                  </button>
                ))}
                <button className="mc-opt" onClick={click(ctl.people)}>
                  <i className="mc-sw" style={{ background: catColor("people", cats) }} />
                  People{live && <span className="mc-k">P</span>}
                </button>
                <button className="mc-opt" onClick={click(ctl.cantTell)}>
                  Can't tell{live && <span className="mc-k">U</span>}
                </button>
              </div>
              {fix.category === "work" && (
                <>
                  <div className="mc-fix-h">Which project?</div>
                  <div className="mc-opts">
                    {names.slice(0, 5).map((p, n) => (
                      <button key={p} className={`mc-opt${fix.project === p && !fix.other ? " on" : ""}`} onClick={click(() => ctl.setFix({ ...fix, project: p, other: "" }))}>
                        {p}
                        {live && <span className="mc-k">{n + 5}</span>}
                      </button>
                    ))}
                    <input className="mc-input" placeholder="Something else" value={fix.other} onChange={(e) => ctl.setFix({ ...fix, other: e.target.value })} aria-label="Another project" />
                  </div>
                </>
              )}
              <div className="mc-note">
                {ctl.notes && <input ref={live ? ctl.noteRef : undefined} className="mc-input" placeholder="Add a note (N)" value={note} onChange={(e) => ctl.setNote(e.target.value)} aria-label="Note" />}
                <button className="mc-btn go" disabled={!fix.category} onClick={click(ctl.save)}>
                  Save answer {live && <span className="mc-k">Enter</span>}
                </button>
              </div>
            </div>
          )}
        </>
      )}
      {foot && <div className="mc-foot-slot">{foot}</div>}
    </article>
  );
}
