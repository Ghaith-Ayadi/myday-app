/**
 * The bridge to the Rust side. Outside Tauri (a plain browser tab, for previews) it answers with
 * generated data, so every screen can be designed with `npm run dev`.
 */
import { invoke } from "@tauri-apps/api/core";

export type Total = { key: string; name: string; ms: number; app?: string };

export type Summary = {
  start: number;
  end: number;
  total_ms: number;
  apps: Total[];
  sites: Total[];
  projects: Total[];
  accounts: Total[];
  titles: Total[];
  clients: Total[];
  play_ms: number;
  work_ms: number;
  play_buckets: number[];
  buckets: number[];
  session_count: number;
  first_at: number | null;
  last_at: number | null;
};

export type Status = {
  running: boolean;
  active: boolean;
  app_name: string | null;
  title: string | null;
  domain: string | null;
  project: string | null;
  account: string | null;
  idle_secs: number;
  locked: boolean;
  accessibility: boolean;
  last_error: string | null;
  db_path: string;
};

const previewRules: Rule[] = [
  { id: 1, client_id: 1, client: "Acme", label: "Folder ~/code/acme", project: "/Users/dev/code/acme" },
  { id: 2, client_id: 1, client: "Acme", label: "Slack workspace Acme", app: "com.tinyspeck.slackmacgap", account: "Acme" },
  { id: 3, client_id: 2, client: "Myday", label: "Folder ~/code/myday", project: "/Users/dev/code/myday" },
];

let previewDefault: number | null = null;
const previewPlay: PlayRule[] = [
  { id: 1, label: "instagram.com", domain: "instagram.com" },
  { id: 2, label: "youtube.com", domain: "youtube.com" },
];

const previewExcluded: Excluded[] = [{ bundle_id: "com.spotify.client", name: "Spotify" }];

const iconCache = new Map<string, Promise<string | null>>();

/** Which recorded time to delete; every field given must match. `title: ""` means untitled. */
export type Selector = { app?: string; domain?: string; project?: string; account?: string; title?: string };

export type Excluded = { bundle_id: string; name: string };

export type Conditions = { app?: string; domain?: string; account?: string; project?: string; title?: string };
export type Rule = Conditions & { id: number; client_id: number; client: string; label: string };
export type Client = { id: number; name: string; logo?: string | null; icon?: string | null; color?: string | null; kind?: "personal" | "client" };
export type PlayRule = Conditions & { id: number; label: string };
export type Mode = "work" | "play";

export type UpdateState = {
  version: string;
  /** "source": this copy was built from source and does not update itself. */
  phase: "idle" | "checking" | "up-to-date" | "available" | "downloading" | "restarting" | "error" | "source";
  available: string | null;
  checked_at: number | null;
  error: string | null;
};

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Listens to an event the app sends this window; the returned function stops listening. */
function onPopover<T>(event: string, fn: (payload: T) => void): () => void {
  if (!inTauri) return () => undefined;
  let stop: (() => void) | null = null;
  let done = false;
  void import("@tauri-apps/api/webviewWindow").then(({ getCurrentWebviewWindow }) =>
    getCurrentWebviewWindow()
      .listen<T>(event, (e) => fn(e.payload))
      .then((u) => (done ? u() : (stop = u))),
  );
  return () => {
    done = true;
    stop?.();
  };
}

let clientsCache: Promise<Client[]> | null = null;

