/**
 * Synthetic data for previews outside Tauri: a developer's day (Cursor, Claude, Terminal, GitHub,
 * Slack, YouTube; projects Myday and Acme). Nothing here is real data.
 */
import type { Conditions, Selector } from "../api";
import type {
  BackfillStatus,
  ClaudeApps,
  PhoneFreshness,
  BlockDetail,
  Card,
  ContribCard,
  ContribDeck,
  CategoryDef,
  CategoryRuleView,
  ClassDefault,
  DayView,
  DTotal,
  Lane,
  MdEvent,
  ProjectInfo,
  ProjectOp,
  Discovery,
  ConfirmedProjects,
  BreakdownFilter,
  Entry,
  PlayRuleV,
  Shot,
  ProjectRule,
  RemoteOp,
  RulesView,
  Pairing,
  PermissionKind,
  PhoneState,
  Wearable,
  LateSleep,
  Question,
  Segment,
  SetupState,
  Source,
  Storage,
  SyncStatus,
  QuickCheckView,
  WeekDay,
  WindowDetail,
} from "./api";

const MIN = 60_000;
const HOUR = 60 * MIN;

export function localDate(d: Date) {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}
export function dateStart(date: string) {
  const [y, m, d] = date.split("-").map(Number);
  return new Date(y, m - 1, d).getTime();
}

const t = (hm: string) => {
  const [h, m] = hm.split(":").map(Number);
  return (h * 60 + m) * MIN;
};

type W = {
  id: number;
  app: string;
  bundle: string;
  title: string | null;
  domain: string | null;
  folder: string | null;
  account: string | null;
  a: string;
  b: string;
  cat: string;
  project: string | null;
  conf: number;
  source: Source;
  why: string;
  ocr?: string;
};

const CURSOR = "com.todesktop.230313mzl4w4u92";
const CHROME = "com.google.Chrome";
const CLAUDE = "com.anthropic.claudefordesktop";

const WINDOWS: W[] = [
  { id: 1, app: "Cursor", bundle: CURSOR, title: "auth.rs · fernhill", domain: null, folder: "/Users/dev/code/fernhill", account: null, a: "09:02", b: "09:48", cat: "work", project: "Fernhill", conf: 0.97, source: "rule", why: "Rule: folder ~/code/fernhill is Fernhill", ocr: "fn verify_token(claims: &Claims) -> Result<User, AuthError> { let key = keys.current()?;" },
  { id: 2, app: "Terminal", bundle: "com.apple.Terminal", title: "cargo test · fernhill", domain: null, folder: "/Users/dev/code/fernhill", account: null, a: "09:48", b: "10:20", cat: "work", project: "Fernhill", conf: 0.95, source: "rule", why: "Rule: folder ~/code/fernhill is Fernhill", ocr: "running 48 tests ... test result: ok. 48 passed; 0 failed" },
  { id: 3, app: "Claude", bundle: CLAUDE, title: "Refactor the sync engine", domain: null, folder: null, account: "Personal", a: "10:20", b: "10:40", cat: "work", project: "Fernhill", conf: 0.86, source: "classifier", why: "Classifier: Claude in the morning is usually Fernhill" },
  { id: 4, app: "Google Chrome", bundle: CHROME, title: "Claude Code hooks, explained - YouTube", domain: "youtube.com", folder: null, account: "Personal", a: "10:40", b: "10:52", cat: "play", project: null, conf: 0.52, source: "catalog", why: "Catalog: YouTube is usually play" },
  { id: 5, app: "Cursor", bundle: CURSOR, title: "sync.rs · fernhill", domain: null, folder: "/Users/dev/code/fernhill", account: null, a: "10:52", b: "11:50", cat: "work", project: "Fernhill", conf: 0.97, source: "rule", why: "Rule: folder ~/code/fernhill is Fernhill" },
  { id: 6, app: "Google Chrome", bundle: CHROME, title: "Pull request 42 · dev/fernhill · GitHub", domain: "github.com", folder: null, account: "Work", a: "11:50", b: "12:25", cat: "work", project: "Fernhill", conf: 0.9, source: "learned", why: "Learned: you fixed this window before" },
  { id: 7, app: "Slack", bundle: "com.tinyspeck.slackmacgap", title: "#release", domain: null, folder: null, account: "Acme", a: "13:45", b: "14:20", cat: "work", project: "Acme", conf: 0.99, source: "rule", why: "Rule: Slack workspace Acme" },
  { id: 8, app: "Google Chrome", bundle: CHROME, title: "Pull request 214 · acme/api · GitHub", domain: "github.com", folder: null, account: "Work", a: "14:20", b: "15:00", cat: "work", project: "Acme", conf: 0.84, source: "ai", why: "AI: a pull request in acme/api, Acme" },
  { id: 9, app: "Zoom", bundle: "us.zoom.xos", title: "Standup", domain: null, folder: null, account: null, a: "15:00", b: "15:30", cat: "work", project: "Acme", conf: 0.88, source: "classifier", why: "Classifier: weekday Zoom at 15:00 is the Acme standup" },
  { id: 10, app: "Cursor", bundle: CURSOR, title: "billing.ts · acme", domain: null, folder: "/Users/dev/code/acme", account: null, a: "15:30", b: "16:50", cat: "work", project: "Acme", conf: 0.97, source: "rule", why: "Rule: folder ~/code/acme is Acme" },
  { id: 11, app: "Google Chrome", bundle: CHROME, title: "Ask HN: What are you working on? | Hacker News", domain: "news.ycombinator.com", folder: null, account: "Personal", a: "16:50", b: "17:05", cat: "play", project: null, conf: 0.61, source: "catalog", why: "Catalog: news sites are usually play" },
  { id: 12, app: "Claude", bundle: CLAUDE, title: "Acme release notes", domain: null, folder: null, account: "Personal", a: "17:05", b: "17:40", cat: "work", project: "Acme", conf: 0.9, source: "edit", why: "Your edit" },
  { id: 13, app: "Google Chrome", bundle: CHROME, title: "Factorio megabase tour - YouTube", domain: "youtube.com", folder: null, account: "Personal", a: "21:00", b: "22:05", cat: "play", project: null, conf: 0.93, source: "catalog", why: "Catalog: YouTube is usually play" },
  { id: 14, app: "Google Chrome", bundle: CHROME, title: "r/rust", domain: "reddit.com", folder: null, account: "Personal", a: "22:05", b: "22:30", cat: "play", project: null, conf: 0.7, source: "catalog", why: "Catalog: Reddit is usually play" },
  { id: 15, app: "Google Chrome", bundle: CHROME, title: "Messenger", domain: "messenger.com", folder: null, account: "Personal", a: "17:42", b: "17:58", cat: "play", project: null, conf: 0.6, source: "catalog", why: "Catalog: Messenger is usually play" },
  { id: 16, app: "Google Chrome", bundle: CHROME, title: "Instagram", domain: "instagram.com", folder: null, account: "Personal", a: "19:10", b: "19:24", cat: "play", project: null, conf: 0.6, source: "catalog", why: "Catalog: Instagram is usually play" },
  { id: 17, app: "Google Chrome", bundle: CHROME, title: "Daily digest", domain: "tiimoapp.com", folder: null, account: "Personal", a: "19:26", b: "19:36", cat: "play", project: null, conf: 0.5, source: "catalog", why: "Catalog" },
  { id: 18, app: "Google Chrome", bundle: CHROME, title: "Inbox", domain: "linear.app", folder: null, account: "Work", a: "08:35", b: "08:55", cat: "work", project: null, conf: 0.5, source: "catalog", why: "Catalog" },
];

type Ev = [lane: string, a: string, b: string, cat: string, label: string, detail: string, estimated?: boolean];
const EVENTS: Ev[] = [
  ["body", "00:00", "07:15", "sleep", "Sleep", "Apple Watch"],
  ["iphone", "07:25", "07:45", "play", "Social, News", "passed 15 min"],
  ["body", "08:00", "08:30", "move", "Walk", "3,400 steps"],
  ["places", "00:00", "12:25", "other", "Home", ""],
  ["places", "12:30", "13:35", "people", "Noodle bar", "visit"],
  ["people", "12:30", "13:30", "people", "Lunch with Sam", "Calendar"],
  ["iphone", "13:05", "13:20", "play", "Social", "passed 15 min"],
  ["iphone-app", "13:05", "13:18", "play", "Instagram", "com.burbn.instagram"],
  ["iphone-app", "20:12", "20:40", "play", "YouTube", "com.google.ios.youtube"],
  ["places", "13:40", "17:55", "other", "Home", ""],
  ["people", "15:00", "15:30", "people", "Standup", "Calendar, mic in use"],
  ["places", "18:00", "19:05", "move", "Gym", "visit"],
  ["body", "18:05", "19:00", "move", "Strength", "Apple Watch, 55m"],
  ["places", "19:10", "24:00", "other", "Home", ""],
  ["iphone", "20:10", "20:50", "play", "Video", "passed 30 min"],
  ["tv", "19:15", "20:05", "play", "YouTube", ""],
  ["tv", "20:05", "20:25", "play", "Plex", ""],
  ["tv", "20:25", "20:40", "play", "Cooltv", ""],
  ["people", "22:30", "22:45", "people", "Call", "FaceTime"],
  ["body", "23:40", "24:00", "sleep", "Sleep", "Estimated from your first and last activity", true],
];

