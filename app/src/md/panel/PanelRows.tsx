/**
 * The panel's rows: sections, the row (icon, name and sub-line, label pill, time), and what a row
 * opens into (its pages or files, its screenshots, why it got its label).
 */
import { Fragment, useRef, useState, type MouseEvent, type ReactNode } from "react";
import { md, type CategoryDef, type ProjectInfo, type Shot } from "../api";
import { humanWhy } from "../human";
import { tvBrandTile } from "../logos";
import { domainOfName } from "../sites.ts";
import { cleanTitle } from "../titles";
import { AppIcon, ProjectMark, SiteAvatar, TvAppIcon } from "../ui";
import { LabelPill } from "./LabelMenu";
import { shotsOf, ShotStrip } from "./PanelShots";
import {
  DECIDERS,
  decider,
  dur,
  labelName,
  moverOf,
  pillText,
  sameLabel,
  summarize,
  whenText,
  whyText,
  type Icon,
  type Label,
  type PartId,
  type PEntry,
  type Row,
  type Section,
} from "./model";
import type { Moved } from "./usePanel";

export type RowsCtx = {
  cats: CategoryDef[];
  projects: ProjectInfo[];
  icons: Record<string, string>;
  mobile: boolean;
  dayEnd?: number;
  manyDays: boolean;
  shots: Shot[] | null;
  /** What the panel is about (Play, a project): a row with just that label needs no chip. */
  panelLabel: Label | null;
  /** The label the panel's time mostly has: rows that differ get the warn pill in a mixed block. */
  warnAgainst: Label | null;
  selected: ReadonlySet<string>;
  onSelect: (row: Row, ev: MouseEvent | { shiftKey: boolean; metaKey: boolean }) => void;
  /** Which pill's menu is open (its key). */
  menuFor: string | null;
  openMenu: (key: string, el: HTMLElement, entries: PEntry[], seedKey: string) => void;
  movedOf: (row: Row) => Moved | null;
  /** What sits under a row: the after-move card, or a rule step. */
  after: (row: Row) => ReactNode;
  /** "Make it a rule" from an open row's why line. */
  onRuleFor: (row: Row) => void;
  openShots: (list: Shot[], i: number) => void;
};

/** A row's icon: the site's or app's own logo, a TV app with its badge, or a glyph for other time. Never initials. */
export function RowIcon({ icon, icons, size = 24 }: { icon: Icon; icons: Record<string, string>; size?: number }) {
  if (icon.kind === "small")
    return (
      <span className="sp-small-ic" style={{ width: size, height: size }} aria-hidden="true">
        ···
      </span>
    );
  if (icon.kind === "project") return <ProjectMark name={icon.name} size={size - 4} />;
  if (icon.domain) return <SiteAvatar domain={icon.domain} size={size} />;
  if (icon.kind === "tv") return <TvAppIcon name={icon.name} size={size} />;
  // An iPhone app: its own icon when the Mac has it, else the brand's logo, else the app's site's.
  if (icon.kind === "iphone" && icon.bundle !== "myday.iphone" && !(icon.bundle && icons[icon.bundle])) {
    const tile = tvBrandTile(icon.name, size);
    if (tile) return tile;
    const d = domainOfName(icon.name);
    if (d) return <SiteAvatar domain={d} size={size} />;
  }
  // Screen Time by category has no app of its own: a phone.
  const g = GLYPH[icon.kind === "iphone" && icon.bundle === "myday.iphone" ? "phone" : (icon.kind ?? "")];
  if (g)
    return (
      <span className="sp-small-ic" style={{ width: size, height: size }} aria-hidden="true">
        <svg width={size * 0.62} height={size * 0.62} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
          {g}
        </svg>
      </span>
    );
  return <AppIcon bundle={icon.bundle ?? ""} name={icon.name} icons={icons} size={size} />;
}

