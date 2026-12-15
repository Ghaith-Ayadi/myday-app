import { useCallback, useEffect, useLayoutEffect, useRef, useState, type MutableRefObject } from "react";
import { md, type CategoryDef, type ProjectInfo, type Question, type QuestionAbout, type QuickCheckView, type Shot } from "./api";
import { cleanTitle } from "./titles";
import { DeckCard, answerText, projectNames, type DeckAnswer, type DeckData } from "./DeckCard";
import { Lightbox } from "./Shots";
import { catColor, catName, ChevronIcon, ExpandIcon, errText, fmtDur, hhmm, localDate, optimistic, span } from "./ui";
import { AppLogo, SiteIcon } from "./logos";
import { K, QcCard, accountOf as qcAccountOf, folderName, isRuleKind, qcKind, qcTitle, type QcBlock } from "./QcCard";

/**
 * `?rehearse` in a browser preview (or against `myday --dev-api`): answers are only listed, never
 * saved, and Reset deals the same cards again. For trying the cards on real questions.
 */
const REHEARSE = typeof window !== "undefined" && new URLSearchParams(window.location.search).has("rehearse");

export { answerText };

/** A switch that states the rule it would make: "Make this a rule: all youtube.com time as Play". */
export function RuleToggle({ on, onChange, subject, choice, kbd }: { on: boolean; onChange: (v: boolean) => void; subject: string; choice: string; kbd?: string }) {
  return (
    <label className="m-rule">
      <button type="button" className="m-toggle" aria-pressed={on} aria-label="Make this a rule" onClick={() => onChange(!on)} />
      <span>
        Make this a rule: all <b>{subject}</b> time as <b>{choice}</b>
      </span>
      {kbd && <span className="m-kbd">{kbd}</span>}
    </label>
  );
}

/**
 * Should Quick check open by itself? Only for mode morning or evening with questions, once per mode
 * per day (remembered in the "quick_check_last" setting as "YYYY-MM-DD:mode").
 */
export async function quickCheckDue(): Promise<QuickCheckView | null> {
  const v = await md.quickCheck(false);
  if ((v.mode !== "morning" && v.mode !== "evening") || !v.questions.length) return null;
  const mark = `${localDate(new Date())}:${v.mode}`;
  const last = await md.getSetting("quick_check_last").catch(() => null);
  if (last === mark) return null;
  await md.setSetting("quick_check_last", mark).catch(() => undefined);
  return v;
}

/** "Repo X is project ..." (one per unknown git repo). Answered with a project; stored as a repo rule. */
const isRepoQ = (q: Question) => q.key.startsWith("repo:");
/** "Claude project P is repo R?" Answered yes or no. */
const isLinkQ = (q: Question) => q.key.startsWith("link2:");
/** "<Notion workspace> X: which project, or mixed?" Key "account:<bundle id>|<name>". Answered with a project or Mixed. */
const isAccountQ = (q: Question) => q.key.startsWith("account:");
const accountOf = (q: Question) => {
  const rest = q.key.slice(8);
  const i = rest.indexOf("|");
  return { bundle: rest.slice(0, i), name: rest.slice(i + 1) };
};

/**
 * Work that no project claims, asked because the project (not the category) is unsure: the card asks
 * "which project?" with the projects as buttons, instead of a Right/Wrong on "Work" (a tester: a
 * "Work, fairly sure" card hid that the question was the project).
 */
export const isProjectQ = (q: Question) =>
  !isLinkQ(q) && !isRepoQ(q) && !isAccountQ(q) && q.current.category === "work" && (!q.current.project || q.current.project === "No project");

/** A block question (a guess about a stretch of time), as opposed to a repo, account or link card. */
export const isBlockQ = (q: Question) => !isLinkQ(q) && !isRepoQ(q) && !isAccountQ(q);

/**
 * Saves a Right, Wrong or People answer to a block question: the one write the Quick check modal,
 * the phone sheet and the menu bar popover's stack all use, so they stay in sync.
 */
export async function saveBlockAnswer(q: Question, a: { category: string; project: string | null; people?: boolean }, always: boolean) {
  await md.quickCheckAnswer({ windowIds: q.window_ids, start: q.start, end: q.end, category: a.category, project: a.project, always });
  if (a.people) await md.addBlock({ start: q.start, end: q.end, category: "people", project: null, note: "From Quick check" });
}

/** The most project buttons a repo or account card shows (the keys 1-9, less Mixed). */
const MAX_CHOICES = 8;

/**
 * What the shared card shows for a question. A block is a guess to say Right or Wrong to; a repo, an
 * account or a link has its own choices in the same card.
 */
