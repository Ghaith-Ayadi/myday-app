/** Time nothing recorded: add what you did (an added block), and the TV question when it is due. */
import { useEffect, useState } from "react";
import { md, type CategoryDef, type ProjectInfo, type TvPrompt } from "../api";
import { catColor, errText, hhmm } from "../ui";
import { dur, fullStop } from "./model";

export function toInput(ts: number, dayEnd: number) {
  return ts >= dayEnd ? "23:59" : hhmm(ts);
}
export function fromInput(v: string, dayStart: number, dayEnd: number) {
  const [h, m] = v.split(":").map(Number);
  if (h === 23 && m === 59) return dayEnd;
  const d = new Date(dayStart);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate(), h, m).getTime();
}

/** From and to, as two time fields and the length between them. */
export function TimeRange({ from, to, setFrom, setTo, dayStart, dayEnd }: { from: string; to: string; setFrom: (v: string) => void; setTo: (v: string) => void; dayStart: number; dayEnd: number }) {
  const len = fromInput(to, dayStart, dayEnd) - fromInput(from, dayStart, dayEnd);
  return (
    <span className="sp-acts">
      <input className="sp-input" type="time" aria-label="From" value={from} onChange={(e) => setFrom(e.target.value)} />
      <span className="sp-sec">to</span>
      <input className="sp-input" type="time" aria-label="To" value={to} onChange={(e) => setTo(e.target.value)} />
      {len > 0 && <span className="sp-num">{dur(len)}</span>}
    </span>
  );
}

/** Quick answers: each only fills the form (what and a note); nothing saves until "Add time". */
const QUICK: { name: string; category: string }[] = [
  { name: "Lunch", category: "other" },
  { name: "Walk", category: "move" },
  { name: "Meeting", category: "work" },
  { name: "Errands", category: "other" },
];

export function AddTime({
  cats,
  projects,
  start,
  end,
  dayStart,
  dayEnd,
  onDone,
  onCancel,
}: {
  cats: CategoryDef[];
  projects: ProjectInfo[];
  start: number;
  end: number;
  dayStart: number;
  dayEnd: number;
  onDone: (what: string) => void;
  onCancel?: () => void;
}) {
  const choices = cats.filter((c) => c.kind === "exclusive" && !["untracked", "unsorted", "away"].includes(c.id));
  const [from, setFrom] = useState(toInput(Math.max(start, dayStart), dayEnd));
  const [to, setTo] = useState(toInput(Math.min(end, dayEnd), dayEnd));
  const [category, setCategory] = useState("other");
  const [project, setProject] = useState("");
  const [note, setNote] = useState("");
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const quick = QUICK.filter((q) => choices.some((c) => c.id === q.category));
  const submit = async () => {
    const a = fromInput(from, dayStart, dayEnd);
    const b = fromInput(to, dayStart, dayEnd);
    if (!(b > a)) return setErr("The end has to be after the start.");
    setErr(null);
    setBusy(true);
    try {
      await md.addBlock({ start: a, end: b, category, project: project.trim() || null, note: note.trim() || null });
      onDone(`Added ${dur(b - a)} of ${note.trim() || choices.find((c) => c.id === category)?.name || category}.`);
    } catch (e) {
      setErr(`That did not save: ${fullStop(errText(e))} Nothing changed.`);
    }
    setBusy(false);
  };
  return (
    <form
      className="sp-add"
      aria-label="Add time"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      <div className="sp-lab">Add time</div>
      {quick.length > 0 && (
        <div className="sp-acts" style={{ marginTop: 8 }}>
          {quick.map((q) => (
            <button
              type="button"
              key={q.name}
              className="sp-chip"
              aria-pressed={note === q.name && category === q.category}
              onClick={() => {
                setCategory(q.category);
                setNote(q.name);
              }}
            >
              {q.name}
            </button>
          ))}
        </div>
      )}
      <div className="sp-form">
        <span className="sp-sec">From</span>
        <TimeRange from={from} to={to} setFrom={setFrom} setTo={setTo} dayStart={dayStart} dayEnd={dayEnd} />
        <span className="sp-sec">What</span>
        <span className="sp-acts" role="group" aria-label="What">
          {choices.map((c) => (
            <button type="button" key={c.id} className="sp-chip" aria-pressed={category === c.id} onClick={() => setCategory(c.id)}>
              <span className="sp-swatch" style={{ width: 8, height: 8, background: catColor(c.id, cats) }} />
              {c.name}
            </button>
          ))}
        </span>
        <label className="sp-sec" htmlFor="sp-add-project">
          Project
        </label>
        <input id="sp-add-project" className="sp-input" list="sp-add-projects" placeholder="Optional" value={project} onChange={(e) => setProject(e.target.value)} />
        <datalist id="sp-add-projects">
          {projects
            .filter((p) => !p.archived)
            .map((p) => (
              <option key={p.name} value={p.name} />
            ))}
        </datalist>
        <label className="sp-sec" htmlFor="sp-add-note">
          Note
        </label>
        <input id="sp-add-note" className="sp-input" placeholder="Optional, like: left the phone at home" value={note} onChange={(e) => setNote(e.target.value)} />
      </div>
      {err && <p className="sp-sec" role="alert" style={{ marginTop: 8 }}>{err}</p>}
      <div className="sp-acts end">
        {onCancel && (
          <button type="button" className="sp-btn ghost" onClick={onCancel}>
            Cancel
          </button>
        )}
        <button type="submit" className="sp-btn primary" disabled={busy}>
          Add time
        </button>
      </div>
    </form>
  );
}

/** "Were you watching TV?": only when the app's own rules say the TV question is due. */
export function TvNudge() {
  const [ask, setAsk] = useState<TvPrompt | null>(null);
  useEffect(() => {
    let alive = true;
    md.tvPrompt()
      .then((p) => alive && p.show && setAsk(p))
      .catch(() => undefined);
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
    <div className="sp-note">
      <div>
        <p>Were you watching TV? MyDay can track an Android or Google TV by itself.</p>
        <div className="sp-acts">
          <button className="sp-btn" onClick={() => answer("yes")}>
            Add your TV
          </button>
          <button className="sp-btn ghost" onClick={() => answer(ask.can_never ? "never" : "later")}>
            No TV
          </button>
        </div>
      </div>
    </div>
  );
}
