import { THIS_MAC } from "../platform";
import { useEffect, useMemo, useState } from "react";
import "./projects.css";
import { md, type AccountQuestion, type ConfirmedProjects, type Discovery, type Evidence, type ProjectCandidate, type ProjectKind } from "./api";
import { AppLogo, AppGlyph } from "./logos";
import { errText } from "./ui";
import { inTauri } from "../api";

/* "Your projects": what was already on this Mac, grouped into projects to keep, rename, merge or
   toss. Used as the last setup step and from Settings > Projects. */

type Fate = { keep: true } | { keep: false } | { into: string };
type Item = ProjectCandidate & { fate: Fate; added?: boolean; existing?: boolean };
/** A question's answer: a project id, "personal" (your own time) or "none" (mixed). */
type Pick = string;

const SOURCE_APP: Record<Evidence["source"], string | null> = {
  chrome: "com.google.Chrome",
  slack: "com.tinyspeck.slackmacgap",
  notion: "notion.id",
  claude: "com.anthropic.claudefordesktop",
  figma: "com.figma.Desktop",
  git: null,
  folder: null,
};
/** Accounts with less than this much activity are not worth a question. */
const MIN_QUESTION_HOURS = 0.5;
const PERSONAL = "Personal";

export function SourceLogo({ source, size = 16 }: { source: string; size?: number }) {
  const app = SOURCE_APP[source as Evidence["source"]];
  if (app) return <AppLogo bundle={app} size={size} />;
  if (source === "git") return <GitGlyph size={size} />;
  if (source === "folder") return <FolderGlyph size={size} />;
  return <AppGlyph size={size} />;
}

function GitGlyph({ size }: { size: number }) {
  return (
    <span className="m-logo-tile pj-git" style={{ width: size, height: size }}>
      <svg width={size * 0.72} height={size * 0.72} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" aria-hidden="true">
        <circle cx="6" cy="6" r="2.2" />
        <circle cx="6" cy="18" r="2.2" />
        <circle cx="18" cy="9" r="2.2" />
        <path d="M6 8.2v7.6M18 11.2c0 3-3 3.8-10.2 5.6" />
      </svg>
    </span>
  );
}

function FolderGlyph({ size }: { size: number }) {
  return (
    <span className="m-logo-tile pj-folder" style={{ width: size, height: size }}>
      <svg width={size * 0.7} height={size * 0.7} viewBox="0 0 24 24" aria-hidden="true">
        <path d="M3 7.5A2.5 2.5 0 0 1 5.5 5H9l2 2h7.5A2.5 2.5 0 0 1 21 9.5v7a2.5 2.5 0 0 1-2.5 2.5h-13A2.5 2.5 0 0 1 3 16.5Z" fill="currentColor" />
      </svg>
    </span>
  );
}

const fmtDay = (ms: number) => new Date(ms).toLocaleDateString(undefined, { day: "numeric", month: "short" });

const MARK_COLORS = ["#3d7be0", "#ef6f5e", "#4fb286", "#8e6bd8", "#f2a531", "#2fa7b4", "#d9568f"];
function markColor(name: string) {
  let h = 0;
  for (const c of name) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return MARK_COLORS[h % MARK_COLORS.length];
}

