import { useCallback, useEffect, useState } from "react";
import { api } from "../api";
import { md, type CategoryDef, type CategoryRuleView, type ClassDefault, type PermissionKind, type SetupState, type TvFound, type TvReport, type TvStatus } from "./api";
import { AppIcon, asOf, catColor, catName, errText, SiteAvatar, useAppIcons } from "./ui";
import { THIS_MAC, WINDOWS_NOTE, isWindows } from "../platform";

type Src = { name: string; d: string; perm?: PermissionKind; phone?: boolean; always?: boolean };
const SOURCES: Src[] = [
  { name: "Apps and idle time", d: "Which app is in front and when you step away.", always: true },
  { name: "Websites", d: "The address in each browser. macOS asks once per browser.", perm: "automation" },
  { name: "Window titles and screenshots", d: `Which document, chat or tab. One screenshot every 10 s while you work, read by OCR on ${THIS_MAC}, kept 3 days.`, perm: "screen_recording" },
  { name: "See what's on your screen", d: "Today's Screen Time totals and details from apps like Claude and Slack.", perm: "accessibility" },
  { name: "Your activity on iPhone and this computer", d: "Per-app use on every device signed in to your Apple ID.", perm: "full_disk_access" },
  { name: "MyDay on iPhone", d: "Apple Health (sleep, workouts, steps) and phone usage by category.", phone: true },
];

export function permGranted(s: SetupState, p: PermissionKind) {
  if (p === "automation") return s.permissions.automation_asked;
  return s.permissions[p];
}

