import { THIS_MAC } from "../platform";
import { useCallback, useEffect, useState } from "react";
import { inTauri } from "../api";
import { md, type CategoryDef, type ContribCard, type ContribDeck, type ProjectInfo, type Verdict } from "./api";
import { DECK_KEYS, DeckCard, type DeckAnswer, type DeckData } from "./DeckCard";
import { DOME_PATH, DOME_VIEWBOX, errText, niceDate, optimistic, span } from "./ui";

/**
 * "I want to contribute more": a deck of 50 moments from your last weeks to sort. Each answer is
 * saved at once (and becomes your own fix), so quitting keeps your progress. When the deck is done,
 * the answers can be saved as one CSV file (instructions for your AI on top) to clean with your own AI
 * and send us. Nothing leaves the Mac from here. The card itself is the shared `DeckCard`.
 */

type Res = { verdict: Verdict; category: string | null; project: string | null; note: string };

const SIZE = 50;
const SOURCES: Record<string, string> = {
  edit: "You fixed this before",
  rule: "One of your rules",
  ai: "The local AI",
  learned: "Learned from your earlier fixes",
  classifier: "Learned from your earlier fixes",
  catalog: "A known app or site",
  default: "Nothing knew this one",
};

/** What one card shows. */
function deckData(card: ContribCard, n: number, total: number): DeckData {
  const m = card.matcher;
  const facts = [
    ...(card.domain ? [{ k: "Site", v: card.domain }] : []),
    ...(card.account ? [{ k: "Account", v: card.account }] : []),
    { k: "Time", v: `${Math.max(0.1, Math.round(card.minutes * 10) / 10)} min here` },
  ];
  return {
    id: card.card_key,
    when: `${niceDate(card.date)} · ${span(card.start, card.end)}`,
    count: `${n + 1} / ${total}`,
    app: card.app,
    title: card.title,
    facts,
    context: card.context,
    guess: m.category ? { category: m.category, project: m.project } : null,
    confidence: m.confidence,
    source: SOURCES[m.source] ?? m.source,
    why: m.why,
    options: card.options,
  };
}