const BUILTIN: CategoryDef[] = [
  { id: "work", name: "Work", color: "#4766d1", kind: "exclusive", builtin: true },
  { id: "play", name: "Play", color: "#e08a2c", kind: "exclusive", builtin: true },
  { id: "sleep", name: "Sleep", color: "#7a62c2", kind: "exclusive", builtin: true },
  { id: "move", name: "Move", color: "#179c8f", kind: "overlay", builtin: true },
  { id: "people", name: "People", color: "#d1528a", kind: "overlay", builtin: true },
  { id: "other", name: "Other", color: "#9a9ca0", kind: "exclusive", builtin: true },
  { id: "unsorted", name: "Unsorted", color: "#b7ab97", kind: "exclusive", builtin: true },
  { id: "untracked", name: "Untracked", color: "#d6d6d3", kind: "exclusive", builtin: true },
];

/* ---------- mutable preview state ---------- */

/** The groups of apps and sites, as the Mac lists them (examples from the shipped catalog). */
const CLASS_DEFAULTS: Omit<ClassDefault, "yours">[] = [
  { id: "scrolling", name: "social feeds", builtin: "play", examples: ["Instagram", "TikTok", "Reddit", "X (Twitter)", "Facebook"] },
  { id: "watching", name: "video", builtin: "play", examples: ["YouTube", "Vimeo", "Twitch"] },
  { id: "streaming", name: "films and series", builtin: "play", examples: ["Netflix", "Disney+", "Prime Video"] },
  { id: "listening", name: "music and podcasts", builtin: "play", examples: ["Spotify", "Music", "Podcasts"] },
  { id: "gaming", name: "games", builtin: "play", examples: ["Steam", "Chess.com"] },
  { id: "reading", name: "reading and news", builtin: "play", examples: ["Hacker News", "Medium", "Substack"] },
  { id: "shopping", name: "shopping", builtin: "play", examples: ["Amazon", "eBay"] },
  { id: "messaging", name: "messaging", builtin: "play", examples: ["WhatsApp", "Messenger", "Telegram"] },
  { id: "asking_ai", name: "AI chats", builtin: null, examples: ["Claude", "ChatGPT", "Perplexity"] },
  { id: "email", name: "email", builtin: null, examples: ["Gmail", "Mail", "Outlook"] },
  { id: "work_chat", name: "work chat", builtin: "work", examples: ["Slack", "Microsoft Teams"] },
];

const state = {
  /** Your defaults for groups of apps and sites (Settings > Rules). */
  classDefaults: {} as Record<string, string>,
  /** Fixes by window id; `at` is when "the Mac" applies it (the phone preview waits a few seconds). */
  fixes: new Map<number, { cat: string; project: string | null; at: number }>(),
  projects: [
    { name: "Fernhill", color: "#4766d1", icon: null, logo: null, archived: false },
    { name: "Acme", color: "#c2410c", icon: null, logo: `data:image/svg+xml;base64,${btoa('<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" rx="12" fill="#c2410c"/><path d="M32 14 50 48H14Z" fill="#fff"/></svg>')}`, archived: false },
    { name: "Learning", color: "#179c8f", icon: null, logo: null, archived: false },
    { name: "Old client site", color: null, icon: null, logo: null, archived: true },
  ] as ProjectInfo[],
  added: [] as { id: string; start: number; end: number; cat: string; project: string | null }[],
  /** When the day was last sorted here (`preview.sortNow`); until then, two minutes ago. */
  sortedAt: null as number | null,
  skipped: new Set<string>(),
  contrib: new Set<string>(),
  settings: new Map<string, string>([
    ["ai", "local"],
    ["batch_engine", "on"],
    ["screenshots", "on"],
    ["sync_icloud", "1"],
    ...(() => {
      try {
        return Object.entries(JSON.parse(localStorage.getItem("myday-preview-settings") || "{}")) as [string, string][];
      } catch {
        return [];
      }
    })(),
  ]),
  perms: { accessibility: false, screen_recording: true, automation_asked: true, full_disk_access: false },
  cats: [...BUILTIN, { id: "commute", name: "Commute", color: "#5b8a3a", kind: "exclusive" as const, builtin: false }],
  rules: [
    { id: "r1", category: "work", project: "Fernhill", label: "Folder ~/code/fernhill", when: { project: "/Users/me/code/fernhill" } },
    { id: "r2", category: "work", project: "Acme", label: "Slack workspace Acme", when: { app: "com.tinyspeck.slackmacgap", account: "Acme" } },
    { id: "r3", category: "play", project: null, label: "reddit.com", when: { domain: "reddit.com" } },
  ] as CategoryRuleView[],
  projectRules: [
    { id: 1, client_id: 1, client: "Acme", label: "Folder ~/code/acme", project: "/Users/dev/code/acme" },
    { id: 2, client_id: 1, client: "Acme", label: "Slack workspace Acme", app: "com.tinyspeck.slackmacgap", account: "Acme" },
    { id: 3, client_id: 2, client: "Fernhill", label: "Folder ~/code/fernhill", project: "/Users/dev/code/fernhill" },
  ] as ProjectRule[],
  playRules: [
    { id: 1, label: "youtube.com", domain: "youtube.com" },
    { id: 2, label: "reddit.com", domain: "reddit.com" },
  ] as PlayRuleV[],
  defaultProject: null as string | null,
  phone: {
    paired: false,
    mac_name: null as string | null,
    fingerprint: null as string | null,
    health: "unknown",
    location: "unknown",
    screen_time: "unavailable",
    icloud_folder: null as string | null,
    last_sync: null as number | null,
    peers: [] as string[],
    device_id: "iphone-7f3a",
  } as PhoneState,
  shots: 412,
  excluded: new Set<string>(["com.spotify.client"]),
  pairAt: 0,
  /** Session names you gave, by the session's start. */
  names: new Map<number, string>(),
  deletedShots: new Set<string>(),
  deleted: [] as { sel: Selector; start?: number; end?: number }[],
  deletedWindows: new Set<number>(),
};

/* ---------- staged scenarios (the onboarding review page, #flows) ---------- */

let staged = false;
let stagedWearables: Wearable[] | null = null;

/** What one frame of the review page starts from. Nothing is written to localStorage once staged. */
export type Stage = {
  settings?: Record<string, string>;
  perms?: Partial<SetupState["permissions"]>;
  phone?: Partial<PhoneState>;
  /** The watches and rings Apple Health reports. */
  wearables?: Wearable[];
  /** Whether an iPhone has paired with this Mac (the Mac's pairing card). */
  phonePaired?: boolean;
};

export function stage(s: Stage) {
  staged = true;
  state.settings.clear();
  for (const [k, v] of [["ai", "local"], ["batch_engine", "on"], ["screenshots", "on"], ["sync_icloud", "1"]]) state.settings.set(k, v);
  for (const [k, v] of Object.entries(s.settings ?? {})) state.settings.set(k, v);
  Object.assign(state.perms, { accessibility: false, screen_recording: false, automation_asked: false, full_disk_access: false }, s.perms);
  Object.assign(state.phone, s.phone);
  stagedWearables = s.wearables ?? [];
  // -1 keeps the preview from "pairing" a few seconds after the code shows.
  state.pairAt = s.phonePaired ? 1 : -1;
}

/* ---------- the day ---------- */

/**
 * `?panel=`: loading (never answers), error (the read fails), slow (a move takes 1.5 s),
 * failsave (a move fails). For checking the side panel's states.
 */
const panelParam = () => (typeof location === "undefined" ? null : new URLSearchParams(location.search).get("panel"));
function panelGate(): Promise<never> | null {
  const q = panelParam();
  if (q === "loading") return new Promise<never>(() => undefined);
  if (q === "error") return Promise.reject(new Error("the Mac did not answer"));
  return null;
}

/** A lane piece as the event the Mac would send. */
function eventShape(e: { lane: string; cat: string; label: string; detail: string }): Pick<MdEvent, "kind" | "label" | "source"> & { value?: number } {
  if (e.lane === "body") return { kind: e.cat === "sleep" ? "health.sleep" : "health.workout", label: e.label, source: e.detail };
  if (e.lane === "tv") return { kind: "tv.app", label: `${e.label}|play`, source: null };
  if (e.lane === "iphone-app") return { kind: "phone.app", label: `${e.label}|${e.cat}`, source: e.detail };
  if (e.lane === "iphone") return { kind: "phone.usage", label: e.label, source: null, value: Number(e.detail.match(/\d+/)?.[0] ?? 0) };
  if (e.label === "Call") return { kind: "call", label: null, source: e.detail };
  return { kind: "calendar.event", label: e.label, source: e.detail };
}