export function deckData(q: Question, projects: ProjectInfo[], askProject = false, about?: QuestionAbout): DeckData {
  const when = `${span(q.start, q.end)} · ${fmtDur(q.minutes * 60_000)}`;
  const time = { k: "Time", v: `${Math.max(0.1, Math.round(q.minutes * 10) / 10)} min` };
  const base = { id: `${q.key}@${q.start}`, when, app: q.app, options: q.options, context: q.context };
  if (isLinkQ(q)) {
    return { ...base, title: q.label, facts: [time], guess: null, why: q.why, custom: { says: "Same project?", choices: [{ id: "link-no", label: "No" }, { id: "link-yes", label: q.current.project ? `Yes, same project (${q.current.project})` : "Yes, same project" }], right: "link-yes", wrong: "link-no" } };
  }
  if (isAccountQ(q)) {
    const names = q.options.filter((o) => o.project).map((o) => o.project as string);
    return { ...base, title: q.title, facts: [time], guess: null, why: q.why, custom: { says: "Which project is this account?", choices: [...names.slice(0, MAX_CHOICES).map((p) => ({ id: `p:${p}`, label: p, category: "work" })), { id: "mixed", label: "Mixed" }], input: "Another project" } };
  }
  if (isRepoQ(q)) {
    const names = projectNames(projects, q.options).slice(0, MAX_CHOICES);
    return { ...base, title: q.label, facts: [{ k: "Folder", v: q.repo ?? "" }, time], guess: null, why: q.why, custom: { says: "Which project is this repo?", choices: names.map((p) => ({ id: `p:${p}`, label: p, category: "work" })), input: "Another project" } };
  }
  if (askProject && isProjectQ(q)) {
    // A Claude desktop project no project claims yet: name it, and offer it as a project of its own.
    const cp = about?.claude_project;
    const all = projectNames(projects, q.options).filter((p) => p !== "No project");
    const isNew = !!cp && !all.some((p) => p.toLowerCase() === cp.toLowerCase());
    const names = all.slice(0, isNew ? MAX_CHOICES - 1 : MAX_CHOICES);
    const title = q.title ? cleanTitle({ title: q.title, domain: q.domain, app: q.app }) : q.label;
    return {
      ...base,
      title: cp && (!q.title || q.title === "Project chat") ? cp : title,
      facts: [...(q.domain ? [{ k: "Site", v: q.domain }] : []), ...(cp ? [{ k: "Claude project", v: cp }] : []), time],
      guess: null,
      why: q.why,
      custom: {
        says: cp ? `Work. Which project is Claude project ${cp}?` : "Work. Which project?",
        choices: [...names.map((p) => ({ id: `p:${p}`, label: p, category: "work" })), ...(isNew ? [{ id: `p:${cp}`, label: `New project: ${cp}`, category: "work" }] : []), { id: "none", label: "No project" }],
        input: "Another project",
      },
    };
  }
  return {
    ...base,
    title: q.title ? cleanTitle({ title: q.title, domain: q.domain, app: q.app }) : null,
    facts: [...(q.domain ? [{ k: "Site", v: q.domain }] : []), time],
    guess: q.current.category ? { category: q.current.category, project: q.current.project } : null,
    confidence: q.confidence,
    why: q.why,
  };
}

/** The block's own screenshots (its windows), else every screenshot in its time range. */
export function shotsOf(all: Shot[], q: Question): Shot[] {
  const mine = all.filter((s) => s.window_id != null && q.window_ids.includes(s.window_id));
  return mine.length ? mine : all;
}

/** Up to eight frames spread evenly over the block, as indexes into its screenshots. */
const MAX_FRAMES = 8;
export function frameIdx(n: number): number[] {
  if (n <= MAX_FRAMES) return Array.from({ length: n }, (_, i) => i);
  return Array.from({ length: MAX_FRAMES }, (_, i) => Math.round((i * (n - 1)) / (MAX_FRAMES - 1)));
}

/** Full-size images already read, so stepping back is instant (a handful at most). */
const fullCache = new Map<string, string>();
function remember(path: string, src: string) {
  fullCache.set(path, src);
  if (fullCache.size > 12) fullCache.delete(fullCache.keys().next().value!);
}

/** Moves the card's screenshot from the keyboard: step frames, open full size. */
type ShotCtl = { step: (d: number) => void; open: () => void };

/**
 * The block's screenshots in the card's empty space (Mac only). Hover across it to skim, the ticks
 * or the arrows step, a click opens the full-size viewer (done by the card, so a drag never opens it).
 */
function CardShot({ shots, fi, setFi, frames }: { shots: Shot[] | undefined; fi: number; setFi: (i: number) => void; frames: number[] }) {
  const shot = shots && frames.length ? shots[frames[Math.min(fi, frames.length - 1)]] : undefined;
  const [src, setSrc] = useState<{ path: string; src: string } | null>(null);
  useEffect(() => {
    if (!shot) return;
    let alive = true;
    const full = fullCache.get(shot.path);
    if (full) {
      setSrc({ path: shot.path, src: full });
      return;
    }
    md.screenshotThumb(shot.path).then((t) => alive && t && setSrc((s) => (s?.path === shot.path ? s : { path: shot.path, src: t })));
    // The full image once the frame rests a moment (not on every skim step).
    const id = window.setTimeout(() => {
      md.screenshotData(shot.path).then((d) => {
        if (!d) return;
        remember(shot.path, d);
        if (alive) setSrc({ path: shot.path, src: d });
      });
    }, 220);
    // Warm the neighbours' thumbnails so skimming stays smooth.
    frames.forEach((f) => shots && md.screenshotThumb(shots[f].path));
    return () => {
      alive = false;
      window.clearTimeout(id);
    };
  }, [shot?.path]);
  if (shots === undefined) return <div className="m-qc-shot loading" aria-hidden="true" />;
  if (!shot) return null;
  const n = shots.indexOf(shot) + 1;
  return (
    <div className="m-qc-shot" data-shot="1">
      {src && <img src={src.src} alt={`Screenshot at ${hhmm(shot.at)}`} draggable={false} />}
      <span className="m-qc-shot-at">
        {hhmm(shot.at)}
        {shots.length > 1 && ` \u00b7 ${n}/${shots.length}`}
      </span>
      <span className="m-qc-shot-zoom" aria-hidden="true">
        <ExpandIcon size={14} />
      </span>
      {fi > 0 && (
        <button type="button" className="m-qc-shot-nav prev" onClick={() => setFi(fi - 1)} aria-label="Previous screenshot">
          <ChevronIcon dir="left" size={16} />
        </button>
      )}
      {fi < frames.length - 1 && (
        <button type="button" className="m-qc-shot-nav next" onClick={() => setFi(fi + 1)} aria-label="Next screenshot">
          <ChevronIcon dir="right" size={16} />
        </button>
      )}
    </div>
  );
}

