import { THIS_MAC, YOUR_MAC } from "../platform";
import { useEffect, useState } from "react";
import "@fontsource/bricolage-grotesque/latin-500.css";
import "@fontsource/bricolage-grotesque/latin-600.css";
import "./onboarding.css";
import "./plans.css";
import "./fun.css";
import { md } from "./api";
import { BUILD_GUIDE_URL, PRICE, TRIAL_DAYS } from "./plan";
import { MydayMark } from "./ui";

/**
 * Review screens for the paid entry and the trial (preview only, #plans). The entry itself is
 * also used by onboarding. Nothing here is wired to Stripe yet.
 */

const SCREENS = [
  ["entry", "Paid entry"],
  ["badge", "Trial in the app"],
  ["ended", "Trial ended"],
] as const;
type Screen = (typeof SCREENS)[number][0];

const screenFromHash = (): Screen => {
  const s = location.hash.split("/")[1] as Screen;
  return SCREENS.some(([k]) => k === s) ? s : "entry";
};

export default function Plans() {
  const [s, setS] = useState<Screen>(screenFromHash);
  useEffect(() => {
    const on = () => setS(screenFromHash());
    window.addEventListener("hashchange", on);
    return () => window.removeEventListener("hashchange", on);
  }, []);
  return (
    <div className="m m-ob-win m-fun">
      <nav className="m-pl-review">
        <span className="m-small m-muted">Review</span>
        {SCREENS.map(([k, label]) => (
          <a key={k} href={`#plans/${k}`} className={s === k ? "on" : ""}>
            {label}
          </a>
        ))}
      </nav>
      <main className="m-ob-scroll">
        <div className="m-body" style={{ maxWidth: 1040, margin: "0 auto" }}>
          {s === "entry" && <PaidEntry onStart={() => undefined} />}
          {s === "badge" && <Badge />}
          {s === "ended" && <Ended />}
        </div>
      </main>
    </div>
  );
}

function StepTitle({ children }: { children: React.ReactNode }) {
  return (
    <div className="m-steptitle">
      <MydayMark size={30} live />
      <h2 className="m-display">{children}</h2>
    </div>
  );
}

/** A word with a marker swipe behind it (the swipe draws itself in). */
export function HL({ children }: { children: React.ReactNode }) {
  return <mark className="m-hl">{children}</mark>;
}

/** A terminal that types the build, line by line, on a loop. */
function BuildTerminal() {
  const lines = [
    ["$", "gh repo clone Ghaith-Ayadi/myday-app"],
    ["$", "cd myday-app && npm i"],
    ["$", "npm run app:build"],
    ["✓", "MyDay.app built. Free forever."],
  ];
  return (
    <div className="m-term" aria-hidden="true">
      <div className="m-term-bar">
        <i />
        <i />
        <i />
      </div>
      {lines.map(([p, t], k) => (
        <div key={k} className={`m-term-l ${p === "✓" ? "ok" : ""}`} style={{ ["--k" as string]: k, ["--n" as string]: t.length }}>
          <span className="p">{p}</span>
          <span className="t">{t}</span>
        </div>
      ))}
    </div>
  );
}

/** The paid entry: shown after the three-steps primer when the build has the paywall on. */
export function PaidEntry({ onStart }: { onStart: () => void }) {
  const [pick, setPick] = useState<"trial" | "build">("trial");
  const start = () => {
    // The trial clock lives on this Mac; no account, no card.
    md.getSetting("trial_started")
      .then((v) => (v ? undefined : md.setSetting("trial_started", new Date().toISOString())))
      .catch(() => undefined)
      .finally(onStart);
  };
  return (
    <div className="m-pl-entry m-fun-entry">
      <h1 className="m-fun-h1 hero">
        Try it for {TRIAL_DAYS} days.
        <br />
        Or build it yourself for free, <HL>no grudge</HL> 😉
      </h1>
      <p className="m-fun-lead">Free for {TRIAL_DAYS} days, then {PRICE} a month. No credit card, cancel anytime. Either way, everything runs on {YOUR_MAC}.</p>
      <div className="m-pl-two" role="radiogroup" aria-label="How you'd like to run MyDay">
        <button className="m-pl-card m-fun-tile" role="radio" aria-checked={pick === "trial"} onClick={() => setPick("trial")}>
          <span className="m-tile-check" aria-hidden="true">
            ✓
          </span>
          <span className="big">
            {TRIAL_DAYS} days <HL>free</HL>
          </span>
          <span className="m-num sub">then {PRICE}/month</span>
          <div className="m-trial-cal" aria-hidden="true">
            {Array.from({ length: TRIAL_DAYS }, (_, d) => (
              <i key={d} style={{ ["--d" as string]: d }} />
            ))}
          </div>
          <ul>
            <li>No credit card, no account</li>
            <li>Every feature</li>
            <li>Cancel anytime, keep your data</li>
          </ul>
        </button>
        <button className="m-pl-card m-fun-tile" role="radio" aria-checked={pick === "build"} onClick={() => setPick("build")}>
          <span className="m-tile-check" aria-hidden="true">
            ✓
          </span>
          <span className="big">Build it yourself</span>
          <span className="m-num sub">free forever · MIT</span>
          <BuildTerminal />
          <ul>
            <li>The whole app is on GitHub</li>
            <li>Follow the guide, build on {YOUR_MAC}</li>
          </ul>
        </button>
      </div>
      <div className="m-rowx" style={{ justifyContent: "center", marginTop: 26 }}>
        {pick === "trial" ? (
          <button className="m-btn primary m-pl-cta m-fun-cta" onClick={start}>
            Start my {TRIAL_DAYS} days <span aria-hidden="true">→</span>
          </button>
        ) : (
          <button className="m-btn primary m-pl-cta m-fun-cta" onClick={() => md.openLink(BUILD_GUIDE_URL).catch(() => undefined)}>
            Open the guide on GitHub <span aria-hidden="true">→</span>
          </button>
        )}
      </div>
      <p className="m-small m-muted" style={{ marginTop: 14 }}>
        Already subscribed? <a href="#plans/entry">Restore your subscription</a>
      </p>
    </div>
  );
}

