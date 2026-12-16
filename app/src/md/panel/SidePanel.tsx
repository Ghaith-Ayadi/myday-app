/**
 * The side panel (SPEC.md, Option A): one panel for every entry point, on the Mac and in the
 * phone's sheet. A two-line header (what, when and one fact), then rows: a row is its label's
 * button, a chevron opens what is inside it, and everything else lives under the header's "···".
 */
import { YOUR_MAC } from "../../platform";
import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type MouseEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { api, inTauri } from "../../api";
import { md, type CategoryDef, type DayView, type ProjectInfo, type Shot } from "../api";
import { CardTitle } from "../CardTitle";
import { appName, humanRule, humanWhy } from "../human";
import { RulesWalkStep } from "../home/RulesWalk";
import { BottomSheet, Grab } from "../SheetUI";
import { Lightbox, useShots } from "../Shots";
import { hostOf } from "../sites.ts";
import { cleanTitle } from "../titles";
import { AppIcon, catColor, cardTitle, ProjectMark, SiteAvatar, useAppIcons, usePanelWheel } from "../ui";
import { AddTime, TvNudge } from "./AddTime";
import { AfterMove } from "./AfterMove";
import { LabelMenu, LabelPill, type MenuPick } from "./LabelMenu";
import { MoreMenu, moreItems, type MoreAction, type MoreItem } from "./MoreMenu";
import { RowIcon, Sections, type RowsCtx } from "./PanelRows";
import { ShotStrip } from "./PanelShots";
import { AwayRows, EstimatedNote, IphoneNote, MacAlso, PhoneNote, SleepNote, TvNote } from "./PanelSources";
import { RuleStep } from "./RuleStep";
import {
  catName,
  clockRange,
  dayOf,
  decider,
  dur,
  hhmm,
  isRange,
  partOf,
  biggestStretch,
  labelName,
  moverOf,
  peopleState,
  pillText,
  ruleScopes,
  sectionize,
  seedsByEntry,
  seedsByThing,
  sameLabel,
  selectTo,
  summarize,
  whenText,
  whyText,
  declaredWhy,
  bare,
  withMoved,
  type Grouping,
  type Label,
  type PanelTarget,
  type PartId,
  type PEntry,
  type Row,
  type Scope,
  type Seed,
  fullStop,
} from "./model";
import { usePanel, type Moved } from "./usePanel";
import "@fontsource/bricolage-grotesque/latin-600.css";
import "./panel.css";
import workArt from "../assets/cast/work.svg";
import playArt from "../assets/cast/play.svg";
import peopleArt from "../assets/cast/people.svg";
import sleepArt from "../assets/cast/sleep.svg";

const CAST: Record<string, string> = { work: workArt, play: playArt, people: peopleArt, sleep: sleepArt };
const reduceMotion = () => typeof window !== "undefined" && !!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

export type { PanelTarget };

type Menu = { key: string; el: HTMLElement; entries: PEntry[]; seedKey: string; mode: "move" | "rule" };

/** Where a row's time was seen, for "Calendar and Calls" or "3 devices". */
const DEVICE: Record<string, string> = { window: "This Mac", iphone: "iPhone", tv: "TV", call: "Calls", calendar: "Calendar", place: "Places", workout: "Apple Health", steps: "Apple Health", mic: "This Mac" };

const HOW: Record<string, Grouping> = { block: "devices", category: "projects", project: "devices", app: "devices", site: "devices" };

type Props = Parameters<typeof Panel>[0];

/** The side panel. A new target is a new panel: nothing typed, moved or selected carries over. */
export function SidePanel(props: Props) {
  const t = props.target;
  return <Panel key={`${t.start}:${t.end}:${JSON.stringify(t.filter ?? null)}:${t.add ? 1 : 0}`} {...props} />;
}

