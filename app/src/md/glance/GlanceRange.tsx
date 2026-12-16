/**
 * The glance's Apps and Week tabs in the Journal style, so all three tabs look like one card: the same
 * header row, the smoothed day band, the six tiles and the project rows as the Today tab. The numbers
 * come from MyDay's own day and week (md.day, md.week, md.breakdown), the same ones Today shows, not
 * the old per-app summary. Hovering a row opens the same side panel as before (App.tsx's Flyout).
 */
import { THIS_MAC } from "../../platform";
import { useEffect, useMemo, useState } from "react";
import { useFlyRow } from "../../flyout";
import { md, type DayView, type Entry, type WeekDay } from "../api";
import { clock, dur, HOUR, MIN, moveSpans, smooth } from "../home/shared";
import { AppIcon, catColor, catName, localDate, parseDate, ProjectMark, useAppIcons, useVisibleInterval } from "../ui";

const TILES = ["work", "play", "sleep", "move", "people", "untracked"] as const;
/** The categories a week column stacks, bottom up (Sleep and Away left out: the column is your waking, tracked time). */
const STACK = ["work", "play", "other", "unsorted"];

type Row = { key: string; name: string; ms: number; bundle: string };

function sumBy(entries: Entry[], key: (e: Entry) => string | null, name: (e: Entry) => string): Row[] {
  const m = new Map<string, Row>();
  for (const e of entries) {
    const k = key(e);
    if (!k) continue;
    const r = m.get(k) ?? { key: k, name: name(e), ms: 0, bundle: e.bundle_id };
    r.ms += e.ms;
    m.set(k, r);
  }
  return [...m.values()].sort((a, b) => b.ms - a.ms);
}

function Head({ label, sub, offset, setOffset }: { label: string; sub: string; offset: number; setOffset: (f: (o: number) => number) => void }) {
  return (
    <header className="gj-head">
      <div className="gj-when">
        <b>{label}</b>
        <span>{sub}</span>
      </div>
      <div className="gj-nav">
        <button aria-label="Previous" title="Previous (←)" onClick={() => setOffset((o) => o - 1)}>
          ←
        </button>
        <button aria-label="Next" title="Next (→)" disabled={offset >= 0} onClick={() => setOffset((o) => Math.min(0, o + 1))}>
          →
        </button>
      </div>
    </header>
  );
}

function Rows({ title, rows, icon, kind, limit = 6 }: { title: string; rows: Row[]; icon: (r: Row) => React.ReactNode; kind: "app" | "mdproj" | null; limit?: number }) {
  const [all, setAll] = useState(false);
  const flyRow = useFlyRow();
  if (!rows.length) return null;
  const max = rows[0].ms || 1;
  const shown = all ? rows : rows.slice(0, limit);
  return (
    <section className="gj-projects">
      <h2 className="gj-h2">
        {title}
        {rows.length > limit && (
          <button className="gj-all" onClick={() => setAll((a) => !a)}>
            {all ? "Fewer" : `All ${rows.length}`}
          </button>
        )}
      </h2>
      {shown.map((r) => {
        const f = flyRow({ key: r.key, name: r.name, ms: r.ms }, kind ?? "app", kind !== null);
        return (
          <div key={r.key} className={`gj-proj ${f.isOpen ? "open" : ""}`} {...f.props}>
            {icon(r)}
            <span className="n">{r.name}</span>
            <span className="bar">
              <i style={{ width: `${Math.max(6, (r.ms / max) * 100)}%` }} />
            </span>
            <span className="v">{dur(r.ms)}</span>
          </div>
        );
      })}
    </section>
  );
}

function SiteMark({ host }: { host: string }) {
  return <span className="gj-site">{host.replace(/^www\./, "")[0]?.toUpperCase()}</span>;
}