/** The state of the step, shared by its body and whoever shows the buttons. */
export function useProjects(existing: string[] = []) {
  const [items, setItems] = useState<Item[] | null>(null);
  const [questions, setQuestions] = useState<AccountQuestion[]>([]);
  const [picks, setPicks] = useState<Record<string, Pick>>({});
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let alive = true;
    md.discoverProjects()
      .then((d: Discovery) => {
        if (!alive) return;
        const known = new Set(existing.map((n) => n.toLowerCase()));
        setItems(d.candidates.map((c) => ({ ...c, fate: { keep: true }, existing: known.has(c.name.toLowerCase()) })));
        setQuestions(d.questions);
        setPicks(Object.fromEntries(d.questions.filter((q) => q.guess).map((q) => [q.id, q.guess as string])));
      })
      .catch((e) => {
        if (!alive) return;
        setErr(errText(e));
        setItems([]);
      });
    return () => {
      alive = false;
    };
  }, []);

  const update = (id: string, patch: Partial<Item>) => setItems((xs) => xs && xs.map((x) => (x.id === id ? { ...x, ...patch } : x)));
  const kept = (items ?? []).filter((x) => "keep" in x.fate && x.fate.keep);
  /** Where an item ends up after merges (null: tossed). */
  const target = (id: string, seen = new Set<string>()): Item | null => {
    const it = items?.find((x) => x.id === id);
    if (!it || seen.has(id)) return null;
    seen.add(id);
    if ("into" in it.fate) return target(it.fate.into, seen);
    return it.fate.keep ? it : null;
  };

  const confirmed = (): ConfirmedProjects => {
    const by = new Map<string, ConfirmedProjects["projects"][number]>();
    for (const it of items ?? []) {
      const t = target(it.id);
      if (!t) continue;
      const name = t.name.trim();
      if (!name) continue;
      const p = by.get(t.id) ?? { name, kind: t.kind, accounts: [], folders: [] };
      for (const a of it.accounts) if (!p.accounts.some((x) => x.app === a.app && x.account === a.account)) p.accounts.push(a);
      for (const f of it.folders) if (!p.folders.includes(f)) p.folders.push(f);
      by.set(t.id, p);
    }
    const answers = questions
      .filter((q) => q.link && picks[q.id] && picks[q.id] !== "none")
      .map((q) => {
        const pick = picks[q.id];
        const project = pick === "personal" ? PERSONAL : target(pick)?.name.trim() ?? null;
        return { link: q.link, project };
      })
      .filter((a) => a.project);
    return { projects: [...by.values()], answers };
  };

  const confirm = async () => {
    setBusy(true);
    setErr(null);
    try {
      await md.applyProjects(confirmed());
      await md.setSetting("projects_step", "done").catch(() => undefined);
      return true;
    } catch (e) {
      setErr(errText(e));
      return false;
    } finally {
      setBusy(false);
    }
  };

  const add = (name: string, kind: ProjectKind) => {
    const n = name.trim();
    if (!n) return;
    const id = `added-${Date.now()}`;
    setItems((xs) => [...(xs ?? []), { id, name: n, kind, evidence: [], hours: 0, accounts: [], folders: [], fate: { keep: true }, added: true }]);
  };

  return { items, questions, picks, setPicks, update, kept, confirm, add, busy, err, loading: items === null };
}

export type ProjectsState = ReturnType<typeof useProjects>;

/** The button that confirms the step. It only counts what was kept once the scan is back, so it
    never says "Nothing to keep" while there is still something to find. */
export function keepLabel(pj: ProjectsState, none: string) {
  if (pj.loading) return "Still looking…";
  const n = pj.kept.length;
  return n ? `Keep ${n} project${n === 1 ? "" : "s"}` : none;
}

/** The step's body: what was found, as cards, and the accounts it could not name. */
export function ProjectsStep({ pj }: { pj: ProjectsState }) {
  if (pj.loading) return <Scanning />;
  const items = pj.items ?? [];
  const maxH = Math.max(1, ...items.map((x) => x.hours));
  const asks = pj.questions.filter((q) => q.hours >= MIN_QUESTION_HOURS || q.guess);
  const quiet = pj.questions.length - asks.length;
  return (
    <div className="pj">
      {asks.length > 0 && (
        <div className="m-fun-paper pj-asks">
          {asks.map((q, i) => (
            <AskRow key={q.id} q={q} i={i} pj={pj} />
          ))}
          {quiet > 0 && (
            <p className="pj-quiet">
              Skipped {quiet} {quiet === 1 ? "account" : "accounts"} with almost nothing to go on.
            </p>
          )}
        </div>
      )}
      {pj.err && <div className="m-err">{pj.err}</div>}
      <div className="pj-grid">
        {items.map((it, i) => (
          <ProjectCard key={it.id} it={it} i={i} maxH={maxH} pj={pj} />
        ))}
        <AddCard onAdd={pj.add} i={items.length} />
      </div>
      {items.length === 0 && !pj.err && <p className="pj-empty">Nothing jumped out. Add your projects yourself, or skip this; MyDay asks when it meets something new.</p>}
      <p className="pj-foot-note">
        Everything else lands in <b>{PERSONAL}</b>. Change any of this later in Settings → Projects.
      </p>
    </div>
  );
}

function Scanning() {
  const sources: Evidence["source"][] = ["chrome", "slack", "notion", "claude", "git", "figma"];
  return (
    <div className="pj-scan" role="status" aria-live="polite">
      <div className="pj-scan-logos">
        {sources.map((s, i) => (
          <span key={s} style={{ ["--i" as string]: i }}>
            <SourceLogo source={s} size={36} />
          </span>
        ))}
      </div>
      <b>Digging through the last 4 weeks…</b>
      <span>Names, folders and timestamps. Never what's inside.</span>
    </div>
  );
}

