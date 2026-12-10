/**
 * Inline checking in the menu bar popover: a stack of check cards styled like the "Right now" card,
 * with the next ones peeking out behind it. It runs on the same question source (md.quickCheck),
 * the same answer write (saveBlockAnswer) and the same state machine and keys (useCheckDeck) as the
 * Quick check modal and the phone, so all of them stay in sync. Only block questions (a guess about
 * a stretch of time) are answered here; a repo, account or link question belongs to the full deck.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { md, type CategoryDef, type ProjectInfo, type Question, type Shot } from "../api";
import { cleanTitle } from "../titles";
import { deckData, frameIdx, isBlockQ, saveBlockAnswer, shotsOf } from "../QuickCheck";
import { answerText, type DeckAnswer, type DeckData } from "../deckModel";
import { useCheckDeck, type DeckCtl, type DeckView } from "../useCheckDeck";
import { AppIcon, catColor, ChevronIcon, errText, ExpandIcon, fmtDur, optimistic, prefersReducedMotion, ProjectMark, span, useAppIcons } from "../ui";

type Ghost = { id: number; q: Question; data: DeckData; view: DeckView; dir: "right" | "wrong" | "skip" };

export function CheckStack({ cats, projects, onChanged, onClose }: { cats: CategoryDef[]; projects: ProjectInfo[]; onChanged: () => void; onClose: () => void }) {
  const [qs, setQs] = useState<Question[] | null>(null);
  const [other, setOther] = useState(0);
  const [asked, setAsked] = useState(0);
  const [answered, setAnswered] = useState(0);
  const [err, setErr] = useState<string | null>(null);
  const [ghosts, setGhosts] = useState<Ghost[]>([]);
  const seq = useRef(0);

  useEffect(() => {
    let alive = true;
    md.quickCheck(true)
      .then((v) => {
        if (!alive) return;
        setQs(v.questions.filter(isBlockQ));
        setOther(v.questions.filter((q) => !isBlockQ(q)).length);
      })
      .catch((e) => alive && (setQs([]), setErr(errText(e))));
    return () => {
      alive = false;
    };
  }, []);

  const q = qs?.[0];
  const data: DeckData = q ? deckData(q, projects) : { id: "none", when: "", app: "", title: null, facts: [], guess: null, options: [] };
  const total = (qs?.length ?? 0) + asked;
  const icons = useAppIcons(q ? [q.bundle_id] : []);

  const leave = useCallback(
    (dir: Ghost["dir"], d: DeckData, v: DeckView) => {
      if (prefersReducedMotion() || !q) return;
      const id = ++seq.current;
      setGhosts((g) => [...g, { id, q, data: d, view: v, dir }]);
      window.setTimeout(() => setGhosts((g) => g.filter((x) => x.id !== id)), 240);
    },
    [q],
  );

  const drop = (done: Question) => {
    setQs((l) => (l ? l.filter((x) => x !== done) : l));
    setAsked((n) => n + 1);
  };
  const restore = (done: Question) => {
    setQs((l) => (l ? [done, ...l] : l));
    setAsked((n) => Math.max(0, n - 1));
  };

  /** The card is already gone; the save runs behind it, and a failure brings it back. */
  const onAnswer = (a: DeckAnswer) => {
    if (!q) return;
    const done = q;
    if (a.verdict === "skip" || a.verdict === "cant_tell" || !a.category) {
      void md.quickCheckSkip(done.key, done.start).catch(() => undefined);
      return drop(done);
    }
    const { category, project } = a;
    optimistic(
      () => {
        drop(done);
        setAnswered((n) => n + 1);
        setErr(null);
      },
      async () => {
        await saveBlockAnswer(done, { category, project, people: a.people }, false);
        onChanged();
      },
      () => {
        restore(done);
        setAnswered((n) => Math.max(0, n - 1));
      },
      (m) => setErr(`Could not save that answer. ${m}`),
    );
  };

  const { view, ctl } = useCheckDeck({ data, cats, projects, onAnswer, onEscape: onClose, onLeave: leave, notes: false, active: true });

  // All checked: a short confirmation, then back to the normal popover.
  const finished = qs !== null && !q;
  useEffect(() => {
    if (!finished || other > 0) return;
    const t = window.setTimeout(onClose, 2200);
    return () => window.clearTimeout(t);
  }, [finished, other, onClose]);

  if (qs === null) return <div className="gj-stack"><p className="gj-note">Opening the cards…</p></div>;

  return (
    <div className="gj-stack">
      <div className="gj-stack-head">
        <span className="gj-label">{q ? `Check · ${asked + 1} of ${total}` : "Check"}</span>
        <span className="gj-stack-links">
          <button onClick={() => md.openDayView("check")} title="Open the full deck in MyDay">
            Open in MyDay
          </button>
          <button onClick={onClose} aria-label="Close the cards">
            Close
          </button>
        </span>
      </div>
      <div className="gj-deck">
        {q && qs.slice(1, 3).map((b, n) => <div key={b.key + b.start} className="gj-behind" style={{ ["--n" as string]: n + 1 }} aria-hidden="true" />).reverse()}
        {ghosts.map((g) => (
          <div key={g.id} className={`gj-ghost ${g.dir}`} aria-hidden="true" ref={(el) => el?.setAttribute("inert", "")}>
            <Face q={g.q} data={g.data} view={g.view} ctl={ctl} cats={cats} projects={projects} icons={icons} live={false} />
          </div>
        ))}
        {q ? (
          <Face key={data.id} q={q} data={data} view={view} ctl={ctl} cats={cats} projects={projects} icons={icons} live />
        ) : (
          <section className="gj-block gj-allset" style={{ ["--c" as string]: "var(--move)" }}>
            <div className="gj-block-title">
              <b>All checked</b>
            </div>
            <div className="gj-block-meta">
              <span className="what">
                {answered ? `${answered === 1 ? "One answer" : `${answered} answers`} saved. Each one teaches MyDay.` : asked ? "Skipped blocks keep their label." : "Every block has a label MyDay is sure of."}
              </span>
            </div>
            {other > 0 && (
              <div className="gj-fix">
                <span className="q">{other === 1 ? "One more question needs the full deck." : `${other} more questions need the full deck.`}</span>
                <button onClick={() => md.openDayView("check")}>Open in MyDay</button>
              </div>
            )}
          </section>
        )}
      </div>
      {q && <p className="gj-keys">→ right · ← wrong · U can't tell · P people · S skip</p>}
      {err && <p className="gj-err">{err}</p>}
    </div>
  );
}

