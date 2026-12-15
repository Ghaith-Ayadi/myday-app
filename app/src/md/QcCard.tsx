import { useEffect, useRef, useState } from "react";
import "@fontsource/bricolage-grotesque/latin-600.css";
import "./qc.css";
import { md, type CategoryDef, type ProjectInfo, type Question, type QuestionAbout, type Shot } from "./api";
import { AppLogo, SiteIcon } from "./logos";
import { projectNames, windowCats } from "./deckModel";
import { catColor, catName, ChevronIcon, fmtDur, hhmm } from "./ui";
import { cleanTitle } from "./titles";
import workArt from "./assets/cast/work.svg";
import playArt from "./assets/cast/play.svg";
import peopleArt from "./assets/cast/people.svg";
import awayArt from "./assets/cast/away.svg";

/**
 * The Quick check card on the Mac (Dec 12 redesign, picked by Ayadi on the design canvas). One card
 * per question, five kinds:
 *
 * - guess: "Play?" with Wrong / Right / People. Wrong opens the category tabs.
 * - project: work no project claims: "Where should this session go?" with the tabs open on Work.
 * - repo, account, link: rules MyDay suggests ("Teach MyDay"), each with its own choices.
 *
 * Every card has the same parts in the same places: the head (app, time, title), the media
 * (screenshots, or the tiles of a rule card), the body (question and choices) and the action bar.
 * The action bar is pinned to the bottom of a card of fixed height: Skip always bottom left, the
 * main answer (Right, Save, Yes) always bottom right, so the next card's button is where the last
 * one was. Two columns: the title and screenshots on the left, the question and the answers right.
 */

export type QcKind = "guess" | "project" | "repo" | "account" | "link";
export const qcKind = (q: Question): QcKind => {
  if (q.key.startsWith("link2:")) return "link";
  if (q.key.startsWith("repo:")) return "repo";
  if (q.key.startsWith("account:")) return "account";
  if (q.current.category === "work" && (!q.current.project || q.current.project === "No project")) return "project";
  return "guess";
};
export const isRuleKind = (k: QcKind) => k === "repo" || k === "account" || k === "link";

/** A block answer: what the time was, and People on top when asked. */
export type QcBlock = { category: string; project: string | null; people?: boolean };

const CAST: Record<string, string> = { work: workArt, play: playArt, people: peopleArt, other: awayArt };
/** Tab keys: W, P, E (people), O. Custom categories get none. */
const TAB_KEY: Record<string, string> = { work: "W", play: "P", people: "E", other: "O" };
const MAX_PROJECTS = 8;
/** The "No project" choice, once picked (null is "nothing picked yet", which also saves as no project). */
const NONE = "No project";
/** "Mixed" on an account card. */
const MIXED = "\u0000mixed";

const bucket = (c: number) => (c >= 0.8 ? "Sure" : c >= 0.6 ? "Fairly sure" : "Not sure");
export const folderName = (p: string) => p.replace(/\/+$/, "").split("/").pop() || p;
const ACCOUNT_KIND: Record<string, string> = {
  "com.google.Chrome": "Chrome profile",
  "com.tinyspeck.slackmacgap": "Slack workspace",
  "notion.id": "Notion workspace",
  "com.anthropic.claudefordesktop": "Claude account",
};
export const accountOf = (q: Question) => {
  const rest = q.key.slice(8);
  const i = rest.indexOf("|");
  return { bundle: rest.slice(0, i), name: rest.slice(i + 1) };
};

export function K({ k }: { k: string }) {
  return <span className="qc-k">{k}</span>;
}

/** The card's title for a time card: the window title, cleaned; a Claude project's name when that's all there is. */
export function qcTitle(q: Question, about?: QuestionAbout): string {
  const cp = about?.claude_project;
  if (qcKind(q) === "project" && cp && (!q.title || q.title === "Project chat")) return cp;
  if (qcKind(q) === "repo") return folderName(q.repo ?? q.label);
  if (qcKind(q) === "account") return accountOf(q).name;
  if (qcKind(q) === "link") return q.label;
  return q.title ? cleanTitle({ title: q.title, domain: q.domain, app: q.app }) : q.label;
}