function Panel({
  target,
  view = null,
  cats,
  projects,
  onClose: onCloseNow,
  onChanged,
  mobile = false,
  closing = false,
  onSent,
}: {
  target: PanelTarget;
  view?: DayView | null;
  cats: CategoryDef[];
  projects: ProjectInfo[];
  onClose: () => void;
  onChanged: () => void;
  mobile?: boolean;
  closing?: boolean;
  /** The phone: a change went to the Mac (the home marks the card as waiting for it). */
  onSent?: () => void;
}) {
  // The Mac panel slides out before it goes: `leaving` plays the exit, then the page drops it.
  const [leaving, setLeaving] = useState(false);
  const onClose = useCallback(() => {
    if (mobile) return onCloseNow();
    setLeaving(true);
    window.setTimeout(onCloseNow, reduceMotion() ? 120 : 220);
  }, [mobile, onCloseNow]);
  const p = usePanel(target, { view, mobile, onChanged, onSent });
  const { kind, sort, data } = p;
  const day = view?.day ?? null;
  const dayStart = day && target.start >= day.start && target.start < day.end ? day.start : dayOf(target.start).start;
  const dayEnd = day && target.start >= day.start && target.start < day.end ? day.end : dayOf(target.start).end;
  const manyDays = isRange(target);
  const [sel, setSel] = useState<Set<string>>(new Set());
  const [anchor, setAnchor] = useState<string | null>(null);
  const [menu, setMenu] = useState<Menu | null>(null);
  const [more, setMore] = useState<HTMLElement | null>(null);
  const [confirm, setConfirm] = useState<MoreItem | null>(null);
  const [adding, setAdding] = useState(!!target.add);
  const [ruleFor, setRuleFor] = useState<{ key: string; entries: PEntry[] } | null>(null);
  const [autoStep, setAutoStep] = useState<number | null>(null);
  const [lb, setLb] = useState<{ list: Shot[]; i: number } | null>(null);
  const order = useRef(new Map<string, number>());
  const closeMenu = useCallback(() => setMenu(null), []);
  const closeMore = useCallback(() => setMore(null), []);

  // A new target from outside starts over.
  useEffect(() => {
    order.current = new Map();
    setSel(new Set());
    setAdding(!!target.add);
    setRuleFor(null);
  }, [target.start, target.end, JSON.stringify(target.filter ?? null), target.add]);

  const { shots, drop } = useShots(target.start, target.end, !mobile && sort !== "sleep");

  /* ---------- rows ---------- */
  const all = data?.entries ?? [];
  const shown = all;
  // A whole day (not a block, not a week) reads in chapters: Morning, Afternoon, Evening, Late.
  const chapters = kind !== "block" && !manyDays;
  // Two browser profiles or more: a row whose time is all one says so in its sub-line.
  const manyAccounts = useMemo(() => new Set(all.map((e) => e.account).filter(Boolean)).size >= 2, [all]);
  const movedNow = useMemo(() => p.moved.flatMap((m) => m.now), [p.moved]);
  // Fresh rows without the time moved this session (that time shows in its moved rows).
  const fresh = useMemo(() => withMoved(shown, movedNow).filter((e) => !movedNow.includes(e)), [shown, movedNow]);
  const { sections, movedBySeed } = useMemo(() => {
    const profile = (es: PEntry[]) => {
      const a = new Set(es.map((e) => e.account));
      return manyAccounts && a.size === 1 && [...a][0] ? ` · ${[...a][0]} profile` : "";
    };
    const thingSub = (es: PEntry[]) => {
      const via = [...new Set(es.filter((e) => e.domain).map((e) => e.app))];
      if (es.length === 1) return whenText(es[0], manyDays) + profile(es);
      return (via.length && via.length < es.length ? `${es.length} pages · in ${via.join(", ")}` : `${es.length} ${es.some((e) => e.domain) ? "pages" : "windows"}`) + profile(es);
    };
    const byThing = (es: PEntry[]): Seed[] =>
      kind === "app" || kind === "site"
        ? seedsByEntry(es, (e) => ((e.kind ?? "window") === "window" ? cleanTitle(e) : e.label), (e) => [e.project_folder && kind === "app" ? e.project_folder.replace(/^\/Users\/[^/]+/, "~") : null, whenText(e, manyDays)].filter(Boolean).join(" · "))
        : seedsByThing(es, thingSub);
    // A whole day reads in chapters: each thing is seeded inside its part of the day.
    const seedsOf = (es: PEntry[]): Seed[] => {
      if (!chapters) return byThing(es);
      const by = new Map<PartId, PEntry[]>();
      for (const e of es) by.set(partOf(e), [...(by.get(partOf(e)) ?? []), e]);
      return [...by].flatMap(([part, list]) => byThing(list).map((x) => ({ ...x, key: `${part}\u001f${x.key}`, part })));
    };
    const seeds = seedsOf(fresh);
    const movedBySeed = new Map<string, Moved>();
    for (const m of p.moved) {
      const s = seedsOf(m.now)[0];
      if (!s) continue;
      const clash = seeds.some((x) => x.key === m.seedKey);
      const key = clash ? `${m.seedKey}#moved${m.id}` : m.seedKey;
      if (clash && order.current.has(m.seedKey) && !order.current.has(key)) order.current.set(key, order.current.get(m.seedKey)! + 0.5);
      movedBySeed.set(key, m);
      seeds.push({ ...s, key, entries: m.now, group: m.from });
    }
    // A category with projects groups by project; one without (Play, Other) by device.
    const how: Grouping = chapters ? "parts" : kind === "category" && !fresh.some((e) => e.project) ? "devices" : HOW[kind];
    return { sections: sectionize(seeds, how, undefined, order.current), movedBySeed };
  }, [fresh, p.moved, kind, manyDays, manyAccounts, chapters]);
  // Every row on screen, parts and entries included, for selection.
  const rowIndex = useMemo(() => {
    const m = new Map<string, PEntry[]>();
    const add = (r: Row) => {
      m.set(r.key, r.entries);
      r.parts?.forEach(add);
      if (!r.parts && r.entries.length > 1) r.entries.forEach((e) => m.set(e.key, [e]));
    };
    sections.forEach((s) => s.rows.forEach(add));
    return m;
  }, [sections]);
  const order1 = useMemo(() => [...rowIndex.keys()], [rowIndex]);
  const chosen = useMemo(() => [...new Set([...sel].flatMap((k) => rowIndex.get(k) ?? []))].filter((e) => moverOf(e, mobile)), [sel, rowIndex, mobile]);
  useEffect(() => setSel((s) => (s.size && [...s].some((k) => !rowIndex.has(k)) ? new Set([...s].filter((k) => rowIndex.has(k))) : s)), [rowIndex]);

  const onSelect = (row: Row, ev: MouseEvent | { shiftKey: boolean; metaKey: boolean }) => {
    if (ev.shiftKey) window.getSelection()?.removeAllRanges();
    setSel((s) => selectTo(s, order1, row.key, anchor, ev.shiftKey));
    setAnchor(row.key);
  };

  /* ---------- the header ---------- */
  const macEntries = shown.filter((e) => (e.kind ?? "window") === "window");
  const sum = summarize(shown.length ? shown : (data?.macAlso ?? []));
  const movable = shown.filter((e) => moverOf(e, mobile));
  const cardLabel: Label | null = target.card?.category ? { category: target.card.category, project: target.card.project } : null;
  const headLabel: Label | null = kind === "block" ? (sort === "mac" ? (sum.top ?? cardLabel) : null) : null;
  const unsorted = shown.filter((e) => e.category === "unsorted");
  // The header's total is the number on the tile that opened the panel: Home counts each stretch
  // of the day once. The rows count each device's own time, so they can add up to more.
  const perDevice = shown.reduce((a, e) => a + e.ms, 0);
  const tileMs = (() => {
    if (manyDays || !day || target.start !== day.start) return null;
    if (kind === "category") return day.totals.find((t) => t.key === target.filter!.category)?.ms ?? null;
    if (kind === "project") return day.projects.find((t) => t.name === target.filter!.project)?.ms ?? null;
    return null;
  })();
  const total = kind === "block" ? target.end - target.start : (tileMs ?? perDevice);
  const empty = !!data && !shown.length && !(data.macAlso.length && sort !== "mac");

  const title: ReactNode = (() => {
    if (target.card) return <CardTitle card={target.card} big tapToEdit={mobile} onSaved={onChanged} />;
    if (target.title) return target.filter?.app && target.title.includes(".") ? appName(target.title) : target.title;
    if (sort === "sleep") return "Sleep";
    if (sort === "away" || (kind === "block" && empty)) return shown.length ? `Away from ${YOUR_MAC}` : "Away from screens";
    const top = seedsByThing(shown).sort((a, b) => b.entries.reduce((x, e) => x + e.ms, 0) - a.entries.reduce((x, e) => x + e.ms, 0))[0];
    return top?.name ?? "Your time";
  })();
  const titleText = typeof title === "string" ? title : target.card ? cardTitle(target.card) : "Details";
  const editProject = !mobile && inTauri && kind === "project" && target.filter?.project !== "No project" ? target.filter!.project! : null;
  const projInfo = projects.find((x) => x.name === target.filter?.project);
  const icons = useAppIcons([...shown, ...(data?.macAlso ?? [])].map((e) => e.bundle_id).concat(target.filter?.app ? [target.filter.app] : []));
  const mark: ReactNode =
    kind === "project" ? (
      <ProjectMark name={target.filter!.project!} info={projInfo} size={40} />
    ) : kind === "site" ? (
      <SiteAvatar domain={target.filter!.domain!} size={40} />
    ) : kind === "app" ? (
      <AppIcon bundle={target.filter!.app!} name={titleText} icons={icons} size={40} />
    ) : (
      <span className="sp-swatch" style={{ background: target.color ?? catColor(kind === "category" ? target.filter!.category! : sort === "sleep" ? "sleep" : sort === "away" || (kind === "block" && empty) ? "untracked" : (headLabel ?? target.seg ?? { category: "other" }).category, cats) }} />
    );

  /* ---------- moves, rules ---------- */
  const scopesOf = (es: PEntry[]) => ruleScopes(es, { appName, title: cleanTitle });
  const subjectOf = (es: PEntry[]) => {
    const s = scopesOf(es)[0];
    if (s) return s.subject;
    const d = es.find((e) => e.domain)?.domain;
    return d ? hostOf(d) : (es[0]?.app ?? "this");
  };
  const ppl = kind === "block" && day && data?.detail ? peopleState(data.detail.added, day.lanes, target.start, target.end) : null;
  const togglePeople = async () => {
    if (!ppl) return;
    try {
      if (ppl.ids.length && !mobile) for (const id of ppl.ids) await md.removeOverride(id);
      else if (!ppl.on) await md.addBlock({ start: target.start, end: target.end, category: "people", project: null, note: "From the side panel" });
      p.setNotice({ text: ppl.ids.length ? "People taken off this time." : "People added on top of this time." });
      p.refresh();
    } catch (e) {
      p.setFailure({ text: `That did not save: ${String(e)} Nothing changed.`, retry: togglePeople });
    }
    setMenu(null);
  };

  const openMenu = (key: string, el: HTMLElement, entries: PEntry[], seedKey: string, mode: Menu["mode"] = "move") => setMenu((m) => (m?.key === key ? null : { key, el, entries, seedKey, mode }));
  const onPick = ({ label, always }: MenuPick) => {
    if (!menu) return;
    if (menu.mode === "rule") {
      const sc = scopesOf(menu.entries);
      if (sc.length === 1) void p.ruleOnly(sc[0].when, label).then(() => p.setNotice({ text: `Rule saved: ${sc[0].subject} is always ${labelName(label, cats)}.` }));
      else if (sc.length > 1) setRuleFor({ key: menu.seedKey, entries: menu.entries });
      return;
    }
    if (!menu.entries.length && target.card) {
      void p.moveCard(label);
      return;
    }
    const m = p.move(menu.entries, label, menu.seedKey);
    setSel(new Set());
    if (!m || !always) return;
    const sc = scopesOf(menu.entries);
    if (mobile || sc.length === 1) void p.makeRule(m, mobile ? null : sc[0].when, mobile ? subjectOf(menu.entries) : sc[0].subject);
    else if (sc.length > 1) setAutoStep(m.id);
  };
  const menuWhy = (es: PEntry[]) => {
    const d = decider(es);
    const top = summarize(es).top;
    return d && top ? `Counted as ${whyText(d, labelName(top, cats), humanWhy)}` : null;
  };

  const after = (row: Row): ReactNode => {
    const m = movedBySeed.get(row.key);
    if (ruleFor?.key === row.key) {
      const top = summarize(row.entries).top ?? { category: "other", project: null };
      return (
        <RuleStep
          scopes={scopesOf(row.entries)}
          labelText={labelName(top, cats)}
          onCancel={() => setRuleFor(null)}
          onSave={(s: Scope) => {
            setRuleFor(null);
            void p.ruleOnly(s.when, top).then(() => p.setNotice({ text: `Rule saved: ${s.subject} is always ${labelName(top, cats)}.` }));
          }}
        />
      );
    }
    if (!m) return null;
    return (
      <AfterMove
        key={`${m.id}:${autoStep === m.id}`}
        m={m}
        labelText={labelName(m.to, cats)}
        scopes={scopesOf(m.was)}
        subject={subjectOf(m.was)}
        mobile={mobile}
        startStep={autoStep === m.id}
        onRule={(s, subject) => void p.makeRule(m, s?.when ?? null, subject)}
        onOnce={() => p.justOnce(m)}
        onUndo={() => void p.undo(m)}
      />
    );
  };

  const ctx: RowsCtx = {
    cats,
    projects,
    icons,
    mobile,
    dayEnd,
    manyDays,
    shots: mobile ? null : shots,
    panelLabel:
      kind === "category"
        ? { category: target.filter!.category!, project: null }
        : kind === "project" && target.filter?.project !== "No project"
          ? { category: "work", project: target.filter!.project! }
          : kind === "block" && headLabel && !sum.mixed
            ? headLabel
            : null,
    warnAgainst: kind === "block" && sum.mixed ? sum.top : null,
    selected: sel,
    onSelect,
    menuFor: menu?.key ?? null,
    openMenu: (key, el, entries, seedKey) => openMenu(key, el, entries, seedKey),
    movedOf: (row) => movedBySeed.get(row.key) ?? null,
    after,
    onRuleFor: (row) => {
      const sc = scopesOf(row.entries);
      const top = summarize(row.entries).top;
      if (!top) return;
      if (sc.length === 1) void p.ruleOnly(sc[0].when, top).then(() => p.setNotice({ text: `Rule saved: ${sc[0].subject} is always ${labelName(top, cats)}.` }));
      else setRuleFor({ key: row.key, entries: row.entries });
    },
    openShots: (list, i) => setLb({ list, i }),
  };

  /* ---------- keys ---------- */
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA") && (t as HTMLInputElement).type !== "checkbox") return;
      // Cmd+Z puts back the last move made in this panel.
      if (e.key.toLowerCase() === "z" && (e.metaKey || e.ctrlKey) && !e.shiftKey) {
        const last = p.moved.filter((m) => !m.saving).at(-1);
        if (!last) return;
        e.preventDefault();
        void p.undo(last);
        return;
      }
      if (e.key !== "Escape") return;
      if (confirm) setConfirm(null);
      else if (ruleFor) setRuleFor(null);
      else if (sel.size) setSel(new Set());
      else onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose, confirm, sel.size, ruleFor, p.moved, p.undo]);

  /* ---------- pieces ---------- */
  const rangeLabel = target.rangeLabel ?? (manyDays ? "this range" : kind === "block" ? clockRange(target.start, target.end, dayEnd) : "this day");
  const range = { start: target.start, end: target.end, label: rangeLabel };
  const panelItems = moreItems(sel.size ? chosen : shown, range, mobile);
  const blockDay = kind === "block" && !manyDays;
  const moreActions: MoreAction[] = [
    ...(blockDay && !adding && !empty && sort !== "sleep" ? [{ label: "Add time here", run: () => setAdding(true) }] : []),
    ...(movable.length ? [{ label: sel.size === rowIndex.size ? "Clear selection" : "Select all", run: () => setSel(sel.size === rowIndex.size ? new Set() : new Set([...rowIndex.keys()].filter((k) => (rowIndex.get(k) ?? []).some((e) => moverOf(e, mobile))))) }] : []),
  ];
  const appDefault = (kind === "app" || kind === "site") && !manyDays ? shown.find((e) => e.source === "catalog" || e.source === "default") : null;
  const syncedAt = view?.sources?.find((s) => s.kind === "phone")?.at ?? null;
  const est = macEntries.some((e) => e.estimated);
  const lbHead = (shot: Shot) => {
    const e = shown.find((x) => shot.window_id != null && x.window_ids.includes(shot.window_id));
    if (!e) return null;
    const m = p.moved.find((x) => x.now.some((y) => y.key === e.key));
    const l = m ? m.to : { category: e.category, project: e.project };
    return (
      <div className="sp-lb">
        <RowIcon icon={{ domain: e.domain, bundle: e.bundle_id, name: e.app, kind: "window" }} icons={icons} size={22} />
        <span className="sp-title">{cleanTitle(e)}</span>
        <span className="sp-num">{hhmm(shot.at)}</span>
        <LabelPill label={l} cats={cats} text={pillText(l, cats)} open={menu?.key === `shot:${e.key}`} onOpen={(el) => openMenu(`shot:${e.key}`, el, [e], seedsByThing([e])[0]?.key ?? e.key)} />
      </div>
    );
  };

  /* ---------- the header: what, its total; when, and one fact ---------- */
  const cap = (t: string) => t.charAt(0).toUpperCase() + t.slice(1);
  const when = kind === "block" && !manyDays ? clockRange(target.start, target.end, dayEnd) : cap(rangeLabel);
  const canMoveAll = !!headLabel && (movable.length > 0 || (mobile && !!target.card?.window_ids.length));
  const fact: ReactNode = (() => {
    if (!data) return null;
    if (sort === "away" || (kind === "block" && empty && sort === "mac")) {
      // Away from the Mac, but the phone or the calendar saw something: say where.
      const seen = [...new Set(shown.map((e) => DEVICE[e.kind ?? "window"] ?? "Other"))];
      return seen.length ? `Seen on ${seen.join(" and ")}` : "Screen-free time";
    }
    if (sort === "sleep") return (p.seg ?? (target.card ? { estimated: true } : null))?.estimated ? "Estimated" : "Apple Health";
    if (sort === "tv") return "On the TV";
    if (kind === "category" && target.filter?.category === "sleep" && day) {
      const nights = day.ribbon.filter((x) => x.category === "sleep");
      if (!nights.length) return "Nothing recorded";
      const est = nights.filter((x) => x.estimated).length;
      return est === nights.length ? "Estimated" : est ? "Apple Health and estimated" : "Apple Health";
    }
    if (sort === "place") return null;
    if (!shown.length) return "Nothing recorded";
    if (kind === "block") {
      const top = sum.top ?? cardLabel;
      if (!top) return null;
      const unsortedNames = new Set(unsorted.map((e) => seedsByThing([e])[0]?.name)).size;
      const rest = shown.filter((e) => !sameLabel(e, top)).reduce((a, e) => a + e.ms, 0);
      const text = top.category === "unsorted" ? `${unsortedNames} to sort` : sum.mixed && rest >= 60_000 ? `${labelName(top, cats)}, ${dur(rest)} looks different` : labelName(top, cats);
      if (!canMoveAll) return text;
      return (
        <button className="sp-fact" aria-haspopup="dialog" aria-expanded={menu?.key === "head"} title="Change all of it" onClick={(e) => openMenu("head", e.currentTarget, movable, "head")}>
          {text}
          <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
            <path d="m6 9 6 6 6-6" />
          </svg>
        </button>
      );
    }
    const devices = [...new Set(shown.map((e) => DEVICE[e.kind ?? "window"] ?? "Other"))];
    const across = tileMs != null && Math.abs(perDevice - tileMs) >= 60_000 ? `, ${dur(perDevice)} in all` : "";
    if (kind === "category") {
      if (fresh.some((e) => e.project) || p.moved.some((m) => m.to.project)) {
        const n = new Set(shown.map((e) => e.project ?? "")).size;
        return `${n} ${n === 1 ? "project" : "projects"}${across}`;
      }
      return (devices.length <= 2 ? devices.join(" and ") : `${devices.length} devices`) + across;
    }
    if (kind === "project") {
      const n = seedsByThing(shown).length;
      const cat = sum.top ? catName(sum.top.category, cats) : null;
      return [cat, `${n} ${shown.some((e) => e.domain) ? (n === 1 ? "app or site" : "apps and sites") : n === 1 ? "app" : "apps"}`].filter(Boolean).join(" · ") + across;
    }
    // An app or a site: how its time split, or its one label.
    const split = [...shown.reduce((m, e) => m.set(`${e.category}|${e.project ?? ""}`, { l: { category: e.category, project: e.project }, ms: (m.get(`${e.category}|${e.project ?? ""}`)?.ms ?? 0) + e.ms }), new Map<string, { l: Label; ms: number }>()).values()].sort((x, y) => y.ms - x.ms);
    return split.length === 1 ? labelName(split[0].l, cats) : split.slice(0, 2).map((x) => `${pillText(x.l, cats)} ${dur(x.ms)}`).join(" · ");
  })();
  const hasMore = moreActions.length > 0 || panelItems.length > 0;

  // The header's tint: the category's colour (a project's own), faint over the panel.
  const tintOf = (): string => {
    if (kind === "project") return projInfo?.color ?? catColor("work", cats);
    if (kind === "category") return target.color ?? catColor(target.filter!.category!, cats);
    if (kind === "block") return catColor(sort === "sleep" ? "sleep" : sort === "away" || empty ? "untracked" : (headLabel ?? target.seg ?? { category: "other" }).category, cats);
    return catColor(sum.top?.category ?? "other", cats);
  };
  // The cast: Work, Play, People and Sleep have a character (the same art as the iPhone's), in the
  // logo's spot at the logo's size; Other and Unsorted get their colour's dot on a tile there.
  const castCat = kind === "category" ? target.filter!.category! : kind === "block" && sort === "sleep" ? "sleep" : null;
  const cast = castCat ? CAST[castCat] : undefined;
  const bigMark = kind === "project" || kind === "site" || kind === "app" || kind === "category" || !!cast;
  const headMark: ReactNode = cast ? (
    <img className="sp-cast" src={cast} alt="" width={40} height={40} />
  ) : kind === "category" ? (
    <span className="sp-dottile" style={{ ["--c" as string]: tintOf() }}>
      <span className="sp-dot" />
    </span>
  ) : (
    mark
  );
  const CAPTION: Record<string, string> = { people: "with people", unsorted: "to sort", other: "of other things", untracked: "away from screens" };
  const caption = kind === "category" && data ? (CAPTION[target.filter!.category!] ?? `of ${catName(target.filter!.category!, cats).toLowerCase()}`) : null;

  const head = (
    <div className="sp-head" data-sheet-drag>
      <div className="sp-h1">
        {editProject ? (
          <button className="sp-edit" title="Rename it or change its logo in Settings" onClick={() => void api.openSettings(editProject)}>
            <span className={`sp-mark${bigMark ? " big" : ""}`}>{headMark}</span>
            <h2 className="sp-title">{title}</h2>
          </button>
        ) : (
          <>
            <span className={`sp-mark${bigMark ? " big" : ""}`}>{headMark}</span>
            <h2 className="sp-title">{title}</h2>
          </>
        )}
        {hasMore && (
          <button className="sp-icon" aria-label="More" title="More" aria-haspopup="menu" aria-expanded={!!more} onClick={(e) => setMore(more ? null : e.currentTarget)}>
            <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
              <circle cx="5" cy="12" r="1.7" />
              <circle cx="12" cy="12" r="1.7" />
              <circle cx="19" cy="12" r="1.7" />
            </svg>
          </button>
        )}
        {!mobile && (
          <button className="sp-icon" aria-label="Close" onClick={onClose}>
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" aria-hidden="true">
              <path d="M6 6l12 12M18 6 6 18" />
            </svg>
          </button>
        )}
      </div>
      <div className="sp-bigrow">
        <div className="sp-bigcol">
          <div className="sp-big">
            <span className="sp-total">{data || kind === "block" ? dur(total) : "\u00a0"}</span>
            {caption && <span className="sp-cap">{caption}</span>}
          </div>
          <p className="sp-h2" aria-live="polite">
            <span className="sp-when">{when}</span>
            {fact && (
              <>
                <span aria-hidden="true"> · </span>
                {fact}
              </>
            )}
          </p>
        </div>
      </div>
      {kind === "block" && sort === "mac" && <Strip entries={shown} start={target.start} end={target.end} cats={cats} projects={projects} />}
      {data?.band && data.band.length > 0 && <Band band={data.band} start={dayStart} end={dayEnd} color={tintOf()} />}
      {data?.days && <Days days={data.days} color={target.color ?? catColor(target.filter?.category ?? sum.top?.category ?? "other", cats)} />}
    </div>
  );

  const body = (
    <div className="sp-scroll m-bd-scroll">
      {p.error && (
        <div className="sp-err" role="alert">
          <p>MyDay could not load this: {fullStop(p.error)}</p>
          <div className="sp-acts">
            <button className="sp-btn" onClick={p.retry}>
              Try again
            </button>
          </div>
        </div>
      )}
      {!data && !p.error && <Skeleton />}
      {data && (
        <>
          {!mobile && <RulesWalkStep moved={p.moved.length > 0} ruleMade={p.moved.some((m) => !!m.rule)} />}
          {p.failure && (
            <div className="sp-err" role="alert">
              <p>{p.failure.text}</p>
              <div className="sp-acts">
                <button className="sp-btn" onClick={p.failure.retry}>
                  Try again
                </button>
                <button className="sp-btn ghost" onClick={() => p.setFailure(null)}>
                  Dismiss
                </button>
              </div>
            </div>
          )}
          {p.notice && (
            <p className="sp-ok sp-sec" role="status">
              {p.notice.text}
            </p>
          )}
          {mobile && <PhoneNote />}
          {est && <EstimatedNote />}
          {sort === "sleep" && (
            <SleepNote
              start={target.start}
              end={target.end}
              seg={p.seg ?? (target.card ? { estimated: true } : null)}
              events={data.detail?.events ?? []}
              added={data.detail?.added}
              phone={!!day?.lanes.some((l) => l.id === "iphone" && l.segments.length)}
              dayStart={dayStart}
              dayEnd={dayEnd}
              mobile={mobile}
              onChanged={(what) => {
                p.setNotice({ text: what });
                p.refresh();
              }}
            />
          )}
          {sort === "tv" && <TvNote />}
          {shown.some((e) => e.kind === "iphone") && sort !== "tv" && <IphoneNote syncedAt={syncedAt} />}
          {!mobile && shots && shots.length > 0 && kind === "block" && sort === "mac" && <ShotStrip shots={shots} onOpen={(i) => setLb({ list: shots, i })} />}
          <Sections sections={sections} ctx={ctx} />
          {sort !== "mac" && data.macAlso.length > 0 && <MacAlso entries={data.macAlso} />}
          {data.detail && (sort === "away" || (kind === "block" && !macEntries.length && sort === "mac")) && <AwayRows away={data.detail.away ?? []} dayEnd={dayEnd} />}
          {kind === "project" && !mobile && <ProjectRules project={target.filter!.project!} />}
          {appDefault && (
            <div className="sp-note">
              <div>
                <p>
                  {kind === "site" ? hostOf(target.filter!.domain!) : titleText} is <b>{labelName({ category: appDefault.category, project: appDefault.project }, cats)}</b> by default
                  {appDefault.source === "catalog" ? (declaredWhy(appDefault.why) ? `, because ${bare(appDefault.why ?? "").split("; ")[0]}` : ", from MyDay's list of apps and sites") : ""}.
                </p>
                <div className="sp-acts">
                  <button
                    className="sp-btn"
                    aria-expanded={menu?.key === "default"}
                    onClick={(e) => openMenu("default", e.currentTarget, kind === "site" ? shown.filter((x) => x.domain) : shown.filter((x) => !x.domain), "default", "rule")}
                  >
                    Change for all of {kind === "site" ? hostOf(target.filter!.domain!) : titleText}
                  </button>
                </div>
              </div>
            </div>
          )}
          {blockDay && (adding || empty) && sort !== "sleep" && (
            <AddTime
              cats={cats}
              projects={projects}
              start={target.start}
              end={target.end}
              dayStart={dayStart}
              dayEnd={dayEnd}
              onCancel={empty ? undefined : () => setAdding(false)}
              onDone={(what) => {
                setAdding(false);
                p.setNotice({ text: what });
                p.refresh();
              }}
            />
          )}
          {blockDay && empty && sort !== "sleep" && !mobile && <TvNudge />}
        </>
      )}
    </div>
  );

  const foot = (
    <>
      {confirm && (
        <div className="sp-confirm" role="alertdialog" aria-label="Confirm">
          <p>{confirm.confirm}</p>
          <div className="sp-acts">
            <button className="sp-btn ghost" onClick={() => setConfirm(null)}>
              Cancel
            </button>
            <button
              className="sp-btn danger"
              autoFocus
              onClick={() => {
                const it = confirm;
                setConfirm(null);
                setSel(new Set());
                void p.destroy(it.done, it.run);
              }}
            >
              {confirm.key.startsWith("never") ? "Never record" : "Delete"}
            </button>
          </div>
        </div>
      )}
      {sel.size > 0 && !confirm && (
        <div className="sp-selbar" role="region" aria-label="Selection">
          <span className="sp-body">
            <b>{sel.size}</b> selected · <span className="sp-num">{dur(chosen.reduce((a, e) => a + e.ms, 0))}</span>
          </span>
          <button className="sp-btn" aria-haspopup="dialog" aria-expanded={menu?.key === "sel"} disabled={!chosen.length} onClick={(e) => openMenu("sel", e.currentTarget, chosen, "sel")}>
            Move to ▾
          </button>
          <button className="sp-btn ghost" onClick={() => setSel(new Set())}>
            Clear
          </button>
        </div>
      )}
    </>
  );

  const overlays = (
    <>
      {menu && (
        <LabelMenu
          anchor={menu.el}
          current={menu.key === "head" ? headLabel : summarize(menu.entries).top}
          cats={cats}
          projects={projects}
          ruleSubject={menu.mode === "move" && (mobile || scopesOf(menu.entries).length) ? subjectOf(menu.entries) : null}
          people={menu.key === "head" && ppl ? { on: ppl.on, locked: ppl.on && !ppl.ids.length ? "from a call or the calendar" : mobile && ppl.ids.length ? "take it off on your Mac" : undefined, onToggle: togglePeople } : null}
          why={menuWhy(menu.entries)}
          undo={(() => {
            const m = menu.key.startsWith("row:") ? movedBySeed.get(menu.seedKey) : null;
            return m && !m.saving ? { from: labelName(m.from, cats), run: () => void p.undo(m) } : null;
          })()}
          onPick={onPick}
          onClose={closeMenu}
        />
      )}
      {more && <MoreMenu anchor={more} items={panelItems} actions={moreActions} onPick={setConfirm} onClose={closeMore} />}
      {lb && (
        <Lightbox
          shots={lb.list}
          index={lb.i}
          head={lbHead}
          onClose={() => setLb(null)}
          onDeleted={(path) => {
            drop(path);
            setLb((l) => (l ? { ...l, list: l.list.filter((x) => x.path !== path) } : l));
          }}
        />
      )}
    </>
  );

  const cls = `sp ${mobile ? "phone" : "mac"} ${sel.size ? "selecting" : ""}`;
  const tintStyle = { ["--sp-tint" as string]: tintOf() } as CSSProperties;
  if (mobile)
    return (
      <BottomSheet closing={closing} onClose={onClose} label={titleText} className="m-sheet-plain">
        <Grab />
        <div className={cls} style={tintStyle}>
          {head}
          {body}
          {foot}
        </div>
        {overlays}
      </BottomSheet>
    );
  return <MacShell cls={`${cls}${leaving ? " leaving" : ""}`} leaving={leaving} style={tintStyle} label={titleText} onClose={onClose} head={head} body={body} foot={foot} overlays={overlays} />;
}

