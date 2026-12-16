/**
 * Option B, "Dial": the day as a 24-hour clock face you can read in a glance, a handful of
 * friendly tiles for where the time went, and the moments as a strip of cards underneath.
 */
import { THE_MAC } from "../../platform";
import { useMemo, useState } from "react";
import { SidePanel, type PanelTarget } from "../panel/SidePanel";
import { AppIcon, catColor, catName, MydayMark, niceDate, ProjectMark, SiteAvatar, shiftDate, useAppIcons } from "../ui";
import type { DayView } from "../api";
import {
  attentionAll,
  clock,
  cleanLabel,
  dur,
  HOUR,
  longDate,
  MIN,
  momentMs,
  moments,
  moveSpans,
  people,
  sleepSpan,
  smooth,
  total,
  useHome,
  weekday,
  type Moment,
  type Run,
  type Thing,
} from "./shared";

type Focus = { title: string; sub: string; value: string; color: string; start: number; end: number } | null;

export default function HomeB() {
  const { view, entries, err, now, cur, today, go, reload } = useHome();
  const [panel, setPanel] = useState<PanelTarget | null>(null);
  const [bd, setBd] = useState<PanelTarget | null>(null);
  const [focus, setFocus] = useState<Focus>(null);
  const icons = useAppIcons(view?.day.cards.flatMap((c) => c.top.slice(0, 4).map((t) => t.bundle_id)).concat(entries.map((e) => e.bundle_id)) ?? []);
  const ms = useMemo(() => (view ? moments(view.day.cards) : []), [view]);
  const runs = useMemo(() => (view ? smooth(view.day.ribbon, view.day.start, Math.min(view.day.end, view.day.start + view.day.elapsed_ms), 15, moveSpans(view.day.lanes)) : []), [view]);
  const things = useMemo(() => attentionAll(entries, view), [entries, view]);

  if (err && !view) return <div className="hx-msg">Could not load the day: {err}</div>;
  if (!view) return <div className="hx-msg">Opening your day…</div>;

  const d = view.day;
  const cats = view.categories;
  const range = view.is_today ? "today" : niceDate(view.date);
  const openCat = (key: string) => setBd({ title: catName(key, cats), color: catColor(key, cats), filter: { category: key }, start: d.start, end: d.end, rangeLabel: range });
  const openThing = (t: Thing) => !t.tv && setBd({ title: t.name, filter: t.domain ? { domain: t.domain } : { app: t.bundle! }, start: d.start, end: d.end, rangeLabel: range });
  const openProject = (name: string) => setBd({ title: name, filter: name === "No project" ? { project: name, category: "work" } : { project: name }, start: d.start, end: d.end, rangeLabel: range });
  const openMoment = (m: Moment) => setPanel({ start: m.card.start, end: m.card.end, title: m.title, card: m.card });
  const focusMoment = (m: Moment | null) =>
    setFocus(m && { title: m.title, sub: `${clock(m.card.start)} to ${clock(m.card.end)}`, value: dur(momentMs(m)), color: catColor(m.category, cats), start: m.card.start, end: m.card.end });

  const ppl = people(view);
  const sl = sleepSpan(view);
  const last = [...ms].reverse()[0];
  const playThings = things.filter((t) => t.category === "play").slice(0, 4);
  const busy = d.elapsed_ms - total(view, "sleep") - total(view, "untracked");

  return (
    <div className="hx hx-b m">
      <header className="hxb-top">
        <span className="hxb-brand">
          <MydayMark size={20} /> MyDay
        </span>
        <span className="hxb-acts">
          {view.unsure_blocks > 0 && (
            <button className="hxb-pill warm">
              {view.unsure_blocks} thing{view.unsure_blocks === 1 ? "" : "s"} to check
            </button>
          )}
          <button
            className="hxb-pill"
            onClick={() => setPanel({ start: d.start + Math.max(0, Math.min(d.elapsed_ms, d.length_ms) - HOUR), end: d.start + Math.min(d.elapsed_ms || d.length_ms, d.length_ms), add: true })}
          >
            + Add time
          </button>
        </span>
      </header>

      <div className="hxb-title">
        <button className="hxb-arrow" onClick={() => go(shiftDate(cur, -1))} aria-label="Previous day">
          ←
        </button>
        <div>
          <h1>{view.is_today ? "Today" : weekday(view.date)}</h1>
          <p>
            {weekday(view.date)}, {longDate(view.date)}
          </p>
        </div>
        <button className="hxb-arrow" onClick={() => go(shiftDate(cur, 1))} disabled={cur >= today} aria-label="Next day">
          →
        </button>
      </div>

      <div className="hxb-stage">
        <Dial
          view={view}
          runs={runs}
          now={view.is_today ? now : null}
          focus={focus}
          onRun={(r) =>
            setFocus(
              r && {
                title: catName(r.category, cats),
                sub: `${clock(r.start)} to ${clock(r.end)}`,
                value: dur(r.end - r.start),
                color: catColor(r.category, cats),
                start: r.start,
                end: r.end,
              },
            )
          }
          onPick={(r) => r.category !== "untracked" && openCat(r.category)}
          idle={
            view.is_today && last
              ? { title: last.title, sub: "Latest", value: clock(now), color: catColor(last.category, cats) }
              : { title: `${dur(busy)} on your devices`, sub: "All day", value: dur(total(view, "work")), color: "var(--work)", note: "of work" }
          }
        />

        <div className="hxb-tiles">
          <button className="hxb-tile work wide" onClick={() => openCat("work")}>
            <span className="k">Work</span>
            <span className="big">{dur(total(view, "work"))}</span>
            <span className="projs">
              {d.projects.slice(0, 4).map((p) => (
                <span
                  key={p.key}
                  className="proj"
                  role="button"
                  tabIndex={0}
                  onClick={(e) => {
                    e.stopPropagation();
                    openProject(p.name);
                  }}
                >
                  <ProjectMark name={p.name} info={view.projects.find((x) => x.name === p.name)} size={30} />
                  <span>
                    <b>{p.name}</b>
                    <small>{dur(p.ms)}</small>
                  </span>
                </span>
              ))}
            </span>
          </button>

          <button className="hxb-tile play" onClick={() => openCat("play")}>
            <span className="k">Play</span>
            <span className="big">{dur(total(view, "play"))}</span>
            <span className="logos">
              {playThings.map((t) => (
                <span
                  key={t.key}
                  title={`${t.name}, ${dur(t.ms)}`}
                  role="button"
                  tabIndex={0}
                  onClick={(e) => {
                    e.stopPropagation();
                    openThing(t);
                  }}
                >
                  {t.domain ? <SiteAvatar domain={t.domain} size={30} /> : <AppIcon bundle={t.bundle!} name={t.name} icons={icons} size={30} />}
                </span>
              ))}
            </span>
          </button>

          <button className="hxb-tile people" onClick={() => openCat("people")}>
            <span className="k">People</span>
            <span className="big">{dur(ppl.total)}</span>
            <span className="faces">
              {ppl.who.slice(0, 4).map((p, i) => (
                <i key={p.name} title={p.name} style={{ zIndex: 9 - i }}>
                  {p.name.split(/\s+/).map((w) => w[0]).slice(0, 2).join("")}
                </i>
              ))}
              {ppl.callCount > 0 && (
                <small>
                  {ppl.callCount} call{ppl.callCount === 1 ? "" : "s"}, {dur(ppl.calls)}
                </small>
              )}
            </span>
          </button>

          <button className="hxb-tile sleep" onClick={() => openCat("sleep")}>
            <span className="k">Sleep</span>
            <span className="big">{dur(total(view, "sleep"))}</span>
            {sl && (
              <span className="sl">
                <span className="moon" aria-hidden="true" /> {clock(sl.start)} → {clock(sl.end)}
              </span>
            )}
          </button>

          <div className="hxb-tile quiet">
            <span className="k">Everything else</span>
            <span className="row">
              <button onClick={() => openCat("other")}>
                <b>{dur(total(view, "other"))}</b> other
              </button>
              {total(view, "move") > 0 && (
                <button onClick={() => openCat("move")}>
                  <b>{dur(total(view, "move"))}</b> moving
                </button>
              )}
              <span>
                <b>{dur(total(view, "untracked"))}</b> away from it all
              </span>
            </span>
          </div>
        </div>
      </div>

      <section className="hxb-strip-wrap">
        <div className="hxb-strip-head">
          <h2>Moments</h2>
          <span>{ms.length} things, earliest first. Hover one to find it on the dial.</span>
        </div>
        <div className="hxb-strip">
          {ms.map((m) => (
            <MomentCard key={m.card.start} m={m} view={view} icons={icons} onOpen={() => openMoment(m)} onHover={(on) => focusMoment(on ? m : null)} />
          ))}
          {ms.length === 0 && <p className="hxb-empty">Nothing yet. Use {THE_MAC} for a bit and this fills itself in.</p>}
        </div>
      </section>

      {things.length > 0 && (
        <section className="hxb-att">
          <h2>Where your attention went</h2>
          <div className="hxb-att-row">
            {things.slice(0, 12).map((t) => (
              <button key={t.key} className="hxb-thing" onClick={() => openThing(t)} style={{ ["--c" as string]: catColor(t.category, cats) }}>
                {t.domain ? <SiteAvatar domain={t.domain} size={26} /> : <AppIcon bundle={t.bundle!} name={t.name} icons={icons} size={26} />}
                <span className="n">{t.name.replace(/^www\./, "")}</span>
                <span className="v">{dur(t.ms)}</span>
              </button>
            ))}
          </div>
        </section>
      )}

      {bd && <SidePanel target={bd} view={view} cats={cats} projects={view.projects} onClose={() => setBd(null)} onChanged={reload} />}
      {panel && <SidePanel target={panel} view={view} cats={cats} projects={view.projects} onClose={() => setPanel(null)} onChanged={reload} />}
    </div>
  );
}