type Props = {
  q: Question;
  cats: CategoryDef[];
  projects: ProjectInfo[];
  about?: QuestionAbout;
  /** What this card was answered with earlier, when you came back to it. */
  prev?: string | null;
  /** What a rule would cover ("youtube.com"); none when this card can't make one. */
  ruleSubject: string | null;
  always: boolean;
  setAlways: (v: boolean) => void;
  /** undefined while loading; [] when there are none. */
  shots: Shot[] | undefined;
  onOpenShot: (shots: Shot[], i: number) => void;
  onBlock: (a: QcBlock) => void;
  /** Repo, account and link answers: "p:<project>", "typed", "mixed", "link-yes", "link-no". */
  onChoose: (id: string, typed?: string) => void;
  onSkip: () => void;
  onClose: () => void;
  /** The card arrows and dots, just above Skip and Save. */
  nav?: React.ReactNode;
};

/** The card. The host gives it a `key` per question, so everything it remembers starts clean. */
export function QcCard({ q, cats, projects, about, prev, ruleSubject, always, setAlways, shots, onOpenShot, onBlock, onChoose, onSkip, onClose, nav }: Props) {
  const kind = qcKind(q);
  const rule = isRuleKind(kind);
  const guess = q.current.category ? { category: q.current.category, project: q.current.project && q.current.project !== "No project" ? q.current.project : null } : null;
  const [mode, setMode] = useState<"ask" | "pick">(kind === "guess" && guess ? "ask" : "pick");
  const [cat, setCat] = useState<string>(kind === "project" ? "work" : guess?.category === "work" ? "play" : "work");
  const [proj, setProj] = useState<string | null>(null);
  const [why, setWhy] = useState(false);
  const [adding, setAdding] = useState(false);
  const [typed, setTyped] = useState("");
  const [pos, setPos] = useState(0);
  const input = useRef<HTMLInputElement>(null);

  // The tabs: Work, Play, People, Other, then any category of the person's own.
  const own = windowCats(cats).filter((c) => c.id !== "unsorted");
  const tabs = ["work", "play", "people", ...own.map((c) => c.id).filter((id) => !["work", "play", "people", "other"].includes(id)), "other"].filter((id) => id === "people" || own.some((c) => c.id === id));

  // Projects: the likeliest first. A Claude project no project has yet is offered as a new one.
  const cp = about?.claude_project;
  const live = projectNames(projects, q.options).filter((p) => p !== "No project");
  const accountNames = kind === "account" ? q.options.filter((o) => o.project).map((o) => o.project as string) : [];
  const base = kind === "account" ? accountNames : live;
  const isNewCp = kind === "project" && !!cp && !base.some((p) => p.toLowerCase() === cp.toLowerCase());
  const names = base.slice(0, isNewCp ? MAX_PROJECTS - 1 : MAX_PROJECTS);
  const choices: { id: string; label: string; isNew?: boolean }[] = [...names.map((p) => ({ id: p, label: p })), ...(isNewCp ? [{ id: cp!, label: `New project: ${cp}`, isNew: true }] : [])];
  const lean = q.options.find((o) => o.category === "work" && o.project && o.project !== "No project")?.project ?? null;

  const frames = shots ?? [];
  // One big frame at a time (pos is it), the frames around it under it.
  const lastPos = Math.max(0, frames.length - 1);

  const pickRule = kind === "repo" || kind === "account";
  const startAdd = () => {
    setAdding(true);
    setTimeout(() => input.current?.focus());
  };
  const finishAdd = () => {
    const name = typed.trim();
    if (!name) return;
    setAdding(false);
    if (!pickRule) {
      setMode("pick");
      setCat("work");
    }
    setProj(name);
  };
  const pickProject = (p: string) => {
    if (!pickRule) {
      setMode("pick");
      setCat("work");
    }
    setProj(p);
  };

  /** Save: the project picked on a repo or account card; on a time card the tab picked, with People on top of what the time was. */
  const save = () => {
    if (pickRule) {
      if (!proj) return;
      if (proj === MIXED) return onChoose("mixed");
      if (choices.some((c) => c.id === proj)) return onChoose(`p:${proj}`);
      return onChoose("typed", proj);
    }
    if (cat === "people") {
      // People goes on top of a category: Work when MyDay is sure it's work, what it said unless
      // you called that wrong, else Other.
      const under = kind === "project" ? "work" : mode === "pick" && kind === "guess" ? "other" : (guess?.category ?? "other");
      return onBlock({ category: under, project: under === "work" && proj !== NONE ? proj : null, people: true });
    }
    onBlock({ category: cat, project: cat === "work" && proj !== NONE ? proj : null });
  };
  const right = () => guess && onBlock(guess);
  const wrong = () => {
    setMode("pick");
    setCat(guess?.category === "work" ? "play" : "work");
  };
  const people = () => (guess ? onBlock({ ...guess, people: true }) : undefined);

  const keyFn = useRef<(e: KeyboardEvent) => void>(() => undefined);
  keyFn.current = (e: KeyboardEvent) => {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    // Shift with an arrow moves between cards (the deck's keys).
    if (e.shiftKey && (e.key === "ArrowLeft" || e.key === "ArrowRight")) return;
    if (document.querySelector(".m-lightbox")) return;
    const t = e.target as HTMLElement | null;
    if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA")) {
      if (e.key === "Enter") finishAdd();
      else if (e.key === "Escape") setAdding(false);
      else return;
      e.preventDefault();
      e.stopImmediatePropagation();
      return;
    }
    const k = e.key.length === 1 ? e.key.toLowerCase() : e.key;
    const digit = /^[1-9]$/.test(k) ? Number(k) : 0;
    const blockCard = kind === "guess" || kind === "project";
    const asking = kind === "guess" && mode === "ask";
    const picking = pickRule || (blockCard && !asking && cat === "work");
    let took = true;
    if (k === "Escape") {
      if (adding) setAdding(false);
      else if (kind === "guess" && mode === "pick" && guess) setMode("ask");
      else onClose();
    } else if (k === "s") onSkip();
    else if (k === "t") setWhy((v) => !v);
    else if (k === "[") setPos((p) => Math.max(0, p - 1));
    else if (k === "]") setPos((p) => Math.min(lastPos, p + 1));
    else if (k === " " && frames.length) onOpenShot(frames, Math.min(pos, frames.length - 1));
    else if (k === "a" && blockCard && ruleSubject) setAlways(!always);
    else if (kind === "link" && k === "ArrowRight") onChoose("link-yes");
    else if (kind === "link" && k === "ArrowLeft") onChoose("link-no");
    else if (asking && k === "ArrowRight") right();
    else if (asking && k === "ArrowLeft") wrong();
    else if (asking && k === "e") people();
    else if ((pickRule || (blockCard && !asking)) && k === "Enter") save();
    else if (blockCard && !asking && Object.entries(TAB_KEY).some(([id, key]) => key.toLowerCase() === k && tabs.includes(id))) {
      const id = Object.entries(TAB_KEY).find(([, key]) => key.toLowerCase() === k)![0];
      setCat(id);
      if (id !== "work") setProj(null);
    } else if (kind === "account" && k === "m") setProj(MIXED);
    else if (picking && k === "n") startAdd();
    else if (picking && digit) {
      if (choices[digit - 1]) pickProject(choices[digit - 1].id);
      else if (blockCard && digit === choices.length + 1) setProj(NONE);
      else took = false;
    } else took = false;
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

  const whyLine = q.why ? (
    <>
      {" "}
      <button type="button" className="qc-why" onClick={() => setWhy((v) => !v)} aria-expanded={why} title="Why MyDay asks (T)">
        Why?
      </button>
    </>
  ) : null;
  const whyText = why && q.why ? <div className="qc-whytext">{q.why}</div> : null;

  const projectsRow = (withNone: boolean) => (
    <>
      <div className="qc-row">
        {choices.map((c, n) => (
          <button key={c.id} type="button" className={`qc-b${proj === c.id ? " sel" : !proj && lean === c.id ? " lean" : ""}${c.isNew ? " new" : ""}`} onClick={() => pickProject(c.id)} aria-pressed={proj === c.id}>
            {c.label}
            {n < 9 && <K k={String(n + 1)} />}
          </button>
        ))}
        {withNone && (
          <button type="button" className={`qc-b${proj === NONE ? " sel" : ""}`} onClick={() => setProj(NONE)} aria-pressed={proj === NONE}>
            No project
            {choices.length < 9 && <K k={String(choices.length + 1)} />}
          </button>
        )}
        {kind === "account" && (
          <button type="button" className={`qc-b${proj === MIXED ? " sel" : ""}`} onClick={() => setProj(MIXED)} aria-pressed={proj === MIXED}>
            Mixed
            <K k="M" />
          </button>
        )}
        {proj && proj !== NONE && proj !== MIXED && !choices.some((c) => c.id === proj) && (
          <button type="button" className="qc-b sel" aria-pressed="true">
            {proj}
          </button>
        )}
        {adding ? (
          <span className="qc-input">
            <input ref={input} value={typed} onChange={(e) => setTyped(e.target.value)} placeholder="New project name" aria-label="New project name" />
            <button type="button" className="qc-b primary" onClick={finishAdd} disabled={!typed.trim()}>
              Add
            </button>
          </span>
        ) : (
          <button type="button" className="qc-b add" onClick={startAdd}>
            + Add new project
            <K k="N" />
          </button>
        )}
      </div>
    </>
  );

  const tabsBlock = (sw: React.ReactNode) => {
    const c = catColor(cat, cats);
    const first = tabs[0] === cat;
    const last = tabs[tabs.length - 1] === cat;
    return (
      <div className="qc-tabs" style={{ ["--tab" as string]: c }}>
        <div className="qc-tabrow" role="tablist" aria-label="Where should this session go?">
          {tabs.map((id) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={id === cat}
              className={`qc-tab${id === cat ? " on" : ""}`}
              style={id === cat ? { borderColor: c, color: c } : undefined}
              onClick={() => {
                setCat(id);
                if (id !== "work") setProj(null);
              }}
            >
              {CAST[id] ? <img src={CAST[id]} alt="" width={18} height={18} /> : <i className="qc-dot" style={{ background: catColor(id, cats) }} />}
              {catName(id, cats)}
              {TAB_KEY[id] && <K k={TAB_KEY[id]} />}
            </button>
          ))}
        </div>
        <div className={`qc-panel${first ? " first" : ""}${last ? " last" : ""}`} style={{ borderColor: c }} role="tabpanel">
          <div className={`qc-panel-in${cat === "work" ? "" : " center"}`}>
            {cat === "work" ? (
              <>
                <div className="qc-panel-h">Which project?</div>
                {projectsRow(true)}
              </>
            ) : (
              <div>
                Save puts these {fmtDur(q.minutes * 60_000)} in <b style={{ color: c }}>{catName(cat, cats)}</b>
                {cat === "people" ? ", on top of what you were doing." : ". No project needed."}
              </div>
            )}
          </div>
          {sw && <div className="qc-panel-sw">{sw}</div>}
        </div>
      </div>
    );
  };

  const ruleSwitch = (answer: string) =>
    ruleSubject ? (
      <button type="button" className={`qc-sw${always ? " on" : ""}`} onClick={() => setAlways(!always)} aria-pressed={always}>
        <span className="qc-tg" />
        <span>
          Always for <b>{ruleSubject}</b> as <b>{answer}</b>
        </span>
        <K k="A" />
      </button>
    ) : null;

  /** The action bar: Skip bottom left, the answers bottom right with the main one last. */
  const actions = (right: React.ReactNode) => (
    <div className="qc-actions">
      <button type="button" className="qc-b act" onClick={onSkip}>
        Skip
        <K k="S" />
      </button>
      <div className="qc-acts-r">{right}</div>
    </div>
  );
  const saveBtn = (disabled = false) => (
    <button type="button" className="qc-b act primary" onClick={save} disabled={disabled}>
      Save
      <K k="↵" />
    </button>
  );

  const prevLine = prev ? (
    <div className="qc-prev">
      You answered <b>{prev}</b>. Answer again to change it.
    </div>
  ) : null;

  // Head of a time card, above the screenshot: the title, then app, site and time with the length
  // on the right. One text style, two weights, two colours; each line ends in an ellipsis.
  const head = rule ? null : (
    <div className="qc-hd">
      <div className="qc-hl">
        <span className="qc-ti" title={qcTitle(q, about)}>{qcTitle(q, about) || "No window title"}</span>
      </div>
      <div className="qc-hl">
        {q.domain ? <SiteIcon domain={q.domain} size={18} /> : <AppLogo bundle={q.bundle_id} size={18} title={q.app} />}
        <span className="qc-src">{q.domain ? `${q.app} · ${q.domain}` : q.app}</span>
        <span className="qc-when">
          {hhmm(q.start)} → {hhmm(q.end)}
        </span>
        <span className="qc-du">{fmtDur(q.minutes * 60_000)}</span>
      </div>
    </div>
  );

  let media: React.ReactNode = null;
  let body: React.ReactNode;
  let bar: React.ReactNode;

  if (kind === "guess" || kind === "project") {
    media =
      shots === undefined ? (
        <div className="qc-big loading" aria-hidden="true" />
      ) : !frames.length ? (
        <div className="qc-noshots">No screenshots for this stretch.</div>
      ) : (
        <BigFrames shots={frames} cur={Math.min(pos, lastPos)} setCur={setPos} onOpen={(i) => onOpenShot(frames, i)} />
      );
    const answer = mode === "ask" && guess ? (guess.project ? `${catName(guess.category, cats)}, ${guess.project}` : catName(guess.category, cats)) : cat === "work" ? (proj && proj !== NONE ? proj : "Work") : catName(cat, cats);
    if (mode === "ask" && guess) {
      body = (
        <>
          {prevLine}
          <div className="qc-q">
            <h2>
              <i className="qc-sw-dot" style={{ background: catColor(guess.category, cats) }} />
              {guess.project ? `${catName(guess.category, cats)}, ${guess.project}?` : `${catName(guess.category, cats)}?`}
            </h2>
            <p>
              {bucket(q.confidence)}.{whyLine}
            </p>
          </div>
          {whyText}
          {ruleSwitch(answer)}
        </>
      );
      bar = actions(
        <>
          <button type="button" className="qc-b act" onClick={wrong}>
            Wrong
            <K k="←" />
          </button>
          <button type="button" className="qc-b act" onClick={people}>
            People
            <K k="E" />
          </button>
          <button type="button" className="qc-b act primary" onClick={right}>
            Right
            <K k="→" />
          </button>
        </>,
      );
    } else {
      body = (
        <>
          {prevLine}
          <div className="qc-q">
            <h2>{kind === "guess" ? "What was it, then?" : "Where should this session go?"}</h2>
            <p>
              {kind === "guess" ? "Pick the right one." : cp ? `${bucket(q.confidence)} it's work. Claude project ${cp} has no project yet.` : `${bucket(q.confidence)} it's work, but nothing on it names a project.`}
              {kind === "project" && whyLine}
            </p>
          </div>
          {whyText}
          {tabsBlock(ruleSwitch(answer))}
        </>
      );
      bar = actions(saveBtn());
    }
  } else if (kind === "link") {
    const cpName = q.title ?? q.key.slice(6).split("|")[0];
    const repo = folderName(q.repo ?? "");
    media = (
      <div className="qc-tiles">
        <div className="qc-tile">
          <ClaudeMark />
          <div className="qc-lab">Claude project</div>
          <div className="qc-nm">{cpName}</div>
        </div>
        <div className="qc-arrow" aria-label="back and forth">
          <svg width="64" height="16" viewBox="0 0 64 16" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
            <path d="M8 2L2 8l6 6M56 2l6 6-6 6M2 8h60" />
          </svg>
        </div>
        <div className="qc-tile">
          <FolderMark />
          <div className="qc-lab">Code folder</div>
          <div className="qc-nm">{repo}</div>
        </div>
      </div>
    );
    body = (
      <>
        {prevLine}
        <div className="qc-q">
          <h2>Same work?</h2>
          <p>
            You kept switching between this Claude project and this code folder ({fmtDur(q.minutes * 60_000)} side by side). If they're one piece of work, MyDay counts the Claude chats wherever the code goes, from now on.
            {whyLine}
          </p>
        </div>
        {whyText}
        {q.current.project && (
          <p className="qc-small">
            The code goes to <b>{q.current.project}</b>, so a yes puts the chats there too.
          </p>
        )}
      </>
    );
    bar = actions(
      <>
        <button type="button" className="qc-b act" onClick={() => onChoose("link-no")}>
          No, unrelated
          <K k="←" />
        </button>
        <button type="button" className="qc-b act primary" onClick={() => onChoose("link-yes")}>
          Yes, one thing
          <K k="→" />
        </button>
      </>,
    );
  } else if (kind === "repo") {
    media = (
      <div className="qc-tiles">
        <div className="qc-tile">
          <FolderMark />
          <div className="qc-lab">Code folder</div>
          <div className="qc-nm">{folderName(q.repo ?? q.label)}</div>
        </div>
      </div>
    );
    body = (
      <>
        {prevLine}
        <div className="qc-q">
          <h2>Which project is this code?</h2>
          <p>
            You worked in this folder for {fmtDur(q.minutes * 60_000)} and no project has its name. Pick one, and all its code goes there from now on, worktrees too.
            {whyLine}
          </p>
        </div>
        {whyText}
        {projectsRow(false)}
      </>
    );
    bar = actions(saveBtn(!proj));
  } else {
    const acct = accountOf(q);
    const kindName = ACCOUNT_KIND[acct.bundle] ?? `${q.app} account`;
    media = (
      <div className="qc-tiles">
        <div className="qc-tile">
          <AppLogo bundle={acct.bundle} size={40} title={q.app} />
          <div className="qc-lab">{kindName}</div>
          <div className="qc-nm">{acct.name}</div>
        </div>
      </div>
    );
    body = (
      <>
        {prevLine}
        <div className="qc-q">
          <h2>Whose {kindName.split(" ").pop()}?</h2>
          <p>
            First time MyDay sees this {kindName} ({fmtDur(q.minutes * 60_000)} so far). If it belongs to one project, everything in it goes there. If it holds several, pick Mixed and MyDay judges window by window.
            {whyLine}
          </p>
        </div>
        {whyText}
        {projectsRow(false)}
      </>
    );
    bar = actions(saveBtn(!proj));
  }

  return (
    <article className={`qc-card two${rule ? " rule" : ""}`}>
      <div className={`qc-left${rule ? " tiles" : ""}`}>
        {head}
        {media}
      </div>
      <div className="qc-right">
        <div className="qc-body">{body}</div>
        {nav}
        {bar}
      </div>
    </article>
  );
}