/** Sun for day, dusk for evening, moon for late and night, dots for here and there. */
const SUN = (
  <>
    <circle cx="12" cy="12" r="4" />
    <path d="M12 3v2M12 19v2M3 12h2M19 12h2M5.6 5.6l1.4 1.4M17 17l1.4 1.4M5.6 18.4 7 17M17 7l1.4-1.4" />
  </>
);
const MOON = <path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z" />;
const PART_GLYPH: Record<PartId, ReactNode> = {
  night: MOON,
  morning: SUN,
  afternoon: SUN,
  evening: <path d="M5 17a7 7 0 0 1 14 0M3 20h18M12 6V3M6 9 4.5 7.5M18 9l1.5-1.5" />,
  late: MOON,
  spread: (
    <>
      <circle cx="6" cy="12" r="1.6" />
      <circle cx="12" cy="8" r="1.6" />
      <circle cx="18" cy="13" r="1.6" />
    </>
  ),
};

const DEVICE_GLYPH: Record<string, ReactNode> = {
  iphone: (
    <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round" aria-hidden="true">
      <rect x="7" y="3" width="10" height="18" rx="2" />
    </svg>
  ),
};

const GLYPH: Record<string, ReactNode> = {
  phone: (
    <>
      <rect x="7" y="3" width="10" height="18" rx="2" />
      <path d="M11 18h2" />
    </>
  ),
  call: <path d="M5 4h3l2 5-2 1.5a11 11 0 0 0 5.5 5.5L15 14l5 2v3a2 2 0 0 1-2 2A16 16 0 0 1 3 6a2 2 0 0 1 2-2Z" />,
  calendar: (
    <>
      <rect x="4" y="5" width="16" height="15" rx="2.5" />
      <path d="M4 10h16M9 3v4M15 3v4" />
    </>
  ),
  place: (
    <>
      <path d="M12 21s6-5.6 6-11a6 6 0 1 0-12 0c0 5.4 6 11 6 11Z" />
      <circle cx="12" cy="10" r="2.2" />
    </>
  ),
  workout: <path d="M12 20s-7-4.4-7-10a4 4 0 0 1 7-2.6A4 4 0 0 1 19 10c0 5.6-7 10-7 10Z" />,
  steps: <path d="M8 3c1.7 0 2.6 2 2.6 4.5S9.7 12 8 12s-2.6-1.9-2.6-4.5S6.3 3 8 3ZM16 9c1.7 0 2.6 2 2.6 4.5S17.7 18 16 18s-2.6-1.9-2.6-4.5S14.3 9 16 9Z" />,
  added: <path d="M12 5v14M5 12h14" />,
};

export function Sections({ sections, ctx }: { sections: Section[]; ctx: RowsCtx }) {
  const [open, setOpen] = useState<string | null>(null);
  return (
    <>
      {sections.map((s) => (
        <section className="sp-section" key={s.key} aria-label={s.title ?? "Rows"}>
          {s.title && (
            <div className="sp-sh">
              {s.part ? (
                <span className={`sp-partic ${s.part}`} aria-hidden="true">
                  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                    {PART_GLYPH[s.part]}
                  </svg>
                </span>
              ) : (
                s.project !== undefined && <RowIcon icon={{ name: s.title, kind: s.project ? "project" : "small" }} icons={ctx.icons} size={22} />
              )}
              <h3 className="sp-shname">{s.title}</h3>
              {s.hours && <span className="sp-sec">{s.hours}</span>}
              <span className="sp-shnum">{dur(s.ms)}</span>
            </div>
          )}
          <div className="sp-list" role="listbox" aria-multiselectable="true" aria-label={s.title ?? "Rows"}>
            {s.rows.map((r) => (
              <RowView key={r.key} row={r} ctx={ctx} open={open === r.key} onToggle={() => setOpen((o) => (o === r.key ? null : r.key))} />
            ))}
          </div>
        </section>
      ))}
    </>
  );
}