export default function Contribute() {
  const [deck, setDeck] = useState<ContribDeck | null>(null);
  const [cats, setCats] = useState<CategoryDef[]>([]);
  const [projects, setProjects] = useState<ProjectInfo[]>([]);
  const [res, setRes] = useState<Record<string, Res>>({});
  const [i, setI] = useState(0);
  const [keys, setKeys] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [saved, setSaved] = useState<string | null>(null);

  const load = useCallback(async () => {
    setStopped(false);
    setDeck(null);
    setRes({});
    setI(0);
    setSaved(null);
    setErr(null);
    try {
      const [d, c, p] = await Promise.all([md.contributeDeck(SIZE), md.listCategories(), md.listProjects()]);
      setCats(c);
      setProjects(p);
      setDeck(d);
    } catch (e) {
      setErr(errText(e));
      setDeck({ round: 0, cards: [], remaining: 0 });
    }
  }, []);
  useEffect(() => {
    void load();
  }, [load]);

  const cards = deck?.cards ?? [];
  const card: ContribCard | undefined = cards[i];
  // "Stop here" ends the round early: the end card shows, with the file of what you answered.
  const [stopped, setStopped] = useState(false);
  const done = !!deck && (stopped || i >= cards.length);
  const count = (f: (r: Res, c: ContribCard) => boolean) => cards.filter((c) => res[c.card_key] && f(res[c.card_key], c)).length;
  const right = count((r) => r.verdict === "right");
  const skipped = count((r) => r.verdict === "skip" || r.verdict === "cant_tell");
  const wrong = count((r) => r.verdict === "wrong" || r.verdict === "people");
  const answered = right + skipped + wrong;

  const go = (n: number) => {
    setStopped(false);
    setI(Math.max(0, Math.min(cards.length, n)));
  };

  /** The card is gone the moment you answer; the save runs behind it and a failure brings it back. */
  const answer = (a: DeckAnswer) => {
    if (!card || !deck) return;
    const at = i;
    const was: ContribCard = card;
    const r: Res = a.people ? { verdict: "people", category: "people", project: null, note: a.note } : { verdict: a.verdict, category: a.category, project: a.project, note: a.note };
    optimistic(
      () => {
        setErr(null);
        setRes((x) => ({ ...x, [was.card_key]: r }));
        setI(at + 1);
      },
      () => md.contributeAnswer({ card: was, round: deck.round, verdict: r.verdict, category: r.category, project: r.project, note: r.note.trim() || null }),
      () => {
        setRes((x) => {
          const { [was.card_key]: _gone, ...rest } = x;
          return rest;
        });
        setI(at);
      },
      (m) => setErr(`Could not save that answer. ${m}`),
    );
  };

  const exportRound = async () => {
    try {
      setSaved(await md.contributeExport(cards.filter((c) => res[c.card_key]).map((c) => c.card_key)));
      setErr(null);
    } catch (e) {
      setErr(errText(e));
    }
  };

  return (
    <div className="m-contrib">
      <header className={`mc-top${inTauri ? " app" : ""}`} data-tauri-drag-region>
        <div className="mc-top-in" data-tauri-drag-region>
          <div className="mc-brand">
            <svg viewBox={DOME_VIEWBOX} width="20" height="20" aria-hidden="true">
              <path d={DOME_PATH} fill="currentColor" />
            </svg>
            <b>MyDay</b>
            <span className="mc-tag">Contribute</span>
            <button type="button" className="mc-back" onClick={() => md.openDay()}>
              Back to my day
            </button>
          </div>
          <div className="mc-tally">
            <span className="mc-pill">
              {answered} / {cards.length}
            </span>
            <span className="mc-pill good">{right} right</span>
            <span className="mc-pill bad">{wrong} wrong</span>
            <span className="mc-pill">{skipped} skipped</span>
            {!done && cards.length > 0 && (
              <button type="button" className="mc-back" onClick={() => setStopped(true)}>
                Stop here
              </button>
            )}
          </div>
        </div>
        {cards.length > 0 && (
          <div className="mc-dots" style={{ gridTemplateColumns: `repeat(${cards.length}, 1fr)` }}>
            {cards.map((c, n) => {
              const r = res[c.card_key];
              const cls = !r ? "" : r.verdict === "right" ? "good" : r.verdict === "wrong" || r.verdict === "people" ? "bad" : "skip";
              return <button key={c.card_key} className={`mc-dot ${cls} ${n === i ? "now" : ""}`} aria-label={`Card ${n + 1}`} onClick={() => go(n)} />;
            })}
          </div>
        )}
      </header>

      <main className="mc-main">
        {!deck && <p className="mc-muted">Finding moments to sort…</p>}
        {err && <p className="mc-err">{err}</p>}
        {deck && cards.length === 0 && <p className="mc-empty">Nothing new to sort yet. Use MyDay for a few more days and come back.</p>}

        {card && !done && <DeckCard data={deckData(card, i, cards.length)} cats={cats} projects={projects} onAnswer={answer} onBack={() => go(i - 1)} keys={false} />}

        {done && cards.length > 0 && (
          <section className="mc-done">
            <h1>{answered === cards.length ? `All ${cards.length} done` : stopped ? `Stopped after ${answered} card${answered === 1 ? "" : "s"}` : `${cards.length - answered} cards still open`}</h1>
            <div className="mc-tally big">
              <span className="mc-pill good">{right} right</span>
              <span className="mc-pill bad">{wrong} wrong</span>
              <span className="mc-pill">{skipped} skipped</span>
            </div>
            {answered < cards.length && (
              <button className="mc-link" onClick={() => go(Math.max(0, cards.findIndex((c) => !res[c.card_key])))}>
                Go to the first open card
              </button>
            )}
            <p>Your answers already improve MyDay on {THIS_MAC}. To help everyone, download the file, clean it with your own AI using the instructions at the top, and send it to us.</p>
            <div className="mc-actions end">
              <button className="mc-btn go" disabled={answered === 0} onClick={() => void exportRound()}>
                Download file
              </button>
              <button className="mc-btn" onClick={() => void load()}>
                Do {SIZE} more
              </button>
              <button className="mc-btn" onClick={() => md.openDay()}>
                I'm done, back to my day
              </button>
            </div>
            {saved && <p className="mc-saved">Saved to Downloads › {saved.split("/").filter(Boolean).pop()}</p>}
          </section>
        )}
      </main>

      <footer className="mc-foot">
        <button className="mc-link" onClick={() => setKeys(!keys)} aria-expanded={keys}>
          Keyboard shortcuts
        </button>
        {keys && (
          <dl className="mc-keys">
            {DECK_KEYS.map(([k, d]) => (
              <div key={k}>
                <dt>{k}</dt>
                <dd>{d}</dd>
              </div>
            ))}
          </dl>
        )}
      </footer>
    </div>
  );
}