/**
 * The scrub bar under the screenshots: a tick per frame, the ones on screen lit. Hover or click the
 * bar to jump, the arrows (or [ and ]) step one frame.
 */
function Scrub({ n, start, span, max, setStart }: { n: number; start: number; span: number; max: number; setStart: (p: number) => void }) {
  const jump = (e: React.MouseEvent<HTMLDivElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const i = Math.floor(((e.clientX - r.left) / r.width) * n);
    setStart(Math.max(0, Math.min(max, i - Math.floor(span / 2))));
  };
  return (
    <div className="qc-scrub">
      <button type="button" className="qc-nav" onClick={() => setStart(Math.max(0, start - 1))} disabled={start <= 0} aria-label="Earlier screenshot" title="Earlier ([)">
        <ChevronIcon dir="left" size={16} />
      </button>
      <div className={`qc-ticks${n > 60 ? " dense" : ""}`} onMouseMove={jump} onClick={jump} role="slider" aria-label="Screenshots" aria-valuemin={1} aria-valuemax={n} aria-valuenow={start + 1}>
        {Array.from({ length: n }, (_, i) => (
          <i key={i} className={i >= start && i < start + span ? "on" : ""} />
        ))}
      </div>
      <button type="button" className="qc-nav" onClick={() => setStart(Math.min(max, start + 1))} disabled={start >= max} aria-label="Later screenshot" title="Later (])">
        <ChevronIcon dir="right" size={16} />
      </button>
    </div>
  );
}