/** Settings › What MyDay reads: each source and the permission behind it. */
export function SourcesList({ onPair }: { onPair: () => void }) {
  const [setup, setSetup] = useState<SetupState | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const load = useCallback(() => {
    md.setupState()
      .then(setSetup)
      .catch((e) => setErr(errText(e)));
  }, []);
  useEffect(load, [load]);
  useEffect(() => {
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  }, [load]);

  if (err) return <div className="m-err">{err}</div>;
  if (!setup) return <div className="m-empty">Loading...</div>;
  const allow = async (p: PermissionKind) => {
    try {
      await md.requestPermission(p);
    } finally {
      load();
    }
  };

  if (isWindows) return <WindowsSources />;

  return (
    <>
      <div className="m-level">
        {SOURCES.map((s) => {
          // A browser that said no: its sites never show up, only "Chrome" (a tester, 8 Dec).
          const refused = s.perm === "automation" ? (setup.permissions.automation_denied ?? []) : [];
          const ok = (s.always ? true : s.perm ? permGranted(setup, s.perm) : false) && refused.length === 0;
          return (
            <div className="m-source" key={s.name}>
              <div>
                {s.name}
                <div className="d">{s.d}</div>
                {refused.length > 0 && (
                  <div className="d m-warn-text">
                    {refused.join(" and ")} said no, so its sites show up as just "{refused[0]}". In System Settings › Privacy & Security › Automation, open MyDay and switch {refused.length === 1 ? "it" : "them"} on.
                  </div>
                )}
              </div>
              <div className="m-rowx">
                {s.always && <span className="m-status ok">On</span>}
                {refused.length > 0 && (
                  <>
                    <span className="m-status warn">{refused.length === 1 ? `${refused[0]} said no` : `${refused.length} browsers said no`}</span>
                    <button className="m-btn sm" onClick={() => void api.openPrivacySettings("automation")}>
                      Open Settings
                    </button>
                  </>
                )}
                {s.perm && refused.length === 0 && (
                  <>
                    <span className={`m-status ${ok ? "ok" : "warn"}`}>{ok ? (s.perm === "automation" ? "Asked" : "Allowed") : "Not allowed yet"}</span>
                    {!ok && (
                      <button className="m-btn sm" onClick={() => allow(s.perm!)}>
                        Allow
                      </button>
                    )}
                  </>
                )}
                {s.phone && (
                  <button className="m-btn sm" onClick={onPair}>
                    iPhone settings
                  </button>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </>
  );
}

function tvState(t: TvStatus): { text: string; cls: string } {
  switch (t.state) {
    case "ok":
      return { text: t.last_pull ? `Read ${asOf(t.last_pull)}` : "Connected", cls: "ok" };
    case "unauthorized":
      return { text: "Choose Allow on the TV", cls: "warn" };
    case "no_adb_port":
      return { text: "Debugging is off on the TV", cls: "warn" };
    case "no_adb":
      return { text: `Needs adb on ${THIS_MAC}`, cls: "warn" };
    case "offline":
      return { text: t.last_pull ? `Off or away · read ${asOf(t.last_pull)}` : "Off or away", cls: "" };
    default:
      return { text: t.error ? `Could not read it: ${t.error}` : "Could not read it", cls: "warn" };
  }
}

/** Android TV: the TV's own app-usage log, read over the local network a few times a day.
 *  MyDay only talks to TVs added here, and only looks for TVs when "Add a TV" is clicked. */
export function AndroidTv() {
  const [r, setR] = useState<TvReport | null>(null);
  const [found, setFound] = useState<TvFound[] | null>(null);
  const [busy, setBusy] = useState<"read" | "look" | "add" | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const run = useCallback(async (what: "read" | "look" | "add", f: () => Promise<void>) => {
    setBusy(what);
    try {
      await f();
      setErr(null);
    } catch (e) {
      setErr(errText(e));
    } finally {
      setBusy(null);
    }
  }, []);
  // What is known as of the last read: opening this page reads nothing and looks for nothing.
  useEffect(() => {
    md.tvStatus()
      .then(setR)
      .catch(() => undefined);
  }, []);
  const read = () => run("read", async () => setR(await md.tvRefresh(true)));
  const look = () => run("look", async () => setFound(await md.tvScan()));
  const add = (t: TvFound) =>
    run("add", async () => {
      setR(await md.tvAdd(t));
      setFound((f) => (f ? f.filter((x) => x.ip !== t.ip) : f));
    });
  const remove = (t: TvStatus) => run("read", async () => setR(await md.tvRemove(t.id)));
  const has = !!r && r.tvs.length > 0;
  const allOk = has && r.tvs.every((t) => t.state === "ok" || t.state === "offline");
  const fresh = found?.filter((f) => !f.added) ?? [];
  return (
    <div className="m-sec">
      <div className="m-between">
        <h4 className="m-h4" style={{ margin: 0 }}>
          {has ? "Your Android TV" : "Connect your Android TV"}
        </h4>
        <span style={{ display: "inline-flex", gap: 6 }}>
          {has && (
            <button className="m-btn sm" onClick={read} disabled={!!busy || !r?.adb}>
              {busy === "read" ? "Reading..." : "Read now"}
            </button>
          )}
          <button className="m-btn sm" onClick={look} disabled={!!busy}>
            {busy === "look" ? "Looking..." : has ? "Add another TV" : "Look for my TV"}
          </button>
        </span>
      </div>
      <p className="m-small m-muted" style={{ marginTop: 6 }}>
        Google TV and Android TV sets keep a few days of which app was on screen. MyDay reads that log over your Wi-Fi every few hours, so TV time lands on your day even if the computer was closed. App names and times only; nothing leaves this computer. MyDay only talks to a TV you add here, and only looks for TVs when you click the button.
      </p>
      {r?.tvs.map((t) => {
        const st = tvState(t);
        return (
          <div className="m-source" key={t.id || t.ip}>
            <div>
              {t.name}
              <div className="d">{[t.model, t.ip, t.history_from && t.state === "ok" ? `history from ${asOf(t.history_from)}` : null].filter(Boolean).join(" · ")}</div>
            </div>
            <span style={{ display: "inline-flex", gap: 8, alignItems: "center" }}>
              <span className={`m-status ${st.cls}`}>{st.text}</span>
              <button className="m-btn sm ghost" onClick={() => remove(t)} disabled={!!busy} title="Forget this TV. The time already read from it stays.">
                Remove
              </button>
            </span>
          </div>
        );
      })}
      {fresh.map((t) => (
        <div className="m-source" key={`found-${t.ip}`}>
          <div>
            {t.name}
            <div className="d">{[t.model, t.ip, t.adb_port ? null : "debugging is off on this TV"].filter(Boolean).join(" · ")}</div>
          </div>
          <button className="m-btn sm primary" onClick={() => add(t)} disabled={!!busy}>
            {busy === "add" ? "Adding..." : "Add this TV"}
          </button>
        </div>
      ))}
      {found && fresh.length === 0 && !busy && <div className="m-small m-muted" style={{ padding: "7px 0 7px 14px" }}>{found.length ? "No other Android TV found on this network." : "No Android TV found on this network. It has to be on, and on the same Wi-Fi."}</div>}
      {(!allOk || (found && fresh.length === 0 && !has)) && (
        <ol className="m-small m-muted" style={{ margin: "8px 0 0", paddingLeft: 32, lineHeight: 1.6 }}>
          <li>On the TV: Settings › System › About, then click Android TV OS build (or Build) 7 times to unlock Developer options.</li>
          <li>Settings › System › Developer options: turn on USB debugging (and Network or Wireless debugging if the TV has it).</li>
          <li>Click {has ? "Read now" : "Look for my TV"} here, add it, then choose Allow on the TV, with Always allow from this computer ticked.</li>
        </ol>
      )}
      <button className="m-btn sm ghost" style={{ marginTop: 8 }} onClick={() => md.openLink(TV_GUIDE_URL)}>
        Step-by-step guide, by TV brand ↗
      </button>
      {err && <div className="m-err">{err}</div>}
    </div>
  );
}

/** The site guide for turning on network debugging, brand by brand (TCL, Sony, Hisense, Philips, Chromecast). */
export const TV_GUIDE_URL = "https://trymyday.com/guides/google-tv.html";

export function Categories() {
  const [cats, setCats] = useState<CategoryDef[]>([]);
  const [name, setName] = useState("");
  const [color, setColor] = useState("#5b8a3a");
  const [overlay, setOverlay] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const load = () => {
    md.listCategories()
      .then(setCats)
      .catch((e) => setErr(errText(e)));
  };
  useEffect(load, []);
  const add = async () => {
    if (!name.trim()) return;
    try {
      await md.addCategory(name.trim(), color, overlay);
      setName("");
      setErr(null);
      load();
    } catch (e) {
      setErr(errText(e));
    }
  };
  return (
    <div className="m-sec">
      <h4 className="m-h4">Categories</h4>
      <p className="m-small m-muted" style={{ marginTop: 0 }}>
        Exclusive categories take turns and add up to 24 h. On-top categories ride over them, like Move and People.
      </p>
      <div className="m-list m-cats">
        {cats.map((c) => (
          <div className="it" key={c.id}>
            <span className="m-sw" style={{ background: catColor(c.id, cats), width: 12, height: 12 }} />
            <span>{c.name}</span>
            <span className="m-small m-muted">{c.kind === "overlay" ? "On top" : "Exclusive"}</span>
            {c.builtin ? (
              <span className="m-small m-faint">Built in</span>
            ) : (
              <button
                className="m-btn sm danger"
                onClick={async () => {
                  try {
                    await md.removeCategory(c.id);
                    load();
                  } catch (e) {
                    setErr(errText(e));
                  }
                }}
              >
                Remove
              </button>
            )}
          </div>
        ))}
      </div>
      <div className="m-rowx m-wrap" style={{ marginTop: 10, gap: 8 }}>
        <input className="m-input" placeholder="New category, e.g. Commute" value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && add()} />
        <input className="m-swatch" type="color" value={color} onChange={(e) => setColor(e.target.value)} aria-label="Color" />
        <select className="m-input" value={overlay ? "overlay" : "exclusive"} onChange={(e) => setOverlay(e.target.value === "overlay")}>
          <option value="exclusive">Exclusive</option>
          <option value="overlay">On top</option>
        </select>
        <button className="m-btn" onClick={add} disabled={!name.trim()}>
          Add category
        </button>
      </div>
      {err && <div className="m-err">{err}</div>}
    </div>
  );
}

/** What a whole kind of app or site counts as by default (a tester, 8 Dec: TikTok is work for her).
 * Every row is MyDay's built-in default, out in the open, and one click changes it for all apps
 * and sites of that kind, on the Mac and the iPhone. Your rules and fixes still beat it. */
export function ClassDefaults() {
  const [list, setList] = useState<ClassDefault[] | null>(null);
  const [cats, setCats] = useState<CategoryDef[]>([]);
  const [open, setOpen] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const load = () => {
    md.listClassDefaults()
      .then(setList)
      .catch((e) => setErr(errText(e)));
    md.listCategories()
      .then(setCats)
      .catch(() => undefined);
  };
  useEffect(load, []);
  const choices = cats.filter((c) => c.kind === "exclusive" && c.id !== "sleep" && c.id !== "untracked" && c.id !== "unsorted");
  const set = async (id: string, category: string | null) => {
    setErr(null);
    // Shown at once; the save follows.
    setList((l) => l?.map((x) => (x.id === id ? { ...x, yours: category } : x)) ?? l);
    setOpen(null);
    try {
      await md.setClassDefault(id, category);
    } catch (e) {
      setErr(errText(e));
      load();
    }
  };
  const label = (c: string | null) => (c ? catName(c, cats) : "Depends on what's in it");
  return (
    <div className="m-sec m-cdefs">
      <h4 className="m-h4">What counts as what, out of the box</h4>
      <p className="m-small m-muted" style={{ marginTop: 0 }}>
        MyDay's starting guesses for whole kinds of apps and sites. If social media is your job, make it Work here once. Your own rules and fixes still win.
      </p>
      {list?.map((x) => {
        const now = x.yours ?? x.builtin;
        return (
          <div className={`m-cdef ${x.yours ? "is-yours" : ""}`} key={x.id}>
            <div className="m-cdef-row">
              <span className="m-cdef-name">
                <b>{x.name.charAt(0).toUpperCase() + x.name.slice(1)}</b>
                <span className="m-small m-muted">{x.examples.join(", ")}</span>
              </span>
              <button className="m-labelbtn" aria-expanded={open === x.id} onClick={() => setOpen(open === x.id ? null : x.id)}>
                {now && <span className="m-sw" style={{ background: catColor(now, cats), marginRight: 4 }} />}
                {label(now)}
                {x.yours ? <span className="m-faint"> · yours</span> : <span className="m-faint"> · built in</span>} ▾
              </button>
            </div>
            {open === x.id && (
              <div className="m-rowx m-wrap m-cdef-pick">
                {choices.map((c) => (
                  <button key={c.id} className={`m-chip ${now === c.id ? "on" : ""}`} onClick={() => set(x.id, c.id)}>
                    <span className="m-sw" style={{ background: catColor(c.id, cats) }} />
                    {c.name}
                  </button>
                ))}
                {x.yours && (
                  <button className="m-btn ghost sm" onClick={() => set(x.id, null)}>
                    Back to built in ({label(x.builtin)})
                  </button>
                )}
              </div>
            )}
          </div>
        );
      })}
      {err && <div className="m-err">{err}</div>}
    </div>
  );
}

/** A rule's lead mark: the app's logo, the site's, or nothing for folders and titles. */
function RuleMark({ r, icons }: { r: CategoryRuleView; icons: Record<string, string> }) {
  if (r.when.domain) return <SiteAvatar domain={r.when.domain} size={18} />;
  if (r.when.app) return <AppIcon bundle={r.when.app} name={r.label} icons={icons} size={18} />;
  return <span style={{ width: 18, flex: "none" }} aria-hidden />;
}

/** Category rules: Settings › Rules. */
export function CategoryRules() {
  const [rules, setRules] = useState<CategoryRuleView[] | null>(null);
  const [cats, setCats] = useState<CategoryDef[]>([]);
  const load = () => {
    md.listCategoryRules()
      .then(setRules)
      .catch(() => setRules([]));
    md.listCategories()
      .then(setCats)
      .catch(() => undefined);
  };
  useEffect(load, []);
  const icons = useAppIcons((rules ?? []).map((r) => r.when.app ?? "").filter(Boolean));
  return (
    <div className="m-sec">
      <h4 className="m-h4">Category rules</h4>
      <p className="m-small m-muted" style={{ marginTop: 0 }}>
        Made by "always treat this as" in a block or in Quick check. A rule beats the AI; your edits beat rules.
      </p>
      {rules && rules.length === 0 && <div className="m-empty">No rules yet.</div>}
      <div className="m-list">
        {rules?.map((r) => (
          <div className="it" key={r.id}>
            <span className="m-rowx" style={{ gap: 8, minWidth: 0 }}>
              <RuleMark r={r} icons={icons} />
              <span className="m-ellip">{r.label || r.when.domain || r.when.app || r.when.title || "Rule"}</span>
              <span className="m-muted m-small" style={{ whiteSpace: "nowrap" }}>
                <span className="m-sw" style={{ background: catColor(r.category, cats), marginRight: 4 }} />
                {catName(r.category, cats)}
                {r.project ? ` · ${r.project}` : ""}
              </span>
            </span>
            <button
              className="m-btn sm danger"
              onClick={async () => {
                await md.removeCategoryRule(r.id);
                load();
              }}
            >
              Remove
            </button>
          </div>
        ))}
      </div>

    </div>
  );
}

/** Windows: what this computer reads, and what needs a Mac. Nothing to allow. */
const WIN_SOURCES: { name: string; d: string }[] = [
  { name: "Apps and window titles", d: "Which program is in front and its window title, every 2 s." },
  { name: "Idle and lock screen", d: "When you step away or lock the computer." },
  { name: "Websites", d: "The address in Chrome, Edge, Brave, Vivaldi and Firefox, read from the address bar." },
  { name: "Calls", d: "Which app has the microphone and for how long: Slack, Zoom, Teams, Meet, WhatsApp. Never the audio." },
  { name: "Private browsing", d: "Incognito and InPrivate windows count as time only: no title, address or screenshot." },
  { name: "Screenshots and OCR", d: "One screenshot every 10 s while you work, read by the OCR built into Windows, kept 3 days on this computer." },
];

function WindowsSources() {
  return (
    <>
      <div className="m-between">
        <h4 className="m-h4" style={{ margin: 0 }}>
          What MyDay reads
        </h4>
        <span className="m-small m-muted">Nothing to allow on Windows. All of it stays on this computer.</span>
      </div>
      <div className="m-level">
        {WIN_SOURCES.map((s) => (
          <div className="m-source" key={s.name}>
            <div>
              {s.name}
              <div className="d">{s.d}</div>
            </div>
            <div className="m-rowx">
              <span className="m-status ok">On</span>
            </div>
          </div>
        ))}
        <div className="m-source">
          <div>
            Screen Time, iPhone, Apple Health
            <div className="d">These come from Apple devices and need MyDay on a Mac.</div>
          </div>
          <div className="m-rowx">
            <span className="m-status">Needs a Mac</span>
          </div>
        </div>
      </div>
      <p className="m-small m-muted">{WINDOWS_NOTE}</p>
    </>
  );
}