function ProjectCard({ it, i, maxH, pj }: { it: Item; i: number; maxH: number; pj: ProjectsState }) {
  const [renaming, setRenaming] = useState(false);
  const [more, setMore] = useState(false);
  const tossed = "keep" in it.fate && !it.fate.keep;
  const into = "into" in it.fate ? pj.items?.find((x) => x.id === (it.fate as { into: string }).into) : null;
  const others = pj.kept.filter((x) => x.id !== it.id);
  const chips = more ? it.evidence : it.evidence.slice(0, 2);
  if (into)
    return (
      <div className="pj-card is-merged" style={{ ["--i" as string]: i }}>
        <Mark name={it.name} logo={it.logo} size={22} />
        <span>
          <b>{it.name}</b> goes into <b>{into.name}</b>
        </span>
        <button className="pj-link" onClick={() => pj.update(it.id, { fate: { keep: true } })}>
          Undo
        </button>
      </div>
    );
  return (
    <div className={`pj-card ${tossed ? "is-tossed" : ""}`} style={{ ["--i" as string]: i }}>
      <div className="pj-head">
        <Mark name={it.name} logo={it.logo} size={34} />
        <div className="pj-name">
          {renaming ? (
            <input
              className="pj-name-in"
              defaultValue={it.name}
              autoFocus
              aria-label="Project name"
              onFocus={(e) => e.target.select()}
              onBlur={(e) => {
                const v = e.target.value.trim();
                if (v) pj.update(it.id, { name: v });
                setRenaming(false);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                if (e.key === "Escape") setRenaming(false);
              }}
            />
          ) : (
            <button className="pj-name-b" title={`${it.name}: click to rename`} disabled={tossed} onClick={() => setRenaming(true)}>
              <span className="pj-name-t">{it.name}</span>
              <svg width="12" height="12" viewBox="0 0 16 16" aria-hidden="true">
                <path d="M3 13h2.5L13 5.5 10.5 3 3 10.5V13Z" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" />
              </svg>
            </button>
          )}
          <span className="pj-sub">{it.added ? "Added by you" : it.existing ? "Already a project" : it.evidence.length === 1 ? "Found in 1 place" : `Found in ${it.evidence.length} places`}</span>
        </div>
        {tossed ? (
          <button className="pj-link pj-toss" onClick={() => pj.update(it.id, { fate: { keep: true } })}>
            Bring it back
          </button>
        ) : (
          <button className="pj-x" aria-label="This is not a project" data-tip="This is not a project" onClick={() => pj.update(it.id, { fate: { keep: false } })}>
            <svg width="12" height="12" viewBox="0 0 16 16" aria-hidden="true">
              <path d="M4 4l8 8M12 4l-8 8" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
            </svg>
          </button>
        )}
      </div>

      {it.hours > 0 && (
        <div className="pj-hours">
          <span className="pj-bar">
            <i style={{ width: `${Math.max(4, (it.hours / maxH) * 100)}%`, background: it.kind === "client" ? "var(--work)" : "var(--move)" }} />
          </span>
          <span className="m-num">
            ~{it.hours >= 10 ? Math.round(it.hours) : it.hours} h <span className="pj-muted">in 4 weeks</span>
          </span>
        </div>
      )}

      {it.evidence.length > 0 && (
        <div className="pj-chips">
          {chips.map((e, k) => (
            <span className="pj-chip" key={k}>
              <SourceLogo source={e.source} size={14} />
              {e.label}
            </span>
          ))}
          {it.evidence.length > 2 && (
            <button className="pj-chip more" aria-expanded={more} onClick={() => setMore(!more)}>
              {more ? "Fewer" : `and ${it.evidence.length - 2} more`}
            </button>
          )}
        </div>
      )}

      <div className="pj-actions">
        {tossed ? (
          <span className="pj-muted">Not a project. Its time goes to {PERSONAL}.</span>
        ) : (
          <>
            <Kind value={it.kind} onChange={(k) => pj.update(it.id, { kind: k })} />
            {others.length > 0 && (
              <label className="pj-merge">
                <span className="sr">Merge into</span>
                <select value="" onChange={(e) => e.target.value && pj.update(it.id, { fate: { into: e.target.value } })}>
                  <option value="">Merge…</option>
                  {others.map((o) => (
                    <option key={o.id} value={o.id}>
                      {o.name}
                    </option>
                  ))}
                </select>
              </label>
            )}
          </>
        )}
      </div>
    </div>
  );
}

