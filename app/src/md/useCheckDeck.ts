import { useEffect, useRef, useState, type RefObject } from "react";
import type { CategoryDef, ProjectInfo } from "./api";
import { projectNames, windowCats, type DeckAnswer, type DeckData } from "./deckModel";

/**
 * The answer state machine of one check card: Right or Wrong, then category and project, People,
 * Can't tell, Skip, the notes and the keys. DeckCard (Quick check, Contribute) and the menu bar
 * popover's card stack both run on it, so a key or an answer means the same thing everywhere. The
 * host owns the deck (which card, saving); this owns what one card remembers and what its keys do.
 *
 * Keys: → or K right, ← or J wrong (then 1-4 category, 5-9 project for Work, P people, U can't
 * tell, Enter save), S skip, M more of the timeline, T how it decided, N note, Z back (when the
 * host can go back).
 */

export type Fix = { category: string | null; project: string | null; other: string };
export type DeckView = { fix: Fix | null; more: boolean; why: boolean; note: string };
export const BLANK_VIEW: DeckView = { fix: null, more: false, why: false, note: "" };
export type LeaveDir = "right" | "wrong" | "skip";

export type CheckDeckOpts = {
  data: DeckData;
  cats: CategoryDef[];
  projects: ProjectInfo[];
  /** Called the moment an answer is picked; save behind it. */
  onAnswer: (a: DeckAnswer) => void;
  onChoose?: (id: string, typed?: string) => void;
  onBack?: () => void;
  onEscape?: () => void;
  /** First look at every key; return true when it was the host's. */
  onKey?: (e: KeyboardEvent) => boolean;
  /** Called as the card is answered, with what it showed, so the host can animate it out. */
  onLeave?: (dir: LeaveDir, data: DeckData, view: DeckView) => void;
  notes?: boolean;
  /** Keys are only taken while true (the popover's stack is open). */
  active?: boolean;
};

function typing(t: EventTarget | null) {
  return t instanceof HTMLElement && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT" || t.isContentEditable);
}