/** One row: what it is, its label, its time; it opens in place. */
function RowView({ row, ctx, open, onToggle, sub = false }: { row: Row; ctx: RowsCtx; open: boolean; onToggle: () => void; sub?: boolean }) {
  const { cats } = ctx;
  const m = ctx.movedOf(row);
  const movable = row.entries.filter((e) => moverOf(e, ctx.mobile));
  const sum = summarize(row.entries);
  const label = sum.top ?? { category: "other", project: null };
  const selectable = movable.length > 0 && !m;
  const selected = ctx.selected.has(row.key);
  const kinds = new Set(row.entries.map((e) => e.kind ?? "window"));
  const call = kinds.has("call");
  const pillKey = `row:${row.key}`;
  const warn = !!ctx.warnAgainst && !sameLabel(label, ctx.warnAgainst) && label.category !== "unsorted";
  const subline = row.sub || (row.entries.length === 1 ? whenText(row.entries[0], ctx.manyDays) : "");
  const canOpen = row.small || row.entries.length > 1 || !!row.entries[0]?.window_ids.length || (row.entries[0]?.kind ?? "window") !== "window";
  const canMove = movable.length > 0 || !!m;
  const pills = useRef<HTMLSpanElement>(null);
  const shown = m ? m.to : label;
  const pl = ctx.panelLabel;
  // No chip that only repeats the panel: in Play, a Play row shows only its time. A moved row always says where it went.
  const same = !m && !sum.mixed && !warn && !!pl && (pl.project ? label.project === pl.project : label.category === pl.category && !label.project);
  const openLabel = (el: HTMLElement) => ctx.openMenu(pillKey, el, m ? m.now : movable, row.key);
  // The whole row is the label's button: a click anywhere opens the menu, at the pill.
  const onRow = (e: MouseEvent<HTMLButtonElement>) => {
    if (canMove) openLabel(pills.current?.querySelector<HTMLElement>("button.sp-pill") ?? e.currentTarget);
    else if (canOpen) onToggle();
  };
  const fullTitle = row.entries.length === 1 && row.entries[0].title && cleanTitle(row.entries[0]) !== row.entries[0].title ? row.entries[0].title : undefined;
  // Small things fold into one pill under their chapter: their logos, how many, how long.
  if (row.small && !sub)
    return (
      <>
        <button className="sp-little" aria-expanded={open} onClick={onToggle}>
          <span className="sp-stack" aria-hidden="true">
            {(row.parts ?? []).slice(0, 3).map((x) => (
              <span key={x.key}>
                <RowIcon icon={x.icon} icons={ctx.icons} size={20} />
              </span>
            ))}
          </span>
          <span>
            and {row.parts?.length ?? 0} little things, <span className="sp-numt">{dur(row.ms)}</span>
          </span>
        </button>
        {open && <Expanded row={row} ctx={ctx} />}
      </>
    );
  const device = [...kinds].find((k) => k === "iphone" || k === "tv");
  return (
    <>
      <div className={`sp-row ${sub ? "sub" : ""} ${m ? "moved" : ""}`} role="option" aria-selected={selected}>
        <span className="sp-ic">
          <RowIcon icon={row.icon} icons={ctx.icons} size={sub ? 28 : 40} />
          {/* Where it happened, as a small badge on the logo (the TV's own icon already has one). */}
          {device === "iphone" && row.icon.bundle !== "myday.iphone" && <span className="sp-badge" aria-label="On iPhone">{DEVICE_GLYPH.iphone}</span>}
          {selectable && <input type="checkbox" className="sp-check" checked={selected} aria-label={`Select ${row.name}`} onChange={() => undefined} onClick={(e) => ctx.onSelect(row, e)} />}
        </span>
        <button className="sp-open" aria-haspopup={canMove ? "dialog" : undefined} aria-expanded={canMove ? ctx.menuFor === pillKey : canOpen ? open : undefined} disabled={!canMove && !canOpen} onClick={onRow} title={fullTitle}>
          <span className="sp-name">{row.name}</span>
          {subline && <span className="sp-sec">{subline}</span>}
        </button>
        <span className="sp-right">
        <span className="sp-num">{dur(row.ms)}</span>
        <span className="sp-pills" ref={pills}>
          {/* The People chip only when the label says something else: never the same chip twice. */}
          {call && shown.category !== "people" && <LabelPill label={{ category: "people", project: null }} cats={cats} text="People" open={false} />}
          {same ? null : canMove ? (
            <LabelPill
              label={shown}
              cats={cats}
              text={m ? `Moved to ${pillText(m.to, cats)}` : sum.mixed ? "Mixed" : pillText(label, cats)}
              open={ctx.menuFor === pillKey}
              warn={warn && !m}
              saving={m?.saving}
              onOpen={openLabel}
            />
          ) : (
            (kinds.has("iphone") || kinds.has("tv") || call) && <LabelPill label={label} cats={cats} text={pillText(label, cats)} open={false} title={ctx.mobile ? "Change it on your Mac" : "Comes from its source"} />
          )}
        </span>
        </span>
        {canOpen ? (
          <button className="sp-chev" aria-label={open ? `Close ${row.name}` : `Open ${row.name}`} aria-expanded={open} onClick={onToggle}>
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <path d="M6 9.5l6 6 6-6" />
            </svg>
          </button>
        ) : (
          <span className="sp-chev-gap" aria-hidden="true" />
        )}
      </div>
      {ctx.after(row)}
      {open && <Expanded row={row} ctx={ctx} />}
    </>
  );
}

