/**
 * The side panel's data and its changes: loads what the target holds, moves time (optimistic, with
 * Undo), makes rules, deletes. The components only render what this returns.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import type { Conditions } from "../../api";
import { md, type BlockDetail, type DayView, type MdEvent } from "../api";
import { learnNames } from "../human";
import { thingKey, thingName } from "../things.ts";
import { errText } from "../ui";
import {
  fullStop,
  dayEdges,
  dayTotals,
  entriesFromEvents,
  entriesFromWindows,
  isRange,
  kindOf,
  labelOf,
  mergeEntries,
  moverOf,
  sameLabel,
  type Label,
  type Mover,
  type PanelTarget,
  type PEntry,
} from "./model";

/** A lane's block lists only that lane's own sources: a place shows the visit, not phone apps. */
const LANE_KINDS: Record<string, (kind: string) => boolean> = {
  places: (k) => k.startsWith("place."),
  iphone: (k) => k.startsWith("phone."),
  tv: (k) => k === "tv.app",
  body: (k) => k.startsWith("health."),
  people: (k) => k === "call" || k === "mic.in_use" || k.startsWith("calendar."),
};

/** What kind of stretch a block is: Mac time, or time another source owns (the Mac's windows are only a side note). */
export type BlockSort = "mac" | "sleep" | "tv" | "place" | "away";

export function blockSort(t0: PanelTarget, view?: DayView | null): BlockSort {
  // A stretch opened without its piece (a link, a card-less range): the ribbon piece that covers most of it.
  const t = t0.seg || t0.card || !view ? t0 : { ...t0, seg: mostOf(view.day.ribbon, t0.start, t0.end) };
  if (t.seg?.category === "sleep" || (t.card?.category === "sleep" && !t.card.window_ids.length)) return "sleep";
  if (t.lane === "tv" || (!!t.card && t.card.window_ids.length === 0 && t.card.top.some((x) => x.app.endsWith(" on TV")))) return "tv";
  if (t.lane === "places") return "place";
  if (t.seg?.category === "untracked" || t.seg?.category === "away") return "away";
  return "mac";
}

function mostOf<T extends { start: number; end: number }>(segs: T[], start: number, end: number): T | undefined {
  let best: T | undefined;
  let most = 0;
  for (const s of segs) {
    const o = Math.min(s.end, end) - Math.max(s.start, start);
    if (o > most) [best, most] = [s, o];
  }
  return most * 2 >= end - start ? best : undefined;
}

export type Loaded = {
  entries: PEntry[];
  /** Mac windows during a stretch another source owns (sleep, TV, a place): one quiet line. */
  macAlso: PEntry[];
  detail: BlockDetail | null;
  events: MdEvent[];
  /** Per day totals over a range. */
  days: { start: number; end: number; ms: number }[] | null;
  /** When the target's time happened, for the day band: [start, end, category]. */
  band: { start: number; end: number; category: string }[] | null;
};

/** One move made while the panel is open: stays on screen, with Undo and "Make it a rule". */
export type Moved = {
  id: number;
  /** The row it was in, so it keeps that place. */
  seedKey: string;
  from: Label;
  to: Label;
  was: PEntry[];
  now: PEntry[];
  movers: Mover[];
  ms: number;
  saving: boolean;
  /** The rule made from it, if any: its id (Mac) and what it matches, in words. */
  rule: { id: string | null; subject: string } | null;
  /** "Just this once" was picked: the card goes away. */
  once: boolean;
};

export type Notice = { text: string; undo?: () => void } | null;
export type Failure = { text: string; retry: () => void } | null;

/** What a list of rows is, in words: "YouTube", or "3 things". */
function namesOf(list: PEntry[]) {
  const names = [...new Set(list.map((e) => thingName(thingKey(e), [e])))];
  return names.length === 1 ? names[0] : `${list.length} things`;
}
/** An error as the end of a sentence, with its full stop. */
const why = (e: unknown) => fullStop(errText(e));

const MAC_BLOCK_WINDOWS = (s: BlockSort) => s === "mac" || s === "away";

