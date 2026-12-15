import { useEffect, useState } from "react";
import { BackfillNote, useBackfillRefresh, usePendingDay, weekSpan } from "./Backfill";
import { md, type CategoryDef, type ProjectInfo, type WeekDay } from "./api";
import { SidePanel, type PanelTarget } from "./panel/SidePanel";
import { UsageLists } from "./UsageLists";
import { catColor, errText, fmtDur, localDate, parseDate, ProjectMark, WINDOW_CATS } from "./ui";

const OVERLAYS = ["move", "people"];

/** Stacked bars per day: exclusive categories on the main bar, Move and People on a thin one below. */
export function WeekBars({ days, cats, onOpenDay, compact }: { days: WeekDay[]; cats?: CategoryDef[]; onOpenDay?: (d: string) => void; compact?: boolean }) {
  const today = localDate(new Date());
  const pending = usePendingDay();
  return (
    <div className="m-wk">
      <span />
      <span />
      <span className="tot m-xs" style={{ color: "var(--faint)" }}>
        Work
      </span>
      {days.map((d) => {
        const len = d.length_ms || 86_400_000;
        const ex = d.totals.filter((t) => !t.overlay && t.key !== "untracked" && t.ms > 0);
        const ov = d.totals.filter((t) => t.overlay && t.ms > 0);
        const work = d.totals.find((t) => t.key === "work")?.ms ?? 0;
        const future = len - d.elapsed_ms;
        const label = `${d.weekday} ${parseDate(d.date).getDate()}`;
        const loading = pending(d.date);
        const body = loading ? (
          <div className="bars loading" aria-label="Still loading">
            <div className="main" />
          </div>
        ) : (
          <div className="bars">
            <div className="main">
              {ex.map((t) => (
                <span key={t.key} title={`${t.name} ${fmtDur(t.ms)}`} style={{ width: `${(t.ms / len) * 100}%`, background: catColor(t.key, cats) }} />
              ))}
              {future > 0 && <span style={{ marginLeft: "auto", width: `${(future / len) * 100}%`, background: "var(--sunk)" }} />}
            </div>
            {!compact && (
              <div className="ov">
                {ov.map((t) => (
                  <span key={t.key} title={`${t.name} ${fmtDur(t.ms)}, on top`} style={{ width: `${(t.ms / len) * 100}%`, background: catColor(t.key, cats) }} />
                ))}
              </div>
            )}
          </div>
        );
        return [
          <span key={`${d.date}d`} className={`d ${d.date === today ? "today" : ""}`}>
            {label}
            {(d.estimated_ms ?? 0) > 0 && <i className="m-est-mark" title="Includes time MyDay estimated from your history" />}
          </span>,
          onOpenDay ? (
            <button key={`${d.date}b`} className="dayb" onClick={() => onOpenDay(d.date)} aria-label={`Open ${d.date}`}>
              {body}
            </button>
          ) : (
            <div key={`${d.date}b`}>{body}</div>
          ),
          <span key={`${d.date}t`} className="tot" title="Work">
            {loading ? <span className="m-loading-t">Loading</span> : d.elapsed_ms ? fmtDur(work) : ""}
          </span>,
        ];
      })}
    </div>
  );
}

