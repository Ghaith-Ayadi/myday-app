/**
 * The Myday command surface (src-tauri/src/lib.rs, "Myday" section). Outside Tauri every command
 * answers from the synthetic preview in ./preview, so `npm run dev` renders every screen.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { inTauri, type Conditions, type Selector } from "../api";
import { preview } from "./preview";
import type { LateSleep } from "./phone/lateSleep";

export type { LateSleep };

export type CategoryKind = "exclusive" | "overlay";
export type CategoryDef = { id: string; name: string; color: string; kind: CategoryKind; builtin: boolean };

export type Segment = {
  start: number;
  end: number;
  category: string;
  label: string;
  estimated?: boolean;
  detail?: string | null;
  /** An estimated night: the sources whose quiet it rests on ("mac", "iphone", "motion"). */
  estimate_from?: string[];
  /** An estimated night whose end may come too late: sources not in since `since`. */
  behind?: { device: string; since: number }[];
  /** A night: 1 one device, 2 several, 3 every device reported past the wake, 4 Apple Health. */
  level?: number;
  /** An estimated night: each device's last use before it and first use after it. */
  uses?: { device: string; last?: number | null; first?: number | null }[];
  /** An estimate over 10 hours: probably missing data from a device. */
  doubtful?: boolean;
};
export type Lane = { id: string; name: string; segments: Segment[] };
export type DTotal = { key: string; name: string; ms: number; color?: string | null; overlay?: boolean };
export type CardKind = "session" | "play_session" | "break" | "off" | "brief";
export type Detour = { start: number; end: number; category: string; label: string };
export type Top = { label: string; app: string; bundle_id: string; domain?: string | null; category: string; project: string | null; ms: number };
export type Card = {
  kind: CardKind;
  category: string;
  project: string | null;
  /** Work time per project in the card, longest first (older builds and the phone may omit it). */
  projects?: [string, number][];
  start: number;
  end: number;
  part: string;
  name: string;
  by_category: [string, number][];
  top: Top[];
  detours: Detour[];
  window_ids: number[];
  unsure_ms: number;
  confidence: number;
  /** A fix sent from the phone that the Mac has not relabeled yet. */
  pending?: boolean;
  /** Where the title came from: the merge (intent), the batch model (ai) or you (user). */
  name_source?: "intent" | "ai" | "user";
};
export type Day = {
  start: number;
  end: number;
  length_ms: number;
  ribbon: Segment[];
  lanes: Lane[];
  totals: DTotal[];
  projects: DTotal[];
  cards: Card[];
  settling: boolean;
  elapsed_ms: number;
  /** Every lane but the Mac's, its pieces grouped into conversations (gaps under 10 min). */
  when?: Conversation[];
  /** Apple Health steps per hour (hours with none are left out). */
  steps?: { start: number; end: number; count: number }[];
};
/** On-and-off pieces of one thing as one row: the span, and the time actually in it. */
export type Conversation = Segment & { lane: string; active_ms: number; bursts: [number, number][] };
export type ProjectInfo = { name: string; color: string | null; icon: string | null; logo: string | null; archived?: boolean; kind?: ProjectKind };
export type ProjectKind = "personal" | "client";
export type ProjectOp = { op: "add" | "rename" | "color" | "archive" | "kind" | "delete"; name: string; newName?: string | null; color?: string | null; archived?: boolean | null; kind?: ProjectKind | null };
/** "Your projects": suggestions from what was already on this Mac. */
export type AccountLink = { app: string; account: string };
export type Evidence = { source: "chrome" | "slack" | "notion" | "claude" | "git" | "figma" | "folder"; label: string };
export type ProjectCandidate = { id: string; name: string; kind: ProjectKind; evidence: Evidence[]; hours: number; accounts: AccountLink[]; folders: string[]; logo?: string | null; domain?: string | null };
export type AccountQuestion = {
  id: string;
  label: string;
  source: string;
  link: AccountLink | null;
  guess: string | null;
  lift: number | null;
  hours: number;
  /** The strongest clues: "works in ~/code/Altavia with the altavia.io profile open". */
  summary: string | null;
  clues: Evidence[];
  /** The two clues that lead the collapsed line. */
  headline?: Evidence[];
  first_at: number | null;
  last_at: number | null;
};
export type Discovery = { candidates: ProjectCandidate[]; questions: AccountQuestion[] };
export type ConfirmedProjects = {
  projects: { name: string; kind: ProjectKind; accounts: AccountLink[]; folders: string[] }[];
  answers: { link: AccountLink | null; project: string | null }[];
};
export type DeviceInfo = { id: string; kind: string; name: string; last_seen: number | null };
export type DaySource = { kind: "computer" | "phone" | "phone_apps" | "tv"; name: string; at: number };
export type DayView = {
  date: string;
  day: Day;
  categories: CategoryDef[];
  projects: ProjectInfo[];
  unsure_blocks: number;
  unsure_ms: number;
  is_today: boolean;
  devices: DeviceInfo[];
  /** Today, and a past day still settling: the time up to which every source has reported (the
   * iPhone's sync, its app time, a TV in use). Now when nothing is behind; null on a settled day. */
  sorted_until?: number | null;
  /** The sources behind `sorted_until`, each with how recent its data is. By name, from before `sources`. */
  settle?: { name: string; at: number }[];
  /** Today, and a past day still settling: when the Mac last fetched everything and sorted the
   * day. Null before the first sort; absent in a view from a Mac of before the chips. */
  sorted_at?: number | null;
  /** The devices the day is built from, by kind, each with when it last reported: the chips
   * beside the date. `phone_apps` (the iPhone's app time) is a note on the Phone chip. */
  sources?: DaySource[];
  /** On the iPhone: when a sync round of its own last reached the Mac. */
  phone_synced_at?: number | null;
  /** On the iPhone: when the Mac's view of this day arrived. */
  from_mac_at?: number | null;
  /** On the iPhone: why its last sync reached no Mac ("Can't reach your Mac at …"), if so. */
  mac_unreachable?: string | null;
  /** Milliseconds of this day that MyDay estimated from history (imported after install). */
  estimated_ms?: number;
};
export type WeekDay = { date: string; weekday: string; totals: DTotal[]; projects: DTotal[]; length_ms: number; elapsed_ms: number; estimated_ms?: number };