function Mark({ name, logo, size }: { name: string; logo?: string | null; size: number }) {
  if (logo) return <img className="pj-mark is-logo" src={logo} alt="" style={{ width: size, height: size }} />;
  return (
    <span className="pj-mark" style={{ width: size, height: size, fontSize: size * 0.5, background: markColor(name) }} aria-hidden="true">
      {name.trim()[0]?.toUpperCase() ?? "?"}
    </span>
  );
}

function Kind({ value, onChange, disabled }: { value: ProjectKind; onChange: (k: ProjectKind) => void; disabled?: boolean }) {
  return (
    <span className="pj-kind" role="radiogroup" aria-label="Kind">
      {(["personal", "client"] as const).map((k) => (
        <button key={k} role="radio" aria-checked={value === k} disabled={disabled} onClick={() => onChange(k)}>
          {k === "personal" ? "Personal" : "Client"}
        </button>
      ))}
    </span>
  );
}

/** "Chrome profile Personal · open alongside 89%" reads "Chrome Personal profile"; a repo, "Myday repo". */
function shortClue(e: Evidence) {
  const head = e.label.split(" · ")[0];
  const m = head.match(/^(\w+) profile (.+)$/);
  return m ? `${m[1]} ${m[2]} profile` : head;
}

/** The clues, collapsed into a sentence ("Chrome Personal profile, Myday repo and 5 more clues"); open, every chip and the numbers in words. */
function Clues({ q, guessName }: { q: AccountQuestion; guessName: string | null }) {
  const [open, setOpen] = useState(false);
  // The two leading clues come from the scan (the folder, then the guessed project's profile or repos).
  const head = q.headline?.length ? q.headline : q.clues.slice(0, 2);
  const all = [...head.filter((h) => !q.clues.some((c) => c.label === h.label)), ...q.clues];
  const rest = all.length - head.length;
  const hours = q.hours >= 1 ? `About ${Math.round(q.hours)} h over the last 4 weeks` : "Barely used over the last 4 weeks";
  const span = q.first_at && q.last_at ? `, from ${fmtDay(q.first_at)} to ${fmtDay(q.last_at)}` : "";
  const lift = q.lift && guessName ? ` It lines up with ${guessName} ${q.lift}× more often than chance.` : "";
  if (!all.length) return <p className="pj-ask-detail">{`${hours}${span}.${lift}`}</p>;
  return (
    <>
      <button className="pj-clue-toggle" aria-expanded={open} onClick={() => setOpen(!open)}>
        {head.map(shortClue).join(", ")}
        {rest > 0 ? ` and ${rest} more clue${rest === 1 ? "" : "s"}` : ""}
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
          <path d="M2 3.5 5 6.5 8 3.5" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </button>
      {open && (
        <div className="pj-clue-open">
          <div className="pj-chips">
            {all.map((c, k) => (
              <span className="pj-chip" key={k}>
                <SourceLogo source={c.source} size={14} />
                {c.label}
              </span>
            ))}
          </div>
          <p className="pj-ask-detail">{`${hours}${span}.${lift}`}</p>
        </div>
      )}
    </>
  );
}