/** The Mac panel, in <body> so it sits on the app's own tokens whatever page opened it. */
function MacShell({ cls, leaving, style, label, onClose, head, body, foot, overlays }: { cls: string; leaving: boolean; style: CSSProperties; label: string; onClose: () => void; head: ReactNode; body: ReactNode; foot: ReactNode; overlays: ReactNode }) {
  usePanelWheel();
  const ref = useRef<HTMLElement>(null);
  useEffect(() => {
    const was = document.activeElement as HTMLElement | null;
    ref.current?.focus();
    return () => was?.focus?.();
  }, []);
  return createPortal(
    <>
      <div className={`sp-scrim m-scrim${leaving ? " leaving" : ""}`} onClick={onClose} />
      <aside ref={ref} className={`${cls} m-panel`} style={style} role="dialog" aria-modal="true" aria-label={label} tabIndex={-1}>
        {head}
        {body}
        {foot}
      </aside>
      {overlays}
    </>,
    document.body,
  );
}

function Skeleton() {
  return (
    <div aria-busy="true" aria-label="Loading">
      {[0, 1, 2, 3].map((i) => (
        <div className="sp-skel" key={i}>
          <i />
          <i style={{ width: `${70 - i * 12}%` }} />
          <i />
          <i />
        </div>
      ))}
    </div>
  );
}