/** History backfill: the ~28 days before install, imported in the background (see src-tauri backfill). */
export type BackfillState = "waiting_fda" | "pending" | "running" | "done" | "error" | "offered";
export type BackfillStatus = {
  state: BackfillState;
  installed_at: number | null;
  range_start: number | null;
  range_end: number | null;
  days_total: number;
  days_done: number;
  /** YYYY-MM-DD, newest first as they finish. */
  done_dates: string[];
  counts: { mac_focus: number; chrome: number; safari: number; iphone: number; git: number; claude: number; calendar: number; windows_written: number };
  started_at: number | null;
  finished_at: number | null;
  error: string | null;
};
/** Rows of the same day around a contribute card; `here` marks the card's own. */
export type ContribCtx = { start: string; minutes: number; app: string; title: string | null; label: string; here: boolean };
export type ContribCard = {
  card_key: string;
  date: string;
  start: number;
  end: number;
  minutes: number;
  app: string;
  bundle_id: string;
  domain: string | null;
  account: string | null;
  title: string | null;
  window_ids: number[];
  /** What MyDay says without your edits. */
  matcher: Label;
  /** Your fix, when you already made one. */
  current: Label | null;
  options: Answer[];
  context: ContribCtx[];
};
export type ContribDeck = { round: number; cards: ContribCard[]; remaining: number };
export type Verdict = "right" | "wrong" | "cant_tell" | "people" | "skip";
export type ContribAnswer = { card: ContribCard; round: number; verdict: Verdict; category: string | null; project: string | null; note: string | null };


export type Source = "edit" | "rule" | "ai" | "learned" | "classifier" | "catalog" | "default";
export type Label = { category: string; project: string | null; confidence: number; source: Source; why: string; model?: string | null };
export type Window = {
  id: number;
  device_id: string;
  bundle_id: string;
  app_name: string;
  title: string | null;
  domain: string | null;
  project: string | null;
  account: string | null;
  start: number;
  end: number;
  utc_offset_min: number;
  screen_text?: string | null;
};
export type MdEvent = {
  id: string;
  device_id: string;
  kind: string;
  start: number;
  end: number;
  value?: number | null;
  label?: string | null;
  source?: string | null;
  estimated?: boolean;
};
export type WindowDetail = { window: Window; label: Label; url: string | null; screen_text: string | null; /** Imported from history before MyDay was installed. */ estimated?: boolean };
export type AlwaysRule = { when: Conditions; text: string };
export type BlockDetail = { start: number; end: number; windows: WindowDetail[]; events: MdEvent[]; screenshots: string[]; always: AlwaysRule | null; added?: { id: string; category: string; start: number; end: number }[]; /** What the Mac saw while nobody was at it (locked, sleep, idle), cut to the block. */ away?: { kind: string; start: number; end: number }[] };

export type When = { app?: string | null; domain?: string | null; account?: string | null; project?: string | null; title?: string | null };
export type ProjectRule = When & { id: number; client_id: number; client: string; label: string };
export type PlayRuleV = When & { id: number; label: string };
/** The Mac's rules and exclusions; on the phone, the Mac's last shared copy ({} before the first sync). */
export type RulesView = {
  category_rules?: CategoryRuleView[];
  project_rules?: ProjectRule[];
  play_rules?: PlayRuleV[];
  default_project?: string | null;
  excluded?: { bundle_id: string; name: string }[];
  projects?: ProjectInfo[];
};
export type RemoteOp =
  | { op: "category_rule_remove"; data: { id: string } }
  | { op: "play_add"; data: { when: When; label: string } }
  | { op: "play_remove"; data: { id: number } }
  | { op: "project_rule_add"; data: { project: string; when: When; label: string } }
  | { op: "project_rule_remove"; data: { id: number } }
  | { op: "default_project"; data: { name: string | null } }
  | { op: "exclude"; data: { bundle_id: string; name: string; excluded: boolean } }
  | { op: "delete_time"; data: { selector: Selector; start?: number; end?: number } }
  | { op: "delete_windows"; data: { ids: number[]; start?: number; end?: number } };

/** The iPhone app records the Mac reads from Screen Time (Mac only). */
export type PhoneData = { readable: boolean; latest: number | null; last_sync: number | null };

