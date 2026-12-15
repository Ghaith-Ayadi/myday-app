/**
 * First launch on iPhone: what the phone adds, Apple Health, the watch question (only when Health is
 * on and no watch or ring writes to it), Location (Always), then pairing with
 * the Mac, which opens the camera on the Mac's code in one tap. Someone with no Mac yet gets
 * trymyday.com and can carry on with the phone alone. The same marker titles, Bricolage headlines
 * and Dome as the Mac's onboarding, sized for one thumb.
 *
 * Shown while the phone is not paired and `phone_onboarding` is not "done"; Setup can open it again
 * on the pairing step.
 */
import "@fontsource/bricolage-grotesque/latin-500.css";
import "@fontsource/bricolage-grotesque/latin-600.css";
import "../fun.css";
import "./phone-onboarding.css";
import { GuideChips } from "./Wearables";
import { PLACES_ON, phoneSteps, watchStep, type PhoneStep } from "../onboardingFlow";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { md, type PhoneState } from "../api";
import { HL } from "../Plans";
import { errText } from "../ui";
import { setEyes } from "./pullCast";
import workArt from "../assets/cast/work.svg";
import peopleArt from "../assets/cast/people.svg";
import playArt from "../assets/cast/play.svg";
import sleepArt from "../assets/cast/sleep.svg";
import moveArt from "../assets/cast/move.svg";
import awayArt from "../assets/cast/away.svg";

const CAST = { work: workArt, people: peopleArt, play: playArt, sleep: sleepArt, move: moveArt, away: awayArt };
type Who = keyof typeof CAST;

/** One of the cast, as a sticker: a little tilt, a springy pop. */
function Cast({ who, size = 56, rot = 0, delay = 0, className = "" }: { who: Who; size?: number; rot?: number; delay?: number; className?: string }) {
  return <img className={`pob-cast ${className}`} src={CAST[who]} width={size} height={size} alt="" style={{ ["--rot" as string]: `${rot}deg`, animationDelay: `${delay}ms` }} />;
}

export const SITE = "https://trymyday.com";
type Step = PhoneStep | "paired";

/** Whether to show onboarding: not paired and never finished (or `?onboarding` in a preview). */
export async function needsOnboarding(): Promise<boolean> {
  if (new URLSearchParams(location.search).has("onboarding")) return true;
  const [done, st] = await Promise.all([md.getSetting("phone_onboarding").catch(() => null), md.phoneState().catch(() => null)]);
  return done !== "done" && !st?.paired;
}

