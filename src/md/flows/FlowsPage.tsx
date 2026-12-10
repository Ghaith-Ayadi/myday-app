/**
 * Onboarding flows: a private review page (#flows in the app, ?flows in a browser), not linked from
 * anywhere. Two storyboards (start on the Mac, start on the iPhone) of the real onboarding screens,
 * scenario switches, and checks run against the frames. Steps that are wanted but not built yet show
 * as dashed frames.
 */
import { useEffect, useMemo, useRef, useState } from "react";
import "@fontsource/bricolage-grotesque/latin-500.css";
import "@fontsource/bricolage-grotesque/latin-600.css";
import "../fun.css";
import "./flows.css";
import { MydayMark } from "../ui";
import { CHECKS, DEFAULT_SCENARIO, frameUrl, MAC_SIZE, macFlow, OPTIONS, PHONE_SIZE, phoneFlow, type Check, type FrameParams, type Scenario, type Step } from "./model";

type Which = "mac" | "phone";
type Size = "s" | "m" | "l";
const SCALE: Record<Size, { mac: number; phone: number }> = { s: { mac: 0.28, phone: 0.42 }, m: { mac: 0.36, phone: 0.54 }, l: { mac: 0.5, phone: 0.75 } };

export default function FlowsPage() {
  const [sc, setSc] = useState<Scenario>(DEFAULT_SCENARIO);
  const [which, setWhich] = useState<Which>("mac");
  const [size, setSize] = useState<Size>("m");
  const [open, setOpen] = useState<{ title: string; device: "mac" | "phone"; src: string } | null>(null);
  const steps = useMemo(() => (which === "mac" ? macFlow(sc) : phoneFlow(sc)), [which, sc]);
  const set = <K extends keyof Scenario>(k: K, v: Scenario[K]) => setSc((s) => ({ ...s, [k]: v }));
  useEffect(() => {
    document.title = "MyDay · Onboarding flows";
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setOpen(null);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  let n = 0;
  return (
    <div className="m m-fun fl">
      <header className="fl-head">
        <div className="fl-bar">
          <MydayMark size={20} />
          <h1>Onboarding flows</h1>
          <span className="fl-private" title="Every frame is the real onboarding on sample data in a sandbox: nothing here changes your settings, permissions or pairing. Dashed frames are wanted but not built yet.">
            Private · sandbox
          </span>
          <div className="fl-flows" role="tablist" aria-label="Flow">
            <button role="tab" aria-selected={which === "mac"} onClick={() => setWhich("mac")}>
              Start on Mac
            </button>
            <button role="tab" aria-selected={which === "phone"} onClick={() => setWhich("phone")}>
              Start on iPhone
            </button>
          </div>
          {location.hash === "#flows" && (
            <button className="m-btn sm fl-back" onClick={() => (location.hash = "day")}>
              Back to MyDay
            </button>
          )}
        </div>
      </header>

      <main className="fl-main">
        <section className="fl-board" aria-label={which === "mac" ? "Start on Mac" : "Start on iPhone"}>
          {steps.map((s) => {
            if (s.kind === "divider")
              return (
                <div className="fl-div" key={s.id}>
                  <b>{s.title}</b>
                  {s.text && <span>{s.text}</span>}
                </div>
              );
            if (s.kind === "skip")
              return (
                <div className="fl-skip" key={s.id}>
                  <b>{s.title}</b>
                  <span>{s.text}</span>
                </div>
              );
            n += 1;
            return <FrameCard key={`${s.id}-${JSON.stringify(sc)}`} n={n} step={s} sc={sc} scale={SCALE[size][s.device]} onOpen={setOpen} />;
          })}
        </section>
        <aside className="fl-side">
          <section className="fl-controls" aria-label="Scenario">
          <h2>Scenario</h2>
          <Seg label="Health" value={sc.health} opts={OPTIONS.health} onChange={(v) => set("health", v as Scenario["health"])} />
          <Seg label="Watch" value={sc.wear} opts={OPTIONS.wear} onChange={(v) => set("wear", v as Scenario["wear"])} />
          <Seg label="Mac and iPhone" value={sc.link} opts={OPTIONS.link} onChange={(v) => set("link", v as Scenario["link"])} />
          <Seg
            label="Frame size"
            value={size}
            opts={[
              ["s", "S"],
              ["m", "M"],
              ["l", "L"],
            ]}
            onChange={(v) => setSize(v as Size)}
          />
        </section>
          <Checks />
        </aside>
      </main>

      {open && (
        <div className="fl-lightbox" role="dialog" aria-label={open.title} onClick={() => setOpen(null)}>
          <div className="fl-lb-in" onClick={(e) => e.stopPropagation()}>
            <div className="fl-lb-bar">
              <b>{open.title}</b>
              <button className="m-btn" onClick={() => setOpen(null)}>
                Close
              </button>
            </div>
            <Screen device={open.device} src={open.src} scale={fitScale(open.device)} />
          </div>
        </div>
      )}
    </div>
  );
}

function fitScale(device: "mac" | "phone") {
  const z = device === "mac" ? MAC_SIZE : PHONE_SIZE;
  return Math.min((window.innerWidth * 0.92) / z.w, (window.innerHeight * 0.84) / z.h, 1);
}

function Seg({ label, value, opts, onChange }: { label: string; value: string; opts: readonly (readonly [string, string])[]; onChange: (v: string) => void }) {
  return (
    <div className="fl-seg">
      <span className="fl-seg-l">{label}</span>
      <div role="radiogroup" aria-label={label}>
        {opts.map(([v, l]) => (
          <button key={v} role="radio" aria-checked={v === value} onClick={() => onChange(v)}>
            {l}
          </button>
        ))}
      </div>
    </div>
  );
}

/** A screen at its real size, scaled down. */
function Screen({ device, src, scale }: { device: "mac" | "phone"; src: string; scale: number }) {
  const z = device === "mac" ? MAC_SIZE : PHONE_SIZE;
  return (
    <div className={`fl-screen ${device}`} style={{ width: z.w * scale, height: z.h * scale }}>
      <iframe title={src} src={src} loading="lazy" style={{ width: z.w, height: z.h, transform: `scale(${scale})` }} />
    </div>
  );
}

function FrameCard({ n, step, sc, scale, onOpen }: { n: number; step: Step; sc: Scenario; scale: number; onOpen: (o: { title: string; device: "mac" | "phone"; src: string }) => void }) {
  if (step.kind !== "frame" && step.kind !== "todo") return null;
  const z = step.device === "mac" ? MAC_SIZE : PHONE_SIZE;
  const src = step.kind === "frame" ? frameUrl(step.params, sc) : "";
  return (
    <article className={`fl-card ${step.kind === "todo" ? "todo" : ""}`} style={{ width: z.w * scale + (step.device === "phone" ? 10 : 2) }}>
      <div className="fl-card-top">
        <span className="fl-n m-num">{String(n).padStart(2, "0")}</span>
        <span className={`fl-dev ${step.device}`}>{step.device === "mac" ? "Mac" : "iPhone"}</span>
        {step.kind === "todo" && <span className="fl-todo-tag">Not built yet</span>}
        {step.kind === "frame" && (
          <button className="fl-open" onClick={() => onOpen({ title: step.title, device: step.device, src })} aria-label={`Open ${step.title} large`}>
            Open
          </button>
        )}
      </div>
      {step.kind === "frame" ? (
        <Screen device={step.device} src={src} scale={scale} />
      ) : (
        <div className={`fl-screen fl-sketch ${step.device}`} style={{ width: z.w * scale, height: z.h * scale }}>
          {step.sketch.map((l, i) => (
            <span key={i} className={i === 0 ? "h" : ""}>
              {l}
            </span>
          ))}
        </div>
      )}
      <div className="fl-cap">
        <b>{step.title}</b>
        <p>
          <span className="k">When</span> {step.trigger}
        </p>
        <ul>
          {step.choices.map((c) => (
            <li key={c}>{c}</li>
          ))}
        </ul>
        {step.kind === "frame" && step.note && <p className="fl-note">{step.note}</p>}
      </div>
    </article>
  );
}

/* ---------- checks ---------- */

type Result = { state: "idle" | "running" | "pass" | "fail" | "todo" | "built"; ms?: number };

/** Loads one frame off screen and retries the check until it passes or 8 s go by. */
function runDom(c: Check, host: HTMLElement): Promise<boolean> {
  return new Promise((resolve) => {
    const sc = { ...DEFAULT_SCENARIO, ...c.scenario };
    const p = c.params as FrameParams;
    const z = p.ui === "mac" ? MAC_SIZE : PHONE_SIZE;
    const f = document.createElement("iframe");
    f.style.cssText = `position:absolute;left:-20000px;top:0;width:${z.w}px;height:${z.h}px;border:0`;
    f.src = frameUrl(p, sc);
    const t0 = Date.now();
    const done = (ok: boolean) => {
      window.clearInterval(id);
      f.remove();
      resolve(ok);
    };
    const id = window.setInterval(() => {
      const d = f.contentDocument;
      try {
        if (d?.body?.dataset.flowReady === "1" && c.dom!(d)) return done(true);
      } catch {
        /* not ready */
      }
      if (Date.now() - t0 > 8000) done(false);
    }, 150);
    host.appendChild(f);
  });
}

function Checks() {
  const [res, setRes] = useState<Record<string, Result>>({});
  const host = useRef<HTMLDivElement>(null);
  const running = Object.values(res).some((r) => r.state === "running");
  const run = async () => {
    setRes(Object.fromEntries(CHECKS.map((c) => [c.id, { state: "running" }])));
    const queue = [...CHECKS];
    const one = async () => {
      for (let c = queue.shift(); c; c = queue.shift()) {
        const t0 = Date.now();
        let ok = false;
        try {
          ok = c.logic ? c.logic() : await runDom(c, host.current!);
        } catch {
          ok = false;
        }
        const state: Result["state"] = c.desired ? (ok ? "built" : "todo") : ok ? "pass" : "fail";
        const id = c.id;
        setRes((r) => ({ ...r, [id]: { state, ms: Date.now() - t0 } }));
      }
    };
    await Promise.all([one(), one(), one()]);
  };
  useEffect(() => {
    run();
  }, []);
  const count = (s: Result["state"]) => Object.values(res).filter((r) => r.state === s).length;
  return (
    <section className="fl-checks" aria-label="Checks">
      <div className="fl-checks-head">
        <h2>Checks</h2>
        <button className="m-btn primary sm" onClick={run} disabled={running}>
          {running ? "Running…" : "Run again"}
        </button>
      </div>
      <p className="fl-sum">
        <span className="ok">{count("pass")} pass</span> · <span className={count("fail") ? "bad" : ""}>{count("fail")} fail</span> · <span className="todo">{count("todo")} not built</span>
        {count("built") ? <> · {count("built")} newly built</> : null}
      </p>
      <p className="m-small m-muted">Each check loads the real screen in its own scenario, whatever the switches above say.</p>
      <ul className="fl-list">
        {CHECKS.map((c) => {
          const r = res[c.id] ?? { state: "idle" };
          return (
            <li key={c.id} className={`fl-check ${r.state}`}>
              <span className="fl-dot" aria-hidden="true">
                {r.state === "pass" || r.state === "built" ? "✓" : r.state === "fail" ? "✕" : r.state === "todo" ? "○" : "…"}
              </span>
              <span className="fl-cname">
                {c.name}
                <small>
                  {c.logic ? "flow logic" : "rendered screen"}
                  {c.scenario ? ` · ${Object.values(c.scenario).join(", ")}` : ""}
                  {r.state === "todo" ? " · wanted, not built yet" : r.state === "built" ? " · wanted, and now passes" : ""}
                </small>
              </span>
            </li>
          );
        })}
      </ul>
      <div ref={host} aria-hidden="true" className="fl-host" />
    </section>
  );
}