/** The gaps between windows inside a block: the Mac was locked. */
function awayIn(ws: { start: number; end: number }[], start: number, end: number) {
  const out: { kind: string; start: number; end: number }[] = [];
  let at = start;
  for (const w of [...ws].sort((a, b) => a.start - b.start)) {
    if (w.start - at >= 5 * MIN) out.push({ kind: "locked", start: at, end: w.start });
    at = Math.max(at, w.end);
  }
  const stop = Math.min(end, Date.now());
  if (stop - at >= 5 * MIN && ws.length) out.push({ kind: "locked", start: at, end: stop });
  return out;
}

function seeded(n: number) {
  const x = Math.sin(n) * 10000;
  return x - Math.floor(x);
}

/** The windows of one date, in absolute ms, with fixes applied. */
function windowsOf(date: string) {
  const s = dateStart(date);
  const dow = new Date(s).getDay();
  const weekend = dow === 0;
  const r = seeded(s / 86_400_000);
  const gone = (w: W, a: number, b: number) =>
    state.deleted.some(
      ({ sel, start, end }) =>
        (sel.app == null || sel.app === w.bundle) &&
        (sel.domain == null || sel.domain === w.domain) &&
        (sel.title == null || sel.title === (w.title ?? "")) &&
        (sel.account == null || sel.account === w.account) &&
        (sel.project == null || sel.project === w.folder) &&
        (start == null || (a < (end ?? Infinity) && b > start)),
    );
  return WINDOWS.filter((w) => !(weekend && w.project === "Acme") && !state.deletedWindows.has(w.id) && !gone(w, s + t(w.a), s + t(w.b))).map((w) => {
    const f = state.fixes.get(w.id);
    const fix = f && f.at <= Date.now() ? f : undefined;
    let b = s + t(w.b);
    if (w.id === 14) b += Math.round(r * 50) * MIN;
    return { ...w, start: s + t(w.a), end: b, cat: fix?.cat ?? w.cat, project: fix ? fix.project : w.project, source: (fix ? "edit" : w.source) as Source, conf: fix ? 1 : w.conf, why: fix ? "Your edit" : w.why };
  });
}

function eventsOf(date: string) {
  const s = dateStart(date);
  return EVENTS.map(([lane, a, b, cat, label, detail, est]) => ({ lane, start: s + t(a), end: s + t(b), cat, label, detail, est: !!est }));
}

const PHONE = typeof location !== "undefined" && (new URLSearchParams(location.search).has("phone") || /iPhone|iPad/.test(navigator.userAgent));

/** Stand-in app icons for the preview: a letter on the app's color. */
const ICONS: Record<string, [string, string]> = {
  [CURSOR]: ["C", "#1b1c1d"],
  [CHROME]: ["G", "#3d7be0"],
  [CLAUDE]: ["A", "#d97757"],
  "com.apple.Terminal": [">", "#2c2d30"],
  "com.tinyspeck.slackmacgap": ["S", "#4a154b"],
  "us.zoom.xos": ["Z", "#2d8cff"],
};

const isUnsure = (w: { conf: number }) => w.conf < 0.8;

let BACKFILL_T0 = Date.now();
/** Preview days older than three days count as imported history. */
const isEst = (date: string) => date < localDate(new Date(Date.now() - 3 * 24 * HOUR));

function buildDay(date: string): DayView {
  const start = dateStart(date);
  const end = start + 24 * HOUR;
  const now = Date.now();
  const isToday = localDate(new Date()) === date;
  const cut = Math.min(end, Math.max(start, now));
  const clip = <T extends { start: number; end: number }>(x: T): T | null => (x.start >= cut ? null : { ...x, end: Math.min(x.end, cut) });
  const ws = windowsOf(date).map(clip).filter((x): x is NonNullable<typeof x> => !!x);
  const evs = eventsOf(date).map(clip).filter((x): x is NonNullable<typeof x> => !!x);

  // Minute grid: sleep > your blocks > Mac > phone > untracked.
  const n = Math.round((cut - start) / MIN);
  const grid: string[] = new Array(n).fill("untracked");
  const rank: number[] = new Array(n).fill(99);
  const paint = (a: number, b: number, cat: string, r: number) => {
    for (let i = Math.max(0, Math.floor((a - start) / MIN)); i < Math.min(n, Math.ceil((b - start) / MIN)); i++)
      if (r < rank[i]) {
        rank[i] = r;
        grid[i] = cat;
      }
  };
  evs.filter((e) => e.lane === "body" && e.cat === "sleep").forEach((e) => paint(e.start, e.end, "sleep", 0));
  state.added.filter((x) => x.start < cut && x.end > start).forEach((x) => paint(x.start, Math.min(x.end, cut), x.cat, 1));
  ws.forEach((w) => paint(w.start, w.end, w.cat, 2));
  evs.filter((e) => e.lane === "iphone").forEach((e) => paint(e.start, e.end, e.cat, 3));

  const ribbon: Segment[] = [];
  let s0 = 0;
  for (let i = 1; i <= n; i++)
    if (i === n || grid[i] !== grid[s0]) {
      const cat = grid[s0];
      const estimated = (isEst(date) && (cat === "work" || cat === "play")) || cat === "sleep" && evs.some((e) => e.est && e.start <= start + s0 * MIN && e.end >= start + i * MIN);
      ribbon.push({ start: start + s0 * MIN, end: start + i * MIN, category: cat, label: BUILTIN.find((c) => c.id === cat)?.name ?? cat, estimated });
      s0 = i;
    }

  const totals: DTotal[] = [];
  for (const c of state.cats.filter((c) => c.kind === "exclusive")) {
    const ms = grid.filter((g) => g === c.id).length * MIN;
    if (ms || ["work", "play", "sleep", "untracked"].includes(c.id)) totals.push({ key: c.id, name: c.name, ms, color: c.color, overlay: false });
  }
  for (const k of ["move", "people"]) {
    const set = new Set<number>();
    evs.filter((e) => e.cat === k && e.lane !== "places").forEach((e) => {
      for (let m = e.start; m < e.end; m += MIN) set.add(m);
    });
    const c = BUILTIN.find((x) => x.id === k)!;
    totals.push({ key: k, name: c.name, ms: set.size * MIN, color: c.color, overlay: true });
  }

  const byProject = new Map<string, number>();
  ws.filter((w) => w.cat === "work").forEach((w) => byProject.set(w.project ?? "No project", (byProject.get(w.project ?? "No project") ?? 0) + w.end - w.start));
  const projects: DTotal[] = [...byProject].sort((a, b) => b[1] - a[1]).map(([name, ms]) => ({ key: name, name, ms, overlay: false }));

  const lanes: Lane[] = [
    { id: "mac", name: "Mac", segments: ws.map((w) => ({ start: w.start, end: w.end, category: w.cat, label: `${w.app} · ${w.title ?? w.domain ?? ""}`, estimated: isEst(date), detail: w.project })) },
    ...[
      ["iphone", "iPhone"],
      ["tv", "TV"],
      ["places", "Places"],
      ["body", "Body"],
      ["people", "People"],
    ].map(([id, name]) => ({
      id,
      name,
      segments: evs.filter((e) => e.lane === id).map((e) => ({ start: e.start, end: e.end, category: e.cat, label: e.label, estimated: e.est, detail: e.detail || null })),
    })),
  ];
  for (const x of state.added) if (x.start < cut && x.end > start) lanes[0].segments.push({ start: x.start, end: Math.min(x.end, cut), category: x.cat, label: "Added by you", detail: x.project });

  // Cards: groups of windows, as the merge would make them.
  const groups: { ids: number[]; kind: Card["kind"]; part: string }[] = [
    { ids: [1, 2, 3, 4, 5, 6], kind: "session", part: "morning" },
    { ids: [7, 8, 9, 10, 11, 12], kind: "session", part: "afternoon" },
    { ids: [13, 14], kind: "play_session", part: "night" },
  ];
  const cards: Card[] = [];
  let prevEnd: number | null = null;
  for (const g of groups) {
    const gw = ws.filter((w) => g.ids.includes(w.id));
    if (!gw.length) continue;
    const cs = gw[0].start;
    const ce = gw[gw.length - 1].end;
    if (prevEnd != null && cs - prevEnd > 15 * MIN) {
      const off = cs - prevEnd > 2 * HOUR;
      cards.push({ kind: off ? "off" : "break", category: "away", project: null, start: prevEnd, end: cs, part: off ? "evening" : "afternoon", name: off ? "Off" : "Away", by_category: [], top: [], detours: [], window_ids: [], unsure_ms: 0, confidence: 1 });
    }
    const byCat = new Map<string, number>();
    gw.forEach((w) => byCat.set(w.cat, (byCat.get(w.cat) ?? 0) + w.end - w.start));
    const main = [...byCat].sort((a, b) => b[1] - a[1])[0][0];
    const projMs = new Map<string, number>();
    gw.filter((w) => w.project).forEach((w) => projMs.set(w.project!, (projMs.get(w.project!) ?? 0) + w.end - w.start));
    const project = [...projMs].sort((a, b) => b[1] - a[1])[0]?.[0] ?? null;
    const top = gw
      .filter((w) => w.cat === main)
      .map((w) => ({ label: `${w.app} · ${w.title ?? w.domain}`, app: w.app, bundle_id: w.bundle, category: w.cat, project: w.project, ms: w.end - w.start }))
      .sort((a, b) => b.ms - a.ms);
    const detours = gw.filter((w) => w.cat !== main).map((w) => ({ start: w.start, end: w.end, category: w.cat, label: w.domain === "youtube.com" ? "YouTube" : w.domain === "news.ycombinator.com" ? "Hacker News" : w.app }));
    const unsure = gw.filter(isUnsure).reduce((a, w) => a + w.end - w.start, 0);
    cards.push({
      kind: g.kind,
      category: main,
      project,
      projects: main === "work" ? [...projMs].sort((a, b) => b[1] - a[1]) : [],
      start: cs,
      end: ce,
      part: g.part,
      name: state.names.get(cs) ?? (g.part === "morning" ? "Auth and sync work on Myday" : `${g.part[0].toUpperCase()}${g.part.slice(1)} · ${g.kind === "play_session" ? top[0]?.label ?? "Play" : project ?? top[0]?.label ?? "Work"}`),
      name_source: state.names.has(cs) ? "user" : g.part === "morning" ? "ai" : "intent",
      by_category: [...byCat],
      top,
      detours,
      window_ids: gw.map((w) => w.id),
      unsure_ms: unsure,
      confidence: Math.min(...gw.map((w) => w.conf)),
      pending: gw.some((w) => (state.fixes.get(w.id)?.at ?? 0) > Date.now()),
    });
    prevEnd = ce;
  }

  const unsureWs = ws.filter(isUnsure);
  return {
    date,
    day: { start, end, length_ms: end - start, ribbon, lanes, totals, projects, cards, settling: isToday || now - end < 10 * HOUR, elapsed_ms: cut - start },
    categories: state.cats,
    projects: state.projects.map((p) => ({ ...p })),
    unsure_blocks: unsureWs.length,
    unsure_ms: unsureWs.reduce((a, w) => a + w.end - w.start, 0),
    is_today: isToday,
    ...chipData(isToday, now, cut),
    estimated_ms: isEst(date) ? ws.reduce((a, w) => a + w.end - w.start, 0) : 0,
  };
}