function AskRow({ q, i, pj }: { q: AccountQuestion; i: number; pj: ProjectsState }) {
  const pick = pj.picks[q.id];
  const [editing, setEditing] = useState(false);
  const name = (id: string | undefined) => (id === "personal" ? `${PERSONAL} (your own stuff)` : id === "none" ? "a mix of things" : pj.items?.find((x) => x.id === id)?.name);
  const guessName = q.guess ? name(q.guess) : null;
  const set = (v: string) => {
    pj.setPicks((p) => ({ ...p, [q.id]: v }));
    setEditing(false);
  };
  const options = useMemo(() => pj.kept, [pj.kept]);
  const select = (
    <select className="pj-ask-sel" value={pick ?? ""} autoFocus={editing} onChange={(e) => e.target.value && set(e.target.value)} aria-label={`Project for ${q.label}`}>
      <option value="" disabled>
        Pick one…
      </option>
      {options.map((o) => (
        <option key={o.id} value={o.id}>
          {o.name}
        </option>
      ))}
      <option value="personal">My own stuff ({PERSONAL})</option>
      <option value="none">A mix, ask me per session</option>
    </select>
  );
  return (
    <div className="pj-ask" style={{ ["--i" as string]: i }}>
      <SourceLogo source={q.source} size={26} />
      <div className="pj-ask-q">
        <div className="pj-ask-line">
          <b>{q.label}</b>
          {q.summary ? <span className="pj-muted">: {q.summary}.</span> : <span className="pj-muted">.</span>}{" "}
          {editing || !pick ? (
            <>Which project is it for?</>
          ) : pick === q.guess ? (
            <>
              <mark className="pj-ask-guess">{guessName}</mark>?
            </>
          ) : (
            <>
              Goes to <mark className="pj-ask-guess">{name(pick)}</mark>.
            </>
          )}
        </div>
        <Clues q={q} guessName={pick === q.guess && !editing ? guessName ?? null : null} />
      </div>
      <div className="pj-ask-act">
        {editing || !pick ? (
          select
        ) : pick === q.guess ? (
          <>
            <span className="pj-yes">✓ Yep</span>
            <button className="pj-link" onClick={() => setEditing(true)}>
              Nope
            </button>
          </>
        ) : (
          <button className="pj-link" onClick={() => setEditing(true)}>
            Change
          </button>
        )}
      </div>
    </div>
  );
}

function AddCard({ onAdd, i }: { onAdd: (name: string, kind: ProjectKind) => void; i: number }) {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [kind, setKind] = useState<ProjectKind>("client");
  if (!open)
    return (
      <button className="pj-card pj-add" style={{ ["--i" as string]: i }} onClick={() => setOpen(true)}>
        <span className="pj-plus" aria-hidden="true">
          +
        </span>
        <b>Add a project</b>
        <span className="pj-muted">Something we missed? Name it.</span>
      </button>
    );
  const submit = () => {
    if (!name.trim()) return;
    onAdd(name, kind);
    setName("");
    setOpen(false);
  };
  return (
    <div className="pj-card pj-add is-open" style={{ ["--i" as string]: i }}>
      <input
        className="pj-name-in"
        placeholder="Project name"
        value={name}
        autoFocus
        onChange={(e) => setName(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") submit();
          if (e.key === "Escape") setOpen(false);
        }}
      />
      <div className="pj-actions">
        <Kind value={kind} onChange={setKind} />
        <span style={{ flex: 1 }} />
        <button className="pj-link" onClick={() => setOpen(false)}>
          Cancel
        </button>
        <button className="m-btn primary" disabled={!name.trim()} onClick={submit}>
          Add
        </button>
      </div>
    </div>
  );
}

/** Settings > Projects > Find my projects: the same step, over Settings. */
export function ProjectsSheet({ existing, onClose }: { existing: string[]; onClose: (changed: boolean) => void }) {
  const pj = useProjects(existing);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose(false);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  const n = pj.kept.length;
  return (
    <div className="m m-fun pj-sheet" role="dialog" aria-modal="true" aria-label="Find my projects">
      {/* The sheet covers the whole window, title bar included, so it brings its own: room for the
          traffic lights and somewhere to drag the window by, as every full-window page has. */}
      <header className={`m-titlebar ${inTauri ? "" : "web"}`} data-tauri-drag-region>
        <span className="m-small m-muted" data-tauri-drag-region>
          Settings › Find my projects
        </span>
      </header>
      <div className="pj-sheet-body">
        <div className="m-fun-title">
          <h1 className="m-fun-h1">
            Here's what you've <mark className="m-hl">been up to</mark>.
          </h1>
          <p className="m-fun-sub">The last 4 weeks on {THIS_MAC}: names, folders and timestamps, never what's inside. Keep, rename, merge or toss.</p>
        </div>
        <ProjectsStep pj={pj} />
      </div>
      <div className="pj-sheet-foot m-fun-foot">
        {pj.err && <span className="m-err">{pj.err}</span>}
        <span style={{ flex: 1 }} />
        <button className="m-btn" onClick={() => onClose(false)}>
          Cancel
        </button>
        <button
          className="m-btn primary m-fun-cta"
          disabled={pj.busy || pj.loading || n === 0}
          onClick={async () => {
            if (await pj.confirm()) onClose(true);
          }}
        >
          {keepLabel(pj, "Nothing to keep")}
        </button>
      </div>
    </div>
  );
}