export function usePanel(target: PanelTarget, opts: { view?: DayView | null; mobile?: boolean; onChanged: () => void; onSent?: () => void }) {
  const { mobile = false, onChanged, onSent } = opts;
  const kind = kindOf(target);
  const sort = kind === "block" ? blockSort(target, opts.view) : "mac";
  /** The band piece this is: the target's own, or the ribbon's that covers most of it. */
  const seg = target.seg ?? (kind === "block" && !target.card && opts.view ? mostOf(opts.view.day.ribbon, target.start, target.end) : undefined);
  const [data, setData] = useState<Loaded | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reload, setReload] = useState(0);
  const [moved, setMoved] = useState<Moved[]>([]);
  const [notice, setNotice] = useState<Notice>(null);
  const [failure, setFailure] = useState<Failure>(null);
  const nextId = useRef(1);
  const view = opts.view ?? null;

  useEffect(() => {
    let alive = true;
    setError(null);
    load(target, sort, view, mobile)
      .then((d) => {
        if (!alive) return;
        learnNames(d.entries.filter((e) => (e.kind ?? "window") === "window").map((e) => [e.bundle_id, e.app] as [string, string]));
        setData(d);
      })
      .catch((e) => alive && setError(errText(e)));
    return () => {
      alive = false;
    };
    // The target's identity is its range and filter; the day view only colors the band.
  }, [target.start, target.end, JSON.stringify(target.filter ?? null), target.lane, target.seg?.start, target.card?.start, sort, reload, mobile]);

  const refresh = useCallback(() => {
    setReload((n) => n + 1);
    onChanged();
    if (mobile) onSent?.();
    // On the phone the Mac relabels and sends the day back: look again shortly.
    if (mobile)
      for (const ms of [5000, 20_000, 50_000])
        window.setTimeout(() => {
          setReload((n) => n + 1);
          onChanged();
        }, ms);
  }, [mobile, onChanged, onSent]);

  /** Saves a move of these entries to `to`; resolves with the ids of rules it made (iPhone apps). */
  const save = async (list: PEntry[], to: Label, always = false): Promise<string[]> => {
    const wins = list.filter((e) => moverOf(e, mobile) === "windows");
    if (wins.length)
      await md.fixBlock({
        start: kind === "block" ? target.start : Math.min(...wins.map((e) => e.first)),
        end: kind === "block" ? target.end : Math.max(...wins.map((e) => e.last)),
        windowIds: [...new Set(wins.flatMap((e) => e.window_ids))],
        category: to.category,
        project: to.project,
        always,
        span: false,
      });
    const rules: string[] = [];
    for (const e of list) {
      const m = moverOf(e, mobile);
      if (m === "iphone-rule") rules.push(await md.addCategoryRule({ app: e.app_id! }, to.category, to.project));
      if (m === "tv-block") await md.addBlock({ start: e.first, end: e.last, category: to.category, project: to.project, note: `${e.label} on TV` });
    }
    return rules;
  };

  /** Moves entries to a label at once on screen; the save runs behind it and a failure puts it back. */
  const move = (list: PEntry[], to: Label, seedKey: string) => {
    const movable = list.filter((e) => moverOf(e, mobile) && !sameLabel(e, to));
    if (!movable.length) return;
    setFailure(null);
    setNotice(null);
    const id = nextId.current++;
    const from = majority(movable);
    const m: Moved = {
      id,
      seedKey,
      from,
      to,
      was: movable,
      now: movable.map((e) => ({ ...e, category: to.category, project: to.project, source: "edit", why: "Your edit", confidence: 1 })),
      movers: [...new Set(movable.map((e) => moverOf(e, mobile)!))],
      ms: movable.reduce((a, e) => a + e.ms, 0),
      saving: true,
      // An iPhone app is moved by a rule for the app: it is a rule already.
      rule: movable.every((e) => moverOf(e, mobile) === "iphone-rule") ? { id: null, subject: `${movable[0].label} on iPhone` } : null,
      once: false,
    };
    const keys = new Set(movable.map((e) => e.key));
    setMoved((ms) => [...ms.map((x) => ({ ...x, now: x.now.filter((e) => !keys.has(e.key)) })).filter((x) => x.now.length), m]);
    save(movable, to)
      .then((rules) => {
        setMoved((ms) => ms.map((x) => (x.id === id ? { ...x, saving: false, rule: x.rule && rules.length ? { ...x.rule, id: rules[0] } : x.rule } : x)));
        refresh();
      })
      .catch((e) => {
        setMoved((ms) => ms.filter((x) => x.id !== id));
        setFailure({ text: `That did not save. MyDay could not move ${namesOf(movable)}: ${why(e)} Nothing changed.`, retry: () => move(list, to, seedKey) });
      });
    return m;
  };

  /** Puts a move back: the old labels, and the rule made from it, if any. */
  const undo = async (m: Moved) => {
    setMoved((ms) => ms.filter((x) => x.id !== m.id));
    try {
      if (m.rule?.id) await md.removeCategoryRule(m.rule.id);
      const byLabel = new Map<string, PEntry[]>();
      for (const e of m.was) byLabel.set(`${e.category}\u001f${e.project ?? ""}`, [...(byLabel.get(`${e.category}\u001f${e.project ?? ""}`) ?? []), e]);
      for (const list of byLabel.values()) {
        const wins = list.filter((e) => moverOf(e, mobile) === "windows");
        if (wins.length) await save(wins, labelOf(list[0]));
      }
      if (m.movers.includes("tv-block")) {
        const d = await md.blockDetail(target.start, target.end);
        for (const e of m.was.filter((x) => moverOf(x, mobile) === "tv-block")) {
          const a = d.added?.find((x) => x.start === e.first && x.end === e.last && x.category === m.to.category);
          if (a) await md.removeOverride(a.id);
        }
      }
      setNotice({ text: `Put back: ${namesOf(m.was)}.` });
    } catch (e) {
      setFailure({ text: `That did not undo: ${why(e)}`, retry: () => undo(m) });
    }
    refresh();
  };

  /** "Make it a rule": a rule for what these entries share (Mac), or the fix again with "always" (the phone, the Mac picks the scope). */
  const makeRule = async (m: Moved, when: Conditions | null, subject: string) => {
    setFailure(null);
    try {
      let id: string | null = null;
      if (mobile || !when) await save(m.now, m.to, true);
      else id = await md.addCategoryRule(when, m.to.category, m.to.project);
      setMoved((ms) => ms.map((x) => (x.id === m.id ? { ...x, rule: { id, subject } } : x)));
      refresh();
    } catch (e) {
      setFailure({ text: `The rule did not save: ${why(e)} Nothing changed.`, retry: () => makeRule(m, when, subject) });
    }
  };

  /** The whole block on the phone, when only the card's summary is here: the Mac relabels its windows. */
  const moveCard = async (to: Label) => {
    const c = target.card;
    if (!c?.window_ids.length) return;
    setFailure(null);
    try {
      await md.fixBlock({ start: c.start, end: c.end, windowIds: c.window_ids, category: to.category, project: to.project, always: false, span: false });
      setNotice({ text: "Sent to your Mac. It applies the change and sends the day back, usually in under a minute." });
      refresh();
    } catch (e) {
      setFailure({ text: `That did not save: ${why(e)} Nothing changed.`, retry: () => moveCard(to) });
    }
  };

  const justOnce = (m: Moved) => setMoved((ms) => ms.map((x) => (x.id === m.id ? { ...x, once: true } : x)));

  /** A rule from the label menu's "Every time" switch, without a move to hang it on. */
  const ruleOnly = async (when: Conditions, to: Label) => {
    await md.addCategoryRule(when, to.category, to.project);
    refresh();
  };

  /** Runs a destructive action, then reloads; the caller confirms first. */
  const destroy = async (what: string, f: () => Promise<unknown>) => {
    setFailure(null);
    try {
      await f();
      setNotice({ text: what });
      refresh();
    } catch (e) {
      setFailure({ text: `That did not work: ${why(e)} Nothing changed.`, retry: () => destroy(what, f) });
    }
  };

  return { kind, sort, seg, data, error, retry: () => setReload((n) => n + 1), moved, move, moveCard, undo, makeRule, justOnce, ruleOnly, destroy, notice, setNotice, failure, setFailure, refresh };
}