/** An Android TV on the network and its last usage pull (Mac only). */
export type TvStatus = {
  id: string;
  name: string;
  model: string | null;
  ip: string;
  adb_port: boolean;
  current_app: string | null;
  /** ok, unauthorized (Allow on the TV), no_adb_port (debugging off), no_adb, offline, error */
  state: string;
  last_pull: number | null;
  last_try: number | null;
  added: number | null;
  error: string | null;
  history_from: number | null;
};
export type TvReport = { adb: string | null; tvs: TvStatus[]; at: number };
/** A TV found on this network by "Add a TV", and whether it is already added. */
export type TvFound = { id: string; name: string; model: string | null; ip: string; adb_port: boolean; current_app: string | null; added: boolean };
/** Whether to ask "Do you have an Android TV?" now, and whether this ask offers "Never ask again". */
export type TvPrompt = { show: boolean; can_never: boolean };

/** A Lite screenshot kept on this Mac (3 days, never synced). */
export type Shot = { at: number; path: string; window_id: number | null; text: string | null };

/** One row of a breakdown: every window with the same identity and label over the range. */
export type Entry = {
  key: string;
  label: string;
  app: string;
  bundle_id: string;
  domain: string | null;
  title: string | null;
  project_folder: string | null;
  account: string | null;
  category: string;
  project: string | null;
  source: Source;
  why: string;
  ms: number;
  window_ids: number[];
  /** The earliest and the latest moment of the row. A row is often many short sightings merged, so these are not a span: see `times`. */
  first: number;
  last: number;
  /** How many separate sightings the row adds up (windows, or uses of an iPhone app). Absent or 0 from a Mac of before it: the windows are counted instead. */
  times?: number;
  /** window, or iphone | place | call | mic | calendar | workout | sleep | added | none (not relabelable). */
  kind?: string;
  /** On an iPhone row: the app's own id, so a rule can be made for it. */
  app_id?: string | null;
};
export type BreakdownFilter = { category?: string; project?: string; app?: string; domain?: string };

export type Answer = { category: string; project: string | null };
export type Question = {
  key: string;
  window_ids: number[];
  start: number;
  end: number;
  label: string;
  app: string;
  bundle_id: string;
  domain: string | null;
  title: string | null;
  minutes: number;
  current: Answer;
  confidence: number;
  why: string;
  options: Answer[];
  score: number;
  /** Set for a repo question (key "repo:<folder>": "repo X is project ...") and a link question (key "link2:<Claude project>|<repo>"). */
  repo?: string | null;
  /** The 30 minutes either side of a block question, for "show more". */
  context?: ContribCtx[];
};
/** What a block question's longest window names: whether "always" makes a narrow rule (a site, a folder, a Claude project), and its Claude desktop project. */
export type QuestionAbout = { narrow: boolean; claude_project?: string };
export type QuickCheckView = { mode: "morning" | "evening" | "none" | string; questions: Question[]; always: Record<string, string>; about?: Record<string, QuestionAbout>; date: string };

export type Permissions = {
  accessibility: boolean;
  screen_recording: boolean;
  automation_asked: boolean;
  full_disk_access: boolean;
  /** Browsers that said no to MyDay reading their address ("Chrome"): their sites never show up. */
  automation_denied?: string[];
};
export type SetupState = {
  onboarded: boolean;
  ai: string;
  permissions: Permissions;
  catalog_size: number;
  migrated_from_uptime: boolean;
  device_id: string;
  self_built: boolean;
  support_asked: boolean;
  phone_paired?: boolean;
  /** Days since Myday first ran on this Mac. */
  days_since_first_run: number;
  /** Unix ms before which the support ask stays hidden ("Remind me later"). */
  support_remind_at: number | null;
};
/** `when.project` is a work folder; `project` is the project the rule assigns. */
/** A group of apps and sites with its built-in default and yours (Settings > Rules). */
export type ClassDefault = { id: string; name: string; builtin: string | null; yours: string | null; examples: string[] };
export type CategoryRuleView = { id: string; category: string; project: string | null; label: string; when: { app?: string | null; domain?: string | null; account?: string | null; project?: string | null; title?: string | null } };
export type SyncStatus = {
  fingerprint: string;
  icloud_available: boolean;
  icloud_on: boolean;
  lan_port: number | null;
  peers: string[];
  last_sync: number | null;
  last_error: string | null;
  sent_files: number;
  received_files: number;
};
export type Pairing = { qr_svg: string; phrase: string; fingerprint: string };
export type Storage = { screenshots_bytes: number; database_bytes: number };
export type PermStatus = "unknown" | "granted" | "denied" | "unavailable";
export type PhoneState = {
  paired: boolean;
  mac_name: string | null;
  fingerprint: string | null;
  health: PermStatus;
  location: PermStatus;
  screen_time: "unavailable" | "granted" | "unknown";
  icloud_folder: string | null;
  last_sync: number | null;
  peers: string[];
  device_id: string;
};
/** A watch, ring or band seen writing to Apple Health (last 30 days). `guide` is its slug on trymyday.com/guides/. */
export type Wearable = { brand: string; guide: string | null; kinds: ("sleep" | "steps" | "workout")[]; last: number };
export type ClaudeApps = { desktop_installed: boolean; desktop_connected: boolean; code_installed: boolean; code_connected: boolean };
/** One call Claude made. A change that went through carries `undo`; `undone` once it was taken back. */
export type McpCall = { at: number; tool: string; what: string; ok: boolean; undo?: unknown; undone?: boolean };
export type PhoneFeed = { kind: "health.sleep" | "health.workout" | "health.steps" | "place.visit"; latest: number | null; week: number };
export type PhoneFreshness = { phones: DeviceInfo[]; feeds: PhoneFeed[] };
export type PermissionKind = "automation" | "screen_recording" | "accessibility" | "full_disk_access";
export type WhatsNewState = { version: string | null; pending: boolean };
/** What MyDay needs that macOS refuses right now (the popover's card, the red "Permissions" chip,
 *  Settings › Permissions), and each permission as macOS answers now.
 *  `stale`: of `missing`, those System Settings shows switched on, though macOS no longer trusts this copy. */