/**
 * The block's screenshots inside the card (Mac only), compact. Hover across it to skim, the ticks or
 * the arrows step, a click opens the full-size viewer.
 */
function ShotStrip({ shots, shotCtl, onOpenShot }: { shots: Shot[] | undefined; shotCtl: MutableRefObject<ShotCtl | null>; onOpenShot: (shots: Shot[], index: number) => void }) {
  const [fi, setFi] = useState(0);
  const frames = shots ? frameIdx(shots.length) : [];
  const openShot = useCallback(() => {
    if (shots?.length && frames.length) onOpenShot(shots, frames[Math.min(fi, frames.length - 1)]);
  }, [shots, frames.length, fi, onOpenShot]);
  useEffect(() => {
    shotCtl.current = { step: (dd) => setFi((x) => Math.max(0, Math.min(frames.length - 1, x + dd))), open: openShot };
    return () => {
      shotCtl.current = null;
    };
  }, [frames.length, openShot, shotCtl]);
  const skim = (e: React.MouseEvent<HTMLDivElement>) => {
    if (frames.length < 2 || (e.target as HTMLElement).closest("button")) return;
    const r = e.currentTarget.getBoundingClientRect();
    setFi(Math.max(0, Math.min(frames.length - 1, Math.floor(((e.clientX - r.left) / r.width) * frames.length))));
  };
  return (
    <div onMouseMove={skim} onClick={(e) => !(e.target as HTMLElement).closest("button") && openShot()}>
      <CardShot shots={shots} fi={fi} setFi={setFi} frames={frames} />
    </div>
  );
}