/**
 * The chips beside the date, in the state `?chips=` asks for: `fresh` (the default: everything
 * in the last few minutes), `phone-stale` (the iPhone last synced 3 hours ago), `no-tv`, and
 * `never` (a Mac that has not sorted yet). The sort itself is `preview.sortNow`.
 */
const chipMode = () => (typeof location === "undefined" ? "fresh" : (new URLSearchParams(location.search).get("chips") ?? "fresh"));

/**
 * `?bd=misc`: every breakdown is one project's day as a real one looked (Dec 8): one long thing
 * you sorted yourself and a dozen short ones the catch-all project collected, most of them a
 * title seen a few seconds at a time over many hours. For the Misc row and the rows' times.
 */
function miscPanel(start: number): Entry[] {
  const day = new Date(start);
  const at = (hms: string) => {
    const [h, m, s] = hms.split(":").map(Number);
    return new Date(day.getFullYear(), day.getMonth(), day.getDate(), h, m, s).getTime();
  };
  const catchAll = "Nothing named a project: the catch-all for work you do not track one by one";
  const profile = "Mixed account hints at it (Rule Chrome profile Sam (Personal))";
  const chrome = "com.google.Chrome";
  type Row = [app: string, bundle: string, domain: string | null, title: string | null, secs: number, first: string, last: string, times: number, source: Entry["source"], why: string];
  const rows: Row[] = [
    ["Google Keep", "com.google.Chrome.app.keep", null, null, 1991, "13:19:47", "17:15:24", 7, "edit", "You set this block"],
    ["Notion Calendar", "com.cron.electron", null, "Dec 6 to 12, 2026 · Notion Calendar", 133, "10:25:54", "18:46:08", 4, "catalog", `Notion Calendar is managing; ${catchAll}`],
    ["Google Chrome", chrome, "loom.com", "Requesty | The easiest way to collect video requests", 71, "21:48:54", "22:03:51", 5, "catalog", `Loom is making; ${profile}`],
    ["Google Chrome", chrome, "news.ycombinator.com", "Show HN: A context-aware time tracker | Hacker News", 58, "11:10:15", "11:11:13", 1, "rule", `news.ycombinator.com; ${profile}`],
    ["Loom", "com.loom.desktop", null, "Loom Recorder Settings", 50, "21:45:05", "22:01:20", 7, "catalog", `Loom is making; ${catchAll}`],
    ["Google Chrome", chrome, "news.ycombinator.com", "Hacker News", 28, "11:19:46", "15:31:36", 4, "rule", `news.ycombinator.com; ${profile}`],
    ["Finder", "com.apple.finder", null, null, 24, "10:19:21", "23:03:54", 7, "learned", "You fixed this same window before"],
    ["Google Chrome", chrome, "eu.posthog.com", "Settings - General • PostHog", 21, "23:12:35", "23:23:22", 4, "catalog", `PostHog is building; ${profile}`],
    ["Notion Calendar", "com.cron.electron", null, "Dec 7 to 13, 2026 · Notion Calendar", 11, "10:07:28", "22:55:49", 4, "catalog", `Notion Calendar is managing; ${catchAll}`],
    ["Loom", "com.loom.desktop", null, "Loom", 11, "21:44:57", "22:00:56", 5, "catalog", `Loom is making; ${catchAll}`],
    ["Google Chrome", chrome, "eu.posthog.com", "Log in • PostHog", 9, "17:51:50", "21:23:42", 2, "catalog", `PostHog is building; ${profile}`],
    ["UserNotificationCenter", "com.apple.UserNotificationCenter", null, null, 4, "21:47:54", "21:47:58", 1, "catalog", "Supporting app: takes the label of the work on both sides"],
    ["Google Chrome", chrome, "meet.google.com", "Meet - Sam // Lina", 3, "16:31:35", "16:31:38", 1, "catalog", `Google Meet call; ${catchAll}`],
    ["Notion Calendar", "com.cron.electron", null, "Sam // Lina · Notion Calendar", 2, "18:46:08", "18:46:10", 1, "catalog", `Notion Calendar is managing; ${catchAll}`],
    ["Framer", "com.framer.electron", null, null, 2, "18:30:23", "18:30:25", 1, "catalog", `Framer (app) is making; ${catchAll}`],
    ["Google Chrome", chrome, "github.com", "OAuth application authorized", 2, "21:23:45", "21:23:47", 1, "catalog", `GitHub is building; ${profile}`],
  ];
  let id = 900_000;
  return rows.map(([app, bundle, domain, title, secs, first, last, times, source, why]) => ({
    key: [bundle, title, domain].join("|"),
    label: title ? `${app} · ${title}` : app,
    app,
    bundle_id: bundle,
    domain,
    title,
    project_folder: null,
    account: domain ? "Sam (Personal)" : null,
    category: "work",
    project: "Personal",
    source,
    why,
    ms: secs * 1000,
    window_ids: Array.from({ length: times }, () => id++),
    first: at(first),
    last: at(last),
    times,
  }));
}
/** When the preview's day was last sorted: by `preview.sortNow`, else two minutes ago (never, with `?chips=never`). */
const lastSort = (now: number) => state.sortedAt ?? (chipMode() === "never" ? null : now - 2 * MIN);

function chipData(isToday: boolean, now: number, cut: number): Pick<DayView, "devices" | "sorted_until" | "sorted_at" | "sources" | "from_mac_at" | "phone_synced_at"> {
  const mode = chipMode();
  const phoneAt = now - (mode === "phone-stale" ? 3 * HOUR + 7 * MIN : 8 * MIN);
  const devices = [
    { id: "mac-1", kind: "mac", name: "MacBook Pro", last_seen: now },
    { id: "iphone-7f3a", kind: "iphone", name: "iPhone", last_seen: phoneAt },
  ];
  if (!isToday) return { devices, sorted_until: null, sorted_at: null, sources: [] };
  const sortedAt = lastSort(now);
  const sources: NonNullable<DayView["sources"]> = [
    ...(sortedAt != null ? [{ kind: "computer" as const, name: "MacBook Pro", at: sortedAt }] : []),
    { kind: "phone", name: "iPhone", at: phoneAt },
    { kind: "phone_apps", name: "iPhone app time", at: now - 54 * MIN },
    ...(mode === "no-tv" ? [] : [{ kind: "tv" as const, name: "Living room TV", at: now - 21 * MIN }]),
  ];
  return {
    devices,
    sorted_until: Math.min(cut, phoneAt),
    sorted_at: sortedAt,
    sources,
    // The iPhone shows the Mac's view of the day, and knows when it last got through itself.
    ...(PHONE ? { from_mac_at: now - 3 * MIN, phone_synced_at: phoneAt } : {}),
  };
}

