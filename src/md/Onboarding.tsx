import { useEffect, useId, useRef, useState } from "react";
import "@fontsource/bricolage-grotesque/latin-500.css";
import "@fontsource/bricolage-grotesque/latin-600.css";
import "./onboarding.css";
import "./fun.css";
import { inTauri } from "../api";
import { isWindows } from "../platform";
import { md, type PermissionKind, type SetupState } from "./api";
import { permGranted } from "./Sources";
import { HL, PaidEntry } from "./Plans";
import { keepLabel, ProjectsStep, useProjects } from "./ProjectsStep";
import { TelemetryStep, type TelemetryChoice } from "./Telemetry";
import { PAYWALL, permissionUrl } from "./plan";
import { VignetteAsk, VignetteLock, VignetteSort } from "./Vignettes";
import { IPHONE_APP_URL, MAC_STEPS, type MacStep } from "./onboardingFlow";
import { BRAND_ORANGE, catColor, DOME_PATH, DOME_VIEWBOX, errText, fmtDur, MydayMark } from "./ui";

export type Perm = { kind: PermissionKind | "iphone"; name: string; why: string; adds: string };
/** Why the iPhone step asks, beside its pairing code. */
const IPHONE_WHY = "Apple Health and phone usage come from MyDay on iPhone. Open MyDay on the iPhone, tap Pair with your Mac, and scan this code.";

export const PERMS: Perm[] = [
  { kind: "automation", name: "Websites", why: "macOS asks once per browser before MyDay can see which site is open.", adds: "Which site you're on, so youtube.com and github.com aren't both just Chrome." },
  { kind: "screen_recording", name: "Screen Recording", why: "Window titles come from the window list, which macOS hides without it. MyDay also takes a screenshot every 10 s while you work and reads it with OCR on this Mac.", adds: "Which document, chat or tab. Screenshots stay on this Mac for 3 days, never synced." },
  { kind: "accessibility", name: "Accessibility", why: "Lets MyDay see what's on your screen: today's Screen Time totals and richer details from apps like Claude and Slack.", adds: "See what's on your screen." },
  { kind: "full_disk_access", name: "Full Disk Access", why: "Your activity on iPhone and this computer lives in files only Full Disk Access can read.", adds: "Your activity on iPhone and this computer." },
];
// Windows asks for nothing: every permission above is a macOS one.
const OB_PERMS = isWindows ? [] : PERMS;

type PermState = Record<string, "done" | "skipped">;
// The steps and their branching live in onboardingFlow.ts, shared with the review page (#flows) and the tests.
const STEPS = MAC_STEPS;
type Step = MacStep;

function useReducedMotion() {
  return typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
}