/** Quick check: one unsure block at a time in the same card as "I want to contribute more". Mac modal and phone sheet share it. */
function PhoneDeck({
  cats,
  projects,
  initial,
  onChanged,
  onClose,
  mobile,
  onCount,
}: {
  cats: CategoryDef[];
  projects: ProjectInfo[];
  /** Questions already fetched (auto open); otherwise asks with force=true. */
  initial: QuickCheckView | null;
  onChanged: () => void;
  onClose: () => void;
  mobile?: boolean;
  /** How many questions are left, whenever that changes: the "N to check" pill follows the sheet. */
  onCount?: (n: number) => void;
}) {
  const [view, setView] = useState<QuickCheckView | null>(initial);
  const dealt = useRef<QuickCheckView | null>(initial);
  if (!dealt.current && view) dealt.current = view;
  const [, setLog] = useState<string[]>([]);
  const left = view?.questions.length;
  const onCountRef = useRef(onCount);
  onCountRef.current = onCount;
  useEffect(() => {
    if (left != null) onCountRef.current?.(left);
  }, [left]);
  const [asked, setAsked] = useState(0);
  const [answered, setAnswered] = useState(0);
  const [always, setAlways] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const shotCtl = useRef<ShotCtl | null>(null);
  // Mac only: each block's screenshots, by question, fetched for the current card and the next.
  const [shotsBy, setShotsBy] = useState<Record<string, Shot[]>>({});
  const [lb, setLb] = useState<{ list: Shot[]; i: number } | null>(null);

  useEffect(() => {
    if (initial) return;
    let alive = true;
    md.quickCheck(true)
      .then((v) => alive && setView(v))
      .catch((e) => alive && setErr(errText(e)));
    return () => {
      alive = false;
    };
  }, [initial]);

  const q = view?.questions[0];
  const nextQ = view?.questions[1];
  const total = (view?.questions.length ?? 0) + asked;
  const qid = (x: Question) => `${x.key}@${x.start}`;
  /**
   * Cards with the "Make this a rule" switch: every block card, and a "which project?" card when
   * its rule names a site, a folder or a Claude project. Never an app-wide rule for a project: one
   * app (a terminal, Claude) spans projects.
   */
  const ruleable = (x: Question) => isBlockQ(x) && (!isProjectQ(x) || !!view?.about?.[x.key]?.narrow);
  // A Claude project is one body of work: its card starts with the rule on, so one answer places
  // all of it (you can switch it off for a project that mixes work).
  const qKey = q ? qid(q) : null;
  useEffect(() => {
    if (q && isProjectQ(q) && view?.about?.[q.key]?.claude_project) setAlways(true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [qKey]);

  useEffect(() => {
    if (mobile) return;
    let alive = true;
    for (const x of [q, nextQ]) {
      if (!x || shotsBy[qid(x)]) continue;
      if (isLinkQ(x) || isAccountQ(x) || isRepoQ(x)) {
        setShotsBy((m) => ({ ...m, [qid(x)]: [] }));
        continue;
      }
      md.screenshots(x.start, x.end)
        .then((all) => alive && setShotsBy((m) => ({ ...m, [qid(x)]: shotsOf(all, x) })))
        .catch(() => alive && setShotsBy((m) => ({ ...m, [qid(x)]: [] })));
    }
    return () => {
      alive = false;
    };
  }, [mobile, q?.key, q?.start, nextQ?.key, nextQ?.start]);

  const next = useCallback(() => {
    setView((v) => (v ? { ...v, questions: v.questions.slice(1) } : v));
    setAsked((n) => n + 1);
    setAlways(false);
    setErr(null);
  }, []);

  /** The card is already gone; the save runs behind it, and a failure brings the card back. */
  const settle = useCallback(
    (done: Question, save: () => Promise<unknown>, said?: string) =>
      optimistic(
        () => {
          next();
          setAnswered((n) => n + 1);
          if (said) setLog((l) => [...l, said]);
        },
        async () => {
          if (REHEARSE) return;
          await save();
          onChanged();
        },
        () => {
          setView((v) => (v ? { ...v, questions: [done, ...v.questions] } : v));
          setAsked((n) => Math.max(0, n - 1));
          setAnswered((n) => Math.max(0, n - 1));
        },
        (m) => setErr(`Could not save that answer. ${m}`),
      ),
    [next, onChanged],
  );

  /** Skip and Can't tell: the block keeps its label and is not asked again today. Best effort. */
  const skip = useCallback(() => {
    if (!q) return;
    if (!REHEARSE) void md.quickCheckSkip(q.key, q.start).catch(() => undefined);
    setLog((l) => [...l, `Skipped: ${q.repo && isRepoQ(q) ? q.repo.split("/").filter(Boolean).pop() : (q.title ?? q.label)}`]);
    next();
  }, [q, next]);

  /** Right or Wrong (and People) on a block. */
  const answer = (a: DeckAnswer) => {
    if (!q) return;
    if (a.verdict === "skip" || a.verdict === "cant_tell" || !a.category) return skip();
    const { category, project } = a;
    settle(q, () => saveBlockAnswer(q, { category, project, people: a.people }, always));
  };

  /** A choice on a link, repo or account card. */
  const choose = (id: string, typed?: string) => {
    if (!q) return;
    if (id === "skip") return skip();
    if (isLinkQ(q)) {
      const yes = id === "link-yes";
      return settle(q, () => md.quickCheckLink(q.title ?? q.key.slice(6).split("|")[0], yes ? (q.repo ?? "") : "", yes ? undefined : (q.repo ?? undefined)), `${q.label} ${yes ? "Yes, one thing" : "No, unrelated"}`);
    }
    const project = id === "typed" ? (typed ?? "").trim() : id.startsWith("p:") ? id.slice(2) : null;
    if (isProjectQ(q)) {
      if (id !== "none" && !project) return;
      // With the rule on (only offered for a site, a folder or a Claude project), every later
      // window of it follows the answer, so it is not asked again.
      const rule = always && !!view?.about?.[q.key]?.narrow;
      return settle(q, () => saveBlockAnswer(q, { category: "work", project: id === "none" ? null : project }, rule));
    }
    if (isAccountQ(q)) {
      if (id !== "mixed" && !project) return;
      const acct = accountOf(q);
      return settle(q, () => md.quickCheckAccount(acct.bundle, acct.name, id === "mixed" ? null : project), `${acct.name}: ${id === "mixed" ? "Mixed" : project}`);
    }
    if (isRepoQ(q) && q.repo && project) {
      const repo = q.repo;
      return settle(q, () => md.quickCheckRepo(repo, project), `${repo.split("/").filter(Boolean).pop()}: ${project}`);
    }
  };

  // The keys the card does not know: A (the rule), up and down (screenshots), Space (full size).
  const onKey = (e: KeyboardEvent) => {
    if (!q) return false;
    const blockQ = ruleable(q);
    const take = () => {
      e.preventDefault();
      e.stopImmediatePropagation();
      return true;
    };
    if ((e.key === "a" || e.key === "A") && blockQ) {
      setAlways((v) => !v);
      return take();
    }
    if ((e.key === "ArrowUp" || e.key === "ArrowDown") && shotCtl.current) {
      shotCtl.current.step(e.key === "ArrowUp" ? -1 : 1);
      return take();
    }
    if (e.key === " " && shotCtl.current && (e.target as HTMLElement | null)?.tagName !== "BUTTON") {
      shotCtl.current.open();
      return take();
    }
    return false;
  };

  // With no card left, Escape still closes.
  useEffect(() => {
    if (q) return;
    const h = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || document.querySelector(".m-lightbox")) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      onClose();
    };
    window.addEventListener("keydown", h, true);
    return () => window.removeEventListener("keydown", h, true);
  }, [q, onClose]);

  if (!view) return <div className="m-empty">{err ?? "Loading..."}</div>;
  const blockQ = !!q && ruleable(q);

  return (
    <div className={`m-qc ${mobile ? "mobile" : ""}`}>
      <div className="who">
        <span>Quick check{q ? ` · ${asked + 1} of ${total}` : ""}</span>
        <span>·</span>
        <span>{view.mode === "morning" ? "Yesterday's unsure blocks" : "Unsure blocks"}</span>
        <button className="m-btn ghost sm" style={{ marginLeft: "auto" }} onClick={onClose} aria-label="Close">
          Close
        </button>
      </div>
      {!q ? (
        <>
          <div className="m-qc-done">{asked === 0 ? "Nothing to ask." : answered ? "All settled." : "Skipped for now."}</div>
          <p className="m-small m-muted" style={{ margin: "4px 0 14px" }}>
            {asked === 0
              ? "Every block today has a label MyDay is sure of."
              : answered
                ? `${answered === 1 ? "One answer" : `${answered} answers`} saved. Each one teaches MyDay.`
                : "Skipped blocks keep their current label."}
          </p>
          <div className="m-rowx" style={{ justifyContent: "flex-end" }}>
            <button className="m-btn primary" onClick={onClose}>
              Done
            </button>
          </div>
        </>
      ) : (
        <>
          <DeckCard
            data={deckData(q, projects, true, view.about?.[q.key])}
            cats={cats}
            projects={projects}
            onAnswer={answer}
            onChoose={choose}
            onEscape={onClose}
            onKey={onKey}
            notes={false}
            compact
            keys={!mobile}
            media={mobile || isLinkQ(q) || isAccountQ(q) || shotsBy[qid(q)]?.length === 0 ? undefined : <ShotStrip key={qid(q)} shots={shotsBy[qid(q)]} shotCtl={shotCtl} onOpenShot={(list, i) => setLb({ list, i })} />}
            foot={
              blockQ
                ? (choice) => <RuleToggle on={always} onChange={setAlways} subject={view.always[q.key] ?? q.domain ?? q.app} choice={choice ? answerText(choice, cats) : "your answer"} kbd={mobile ? undefined : "A"} />
                : undefined
            }
          />
          {isRepoQ(q) && <div className="m-small m-muted" style={{ marginTop: 8 }}>Every window in this repo, and its worktrees, will go to the project you pick.</div>}
          {isAccountQ(q) && <div className="m-small m-muted" style={{ marginTop: 8 }}>Every window in this account will go to the project you pick. Mixed leaves them to the other rules.</div>}
          {err && <div className="m-err" style={{ marginTop: 8 }}>{err}</div>}
          {lb && (
            <Lightbox
              shots={lb.list}
              index={lb.i}
              onClose={() => setLb(null)}
              onDeleted={(p) => {
                setShotsBy((m) => Object.fromEntries(Object.entries(m).map(([k, v]) => [k, v.filter((x) => x.path !== p)])));
                setLb((l) => (l ? { ...l, list: l.list.filter((x) => x.path !== p) } : l));
              }}
            />
          )}
        </>
      )}
    </div>
  );
}