function shotSvg(label: string) {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="320" height="200"><rect width="320" height="200" fill="#f3f3f1"/><rect width="320" height="26" fill="#e2e2df"/><circle cx="14" cy="13" r="4" fill="#c9c9c6"/><circle cx="28" cy="13" r="4" fill="#c9c9c6"/><circle cx="42" cy="13" r="4" fill="#c9c9c6"/><rect x="16" y="44" width="200" height="8" rx="4" fill="#d6d6d3"/><rect x="16" y="64" width="250" height="8" rx="4" fill="#d6d6d3"/><rect x="16" y="84" width="140" height="8" rx="4" fill="#d6d6d3"/><rect x="16" y="104" width="220" height="8" rx="4" fill="#d6d6d3"/><text x="300" y="188" font-family="monospace" font-size="13" fill="#8a8c90" text-anchor="end">${label}</text></svg>`;
  return `data:image/svg+xml;base64,${btoa(svg)}`;
}

const SHOT_LABEL = new Map<string, [string, string, string]>();

/** A synthetic "screenshot": a window with the app's color, its title and a few lines. No real capture. */
function fakeScreen(app: string, title: string, bundle: string, path: string) {
  const color = ICONS[bundle]?.[1] ?? "#6b6d70";
  const at = Number(path.match(/(\d{13})/)?.[1] ?? 0);
  const n = (at / 60000) % 7;
  const lines = Array.from({ length: 7 }, (_, i) => `<rect x="${200 + (i % 2) * 24}" y="${118 + i * 30}" width="${380 + ((i * 53 + n * 37) % 300)}" height="12" rx="6" fill="#d6d6d3"/>`).join("");
  const esc = (x: string) => x.replace(/[<>&"]/g, "");
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="800"><rect width="1280" height="800" fill="#f6f6f5"/><rect width="1280" height="44" fill="#e8e8e5"/><circle cx="22" cy="22" r="6" fill="#ff5f57"/><circle cx="42" cy="22" r="6" fill="#febc2e"/><circle cx="62" cy="22" r="6" fill="#28c840"/><text x="640" y="28" font-family="Helvetica, Arial" font-size="15" fill="#6b6d70" text-anchor="middle">${esc(app)} · ${esc(title)}</text><rect x="0" y="44" width="170" height="756" fill="${color}" opacity="0.14"/><rect x="24" y="80" width="110" height="10" rx="5" fill="${color}" opacity="0.5"/><rect x="24" y="110" width="90" height="10" rx="5" fill="${color}" opacity="0.35"/><text x="200" y="92" font-family="Helvetica, Arial" font-size="26" font-weight="600" fill="#1b1c1d">${esc(title)}</text>${lines}</svg>`;
  return `data:image/svg+xml;base64,${btoa(unescape(encodeURIComponent(svg)))}`;
}

