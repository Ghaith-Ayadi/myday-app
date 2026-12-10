/**
 * The one label menu: every pill in the panel (rows, header, selection bar, screenshot view, phone)
 * opens it. Keys: W, P, O, 1-9 for projects, arrows and Enter, Esc closes.
 */
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent as RKey } from "react";
import { createPortal } from "react-dom";
import { md, type CategoryDef, type ProjectInfo, type ProjectKind } from "../api";
import { catColor, errText, invalidateProjects, PMark } from "../ui";
import { catName, pickableCategories, type Label } from "./model";

export type MenuPick = { label: Label; always: boolean };

type Opt = { key: string; label: Label; name: string; indent: boolean; hotkey: string | null };

export function LabelMenu({
  anchor,
  current,
  cats,
  projects,
  ruleSubject,
  people,
  why,
  undo,
  onPick,
  onClose,
}: {
  anchor: HTMLElement;
  current: Label | null;
  cats: CategoryDef[];
  projects: ProjectInfo[];
  /** What "Every time for ..." names; no switch when nothing can be made a rule. */
  ruleSubject: string | null;
  people?: { on: boolean; locked?: string; onToggle: () => void } | null;
  /** "Why Work?": one muted line. */
  why?: string | null;
  /** A row moved while the panel is open: "Undo move" comes first. */
  undo?: { from: string; run: () => void } | null;
  onPick: (p: MenuPick) => void;
  onClose: () => void;
}) {
  const [q, setQ] = useState("");
  const [always, setAlways] = useState(false);
  const [active, setActive] = useState(0);
  const [creating, setCreating] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const [pos, setPos] = useState<{ top: number; left: number } | null>(null);

  const live = projects.filter((p) => !p.archived).map((p) => p.name);
  const opts = useMemo(() => {
    const out: Opt[] = [];
    let n = 0;
    for (const c of pickableCategories(cats)) {
      const hot = c.id === "work" ? "w" : c.id === "play" ? "p" : c.id === "other" ? "o" : null;
      out.push({ key: c.id, label: { category: c.id, project: null }, name: c.name, indent: false, hotkey: hot });
      if (c.id === "work") for (const p of live) out.push({ key: `work:${p}`, label: { category: "work", project: p }, name: p, indent: true, hotkey: ++n <= 9 ? String(n) : null });
    }
    const t = q.trim().toLowerCase();
    return t ? out.filter((o) => o.name.toLowerCase().includes(t) || (o.indent && "work".startsWith(t))) : out;
  }, [cats, live.join("|"), q]);
  const exact = live.some((p) => p.toLowerCase() === q.trim().toLowerCase()) || cats.some((c) => c.name.toLowerCase() === q.trim().toLowerCase());
  const canCreate = q.trim().length > 1 && !exact;
  const count = opts.length + (canCreate ? 1 : 0);

  useLayoutEffect(() => {
    const r = anchor.getBoundingClientRect();
    const h = box.current?.offsetHeight ?? 360;
    const w = box.current?.offsetWidth ?? 284;
    const below = r.bottom + 6 + h <= window.innerHeight - 8;
    const top = below ? r.bottom + 6 : Math.max(8, r.top - 6 - h);
    const left = Math.min(Math.max(8, r.right - w), window.innerWidth - w - 8);
    setPos({ top, left });
  }, [anchor, count, creating]);

  // Focus once placed: a hidden box (before its first measure) cannot take focus.
  const placed = !!pos;
  useEffect(() => {
    if (placed) box.current?.focus();
  }, [placed]);

  useEffect(() => {
    const off = (e: PointerEvent) => {
      const t = e.target as Node;
      if (!box.current?.contains(t) && !anchor.contains(t)) onClose();
    };
    // Esc closes the menu before anything else (capture, so the panel does not close too).
    const esc = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      onClose();
    };
    document.addEventListener("pointerdown", off, true);
    window.addEventListener("keydown", esc, true);
    return () => {
      document.removeEventListener("pointerdown", off, true);
      window.removeEventListener("keydown", esc, true);
    };
  }, [anchor, onClose]);

  useEffect(() => setActive(0), [q]);

  const pick = (label: Label) => {
    onPick({ label, always });
    onClose();
  };
  const create = async (kind: ProjectKind) => {
    const name = (creating ?? "").trim();
    setErr(null);
    try {
      await md.projectOp({ op: "add", name, kind });
      invalidateProjects();
      pick({ category: "work", project: name });
    } catch (e) {
      setErr(errText(e));
    }
  };
  const choose = (i: number) => {
    if (i < opts.length) pick(opts[i].label);
    else if (canCreate) setCreating(q.trim());
  };

  const onKey = (e: RKey<HTMLDivElement>) => {
    const typing = e.target === search.current;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      setActive((a) => (a + (e.key === "ArrowDown" ? 1 : -1) + count) % Math.max(1, count));
      return;
    }
    if (e.key === "Enter") {
      e.preventDefault();
      if (creating) return;
      choose(active);
      return;
    }
    if (typing || e.metaKey || e.ctrlKey || e.altKey || creating) return;
    const k = e.key.toLowerCase();
    const hit = opts.find((o) => o.hotkey === k);
    if (hit) {
      e.preventDefault();
      pick(hit.label);
    } else if (k.length === 1 && /\S/.test(k)) search.current?.focus();
  };

  const cur = (l: Label) => !!current && current.category === l.category && (current.project ?? null) === (l.project ?? null);
  return createPortal(
    <div
      ref={box}
      className="sp-menu"
      role="dialog"
      aria-label="Count this as"
      tabIndex={-1}
      style={pos ? { top: pos.top, left: pos.left } : { visibility: "hidden", top: 0, left: 0 }}
      onKeyDown={onKey}
    >
      {undo && (
        <>
          <button
            className="sp-opt"
            onClick={() => {
              undo.run();
              onClose();
            }}
          >
            <span aria-hidden="true">↶</span>
            <span>
              Undo move <span className="sp-sec">· back to {undo.from}</span>
            </span>
            <span className="sp-lab sp-key">⌘Z</span>
          </button>
          <hr />
        </>
      )}
      <input
        ref={search}
        className="sp-search"
        placeholder="Search or name a new project"
        value={q}
        onChange={(e) => setQ(e.target.value)}
        aria-label="Search or name a new project"
        aria-controls="sp-menu-list"
        aria-activedescendant={count ? `sp-opt-${active}` : undefined}
      />
      <div className="sp-lab">Count this as</div>
      <div id="sp-menu-list" role="listbox" aria-label="Labels">
        {opts.map((o, i) => (
          <button
            key={o.key}
            id={`sp-opt-${i}`}
            role="option"
            aria-selected={i === active}
            className={`sp-opt ${o.indent ? "in" : ""} ${cur(o.label) ? "cur" : ""}`}
            onMouseEnter={() => setActive(i)}
            onClick={() => pick(o.label)}
          >
            {o.indent ? <PMark name={o.name} size={14} /> : <span className="sp-swatch" style={{ width: 10, height: 10, background: catColor(o.key, cats) }} />}
            <span>
              {o.name}
              {cur(o.label) && <span className="sp-sec"> · now</span>}
            </span>
            {o.hotkey ? <span className="sp-lab sp-key">{o.hotkey.toUpperCase()}</span> : <span />}
          </button>
        ))}
        {canCreate && !creating && (
          <button id={`sp-opt-${opts.length}`} role="option" aria-selected={active === opts.length} className="sp-opt in" onMouseEnter={() => setActive(opts.length)} onClick={() => setCreating(q.trim())}>
            <span aria-hidden="true">+</span>
            <span>
              Create <b>{q.trim()}</b>
            </span>
            <span />
          </button>
        )}
      </div>
      {creating && (
        <div className="sp-new">
          <span className="sp-sec">
            Is <b>{creating}</b> a client, or your own?
          </span>
          <div className="sp-acts">
            <button className="sp-btn" onClick={() => create("client")}>
              A client
            </button>
            <button className="sp-btn" onClick={() => create("personal")}>
              My own project
            </button>
            <button className="sp-btn ghost" onClick={() => setCreating(null)}>
              Cancel
            </button>
          </div>
          {err && <span className="sp-sec">{err}</span>}
        </div>
      )}
      {!q && !creating && (
        <button className="sp-opt in" onClick={() => search.current?.focus()}>
          <span aria-hidden="true">+</span>
          <span>New project</span>
          <span />
        </button>
      )}
      {(people || ruleSubject) && <hr />}
      {people && (
        <button className="sp-switch" role="switch" aria-checked={people.on} disabled={!!people.locked} onClick={people.onToggle}>
          <span>
            With people
            {people.locked && <span className="sp-sec"> · {people.locked}</span>}
          </span>
          <span className="sp-tog" aria-hidden="true" />
        </button>
      )}
      {ruleSubject && (
        <button className="sp-switch" role="switch" aria-checked={always} onClick={() => setAlways((v) => !v)}>
          <span>
            Every time for <b>{ruleSubject}</b>
          </span>
          <span className="sp-tog" aria-hidden="true" />
        </button>
      )}
      {why && (
        <>
          <hr />
          <div className="sp-sec sp-why-line">{why}</div>
        </>
      )}
    </div>,
    document.body,
  );
}

