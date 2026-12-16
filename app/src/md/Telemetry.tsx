import { useEffect, useState } from "react";
import { md } from "./api";
import { Toggle } from "./ui";

/** App reports: on by default, one switch, no question in onboarding (Ayadi, 15-16 Dec 2026: "we
 *  follow the standard set by Mozilla and Proton"). How MyDay runs, never what you did. */
export const TELEMETRY_SETTING = "telemetry" as const;

/** The public page that lists every field MyDay sends. */
export const TELEMETRY_PAGE_URL = "https://trymyday.com/telemetry";

export const TELEMETRY_WHAT = "How MyDay is running, never what you did. We follow the standard set by Mozilla and Proton.";

export const TELEMETRY_DETAIL =
  "Crash reports when something breaks or freezes, and one small summary a day: how often MyDay was sure and how often you corrected it (as kinds, never names), Quick check, how often you opened MyDay and which screens, whether your iPhone is paired and its data arriving, and whether MyDay keeps itself up to date. Never your hours, apps, sites, titles, places, people or projects. No IP kept. Switching off also asks for this device's reports to be deleted.";

const SAMPLES = [
  { key: "usage" as const, title: "Daily summary" },
  { key: "crash" as const, title: "Crash report" },
];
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

function useSwitch() {
  const [on, setOn] = useState(true);
  useEffect(() => {
    md.getSetting(TELEMETRY_SETTING)
      .then((v) => setOn(v !== "off"))
      .catch(() => undefined);
  }, []);
  const set = (v: boolean) => {
    setOn(v);
    md.setSetting(TELEMETRY_SETTING, v ? "on" : "off").catch(() => undefined);
  };
  return [on, set] as const;
}

function PageLink() {
  return (
    <a href={TELEMETRY_PAGE_URL} target="_blank" rel="noreferrer" onClick={(e) => (e.preventDefault(), md.openLink(TELEMETRY_PAGE_URL).catch(() => undefined))}>
      Every field, on our site
    </a>
  );
}

/** Settings › Privacy: one switch. Off costs nothing: MyDay works exactly the same. */
export function TelemetrySettings() {
  const [on, set] = useSwitch();
  const [last, setLast] = useState<string | null>(null);
  const [show, setShow] = useState(false);
  const preview = useTelemetryPreview();
  const [tab, setTab] = useState<"crash" | "usage">("usage");
  useEffect(() => {
    md.getSetting("telemetry_last_sent")
      .then(setLast)
      .catch(() => undefined);
  }, []);
  return (
    <>
      <h4 className="m-h4" style={{ marginTop: 22 }}>
        App reports
      </h4>
      <div className="m-tel-kv">
        <div className="m-tel-row">
          <span>
            <b>Share app reports</b>
            <div className="m-small m-muted">{TELEMETRY_WHAT}</div>
          </span>
          <Toggle on={on} label="Share app reports" onChange={set} />
        </div>
      </div>
      <p className="m-small m-muted" style={{ margin: "8px 0 0" }}>
        {TELEMETRY_DETAIL} Turning this off changes nothing else in MyDay. <PageLink />
      </p>
      <div className="m-rowx" style={{ marginTop: 10 }}>
        <button className="m-btn" onClick={() => setShow(!show)}>
          {show ? "Hide what's sent" : "See exactly what's sent"}
        </button>
        <span className="m-small m-muted">Last sent: {last ? new Date(Number(last)).toLocaleString("en-GB", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" }) : "never"}</span>
      </div>
      {show && (
        <div className="m-fun-paper m-tel-sample" style={{ marginTop: 10 }}>
          <div className="m-tel-tabs" role="tablist" aria-label="What gets sent">
            {SAMPLES.map((k) => (
              <button key={k.key} role="tab" aria-selected={tab === k.key} className={tab === k.key ? "on" : ""} onClick={() => setTab(k.key)}>
                {k.title}
                <span className={`m-tel-state ${on ? "yes" : ""}`}>{on ? "sent" : "off"}</span>
              </button>
            ))}
          </div>
          <span className="m-small m-muted">{tab === "usage" ? "Exactly what yesterday's summary looks like, from this computer:" : "An example crash report, word for word:"}</span>
          <pre className="m-pre m-tel-pre">{preview ? JSON.stringify(preview[tab], null, 2) : "..."}</pre>
        </div>
      )}
    </>
  );
}

/** iPhone Setup: the same switch. The Mac's switch turns the phone's reports off too. */
export function PhoneTelemetry() {
  const [on, set] = useSwitch();
  const [show, setShow] = useState(false);
  return (
    <>
      <div className="m-group">App reports</div>
      <div className="m-cell">
        <div>
          Share app reports
          <div className="d">{TELEMETRY_WHAT}</div>
        </div>
        <Toggle on={on} label="Share app reports" onChange={set} />
      </div>
      <p className="m-xs m-faint" style={{ marginTop: 8 }}>
        {TELEMETRY_DETAIL} Off on your Mac means off here too. <PageLink />{" "}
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
        {SAMPLES.map((k) => (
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