/** A block drawn to scale: each label's runs, in order. */
function Strip({ entries, start, end, cats, projects }: { entries: PEntry[]; start: number; end: number; cats: CategoryDef[]; projects: ProjectInfo[] }) {
  // A project's own colour where it has one, so two projects of one category still tell apart.
  // Work with no project is a paler Work.
  const color = (e: PEntry) =>
    (e.project && projects.find((x) => x.name === e.project)?.color) || (e.category === "work" && !e.project ? `color-mix(in srgb, ${catColor("work", cats)} 45%, var(--sunk))` : catColor(e.category, cats));
  const runs = entries.flatMap((e) => (e.spans ?? []).map(([a, b]) => ({ a, b, c: color(e), k: `${e.category}|${e.project ?? ""}`, n: e.label }))).sort((x, y) => x.a - y.a);
  if (runs.length < 2 || new Set(runs.map((r) => r.k)).size < 2) return null;
  const len = Math.max(1, end - start);
  return (
    <div className="sp-strip" role="img" aria-label="This time, to scale">
      {runs.map((r, i) => (
        <i key={i} title={`${r.n} · ${clockRange(r.a, r.b)}`} style={{ flex: `${Math.max(0.3, ((r.b - r.a) / len) * 100)} 0 0`, background: r.c }} />
      ))}
    </div>
  );
}