const SIZE = 560;
const C = SIZE / 2;
const R = 196;
const W = 46;

function polar(angle: number, r: number) {
  const a = (angle - 90) * (Math.PI / 180);
  return [C + r * Math.cos(a), C + r * Math.sin(a)];
}
function arc(a0: number, a1: number, r: number) {
  const [x0, y0] = polar(a0, r);
  const [x1, y1] = polar(a1, r);
  return `M ${x0} ${y0} A ${r} ${r} 0 ${a1 - a0 > 180 ? 1 : 0} 1 ${x1} ${y1}`;
}

function Dial({
  view,
  runs,
  now,
  focus,
  idle,
  onRun,
  onPick,
}: {
  view: DayView;
  runs: Run[];
  now: number | null;
  focus: Focus;
  idle: { title: string; sub: string; value: string; color: string; note?: string };
  onRun: (r: Run | null) => void;
  onPick: (r: Run) => void;
}) {
  const d = view.day;
  const ang = (t: number) => ((t - d.start) / d.length_ms) * 360;
  const ppl = d.lanes.find((l) => l.id === "people")?.segments ?? [];
  const shown = focus ?? idle;
  return (
    <div className="hxb-dial">
      <svg viewBox={`0 0 ${SIZE} ${SIZE}`} role="img" aria-label="The day as a 24-hour clock">
        <circle cx={C} cy={C} r={R} className="track" strokeWidth={W} />
        {Array.from({ length: 24 }, (_, h) => {
          const [x0, y0] = polar(h * 15, R - W / 2 - 8);
          const [x1, y1] = polar(h * 15, R - W / 2 - (h % 6 === 0 ? 18 : 12));
          return <line key={h} x1={x0} y1={y0} x2={x1} y2={y1} className={`tick${h % 6 === 0 ? " big" : ""}`} />;
        })}
        {[
          [0, "midnight"],
          [6, "6:00"],
          [12, "noon"],
          [18, "18:00"],
        ].map(([h, l]) => {
          const [x, y] = polar((h as number) * 15, R + W / 2 + 22);
          return (
            <text key={h} x={x} y={y} className="hour" textAnchor="middle" dominantBaseline="middle">
              {l}
            </text>
          );
        })}
        {runs
          .filter((r) => r.category !== "untracked")
          .map((r, i) => {
            const a0 = ang(r.start);
            const a1 = ang(r.end);
            const gap = Math.min(0.8, (a1 - a0) / 4);
            return (
              <path
                key={r.start}
                d={arc(a0 + gap, a1 - gap, R)}
                className="run"
                stroke={`var(--${r.category}, var(--other))`}
                strokeWidth={W}
                style={{ animationDelay: `${120 + i * 35}ms` }}
                onMouseEnter={() => onRun(r)}
                onMouseLeave={() => onRun(null)}
                onClick={() => onPick(r)}
              >
                <title>{`${catName(r.category, view.categories)}, ${clock(r.start)} to ${clock(r.end)}`}</title>
              </path>
            );
          })}
        {focus && <path d={arc(ang(focus.start), Math.max(ang(focus.end), ang(focus.start) + 1.2), R)} className="focus" strokeWidth={W + 14} />}
        {ppl.map((s) => {
          const [x, y] = polar(ang((s.start + s.end) / 2), R + W / 2 + 6);
          return <circle key={s.start} cx={x} cy={y} r={3.2} className="pip" />;
        })}
        {now &&
          now < d.end &&
          (() => {
            const [x, y] = polar(ang(now), R + W / 2 + 4);
            const [xi, yi] = polar(ang(now), R - W / 2 - 4);
            return (
              <g className="now">
                <line x1={xi} y1={yi} x2={x} y2={y} />
                <circle cx={x} cy={y} r={6} />
              </g>
            );
          })()}
      </svg>
      <div className="hxb-center" style={{ ["--c" as string]: shown.color }}>
        <span className="sub">{shown.sub}</span>
        <span className="val">{shown.value}</span>
        {"note" in shown && shown.note && <span className="note">{shown.note}</span>}
        <span className="ttl">{shown.title}</span>
      </div>
    </div>
  );
}

