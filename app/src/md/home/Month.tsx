/** The month as a calendar: each day a little stack of where its 24 hours went. */
import { useEffect, useState } from "react";
import { BackfillNote, monthSpan, useBackfillRefresh, usePendingDay } from "../Backfill";
import { md, type WeekDay } from "../api";
import { catColor, localDate, parseDate, shiftDate } from "../ui";
import { dur } from "./shared";

const ORDER = ["work", "play", "people", "sleep", "other"];

/** `bare`: on the Calendar page, where the month name is in the half's own header. */
export function Month({ date, onOpenDay, bare }: { date: string; onOpenDay: (d: string) => void; bare?: boolean }) {
  const d0 = parseDate(date);
  const first = new Date(d0.getFullYear(), d0.getMonth(), 1);
  const last = new Date(d0.getFullYear(), d0.getMonth() + 1, 0);
  const key = localDate(first);
  const [days, setDays] = useState<WeekDay[] | null>(null);
  const [mFrom, mTo] = monthSpan(date);
  const bf = useBackfillRefresh(mFrom, mTo, 20000);
  const pending = usePendingDay();
  useEffect(() => setDays(null), [key]);
  useEffect(() => {
    let alive = true;
    const mondays: string[] = [];
    let m = shiftDate(key, -((first.getDay() + 6) % 7));
    while (parseDate(m) <= last) {
      mondays.push(m);
      m = shiftDate(m, 7);
    }
    Promise.all(mondays.map((x) => md.week(x).catch(() => [] as WeekDay[]))).then((w) => alive && setDays(w.flat()));
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, bf]);

  const today = localDate(new Date());
  const inMonth = (days ?? []).filter((x) => parseDate(x.date).getMonth() === first.getMonth());
  const counted = inMonth.filter((x) => x.elapsed_ms > 0);
  const sum = (k: string) => counted.reduce((a, x) => a + (x.totals.find((t) => t.key === k)?.ms ?? 0), 0);
  const slept = counted.filter((x) => (x.totals.find((t) => t.key === "sleep")?.ms ?? 0) > 0);
  const proj = new Map<string, number>();
  counted.forEach((x) => x.projects.forEach((p) => proj.set(p.name, (proj.get(p.name) ?? 0) + p.ms)));
  const maxWork = Math.max(1, ...counted.map((x) => x.totals.find((t) => t.key === "work")?.ms ?? 0));

  const summary =
    counted.length > 0
      ? `${dur(sum("work"))} of work over ${counted.length} days, ${dur(sum("play"))} of play, ${dur(sum("people"))} with people${slept.length ? `, about ${dur(sum("sleep") / slept.length)} of sleep a night` : ""}.`
      : days
        ? "Nothing recorded this month yet."
        : "Adding up the month…";

  return (
    <section className={bare ? "hxa-month bare" : "hxa-sheet"}>
      {!bare && <BackfillNote />}
      {/* On the Calendar page the sentence sits at the bottom of the month card (Ayadi, Dec 10). */}
      {!bare && (
        <div className="hxa-sheet-head">
          <h1>{first.toLocaleDateString("en-GB", { month: "long" })}</h1>
          <p>{summary}</p>
        </div>
      )}
      <div className="hxm-cal">
        {["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].map((w) => (
          <span key={w} className="hxm-wd">
            {w}
          </span>
        ))}
        {(days ?? []).map((x) => {
          const mine = parseDate(x.date).getMonth() === first.getMonth();
          const len = x.length_ms || 86_400_000;
          const work = x.totals.find((t) => t.key === "work")?.ms ?? 0;
          const future = x.date > today;
          const loading = mine && pending(x.date);
          return (
            <button key={x.date} className={`hxm-day${mine ? "" : " out"}${x.date === today ? " today" : ""}${loading ? " loading" : ""}`} disabled={future || !mine} onClick={() => onOpenDay(x.date)} aria-busy={loading || undefined}>
              <span className="n">
                {parseDate(x.date).getDate()}
                {(x.estimated_ms ?? 0) > 0 && mine && <i className="m-est-mark" title="Includes time MyDay estimated from your history" />}
              </span>
              {loading && (
                <>
                  <span className="stack" aria-hidden="true" />
                  <span className="w m-loading-t">Loading</span>
                </>
              )}
              {!future && !loading && x.elapsed_ms > 0 && (
                <>
                  <span className="stack">
                    {ORDER.map((k) => {
                      const ms = x.totals.find((t) => t.key === k)?.ms ?? 0;
                      return ms > 0 ? <i key={k} style={{ height: `${(ms / len) * 100}%`, ["--f" as string]: ms / len, background: catColor(k) }} title={`${k} ${dur(ms)}`} /> : null;
                    })}
                  </span>
                  <span className="w" style={{ opacity: 0.45 + 0.55 * (work / maxWork) }}>
                    {work > 0 ? dur(work) : ""}
                  </span>
                </>
              )}
            </button>
          );
        })}
        {!days && <p className="hxm-wait">Adding up the month…</p>}
        {bare && days && <p className="hxm-foot">{summary}</p>}
      </div>
      {proj.size > 0 && (
        <div className="hxm-proj">
          {[...proj]
            .sort((a, b) => b[1] - a[1])
            .slice(0, 6)
            .map(([n, ms]) => (
              <span key={n}>
                <b>{n}</b> {dur(ms)}
              </span>
            ))}
        </div>
      )}
    </section>
  );
}