/** The day as 24 hours, with when this time happened, in words, and a tag on its biggest stretch. */
function Band({ band, start, end, color }: { band: { start: number; end: number; category: string }[]; start: number; end: number; color: string }) {
  const len = end - start;
  const at = (t: number) => ((t - start) / len) * 100;
  const big = biggestStretch(band);
  const mid = big ? at((big.start + big.end) / 2) : 0;
  return (
    <div className="sp-bandbox">
      {/* The tag has its own line above the band, so it never sits on the words above. */}
      {big && (
        <div className="sp-tagrow" aria-hidden="true">
          <span className="sp-tag" style={mid > 60 ? { right: `${Math.max(0, 100 - at(big.end))}%`, background: color } : { left: `${Math.max(0, at(big.start))}%`, background: color }}>
            {big.words}
          </span>
        </div>
      )}
      <div className="sp-band" role="img" aria-label={big ? `When in the day: ${big.words}` : "When in the day"}>
        {band.map((s, i) => (
          <i key={i} style={{ left: `${at(s.start)}%`, width: `${((s.end - s.start) / len) * 100}%`, background: color }} />
        ))}
      </div>
      <div className="sp-ticks" aria-hidden="true">
        <span>night</span>
        <span>morning</span>
        <span>afternoon</span>
        <span>evening</span>
      </div>
    </div>
  );
}