/** The Mac's Quick check: a modal over the Day window, focus kept inside. */
export function QuickCheckModal(p: { cats: CategoryDef[]; projects: ProjectInfo[]; initial: QuickCheckView | null; onChanged: () => void; onClose: () => void }) {
  const card = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    card.current?.focus();
    const onTab = (e: KeyboardEvent) => {
      if (e.key !== "Tab" || !card.current) return;
      const f = [...card.current.querySelectorAll<HTMLElement>("button:not([disabled]), input, select, textarea")].filter((x) => x.offsetParent !== null);
      if (!f.length) return;
      if (e.shiftKey && (document.activeElement === f[0] || document.activeElement === card.current)) {
        e.preventDefault();
        f[f.length - 1].focus();
      } else if (!e.shiftKey && document.activeElement === f[f.length - 1]) {
        e.preventDefault();
        f[0].focus();
      }
    };
    window.addEventListener("keydown", onTab, true);
    return () => {
      window.removeEventListener("keydown", onTab, true);
      prev?.focus?.();
    };
  }, []);
  return (
    <div className="m-modal-scrim" onMouseDown={(e) => e.target === e.currentTarget && p.onClose()}>
      <div className="m-modal m-qc-modal" role="dialog" aria-modal="true" aria-label="Quick check" ref={card} tabIndex={-1}>
        <QuickCheckDeck {...p} />
      </div>
    </div>
  );
}

type DeckProps = Parameters<typeof PhoneDeck>[0];

/** Quick check: the phone keeps the older DeckCard; the Mac gets the Dec 12 cards (QcCard). */
export function QuickCheckDeck(p: DeckProps) {
  return p.mobile ? <PhoneDeck {...p} /> : <MacDeck {...p} />;
}

/** What a card was answered with, for coming back to it and for the summary. */
type Done = { said: string; category: string | null; project: string | null; minutes: number; rule?: boolean; skipped?: boolean };

const qid = (x: Question) => `${x.key}@${x.start}`;

/** The two-column card's measures (see qc.css): right column, gap, card padding both sides. */
const RIGHT_W = 460;
const GAP = 28;
const PAD2 = 40;
/** Height the left column spends on everything but the big screenshot. */
const LEFT_CHROME = 252;
/** Until a screenshot has loaded: the shape MyDay saves a MacBook screen at (1600 x 1000). */
const SHOT_RATIO = 1.6;

/**
 * The Mac deck. All cards stay dealt: you can step back and forth above Skip and Save (or Shift ← →),
 * and an answer moves on to the next card still open. The whole deck fits the window, so the
 * page never scrolls and the action bar is in the same place on every card.
 */