export const api = {
  status: (): Promise<Status> => (inTauri ? invoke("get_status") : Promise.resolve(mock.status())),
  /**
   * Totals for a range from the same accounting as the Today tab and the Day window (Work, Play and
   * projects match their tiles); with `app` (a bundle id), only that app, plus its window titles.
   * `project` is a project name, `category` a category id; `clients` are projects by name.
   */
  summary: (start: number, end: number, buckets: number, app?: string, project?: string, category?: string): Promise<Summary> =>
    inTauri
      ? invoke("summary", { start, end, buckets, app: app ?? null, project: project ?? null, category: category ?? null })
      : Promise.resolve(mock.summary(start, end, buckets, app ?? (project !== undefined || category ? "filtered" : undefined))),
  listPlay: (): Promise<PlayRule[]> => (inTauri ? invoke("list_play") : Promise.resolve([...previewPlay])),
  addPlay: (when: Conditions, label: string): Promise<number> => {
    if (inTauri) return invoke("add_play", { when, label });
    previewPlay.push({ ...when, id: Date.now(), label });
    return Promise.resolve(0);
  },
  removePlay: (id: number) => (inTauri ? invoke("remove_play", { id }) : Promise.resolve()),
  listRules: async (): Promise<{ rules: Rule[]; clients: Client[]; default_client: number | null }> => {
    if (!inTauri)
      return {
        rules: previewRules,
      clients: [...new Set(previewRules.map((r) => r.client))].map((name, i) => ({ id: i + 1, name })),
        default_client: previewDefault,
      };
    return invoke("list_rules");
  },
  /** Logo (data URL), icon (an emoji or two letters) and color for a client; null clears. */
  setClientLook: (id: number, look: { logo: string | null; icon: string | null; color: string | null }) => {
    clientsCache = null;
    return inTauri ? invoke("set_client_look", { id, ...look }) : Promise.resolve();
  },
  /** Fetches Slack workspace icons for clients without a logo. */
  fillSlackLogos: (): Promise<void> => {
    clientsCache = null;
    return inTauri ? invoke<void>("fill_slack_logos").catch(() => undefined) : Promise.resolve();
  },
  /** Clients with how they look, cached until a look changes. */
  clients: (): Promise<Client[]> => {
    if (!clientsCache) clientsCache = api.listRules().then((v) => v.clients).catch(() => []);
    return clientsCache;
  },
  /** The client for time no rule matches; null leaves it Unassigned. */
  setDefaultClient: (id: number | null) => {
    if (!inTauri) {
      previewDefault = id;
      return Promise.resolve();
    }
    return invoke("set_default_client", { id });
  },
  addRule: (client: string, when: Conditions, label: string): Promise<number> => {
    if (inTauri) return invoke("add_rule", { client, when, label });
    previewRules.unshift({ ...when, id: Date.now(), client_id: 9, client, label });
    return Promise.resolve(0);
  },
  removeRule: (id: number) => (inTauri ? invoke("remove_rule", { id }) : Promise.resolve()),
  moveRule: (id: number, up: boolean) => (inTauri ? invoke("move_rule", { id, up }) : Promise.resolve()),
  /** Puts a rule at `to` in the checked order (0 is checked first). */
  placeRule: (id: number, to: number) => {
    if (inTauri) return invoke<void>("place_rule", { id, to });
    const i = previewRules.findIndex((r) => r.id === id);
    if (i >= 0) previewRules.splice(Math.min(to, previewRules.length - 1), 0, ...previewRules.splice(i, 1));
    return Promise.resolve();
  },
  requestAccessibility: (): Promise<boolean> => (inTauri ? invoke("request_accessibility") : Promise.resolve(false)),
  openPrivacySettings: (pane: "accessibility" | "automation") =>
    inTauri ? invoke("open_privacy_settings", { pane }) : Promise.resolve(),
  revealDatabase: () => (inTauri ? invoke("reveal_database") : Promise.resolve()),
  autostartEnabled: (): Promise<boolean> => (inTauri ? invoke("autostart_enabled") : Promise.resolve(true)),
  setAutostart: (enabled: boolean): Promise<boolean> =>
    inTauri ? invoke("set_autostart", { enabled }) : Promise.resolve(enabled),
  /** The app's icon as a data URL, or null (not installed, or in a browser preview). Cached. */
  appIcon: (bundleId: string): Promise<string | null> => {
    if (!inTauri) return Promise.resolve(null);
    let p = iconCache.get(bundleId);
    if (!p) {
      p = invoke<string | null>("app_icon", { bundleId }).catch(() => null);
      iconCache.set(bundleId, p);
    }
    return p;
  },
  updateState: (): Promise<UpdateState> =>
    inTauri
      ? invoke("update_state")
      : Promise.resolve({ version: "0.3.0", phase: "up-to-date", available: null, checked_at: Date.now() - 3_600_000, error: null }),
  checkForUpdates: () => (inTauri ? invoke("check_for_updates") : Promise.resolve()),
  /** "Update now": backs up, installs the newest version and restarts at once, whatever the auto-update switch says. */
  installUpdate: () => (inTauri ? invoke("install_update") : Promise.resolve()),
  /** Deletes the selected time in the range, or all time without one. Resolves to ms removed. */
  deleteTime: (selector: Selector, range?: { start: number; end: number }): Promise<number> =>
    inTauri
      ? invoke("delete_time", { selector, start: range?.start ?? null, end: range?.end ?? null })
      : Promise.resolve(0),
  excludedApps: (): Promise<Excluded[]> => (inTauri ? invoke("excluded_apps") : Promise.resolve([...previewExcluded])),
  setExcluded: (bundleId: string, name: string, excluded: boolean): Promise<Excluded[]> => {
    if (inTauri) return invoke("set_excluded", { bundleId, name, excluded });
    if (bundleId.startsWith("site:")) {
      const d = bundleId.slice(5).trim().toLowerCase().replace(/^[a-z]+:\/\//, "").replace(/^\*\./, "").replace(/^www\./, "").split("/")[0];
      if (!d.includes(".") || /\s/.test(d)) return Promise.reject(`"${bundleId.slice(5).trim()}" is not a website address. Try one like youtube.com.`);
      bundleId = `site:${d}`;
      name = d;
    }
    const i = previewExcluded.findIndex((e) => e.bundle_id === bundleId);
    if (excluded && i < 0) previewExcluded.push({ bundle_id: bundleId, name });
    if (!excluded && i >= 0) previewExcluded.splice(i, 1);
    return Promise.resolve([...previewExcluded]);
  },
  /** Which side of the card submenus open on; the app decides from where the icon sits. */
  submenuSide: (): Promise<"left" | "right"> =>
    inTauri ? invoke("submenu_side") : Promise.resolve(new URLSearchParams(location.search).get("side") === "left" ? "left" : "right"),
  /** Opens Settings; `project` lands on that project in the Projects pane. */
  openSettings: (project?: string) => {
    const hash = project ? `#settings/clients/${encodeURIComponent(project)}` : "#settings";
    return inTauri ? invoke("open_settings", { hash }) : ((location.hash = hash), location.reload(), Promise.resolve());
  },
  quit: () => (inTauri ? invoke("quit") : Promise.resolve()),
  /** Hides the popover; it is kept, warm, for the next click. */
  closePopover: () => (inTauri ? invoke("close_popover") : Promise.resolve()),
  /** Runs `fn` each time the popover is about to show (with whether submenus open to the right). Returns the unsubscribe. */
  onGlanceShown: (fn: (right: boolean) => void) => onPopover<boolean>("glance-shown", fn),
  /** Runs `fn` each time the popover hides. Returns the unsubscribe. */
  onGlanceHidden: (fn: () => void) => onPopover<null>("glance-hidden", () => fn()),
};

/* ---------- preview data ---------- */

const APPS: [string, string, number][] = [
  ["com.anthropic.claudefordesktop", "Claude", 0.3],
  ["com.google.Chrome", "Google Chrome", 0.22],
  ["com.tinyspeck.slackmacgap", "Slack", 0.14],
  ["com.figma.Desktop", "Figma", 0.12],
  ["com.mitchellh.ghostty", "Ghostty", 0.08],
  ["notion.id", "Notion", 0.06],
  ["com.apple.mail", "Mail", 0.05],
  ["com.spotify.client", "Spotify", 0.03],
];
const PROJECTS: [string, number][] = [
  ["/Users/dev/code/myday", 0.18],
  ["/Users/dev/code/acme", 0.12],
  ["/Users/dev/code/learning", 0.05],
];
const SITES: [string, number][] = [
  ["github.com", 0.4],
  ["claude.ai", 0.25],
  ["linear.app", 0.15],
  ["developer.apple.com", 0.1],
  ["news.ycombinator.com", 0.1],
];

function seeded(n: number) {
  const x = Math.sin(n) * 10000;
  return x - Math.floor(x);
}

const mock = {
  status(): Status {
    return {
      running: true,
      active: true,
      app_name: "Claude",
      title: "Code: Productivity monitoring app",
      domain: null,
      project: "/Users/dev/code/myday",
      account: "Personal",
      idle_secs: 1,
      locked: false,
      accessibility: new URLSearchParams(location.search).get("ax") !== "0",
      last_error: null,
      db_path: "~/Library/Application Support/Myday/myday.sqlite",
    };
  },
  summary(start: number, end: number, buckets: number, app?: string): Summary {
    const now = Date.now();
    const out = new Array(buckets).fill(0);
    const span = (end - start) / buckets;
    for (let i = 0; i < buckets; i++) {
      const bucketStart = start + i * span;
      if (bucketStart > now) continue;
      const r = seeded(Math.floor(bucketStart / 3_600_000) + i);
      if (buckets === 24) {
        const working = i >= 8 && i <= 19 && i !== 13;
        out[i] = working ? Math.round((0.45 + r * 0.5) * span) : i === 21 ? Math.round(r * 0.4 * span) : 0;
      } else {
        out[i] = Math.round((4 + r * 4.5) * 3_600_000 * (i >= 5 ? 0.25 : 1));
      }
      if (bucketStart + span > now) out[i] = Math.round(out[i] * ((now - bucketStart) / span));
    }
    if (app) for (let i = 0; i < out.length; i++) out[i] = Math.round(out[i] * 0.3);
    const total = out.reduce((a, b) => a + b, 0);
    const playBuckets = out.map((v, i) => (i === 21 || i === 13 ? v : Math.round(v * 0.08)));
    const playMs = playBuckets.reduce((a, b) => a + b, 0);
    const siteTotal = total * 0.22;
    const firstIdx = out.findIndex((v) => v > 0);
    return {
      start,
      end,
      total_ms: total,
      apps: APPS.map(([key, name, share]) => ({ key, name, ms: Math.round(total * share) })),
      projects: PROJECTS.map(([key, share]) => ({ key, name: key.split("/").pop()!, ms: Math.round(total * share) })),
      titles: app
        ? [
            { key: "a", name: "Code: Productivity monitoring app", ms: Math.round(total * 0.5) },
            { key: "b", name: "Code: Website-wide meta image update", ms: Math.round(total * 0.3) },
            { key: "c", name: "Chat", ms: Math.round(total * 0.2) },
          ]
        : [],
      play_ms: playMs,
      work_ms: total - playMs,
      play_buckets: playBuckets,
      clients: [
        { key: "1", name: "Acme", ms: Math.round(total * 0.46) },
        { key: "3", name: "Myday", ms: Math.round(total * 0.31) },
        { key: "2", name: "Learning", ms: Math.round(total * 0.09) },
        { key: "0", name: "Unassigned", ms: Math.round(total * 0.14) },
      ],
      accounts: [
        { key: "claude|personal", name: "Personal", app: "Claude", ms: Math.round(total * 0.2) },
        { key: "claude|acme", name: "Acme", app: "Claude", ms: Math.round(total * 0.1) },
        { key: "chrome|work", name: "Work", app: "Google Chrome", ms: Math.round(total * 0.14) },
        { key: "slack|acme", name: "Acme", app: "Slack", ms: Math.round(total * 0.09) },
      ],
      sites: SITES.map(([key, share]) => ({ key, name: key, ms: Math.round(siteTotal * share) })),
      buckets: out,
      session_count: Math.round(total / 240_000),
      first_at: firstIdx < 0 ? null : start + firstIdx * span + 12 * 60_000,
      last_at: total ? Math.min(now, end) : null,
    };
  },
};