/** One big screenshot, the three around it under it, and the scrub bar. */
function BigFrames({ shots, cur, setCur, onOpen }: { shots: Shot[]; cur: number; setCur: (p: number) => void; onOpen: (i: number) => void }) {
  const n = shots.length;
  const from = Math.max(0, Math.min(n - 3, cur - 1));
  const shown = [0, 1, 2].map((k) => from + k).filter((i) => i >= 0 && i < n);
  return (
    <div className="qc-shots two">
      <BigShot shot={shots[cur]} label={`${hhmm(shots[cur].at)} · ${cur + 1}/${n}`} onOpen={() => onOpen(cur)} />
      {n > 1 && (
        <div className="qc-thumbs">
          {shown.map((i) => (
            <Frame key={shots[i].path} shot={shots[i]} cur={i === cur} label={`${hhmm(shots[i].at)} · ${i + 1}/${n}`} onClick={() => setCur(i)} />
          ))}
        </div>
      )}
      {n > 1 && <Scrub n={n} start={cur} span={1} max={n - 1} setStart={setCur} />}
    </div>
  );
}

/** Full-size images already read, so stepping back is instant (a handful at most). */
const fullCache = new Map<string, string>();

function BigShot({ shot, label, onOpen }: { shot: Shot; label: string; onOpen: () => void }) {
  const [src, setSrc] = useState<{ path: string; src: string } | null>(null);
  useEffect(() => {
    let alive = true;
    const full = fullCache.get(shot.path);
    if (full) {
      setSrc({ path: shot.path, src: full });
      return;
    }
    md.screenshotThumb(shot.path).then((t) => alive && t && setSrc((s) => (s?.path === shot.path ? s : { path: shot.path, src: t })));
    // The full image once the frame rests a moment (not on every scrub step).
    const id = window.setTimeout(() => {
      md.screenshotData(shot.path).then((d) => {
        if (!d) return;
        fullCache.set(shot.path, d);
        if (fullCache.size > 12) fullCache.delete(fullCache.keys().next().value!);
        if (alive) setSrc({ path: shot.path, src: d });
      });
    }, 180);
    return () => {
      alive = false;
      window.clearTimeout(id);
    };
  }, [shot.path]);
  return (
    <button type="button" className="qc-big" onClick={onOpen} aria-label={`Open the screenshot at ${hhmm(shot.at)}`}>
      {src && <img src={src.src} alt="" draggable={false} />}
      <span className="qc-lb">{label}</span>
    </button>
  );
}