function majority(list: PEntry[]): Label {
  const m = new Map<string, { l: Label; ms: number }>();
  for (const e of list) {
    const k = `${e.category}\u001f${e.project ?? ""}`;
    const o = m.get(k) ?? { l: labelOf(e), ms: 0 };
    o.ms += e.ms;
    m.set(k, o);
  }
  return [...m.values()].sort((a, b) => b.ms - a.ms)[0].l;
}

/** Whether a window belongs to a total (for the day band of a project, app or site). */
function matches(e: PEntry, t: PanelTarget) {
  const f = t.filter ?? {};
  if (f.category && e.category !== f.category) return false;
  if (f.project && (e.project ?? "No project") !== f.project) return false;
  if (f.app && e.bundle_id !== f.app) return false;
  if (f.domain && e.domain !== f.domain) return false;
  return true;
}

async function load(t: PanelTarget, sort: BlockSort, view: DayView | null, mobile: boolean): Promise<Loaded> {
  if (!t.filter) {
    const d = await md.blockDetail(t.start, t.end);
    const own = t.lane ? LANE_KINDS[t.lane] : sort === "tv" ? LANE_KINDS.tv : undefined;
    const events = d.events.filter((e) => !own || own(e.kind));
    const wins = entriesFromWindows(d.windows, t.start, t.end);
    // Sleep is told by its own note; the event rows are what else happened.
    const evs = entriesFromEvents(events, t.start, t.end).filter((e) => e.kind !== "sleep" && !(e.kind === "steps" && sort !== "place"));
    const macTime = MAC_BLOCK_WINDOWS(sort);
    let entries = macTime ? [...wins, ...evs] : evs;
    // The phone may hold only the card's summary: its top things, moved as one with the card.
    if (!entries.length && mobile && t.card) entries = cardEntries(t);
    return { entries, macAlso: macTime ? [] : wins, detail: d, events, days: null, band: null };
  }
  if (isRange(t)) {
    const edges = dayEdges(t.start, t.end);
    const lists = await Promise.all(edges.slice(0, -1).map((a, i) => md.breakdown(a, edges[i + 1], t.filter) as Promise<PEntry[]>));
    return { entries: mergeEntries(lists), macAlso: [], detail: null, events: [], days: dayTotals(edges, lists), band: null };
  }
  // A category is the whole day's, as its tile counts it: the iPhone, the TV and calls too. Its
  // events come with the rows, from a light request (a whole day's block_detail read every
  // screen text and screenshot of the day: the 300-500 ms Ayadi saw, 9 Dec).
  const f = t.filter;
  const wholeCat = !!f.category && !f.project && !f.app && !f.domain;
  const [rows, dayEvents] = await Promise.all([md.breakdown(t.start, t.end, t.filter) as Promise<PEntry[]>, wholeCat ? md.panelEvents(t.start, t.end).catch(() => null) : Promise.resolve(null)]);
  let entries = rows;
  if (wholeCat) {
    // Screen Time by category repeats the iPhone's per-app time where that exists: one or the other.
    const perApp = dayEvents?.some((e) => e.kind === "phone.app");
    const evs = (dayEvents ?? []).filter((e) => !(perApp && e.kind === "phone.usage"));
    entries = [...entries, ...entriesFromEvents(evs, t.start, t.end).filter((e) => e.category === f.category && e.kind !== "sleep" && e.kind !== "steps")];
  }
  let band: Loaded["band"] = null;
  if (t.filter.category && view) band = view.day.ribbon.filter((s) => s.category === t.filter!.category && s.end > t.start && s.start < t.end).map((s) => ({ start: s.start, end: s.end, category: s.category }));
  else if (!mobile) {
    // The rows carry their windows' times (Mac since 1.1.2); an older Mac's rows don't, so ask for them.
    const withSpans = entries.filter((e) => (e.kind ?? "window") === "window" && e.spans?.length);
    if (withSpans.length) band = withSpans.filter((e) => matches(e, t)).flatMap((e) => e.spans!.map(([start, end]) => ({ start, end, category: e.category })));
    else {
      const d = await md.blockDetail(t.start, t.end).catch(() => null);
      if (d) band = entriesFromWindows(d.windows, t.start, t.end).filter((e) => matches(e, t)).flatMap((e) => (e.spans ?? []).map(([start, end]) => ({ start, end, category: e.category })));
    }
  }
  return { entries, macAlso: [], detail: null, events: [], days: null, band };
}

/** A card's top things as rows, when the phone has no windows for it: shown, not moved one by one. */
function cardEntries(t: PanelTarget): PEntry[] {
  return (t.card?.top ?? []).map((x, i) => ({
    key: `top:${i}:${x.label}`,
    label: x.label,
    app: x.app,
    bundle_id: x.bundle_id,
    domain: x.domain ?? null,
    title: x.label.includes(" · ") ? x.label.split(" · ").slice(1).join(" · ") : null,
    project_folder: null,
    account: null,
    category: x.category,
    project: x.project,
    source: "default",
    why: "",
    ms: x.ms,
    window_ids: [],
    first: t.start,
    last: t.end,
    kind: "window",
  }));
}