/** Onboarding (spec 17): what MyDay is, then Claude, and each permission one at a time. */
export default function Onboarding() {
  const [loaded, setLoaded] = useState(false);
  const [step, setStepRaw] = useState(0);
  const [setup, setSetup] = useState<SetupState | null>(null);
  const [claudeOn, setClaudeOn] = useState(false);
  const [pi, setPi] = useState(0);
  const [perm, setPerm] = useState<PermState>({});
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const reduced = useReducedMotion();
  const [splash, setSplash] = useState(true);
  const [primer, setPrimer] = useState(false);
  const [entry, setEntry] = useState(false);
  // Both boxes start unticked: nothing is sent unless the person ticks it.
  const [tel, setTel] = useState<TelemetryChoice>({ crash: false, usage: false });
  // A permission that only fully applies after a restart was asked for in this run: MyDay restarts
  // once, when the person moves on, not each time macOS offers "Quit & Reopen" (a tester, 8 Dec).
  const [restartDue, setRestartDue] = useState(false);
  const [restarting, setRestarting] = useState(false);
  // The iPhone step starts by getting the app; "I already have the app" goes to pairing.
  const [phoneStage, setPhoneStage] = useState<"get" | "pair">("get");
  const prevOrder = useRef(0);
  // The scan of this Mac's last four weeks starts right away, so it is ready by the last step.
  const pj = useProjects();

  const refresh = () =>
    md
      .setupState()
      .then((s) => {
        setSetup(s);
        return s;
      })
      .catch(() => null);

  // Resume where it was left: step and each permission's outcome.
  useEffect(() => {
    let alive = true;
    (async () => {
      const [s, st, pj] = await Promise.all([refresh(), md.getSetting("onboarding_step").catch(() => null), md.getSetting("onboarding_perms").catch(() => null)]);
      if (!alive) return;
      let ps: PermState = {};
      try {
        ps = pj ? JSON.parse(pj) : {};
      } catch {
        ps = {};
      }
      // "ai" was this step before MyDay asked Claude instead of labeling with its own model; "level"
      // was the step before it, from when MyDay had levels.
      const idx = Math.max(0, STEPS.indexOf((st === "ai" || st === "level" ? "claude" : st ?? "intro") as (typeof STEPS)[number]));
      setPerm(ps);
      setStepRaw(idx);
      const list = OB_PERMS;
      const firstOpen = list.findIndex((p) => !ps[p.kind] && !(s && p.kind !== "iphone" && permGranted(s, p.kind)));
      setPi(firstOpen < 0 ? list.length : firstOpen);
      setLoaded(true);
      if (idx !== 0) setSplash(false);
    })();
    window.addEventListener("focus", refresh);
    return () => {
      alive = false;
      window.removeEventListener("focus", refresh);
    };
  }, []);

  useEffect(() => {
    if (!splash) return;
    const id = window.setTimeout(() => setSplash(false), reduced ? 500 : 1400);
    return () => window.clearTimeout(id);
  }, [splash, reduced]);

  const setStep = (n: number) => {
    setStepRaw(n);
    setErr(null);
    md.setSetting("onboarding_step", STEPS[n]).catch(() => undefined);
    document.querySelector(".m-ob-scroll")?.scrollTo(0, 0);
  };
  const go = (name: Step) => setStep(STEPS.indexOf(name));
  const at: Step = STEPS[step] ?? "intro";
  const savePerm = (kind: string, v: "done" | "skipped") => {
    setPerm((p) => {
      const n = { ...p, [kind]: v };
      md.setSetting("onboarding_perms", JSON.stringify(n)).catch(() => undefined);
      return n;
    });
  };

  const perms = OB_PERMS;
  const granted = (p: Perm) => (p.kind === "iphone" ? false : setup ? permGranted(setup, p.kind) : false);
  const permsDone = pi >= perms.length;

  const toPerms = () => {
    md.setSetting("ai", "local").catch(() => undefined);
    const firstOpen = perms.findIndex((p) => !perm[p.kind] && !granted(p));
    setPi(firstOpen < 0 ? 0 : firstOpen);
    go("perms");
  };
  const allow = async (p: Perm) => {
    if (p.kind === "iphone") return;
    setBusy(true);
    setErr(null);
    try {
      await md.requestPermission(p.kind);
      savePerm(p.kind, "done");
      if (p.kind === "screen_recording" || p.kind === "full_disk_access") setRestartDue(true);
    } catch (e) {
      setErr(errText(e));
    }
    await refresh();
    setBusy(false);
  };
  const toProjects = () => go("projects");
  // Windows has no iPhone pairing in Setup (Screen Time and the iPhone app need a Mac). After
  // the permissions, one restart if one is due; Setup comes back on the iPhone step.
  const toIphone = async () => {
    if (isWindows) return toProjects();
    setPhoneStage(perm.iphone === "done" ? "pair" : "get");
    if (restartDue && inTauri) {
      setRestarting(true);
      await md.setSetting("onboarding_step", "iphone").catch(() => undefined);
      await md.restartApp().catch(() => setRestarting(false));
      return;
    }
    go("iphone");
  };
  const keepProjects = async () => {
    if (await pj.confirm()) go("telemetry");
  };
  const skipProjects = () => {
    md.setSetting("projects_step", "skipped").catch(() => undefined);
    go("telemetry");
  };
  const finish = async () => {
    try {
      await md.setSetting("telemetry_crash", tel.crash ? "on" : "off");
      await md.setSetting("telemetry_usage", tel.usage ? "on" : "off");
      await md.setSetting("onboarding_step", "done").catch(() => undefined);
      await md.finishOnboarding();
    } catch (e) {
      setErr(errText(e));
    }
  };

  if (restarting)
    return (
      <div className="m m-splash" data-tauri-drag-region>
        <MydayMark size={96} animate={!reduced} live />
        <div className="m-splash-name">Restarting MyDay</div>
        <p className="m-small m-muted" style={{ marginTop: 8 }}>
          So everything you allowed applies. Setup picks up with your iPhone.
        </p>
      </div>
    );

  if (splash || !loaded)
    return (
      <div className="m m-splash" data-tauri-drag-region>
        <MydayMark size={96} animate={!reduced} live />
        <div className={`m-splash-name ${reduced ? "" : "anim"}`}>MyDay</div>
      </div>
    );

  const back = () => {
    if (at === "iphone" && phoneStage === "pair" && perm.iphone !== "done") setPhoneStage("get");
    else if (at === "perms" && pi > 0) setPi(pi - 1);
    else if (at === "projects" && isWindows) go("claude");
    else if (at === "claude") {
      if (PAYWALL) setEntry(true);
      else setPrimer(true);
      setStep(0);
    } else if (step > 0) setStep(step - 1);
  };

  // Each screen slides in from the side you're heading to.
  const screen = step === 0 ? (entry ? "entry" : primer ? "primer" : "intro") : String(step);
  const order = ["intro", "primer", "entry", "1", "2", "3", "4", "5"].indexOf(screen);
  const dir = order >= prevOrder.current ? 1 : -1;
  prevOrder.current = order;
  const progress = step === 0 ? 0 : at === "telemetry" ? 0.96 : at === "claude" ? 0.15 : at === "iphone" ? 0.66 : at === "projects" ? 0.82 : 0.3 + (permsDone || !perms.length ? 0.3 : (Math.min(pi, perms.length) / perms.length) * 0.3);
  // Windows has nothing to allow, so Setup skips the permissions screen: two steps, then the last question.
  const stepLabel =
    step === 0
      ? entry
        ? "Before we start"
        : primer
          ? isWindows
            ? "Two short steps"
            : "Four short steps"
          : "Welcome"
      : at === "telemetry"
        ? "One last question"
        : isWindows
          ? `${at === "projects" ? "Projects · 2" : "Claude · 1"} of 2`
          : `${["Claude", "Permissions", "iPhone", "Projects"][step - 1]} · ${step} of 4`;

  return (
    <div className="m m-ob-win m-fun">
      <header className={`m-titlebar ${inTauri ? "" : "web"}`} data-tauri-drag-region>
        <span className="m-rowx m-small m-muted" style={{ gap: 8 }} data-tauri-drag-region>
          <MydayMark size={20} live /> Welcome to MyDay
        </span>
      </header>
      <main className="m-ob-scroll">
        <div className="m-body m-stage m-ob-stage" key={screen} style={{ maxWidth: 1060, ["--dir" as string]: dir }}>
          {step === 0 && (entry ? <PaidEntry onStart={() => (setEntry(false), go("claude"))} /> : primer ? <Primer /> : <Intro />)}

          {at === "claude" && (
            <>
              <FunTitle
                title={
                  <>
                    Ask <HL>Claude</HL> about your day.
                  </>
                }
                sub="Optional. Plug MyDay into Claude and ask about your time in plain words. Off unless you switch it on."
              />
              <ClaudeStep on={claudeOn} setOn={setClaudeOn} />
            </>
          )}

          {at === "perms" && (
            <>
              <FunTitle
                title={
                  <>
                    What <HL>MyDay</HL> needs.
                  </>
                }
                sub="One switch at a time. Skip any of them; MyDay works with whatever you allow."
              />
              <PermStep perms={perms} pi={pi} setPi={setPi} granted={granted} perm={perm} savePerm={savePerm} allow={allow} busy={busy} err={err} onFinish={toIphone} setup={setup} />
            </>
          )}

          {at === "iphone" && (
            <>
              <FunTitle
                title={
                  <>
                    Bring your <HL>iPhone</HL>.
                  </>
                }
                sub={phoneStage === "get" ? "Optional. First get MyDay on your iPhone, then pair it with this Mac. Sleep, walks, workouts and phone time land on the same day." : "Optional. Sleep, walks, workouts and phone time land on the same day."}
              />
              {phoneStage === "get" ? (
                <div className="m-fun-paper m-permpanel" style={{ maxWidth: 640, margin: "0 auto" }}>
                  <GetIphoneApp onHave={() => setPhoneStage("pair")} />
                </div>
              ) : (
                <>
                  <div className="m-fun-paper m-permpanel" style={{ maxWidth: 640, margin: "0 auto" }}>
                    <IphonePair bare why={IPHONE_WHY} onPaired={() => {
                        if (perm.iphone !== "done") savePerm("iphone", "done");
                      }} onSkip={toProjects} onContinue={toProjects} />
                  </div>
                  <p className="m-small m-muted" style={{ margin: "12px 0 0", textAlign: "center" }}>
                    No MyDay on your iPhone yet?{" "}
                    <button className="m-link" onClick={() => setPhoneStage("get")}>
                      Get the app first
                    </button>
                  </p>
                </>
              )}
            </>
          )}

          {at === "projects" && (
            <>
              <FunTitle
                title={
                  <>
                    Who are you <HL>working for</HL>?
                  </>
                }
                sub="We went through the last 4 weeks on this Mac (names, folders and timestamps, never what's inside) and found these. Keep, rename, merge or toss."
              />
              <ProjectsStep pj={pj} />
            </>
          )}

          {at === "telemetry" && (
            <>
              <FunTitle
                title={
                  <>
                    <span aria-hidden="true">🥹</span> Share telemetry data with <HL>the developer</HL>?
                  </>
                }
                sub="Tick what you're OK with, or nothing at all. Each box says exactly what goes out and why."
              />
              <TelemetryStep value={tel} onChange={setTel} />
            </>
          )}
        </div>
      </main>

      <footer className="m-ob-foot m-fun-foot">
        <span className="m-fun-prog">
          <ProgressMark frac={progress} />
          <span>{stepLabel}</span>
        </span>
        <div className="m-rowx" style={{ marginLeft: "auto" }}>
          {at === "perms" && !permsDone && (
            <button className="m-btn ghost" onClick={toIphone}>
              Skip the rest
            </button>
          )}
          {at === "iphone" && perm.iphone !== "done" && (
            <button
              className="m-btn ghost"
              onClick={() => {
                savePerm("iphone", "skipped");
                toProjects();
              }}
            >
              I don't have an iPhone
            </button>
          )}
          {at === "projects" && (
            <button className="m-btn ghost" onClick={skipProjects} disabled={pj.busy}>
              I don't do projects
            </button>
          )}
          {step > 0 && (
            <button className="m-btn" onClick={back}>
              Back
            </button>
          )}
          {step === 0 && !primer && !entry && (
            <button className="m-btn primary m-fun-cta" onClick={() => setPrimer(true)}>
              Find out where today went <span aria-hidden="true">→</span>
            </button>
          )}
          {step === 0 && entry && (
            <button className="m-btn" onClick={() => (setEntry(false), setPrimer(true))}>
              Back
            </button>
          )}
          {step === 0 && primer && (
            <>
              <button className="m-btn" onClick={() => setPrimer(false)}>
                Back
              </button>
              <button
                className="m-btn primary m-fun-cta"
                autoFocus
                onClick={() => {
                  setPrimer(false);
                  if (PAYWALL) setEntry(true);
                  else go("claude");
                }}
              >
                Let's go <span aria-hidden="true">→</span>
              </button>
            </>
          )}
          {at === "claude" && !isWindows && (
            <button className="m-btn primary m-fun-cta" onClick={toPerms}>
              Next: permissions <span aria-hidden="true">→</span>
            </button>
          )}
          {at === "claude" && isWindows && (
            <button
              className="m-btn primary m-fun-cta"
              onClick={() => {
                md.setSetting("ai", "local").catch(() => undefined);
                toProjects();
              }}
            >
              Next: your projects <span aria-hidden="true">→</span>
            </button>
          )}
          {at === "perms" && permsDone && (
            <button className="m-btn primary m-fun-cta" onClick={toIphone}>
              Next: your iPhone <span aria-hidden="true">→</span>
            </button>
          )}
          {at === "iphone" && phoneStage === "get" && perm.iphone !== "done" && (
            <button className="m-btn ghost" onClick={toProjects}>
              Later
            </button>
          )}
          {at === "iphone" && phoneStage === "get" && perm.iphone !== "done" && (
            <button className="m-btn primary m-fun-cta" onClick={() => setPhoneStage("pair")}>
              I have the app: pair it <span aria-hidden="true">→</span>
            </button>
          )}
          {at === "iphone" && (phoneStage === "pair" || perm.iphone === "done") && (
            <button className="m-btn primary m-fun-cta" onClick={toProjects}>
              {perm.iphone === "done" ? "Next: your projects" : "Skip, I'll pair later"} <span aria-hidden="true">→</span>
            </button>
          )}
          {at === "projects" && (
            <button className="m-btn primary m-fun-cta" onClick={keepProjects} disabled={pj.busy || pj.loading}>
              {keepLabel(pj, "Next")} <span aria-hidden="true">→</span>
            </button>
          )}
          {at === "telemetry" && (
            <button className="m-btn primary m-fun-cta" onClick={finish}>
              {tel.crash || tel.usage ? "Share and open my day" : "Open my day"} <span aria-hidden="true">→</span>
            </button>
          )}
        </div>
      </footer>
    </div>
  );
}