function MomentCard({ m, view, icons, onOpen, onHover }: { m: Moment; view: DayView; icons: Record<string, string>; onOpen: () => void; onHover: (on: boolean) => void }) {
  const c = m.card;
  const len = momentMs(m);
  const apps = [...new Map(c.top.map((t) => [t.bundle_id, t])).values()].slice(0, 3);
  const info = c.project ? view.projects.find((p) => p.name === c.project) : undefined;
  const w = Math.round(190 + Math.min(1, len / (2 * HOUR)) * 170);
  return (
    <button
      className="hxb-mo"
      style={{ ["--c" as string]: catColor(m.category, view.categories), width: w }}
      onClick={onOpen}
      onMouseEnter={() => onHover(true)}
      onMouseLeave={() => onHover(false)}
      onFocus={() => onHover(true)}
      onBlur={() => onHover(false)}
    >
      {m.awayBefore >= 20 * MIN && <span className="away">{m.awayBefore > 4 * HOUR ? "after a long break" : `after ${dur(m.awayBefore)} away`}</span>}
      <span className="when">
        {clock(c.start)} <em>{dur(len)}</em>
      </span>
      <span className="ttl">{m.title}</span>
      <span className="foot">
        {apps.map((t) => (
          <AppIcon key={t.bundle_id} bundle={t.bundle_id} name={cleanLabel(t.app)} icons={icons} size={20} />
        ))}
        {c.project && (
          <span className="proj">
            <ProjectMark name={c.project} info={info} size={16} />
            {c.project}
          </span>
        )}
      </span>
    </button>
  );
}
