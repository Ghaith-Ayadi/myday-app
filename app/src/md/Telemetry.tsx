import { useEffect, useState } from "react";
import { md } from "./api";
import { Toggle } from "./ui";

/** What each box sends, in plain words. Shared by the last onboarding step and Settings › Privacy. */
export const TELEMETRY_KINDS = [
  {
    key: "crash" as const,
    setting: "telemetry_crash" as const,
    title: "Crash reports",
    when: "Only when something breaks or freezes",
    what: null,
    why: null,
  },
  {
    key: "usage" as const,
    setting: "telemetry_usage" as const,
    title: "Usage numbers",
    when: "Once a day, one small summary",
    what: "How often MyDay was sure, how many questions Quick check had, how often you corrected it and what kind of fix it was (work or play, which kind of project), how often work had no project, whether your iPhone's data is arriving, whether MyDay is keeping itself up to date, roughly how often you switch apps and browser tabs on this computer (only the order of magnitude: none, under 10, tens, hundreds, a thousand or more), and how long you spent in MyDay. Never your own hours.",
    why: "To make MyDay guess right more often, and to see which parts people actually use.",
  },
];

export const TELEMETRY_NEVER = "Never sent: window titles, URLs, app or site names, places, people, project or client names, screenshots, messages. No account, no email, no IP kept: just a random ID made for this.";

export type TelemetryChoice = { crash: boolean; usage: boolean };
type Preview = { crash: unknown; usage: unknown };

/** The exact payloads, from the app (yesterday's real summary) or the preview's example. */
export function useTelemetryPreview() {
  const [p, setP] = useState<Preview | null>(null);
  useEffect(() => {
    md.telemetryPreview()
      .then(setP)
      .catch(() => setP(null));
  }, []);
  return p;
}

/** The two boxes and the sample, for the last onboarding step. Both start unticked. */
export function TelemetryStep({ value, onChange }: { value: TelemetryChoice; onChange: (v: TelemetryChoice) => void }) {
  const preview = useTelemetryPreview();
  const [tab, setTab] = useState<"crash" | "usage">("usage");
  return (
    <div className="m-fun-cols m-tel">
      <div>
        <div className="m-lvl-opts">
          {TELEMETRY_KINDS.map((k) => {
            const on = value[k.key];
            return (
              <button
                key={k.key}
                className="m-fun-opt has-check"
                role="checkbox"
                aria-checked={on}
                onClick={() => {
                  onChange({ ...value, [k.key]: !on });
                  setTab(k.key);
                }}
                onMouseEnter={() => setTab(k.key)}
              >
                <span className="m-check" aria-hidden="true">
                  <svg viewBox="0 0 16 16">
                    <path d="M3.5 8.5l3 3 6-7" />
                  </svg>
                </span>
                <span className="body">
                  <span className="top">
                    <b>{k.title}</b>
                    <span className="price">{k.when}</span>
                  </span>
                  {k.what && (
                    <span className="d">
                      <span className="lbl">What</span> {k.what}
                    </span>
                  )}
                  {k.why && (
                    <span className="d">
                      <span className="lbl">Why</span> {k.why}
                    </span>
                  )}
                </span>
              </button>
            );
          })}
        </div>
        <ul className="m-fun-notes">
          <li>{TELEMETRY_NEVER}</li>
          <li>Both start off. Change your mind any time in Settings › Privacy.</li>
          <li>MyDay is open source: the code that sends this is in the repo.</li>
        </ul>
      </div>
      <div>
        <TelemetrySample preview={preview} tab={tab} setTab={setTab} value={value} />
      </div>
    </div>
  );
}

function TelemetrySample({ preview, tab, setTab, value }: { preview: Preview | null; tab: "crash" | "usage"; setTab: (t: "crash" | "usage") => void; value: TelemetryChoice }) {
  const body = preview ? JSON.stringify(preview[tab], null, 2) : "...";
  return (
    <div className="m-fun-paper m-tel-sample">
      <div className="m-tel-tabs" role="tablist" aria-label="What gets sent">
        {TELEMETRY_KINDS.map((k) => (
          <button key={k.key} role="tab" aria-selected={tab === k.key} className={tab === k.key ? "on" : ""} onClick={() => setTab(k.key)}>
            {k.title}
            <span className={`m-tel-state ${value[k.key] ? "yes" : ""}`}>{value[k.key] ? "will send" : "off"}</span>
          </button>
        ))}
      </div>
      <span className="m-small m-muted">{tab === "usage" ? "Exactly what yesterday's summary looks like, from this computer:" : "An example crash report, word for word:"}</span>
      <pre className="m-pre m-tel-pre">{body}</pre>
    </div>
  );
}

