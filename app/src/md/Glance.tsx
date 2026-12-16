import { MOD } from "../platform";
import { useCallback, useEffect, useState } from "react";
import { api, type Status } from "../api";
import { useFlyRow } from "../flyout";
import { md, type DayView, type PhoneData } from "./api";
import { settleWords, useSort } from "./home/shared";
import { asOf, ProjectMark, cardTitle, catColor, span, catName, fmtDur, hhmm, HourTicks, pickTotals, Strip, Totals, useVisibleInterval } from "./ui";

/** The menu bar glance (spec 5.1): live dot, today in five categories, a 24 h strip, the current block. */
/** The last day drawn, kept across the popover's remount on hide so it shows at once on the next click. */
const kept: { view: DayView | null; phone: PhoneData | null; paused: number } = { view: null, phone: null, paused: 0 };

export function Glance({ status }: { status: Status | null }) {
  const [view, setView] = useState<DayView | null>(kept.view);
  const [phone, setPhone] = useState<PhoneData | null>(kept.phone);
  const [paused, setPaused] = useState<number>(kept.paused);
  const [now, setNow] = useState(Date.now());

  const load = useCallback(() => {
    setNow(Date.now());
    md.day(null)
      .then((v) => {
        kept.view = v;
        setView(v);
      })
      .catch(() => undefined);
    md.phoneData()
      .then((p) => {
        kept.phone = p;
        setPhone(p);
      })
      .catch(() => setPhone(null));
    md.getSetting("paused_until")
      .then((v) => {
        kept.paused = Number(v) || 0;
        setPaused(kept.paused);
      })
      .catch(() => undefined);
  }, []);
  useEffect(load, [load]);
  useVisibleInterval(load, 30_000, [load]);
  // Opening the popover sorts the day again when the last sort is more than 10 minutes old.
  useSort(view, load);

  const isPaused = paused > now;
  const pause = async () => {
    const until = Date.now() + 3_600_000;
    await md.setSetting("paused_until", String(until));
    setPaused(until);
  };
  const resume = async () => {
    await md.setSetting("paused_until", "0");
    setPaused(0);
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey && (e.key === "o" || e.key === "O")) {
        e.preventDefault();
        md.openDay();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const d = view?.day;
  const card = d?.cards.find((c) => c.start <= now && c.end >= now - 5 * 60_000) ?? d?.cards[d.cards.length - 1];
  const live = status?.running && status.active && !status.locked && !isPaused;
  const app = status?.app_name;
  const title = status?.title || status?.domain;
  const nowLabel = isPaused ? "Paused" : !status?.running ? "Not tracking" : status.locked ? "Screen locked" : !status.active ? "Idle" : app ? (title ? `${app} · ${title}` : app) : "Tracking";
  const cardLive = card && card.end >= now - 5 * 60_000;
  const tops = card ? [...new Set(card.top.map((t) => t.app))].slice(0, 2).join(", ") : "";
  // The last block with windows (a session, not a break), for one-click fixes.
  const last = d ? [...d.cards].reverse().find((c) => c.window_ids.length > 0 && c.kind !== "break" && c.kind !== "off") : undefined;
  const [fixMsg, setFixMsg] = useState<string | null>(null);
  const flyRow = useFlyRow();
  const fixLast = async (category: string) => {
    if (!last) return;
    const project = category === "work" ? last.project ?? last.top.find((t) => t.project)?.project ?? null : null;
    try {
      await md.fixBlock({ start: last.start, end: last.end, windowIds: last.window_ids, category, project, always: false, span: true });
      setFixMsg(`Moved to ${catName(category, view?.categories)}${project ? ` · ${project}` : ""}`);
      load();
    } catch {
      setFixMsg("Could not change it");
    }
  };

  return (
    <div className="m m-glance">
      <div className="m-between" style={{ flexWrap: "nowrap" }}>
        <div className="m-rowx" style={{ gap: 8, minWidth: 0 }}>
          <span className={`m-dot ${live ? "" : "off"}`} />
          <b className="m-ellip">{nowLabel}</b>
        </div>
        {card && cardLive && <span className="m-num m-muted m-small" style={{ whiteSpace: "nowrap", flex: "none" }}>{fmtDur(now - card.start)}</span>}
      </div>
      <div className="m-muted m-small m-ellip" style={{ margin: "2px 0 12px" }}>
        {isPaused
          ? `Not recording until ${hhmm(paused)}`
          : card && cardLive
            ? [catName(card.category, view?.categories), card.project, tops].filter(Boolean).join(" · ")
            : live
              ? "Between sessions"
              : "No block right now"}
      </div>
      {d && <Strip day={d} cats={view?.categories} />}
      <HourTicks />
      {d && (
        <Totals
          totals={pickTotals(d.totals)}
          cats={view?.categories}
          compact
          rowProps={(t) => {
            const r = flyRow({ key: t.key, name: t.name, ms: t.ms }, "mdcat");
            return { open: r.isOpen, props: r.props };
          }}
        />
      )}
      {phone?.readable && phone.latest && now - phone.latest > 30 * 60_000 && (
        <div className="m-xs m-faint" style={{ marginTop: 4 }} title="iOS syncs Screen Time to this Mac while the iPhone is unlocked on the same Wi-Fi.">
          Phone as of {asOf(phone.latest)}
        </div>
      )}
      {view && view.unsure_blocks > 0 && (
        <button className="m-unsure-link" onClick={() => md.openDay()}>
          <span className="m-unsure">{view.unsure_blocks} unsure</span> Review them in MyDay ›
        </button>
      )}
      {last && (
        <>
          <div className="m-h4" style={{ marginTop: 10, marginBottom: 5 }}>
            {last.end >= now - 5 * 60_000 ? "This block" : "Last block"}
          </div>
          <div className="m-lastblock">
            <div className="m-rowx" style={{ gap: 6, minWidth: 0 }}>
              {last.project && <ProjectMark name={last.project} info={view?.projects.find((x) => x.name === last.project)} size={14} />}
              <b className="m-ellip">{cardTitle(last)}</b>
              <span className="m-num m-muted m-xs" style={{ marginLeft: "auto", whiteSpace: "nowrap" }}>
                {span(last.start, last.end)}
              </span>
            </div>
            <div className="m-xs m-muted m-ellip">{last.top.slice(0, 2).map((t) => t.label).join(", ")}</div>
            <div className="m-rowx" style={{ gap: 4, marginTop: 6 }}>
              {["work", "play", "other"].map((c) => (
                <button key={c} className={`m-chip ${last.category === c ? "on" : ""}`} onClick={() => fixLast(c)}>
                  <span className="m-sw" style={{ background: catColor(c, view?.categories) }} />
                  {catName(c, view?.categories)}
                </button>
              ))}
              {fixMsg && <span className="m-xs" style={{ color: "var(--live)", marginLeft: "auto" }}>{fixMsg}</span>}
            </div>
          </div>
        </>
      )}
      {d && d.projects.length > 0 && (
        <div className="m-glance-projects">
          {d.projects.slice(0, last ? 2 : 3).map((p) => (
            <span key={p.key} className={`m-rowx m-glance-proj ${flyRow({ key: p.name, name: p.name, ms: p.ms }, "mdproj").isOpen ? "open" : ""}`} style={{ gap: 6 }} {...flyRow({ key: p.name, name: p.name, ms: p.ms }, "mdproj").props}>
              <ProjectMark name={p.name} info={view?.projects.find((x) => x.name === p.name)} size={14} />
              <span className="m-ellip">{p.name}</span>
              <span className="m-num m-muted" style={{ marginLeft: "auto" }}>{fmtDur(p.ms)}</span>
            </span>
          ))}
        </div>
      )}
      <div style={{ flex: 1 }} />
      <hr className="m-hair" style={{ margin: "10px 0" }} />
      <div className="m-between" style={{ flexWrap: "nowrap" }}>
        {isPaused ? (
          <button className="m-btn" onClick={resume}>
            Resume
          </button>
        ) : (
          <button className="m-btn" onClick={pause}>
            Pause 1 hour
          </button>
        )}
        <button className="m-btn primary" onClick={() => md.openDay()}>
          Open MyDay <span className="m-kbd" style={{ color: "inherit", opacity: 0.6 }}>{MOD}O</span>
        </button>
      </div>
      <div className="m-between" style={{ marginTop: 8 }}>
        <span className="m-xs m-faint">{view?.devices.length ? `${view.devices.length} device${view.devices.length === 1 ? "" : "s"} · ${settleWords(view)}` : ""}</span>
        <button className="m-btn ghost sm" onClick={() => api.quit()}>
          Quit MyDay <span className="m-kbd">{MOD}Q</span>
        </button>
      </div>
    </div>
  );
}