export type PermissionCheck = { missing: Exclude<PermissionKind, "automation">[]; stale?: Exclude<PermissionKind, "automation">[]; snoozed: boolean; state?: Permissions };

export type SettingKey =
  | "share_asked"
  | "share_remind_at"
  | "auto_update"
  | "rules_walk"
  | "update_check"
  | "screen_text_days"
  | "site_icons"
  | "site_icons_live"
  | "projects_step"
  | "claude_banner_dismissed"
  | "month_coach_seen"
  | "onboarded"
  | "phone_onboarding"
  | "ai"
  | "batch_engine"
  | "matcher"
  | "screenshots"
  | "sync_icloud"
  | "paused_until"
  | "support_asked"
  | "support_remind_at"
  | "onboarding_step"
  | "onboarding_perms"
  | "trial_started"
  | "automation_asked"
  | "merge_policy"
  | "quick_check_last"
  | "menubar_style"
  | "telemetry_crash"
  | "telemetry_usage"
  | "telemetry_last_sent"
  | "mcp_write"
  | "mcp_log"
  | "late_sleep_notice";

/**
 * In a browser (not the app), `?api=http://127.0.0.1:1432` routes commands to `myday --dev-api`,
 * which serves real data from a sandbox copy of the database; anything it does not serve falls
 * back to the preview data.
 */
const DEV_API = (() => {
  if (inTauri || typeof window === "undefined") return null;
  try {
    const q = new URLSearchParams(window.location.search).get("api");
    if (q) localStorage.setItem("mydayDevApi", q);
    return q || localStorage.getItem("mydayDevApi");
  } catch {
    return null;
  }
})();

/** The token `myday --dev-api` prints at start (`?token=`); the dev API answers nothing without it. */
const DEV_TOKEN = (() => {
  if (inTauri || typeof window === "undefined") return "";
  try {
    const q = new URLSearchParams(window.location.search).get("token");
    if (q) localStorage.setItem("mydayDevApiToken", q);
    return q || localStorage.getItem("mydayDevApiToken") || "";
  } catch {
    return "";
  }
})();

async function viaDevApi<T>(cmd: string, args: Record<string, unknown> | undefined, fallback: () => T | Promise<T>): Promise<T> {
  try {
    const r = await fetch(`${DEV_API}/invoke/${cmd}`, { method: "POST", headers: { "content-type": "application/json", "x-myday-token": DEV_TOKEN }, body: JSON.stringify(args ?? {}) });
    if (r.status === 404) return fallback();
    if (r.status === 403) throw new Error("The dev API refused this page: open it with the ?api=...&token=... address that `myday --dev-api` prints.");
    const body = await r.json();
    if (!r.ok) throw new Error(body?.error ?? r.statusText);
    return body as T;
  } catch (e) {
    if (e instanceof TypeError) return fallback();
    throw e;
  }
}

/**
 * The onboarding review page (#flows) and its frames answer every command from the preview, also
 * inside the app, so what they show never touches real settings, permissions or pairing.
 */
let sandboxed = false;
export function sandboxApi() {
  sandboxed = true;
}

/** A day view with every list present. The iPhone shows the Mac's saved view of a day, and an
 * older day there can come from a Mac that saved less (no projects, icons, lanes or cards): on
 * Dec 10 that page threw on `view.projects.find` and took the whole app down to a black screen. */
export function dayDefaults(v: DayView): DayView {
  const d = (v.day ?? {}) as Partial<Day>;
  return {
    ...v,
    categories: v.categories ?? [],
    projects: v.projects ?? [],
    devices: v.devices ?? [],
    unsure_blocks: v.unsure_blocks ?? 0,
    unsure_ms: v.unsure_ms ?? 0,
    day: {
      ...d,
      start: d.start ?? 0,
      end: d.end ?? 0,
      length_ms: d.length_ms ?? 0,
      elapsed_ms: d.elapsed_ms ?? 0,
      settling: d.settling ?? false,
      ribbon: d.ribbon ?? [],
      lanes: d.lanes ?? [],
      totals: d.totals ?? [],
      projects: d.projects ?? [],
      cards: d.cards ?? [],
    },
  };
}

function call<T>(cmd: string, args: Record<string, unknown> | undefined, fallback: () => T | Promise<T>): Promise<T> {
  if (sandboxed) return Promise.resolve().then(fallback);
  if (!inTauri && DEV_API) return viaDevApi(cmd, args, fallback);
  if (inTauri)
    return invoke<T>(cmd, args).catch((e) => {
      if (cmd !== "client_log") invoke("client_log", { level: "warn", message: `${cmd} failed: ${String(e)}` }).catch(() => undefined);
      throw e;
    });
  return Promise.resolve().then(fallback);
}