/** Settings › Privacy: the same two switches for people who already went through onboarding. */
export function TelemetrySettings() {
  const [v, setV] = useState<TelemetryChoice>({ crash: false, usage: false });
  const [last, setLast] = useState<string | null>(null);
  const [show, setShow] = useState(false);
  const preview = useTelemetryPreview();
  const [tab, setTab] = useState<"crash" | "usage">("usage");
  useEffect(() => {
    Promise.all([md.getSetting("telemetry_crash"), md.getSetting("telemetry_usage"), md.getSetting("telemetry_last_sent")])
      .then(([c, u, l]) => {
        setV({ crash: c === "on", usage: u === "on" });
        setLast(l);
      })
      .catch(() => undefined);
  }, []);
  const set = (k: (typeof TELEMETRY_KINDS)[number], on: boolean) => {
    setV((p) => ({ ...p, [k.key]: on }));
    md.setSetting(k.setting, on ? "on" : "off").catch(() => undefined);
  };
  return (
    <>
      <h4 className="m-h4" style={{ marginTop: 22 }}>
        Share with the developer
      </h4>
      <p className="m-small" style={{ margin: "0 0 8px" }}>
        Off unless you switch it on. {TELEMETRY_NEVER}
      </p>
      <div className="m-tel-kv">
        {TELEMETRY_KINDS.map((k) => (
          <div key={k.key} className="m-tel-row">
            <span>
              <b>{k.title}</b>
              <span className="m-small m-muted"> · {k.when}</span>
              {k.what && <div className="m-small m-muted">{k.what}</div>}
            </span>
            <Toggle on={v[k.key]} label={k.title} onChange={(on) => set(k, on)} />
          </div>
        ))}
      </div>
      <div className="m-rowx" style={{ marginTop: 10 }}>
        <button className="m-btn" onClick={() => setShow(!show)}>
          {show ? "Hide what's sent" : "See exactly what's sent"}
        </button>
        <span className="m-small m-muted">Last sent: {last ? new Date(Number(last)).toLocaleString("en-GB", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" }) : "never"}</span>
      </div>
      {show && (
        <div style={{ marginTop: 10 }}>
          <TelemetrySample preview={preview} tab={tab} setTab={setTab} value={v} />
        </div>
      )}
    </>
  );
}

/** iPhone Setup: the same two switches as the Mac's Settings › Privacy, as Setup cells. Each
 * device asks for itself, so the phone sends nothing until it is switched on here. */
export function PhoneTelemetry() {
  const [v, setV] = useState<TelemetryChoice>({ crash: false, usage: false });
  const [show, setShow] = useState(false);
  useEffect(() => {
    Promise.all([md.getSetting("telemetry_crash"), md.getSetting("telemetry_usage")])
      .then(([c, u]) => setV({ crash: c === "on", usage: u === "on" }))
      .catch(() => undefined);
  }, []);
  const set = (k: (typeof TELEMETRY_KINDS)[number], on: boolean) => {
    setV((p) => ({ ...p, [k.key]: on }));
    md.setSetting(k.setting, on ? "on" : "off").catch(() => undefined);
  };
  return (
    <>
      <div className="m-group">Share with the developer</div>
      {TELEMETRY_KINDS.map((k) => (
        <div className="m-cell" key={k.key}>
          <div>
            {k.title}
            <div className="d">{k.when}</div>
          </div>
          <Toggle on={v[k.key]} label={k.title} onChange={(on) => set(k, on)} />
        </div>
      ))}
      <p className="m-xs m-faint" style={{ marginTop: 8 }}>
        Off unless you switch it on. {TELEMETRY_NEVER}{" "}
        <button style={{ background: "none", border: 0, padding: 0, font: "inherit", color: "var(--live)", textDecoration: "underline" }} onClick={() => setShow(!show)}>
          {show ? "Hide what's sent" : "See exactly what's sent"}
        </button>
      </p>
      {show && <PhoneTelemetrySample />}
    </>
  );
}

function PhoneTelemetrySample() {
  const preview = useTelemetryPreview();
  const [tab, setTab] = useState<"crash" | "usage">("usage");
  return (
    <div style={{ marginTop: 8 }}>
      <div className="m-rowx" style={{ gap: 6, marginBottom: 6 }}>
        {TELEMETRY_KINDS.map((k) => (
          <button key={k.key} className={`m-btn sm${tab === k.key ? " primary" : ""}`} onClick={() => setTab(k.key)}>
            {k.title}
          </button>
        ))}
      </div>
      <pre className="m-pre m-tel-pre" style={{ fontSize: 11, maxHeight: 280, overflow: "auto" }}>
        {preview ? JSON.stringify(preview[tab], null, 2) : "..."}
      </pre>
    </div>
  );
}