/** `bare`: on the Calendar page, which shows the history note once for both halves. */
export function Week({ date, onOpenDay, bare }: { date: string; onOpenDay: (d: string) => void; bare?: boolean }) {
  const [days, setDays] = useState<WeekDay[] | null>(null);
  const [cats, setCats] = useState<CategoryDef[]>([]);
  const [infos, setInfos] = useState<ProjectInfo[]>([]);
  const [bd, setBd] = useState<PanelTarget | null>(null);
  const [tick, setTick] = useState(0);
  const [wFrom, wTo] = weekSpan(date);
  const bf = useBackfillRefresh(wFrom, wTo, 10000);
  useEffect(() => {
    md.listProjects().then(setInfos).catch(() => undefined);
  }, []);
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    md.week(date)
      .then((w) => alive && setDays(w))
      .catch((e) => alive && setErr(errText(e)));
    md.listCategories()
      .then((c) => alive && setCats(c))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [date, tick, bf]);
  if (err) return <div className="m-err">{err}</div>;
  if (!days) return <div className="m-empty">Loading the week...</div>;

  const sum = new Map<string, { name: string; ms: number; overlay: boolean }>();
  const proj = new Map<string, number>();
  const counted = days.filter((d) => d.elapsed_ms > 0);
  for (const d of counted) {
    d.totals.forEach((t) => sum.set(t.key, { name: t.name, ms: (sum.get(t.key)?.ms ?? 0) + t.ms, overlay: !!t.overlay }));
    d.projects.forEach((p) => proj.set(p.name, (proj.get(p.name) ?? 0) + p.ms));
  }
  const projects = [...proj].sort((a, b) => b[1] - a[1]);
  const maxP = Math.max(1, ...projects.map((p) => p[1]));
  const sleep = counted.filter((d) => (d.totals.find((t) => t.key === "sleep")?.ms ?? 0) > 0);
  const avgSleep = sleep.length ? sleep.reduce((a, d) => a + (d.totals.find((t) => t.key === "sleep")?.ms ?? 0), 0) / sleep.length : 0;
  const first = days[0]?.date;
  const last = days[days.length - 1]?.date;
  const wStart = first ? parseDate(first).getTime() : 0;
  const wEnd = last ? new Date(parseDate(last).getFullYear(), parseDate(last).getMonth(), parseDate(last).getDate() + 1).getTime() : 0;
  const rangeLabel = "this week";
  const open = (title: string, filter: NonNullable<PanelTarget["filter"]>, color?: string) => setBd({ title, filter, color, start: wStart, end: wEnd, rangeLabel });
  const keys = ["work", "play", "sleep", ...[...sum.keys()].filter((k) => !["work", "play", "sleep", "untracked", ...OVERLAYS].includes(k)), "move", "people", "untracked"];

  return (
    <>
      {!bare && <BackfillNote />}
      <h4 className="m-h4">
        Each day adds to 24 h
        <span className="m-right m-small">
          {first && last && `${parseDate(first).toLocaleDateString("en-GB", { day: "numeric", month: "short" })} to ${parseDate(last).toLocaleDateString("en-GB", { day: "numeric", month: "short" })}`}
        </span>
      </h4>
      <WeekBars days={days} cats={cats} onOpenDay={onOpenDay} />
      <div className="m-legend" style={{ marginLeft: 60 }}>
        {["work", "play", "sleep", "move", "people", "untracked"].map((k) => (
          <span key={k}>
            <span className="m-sw" style={{ background: catColor(k, cats) }} />
            {k[0].toUpperCase() + k.slice(1)}
          </span>
        ))}
        <span className="m-faint">thin bar = Move and People, on top · click a day to open it</span>
      </div>

      <div className="m-split">
        <div>
          <h4 className="m-h4">Work by project</h4>
          {projects.length === 0 && <div className="m-empty">No project time this week.</div>}
          <div className="m-list">
            {projects.map(([n, ms]) => (
              <button className="it m-rowbtn" key={n} onClick={() => open(n, n === "No project" ? { project: n, category: "work" } : { project: n })}>
                <div>
                  <span className="m-rowx" style={{ gap: 8 }}>
                    <ProjectMark name={n} info={infos.find((x) => x.name === n)} />
                    {n}
                  </span>
                  <div className="m-bar">
                    <i style={{ width: `${(ms / maxP) * 100}%`, background: n === "No project" ? "var(--other)" : infos.find((x) => x.name === n)?.color || "var(--work)" }} />
                  </div>
                </div>
                <span className="m-num">{fmtDur(ms)}</span>
              </button>
            ))}
          </div>
        </div>
        <div>
          <h4 className="m-h4">Totals</h4>
          <div className="m-list m-small">
            {keys
              .filter((k) => sum.has(k))
              .map((k) => {
                const t = sum.get(k)!;
                const inner = (
                  <>
                    <span className="m-rowx" style={{ gap: 6 }}>
                      <span className="m-sw" style={{ background: catColor(k, cats) }} />
                      {t.name}
                      {t.overlay && <span className="m-muted">on top</span>}
                    </span>
                    <span className="m-num">
                      {fmtDur(t.ms)}
                      {WINDOW_CATS(k) && t.ms > 0 ? " ›" : ""}
                    </span>
                  </>
                );
                return WINDOW_CATS(k) && t.ms > 0 ? (
                  <button className="it m-rowbtn" key={k} onClick={() => open(t.name, { category: k }, catColor(k, cats))}>
                    {inner}
                  </button>
                ) : (
                  <div className="it" key={k}>
                    {inner}
                  </div>
                );
              })}
            <div className="it">
              <span>Sleep, average a night</span>
              <span className="m-num">{avgSleep ? fmtDur(avgSleep) : "none yet"}</span>
            </div>
          </div>
          <p className="m-small m-muted">No score, no target, no red. Sleep and People are trends, never grades.</p>
        </div>
      </div>
      {wEnd > wStart && <UsageLists start={wStart} end={Math.min(wEnd, Date.now())} refresh={tick} onOpen={(t) => open(t.title, t.filter)} />}
      {bd && <SidePanel target={bd} cats={cats} projects={infos} onClose={() => setBd(null)} onChanged={() => setTick((n) => n + 1)} />}
    </>
  );
}