function MacDeck({ cats, projects, initial, onChanged, onClose, onCount }: DeckProps) {
  const [view, setView] = useState<QuickCheckView | null>(initial);
  const dealt = useRef<QuickCheckView | null>(initial);
  if (!dealt.current && view) dealt.current = view;
  const [err, setErr] = useState<string | null>(null);
  const [idx, setIdx] = useState(0);
  const [done, setDone] = useState<Record<string, Done>>({});
  const [always, setAlways] = useState(false);
  const [shotsBy, setShotsBy] = useState<Record<string, Shot[]>>({});
  const [lb, setLb] = useState<{ list: Shot[]; i: number } | null>(null);
  const root = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (initial) return;
    let alive = true;
    md.quickCheck(true)
      .then((v) => alive && setView(v))
      .catch((e) => alive && setErr(errText(e)));
    return () => {
      alive = false;
    };
  }, [initial]);

  // The deck takes the window's height below the top bar: no page scroll, the bar never moves.
  useLayoutEffect(() => {
    // The screenshot shape, taken from the first full screenshot that loads and then kept: frames
    // differ (a video full screen, a window), and the card must not change width under you.
    let shape = 0;
    const fit = () => {
      const el = root.current;
      if (!el) return;
      const page = el.closest(".hxa-checkpage") as HTMLElement | null;
      if (!page) return;
      // Offsets, not the bounding box: the page rises in with a transform, which would throw this off.
      let top = 0;
      for (let n: HTMLElement | null = el; n; n = n.offsetParent as HTMLElement | null) top += n.offsetTop;
      const pad = parseFloat(getComputedStyle(page).paddingBottom) || 0;
      const h = Math.max(520, window.innerHeight - top - pad - 30);
      el.style.setProperty("--qc-h", `${h}px`);
      // The left column is as wide as the screenshot is at the height it gets, so the big
      // screenshot has no bars at its sides or above it. The height doesn't depend on the width
      // (title lines, small frames and scrub bar are fixed), so one measure is enough. Cards with
      // no screenshot keep the width, so the buttons stay put.
      const room = page.clientWidth - RIGHT_W - GAP - PAD2;
      const big = el.querySelector(".qc-big") as HTMLElement | null;
      const img = big?.querySelector("img") as HTMLImageElement | null;
      if (!shape && img?.naturalWidth && img.naturalWidth >= 1000) shape = img.naturalWidth / img.naturalHeight;
      const ratio = shape || SHOT_RATIO;
      if (!big && el.style.getPropertyValue("--qc-lw")) return;
      const bigH = big ? big.clientHeight : h - LEFT_CHROME;
      const lw = Math.round(Math.max(420, Math.min(room, bigH * ratio + 2)));
      el.style.setProperty("--qc-lw", `${lw}px`);
      el.style.maxWidth = `${lw + RIGHT_W + GAP + PAD2}px`;
    };
    fit();
    const el = root.current;
    window.addEventListener("resize", fit);
    // Again once the first full screenshot loads: its shape sets the width, once.
    const onLoad = () => {
      if (!shape) fit();
    };
    el?.addEventListener("load", onLoad, true);
    return () => {
      window.removeEventListener("resize", fit);
      el?.removeEventListener("load", onLoad, true);
    };
  }, [view != null]);

  const qs = view?.questions ?? [];
  const q = idx < qs.length ? qs[idx] : undefined;
  const open = qs.filter((x) => !done[qid(x)]).length;
  const onCountRef = useRef(onCount);
  onCountRef.current = onCount;
  useEffect(() => {
    if (view) onCountRef.current?.(open);
  }, [open, view]);

  const ruleable = (x: Question) => isBlockQ(x) && (!isProjectQ(x) || !!view?.about?.[x.key]?.narrow);
  const qKey = q ? qid(q) : null;
  // A Claude project is one body of work: its card starts with the rule on.
  useEffect(() => {
    setAlways(!!(q && isProjectQ(q) && view?.about?.[q.key]?.claude_project));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [qKey]);

  // Screenshots for this card and the next.
  useEffect(() => {
    let alive = true;
    for (const x of [q, qs[idx + 1]]) {
      if (!x || shotsBy[qid(x)]) continue;
      if (!isBlockQ(x)) {
        setShotsBy((m) => ({ ...m, [qid(x)]: [] }));
        continue;
      }
      md.screenshots(x.start, x.end)
        .then((all) => alive && setShotsBy((m) => ({ ...m, [qid(x)]: shotsOf(all, x) })))
        .catch(() => alive && setShotsBy((m) => ({ ...m, [qid(x)]: [] })));
    }
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [qKey, qs.length]);

  /** The next card still open after i (wrapping round), or the summary when none is. */
  const after = (i: number, d: Record<string, Done>) => {
    for (let k = 1; k <= qs.length; k++) {
      const j = (i + k) % qs.length;
      if (!d[qid(qs[j])]) return j;
    }
    return qs.length;
  };

  /** The card moves on at once; the save runs behind it, and a failure brings the card back. */
  const record = (x: Question, at: number, entry: Done, save?: () => Promise<unknown>) => {
    const key = qid(x);
    const nd = { ...done, [key]: entry };
    setDone(nd);
    setIdx(after(at, nd));
    setErr(null);
    if (!save || REHEARSE) return;
    save()
      .then(() => onChanged())
      .catch((e) => {
        setDone((d) => {
          const c = { ...d };
          delete c[key];
          return c;
        });
        setIdx(at);
        setErr(`Could not save that answer. ${errText(e)}`);
      });
  };

  /** Skip: the block keeps its label and is not asked again today. Best effort. */
  const skip = () => {
    if (!q) return;
    if (!REHEARSE) void md.quickCheckSkip(q.key, q.start).catch(() => undefined);
    record(q, idx, { said: "Skipped", category: null, project: null, minutes: 0, skipped: true });
  };

  /** A Right, Wrong, People or tab answer on a time card. */
  const block = (a: QcBlock) => {
    if (!q) return;
    const rule = always && ruleable(q);
    const said = a.people ? `People, on ${answerText({ category: a.category, project: a.project }, cats)}` : answerText({ category: a.category, project: a.project }, cats);
    record(q, idx, { said, category: a.people ? "people" : a.category, project: a.project, minutes: q.minutes, rule }, () => saveBlockAnswer(q, a, rule));
  };

  /** A choice on a link, repo or account card. */
  const choose = (id: string, typed?: string) => {
    if (!q) return;
    if (isLinkQ(q)) {
      const yes = id === "link-yes";
      return record(q, idx, { said: yes ? "Same work" : "Unrelated", category: yes ? "work" : null, project: q.current.project ?? null, minutes: 0, rule: yes }, () =>
        md.quickCheckLink(q.title ?? q.key.slice(6).split("|")[0], yes ? (q.repo ?? "") : "", yes ? undefined : (q.repo ?? undefined)),
      );
    }
    const project = id === "typed" ? (typed ?? "").trim() : id.startsWith("p:") ? id.slice(2) : null;
    if (isAccountQ(q)) {
      if (id !== "mixed" && !project) return;
      const acct = accountOf(q);
      return record(q, idx, { said: id === "mixed" ? "Mixed" : project!, category: id === "mixed" ? null : "work", project, minutes: 0, rule: true }, () => md.quickCheckAccount(acct.bundle, acct.name, id === "mixed" ? null : project));
    }
    if (isRepoQ(q) && q.repo && project) {
      const repo = q.repo;
      return record(q, idx, { said: project, category: "work", project, minutes: 0, rule: true }, () => md.quickCheckRepo(repo, project));
    }
  };

  const reset = () => {
    if (!dealt.current) return;
    setView(dealt.current);
    setIdx(0);
    setDone({});
    setErr(null);
  };

  // Deck keys: Shift ← → between cards; on the summary Enter is Done and Escape closes.
  const keyFn = useRef<(e: KeyboardEvent) => void>(() => undefined);
  keyFn.current = (e: KeyboardEvent) => {
    if (e.metaKey || e.ctrlKey || e.altKey || document.querySelector(".m-lightbox")) return;
    const t = e.target as HTMLElement | null;
    if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA")) return;
    let took = true;
    if (e.shiftKey && e.key === "ArrowLeft") setIdx((i) => Math.max(0, i - 1));
    else if (e.shiftKey && e.key === "ArrowRight") setIdx((i) => Math.min(qs.length, i + 1));
    else if (!q && e.key === "Escape") onClose();
    else if (!q && e.key === "Enter" && t?.tagName !== "BUTTON") onClose();
    else if (!q && REHEARSE && (e.key === "r" || e.key === "R")) reset();
    else took = false;
    if (took) {
      e.preventDefault();
      e.stopImmediatePropagation();
    }
  };
  useEffect(() => {
    const h = (e: KeyboardEvent) => keyFn.current(e);
    window.addEventListener("keydown", h, true);
    return () => window.removeEventListener("keydown", h, true);
  }, []);

  if (!view) return <div className="m-empty">{err ?? "Loading..."}</div>;
  const kindLabel = q ? (isRuleKind(qcKind(q)) ? "Teach MyDay" : "Quick check") : "Quick check";

  const stepper = (
    <>
      <button type="button" className="qc-nav" disabled={idx <= 0} onClick={() => setIdx((i) => Math.max(0, i - 1))} aria-label="Previous card" title="Previous card (Shift ←)">
        <ChevronIcon dir="left" size={16} />
      </button>
      <span className="qc-count">{q ? `${kindLabel} · ${idx + 1} of ${qs.length}` : qs.length ? "Summary" : "Quick check"}</span>
      <button type="button" className="qc-nav" disabled={idx >= qs.length} onClick={() => setIdx((i) => Math.min(qs.length, i + 1))} aria-label="Next card" title="Next card (Shift →)">
        <ChevronIcon dir="right" size={16} />
      </button>
    </>
  );
  const dotsEl = (
    <span className="qc-dots">
      {qs.length <= 40 &&
        qs.map((x, i) => {
          const d = done[qid(x)];
          return <button key={qid(x)} type="button" className={`${d ? (d.skipped ? "skip" : "done") : ""}${i === idx ? " cur" : ""}`} onClick={() => setIdx(i)} aria-label={`Card ${i + 1}${d ? `, ${d.said}` : ""}`} />;
        })}
    </span>
  );
  // The card arrows sit just above Skip and Save.
  const nav = (
    <div className="qc-navrow">
      {stepper}
      {dotsEl}
    </div>
  );

  return (
    <div className="qc fit two" ref={root}>
      {q ? (
        <QcCard
          key={qid(q)}
          q={q}
          cats={cats}
          projects={projects}
          about={view.about?.[q.key]}
          prev={done[qid(q)] && !done[qid(q)].skipped ? done[qid(q)].said : null}
          ruleSubject={ruleable(q) ? (view.always[q.key] ?? q.domain ?? q.app) : null}
          always={always}
          setAlways={setAlways}
          shots={shotsBy[qid(q)]}
          onOpenShot={(list, i) => setLb({ list, i })}
          onBlock={block}
          onChoose={choose}
          onSkip={skip}
          onClose={onClose}
          nav={nav}
        />
      ) : (
        <Summary qs={qs} done={done} cats={cats} about={view.about} nav={nav} onOpen={setIdx} onAgain={reset} onClose={onClose} />
      )}
      {err && <div className="qc-err">{err}</div>}
      {lb && (
        <Lightbox
          shots={lb.list}
          index={lb.i}
          onClose={() => setLb(null)}
          onDeleted={(p) => {
            setShotsBy((m) => Object.fromEntries(Object.entries(m).map(([k, v]) => [k, v.filter((x) => x.path !== p)])));
            setLb((l) => (l ? { ...l, list: l.list.filter((x) => x.path !== p) } : l));
          }}
        />
      )}
    </div>
  );
}

/**
 * The end of the deck: what you placed, where it went, what MyDay learned, and every card again
 * with its answer (click one to change it).
 */
function Summary({ qs, done, cats, about, nav, onOpen, onAgain, onClose }: { qs: Question[]; done: Record<string, Done>; cats: CategoryDef[]; about?: Record<string, QuestionAbout>; nav: React.ReactNode; onOpen: (i: number) => void; onAgain: () => void; onClose: () => void }) {
  if (!qs.length) {
    return (
      <div className="qc-card qc-sum empty">
        <div className="qc-sum-hd">
          <h2>Nothing to ask</h2>
          <p>Every block today has a label MyDay is sure of.</p>
        </div>
        {nav}
        <div className="qc-actions">
          <span />
          <div className="qc-acts-r">
            <button type="button" className="qc-b act primary" onClick={onClose}>
              Done
              <K k="↵" />
            </button>
          </div>
        </div>
      </div>
    );
  }
  const entries = qs.map((x) => done[qid(x)]);
  const answered = entries.filter((d) => d && !d.skipped).length;
  const skipped = entries.filter((d) => d?.skipped).length;
  const left = qs.length - answered - skipped;
  const rules = entries.filter((d) => d?.rule).length;
  const byCat = new Map<string, number>();
  for (const d of entries) if (d && !d.skipped && d.category && d.minutes) byCat.set(d.category, (byCat.get(d.category) ?? 0) + d.minutes);
  const placed = [...byCat.values()].reduce((a, b) => a + b, 0);
  const cats2 = [...byCat.entries()].sort((a, b) => b[1] - a[1]);
  const firstOpen = qs.findIndex((x) => !done[qid(x)]);
  const title = left ? `${left} still open` : answered ? "Your day is sorted" : "Skipped for now";
  const sub = REHEARSE
    ? "Rehearsal: nothing was saved. Reset deals the cards again."
    : left
      ? "Answered cards are saved. The open ones wait for the next Quick check."
      : answered
        ? "Saved. Each answer teaches MyDay, so tomorrow asks less."
        : "Skipped blocks keep their current label.";
  return (
    <div className="qc-card qc-sum">
      <div className="qc-sum-hd">
        <h2>{title}</h2>
        <p>{sub}</p>
      </div>
      <div className="qc-stats">
        <div className="qc-stat">
          <b>{answered}</b>
          <span>of {qs.length} answered</span>
        </div>
        <div className="qc-stat">
          <b>{placed ? fmtDur(placed * 60_000) : "0m"}</b>
          <span>of time placed</span>
        </div>
        <div className="qc-stat">
          <b>{rules}</b>
          <span>{rules === 1 ? "rule learned" : "rules learned"}</span>
        </div>
        <div className="qc-stat">
          <b>{skipped}</b>
          <span>skipped</span>
        </div>
      </div>
      {placed > 0 && (
        <div className="qc-where">
          <div className="qc-catbar" aria-hidden="true">
            {cats2.map(([c, m]) => (
              <i key={c} style={{ flexGrow: m, background: catColor(c, cats) }} />
            ))}
          </div>
          <div className="qc-legend">
            {cats2.map(([c, m]) => (
              <span key={c}>
                <i style={{ background: catColor(c, cats) }} />
                {catName(c, cats)} <b>{fmtDur(m * 60_000)}</b>
              </span>
            ))}
          </div>
        </div>
      )}
      <div className="qc-sum-list" role="list">
        {qs.map((x, i) => {
          const d = done[qid(x)];
          const color = d?.category ? catColor(d.category, cats) : "var(--q-line2)";
          return (
            <button key={qid(x)} type="button" role="listitem" className={`qc-sum-row${d ? "" : " open"}`} onClick={() => onOpen(i)}>
              <span className="ic">{x.domain ? <SiteIcon domain={x.domain} size={20} /> : <AppLogo bundle={isAccountQ(x) ? qcAccountOf(x).bundle : x.bundle_id} size={20} title={x.app} />}</span>
              <span className="ti">
                {isRepoQ(x) ? folderName(x.repo ?? x.label) : qcTitle(x, about?.[x.key])}
                <small>
                  {isBlockQ(x) ? `${x.domain ?? x.app} · ${hhmm(x.start)} → ${hhmm(x.end)}` : isLinkQ(x) ? "Claude project and code folder" : isRepoQ(x) ? "Code folder" : "Account"}
                </small>
              </span>
              <span className="du">{isBlockQ(x) ? fmtDur(x.minutes * 60_000) : ""}</span>
              <span className={`chip${d?.skipped ? " skip" : ""}${d ? "" : " open"}`} style={{ ["--c" as string]: color }}>
                <i />
                {d ? d.said : "Not answered"}
                {d?.rule && <em>rule</em>}
              </span>
              <span className="chg">{d ? "Change" : "Answer"}</span>
            </button>
          );
        })}
      </div>
      {nav}
      <div className="qc-actions">
        {REHEARSE ? (
          <button type="button" className="qc-b act" onClick={onAgain}>
            Deal again
            <K k="R" />
          </button>
        ) : (
          <span />
        )}
        <div className="qc-acts-r">
          {left > 0 && firstOpen >= 0 && (
            <button type="button" className="qc-b act" onClick={() => onOpen(firstOpen)}>
              Answer the rest
            </button>
          )}
          <button type="button" className="qc-b act primary" onClick={onClose}>
            Done
            <K k="↵" />
          </button>
        </div>
      </div>
    </div>
  );
}