/** A range as day bars, each its real total. */
function Days({ days, color }: { days: { start: number; end: number; ms: number }[]; color: string }) {
  const max = Math.max(1, ...days.map((d) => d.ms));
  return (
    <div className="sp-days" role="img" aria-label="Each day">
      {days.map((d) => (
        <div className="sp-day" key={d.start} title={`${new Date(d.start).toLocaleDateString("en-GB", { weekday: "long" })}: ${dur(d.ms)}`}>
          <i style={{ height: `${Math.max(2, (d.ms / max) * 34)}px`, background: color, opacity: d.ms ? 1 : 0.25 }} />
          <span className="sp-lab">{new Date(d.start).toLocaleDateString("en-GB", { weekday: "narrow" })}</span>
        </div>
      ))}
    </div>
  );
}

/** "Rules that send time here", for a project. */
function ProjectRules({ project }: { project: string }) {
  const [rules, setRules] = useState<{ id: string; text: string }[] | null>(null);
  useEffect(() => {
    let alive = true;
    md.rulesView()
      .then((v) => alive && setRules((v.category_rules ?? []).filter((r) => r.project === project).map((r) => ({ id: String(r.id), text: humanRule(r.label) }))))
      .catch(() => alive && setRules([]));
    return () => {
      alive = false;
    };
  }, [project]);
  if (!rules) return null;
  return (
    <section className="sp-section" aria-label="Rules that send time here">
      <div className="sp-sh">
        <span className="sp-lab">Rules that send time here</span>
      </div>
      <div className="sp-list">
        {rules.map((r) => (
          <div className="sp-row" key={r.id}>
            <span className="sp-ic" aria-hidden="true">
              <span className="sp-small-ic">=</span>
            </span>
            <span className="sp-open">
              <span>{r.text}</span>
            </span>
            <span />
            <button className="sp-link" onClick={() => void md.openDayView("settings/rules")}>
              Edit
            </button>
          </div>
        ))}
      </div>
      <p className="sp-ok">
        <button className="sp-link" onClick={() => void md.openDayView("settings/rules")}>
          + Add a rule for {project}
        </button>
      </p>
    </section>
  );
}