/** The pill: mark, name, caret; it opens the menu. `static` shows a label that cannot change. */
export function LabelPill({
  label,
  cats,
  text,
  open,
  onOpen,
  warn,
  saving,
  disabled,
  title,
}: {
  label: Label;
  cats: CategoryDef[];
  text: string;
  open: boolean;
  onOpen?: (el: HTMLElement) => void;
  warn?: boolean;
  saving?: boolean;
  disabled?: boolean;
  title?: string;
}) {
  const sort = label.category === "unsorted";
  const mark = label.project ? <PMark name={label.project} size={18} /> : <span className="sp-swatch" style={{ width: 8, height: 8, background: catColor(label.category, cats) }} />;
  if (!onOpen || disabled)
    return (
      <span className="sp-pill static" title={title}>
        {mark}
        <span>{text}</span>
      </span>
    );
  return (
    <button
      type="button"
      className={`sp-pill ${sort ? "sort" : ""} ${warn ? "warn" : ""} ${saving ? "saving" : ""}`}
      aria-haspopup="dialog"
      aria-expanded={open}
      aria-label={`${sort ? "Sort" : `Counted as ${catName(label.category, cats)}${label.project ? `, ${label.project}` : ""}`}. Change it`}
      title={title}
      onClick={(e) => onOpen(e.currentTarget)}
    >
      {!sort && mark}
      <span>{text}</span>
    </button>
  );
}