const ASK_EXAMPLES = [
  { q: "Where did Tuesday go?", a: ["6 h 10 m of work, most of it on Northwind before lunch.", "Then 1 h 40 m of YouTube after 21:00."] },
  { q: "How much did I work on Northwind this week?", a: ["14 h 20 m, mostly Tuesday and Thursday afternoons.", "That's 3 h more than last week."] },
];

/** Asking Claude about your day: off by default; on shows how to connect it (the MCP config). */
function ClaudeStep({ on, setOn }: { on: boolean; setOn: (v: boolean) => void }) {
  const [cfg, setCfg] = useState("");
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    md.mcpConfig()
      .then((c) => setCfg(JSON.stringify(c, null, 2)))
      .catch(() => setCfg(""));
  }, []);
  return (
    <div className="m-fun-cols">
      <div>
        <div className="m-lvl-opts" role="radiogroup" aria-label="Claude">
          <button className="m-fun-opt" role="radio" aria-checked={!on} onClick={() => setOn(false)}>
            <span className="top">
              <b>Not now</b>
              <span className="price">Default</span>
            </span>
            <span className="d">MyDay works on its own. Turn this on any time in Settings › Claude.</span>
          </button>
          <button className="m-fun-opt" role="radio" aria-checked={on} onClick={() => setOn(true)}>
            <span className="top">
              <b>Connect Claude</b>
              <span className="price">Optional</span>
            </span>
            <span className="d">Add MyDay to Claude Desktop or Claude Code, then just ask.</span>
          </button>
        </div>
        {on ? (
          <div className="m-fun-paper m-claude-cfg">
            <span className="m-small m-muted">Add this to Claude's MCP settings:</span>
            <pre className="m-pre">{cfg || "Unavailable"}</pre>
            <button
              className="m-btn sm"
              disabled={!cfg}
              onClick={() =>
                navigator.clipboard?.writeText(cfg).then(() => {
                  setCopied(true);
                  window.setTimeout(() => setCopied(false), 1800);
                })
              }
            >
              {copied ? "Copied" : "Copy"}
            </button>
          </div>
        ) : null}
        <ul className="m-fun-notes">
          <li>Claude can read your days and change your rules.</li>
          <li>Deleting time only works on this Mac.</li>
          <li>Nothing is sent anywhere until you add MyDay to Claude yourself.</li>
        </ul>
      </div>
      <div>
        <div className="m-fun-paper m-claude-chat" aria-label="Example questions">
          {ASK_EXAMPLES.map((x, i) => (
            <div key={i} className="m-claude-ex" style={{ ["--i" as string]: i }}>
              <div className="m-claude-q">{x.q}</div>
              <div className="m-claude-a">
                <span className="m-claude-mark" aria-hidden="true">
                  ✳
                </span>
                <div>
                  {x.a.map((l) => (
                    <p key={l}>{l}</p>
                  ))}
                </div>
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

/** A step's headline and one line under it. */
function FunTitle({ title, sub }: { title: React.ReactNode; sub?: string }) {
  return (
    <div className="m-fun-title">
      <h1 className="m-fun-h1">{title}</h1>
      {sub && <p className="m-fun-sub">{sub}</p>}
    </div>
  );
}

/** Progress as the mark itself: the Dome filling with orange from the bottom up. */
function ProgressMark({ frac, size = 30 }: { frac: number; size?: number }) {
  const f = Math.max(0, Math.min(1, frac));
  const clip = `m-prog-${useId().replace(/:/g, "")}`;
  return (
    <svg className="m-prog" width={size} height={size} viewBox={DOME_VIEWBOX} aria-hidden="true">
      <defs>
        <clipPath id={clip}>
          <path d={DOME_PATH} />
        </clipPath>
      </defs>
      <path d={DOME_PATH} fill="var(--faint)" fillOpacity={0.28} />
      <g clipPath={`url(#${clip})`}>
        {/* The dome spans y 24 to 76: slide a full-height orange block up by the progress. */}
        <rect className="m-prog-fill" x="20" y="22" width="60" height="56" fill={BRAND_ORANGE} style={{ transform: `translateY(${(1 - f) * 54}px)` }} />
      </g>
    </svg>
  );
}

/** The time right now, in mono, ticking. */
function Clock() {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const id = window.setInterval(() => setNow(new Date()), 10_000);
    return () => window.clearInterval(id);
  }, []);
  return <span className="m-num">{`${String(now.getHours()).padStart(2, "0")}:${String(now.getMinutes()).padStart(2, "0")}`}</span>;
}

function Intro() {
  return (
    <div className="m-intro m-fun-intro">
      <div className="m-hero-mark">
        <MydayMark size={128} animate live />
        <span className="m-clock-sticker">
          <Clock />
        </span>
      </div>
      <h1 className="m-fun-h1 hero">
        Where did your <HL>day</HL> go?
      </h1>
      <p className="m-fun-lead">
        You track your runs. You track your money. Now track the one thing you can't earn back. <b>Your time.</b>
      </p>
      <div className="m-intro-points">
        <div className="m-fun-card" style={{ ["--i" as string]: 0 }}>
          <VignetteSort delay={CARD_IN(0)} />
          <b>MyDay sorts your time</b>
          <span>Kinda like bookkeeping, but for your hours: which project, which app, which detour.</span>
        </div>
        <div className="m-fun-card" style={{ ["--i" as string]: 1 }}>
          <VignetteLock delay={CARD_IN(1)} />
          <b>It stays on your Mac. Period.</b>
          <span>Everything runs on this computer. Nothing leaves it, and we never see your data.</span>
        </div>
        <div className="m-fun-card" style={{ ["--i" as string]: 2 }}>
          <VignetteAsk delay={CARD_IN(2)} />
          <b>It asks, rarely</b>
          <span>When it's unsure about a block, it asks you one quick question instead of guessing. Each answer makes it smarter.</span>
        </div>
      </div>
    </div>
  );
}

/** When welcome card i has landed (ms after the welcome screen shows): the cards rise in one by one. */
const CARD_IN = (i: number) => 700 + i * 220 + 520;

const PRIMER = [
  { n: "01", c: "var(--work)", rot: -2.5, b: "Ask Claude about your day", d: "Optional: plug MyDay into Claude and ask in plain words.", art: "chat" },
  { n: "02", c: "var(--move)", rot: 1.8, b: "The permissions MyDay needs", d: "One at a time, each with why it asks.", art: "switch" },
  { n: "03", c: "var(--sleep)", rot: -1.6, b: "Your iPhone", d: "Optional: sleep, workouts and phone time.", art: "chip" },
  { n: "04", c: "var(--people)", rot: 2.2, b: "What you work on", d: "Your clients and projects, spotted from the last 4 weeks.", art: "cards" },
] as const;

/** After Get started: the four steps as stickers, before the first one. */
function Primer() {
  return (
    <div className="m-primer m-fun-primer">
      <h1 className="m-fun-h1 hero">
        Let's get you set up
        <br />
        in <HL>{isWindows ? "two short steps" : "four short steps"}</HL>.
      </h1>
      <p className="m-fun-lead">
        {isWindows
          ? "Whether Claude can ask about your day, and what you work on. Windows needs no permissions. Then one quick question."
          : "Whether Claude can ask about your day, the permissions MyDay needs, your iPhone, and what you work on. Then one quick question."}
      </p>
      <ol className="m-stickers">
        {(isWindows ? PRIMER.filter((x) => x.art !== "switch" && x.art !== "chip") : PRIMER).map((x, i) => (
          <li key={x.n} style={{ ["--i" as string]: i, ["--rot" as string]: `${x.rot}deg`, ["--c" as string]: x.c }}>
            <span className="num m-num">{`0${i + 1}`}</span>
            <PrimerArt kind={x.art} />
            <b>{x.b}</b>
            <span className="d">{x.d}</span>
          </li>
        ))}
      </ol>
    </div>
  );
}

function PrimerArt({ kind }: { kind: "chip" | "switch" | "cards" | "chat" }) {
  if (kind === "chat")
    return (
      <svg className="m-pa m-pa-chat" viewBox="0 0 120 56" aria-hidden="true">
        <g className="q">
          <rect x="34" y="6" width="74" height="16" rx="8" fill="var(--work)" />
          <rect x="42" y="12.5" width="44" height="3" rx="1.5" fill="#fff" opacity=".9" />
        </g>
        <g className="a">
          <circle cx="18" cy="38" r="7" fill="#d97757" />
          <path d="M18 33.5v9M13.5 38h9M14.8 34.8l6.4 6.4M21.2 34.8l-6.4 6.4" stroke="#fff" strokeWidth="1.3" strokeLinecap="round" />
          <rect x="30" y="28" width="62" height="22" rx="8" fill="var(--paper)" stroke="var(--line)" />
          <rect x="37" y="34" width="34" height="3" rx="1.5" fill="var(--fg)" opacity=".75" />
          <rect x="37" y="41" width="12" height="4" rx="2" fill="var(--work)" />
          <rect x="51" y="41" width="8" height="4" rx="2" fill="var(--play)" />
          <rect x="61" y="41" width="5" height="4" rx="2" fill="var(--move)" />
        </g>
      </svg>
    );
  if (kind === "cards")
    return (
      <svg className="m-pa m-pa-cards" viewBox="0 0 120 56" aria-hidden="true">
        {[
          [30, 10, -8, "var(--move)"],
          [46, 6, 0, "var(--work)"],
          [62, 10, 8, "var(--people)"],
        ].map(([x, y, r, c], k) => (
          <g key={k} className="card" style={{ transform: `rotate(${r}deg)`, transformOrigin: `${(x as number) + 14}px 48px`, animationDelay: `${0.9 + k * 0.18}s` }}>
            <rect x={x as number} y={y as number} width="28" height="38" rx="6" fill="var(--paper)" stroke="var(--line)" />
            <rect x={(x as number) + 6} y={(y as number) + 7} width="10" height="10" rx="3" fill={c as string} />
            <rect x={(x as number) + 6} y={(y as number) + 22} width="16" height="3" rx="1.5" fill="var(--faint)" />
            <rect x={(x as number) + 6} y={(y as number) + 28} width="11" height="3" rx="1.5" fill="var(--sunk)" />
          </g>
        ))}
      </svg>
    );
  if (kind === "chip")
    return (
      <svg className="m-pa m-pa-chip" viewBox="0 0 120 56" aria-hidden="true">
        {[14, 22, 30, 38].map((y) => (
          <g key={y}>
            <line x1="6" y1={y} x2="12" y2={y} stroke="var(--faint)" strokeWidth="2" strokeLinecap="round" />
            <line x1="40" y1={y} x2="46" y2={y} stroke="var(--faint)" strokeWidth="2" strokeLinecap="round" />
          </g>
        ))}
        <rect x="12" y="8" width="28" height="36" rx="7" fill="var(--fg)" />
        <text x="26" y="30.5" textAnchor="middle" fontSize="11" fontWeight="600" fill="var(--bg)">
          AI
        </text>
        {[
          [54, 10, 24, "var(--work)"],
          [82, 10, 30, "var(--play)"],
          [54, 24, 40, "var(--move)"],
          [98, 24, 14, "var(--work)"],
          [54, 38, 18, "var(--people)"],
          [76, 38, 34, "var(--sleep)"],
        ].map(([x, y, w, c], k) => (
          <g key={k}>
            <rect x={x as number} y={y as number} width={w as number} height="9" rx="3" fill="var(--untracked)" />
            <rect x={x as number} y={y as number} width={w as number} height="9" rx="3" fill={c as string} className="lab" style={{ animationDelay: `${1 + k * 0.28}s` }} />
          </g>
        ))}
      </svg>
    );
  return (
    <svg className="m-pa" viewBox="0 0 120 56" aria-hidden="true">
      <rect x="34" y="16" width="52" height="26" rx="13" fill="var(--sunk)" />
      <rect x="34" y="16" width="52" height="26" rx="13" fill="var(--live)" className="on" />
      <circle cx="47" cy="29" r="10" fill="#fff" className="knob" />
    </svg>
  );
}

/* ---------- The sample day: what MyDay sees with what you allowed ---------- */

const t = (hm: string) => {
  const [h, m] = hm.split(":").map(Number);
  return h * 60 + m;
};
const fmtT = (m: number) => `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;

// A synthetic developer day, five ways (null = not seen, "~" = seen only as away): nothing allowed,
// Screen Recording, plus Accessibility, plus the iPhone, plus Full Disk Access.
const EX: [string, string, string, (string | null)[]][] = [
  ["00:00", "07:30", "sleep", [null, null, null, "Sleep · Apple Health", "Sleep · Apple Health"]],
  ["07:40", "08:00", "play", [null, null, "iPhone · Social, 20m", "iPhone · Social, 20m", "iPhone · X, Instagram"]],
  ["08:10", "08:40", "move", [null, null, null, "Walk · 3,400 steps", "Walk · 3,400 steps"]],
  ["09:00", "11:40", "work", ["Cursor, Terminal", "Cursor · auth.rs · myday", "Cursor · auth.rs · myday", "Cursor · auth.rs · myday", "Cursor · auth.rs · myday"]],
  ["11:40", "11:52", "work", ["Chrome · youtube.com", "YouTube · Claude Code hooks, explained", "YouTube · Claude Code hooks, explained", "YouTube · Claude Code hooks, explained", "YouTube · Claude Code hooks, explained"]],
  ["11:52", "12:30", "work", ["Terminal, Chrome · github.com", "Terminal · cargo test · myday", "Terminal · cargo test · myday", "Terminal · cargo test · myday", "Terminal · cargo test · myday"]],
  ["12:30", "13:30", "people", ["~", "~", "~", "Noodle bar · lunch", "Noodle bar · lunch, call with Sam 12m"]],
  ["14:00", "17:30", "work", ["Slack, Claude, Chrome", "Claude · Refactor the sync engine", "Claude · Refactor the sync engine", "Claude · Refactor the sync engine", "Claude · Refactor the sync engine"]],
  ["18:00", "19:00", "move", ["~", "~", "~", "Gym · Strength, 55m", "Gym · Strength, 55m"]],
  ["21:00", "22:30", "play", ["Chrome · youtube.com", "YouTube · Factorio megabase tour", "YouTube · Factorio megabase tour", "YouTube · Factorio megabase tour", "YouTube · Factorio megabase tour"]],
  ["23:30", "24:00", "sleep", [null, null, null, "Sleep · Apple Health", "Sleep · Apple Health"]],
];
const FULL_COL = 4;

/** Which column of the sample day the allowed permissions show. */
function seenCol(s: SetupState | null) {
  if (!s) return 0;
  const p = s.permissions;
  if (p.full_disk_access) return 4;
  if (s.phone_paired) return 3;
  if (p.accessibility && p.screen_recording) return 2;
  return p.screen_recording || p.accessibility ? 1 : 0;
}

/** The sample day as MyDay sees it with what's allowed so far: the rest is blacked out, live. */
function SeenDay({ col }: { col: number }) {
  const prevCol = useRef(col);
  const prev = prevCol.current;
  useEffect(() => {
    prevCol.current = col;
  }, [col]);
  const day = EX.map((e) => {
    const lab = e[3][col];
    return { a: t(e[0]), b: t(e[1]), cat: lab === "~" ? "untracked" : e[2], lab: lab === "~" ? "Screen-free" : lab, was: e[3][prev], full: e[3][FULL_COL] };
  });
  const seen = day.filter((x) => x.lab && x.cat !== "untracked").reduce((a, x) => a + x.b - x.a, 0);
  return (
    <div className="m-fun-paper m-seen" style={{ marginTop: 14 }}>
      <div className="m-seen-head">
        <b>A sample day, as MyDay sees it</b>
        <span className="m-num">
          {fmtDur(seen * 60_000)} <span className="m-muted">of 24h</span>
        </span>
      </div>
      <div className="m-track strip" style={{ marginBottom: 10 }}>
        {day
          .filter((x) => x.lab && x.cat !== "untracked")
          .map((x, i) => (
            <span key={i} className="m-seg" style={{ left: `${(x.a / 1440) * 100}%`, width: `${((x.b - x.a) / 1440) * 100}%`, background: catColor(x.cat) }} title={x.lab ?? ""} />
          ))}
      </div>
      {day.map((x, i) => {
        const hidden = !x.lab;
        const away = x.lab === "Screen-free";
        const fresh = col > prev && !hidden && !away && x.lab !== x.was;
        return (
          <div className={`m-seen-row ${fresh ? "is-new" : ""}`} key={`${i}-${col}`}>
            <span className="t m-num">
              {fmtT(x.a)}-{fmtT(x.b)}
            </span>
            <span className="m-sw" style={{ background: hidden ? "var(--untracked)" : catColor(x.cat) }} />
            <span className={`lbl ${hidden ? "is-redacted" : ""} ${away ? "is-away" : ""}`}>
              <span className="txt">{hidden ? (x.full === "~" ? "Screen-free" : x.full) : x.lab}</span>
              <i className="bar" />
            </span>
          </div>
        );
      })}
    </div>
  );
}

/* ---------- Privacy, said plainly where MyDay asks for the most (a tester, 8 Dec) ---------- */

const PRIVACY_URL = "https://trymyday.com/privacy.html";

function PrivacyBlock() {
  return (
    <div className="m-fun-paper m-privacy" role="note" aria-label="Privacy">
      <b className="m-privacy-h">
        <svg width="14" height="16" viewBox="0 0 14 16" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden="true">
          <rect x="1.5" y="7" width="11" height="7.5" rx="2" />
          <path d="M4 7V5a3 3 0 0 1 6 0v2" />
        </svg>
        Private by design
      </b>
      <ul>
        <li>Everything stays on your devices. There is no MyDay account and no MyDay server, so nobody at MyDay can see your day.</li>
        <li>Screenshots are read on this Mac and deleted after 3 days. They never leave it, not even to your iPhone.</li>
        <li>Private browser windows count as time only: no title, address or screenshot.</li>
        <li>Pause any time, or tell MyDay never to record an app or a site.</li>
      </ul>
      <button className="m-link m-small" onClick={() => md.openLink(PRIVACY_URL).catch(() => undefined)}>
        Read the privacy policy
      </button>
    </div>
  );
}

/* ---------- The iPhone app: get it first ---------- */

/** Where to get MyDay for iPhone, as a QR code to scan with the iPhone's camera (a tester, 8 Dec:
 * "Bring your iPhone" never said to download the app). */
function GetIphoneApp({ onHave }: { onHave: () => void }) {
  const [qr, setQr] = useState<string | null>(null);
  useEffect(() => {
    md.linkQr(IPHONE_APP_URL)
      .then(setQr)
      .catch(() => setQr(null));
  }, []);
  return (
    <div className="m-pair m-fun-pair m-getapp">
      <div className="m-obphone">
        <span className="m-obp-island" />
        <span className="m-obp-cap">Get MyDay</span>
        <div className="m-qr" aria-label="Code to get MyDay for iPhone" dangerouslySetInnerHTML={{ __html: qr ?? "" }} />
      </div>
      <div>
        <div className="m-perm-name" style={{ marginBottom: 6 }}>
          Get MyDay on your iPhone
        </div>
        <ol className="m-getapp-steps">
          <li>Point your iPhone's camera at this code and tap the link.</li>
          <li>It opens TestFlight, Apple's app for betas. Install TestFlight if asked, then install MyDay.</li>
          <li>Come back here and pair.</li>
        </ol>
        <div className="m-rowx m-wrap" style={{ gap: 8, marginTop: 12 }}>
          <button className="m-btn primary" onClick={onHave}>
            I already have the app
          </button>
          <button className="m-link m-small" onClick={() => md.openLink(IPHONE_APP_URL).catch(() => undefined)}>
            Open the link on this Mac
          </button>
        </div>
      </div>
    </div>
  );
}

/* ---------- Permissions, one at a time ---------- */

function PermStep(p: {
  perms: Perm[];
  pi: number;
  setPi: (n: number) => void;
  granted: (p: Perm) => boolean;
  perm: PermState;
  savePerm: (kind: string, v: "done" | "skipped") => void;
  allow: (p: Perm) => Promise<void>;
  busy: boolean;
  err: string | null;
  onFinish: () => void;
  setup: SetupState | null;
}) {
  const { perms, pi, setPi, granted, perm, savePerm, allow, busy, err } = p;
  const status = (x: Perm) =>
    x.kind === "iphone"
      ? perm[x.kind] === "done"
        ? "Paired"
        : perm[x.kind] === "skipped"
          ? "Skipped"
          : ""
      : granted(x)
        ? x.kind === "automation"
          ? "Asked"
          : "Allowed"
        : perm[x.kind] === "skipped"
          ? "Skipped"
          : perm[x.kind] === "done"
            ? "Not yet"
            : "";
  const good = (x: Perm) => ["Allowed", "Asked", "Paired"].includes(status(x));
  // After an answer, move on to the next one still open (or past the end when none is).
  const advance = () => {
    const next = perms.findIndex((x, k) => k > pi && !good(x) && !perm[x.kind]);
    setPi(next < 0 ? perms.length : next);
  };
  // Once the open one is allowed, move on; past the last one the footer offers the next step.
  const curGood = pi < perms.length && good(perms[pi]);
  useEffect(() => {
    if (curGood) advance();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [curGood]);
  return (
    <div className="m-fun-cols">
      <div>
        <div className="m-pcards" role="list" aria-label="Permissions">
          {perms.map((x, i) => {
            const open = i === pi && !good(x);
            const asked = perm[x.kind] === "done";
            return (
              <div
                key={x.kind}
                role="listitem"
                className={`m-pcard ${good(x) ? "is-ok" : ""} ${status(x) === "Skipped" ? "is-skip" : ""} ${open ? "is-open" : ""}`}
                aria-current={open || undefined}
                onClick={() => !good(x) && setPi(i)}
                style={{ ["--i" as string]: i }}
              >
                <span className="m-pcard-n m-num">{good(x) ? "✓" : String(i + 1).padStart(2, "0")}</span>
                <span className="m-pcard-body">
                  <b>{x.name}</b>
                  <span className="d">
                    {x.adds}{" "}
                    {x.kind !== "automation" && (
                      <button
                        className="m-link"
                        onClick={(e) => {
                          e.stopPropagation();
                          md.openLink(permissionUrl(x.kind)).catch(() => undefined);
                        }}
                      >
                        Learn more
                      </button>
                    )}
                  </span>
                </span>
                {good(x) ? (
                  <span className="m-pcard-st ok">{status(x)}</span>
                ) : (
                  <span className="m-pcard-act">
                    {open && (
                      <button
                        className="m-btn ghost sm"
                        onClick={(e) => {
                          e.stopPropagation();
                          if (!asked) savePerm(x.kind, "skipped");
                          advance();
                        }}
                      >
                        {asked ? "Next" : "Skip"}
                      </button>
                    )}
                    <button
                      className={`m-btn sm ${open ? "primary" : ""}`}
                      disabled={busy}
                      onClick={async (e) => {
                        e.stopPropagation();
                        setPi(i);
                        await allow(x);
                      }}
                    >
                      {asked ? "Ask again" : "Allow"}
                    </button>
                  </span>
                )}
                {open && asked && (
                  <span className="m-pcard-hint">
                    {x.kind === "automation"
                      ? "If no browser was open, macOS asks the first time MyDay reads one. That's fine."
                      : x.kind === "accessibility"
                        ? "macOS may want you to switch MyDay on in System Settings, then come back."
                        : "Switch MyDay on in System Settings, then come back. If macOS offers to Quit & Reopen MyDay, choose Later: MyDay restarts once, when you click Next."}
                  </span>
                )}
                {open && err && <span className="m-pcard-hint m-err">{err}</span>}
              </div>
            );
          })}
        </div>
        <p className="m-small m-muted" style={{ margin: "12px 0 0" }}>
          Skipped ones stay off; allow them later in Settings › What MyDay reads.
        </p>
        <PrivacyBlock />
      </div>
      <div>
        <SeenDay col={seenCol(p.setup)} />
      </div>
    </div>
  );
}

/** Pairing right here: the QR code, and live status from the Mac (checked every 2 s). */
/** The pairing code and its status. `bare` leaves out its own Skip / Continue (the step's footer has them). */
function IphonePair({ why, onPaired, onSkip, onContinue, bare }: { why: string; onPaired: () => void; onSkip: () => void; onContinue: () => void; bare?: boolean }) {
  const [qr, setQr] = useState<string | null>(null);
  const [fp, setFp] = useState<string | null>(null);
  const [paired, setPaired] = useState<string | null>(null);
  useEffect(() => {
    md.pairing()
      .then((x) => {
        setQr(x.qr_svg);
        setFp(x.fingerprint);
      })
      .catch(() => undefined);
  }, []);
  useEffect(() => {
    let alive = true;
    const check = async () => {
      const s = await md.setupState().catch(() => null);
      if (!alive || !s?.phone_paired) return;
      const v = await md.day(null).catch(() => null);
      const name = v?.devices.find((d) => d.kind === "iphone")?.name ?? "your iPhone";
      if (!alive) return;
      setPaired(name);
      onPaired();
    };
    check();
    const id = window.setInterval(check, 2000);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, []);
  return (
    <>
      <div className="m-pair m-fun-pair">
        <div className="m-obphone" aria-hidden={false}>
          <span className="m-obp-island" />
          <span className="m-obp-cap">Pair with your Mac</span>
          <div className="m-qr" aria-label="Pairing code" dangerouslySetInnerHTML={{ __html: qr ?? "" }} />
          <span className="m-obp-scan" />
        </div>
        <div>
          <div className="m-perm-name" style={{ marginBottom: 6 }}>
            Scan me with your iPhone
          </div>
          <p style={{ margin: "0 0 10px" }}>{why}</p>
          {fp && (
            <p className="m-small m-muted" style={{ margin: "0 0 10px" }}>
              Fingerprint <span className="m-mono">{fp}</span>
            </p>
          )}
          <div className={`m-pair-status ${paired ? "ok" : ""}`} role="status" aria-live="polite">
            {paired ? (
              <>✓ Paired with {paired}</>
            ) : (
              <>
                <span className="m-pair-dot" /> Waiting for your iPhone…
              </>
            )}
          </div>
        </div>
      </div>
      <div className="m-rowx" style={{ marginTop: 16, justifyContent: "flex-end", display: bare ? "none" : undefined }}>
        {paired ? (
          <button className="m-btn primary" onClick={onContinue}>
            Continue
          </button>
        ) : (
          <button className="m-btn ghost" onClick={onSkip}>
            Skip
          </button>
        )}
      </div>
    </>
  );
}