/** One check card, in the Right now card's look. `live` false is the copy that is leaving. */
function Face({ q, data, view, ctl, cats, projects, icons, live }: { q: Question; data: DeckData; view: DeckView; ctl: DeckCtl; cats: CategoryDef[]; projects: ProjectInfo[]; icons: Record<string, string>; live: boolean }) {
  const guess = data.guess;
  const fix = view.fix;
  const click = (f: () => void) => (live ? f : undefined);
  const unsure = q.confidence < 0.8;
  const title = q.title ? cleanTitle({ title: q.title, domain: q.domain, app: q.app }) : q.app;
  const [shots, setShots] = useState<Shot[] | null>(null);
  const [showShots, setShowShots] = useState(false);
  return (
    <section className="gj-block gj-qcard" style={{ ["--c" as string]: catColor(guess?.category ?? "other", cats) }}>
      <div className="gj-block-top">
        <span className="gj-label">{span(q.start, q.end)}</span>
        <span className="gj-len">
          {fmtDur(q.minutes * 60_000)}
          {live && (
            <button
              className="gj-expand"
              aria-label={showShots ? "Hide screenshots" : "Show screenshots"}
              aria-pressed={showShots}
              onClick={() => {
                setShowShots((v) => !v);
                if (shots === null) md.screenshots(q.start, q.end).then((all) => setShots(shotsOf(all, q))).catch(() => setShots([]));
              }}
            >
              <ExpandIcon size={13} />
            </button>
          )}
        </span>
      </div>
      <div className="gj-block-title">
        {guess?.project && <ProjectMark name={guess.project} info={projects.find((x) => x.name === guess.project)} size={18} />}
        <b>{title}</b>
      </div>
      <div className="gj-block-meta">
        <span className="apps">
          <AppIcon bundle={q.bundle_id} name={q.app} icons={icons} size={16} />
        </span>
        <span className="what">{[q.app, q.domain].filter(Boolean).join(" · ")}</span>
      </div>
      {live && showShots && <ShotPeek shots={shots} />}
      <div className="gj-fix gj-guess">
        {guess ? (
          <>
            <span className="gj-cat" style={{ ["--c" as string]: catColor(guess.category, cats) }}>
              <i />
              {answerText(guess, cats)}
            </span>
            {unsure && <span className="gj-unsure">unsure</span>}
          </>
        ) : (
          <span className="gj-unsure">No answer yet</span>
        )}
        <span className="gj-ans">
          <button className="bad" onClick={click(ctl.sayWrong)}>
            Wrong
          </button>
          <button className="good" disabled={!guess} onClick={click(ctl.sayRight)}>
            Right
          </button>
        </span>
      </div>
      {fix && (
        <div className="gj-pick">
          <div className="gj-chips">
            {ctl.wcats.map((c, n) => (
              <button key={c.id} className={fix.category === c.id ? "on" : ""} style={{ ["--c" as string]: catColor(c.id, cats) }} onClick={click(() => ctl.pick(c.id))}>
                <i />
                {c.name}
                {live && <kbd>{n + 1}</kbd>}
              </button>
            ))}
          </div>
          {fix.category === "work" && (
            <div className="gj-chips">
              {ctl.names.slice(0, 5).map((p, n) => (
                <button key={p} className={fix.project === p ? "on" : ""} style={{ ["--c" as string]: "var(--work)" }} onClick={click(() => ctl.setFix({ ...fix, project: p, other: "" }))}>
                  {p}
                  {live && <kbd>{n + 5}</kbd>}
                </button>
              ))}
            </div>
          )}
          <div className="gj-chips">
            <button style={{ ["--c" as string]: catColor("people", cats) }} onClick={click(ctl.people)}>
              <i />
              People{live && <kbd>P</kbd>}
            </button>
            <button onClick={click(ctl.cantTell)}>Can't tell{live && <kbd>U</kbd>}</button>
            <button onClick={click(ctl.skip)}>Skip{live && <kbd>S</kbd>}</button>
            <button className="gj-save" disabled={!fix.category} onClick={click(ctl.save)}>
              Save{live && <kbd>Enter</kbd>}
            </button>
          </div>
        </div>
      )}
      {!fix && live && (
        <div className="gj-chips gj-minor">
          <button onClick={click(ctl.cantTell)}>Can't tell<kbd>U</kbd></button>
          <button onClick={click(ctl.people)}>People<kbd>P</kbd></button>
          <button onClick={click(ctl.skip)}>Skip<kbd>S</kbd></button>
        </div>
      )}
    </section>
  );
}

/** One screenshot of the block, stepping through up to eight frames. */
function ShotPeek({ shots }: { shots: Shot[] | null }) {
  const [fi, setFi] = useState(0);
  const frames = shots ? frameIdx(shots.length) : [];
  const shot = shots && frames.length ? shots[frames[Math.min(fi, frames.length - 1)]] : undefined;
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    setSrc(null);
    if (shot) md.screenshotThumb(shot.path).then((t) => alive && setSrc(t));
    return () => {
      alive = false;
    };
  }, [shot?.path]);
  if (shots === null) return <div className="gj-shot loading" aria-hidden="true" />;
  if (!shot) return <p className="gj-note">No screenshots for this block.</p>;
  return (
    <div className="gj-shot">
      {src && <img src={src} alt="Screenshot of this block" draggable={false} />}
      {fi > 0 && (
        <button className="nav prev" aria-label="Previous screenshot" onClick={() => setFi(fi - 1)}>
          <ChevronIcon dir="left" size={14} />
        </button>
      )}
      {fi < frames.length - 1 && (
        <button className="nav next" aria-label="Next screenshot" onClick={() => setFi(fi + 1)}>
          <ChevronIcon dir="right" size={14} />
        </button>
      )}
    </div>
  );
}