function hm(ms: number) {
  const d = new Date(ms);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

/* ---------- exports ---------- */

export const preview = {
  day(date: string | null) {
    return buildDay(date ?? localDate(new Date()));
  },
  /** The stand-in for `phone_fetch`: a moment's wait, nothing new from the phone. */
  async phoneFetch(): Promise<void> {
    await new Promise<void>((r) => setTimeout(r, 900));
  },
  /** The stand-in for `settle_now`: sorts unless the last sort is newer than `ifOlderThanMs`. */
  async sortNow(ifOlderThanMs?: number): Promise<boolean> {
    const last = lastSort(Date.now());
    if (ifOlderThanMs != null && last != null && Date.now() - last <= ifOlderThanMs) return false;
    await new Promise<void>((r) => setTimeout(r, 900));
    state.sortedAt = Date.now();
    return true;
  },
  week(date: string | null): WeekDay[] {
    const d = new Date(dateStart(date ?? localDate(new Date())));
    const monday = new Date(d.getFullYear(), d.getMonth(), d.getDate() - ((d.getDay() + 6) % 7));
    return Array.from({ length: 7 }, (_, i) => {
      const day = new Date(monday.getFullYear(), monday.getMonth(), monday.getDate() + i);
      const ds = localDate(day);
      const weekday = day.toLocaleDateString("en-GB", { weekday: "short" });
      if (day.getTime() > Date.now()) return { date: ds, weekday, totals: [], projects: [], length_ms: 24 * HOUR, elapsed_ms: 0 };
      const v = buildDay(ds);
      return { date: ds, weekday, totals: v.day.totals, projects: v.day.projects, length_ms: v.day.length_ms, elapsed_ms: v.day.elapsed_ms, estimated_ms: v.estimated_ms ?? 0 };
    });
  },
  blockDetail(start: number, end: number): BlockDetail | Promise<BlockDetail> {
    const gate = panelGate();
    if (gate) return gate;
    const date = localDate(new Date(start));
    const ws = windowsOf(date).filter((w) => w.start < end && w.end > start);
    const windows: WindowDetail[] = ws.map((w) => ({
      window: { id: w.id, device_id: "mac-1", bundle_id: w.bundle, app_name: w.app, title: w.title, domain: w.domain, project: w.folder, account: w.account, start: w.start, end: w.end, utc_offset_min: 60, screen_text: w.ocr ?? null },
      label: { category: w.cat, project: w.project, confidence: w.conf, source: w.source, why: w.why, model: w.source === "ai" ? "qwen2.5-2b q4" : null },
      url: w.domain ? `https://${w.domain}/${w.domain === "github.com" ? "acme/api/pull/214" : ""}` : null,
      estimated: isEst(date),
      screen_text: w.ocr ?? null,
    }));
    const events: MdEvent[] = eventsOf(date)
      // Estimated sleep is the day's own reading of activity, not an event the Mac stores.
      .filter((e) => e.lane !== "places" && !e.est && e.start < end && e.end > start)
      .map((e, i) => ({ id: `ev-${i}`, device_id: e.lane === "tv" ? "tv-1" : "iphone-7f3a", ...eventShape(e), start: e.start, end: e.end, estimated: e.est }));
    const shots: string[] = [];
    if (ws.length) for (let x = Math.max(start, ws[0].start) + 5 * MIN; x < Math.min(end, ws[ws.length - 1].end) && shots.length < 6; x += 35 * MIN) shots.push(`/preview/screens/${hm(x).replace(":", "")}.jpg`);
    const longest = [...ws].sort((a, b) => b.end - b.start - (a.end - a.start))[0];
    const always = longest
      ? { when: longest.domain ? { domain: longest.domain } : { app: longest.bundle, project: longest.folder ?? undefined }, text: longest.domain ?? (longest.folder ? `${longest.app} in ${longest.folder.split("/").pop()}` : longest.app) }
      : null;
    const added = state.added.filter((x) => x.start < end && x.end > start).map((x) => ({ id: x.id, category: x.cat, start: x.start, end: x.end }));
    return { start, end, windows, events, screenshots: state.settings.get("screenshots") === "off" ? [] : shots, always, added, away: awayIn(ws, start, end) };
  },
  removeAdded(id: string) {
    state.added = state.added.filter((x) => x.id !== id);
  },
  fix(ids: number[], cat: string, project: string | null): string | null | Promise<string | null> {
    const q = panelParam();
    if (q === "failsave") return Promise.reject(new Error("the Mac did not answer"));
    if (q === "slow") return new Promise((r) => setTimeout(() => r(preview.fix(ids, cat, project) as string | null), 1500)).then((x) => x as string | null);
    // Breakdown ids are window id * 1000 + day of month; the fix applies to that window everywhere.
    ids = ids.map((id) => (id >= 1000 ? Math.floor(id / 1000) : id));
    const at = Date.now() + (PHONE ? 4000 : 0);
    ids.forEach((id) => state.fixes.set(id, { cat, project, at }));
    if (project && !state.projects.some((p) => p.name === project)) state.projects.push({ name: project, color: null, icon: null, logo: null, archived: false });
    return null;
  },
  addBlock(start: number, end: number, cat: string, project: string | null) {
    state.added.push({ id: `a${Date.now()}`, start, end, cat, project });
  },
  quickCheck(force: boolean): QuickCheckView {
    const date = localDate(new Date());
    const qs: Question[] = windowsOf(date)
      .filter((w) => isUnsure(w) && !state.skipped.has(`k${w.id}`) && w.start < Date.now())
      .map((w) => ({
        key: `k${w.id}`,
        window_ids: [w.id],
        start: w.start,
        end: w.end,
        label: `${w.app} · ${w.title}`,
        app: w.app,
        bundle_id: w.bundle,
        domain: w.domain,
        title: w.title,
        minutes: (w.end - w.start) / MIN,
        current: { category: w.cat, project: w.project },
        confidence: w.conf,
        why: w.why,
        options: w.domain === "reddit.com"
          ? [{ category: "play", project: null }, { category: "work", project: "Learning" }, { category: "other", project: null }]
          : [{ category: "work", project: "Fernhill" }, { category: "play", project: null }, { category: "work", project: "Learning" }, { category: "other", project: null }],
        score: (1 - w.conf) * ((w.end - w.start) / MIN),
      }));
    void force;
    // One of each rule card too (made up), so the preview shows every kind Quick check asks.
    const t0 = dateStart(date) + 10 * HOUR;
    const rq = (key: string, app: string, bundle: string, title: string, minutes: number, extra: Partial<Question>): Question => ({
      key, window_ids: [], start: t0, end: t0 + minutes * MIN, label: title, app, bundle_id: bundle, domain: null, title, minutes,
      current: { category: "work", project: null }, confidence: 0.5, why: "", options: [], score: 0, ...extra,
    });
    const rules = [
      rq("repo:/Users/you/code/acme-site", "Terminal", "com.apple.Terminal", "Repo acme-site is project ...", 48, { repo: "/Users/you/code/acme-site", why: "No project's name, rule or folder matches this repo." }),
      rq("account:notion.id|Acme Team", "Notion", "notion.id", "Acme Team", 27, { options: [{ category: "work", project: "Fernhill" }, { category: "work", project: "Acme" }, { category: "work", project: "Learning" }], why: "First time MyDay sees this workspace." }),
      rq("link2:Website refresh|/Users/you/code/acme-site", "Claude", "com.anthropic.claudefordesktop", "Website refresh", 37, { label: "Claude project 'Website refresh' is repo acme-site?", repo: "/Users/you/code/acme-site", current: { category: "work", project: "Acme" }, why: "This repo was used with this Claude project far more than any other" }),
    ].filter((q) => !state.skipped.has(q.key));
    qs.push(...rules);
    return { mode: "evening", questions: qs, always: Object.fromEntries(qs.map((q) => [q.key, q.domain ?? q.app])), date };
  },
  contributeDeck(n: number): ContribDeck {
    const today = localDate(new Date());
    const cards: ContribCard[] = [];
    for (let back = 0; back < 3; back++) {
      const date = localDate(new Date(dateStart(today) - back * 24 * HOUR + 12 * HOUR));
      const ws = windowsOf(date).filter((w) => w.start < Date.now());
      for (const w of ws) {
        const card_key = `k${w.id}:${date}`;
        if (state.contrib.has(card_key) || (w.end - w.start) / MIN < 2) continue;
        const near = ws.filter((o) => o.end > w.start - 30 * MIN && o.start < w.end + 30 * MIN);
        cards.push({
          card_key,
          date,
          start: w.start,
          end: w.end,
          minutes: (w.end - w.start) / MIN,
          app: w.app,
          bundle_id: w.bundle,
          domain: w.domain,
          account: w.account,
          title: w.title,
          window_ids: [w.id],
          matcher: { category: w.cat, project: w.project, confidence: w.conf, source: w.source, why: w.why },
          current: null,
          options: [{ category: "work", project: "Fernhill" }, { category: "play", project: null }, { category: "work", project: "Learning" }, { category: "other", project: null }],
          context: near.map((o) => ({ start: hm(o.start), minutes: (o.end - o.start) / MIN, app: o.app, title: o.title, label: o.project ? `${o.cat} · ${o.project}` : o.cat, here: o.id === w.id })),
        });
      }
    }
    return { round: 1, cards: cards.slice(0, n), remaining: Math.max(0, cards.length - n) };
  },
  contributeAnswer(key: string) {
    state.contrib.add(key);
  },
  exportData(name: string) {
    return `/Users/you/Downloads/${name} ${localDate(new Date())}`;
  },
  skip(key: string) {
    state.skipped.add(key);
  },
  setup(): SetupState {
    const g = (k: string) => state.settings.get(k);
    return {
      onboarded: g("onboarded") === "1",
      ai: g("ai") ?? "local",
      permissions: { ...state.perms },
      catalog_size: 412,
      migrated_from_uptime: true,
      device_id: "mac-1",
      self_built: new URLSearchParams(location.search).get("built") !== "0",
      support_asked: !!g("support_asked"),
      // The preview "pairs" an iPhone a few seconds after the pairing code is first shown.
      phone_paired: state.pairAt > 0 && Date.now() > state.pairAt,
      days_since_first_run: Number(new URLSearchParams(location.search).get("days") ?? 5),
      support_remind_at: g("support_remind_at") ? Number(g("support_remind_at")) : null,
    };
  },
  setSetting(k: string, v: string) {
    state.settings.set(k, v);
    if (staged) return;
    try {
      localStorage.setItem("myday-preview-settings", JSON.stringify(Object.fromEntries(state.settings)));
    } catch {
      /* private window */
    }
  },
  getSetting(k: string) {
    return state.settings.get(k) ?? null;
  },
  /** The notes being written (src/whatsnew/notes/next.json); `?whatsnew=1` shows the card again. */
  whatsNew() {
    if (new URLSearchParams(location.search).get("whatsnew") === "1") state.settings.delete("whats_new_seen");
    return { version: "next", pending: state.settings.get("whats_new_seen") !== "next" };
  },
  /** Like the Mac: Screen Recording, Accessibility and Full Disk Access. `?perms=1` shows the card again. */
  permissionCheck() {
    if (new URLSearchParams(location.search).get("perms") === "1") state.settings.delete("perms_snoozed_until");
    const missing: ("screen_recording" | "accessibility" | "full_disk_access")[] = [];
    if (state.settings.get("onboarded") === "1") {
      if (!state.perms.screen_recording) missing.push("screen_recording");
      if (!state.perms.accessibility) missing.push("accessibility");
      if (!state.perms.full_disk_access) missing.push("full_disk_access");
    }
    // ?perms=stale: Screen Recording and Accessibility switched on but not trusted (after an update).
    if (new URLSearchParams(location.search).get("perms") === "stale") {
      const both: typeof missing = ["screen_recording", "accessibility"];
      return { missing: both, stale: both, snoozed: false, state: { ...state.perms, screen_recording: false, accessibility: false } };
    }
    return { missing, stale: [], snoozed: Number(state.settings.get("perms_snoozed_until") ?? 0) > Date.now(), state: { ...state.perms } };
  },
  permissionSnooze(hours: number) {
    state.settings.set("perms_snoozed_until", String(Date.now() + hours * 3_600_000));
  },
  grant(kind: PermissionKind) {
    if (kind === "automation") state.perms.automation_asked = true;
    else state.perms[kind] = true;
    return true;
  },
  categories() {
    return [...state.cats];
  },
  addCategory(name: string, color: string, overlay: boolean) {
    const id = name.toLowerCase().replace(/[^a-z0-9]+/g, "-");
    state.cats.push({ id, name, color, kind: overlay ? "overlay" : "exclusive", builtin: false });
    return id;
  },
  removeCategory(id: string) {
    state.cats = state.cats.filter((c) => c.id !== id || c.builtin);
  },
  rules(): CategoryRuleView[] {
    return [...state.rules];
  },
  addRule(when: Conditions, category: string, project: string | null) {
    const id = `r${Date.now()}`;
    state.rules.unshift({ id, category, project, label: when.domain ?? when.app ?? "rule", when });
    return id;
  },
  classDefaults(): ClassDefault[] {
    const own = state.classDefaults;
    return CLASS_DEFAULTS.map((c) => ({ ...c, yours: own[c.id] ?? null }));
  },
  setClassDefault(cls: string, category: string | null) {
    if (category) state.classDefaults[cls] = category;
    else delete state.classDefaults[cls];
  },
  removeRule(id: string) {
    state.rules = state.rules.filter((r) => r.id !== id);
  },
  backfill(): BackfillStatus {
    // Simulates a run: 12 of 28 days at load, one more every 4 s, done at 28.
    const done = Math.min(28, 12 + Math.floor((Date.now() - BACKFILL_T0) / 4000));
    const dates = Array.from({ length: done }, (_, i) => localDate(new Date(Date.now() - (i + 1) * 24 * HOUR)));
    const fin = done >= 28;
    return {
      state: fin ? "done" : "running",
      installed_at: Date.now(),
      range_start: Date.now() - 28 * 24 * HOUR,
      range_end: Date.now(),
      days_total: 28,
      days_done: done,
      done_dates: dates,
      counts: { mac_focus: done * 40, chrome: done * 120, safari: 0, iphone: done * 30, git: done * 3, claude: done, calendar: done, windows_written: done * 160 },
      started_at: BACKFILL_T0,
      finished_at: fin ? Date.now() : null,
      error: null,
    };
  },
  backfillRerun() {
    BACKFILL_T0 = Date.now();
  },
  claudeApps(): ClaudeApps {
    return { desktop_installed: true, desktop_connected: state.settings.get("preview_claude") === "1", code_installed: true, code_connected: false };
  },
  claudeConnect(on: boolean): ClaudeApps {
    state.settings.set("preview_claude", on ? "1" : "0");
    return this.claudeApps();
  },
  phoneFreshness(): PhoneFreshness {
    const now = Date.now();
    const day = 86_400_000;
    return {
      phones: [{ id: "iphone-1", kind: "iphone", name: "iPhone", last_seen: now - 12 * MIN }],
      feeds: [
        { kind: "health.sleep", latest: now - 2 * day, week: 5 },
        { kind: "health.workout", latest: now - 3 * day, week: 2 },
        { kind: "health.steps", latest: now - 40 * MIN, week: 640 },
        { kind: "place.visit", latest: now - 20 * MIN, week: 31 },
      ],
    };
  },
  telemetry() {
    const yesterday = localDate(new Date(Date.now() - 86_400_000));
    const wrap = (event: string, props: Record<string, unknown>) => ({
      api_key: "phc_…",
      event,
      distinct_id: "3f9c0a7e51d24b88a1c6e0f4d29b7713",
      timestamp: new Date().toISOString().slice(0, 19) + "Z",
      properties: { app: "myday", app_version: "1.1.0", os: "macos", os_version: "15", arch: "aarch64", $lib: "myday", $process_person_profile: false, $geoip_disable: true, ...props },
    });
    return {
      crash: wrap("$exception", {
        $exception_list: [{ type: "panic", value: "called `Option::unwrap()` on a `None` value", mechanism: { handled: false, synthetic: false }, stacktrace: { type: "raw", frames: [{ filename: "src-tauri/src/myday.rs", lineno: 1207, in_app: true, platform: "custom", function: "" }] } }],
        $exception_level: "fatal",
        $exception_fingerprint: "panic:src-tauri/src/myday.rs:1207",
        source: "rust",
      }),
      usage: wrap("daily_summary", {
        day: yesterday,
        matcher: { engine: "v3", sure_pct: 78, unsure_pct: 17, cant_tell_pct: 5, corrected_pct: 12 },
        corrections: {
          total: 4,
          always_rule: 1,
          from: { fix: 1, quick_check: 3 },
          category: { play_to_work: 2, work_to_play: 1, same: 1 },
          project: { none_to_client: 1, client_to_other_client: 1, personal_to_client: 1 },
        },
        quick_check: { answered: 5, skipped: 1 },
        contribute_cards: 0,
        minutes_in_myday: 15,
        screens_opened: { popover: 9, day: 3, week: 1, rules: 1 },
        setup: { screenshots: true, icloud_sync: true, iphone_paired: true, batch_engine: true, has_client_projects: true },
        days_since_install: 5,
        switches: { apps: "100-999", tabs: "100-999" },
      }),
    };
  },
  mcp() {
    return { mcpServers: { myday: { command: "/Applications/MyDay.app/Contents/MacOS/myday", args: ["--mcp"] } } };
  },
  sync(): SyncStatus {
    return {
      fingerprint: "7F3A 19C2 8B04",
      icloud_available: true,
      icloud_on: state.settings.get("sync_icloud") === "1",
      lan_port: 52114,
      peers: ["iPhone"],
      last_sync: Date.now() - 4 * MIN,
      last_error: null,
      sent_files: 128,
      received_files: 96,
    };
  },
  syncNow() {},
  pairing(): Pairing {
    if (!state.pairAt) state.pairAt = Date.now() + 6000;
    // A stand-in pattern; the real QR comes from the Rust side.
    let cells = "";
    for (let y = 0; y < 25; y++)
      for (let x = 0; x < 25; x++) {
        const finder = (x < 7 && y < 7) || (x > 17 && y < 7) || (x < 7 && y > 17);
        const on = finder ? (x % 6 === 0 || y % 6 === 0 || (x % 6 > 1 && x % 6 < 5 && y % 6 > 1 && y % 6 < 5) || x === 24 || y === 24 || x === 18 || y === 18) : seeded(x * 31 + y * 7) > 0.5;
        if (on) cells += `<rect x="${x + 2}" y="${y + 2}" width="1" height="1"/>`;
      }
    return {
      qr_svg: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 29 29" width="220" height="220"><rect width="29" height="29" fill="#fff"/><g fill="#000">${cells}</g></svg>`,
      phrase: "orbit candle maple ripple ocean timber velvet harbor seven lantern quiet meadow",
      fingerprint: "7F3A 19C2 8B04",
    };
  },
  restore(phrase: string) {
    if (phrase.trim().split(/\s+/).length < 12) throw "A recovery phrase has 12 words.";
    return "7F3A 19C2 8B04";
  },
  storage(): Storage {
    return { screenshots_bytes: state.shots * 180_000, database_bytes: 38_400_000 };
  },
  flush() {
    const n = state.shots;
    state.shots = 0;
    return n;
  },
  screenshots(start: number, end: number): Shot[] {
    const out: Shot[] = [];
    for (let d = new Date(start); d.getTime() < end; d = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1)) {
      const date = localDate(d);
      for (const w of windowsOf(date)) {
        for (let at = w.start + 2 * MIN; at < w.end && at < Date.now(); at += 9 * MIN) {
          if (at < start || at >= end) continue;
          const path = `/preview/screens/${at}.jpg`;
          if (state.deletedShots.has(path)) continue;
          SHOT_LABEL.set(path, [w.app, w.title ?? w.domain ?? "", w.bundle]);
          out.push({ at, path, window_id: w.id * 1000 + d.getDate(), text: w.ocr ?? `${w.app} · ${w.title ?? ""}\n${w.domain ?? ""}` });
        }
      }
    }
    return out.sort((a, b) => a.at - b.at);
  },
  tvScan() {
    const q = new URLSearchParams(location.search);
    if (q.has("notv")) return [];
    return [{ id: "cast-0123456789ab", name: "Bedroom TV", model: "Smart TV", ip: "192.168.1.31", adb_port: true, current_app: null, added: false }];
  },
  tvPrompt() {
    const q = new URLSearchParams(location.search);
    return { show: q.has("tvask"), can_never: q.get("tvask") === "last" };
  },
  tv() {
    const now = Date.now();
    const q = new URLSearchParams(location.search);
    if (q.has("notv")) return { adb: null, tvs: [], at: now };
    return {
      adb: "/opt/homebrew/bin/adb",
      at: now,
      tvs: [{ id: "tv-1", name: "Living room TV", model: "Smart TV Pro", ip: "192.168.1.20", adb_port: true, current_app: "Plex", state: q.has("tvallow") ? "unauthorized" : "ok", last_pull: now - 95 * MIN, last_try: now - 95 * MIN, added: 6, error: null, history_from: now - 8 * 24 * 60 * MIN }],
    };
  },
  phoneData() {
    const q = new URLSearchParams(location.search);
    const now = Date.now();
    return { readable: !q.has("nofda"), latest: now - 47 * MIN, last_sync: now - 41 * MIN };
  },
  deleteShot(path: string) {
    state.deletedShots.add(path);
  },
  shot(path: string) {
    const meta = SHOT_LABEL.get(path);
    if (meta) return fakeScreen(meta[0], meta[1], meta[2], path);
    const m = path.match(/(\d\d)(\d\d)\.jpg$/);
    return shotSvg(m ? `${m[1]}:${m[2]}` : "");
  },
  phone(): PhoneState {
    return { ...state.phone, peers: [...state.phone.peers] };
  },
  /** No wearable by default (the "share yours with Health" note); `?wearables` shows two. */
  healthDevices(): Wearable[] {
    if (stagedWearables) return stagedWearables.map((w) => ({ ...w }));
    if (!new URLSearchParams(location.search).has("wearables")) return [];
    const h = 3_600_000;
    return [
      { brand: "Apple Watch", guide: null, kinds: ["sleep", "steps", "workout"], last: Date.now() - h / 6 },
      { brand: "Garmin", guide: "garmin", kinds: ["sleep", "steps"], last: Date.now() - 50 * h },
    ];
  },
  /** Nothing by default; `?late-sleep` shows the notice (`=low_power`, `=refresh_off`, `=refresh_restricted` for the other causes). */
  lateSleep(): LateSleep | null {
    const q = new URLSearchParams(location.search);
    if (!q.has("late-sleep") || state.settings.get("late_sleep_notice") === "off") return null;
    const cause = q.get("late-sleep");
    return { brand: "Garmin", guide: "garmin", app: "Connect", cause: cause === "low_power" || cause === "refresh_off" || cause === "refresh_restricted" ? cause : "wearable_app" };
  },
  phoneGrant(k: "health" | "location") {
    state.phone[k] = "granted";
  },
  phonePair() {
    state.phone.paired = true;
    state.phone.mac_name = "MacBook Pro";
    state.phone.fingerprint = "7F3A 19C2 8B04";
    state.phone.peers = ["MacBook Pro"];
    state.phone.last_sync = Date.now();
  },
  breakdown(start: number, end: number, f: BreakdownFilter): Entry[] | Promise<Entry[]> {
    const gate = panelGate();
    if (gate) return gate;
    if (typeof location !== "undefined" && new URLSearchParams(location.search).get("bd") === "misc") return miscPanel(start);
    const out = new Map<string, Entry>();
    for (let d = new Date(start); d.getTime() < end; d = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1)) {
      const date = localDate(d);
      for (const w of windowsOf(date)) {
        const a = Math.max(w.start, start);
        const b = Math.min(w.end, end, Date.now());
        if (b <= a) continue;
        if (f.category && w.cat !== f.category) continue;
        if (f.project && (w.project ?? "No project") !== f.project) continue;
        if (f.app && w.bundle !== f.app) continue;
        if (f.domain && w.domain !== f.domain) continue;
        if (state.excluded.has(w.bundle)) continue;
        const key = [w.bundle, w.title, w.domain, w.folder, w.account, w.cat, w.project].join("|");
        const e = out.get(key);
        if (e) {
          e.ms += b - a;
          e.window_ids.push(w.id * 1000 + d.getDate());
          e.first = Math.min(e.first, w.start);
          e.last = Math.max(e.last, w.end);
        } else
          out.set(key, {
            key,
            label: `${w.app} · ${w.title ?? w.domain ?? ""}`,
            app: w.app,
            bundle_id: w.bundle,
            domain: w.domain,
            title: w.title,
            project_folder: w.folder,
            account: w.account,
            category: w.cat,
            project: w.project,
            source: w.source,
            why: w.why,
            ms: b - a,
            window_ids: [w.id * 1000 + d.getDate()],
            first: w.start,
            last: w.end,
          });
      }
    }
    return [...out.values()].sort((x, y) => y.ms - x.ms);
  },
  rulesView(): RulesView {
    if (PHONE && !state.phone.paired) return {};
    const names: Record<string, string> = { "com.spotify.client": "Spotify" };
    for (const w of WINDOWS) names[w.bundle] = w.app;
    return {
      category_rules: [...state.rules],
      project_rules: [...state.projectRules],
      play_rules: [...state.playRules],
      default_project: state.defaultProject,
      excluded: [...state.excluded].map((b) => ({ bundle_id: b, name: names[b] ?? b })),
      projects: state.projects.map((p) => ({ ...p })),
    };
  },
  remoteOp(o: RemoteOp) {
    // The phone preview applies it a few seconds later, as the Mac would.
    const apply = () => {
      if (o.op === "category_rule_remove") state.rules = state.rules.filter((r) => r.id !== o.data.id);
      else if (o.op === "play_add") state.playRules.unshift({ id: Date.now(), label: o.data.label, ...o.data.when });
      else if (o.op === "play_remove") state.playRules = state.playRules.filter((r) => r.id !== o.data.id);
      else if (o.op === "project_rule_add") state.projectRules.unshift({ id: Date.now(), client_id: 0, client: o.data.project, label: o.data.label, ...o.data.when });
      else if (o.op === "project_rule_remove") state.projectRules = state.projectRules.filter((r) => r.id !== o.data.id);
      else if (o.op === "default_project") state.defaultProject = o.data.name;
      else if (o.op === "exclude") (o.data.excluded ? state.excluded.add(o.data.bundle_id) : state.excluded.delete(o.data.bundle_id));
      else if (o.op === "delete_time") state.deleted.push({ sel: o.data.selector, start: o.data.start, end: o.data.end });
      else if (o.op === "delete_windows") o.data.ids.forEach((id) => state.deletedWindows.add(id));
    };
    if (PHONE) window.setTimeout(apply, 3000);
    else apply();
  },
  deleteWindows(ids: number[]) {
    ids.forEach((id) => state.deletedWindows.add(id));
    return 0;
  },
  deleteTime(sel: Selector, range?: { start: number; end: number }) {
    state.deleted.push({ sel, start: range?.start, end: range?.end });
    return 0;
  },
  setExcluded(bundle: string, excluded: boolean) {
    if (excluded) state.excluded.add(bundle);
    else state.excluded.delete(bundle);
  },
  renameCard(start: number, name: string) {
    if (name.trim()) state.names.set(start, name.trim());
    else state.names.delete(start);
  },
  listProjects(): ProjectInfo[] {
    return state.projects.map((p) => ({ ...p }));
  },
  projectOp(o: ProjectOp) {
    const p = state.projects.find((x) => x.name === o.name);
    if (o.op === "add") {
      if (!o.name.trim() || p) throw "That project already exists.";
      state.projects.push({ name: o.name.trim(), color: o.color ?? null, icon: null, logo: null, archived: false });
    } else if (!p) throw "No such project.";
    else if (o.op === "rename" && o.newName) p.name = o.newName;
    else if (o.op === "color") p.color = o.color ?? null;
    else if (o.op === "archive") p.archived = !!o.archived;
    else if (o.op === "kind" && o.kind) p.kind = o.kind;
    else if (o.op === "delete") state.projects.splice(state.projects.indexOf(p), 1);
  },
  /** A made-up Mac's last four weeks. `window.__MYDAY_DISCOVER__` replaces it (screenshots from a real scan). */
  async discoverProjects(): Promise<Discovery> {
    await new Promise((r) => setTimeout(r, 1600));
    const real = (globalThis as { __MYDAY_DISCOVER__?: Discovery }).__MYDAY_DISCOVER__;
    if (real) return real;
    const chrome = "com.google.Chrome";
    return {
      candidates: [
        {
          id: "northwind",
          name: "Northwind",
          kind: "client",
          hours: 96.5,
          evidence: [
            { source: "chrome", label: "Chrome profile Northwind · northwind.io" },
            { source: "slack", label: "Slack workspace Northwind" },
            { source: "notion", label: "Notion workspace Northwind" },
            { source: "git", label: "checkout-api · 412 commits" },
            { source: "git", label: "design-system · 38 commits" },
          ],
          accounts: [{ app: chrome, account: "Northwind" }],
          folders: ["~/code/northwind/checkout-api"],
        },
        {
          id: "lumen-health",
          name: "Lumen Health",
          kind: "client",
          hours: 41,
          evidence: [
            { source: "chrome", label: "Chrome profile lumenhealth.com" },
            { source: "slack", label: "Slack workspace Lumen Health" },
            { source: "git", label: "lumen-web · 120 commits" },
          ],
          accounts: [{ app: chrome, account: "lumenhealth.com" }],
          folders: ["~/code/lumen-web"],
        },
        { id: "fieldwork", name: "Fieldwork", kind: "client", hours: 3.5, evidence: [{ source: "slack", label: "Slack workspace Fieldwork" }], accounts: [], folders: [] },
        { id: "myday", name: "myday", kind: "personal", hours: 22.5, evidence: [{ source: "git", label: "myday · 201 commits" }], accounts: [], folders: ["~/code/fernhill"] },
        { id: "blog", name: "blog", kind: "personal", hours: 6, evidence: [{ source: "git", label: "blog · 31 commits" }], accounts: [], folders: ["~/code/blog"] },
      ],
      questions: [
        {
          id: "claude-account-1", label: "Claude account 1", source: "claude", link: { app: "com.anthropic.claudefordesktop", account: "acct-1" }, guess: "personal", lift: 2.6, hours: 88,
          summary: "works in ~/code with the Personal profile open", first_at: Date.now() - 27 * 864e5, last_at: Date.now(),
          clues: [{ source: "folder", label: "~/code · 92 sessions" }, { source: "chrome", label: "Chrome profile Personal · open alongside 86%" }, { source: "git", label: "myday repo · active alongside 34%" }],
        },
        {
          id: "claude-account-2", label: "Claude account 2", source: "claude", link: { app: "com.anthropic.claudefordesktop", account: "acct-2" }, guess: "northwind", lift: 2.7, hours: 41,
          summary: "works in ~/code/northwind with the Northwind profile open", first_at: Date.now() - 20 * 864e5, last_at: Date.now() - 864e5,
          clues: [{ source: "folder", label: "~/code/northwind · 24 sessions" }, { source: "chrome", label: "Chrome profile Northwind · open alongside 71%" }, { source: "git", label: "checkout-api repo · active alongside 30%" }],
        },
        { id: "figma-account-1", label: "Figma account 1", source: "figma", link: null, guess: null, lift: null, hours: 0.2, summary: null, clues: [], first_at: null, last_at: null },
      ],
    };
  },
  applyProjects(c: ConfirmedProjects) {
    for (const p of c.projects) if (!state.projects.some((x) => x.name === p.name)) state.projects.push({ name: p.name, color: null, icon: null, logo: null, archived: false, kind: p.kind });
    return c.projects.length;
  },
  appIcons(ids: string[]) {
    // The preview has no real app bundles: the UI falls back to bundled brand logos.
    void ids;
    return {} as Record<string, string>;
  },

  phoneFolder() {
    state.phone.icloud_folder = "iCloud Drive/Myday";
  },
};