/** Apps: one day's band, then its apps and websites, with ← → through past days. */
export function GlanceApps({ offset, setOffset }: { offset: number; setOffset: (f: (o: number) => number) => void }) {
  const date = useMemo(() => {
    const d = new Date();
    return localDate(new Date(d.getFullYear(), d.getMonth(), d.getDate() + offset));
  }, [offset]);
  const [view, setView] = useState<DayView | null>(null);
  const [entries, setEntries] = useState<Entry[]>([]);
  const [now, setNow] = useState(Date.now());
  const load = () => {
    setNow(Date.now());
    md.day(offset === 0 ? null : date)
      .then((v) => {
        setView(v);
        return md.breakdown(v.day.start, v.day.end);
      })
      .then(setEntries)
      .catch(() => undefined);
  };
  useEffect(load, [date]);
  useVisibleInterval(load, 60_000, [date]);

  const d = view?.day;
  const cats = view?.categories;
  const mac = entries.filter((e) => !e.kind || e.kind === "window");
  const apps = sumBy(mac, (e) => e.bundle_id, (e) => e.app);
  const sites = sumBy(mac, (e) => e.domain, (e) => e.domain?.replace(/^www\./, "") ?? "");
  const icons = useAppIcons(apps.slice(0, 12).map((a) => a.bundle));
  const runs = useMemo(() => (d ? smooth(d.ribbon, d.start, Math.min(d.end, d.start + d.elapsed_ms), 10, moveSpans(d.lanes)) : []), [d]);
  const len = d ? d.length_ms : 24 * HOUR;
  const pct = (t: number) => (d ? ((t - d.start) / len) * 100 : 0);
  const onMac = apps.reduce((s, a) => s + a.ms, 0);
  const first = mac.length ? Math.min(...mac.map((e) => e.first)) : null;
  const last = mac.length ? Math.max(...mac.map((e) => e.last)) : null;
  const day = parseDate(date);
  const label = offset === 0 ? "Today" : offset === -1 ? "Yesterday" : day.toLocaleDateString([], { weekday: "long" });

  return (
    <div className="gj-card">
      <Head label={label} sub={day.toLocaleDateString([], { day: "numeric", month: "short" })} offset={offset} setOffset={setOffset} />
      <div className="gj-scroll">
        {d && d.elapsed_ms > 0 && (
          <section className="gj-band" aria-label="The day">
            <div className="track">
              {runs.map((r) => (
                <span
                  key={r.start}
                  className={`run ${r.category === "untracked" ? "untracked" : ""}`}
                  style={{ left: `${pct(r.start)}%`, width: `${((r.end - r.start) / len) * 100}%`, ["--c" as string]: catColor(r.category, cats) }}
                  title={`${catName(r.category, cats)}, ${clock(r.start)} to ${clock(r.end)}`}
                />
              ))}
              {view?.is_today && now < d.end && <span className="now" style={{ left: `${pct(now)}%` }} />}
            </div>
            <div className="hours">
              {["0", "6", "12", "18", "24"].map((x, i) => (
                <span key={x} style={{ left: `${i * 25}%` }}>
                  {x === "0" ? "midnight" : x === "12" ? "noon" : x === "24" ? "" : x}
                </span>
              ))}
            </div>
          </section>
        )}
        {onMac > 0 && (
          <div className="gj-sum">
            <b>{dur(onMac)}</b> on {THIS_MAC}
            {first && last ? (
              <span>
                {clock(first)} to {clock(last)}
              </span>
            ) : null}
          </div>
        )}
        <Rows title="Apps" rows={apps} kind="app" icon={(r) => <AppIcon bundle={r.bundle} name={r.name} icons={icons} size={18} />} />
        <Rows title="Websites" rows={sites} kind={null} limit={5} icon={(r) => <SiteMark host={r.key} />} />
        {view && !apps.length && <p className="gj-note">{offset === 0 ? `Nothing on ${THIS_MAC} yet today.` : `Nothing on ${THIS_MAC} that day.`}</p>}
        {!view && <p className="gj-note">Opening the day…</p>}
      </div>
    </div>
  );
}