export default function PhoneOnboarding({ start = "hi", onDone }: { start?: Step; onDone: () => void }) {
  const [step, setStepRaw] = useState<Step>(start);
  const [st, setSt] = useState<PhoneState | null>(null);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  // Asked once Health is allowed and no watch or ring writes to it (onboardingFlow.watchStep).
  const [askWatch, setAskWatch] = useState(start === "watch");
  const [wearsOne, setWearsOne] = useState(false);
  const steps = phoneSteps(askWatch);
  const dir = useRef(1);
  const load = () =>
    md
      .phoneState()
      .then((s) => {
        setSt(s);
        return s;
      })
      .catch(() => null);
  useEffect(() => {
    load();
    // Coming back from the Settings app: read the switches again.
    const onVis = () => document.visibilityState === "visible" && load();
    document.addEventListener("visibilitychange", onVis);
    return () => document.removeEventListener("visibilitychange", onVis);
  }, []);
  // The Dome looks up from the page while you set it up, and winks at the good moments.
  useEffect(() => {
    setEyes({ open: 1, look: 0, wink: false });
    return () => setEyes({ open: 0, look: 0, wink: false });
  }, []);
  const wink = () => {
    setEyes({ wink: true });
    window.setTimeout(() => setEyes({ wink: false }), 420);
  };

  const order = (s: Step, list: readonly Step[] = steps) => (s === "paired" ? list.length : list.indexOf(s));
  const go = (s: Step, list: readonly Step[] = steps) => {
    dir.current = order(s, list) >= order(step, list) ? 1 : -1;
    setErr(null);
    setStepRaw(s);
    window.scrollTo(0, 0);
  };
  const next = async () => {
    if (step === "health") {
      // Seen a watch or ring: done, nothing more said. Health off: nothing to go on, nothing asked.
      const list = st?.health === "granted" ? await md.healthDevices().catch(() => null) : null;
      const ask = watchStep(st?.health, list) === "ask";
      setAskWatch(ask);
      setWearsOne(false);
      const list2 = phoneSteps(ask);
      return go(list2[list2.indexOf("health") + 1], list2);
    }
    go(steps[Math.min(steps.length - 1, order(step) + 1)]);
  };
  const back = () => go(steps[Math.max(0, order(step) - 1)]);
  const finish = async () => {
    await md.setSetting("phone_onboarding", "done").catch(() => undefined);
    onDone();
  };
  const run = async (f: () => Promise<unknown>) => {
    setBusy(true);
    setErr(null);
    try {
      await f();
    } catch (e) {
      setErr(errText(e));
    }
    await load();
    setBusy(false);
  };

  const scan = () =>
    run(async () => {
      const payload = await md.scanPairing();
      if (!payload) return; // cancelled
      await md.pair(payload);
      wink();
      go("paired");
    });

  const idx = order(step);
  return (
    <div className="hx pob m-fun">
      <header className="pob-top">
        {step !== "hi" && step !== "paired" ? (
          <button className="pob-back" onClick={back} aria-label="Back">
            <span aria-hidden="true">‹</span> Back
          </button>
        ) : (
          <span />
        )}
        <span className="pob-dots" aria-label={`Step ${Math.min(idx, steps.length - 1) + 1} of ${steps.length}`}>
          {steps.map((s, i) => (
            <i key={s} className={i < idx ? "done" : i === idx ? "on" : ""} />
          ))}
        </span>
        {step !== "paired" ? (
          <button className="pob-skip" onClick={finish}>
            Later
          </button>
        ) : (
          <span />
        )}
      </header>

      <main className="pob-stage" key={step} style={{ ["--dir" as string]: dir.current }}>
        {step === "hi" && <Hi />}
        {step === "health" && <Health st={st} />}
        {step === "watch" && <Watch yes={wearsOne} />}
        {step === "location" && <Location st={st} />}
        {step === "pair" && <Pair busy={busy} onPhrase={(p) => run(async () => (await md.pairPhrase(p), wink(), go("paired")))} />}
        {step === "paired" && <Paired name={st?.mac_name ?? "your Mac"} />}
        {err && <p className="pob-err">{err}</p>}
      </main>

      <footer className="pob-foot">
        {step === "hi" && <Cta onClick={next}>Let's set it up</Cta>}
        {step === "health" &&
          (st?.health === "granted" || st?.health === "unavailable" ? (
            <Cta onClick={next}>Continue</Cta>
          ) : (
            <>
              <Cta busy={busy} onClick={() => (st?.health === "denied" ? md.openLink("app-settings:") : run(() => md.requestHealth()))}>
                {st?.health === "denied" ? "Open Settings" : "Allow Apple Health"}
              </Cta>
              <button className="pob-ghost" onClick={next}>
                Not now
              </button>
            </>
          ))}
        {step === "watch" &&
          (wearsOne ? (
            <Cta onClick={next}>Continue</Cta>
          ) : (
            <>
              <Cta onClick={() => setWearsOne(true)}>Yes, I wear one</Cta>
              <button className="pob-ghost" onClick={next}>
                No
              </button>
            </>
          ))}
        {step === "location" &&
          (st?.location === "granted" || st?.location === "unavailable" ? (
            <Cta onClick={next}>Next: your Mac</Cta>
          ) : (
            <>
              <Cta busy={busy} onClick={() => (st?.location === "denied" ? md.openLink("app-settings:") : run(() => md.requestLocation()))}>
                {st?.location === "denied" ? "Open Settings" : "Allow Location"}
              </Cta>
              <button className="pob-ghost" onClick={next}>
                Not now
              </button>
            </>
          ))}
        {step === "pair" && (
          <>
            <Cta busy={busy} onClick={scan} icon={<CameraIcon />}>
              Scan the QR code
            </Cta>
            <button className="pob-ghost" onClick={finish}>
              Carry on without a Mac
            </button>
          </>
        )}
        {step === "paired" && <Cta onClick={finish}>See my day</Cta>}
      </footer>
    </div>
  );
}

function Cta({ children, onClick, busy, icon }: { children: ReactNode; onClick: () => void; busy?: boolean; icon?: ReactNode }) {
  return (
    <button className="pob-cta" onClick={onClick} disabled={busy} aria-busy={busy || undefined}>
      {icon}
      {children}
      {!icon && <span aria-hidden="true">→</span>}
    </button>
  );
}

function Title({ children, sub }: { children: ReactNode; sub?: ReactNode }) {
  return (
    <div className="pob-title">
      <h1 className="m-fun-h1">{children}</h1>
      {sub && <p className="pob-sub">{sub}</p>}
    </div>
  );
}

function Hi() {
  return (
    <>
      <div className="pob-lineup" aria-hidden="true">
        <div className="pob-side">
          <Cast who="work" size={54} rot={-6} delay={150} />
          <Cast who="people" size={54} rot={4} delay={260} />
          <Cast who="play" size={54} rot={-3} delay={370} />
          <span className="pob-tag">Mac</span>
        </div>
        <span className="pob-plus">+</span>
        <div className="pob-side phone">
          <Cast who="sleep" size={54} rot={5} delay={700} />
          <Cast who="move" size={54} rot={-5} delay={810} />
          <Cast who="away" size={54} rot={3} delay={920} />
          <span className="pob-tag">iPhone</span>
        </div>
      </div>
      <Title sub="Your Mac already sees your apps, sites and calls. This iPhone fills in the rest of the 24 hours.">
        Your Mac sees the work. Your iPhone sees <HL>the rest</HL>.
      </Title>
      <ol className="pob-list">
        <li style={{ ["--i" as string]: 0 }}>
          <Cast who="sleep" size={38} rot={-6} />
          <b>Apple Health</b>
          <span>Sleep, workouts and steps</span>
        </li>
        {PLACES_ON && (
          <li style={{ ["--i" as string]: 1 }}>
            <Cast who="away" size={38} rot={5} />
            <b>Places</b>
            <span>Where you were, not how you got there</span>
          </li>
        )}
        <li style={{ ["--i" as string]: 2 }}>
          <Cast who="work" size={38} rot={-4} />
          <b>Your Mac</b>
          <span>Scan one code and it's the same day on both</span>
        </li>
      </ol>
    </>
  );
}

function Health({ st }: { st: PhoneState | null }) {
  const on = st?.health === "granted";
  return (
    <>
      <Title sub="Health already keeps your sleep, workouts and steps. MyDay reads them, never writes to Health, and nothing leaves your devices.">
        Let MyDay count your <HL>sleep</HL>.
      </Title>
      <div className="pob-card pob-peek">
        <Cast who="sleep" size={64} rot={8} delay={250} className="peek" />
        {[
          ["var(--sleep)", "Sleep", "23:40 to 07:15"],
          ["var(--move)", "Workouts", "Strength · 55 min"],
          ["var(--move)", "Steps", "8,412"],
          ["var(--people)", "Mindful minutes", "10 min"],
        ].map(([c, a, b], i) => (
          <div className="pob-row" key={a} style={{ ["--c" as string]: c, ["--i" as string]: i }}>
            <i />
            <b>{a}</b>
            <span>{b}</span>
          </div>
        ))}
      </div>
      {on && <p className="pob-ok">Apple Health is on.</p>}
      {st?.health === "denied" && <p className="pob-note">Health is off for MyDay. Turn it on in Settings › Health › Data Access › MyDay.</p>}
    </>
  );
}

/** Health is on and nothing writes to it from the wrist: do you wear something? Yes shows the guides. */
function Watch({ yes }: { yes: boolean }) {
  return (
    <>
      <Title
        sub={
          yes
            ? "Pick yours for a one-minute guide. In its app, turn on sharing with Apple Health, and your sleep and workouts come in from there."
            : "Apple Health doesn't show one yet. If you wear one, MyDay can get your sleep and workouts from it."
        }
      >
        Do you wear a <HL>watch</HL> or ring?
      </Title>
      <div className="pob-card pob-peek">
        <Cast who="move" size={64} rot={-7} delay={250} className="peek" />
        {[
          ["var(--sleep)", "Sleep", "watch or ring"],
          ["var(--move)", "Workouts", "watch or ring"],
          ["var(--move)", "Steps", "watch or ring"],
        ].map(([c, a, b], i) => (
          <div className="pob-row" key={a} style={{ ["--c" as string]: c, ["--i" as string]: i }}>
            <i />
            <b>{a}</b>
            <span>{b}</span>
          </div>
        ))}
      </div>
      {yes && (
        <div className="pob-watch">
          <GuideChips />
        </div>
      )}
    </>
  );
}

function Location({ st }: { st: PhoneState | null }) {
  const on = st?.location === "granted";
  return (
    <>
      <Title sub="iOS tells MyDay when you arrive somewhere and when you leave. No route, no GPS trail, and the spots stay on this iPhone.">
        Places, not a <HL>GPS trail</HL>.
      </Title>
      <div className="pob-card pob-places pob-peek">
        <Cast who="away" size={64} rot={-6} delay={250} className="peek" />
        <div className="pob-row" style={{ ["--c" as string]: "var(--people)", ["--i" as string]: 0 }}>
          <i />
          <b>Noodle bar</b>
          <span>12:30 to 13:30</span>
        </div>
        <div className="pob-row" style={{ ["--c" as string]: "var(--move)", ["--i" as string]: 1 }}>
          <i />
          <b>Gym</b>
          <span>18:00 to 19:00</span>
        </div>
      </div>
      {on ? (
        <p className="pob-ok">Location is on, set to Always.</p>
      ) : st?.location === "denied" ? (
        <p className="pob-note">Location is off for MyDay. In Settings, pick Location, then Always.</p>
      ) : (
        <p className="pob-tip">
          <b>iOS asks twice.</b> Pick <em>Allow While Using App</em> first, then <em>Change to Always Allow</em>. Places only work with Always.
        </p>
      )}
    </>
  );
}

/** One screen: get the Mac app, show the code there, scan it here (or carry on without a Mac). */
function Pair({ busy, onPhrase }: { busy: boolean; onPhrase: (p: string) => void }) {
  const [open, setOpen] = useState(false);
  const [phrase, setPhrase] = useState("");
  const [sent, setSent] = useState<string | null>(null);
  const share = async () => {
    const nav = navigator as Navigator & { share?: (d: ShareData) => Promise<void> };
    try {
      if (nav.share) {
        await nav.share({ title: "MyDay for Mac", text: "Get MyDay for Mac", url: SITE });
        return;
      }
    } catch (e) {
      if ((e as Error)?.name === "AbortError") return;
    }
    try {
      await navigator.clipboard.writeText(SITE);
      setSent("Link copied. Paste it on your Mac.");
    } catch {
      setSent("Open trymyday.com on your Mac.");
    }
  };
  return (
    <>
      <Title sub="One code on the Mac, one scan here, and both show the same day.">
        Now say hi to your <HL>Mac</HL>.
      </Title>
      <MacScene k={3} />
      <ol className="pob-steps">
        <li>
          Get MyDay for Mac at{" "}
          <button className="pob-inline" onClick={() => md.openLink(SITE)}>
            trymyday.com
          </button>
          .{" "}
          <button className="pob-inline soft" onClick={share}>
            Send the link to my Mac
          </button>
          {sent && <span className="pob-sent">{sent}</span>}
        </li>
        <li>
          In MyDay on the Mac, go to <b>Settings › Devices and sync</b> and click <b>Show code</b>.
        </li>
        <li>
          Tap <b>Scan the QR code</b> below and point the camera at it.
        </li>
      </ol>
      {open ? (
        <div className="pob-phrase">
          <label htmlFor="pob-phrase">The Mac's recovery phrase, twelve words</label>
          <textarea id="pob-phrase" rows={3} value={phrase} onChange={(e) => setPhrase(e.target.value)} placeholder="twelve words" autoCapitalize="none" autoCorrect="off" spellCheck={false} />
          <button className="pob-small" disabled={busy || phrase.trim().split(/\s+/).length < 12} onClick={() => onPhrase(phrase.trim())}>
            Pair with the phrase
          </button>
        </div>
      ) : (
        <button className="pob-link" onClick={() => setOpen(true)}>
          No camera handy? Type the recovery phrase instead
        </button>
      )}
    </>
  );
}

/** The top of the Mac Settings sidebar (copied from settings/SettingsPage.tsx so the phone needn't load Settings). */
const NAV = [
  { id: "general", label: "General", color: "#8e8e93", icon: "M8 2.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11Zm0 2v3.6l2.4 1.4" },
  { id: "plan", label: "Plan", color: "#ff6a1a", icon: "M3 5h10v7H3zM3 7.5h10M5.5 10h2" },
  { id: "sources", label: "What MyDay reads", color: "#30d158", icon: "M8 2 3 4v4c0 3 2.2 5.2 5 6 2.8-.8 5-3 5-6V4L8 2Z" },
  { id: "devices", label: "Devices and sync", color: "#0a84ff", icon: "M5 2.5h6v11H5zM7.5 11.5h1" },
  { id: "projects", label: "Projects", color: "#4766d1", icon: "M5.5 7a2 2 0 1 0 0-4 2 2 0 0 0 0 4Zm5.5 0a2 2 0 1 0 0-4 2 2 0 0 0 0 4ZM2 13c0-2 1.6-3.5 3.5-3.5S9 11 9 13m-1.5-1.8c.6-1 1.9-1.7 3.5-1.7 1.9 0 3.5 1.5 3.5 3.5" },
  { id: "rules", label: "Rules", color: "#5e5ce6", icon: "M3 4h10M3 8h6M3 12h8m2-5 2 1.5-2 1.5" },
  { id: "labeling", label: "Labeling", color: "#bf5af2", icon: "M3 8.5 6.5 12 13 4.5" },
  { id: "claude", label: "Claude", color: "#d97757", icon: "M8 2.5v11M2.5 8h11M4.1 4.1l7.8 7.8M11.9 4.1l-7.8 7.8" },
];

/**
 * The real Mac window, drawn small: the Journal's toolbar, then Settings with its sidebar, then
 * Devices and sync with the code. A pointer walks through it in step with the list below.
 */
function MacScene({ k }: { k: number }) {
  const inSettings = k >= 1;
  return (
    <div className={`pob-scene k${k}`} aria-hidden="true">
      <div className="pob-mac">
        <div className="pob-win">
          <div className="pob-bar">
            <span className="lights">
              <i />
              <i />
              <i />
            </span>
            <span className="seg">
              <span>Day</span>
              <span>Week</span>
              <span>Month</span>
            </span>
            <span className="pob-pill">+ Add time</span>
            <span className={`pob-pill dark${k === 0 ? " hit" : ""}`}>Settings</span>
          </div>
          {inSettings ? (
            <div className="pob-body">
              <div className="pob-nav">
                <b>Settings</b>
                {NAV.map((x) => (
                  <span key={x.id} className={x.id === "devices" ? "on" : ""}>
                    <svg viewBox="0 0 16 16" style={{ background: x.color }}>
                      <path d={x.icon} fill="none" stroke="#fff" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
                    </svg>
                    {x.label}
                  </span>
                ))}
              </div>
              <div className="pob-pane">
                <div className="h">
                  <svg viewBox="0 0 16 16" style={{ background: "#0a84ff" }}>
                    <path d="M5 2.5h6v11H5zM7.5 11.5h1" fill="none" stroke="#fff" strokeWidth="1.5" strokeLinecap="round" />
                  </svg>
                  Devices and sync
                </div>
                <div className="grp">iPhone</div>
                <div className="card">
                  <div className="row">
                    <span>
                      Pair an iPhone
                      <small>Scan the code with MyDay on the iPhone.</small>
                    </span>
                    <span className={`pob-mbtn${k === 2 ? " hit" : ""}`}>{k >= 3 ? "Hide code" : "Show code"}</span>
                  </div>
                  <div className={`qrrow${k >= 3 ? " open" : ""}`}>
                    <FakeQr />
                    <span>
                      Check that the iPhone shows the same fingerprint:
                      <code>7F3A 19C2 8B04</code>
                    </span>
                  </div>
                </div>
              </div>
            </div>
          ) : (
            <div className="pob-journal">
              <b>Friday</b>
              <small>9 h 40 min sorted so far</small>
              <div className="band">
                {[["var(--sleep)", 28], ["var(--work)", 22], ["var(--people)", 8], ["var(--work)", 18], ["var(--play)", 10], ["var(--move)", 6]].map(([c, w], i) => (
                  <i key={i} style={{ background: c as string, flex: w as number }} />
                ))}
              </div>
              <div className="lines">
                <i />
                <i />
                <i />
              </div>
            </div>
          )}
        </div>
        <div className="pob-base" />
        <svg className="pob-cursor" viewBox="0 0 16 22" width="14" height="19">
          <path d="M1 1v17l4.6-4.3 3 6.8 3-1.3-3-6.7H15Z" fill="#111" stroke="#fff" strokeWidth="1.3" strokeLinejoin="round" />
        </svg>
      </div>
      <div className="pob-phone">
        <div className="pob-lens">
          <FakeQr small />
        </div>
      </div>
    </div>
  );
}

/** Looks like a QR code; pairs with nothing. */
function FakeQr({ small }: { small?: boolean }) {
  const n = 21;
  const cells: [number, number][] = [];
  let seed = 7;
  const rnd = () => ((seed = (seed * 9301 + 49297) % 233280) / 233280);
  const finder = (x: number, y: number) => [[0, 0], [n - 7, 0], [0, n - 7]].some(([a, b]) => x >= a && x < a + 7 && y >= b && y < b + 7);
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) if (!finder(x, y) && rnd() > 0.52) cells.push([x, y]);
  return (
    <svg className={`pob-qr${small ? " small" : ""}`} viewBox={`-1 -1 ${n + 2} ${n + 2}`}>
      <rect x={-1} y={-1} width={n + 2} height={n + 2} fill="#fff" rx={1.2} />
      {[[0, 0], [n - 7, 0], [0, n - 7]].map(([x, y]) => (
        <g key={`${x}${y}`}>
          <rect x={x + 0.5} y={y + 0.5} width={6} height={6} fill="none" stroke="#1b1c1d" strokeWidth={1} rx={1} />
          <rect x={x + 2} y={y + 2} width={3} height={3} fill="#1b1c1d" rx={0.6} />
        </g>
      ))}
      {cells.map(([x, y]) => (
        <rect key={`${x}-${y}`} x={x} y={y} width={1} height={1} fill="#1b1c1d" />
      ))}
    </svg>
  );
}

function Paired({ name }: { name: string }) {
  return (
    <>
      <div className="pob-party" aria-hidden="true">
        {(["work", "people", "play", "sleep", "move", "away"] as Who[]).map((w, i) => (
          <Cast key={w} who={w} size={52} rot={[-8, 6, -4, 8, -6, 4][i]} delay={120 + i * 90} className="jump" />
        ))}
      </div>
      <Title sub="Your Mac's day is on its way. The first sync can take a minute, then it keeps itself up to date.">
        Paired with <HL>{name}</HL>.
      </Title>
    </>
  );
}

function CameraIcon() {
  return (
    <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M4 8h3l2-2.5h6L17 8h3a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V9a1 1 0 0 1 1-1Z" />
      <circle cx="12" cy="13" r="3.6" />
    </svg>
  );
}