function Frame({ shot, label, cur, onClick }: { shot: Shot; label: string; cur?: boolean; onClick: () => void }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    md.screenshotThumb(shot.path).then((t) => alive && t && setSrc(t));
    return () => {
      alive = false;
    };
  }, [shot.path]);
  return (
    <button type="button" className={`qc-fr${cur ? " cur" : ""}`} onClick={onClick} aria-label={`Screenshot at ${hhmm(shot.at)}`}>
      {src && <img src={src} alt="" draggable={false} />}
      <span className="qc-lb">{label}</span>
    </button>
  );
}

function ClaudeMark() {
  return (
    <span className="qc-mark" style={{ background: "#3A2219" }}>
      <svg width="24" height="24" viewBox="0 0 28 28" fill="none" stroke="#D97757" strokeWidth="2.6" strokeLinecap="round" aria-hidden="true">
        <path d="M14 4v20M4 14h20M7 7l14 14M21 7L7 21" />
      </svg>
    </span>
  );
}

function FolderMark() {
  return (
    <span className="qc-mark" style={{ background: "#1E2640" }}>
      <svg width="24" height="24" viewBox="0 0 28 28" fill="none" stroke="#8FA9FF" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <path d="M4 8h7l2 2h11v12H4z" />
        <path d="M11 15l-2.5 2 2.5 2M17 15l2.5 2-2.5 2" />
      </svg>
    </span>
  );
}