/** Week: a column per day, the six tiles for the week, and the week's projects. */
export function GlanceWeek({ offset, setOffset }: { offset: number; setOffset: (f: (o: number) => number) => void }) {
  const date = useMemo(() => {
    const d = new Date();
    return localDate(new Date(d.getFullYear(), d.getMonth(), d.getDate() + offset * 7));
  }, [offset]);
  const [days, setDays] = useState<WeekDay[] | null>(null);
  const [cats, setCats] = useState<DayView["categories"] | undefined>();
  const [projects, setProjects] = useState<DayView["projects"]>([]);
  const load = () => {
    md.week(offset === 0 ? null : date).then(setDays).catch(() => undefined);
    md.day(null)
      .then((v) => {
        setCats(v.categories);
        setProjects(v.projects);
      })
      .catch(() => undefined);
  };
  useEffect(load, [date]);
  useVisibleInterval(load, 60_000, [date]);
  const flyRow = useFlyRow();

  const sum = (k: string) => (days ?? []).reduce((s, d) => s + (d.totals.find((t) => t.key === k)?.ms ?? 0), 0);
  const stackOf = (d: WeekDay) => STACK.map((k) => ({ k, ms: d.totals.find((t) => t.key === k)?.ms ?? 0 })).filter((x) => x.ms > 0);
  const tallest = Math.max(HOUR, ...(days ?? []).map((d) => stackOf(d).reduce((s, x) => s + x.ms, 0)));
  const todayKey = localDate(new Date());
  const proj = new Map<string, number>();
  for (const d of days ?? []) for (const p of d.projects) proj.set(p.name, (proj.get(p.name) ?? 0) + p.ms);
  const projRows: Row[] = [...proj.entries()].map(([name, ms]) => ({ key: name, name, ms, bundle: "" })).sort((a, b) => b.ms - a.ms);
  const start = days?.[0] ? parseDate(days[0].date) : null;
  const end = days?.[6] ? parseDate(days[6].date) : null;
  const fmt = (x: Date) => x.toLocaleDateString([], { day: "numeric", month: "short" });

  return (
    <div className="gj-card">
      <Head label={offset === 0 ? "This week" : offset === -1 ? "Last week" : "Week"} sub={start && end ? `${fmt(start)} to ${fmt(end)}` : ""} offset={offset} setOffset={setOffset} />
      <div className="gj-scroll">
        {days && (
          <section className="gj-weekcols" aria-label="Each day">
            {days.map((d) => {
              const st = stackOf(d);
              const tot = st.reduce((s, x) => s + x.ms, 0);
              const future = d.elapsed_ms <= 0;
              return (
                <div key={d.date} className={`col ${d.date === todayKey ? "today" : ""} ${future ? "future" : ""}`} title={tot ? `${d.weekday}: ${dur(tot)}` : d.weekday}>
                  <span className="v">{tot >= HOUR ? `${Math.round(tot / HOUR)}h` : tot >= MIN ? `${Math.round(tot / MIN)}m` : ""}</span>
                  <span className="stack">
                    {st.map((x) => (
                      <i key={x.k} style={{ height: `${(x.ms / tallest) * 100}%`, ["--c" as string]: catColor(x.k, cats) }} />
                    ))}
                  </span>
                  <span className="d">{d.weekday.slice(0, 1)}</span>
                </div>
              );
            })}
          </section>
        )}
        {days && (
          <section className="gj-tiles">
            {TILES.map((k) => {
              const ms = sum(k);
              const name = k === "untracked" ? "Away" : catName(k, cats);
              const r = flyRow({ key: k, name, ms }, "mdcat");
              return (
                <button key={k} className={`gj-tile ${r.isOpen ? "open" : ""} ${ms < MIN ? "zero" : ""}`} style={{ ["--c" as string]: catColor(k === "untracked" ? "away" : k, cats) }} {...r.props}>
                  <span className="lbl">{name}</span>
                  <span className="val">{ms < MIN ? "0m" : dur(ms)}</span>
                </button>
              );
            })}
          </section>
        )}
        <Rows title="Projects" rows={projRows} kind="mdproj" limit={5} icon={(r) => <ProjectMark name={r.name} info={projects.find((x) => x.name === r.name)} size={18} />} />
        {!days && <p className="gj-note">Opening the week…</p>}
      </div>
    </div>
  );
}