const iconCache: Record<string, string | null> = {};
const thumbCache = new Map<string, Promise<string | null>>();
const siteIconCache: Record<string, string | null> = {};

export const md = {
  day: (date?: string | null) => call<DayView>("day", { date: date ?? null }, () => preview.day(date ?? null)).then(dayDefaults),
  week: (date?: string | null) => call<WeekDay[]>("week", { date: date ?? null }, () => preview.week(date ?? null)),
  blockDetail: (start: number, end: number) => call<BlockDetail>("block_detail", { start, end }, () => preview.blockDetail(start, end)),
  /** A whole-day panel's events (iPhone, TV, calls): block_detail's events without its heavy parts. */
  panelEvents: (start: number, end: number) => call<MdEvent[]>("panel_events", { start, end }, async () => (await preview.blockDetail(start, end)).events),
  fixBlock: (a: { start: number; end: number; windowIds: number[]; category: string; project: string | null; always: boolean; span: boolean }) =>
    call<string | null>("fix_block", a, () => preview.fix(a.windowIds, a.category, a.project)),
  addBlock: (a: { start: number; end: number; category: string; project: string | null; note: string | null }) =>
    call<void>("add_block", a, () => preview.addBlock(a.start, a.end, a.category, a.project)),
  /** Renames a session; an empty name goes back to the automatic title. The phone sends it to the Mac. */
  renameCard: (start: number, end: number, name: string) => call<void>("rename_card", { start, end, name }, () => preview.renameCard(start, name)),
  removeOverride: (id: string) => call<void>("remove_override", { id }, () => preview.removeAdded(id)),
  quickCheck: (force = false) => call<QuickCheckView>("quick_check", { force }, () => preview.quickCheck(force)),
  quickCheckAnswer: (a: { windowIds: number[]; start: number; end: number; category: string; project: string | null; always: boolean }) =>
    call<string | null>("quick_check_answer", a, () => preview.fix(a.windowIds, a.category, a.project)),
  /** The answer to a repo question: the repo folder is this project (stored as a repo rule). */
  quickCheckRepo: (repo: string, project: string) => call<void>("quick_check_repo", { repo, project }, () => undefined),
  /** The answer to a link question: Claude project X is the repo at `repo`; an empty repo means "no". */
  quickCheckLink: (claudeProject: string, repo: string, notRepo?: string) => call<void>("quick_check_link", { claudeProject, repo, notRepo: notRepo ?? null }, () => undefined),
  quickCheckAccount: (bundleId: string, name: string, project: string | null) => call<void>("quick_check_account", { bundleId, name, project }, () => undefined),
  quickCheckSkip: (key: string, start: number) => call<void>("quick_check_skip", { key, start }, () => preview.skip(key)),
  /** A deck of cards from the last 21 days to sort, none answered before (Mac only). */
  contributeDeck: (n = 50) => call<ContribDeck>("contribute_deck", { n }, () => preview.contributeDeck(n)),
  /** Keeps the answer, and uses it as your own fix. */
  contributeAnswer: (a: ContribAnswer) =>
    call<void>(
      "contribute_answer",
      { cardKey: a.card.card_key, round: a.round, start: a.card.start, end: a.card.end, windowIds: a.card.window_ids, verdict: a.verdict, category: a.category, project: a.project, note: a.note, matcher: a.card.matcher },
      () => preview.contributeAnswer(a.card.card_key),
    ),
  /** Saves the last `days` days to one CSV in Downloads; returns its path (Mac only). */
  exportData: (days: number) => call<string>("export_data", { days }, () => preview.exportData("MyDay data")),
  /** Saves the answered cards to one CSV in Downloads; returns its path (Mac only). */
  contributeExport: (cardKeys: string[]) => call<string>("contribute_export", { cardKeys }, () => preview.exportData("MyDay cards")),
  openContribute: () => call<void>("open_contribute", undefined, () => {
    location.hash = "contribute";
  }),
  setupState: () => call<SetupState>("setup_state", undefined, () => preview.setup()),
  setSetting: (key: SettingKey, value: string) => call<void>("set_setting", { key, value }, () => preview.setSetting(key, value)),
  getSetting: (key: SettingKey) => call<string | null>("get_setting", { key }, () => preview.getSetting(key)),
  requestPermission: (kind: PermissionKind) => call<boolean>("request_permission", { kind }, () => preview.grant(kind)),
  /** The permissions MyDay needs that macOS does not grant now (after an update, or turned off). */
  permissionCheck: () => call<PermissionCheck>("permission_check", undefined, () => preview.permissionCheck()),
  /** "Later" on the missing permissions card: no card and no menu bar dot for `hours`. */
  permissionSnooze: (hours: number) => call<void>("permission_snooze", { hours }, () => preview.permissionSnooze(hours)),
  /** System Settings › Privacy & Security at one permission's list. */
  openPrivacyPane: (kind: Exclude<PermissionKind, "automation">) => call<void>("open_privacy_settings", { pane: kind }, () => undefined),
  listCategories: () => call<CategoryDef[]>("list_categories", undefined, () => preview.categories()),
  addCategory: (name: string, color: string, overlay: boolean) => call<string>("add_category", { name, color, overlay }, () => preview.addCategory(name, color, overlay)),
  removeCategory: (id: string) => call<void>("remove_category", { id }, () => preview.removeCategory(id)),
  listCategoryRules: () => call<CategoryRuleView[]>("list_category_rules", undefined, () => preview.rules()),
  /** The groups of apps and sites (social feeds, video, ...) with their default and yours. */
  listClassDefaults: () => call<ClassDefault[]>("list_class_defaults", undefined, () => preview.classDefaults()),
  /** Your default for one group; null puts the built-in one back. */
  setClassDefault: (cls: string, category: string | null) => call<void>("set_class_default", { class: cls, category }, () => preview.setClassDefault(cls, category)),
  /** Deletes recorded time matching the selector, in the range or all of it (Mac only). */
  deleteTime: (selector: Selector, range?: { start: number; end: number }) =>
    call<number>("delete_time", { selector, start: range?.start ?? null, end: range?.end ?? null }, () => preview.deleteTime(selector, range)),
  /** Deletes these windows' time inside the block, from block detail (Mac only; the phone sends a remoteOp). */
  deleteWindows: (ids: number[], range?: { start: number; end: number }) =>
    call<number>("delete_windows", { ids, start: range?.start ?? null, end: range?.end ?? null }, () => preview.deleteWindows(ids)),
  /** Never record this app again (Mac only). */
  setExcluded: (bundleId: string, name: string, excluded: boolean) =>
    call<unknown>("set_excluded", { bundleId, name, excluded }, () => preview.setExcluded(bundleId, excluded)),
  rulesView: () => call<RulesView>("rules_view", undefined, () => preview.rulesView()),
  /** A change for the Mac to apply (sent from the phone; applied at once on the Mac). */
  remoteOp: (o: RemoteOp) => call<void>("remote_op", { op: o.op, data: o.data }, () => preview.remoteOp(o)),
  breakdown: (start: number, end: number, f: BreakdownFilter = {}) =>
    call<Entry[]>("breakdown", { start, end, category: f.category ?? null, project: f.project ?? null, app: f.app ?? null, domain: f.domain ?? null }, () => preview.breakdown(start, end, f)),
  addCategoryRule: (when: Conditions, category: string, project: string | null) =>
    call<string>("add_category_rule", { when, category, project }, () => preview.addRule(when, category, project)),
  /** The system folder picker (Mac). Null when cancelled. */
  chooseFolder: () => call<string | null>("choose_folder", undefined, () => null),
  removeCategoryRule: (id: string) => call<void>("remove_category_rule", { id }, () => preview.removeRule(id)),
  backfillStatus: () => call<BackfillStatus>("backfill_status", undefined, () => preview.backfill()),
  /** Dev only: run the import again. The estimated rows are kept and replaced day by day. */
  backfillRerun: () => call<void>("backfill_rerun", undefined, () => preview.backfillRerun()),
  mcpConfig: () => call<unknown>("mcp_config", undefined, () => preview.mcp()),
  /** Takes back one change Claude made; answers with what was undone, in words. */
  mcpUndo: (at: number) => call<string>("mcp_undo", { at }, () => "Undone."),
  /** The exact telemetry payloads: an example crash report and yesterday's real daily summary. */
  /** A usage counter (screen opened); the app keeps it only while usage numbers are on. */
  /** A breadcrumb (iPhone only): kept on the phone, sent only inside a crash report. */
  telemetryCrumb: (text: string) => call<void>("telemetry_crumb", { text }, () => undefined),
  telemetryBump: (key: string, n = 1) => call<void>("telemetry_bump", { key, n }, () => undefined),
  telemetryPreview: () => call<{ crash: unknown; usage: unknown }>("telemetry_preview", undefined, () => preview.telemetry()),
  syncStatus: () => call<SyncStatus>("sync_status", undefined, () => preview.sync()),
  syncNow: () => call<void>("sync_now", undefined, () => preview.syncNow()),
  /** Changes whenever data from another device was applied. */
  syncVersion: () => call<number>("sync_version", undefined, () => 0),
  pairing: () => call<Pairing>("pairing", undefined, () => preview.pairing()),
  /** A QR code (SVG) for an https link, such as where to get MyDay for iPhone. */
  linkQr: (url: string) => call<string>("link_qr", { url }, () => '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="200" height="200"><rect width="10" height="10" fill="#e5e5e5"/><text x="5" y="5.6" font-size="1.4" text-anchor="middle" fill="#777">QR</text></svg>'),
  /** Restarts MyDay once (end of Setup's permissions); Setup opens again where it was. */
  restartApp: () => call<void>("restart_app", undefined, () => location.reload()),
  restorePhrase: (phrase: string) => call<string>("restore_phrase", { phrase }, () => preview.restore(phrase)),
  /** A new sync key (a device with the old one is lost); MyDay restarts and devices pair again. Returns the new fingerprint. */
  resetSyncKey: () => call<string>("reset_sync_key", undefined, () => "1a2b3c4d"),
  storage: () => call<Storage>("storage", undefined, () => preview.storage()),
  flushScreenshots: () => call<number>("flush_screenshots", undefined, () => preview.flush()),
  /** Opt-in cleanup: removes screenshots and read text that show a private browser window. */
  purgePrivateScreenshots: () => call<number>("purge_private_screenshots", undefined, () => 0),
  /**
   * Sorts the day again: reads the late sources now (iPhone app time, TVs, a sync round). A chip
   * clicked sorts always; opening the app passes `ifOlderThanMs` (10 minutes) and nothing runs
   * when the last sort is newer. Resolves with whether it sorted. (A Mac build from before the
   * chips answers nothing: read as sorted.)
   */
  settleNow: (ifOlderThanMs?: number) => call<boolean | null>("settle_now", { ifOlderThanMs: ifOlderThanMs ?? null }, () => preview.sortNow(ifOlderThanMs)).then((ran) => ran !== false),
  /**
   * The Phone chip clicked: fetches what the iPhone has handed over (its app time from macOS, a sync
   * round) without sorting the day. The Mac cannot wake the iPhone. A Mac build from before this
   * has no such command and fails: the chip then just reloads.
   */
  phoneFetch: () => call<void>("phone_fetch", undefined, () => preview.phoneFetch()),
  phoneData: () => call<PhoneData>("phone_data", undefined, () => preview.phoneData()),
  /** Android TVs as of the last pull (instant). */
  tvStatus: () => call<TvReport>("tv_status", undefined, () => preview.tv()),
  /** Looks for TVs and pulls the ones that are due, or all with force (a few seconds). */
  tvRefresh: (force: boolean) => call<TvReport>("tv_refresh", { force }, () => preview.tv()),
  /** Looks for Android TVs on this network, once: only when the person asks to add one. */
  tvScan: () => call<TvFound[]>("tv_scan", undefined, () => preview.tvScan()),
  tvAdd: (tv: TvFound) => call<TvReport>("tv_add", { tv: { id: tv.id, name: tv.name, model: tv.model, ip: tv.ip, adb_port: tv.adb_port, current_app: tv.current_app } }, () => preview.tv()),
  tvRemove: (id: string) => call<TvReport>("tv_remove", { id }, () => ({ adb: null, tvs: [], at: Date.now() })),
  tvPrompt: () => call<TvPrompt>("tv_prompt", undefined, () => preview.tvPrompt()),
  tvPromptAnswer: (answer: "yes" | "later" | "never") => call<void>("tv_prompt_answer", { answer }, () => undefined),
  /** Screenshots in a range, oldest first (Mac only). */
  screenshots: (start: number, end: number) => call<Shot[]>("screenshots", { start, end }, () => preview.screenshots(start, end)),
  /** A ~360 px thumbnail, made once and cached here too. */
  screenshotThumb: (path: string): Promise<string | null> => {
    let p = thumbCache.get(path);
    if (!p) {
      p = call<string | null>("screenshot_thumb", { path }, () => preview.shot(path)).catch(() => null);
      thumbCache.set(path, p);
    }
    return p;
  },
  deleteScreenshot: (path: string) =>
    call<void>("delete_screenshot", { path }, () => preview.deleteShot(path)).then(() => void thumbCache.delete(path)),
  screenshotData: (path: string) => call<string | null>("screenshot_data", { path }, () => preview.shot(path)),
  openDay: (date?: string | null) =>
    call<void>("open_day", { date: date ?? null }, () => {
      location.hash = date ? `day/${date}` : "day";
    }),
  /** Whether Claude (desktop app or Claude Code) is on this Mac, and whether MyDay is already in its MCP servers. */
  claudeStatus: () => call<{ installed: boolean; connected: boolean }>("claude_status", undefined, () => ({ installed: true, connected: false })),
  /** Settings › Claude: Claude Desktop and Claude Code on this Mac, and which have MyDay. */
  claudeApps: () => call<ClaudeApps>("claude_apps", undefined, () => preview.claudeApps()),
  /** Adds MyDay to Claude Desktop's settings, or takes it out. */
  claudeConnect: (on: boolean) => call<ClaudeApps>("claude_connect", { on }, () => preview.claudeConnect(on)),
  claudeCodeCommand: () => call<string>("claude_code_command", undefined, () => "claude mcp add --scope user myday -- /Applications/MyDay.app/Contents/MacOS/myday --mcp"),
  /** How fresh the iPhone's Health and places are on this Mac. */
  phoneFreshness: () => call<PhoneFreshness>("phone_freshness", undefined, () => preview.phoneFreshness()),
  /** Asks the iPhone to read the past week of Health again and send it. */
  askPhoneResend: () => call<void>("ask_phone_resend", undefined, () => undefined),
  /** The main window with a breakdown in its side panel (from a row of the menu bar's breakdown). */
  openBreakdown: (date: string, kind: "app" | "site" | "project" | "category", value: string, days = 1) =>
    call<void>("open_breakdown", { date, kind, value, days }, () => {
      location.hash = `day/${date}/${kind}/${encodeURIComponent(value)}${days > 1 ? `/${days}` : ""}`;
    }),
  /** The main window at one of its views: "month", "week", Settings ("settings", "settings/claude"),
   *  or "check": today with the Quick check deck open. */
  openDayView: (view: "privacy" | "month" | "week" | "sources" | "settings" | "check" | `settings/${string}`) =>
    call<void>("open_day_view", { view }, () => {
      location.hash = `day/view/${view}`;
    }),
  /** Settings at a pane or action: "find-projects" opens Projects with Find my projects. */
  openSettingsAt: (place: string) =>
    call<void>("open_settings", { hash: `#settings/${place}` }, () => {
      location.hash = `settings/${place}`;
    }),
  finishOnboarding: () =>
    call<void>("finish_onboarding", undefined, () => {
      preview.setSetting("onboarded", "1");
      location.hash = "day";
    }),
  openWelcome: () => call<void>("open_welcome", undefined, () => void (location.hash = "welcome")),
  /** The version whose What's new notes this build carries, and whether they are still unseen. */
  whatsNew: () => call<WhatsNewState>("whats_new", undefined, () => preview.whatsNew()),
  /** Dismissed: the card and the menu bar dot go away until the next version with notes. */
  whatsNewSeen: () => call<void>("whats_new_seen", undefined, () => preview.setSetting("whats_new_seen", "next")),
  /** The What's new window (counts as seen). */
  openWhatsNew: () =>
    call<void>("open_whats_new", undefined, () => {
      preview.setSetting("whats_new_seen", "next");
      location.hash = "whats-new";
    }),
  closeWhatsNew: () => call<void>("close_whats_new", undefined, () => history.back()),

  openLink: (url: string) =>
    call<boolean>("open_link", { url }, () => {
      window.open(url, "_blank", "noopener");
      return true;
    }),

  /* iPhone app (implemented in Rust/Swift for the phone build). */
  phoneState: () => call<PhoneState>("phone_state", undefined, () => preview.phone()),
  requestHealth: () => call<void>("request_health", undefined, () => preview.phoneGrant("health")),
  healthDevices: () => call<Wearable[]>("health_devices", undefined, () => preview.healthDevices()),
  /** On the iPhone: last night's sleep has not reached Apple Health by late morning, and why (null when all is well, or after "Don't show again"). */
  lateSleep: () => call<LateSleep | null>("late_sleep", undefined, () => preview.lateSleep()),
  requestLocation: () => call<void>("request_location", undefined, () => preview.phoneGrant("location")),
  scanPairing: () => call<string | null>("scan_pairing", undefined, () => "myday://pair?preview"),
  pair: (payload: string) => call<void>("pair", { payload }, () => preview.phonePair()),
  pairPhrase: (phrase: string) => call<void>("pair_phrase", { phrase }, () => preview.phonePair()),
  listProjects: () => call<ProjectInfo[]>("list_projects", undefined, () => preview.listProjects()),
  projectOp: (o: ProjectOp) =>
    call<void>("project_op", { op: o.op, name: o.name, newName: o.newName ?? null, color: o.color ?? null, archived: o.archived ?? null, kind: o.kind ?? null }, () => preview.projectOp(o)),
  discoverProjects: () => call<Discovery>("discover_projects", undefined, () => preview.discoverProjects()),
  applyProjects: (confirmed: ConfirmedProjects) => call<number>("apply_projects", { confirmed }, () => preview.applyProjects(confirmed)),
  /** Real favicons by domain (fetched once by the Mac; the phone gets the Mac's), cached here too. */
  siteIcons: async (domains: string[]): Promise<Record<string, string>> => {
    const want = [...new Set(domains.filter((d) => d && !(d in siteIconCache)))];
    if (want.length) {
      const got = await call<Record<string, string>>("site_icons", { domains: want }, () => ({})).catch(() => ({}) as Record<string, string>);
      for (const d of want) siteIconCache[d] = got[d] ?? null;
    }
    const out: Record<string, string> = {};
    for (const d of domains) if (siteIconCache[d]) out[d] = siteIconCache[d]!;
    return out;
  },
  /** App icons by bundle id as data URLs, cached in memory; missing ones are simply absent. */
  appIcons: async (bundleIds: string[]): Promise<Record<string, string>> => {
    const want = [...new Set(bundleIds.filter((b) => b && !(b in iconCache)))];
    if (want.length) {
      const got = await call<Record<string, string>>("app_icons", { bundleIds: want }, () => preview.appIcons(want)).catch(() => ({}) as Record<string, string>);
      for (const b of want) iconCache[b] = got[b] ?? null;
    }
    const out: Record<string, string> = {};
    for (const b of bundleIds) if (iconCache[b]) out[b] = iconCache[b]!;
    return out;
  },
  refreshPhone: () => call<void>("refresh_phone", undefined, () => undefined),
  pickIcloudFolder: () => call<void>("pick_icloud_folder", undefined, () => preview.phoneFolder()),
};

/** Live backfill progress. Outside the app (npm run dev) the preview is polled instead of an event. */
export function onBackfillProgress(cb: (s: BackfillStatus) => void): () => void {
  if (!inTauri) {
    let last = "";
    const id = window.setInterval(() => {
      const s = preview.backfill();
      const k = `${s.state}:${s.days_done}`;
      if (k !== last) {
        last = k;
        cb(s);
      }
    }, 2000);
    return () => window.clearInterval(id);
  }
  let un: (() => void) | null = null;
  let dead = false;
  listen<BackfillStatus>("backfill-progress", (e) => cb(e.payload))
    .then((f) => (dead ? f() : (un = f)))
    .catch(() => undefined);
  return () => {
    dead = true;
    un?.();
  };
}