function Badge() {
  return (
    <>
      <StepTitle>The trial, once you're in</StepTitle>
      <div className="m-pl-badges">
        <div>
          <h4 className="m-h4">Day page title bar</h4>
          <div className="m-pl-bar">
            <span className="m-rowx" style={{ gap: 8 }}>
              <MydayMark size={18} live /> Today
            </span>
            <span className="m-pl-pill">Trial · 18 days left</span>
          </div>
          <p className="m-small m-muted">Quiet until the last 5 days, then the pill turns amber. Clicking it opens Settings › Plan.</p>
        </div>
        <div>
          <h4 className="m-h4">Settings › Plan</h4>
          <div className="m-pl-plan">
            <div className="m-between">
              <b>Free trial</b>
              <span className="m-small m-muted">ends 19 Dec</span>
            </div>
            <div className="m-pl-meter">
              <i style={{ width: `${(9 / TRIAL_DAYS) * 100}%` }} />
            </div>
            <span className="m-small m-muted">
              Day 9 of {TRIAL_DAYS}. Then {PRICE}/month, cancel anytime.
            </span>
            <div className="m-rowx" style={{ marginTop: 10 }}>
              <button className="m-btn primary">Subscribe</button>
              <button className="m-btn ghost">Build it yourself instead</button>
            </div>
          </div>
          <div className="m-pl-plan" style={{ marginTop: 12 }}>
            <div className="m-between">
              <b>Subscribed</b>
              <span className="m-small m-muted">renews 3 Jan · {PRICE}</span>
            </div>
            <div className="m-rowx" style={{ marginTop: 8 }}>
              <button className="m-btn">Manage or cancel</button>
            </div>
          </div>
        </div>
      </div>
    </>
  );
}

const STATEMENT = [
  ["Work", 131, "var(--work)"],
  ["People", 37, "var(--people)"],
  ["Play", 44, "var(--play)"],
] as const;

function Ended() {
  const total = STATEMENT.reduce((a, x) => a + x[1], 0);
  return (
    <div className="m-pl-entry m-fun-entry">
      <h1 className="m-fun-h1 hero">
        Your {TRIAL_DAYS} days are <HL>up</HL>.
      </h1>
      <p className="m-fun-lead">Here's your time statement. Those hours stay on {THIS_MAC} whatever you choose.</p>
      <div className="m-receipt" aria-label={`Time statement: ${total} hours sorted`}>
        <div className="m-receipt-head">
          <MydayMark size={28} live />
          <b>Time statement</b>
          <span className="m-num">{TRIAL_DAYS} days</span>
        </div>
        {STATEMENT.map(([k, h, c], i) => (
          <div key={k} className="m-receipt-row" style={{ ["--i" as string]: i }}>
            <i style={{ background: c }} />
            <span>{k}</span>
            <span className="dots" />
            <span className="m-num">{h}h</span>
          </div>
        ))}
        <div className="m-receipt-total">
          <span>Sorted</span>
          <span className="m-num">{total}h</span>
        </div>
      </div>
      <div className="m-pl-two">
        <div className="m-pl-card m-fun-tile static">
          <span className="big">Keep going</span>
          <span className="m-num sub">{PRICE}/month</span>
          <ul>
            <li>Pay on Stripe's page, no account to make</li>
            <li>Cancel anytime from Settings</li>
          </ul>
          <button className="m-btn primary m-pl-cta m-fun-cta">Subscribe</button>
        </div>
        <div className="m-pl-card m-fun-tile static">
          <span className="big">Build it yourself</span>
          <span className="m-num sub">free forever</span>
          <ul>
            <li>Your data carries over to your own build</li>
            <li>Same app, same database</li>
          </ul>
          <button className="m-btn m-pl-cta">Open the guide</button>
        </div>
      </div>
      <p className="m-small m-muted" style={{ marginTop: 14 }}>
        Until then, tracking is paused and your past days stay readable. <a href="#plans/ended">Export everything</a>
      </p>
    </div>
  );
}
