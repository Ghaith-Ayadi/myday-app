/** The sections of Settings that are mostly existing panes, arranged as blocks (.m-set-blk) so the
 *  search box can hide what doesn't match. Claude and Devices have their own files. */
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { api } from "../../api";
import { isWindows } from "../../platform";
import { Clients, DataPane, ExcludedPane, Group, PlayPane, Row, RulesPane, Toggle, UpdatesPane, useStatus } from "../../Settings";
import { changelog, CHANGELOG_URL, type PointKind } from "../../whatsnew/notes";
import { md, type SetupState, type Storage } from "../api";
import { useBackfill } from "../Backfill";
import { pausedWords } from "../pause";
import { PERMISSIONS_URL, PRICE, TRIAL_DAYS } from "../plan";
import { SupportAsk } from "../Privacy";
import { Categories, CategoryRules, ClassDefaults, SourcesList } from "../Sources";
import { TelemetrySettings } from "../Telemetry";
import { errText, MydayMark } from "../ui";

/** A searchable block of a section. */
export function Blk({ children }: { children: ReactNode }) {
  return <div className="m-set-blk">{children}</div>;
}

export function bytes(n: number) {
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)} GB`;
  if (n >= 1e6) return `${Math.round(n / 1e6)} MB`;
  if (n >= 1e3) return `${Math.round(n / 1e3)} KB`;
  return `${n} B`;
}

export function ago(ts: number | null | undefined) {
  if (!ts) return "never";
  const m = Math.round((Date.now() - ts) / 60_000);
  if (m < 1) return "just now";
  if (m < 60) return `${m} min ago`;
  if (m < 48 * 60) return `${Math.round(m / 60)} h ago`;
  return new Date(ts).toLocaleDateString("en-GB", { day: "numeric", month: "short" });
}

/** A setting kept in the database, read once and written on change. */
function useSetting(key: Parameters<typeof md.getSetting>[0]): [string | null | undefined, (v: string) => void] {
  const [v, setV] = useState<string | null | undefined>(undefined);
  useEffect(() => {
    md.getSetting(key)
      .then(setV)
      .catch(() => setV(null));
  }, [key]);
  const set = (x: string) => {
    setV(x);
    md.setSetting(key, x).catch(() => undefined);
  };
  return [v, set];
}

/* ---------- General ---------- */

export function GeneralSection() {
  const status = useStatus();
  const [autostart, setAutostart] = useState<boolean | null>(null);
  useEffect(() => {
    api.autostartEnabled().then(setAutostart);
  }, []);
  const [paused, setPaused] = useSetting("paused_until");
  const [menubar, setMenubar] = useSetting("menubar_style");
  const [, tick] = useState(0);
  useEffect(() => {
    const id = window.setInterval(() => tick((n) => n + 1), 30_000);
    return () => window.clearInterval(id);
  }, []);
  const until = Number(paused) || 0;
  const isPaused = until > Date.now();
  const pauseFor = (ms: number) => setPaused(String(Date.now() + ms));
  const tomorrow = () => {
    const d = new Date();
    d.setDate(d.getDate() + 1);
    d.setHours(6, 0, 0, 0);
    return d.getTime() - Date.now();
  };
  return (
    <>
      <Blk>
        <Group>
          <Row label="Open at login" hint="Tracking starts when you log in.">
            <Toggle on={!!autostart} disabled={autostart === null} onChange={async (v) => setAutostart(await api.setAutostart(v))} />
          </Row>
          <Row label="Tracking" hint={status?.last_error ?? "Samples every 2 seconds. After 5 minutes without input, time stops counting."}>
            <span className={`pill ${status?.running && !status.last_error && !isPaused ? "ok" : "warn"}`}>{isPaused ? "Paused" : status?.running ? "Running" : "Stopped"}</span>
          </Row>
          <Row label="Pause tracking" hint={isPaused ? `${pausedWords(until)}. Nothing is recorded meanwhile.` : "Nothing is recorded while paused. Also in the menu bar."}>
            {isPaused ? (
              <button className="btn" onClick={() => setPaused("0")}>
                Resume
              </button>
            ) : (
              <span className="m-set-seg">
                <button onClick={() => pauseFor(30 * 60_000)}>30 min</button>
                <button onClick={() => pauseFor(60 * 60_000)}>1 hour</button>
                <button onClick={() => pauseFor(tomorrow())}>Until tomorrow</button>
              </span>
            )}
          </Row>
        </Group>
      </Blk>
      {!isWindows && (
        <Blk>
          <Group title="Menu bar icon">
            <div className="m-set-choices" role="radiogroup" aria-label="Menu bar icon">
              {(["template", "color"] as const).map((k) => {
                const cur = (menubar === "color" ? "color" : "template") === k;
                return (
                  <button key={k} role="radio" aria-checked={cur} className={`m-set-choice${cur ? " on" : ""}`} onClick={() => setMenubar(k)}>
                    <b>
                      <span className={k === "template" ? "m-mono-mark" : ""}>
                        <MydayMark size={18} />
                      </span>
                      {k === "template" ? "Template" : "Color"}
                    </b>
                    <span>{k === "template" ? "Black and white, like other menu bar icons. The default." : "The Dome in MyDay orange."}</span>
                  </button>
                );
              })}
            </div>
          </Group>
        </Blk>
      )}
      <Blk>
        <Group>
          <Row label="Quit MyDay" hint="Tracking stops until MyDay opens again.">
            <button className="btn ghost" onClick={() => api.quit()}>
              Quit
            </button>
          </Row>
        </Group>
      </Blk>
    </>
  );
}

/* ---------- Plan ---------- */

/** Shown, never enforced: nothing locks when the trial ends (Ayadi, Nov 30 2026). */
export function PlanSection() {
  const [setup, setSetup] = useState<SetupState | null>(null);
  const [started] = useSetting("trial_started");
  useEffect(() => {
    md.setupState()
      .then(setSetup)
      .catch(() => undefined);
  }, []);
  if (!setup) return null;
  if (setup.self_built)
    return (
      <Blk>
        <Group note="Built from the code, so it's free for good. Thank you for trying it.">
          <Row label="Built it yourself" hint="Every feature, no trial, no account.">
            <span className="pill ok">Free</span>
          </Row>
        </Group>
      </Blk>
    );
  const since = Number(started) || (setup.days_since_first_run != null ? Date.now() - setup.days_since_first_run * 86_400_000 : Date.now());
  const day = Math.min(TRIAL_DAYS, Math.max(1, Math.floor((Date.now() - since) / 86_400_000) + 1));
  const ends = new Date(since + TRIAL_DAYS * 86_400_000).toLocaleDateString("en-GB", { day: "numeric", month: "short" });
  return (
    <Blk>
      <Group note={`Nothing to pay yet, and nothing stops working when the trial ends. When subscriptions open it will be ${PRICE} a month, or free if you build MyDay yourself.`}>
        <div className="m-set-plan">
          <div className="m-set-plan-top">
            <b>Free trial</b>
            <span>{day >= TRIAL_DAYS ? "trial time is up, keep going" : `ends ${ends}`}</span>
          </div>
          <div className="m-set-meter">
            <i style={{ width: `${(day / TRIAL_DAYS) * 100}%` }} />
          </div>
          <span className="grow-hint">
            Day {day} of {TRIAL_DAYS}. No card, no account.
          </span>
        </div>
      </Group>
    </Blk>
  );
}

/* ---------- What MyDay reads ---------- */

export function SourcesSection({ onPhone }: { onPhone: () => void }) {
  return (
    <Blk>
      <div className="m-set-card">
        <SourcesList onPair={onPhone} />
      </div>
      <p className="grp-note m-set-note-under">
        All of it stays on your devices.{" "}
        <button className="m-link" onClick={() => md.openLink(PERMISSIONS_URL).catch(() => undefined)}>
          Learn more
        </button>
      </p>
    </Blk>
  );
}

/* ---------- Projects and Rules ---------- */

export function ProjectsSection({ project, find }: { project: string | null; find: number }) {
  const [focus, setFocus] = useState<{ name: string } | null>(null);
  useEffect(() => {
    if (project) setFocus({ name: project });
  }, [project]);
  return (
    <Blk>
      <Clients focus={focus} find={find} />
    </Blk>
  );
}

export function RulesSection() {
  return (
    <>
      <Blk>
        <RulesPane />
      </Blk>
      <Blk>
        <PlayPane />
      </Blk>
      <Blk>
        <div className="m-set-card">
          <ClassDefaults />
        </div>
      </Blk>
      <Blk>
        <div className="m-set-card">
          <Categories />
          <CategoryRules />
        </div>
      </Blk>
    </>
  );
}

/* ---------- Labeling ---------- */

export function LabelingSection({ unsure, onQuickCheck }: { unsure?: number; onQuickCheck?: () => void }) {
  const [setup, setSetup] = useState<SetupState | null>(null);
  const [matcher, setMatcher] = useSetting("matcher");
  useEffect(() => {
    md.setupState()
      .then(setSetup)
      .catch(() => undefined);
  }, []);
  const v3 = matcher !== "v2";
  return (
    <>
      <Blk>
        <Group title="Who labels your time">
          <div className="m-set-choices">
            <button className="m-set-choice on" aria-pressed="true">
              <b>On this computer · Free</b>
              <span>Your rules, your fixes, and a built-in list of {setup?.catalog_size?.toLocaleString("en-GB") ?? "hundreds of"} apps and sites. What it can't tell, it asks you in Quick check.</span>
            </button>
            <button className="m-set-choice" disabled aria-disabled="true">
              <b>
                MyDay gateway · Pro <span className="m-tag warn">Coming soon</span>
              </b>
              <span>Stronger models, anonymized on this computer first, nothing kept. About a tenth of the questions.</span>
            </button>
          </div>
        </Group>
      </Blk>
      <Blk>
        <Group>
          <Row label="Matcher" hint="The older one stays in case the new one gets something wrong.">
            <span className="m-set-seg">
              <button className={v3 ? "on" : ""} aria-pressed={v3} onClick={() => setMatcher("v3")}>
                Current
              </button>
              <button className={!v3 ? "on" : ""} aria-pressed={!v3} onClick={() => setMatcher("v2")}>
                Older
              </button>
            </span>
          </Row>
          <Row label="Quick check" hint="Asks about time MyDay is less than 60% sure of, at the start and end of your day. Never about right now.">
            {!!unsure && <span className="pill warn">{unsure} to check</span>}
            {onQuickCheck && (
              <button className="btn ghost" onClick={onQuickCheck}>
                Check now
              </button>
            )}
          </Row>
        </Group>
      </Blk>
    </>
  );
}

/* ---------- Privacy ---------- */

export function PrivacySection() {
  const [storage, setStorage] = useState<Storage | null>(null);
  const [shots, setShots] = useSetting("screenshots");
  const [textDays, setTextDays] = useSetting("screen_text_days");
  const [siteIcons, setSiteIcons] = useSetting("site_icons_live");
  const [count, setCount] = useState<number | null>(null);
  const [confirm, setConfirm] = useState<"flush" | "purge" | null>(null);
  const [msg, setMsg] = useState<string | null>(null);
  const load = useCallback(() => {
    md.storage()
      .then(setStorage)
      .catch(() => undefined);
    const now = Date.now();
    md.screenshots(now - 3 * 86_400_000, now)
      .then((l) => setCount(l.length))
      .catch(() => setCount(null));
  }, []);
  useEffect(load, [load]);
  const run = async (f: () => Promise<string>) => {
    setConfirm(null);
    try {
      setMsg(await f());
    } catch (e) {
      setMsg(errText(e));
    }
    load();
  };
  return (
    <>
      <Blk>
        <h3 className="m-set-h3">Never recorded</h3>
        <ExcludedPane />
      </Blk>
      <Blk>
        <Group title="Private windows" note="Incognito, InPrivate and Private Browsing count as time only: no title, address, screenshot or screen text.">
          <Row label="Old screenshots of private windows" hint="Taken before private windows were left alone. Removes them and the text read from them.">
            {confirm === "purge" ? (
              <>
                <button className="btn" onClick={() => run(async () => ((n) => (n ? `Removed ${n} private-window screenshots.` : "No private-window screenshots found."))(await md.purgePrivateScreenshots()))}>
                  Remove
                </button>
                <button className="btn ghost" onClick={() => setConfirm(null)}>
                  Cancel
                </button>
              </>
            ) : (
              <button className="btn ghost" onClick={() => setConfirm("purge")}>
                Remove…
              </button>
            )}
          </Row>
        </Group>
      </Blk>
      {!isWindows && (
        <Blk>
          <Group title="Screenshots" note={msg ?? undefined}>
            <Row label="Take screenshots" hint="One of the window in front every 10 s while you work, read on this computer, kept 3 days. Never synced, never sent.">
              <Toggle on={shots !== "off"} disabled={shots === undefined} onChange={(v) => setShots(v ? "on" : "off")} />
            </Row>
            <Row label="Keep the text read from them" hint="MyDay reads each screenshot to tell projects apart. The pictures go after 3 days; the text stays this long, on this computer only. Older days are then labeled from titles and sites alone.">
              <select className="m-input" id="screen-text-days" aria-label="Keep the text read from screenshots" value={textDays ?? "30"} disabled={textDays === undefined} onChange={(e) => setTextDays(e.target.value)}>
                <option value="14">14 days</option>
                <option value="30">30 days</option>
                <option value="90">90 days</option>
                <option value="0">For good</option>
              </select>
            </Row>
            <Row label="Kept now" hint={storage ? `${count ?? "…"} screenshots · ${bytes(storage.screenshots_bytes)}` : "…"}>
              {confirm === "flush" ? (
                <>
                  <button className="btn" onClick={() => run(async () => `Deleted ${await md.flushScreenshots()} screenshots.`)}>
                    Delete {storage ? bytes(storage.screenshots_bytes) : "all"}
                  </button>
                  <button className="btn ghost" onClick={() => setConfirm(null)}>
                    Cancel
                  </button>
                </>
              ) : (
                <button className="btn ghost" disabled={!storage?.screenshots_bytes} onClick={() => setConfirm("flush")}>
                  Delete all…
                </button>
              )}
            </Row>
          </Group>
        </Blk>
      )}
      <Blk>
        <Group title="Site icons">
          <Row label="Fetch icons for other sites" hint="Logos for well-known sites are built into MyDay. Others show a letter, unless you switch this on: then MyDay asks such a site (and Slack, for workspace logos) for its icon once and keeps it on this computer. Only public sites, over https, saying it is MyDay; never anything about you. Off by default.">
            <Toggle on={siteIcons === "on"} disabled={siteIcons === undefined} onChange={(v) => setSiteIcons(v ? "on" : "off")} />
          </Row>
        </Group>
      </Blk>
      <Blk>
        <div className="m-set-card">
          <TelemetrySettings />
        </div>
      </Blk>
    </>
  );
}

/* ---------- Your data ---------- */

export function DataSection() {
  const bf = useBackfill();
  const [started, setStarted] = useState(false);
  const running = bf?.state === "running" || bf?.state === "pending";
  const done = bf?.state === "done";
  return (
    <>
      <Blk>
        <Group>
          <Row
            label="Import my history"
            hint={running ? "Filling in the last 4 weeks. Month fills in as it goes." : "Fills in the last 4 weeks from app and browser history on this computer. Estimated time is marked."}
          >
            {done && !started && <span className="pill ok">Done</span>}
            <button
              className="btn ghost"
              disabled={running || started}
              onClick={() => {
                setStarted(true);
                md.backfillRerun().catch(() => setStarted(false));
              }}
            >
              {running || started ? "Importing…" : done ? "Run again" : "Import"}
            </button>
          </Row>
        </Group>
      </Blk>
      <Blk>
        <DataPane />
      </Blk>
    </>
  );
}

/* ---------- Changelog ---------- */

const KIND: Record<PointKind, string> = { new: "New", better: "Better", fixed: "Fixed" };

export function ChangelogSection() {
  const entries = changelog().slice(0, 2);
  return (
    <Blk>
      <div className="m-set-log">
        {entries.length === 0 && <p className="grow-hint">No updates yet.</p>}
        {entries.map((e) => (
          <article key={e.version}>
            <header>
              <b>MyDay {e.version}</b>
              {e.date && <span>{new Date(`${e.date}T12:00:00`).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" })}</span>}
            </header>
            <ul>
              {e.points.map((p) => (
                <li key={p.title}>
                  <span className={`m-set-kind ${p.kind}`}>{KIND[p.kind]}</span>
                  <div>
                    <b>{p.title}</b>
                    <span>{p.body}</span>
                  </div>
                </li>
              ))}
            </ul>
          </article>
        ))}
        <button className="btn ghost m-set-more" onClick={() => md.openLink(CHANGELOG_URL)}>
          See every version on trymyday.com ↗
        </button>
      </div>
    </Blk>
  );
}

/* ---------- Updates and about ---------- */

export function UpdatesSection() {
  return (
    <>
      <Blk>
        <UpdatesPane />
      </Blk>
      <Blk>
        <SupportAsk />
      </Blk>
    </>
  );
}