export function useCheckDeck({ data, cats, projects, onAnswer, onChoose, onBack, onEscape, onKey, onLeave, notes = true, active = true }: CheckDeckOpts) {
  // What the card remembers is for one card: a new `data.id` starts clean (no flash of the last one's panel).
  const [st, setSt] = useState<DeckView & { id: string }>({ id: data.id, ...BLANK_VIEW });
  const view: DeckView = st.id === data.id ? st : BLANK_VIEW;
  const setView = (f: (v: DeckView) => DeckView) => setSt((prev) => ({ ...f(prev.id === data.id ? prev : BLANK_VIEW), id: data.id }));
  const noteRef = useRef<HTMLInputElement>(null);
  const typedRef = useRef("");

  const { fix, note } = view;
  const guess = data.guess;
  const custom = data.custom;
  const wcats = windowCats(cats).slice(0, 4);
  const names = projectNames(projects, data.options);

  const send = (a: DeckAnswer, dir: LeaveDir) => {
    onLeave?.(dir, data, view);
    onAnswer({ ...a, note: a.note.trim() });
  };
  const choose = (id: string, typed?: string, dir: "right" | "wrong" = "right") => {
    onLeave?.(dir, data, view);
    onChoose?.(id, typed);
  };

  /** Picking what MyDay said is "right"; anything else is "wrong". */
  const decide = (category: string, project: string | null, people = false) => {
    const same = !!guess && category === guess.category && (category !== "work" || (project || null) === (guess.project || null));
    send({ verdict: people ? "people" : same ? "right" : "wrong", category, project, note, people }, same ? "right" : "wrong");
  };
  const openFix = () => setView((v) => (v.fix ? v : { ...v, fix: { category: guess?.category === "work" ? "work" : null, project: null, other: "" } }));
  const sayRight = () => {
    if (custom) return custom.right ? choose(custom.right, undefined, "right") : undefined;
    if (!guess) return openFix();
    send({ verdict: "right", category: guess.category, project: guess.project, note }, "right");
  };
  const sayWrong = () => {
    if (custom) return custom.wrong ? choose(custom.wrong, undefined, "wrong") : undefined;
    openFix();
  };
  const skip = () => send({ verdict: "skip", category: null, project: null, note }, "skip");
  const cantTell = () => send({ verdict: "cant_tell", category: null, project: null, note }, "skip");
  const people = () => {
    if (custom) return;
    // People goes on top of the category: the one you picked, else what MyDay said.
    const category = fix?.category ?? guess?.category ?? "other";
    const project = category === "work" ? (fix?.other.trim() || fix?.project || (fix ? null : guess?.project) || null) : null;
    send({ verdict: "people", category, project, note, people: true }, "right");
  };
  const save = () => {
    if (!fix?.category) return;
    decide(fix.category, fix.category === "work" ? fix.other.trim() || fix.project : null);
  };
  const pick = (id: string) => setView((v) => ({ ...v, fix: { category: id, project: id === "work" ? (v.fix?.project ?? null) : null, other: v.fix?.other ?? "" } }));
  const setFix = (f: Fix | null) => setView((v) => ({ ...v, fix: f }));
  const typedChoice = () => {
    if (typedRef.current.trim()) choose("typed", typedRef.current.trim());
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (!active) return;
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    // The full-size viewer has its own keys (arrows step, Esc closes it).
    if (document.querySelector(".m-lightbox")) return;
    if (typing(e.target)) {
      if (e.key === "Enter") (custom ? typedChoice : save)();
      if (e.key === "Escape") (e.target as HTMLElement).blur();
      return;
    }
    if (onKey?.(e)) return;
    const k = e.key.toLowerCase();
    const digit = /^[1-9]$/.test(k) ? Number(k) : 0;
    if (k === "escape") {
      if (fix) setFix(null);
      else if (onEscape) onEscape();
      else return;
    } else if (custom) {
      if (k === "arrowright" || k === "k") sayRight();
      else if (k === "arrowleft" || k === "j") sayWrong();
      else if (k === "s") skip();
      else if (k === "t") setView((v) => ({ ...v, why: !v.why }));
      else if (digit && custom.choices[digit - 1]) choose(custom.choices[digit - 1].id);
      else return;
    } else if (k === "arrowright" || k === "k") sayRight();
    else if (k === "arrowleft" || k === "j") sayWrong();
    else if (k === "s") skip();
    else if (k === "z" && onBack) onBack();
    else if (k === "m") setView((v) => ({ ...v, more: !v.more }));
    else if (k === "t") setView((v) => ({ ...v, why: !v.why }));
    else if (k === "p") people();
    else if (k === "u") cantTell();
    else if (k === "n" && notes) {
      openFix();
      e.preventDefault();
      setTimeout(() => noteRef.current?.focus());
    } else if (k === "enter") save();
    else if (digit && digit <= 4 && wcats[digit - 1]) pick(wcats[digit - 1].id);
    else if (digit >= 5 && fix?.category === "work" && names[digit - 5]) setFix({ ...fix, project: names[digit - 5], other: "" });
    else return;
    // The card took this key: nothing behind it (the Day window's own keys) sees it.
    e.preventDefault();
    e.stopImmediatePropagation();
  };
  const keyFn = useRef(onKeyDown);
  keyFn.current = onKeyDown;
  useEffect(() => {
    const h = (e: KeyboardEvent) => keyFn.current(e);
    window.addEventListener("keydown", h, true);
    return () => window.removeEventListener("keydown", h, true);
  }, []);

  // What the rule toggle would say: the category being picked, else what MyDay said.
  const ruleChoice = fix?.category ? { category: fix.category, project: fix.category === "work" ? fix.other.trim() || fix.project : null } : guess;
  const ctl: DeckCtl = {
    cats,
    wcats,
    names,
    notes,
    noteRef,
    pick,
    setFix,
    save,
    people,
    cantTell,
    sayRight,
    sayWrong,
    skip,
    choose,
    setNote: (n: string) => setView((v) => ({ ...v, note: n })),
    setTyped: (t: string) => {
      typedRef.current = t;
    },
    toggle: (k: "more" | "why") => setView((v) => ({ ...v, [k]: !v[k] })),
  };
  return { view, ctl, ruleChoice };
}

export type DeckCtl = {
  cats: CategoryDef[];
  wcats: CategoryDef[];
  names: string[];
  notes: boolean;
  noteRef: RefObject<HTMLInputElement | null>;
  pick: (id: string) => void;
  setFix: (f: Fix | null) => void;
  save: () => void;
  people: () => void;
  cantTell: () => void;
  sayRight: () => void;
  sayWrong: () => void;
  skip: () => void;
  choose: (id: string, typed?: string) => void;
  setNote: (n: string) => void;
  setTyped: (t: string) => void;
  toggle: (k: "more" | "why") => void;
};