/** What a row opens into. */
function Expanded({ row, ctx }: { row: Row; ctx: RowsCtx }) {
  const [openSub, setOpenSub] = useState<string | null>(null);
  const [how, setHow] = useState(false);
  const own = row.small ? [] : shotsOf(ctx.shots, { window_ids: row.entries.flatMap((e) => e.window_ids), first: Math.min(...row.entries.map((e) => e.first)), last: Math.max(...row.entries.map((e) => e.last)) });
  const d = decider(row.entries);
  const top = summarize(row.entries).top;
  const parts: Row[] = row.parts ?? (row.entries.length > 1 ? row.entries.map((e) => entryRow(e, ctx.manyDays)) : []);
  const action = d && !ctx.mobile ? (d.source === "rule" ? "edit-rule" : row.entries.some((e) => moverOf(e, false) === "windows") ? "make-rule" : null) : null;
  return (
    <div className="sp-exp">
      {parts.length > 0 && (
        <div className="sp-list">
          {parts.map((p) => (
            <Fragment key={p.key}>
              <RowView row={p} ctx={ctx} sub open={openSub === p.key} onToggle={() => setOpenSub((o) => (o === p.key ? null : p.key))} />
            </Fragment>
          ))}
        </div>
      )}
      {!ctx.mobile && own.length > 0 && <ShotStrip shots={own} label={false} onOpen={(i) => ctx.openShots(own, i)} />}
      {d && top && !row.small && (
        <div>
          <div className="sp-why">
            <span>{whyText(d, labelName(top, ctx.cats), humanWhy)}</span>
            {action === "edit-rule" && (
              <button className="sp-link" onClick={() => void md.openDayView("settings/rules")}>
                Edit rule
              </button>
            )}
            {action === "make-rule" && (
              <button className="sp-link" onClick={() => ctx.onRuleFor(row)}>
                Make it a rule
              </button>
            )}
            <button className="sp-link" aria-expanded={how} onClick={() => setHow((v) => !v)}>
              How MyDay decides
            </button>
          </div>
          {how && (
            <ol className="sp-order sp-sec">
              {DECIDERS.map(([s, words]) => (
                <li key={s} className={s === d.source ? "on" : ""}>
                  {words}
                </li>
              ))}
            </ol>
          )}
        </div>
      )}
    </div>
  );
}

/** One entry as a row of its own (a page, a file, a window title). */
export function entryRow(e: PEntry, manyDays: boolean): Row {
  const name = (e.kind ?? "window") === "window" ? cleanTitle(e) : e.label;
  return { key: e.key, name, sub: whenText(e, manyDays), device: "", icon: { domain: e.domain, bundle: e.bundle_id, name: e.app, kind: e.kind ?? "window" }, entries: [e], ms: e.ms, small: false };
}
