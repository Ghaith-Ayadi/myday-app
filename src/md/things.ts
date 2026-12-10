/**
 * A breakdown regrouped the way you think about it: by device, then by the thing you used, where a
 * site and its app are one thing (amazon.fr in Chrome and the Amazon app are both "Amazon"), and
 * each thing has an intent (Shopping, Watching, Social...). Never invented: only names, hosts and
 * bundles already in the entries.
 */
import type { Entry } from "./api";
import { hostOf, siteNames } from "./sites.ts";

/** Things under this much time share one "Misc" row per device. */
export const MISC_UNDER = 10 * 60_000;

export type Device = { id: string; name: string };

const DEVICE: Record<string, Device> = {
  window: { id: "mac", name: "Mac" },
  iphone: { id: "iphone", name: "iPhone" },
  tv: { id: "tv", name: "TV" },
  call: { id: "calls", name: "Calls" },
  mic: { id: "calls", name: "Calls" },
  calendar: { id: "calendar", name: "Calendar" },
  place: { id: "places", name: "Places" },
  workout: { id: "workouts", name: "Workouts" },
  sleep: { id: "sleep", name: "Sleep" },
  added: { id: "added", name: "Added by you" },
  none: { id: "none", name: "Nothing recorded" },
};
export function deviceOf(e: Entry): Device {
  const k = e.kind ?? "window";
  return DEVICE[k] ?? { id: k, name: e.app };
}

/** Second-level labels under a country code: amazon.co.uk is "amazon". */
const SLD = new Set(["co", "com", "org", "net", "gov", "ac", "edu", "ne", "or"]);
/** Hosts whose subdomains are different products (Gmail, Docs, Maps): keyed by the full host. */
const MULTI = new Set(["google", "apple", "microsoft", "live", "office", "yahoo", "icloud", "zoho", "proton", "bing"]);

function siteBase(host: string) {
  const p = host.split(".");
  if (p.length >= 3 && SLD.has(p[p.length - 2]) && p[p.length - 1].length === 2) return p[p.length - 3];
  return p.length >= 2 ? p[p.length - 2] : p[0];
}

const norm = (s: string) =>
  s
    .toLowerCase()
    .replace(/\.app$/, "")
    .replace(/\b(for mac|for iphone|desktop|mobile|app)\b/g, "")
    .replace(/[^a-z0-9]/g, "");

/** App names that are a site under another name. */
const ALIAS: Record<string, string> = {
  twitter: "x",
  googlechrome: "chrome",
  youtubemusic: "youtubemusic",
  amazonshopping: "amazon",
  amazonprimevideo: "primevideo",
  primevideo: "primevideo",
  disney: "disneyplus",
  hbomax: "max",
  facebookmessenger: "messenger",
  gmail: "mail.google.com",
  googlemaps: "maps",
  googledocs: "docs.google.com",
  googlesheets: "docs.google.com",
  googleslides: "docs.google.com",
  chatgpt: "chatgpt",
  claude: "claude",
  zoomus: "zoom",
  zoomworkplace: "zoom",
  microsoftteams: "teams",
  whatsappmessenger: "whatsapp",
  visualstudiocode: "vscode",
  code: "vscode",
};

/** The thing an entry is time in: a site (by its name, not its country) or an app. */
export function thingKey(e: Entry): string {
  if (e.domain) {
    const host = hostOf(e.domain);
    if (host === "localhost" || /^[\d.:]+$/.test(host)) return "localhost";
    const base = siteBase(host);
    if (base === "chatgpt" || base === "openai") return "chatgpt";
    if (base === "ycombinator") return "hackernews";
    if (MULTI.has(base) && host.split(".").length > 2) return host;
    return ALIAS[base] ?? base;
  }
  const n = norm(e.kind === "window" || !e.kind ? e.app : e.label || e.app);
  return ALIAS[n] ?? n;
}

const PRETTY: Record<string, string> = {
  x: "X",
  hackernews: "Hacker News",
  chatgpt: "ChatGPT",
  primevideo: "Prime Video",
  disneyplus: "Disney+",
  localhost: "Localhost",
  vscode: "VS Code",
  "mail.google.com": "Gmail",
  "docs.google.com": "Google Docs",
  "meet.google.com": "Google Meet",
  "keep.google.com": "Google Keep",
  "calendar.google.com": "Google Calendar",
  "drive.google.com": "Google Drive",
};

/** A thing's name: the site's own name when known, else its app's name. */
export function thingName(key: string, es: Entry[]): string {
  if (PRETTY[key]) return PRETTY[key];
  const withDomain = es.find((e) => e.domain);
  if (withDomain) {
    const names = siteNames(withDomain.domain!);
    if (names[0] && !names[0].startsWith("Google Search")) return names[0];
    // An app of the same thing names it better than its host ("Amazon", not "amazon").
    const app = es.find((e) => !e.domain && ((e.kind ?? "window") !== "window" || norm(e.app) === key));
    if (app) return (app.kind ?? "window") === "window" ? app.app : app.label;
    const host = hostOf(withDomain.domain!);
    return MULTI.has(siteBase(host)) ? host : key.charAt(0).toUpperCase() + key.slice(1);
  }
  const e = es[0];
  return e.kind && e.kind !== "window" ? e.label || e.app : e.app;
}

export type Intent = { id: string; name: string };
const INTENTS: [Intent, string[]][] = [
  [{ id: "watching", name: "Watching" }, ["youtube", "netflix", "twitch", "primevideo", "disneyplus", "max", "hulu", "plex", "vlc", "iina", "infuse", "tv", "appletv", "crunchyroll", "molotov", "canalplus", "mycanal", "francetv", "arte", "dailymotion", "vimeo", "quicktimeplayer", "quicktimeplayerx", "stremio", "kodi", "youtubekids", "paramount", "mubi", "tf1", "m6", "pluto", "tubi"]],
  [{ id: "shopping", name: "Shopping" }, ["amazon", "temu", "aliexpress", "ebay", "etsy", "zalando", "ikea", "shein", "vinted", "leboncoin", "cdiscount", "fnac", "darty", "decathlon", "asos", "uniqlo", "hm", "zara", "walmart", "target", "bestbuy", "backmarket", "wish", "rakuten", "boulanger", "ldlc", "carrefour", "auchan", "leclerc", "ubereats", "deliveroo", "doordash", "instacart", "vinted", "lidl", "action", "manomano", "sephora", "nike", "adidas"]],
  [{ id: "social", name: "Social" }, ["instagram", "facebook", "tiktok", "x", "threads", "reddit", "linkedin", "snapchat", "pinterest", "tumblr", "bluesky", "bsky", "mastodon", "bereal", "9gag", "quora", "hackernews", "lemmy", "tinder", "bumble", "hinge", "happn", "feeld", "grindr"]],
  [{ id: "messaging", name: "Messaging" }, ["whatsapp", "messenger", "messages", "imessage", "telegram", "signal", "discord", "slack", "mail", "mail.google.com", "outlook", "spark", "superhuman", "viber", "wechat", "line", "mimestream", "airmail", "hey"]],
  [{ id: "calls", name: "Calls" }, ["zoom", "facetime", "teams", "meet.google.com", "webex", "phone", "around", "whereby"]],
  [{ id: "listening", name: "Listening" }, ["spotify", "music", "applemusic", "deezer", "soundcloud", "podcasts", "overcast", "pocketcasts", "audible", "tidal", "castbox", "youtubemusic", "radiofrance", "shazam"]],
  [{ id: "gaming", name: "Gaming" }, ["steam", "epicgames", "battlenet", "roblox", "minecraft", "chess", "lichess", "clashroyale", "clashofclans", "candycrush", "pokemongo", "brawlstars", "subwaysurfers", "fortnite", "gamecenter", "arcade"]],
  [{ id: "reading", name: "Reading" }, ["lemonde", "nytimes", "bbc", "theguardian", "medium", "substack", "wikipedia", "theverge", "lefigaro", "liberation", "books", "kindle", "applebooks", "pocket", "feedly", "reeder", "news", "20minutes", "francetvinfo", "franceinfo", "nyt", "economist", "ft", "bloomberg", "wired", "arstechnica", "techcrunch", "readwise", "lesechos", "mediapart"]],
  [{ id: "ai", name: "AI" }, ["claude", "chatgpt", "gemini", "grok", "perplexity", "mistral", "copilot"]],
  [{ id: "coding", name: "Coding" }, ["cursor", "vscode", "xcode", "terminal", "iterm", "iterm2", "ghostty", "warp", "zed", "github", "githubdesktop", "gitlab", "stackoverflow", "localhost", "androidstudio", "intellijidea", "pycharm", "webstorm", "sublimetext", "vercel", "cloudflare", "linear", "tower", "fork", "postman", "simulator", "docker"]],
  [{ id: "writing", name: "Writing" }, ["notion", "pages", "word", "microsoftword", "obsidian", "notes", "ulysses", "iawriter", "docs.google.com", "bear", "craft", "drafts"]],
  [{ id: "design", name: "Design" }, ["figma", "sketch", "photoshop", "adobephotoshop", "illustrator", "adobeillustrator", "canva", "framer", "affinitydesigner", "affinityphoto", "pixelmator", "pixelmatorpro", "dribbble", "behance", "lightroom"]],
  [{ id: "searching", name: "Searching" }, ["google", "www.google.com", "bing", "duckduckgo", "ecosia", "qwant", "kagi", "safari", "chrome", "arc", "firefox", "brave", "edge", "microsoftedge"]],
  [{ id: "travel", name: "Getting around" }, ["maps", "maps.google.com", "googlemaps", "waze", "citymapper", "uber", "bolt", "sncf", "sncfconnect", "booking", "airbnb", "trainline", "blablacar", "ratp", "bonjourratp", "lime", "flightradar24"]],
];
const BY_KEY = new Map<string, Intent>(INTENTS.flatMap(([i, ks]) => ks.map((k) => [k, i] as [string, Intent])));
const BY_KIND: Record<string, Intent> = {
  call: { id: "calls", name: "Calls" },
  mic: { id: "calls", name: "Calls" },
  calendar: { id: "meetings", name: "Meetings" },
  place: { id: "places", name: "Out and about" },
  workout: { id: "exercise", name: "Exercise" },
  sleep: { id: "sleep", name: "Sleep" },
};
const OTHER: Intent = { id: "other", name: "Other" };
const VIDEO = /\.(mp4|mkv|avi|mov|m4v)\b|1080p|2160p|720p|bluray|webrip|web-dl|x26[45]|hevc/i;

/** What you were doing in a thing: from its name and kind, or a video file in its titles. */
export function intentOf(key: string, es: Entry[]): Intent {
  const k = es[0]?.kind ?? "window";
  if (BY_KIND[k]) return BY_KIND[k];
  const hit = BY_KEY.get(key) ?? BY_KEY.get(key.replace(/^www\./, ""));
  if (hit) return hit;
  if (es.some((e) => e.title && VIDEO.test(e.title))) return INTENTS[0][0];
  return OTHER;
}

/** `parts`: only on a Misc row, the short things it holds, largest first (its `entries` are theirs, in that order). */
export type Thing = { key: string; name: string; ms: number; entries: Entry[]; intent: Intent; domain: string | null; bundle: string; via: string[]; parts?: Thing[] };
export type DeviceGroup = { device: Device; ms: number; things: Thing[]; misc: Thing | null };

/** The key of a Misc row (no thing's key starts with a NUL). */
export const MISC_KEY = "\u0000misc";

/**
 * Devices by time; inside, things grouped by intent (largest intent first), then one Misc row for
 * the short things no other thing shares an intent with. Misc keeps its things apart (`parts`),
 * so it opens into them and never into one list of windows from a dozen apps; a short thing alone
 * stays a row of its own.
 */
export function groupByDevice(entries: Entry[]): DeviceGroup[] {
  const devs = new Map<string, { device: Device; byThing: Map<string, Entry[]> }>();
  for (const e of entries) {
    const d = deviceOf(e);
    const g = devs.get(d.id) ?? { device: d, byThing: new Map() };
    const k = thingKey(e);
    g.byThing.set(k, [...(g.byThing.get(k) ?? []), e]);
    devs.set(d.id, g);
  }
  const out: DeviceGroup[] = [];
  for (const { device, byThing } of devs.values()) {
    // An app named like a site in the same device ("Amazon Shopping" next to amazon.fr) is that site.
    for (const [k, es] of [...byThing]) {
      if (es.some((e) => e.domain)) continue;
      const first = norm((es[0].kind && es[0].kind !== "window" ? es[0].label : es[0].app).split(/\s+/)[0] ?? "");
      if (first && first !== k && byThing.has(first) && byThing.get(first)!.some((e) => e.domain)) {
        byThing.set(first, [...byThing.get(first)!, ...es]);
        byThing.delete(k);
      }
    }
    const things: Thing[] = [...byThing].map(([key, es]) => {
      es.sort((a, b) => b.ms - a.ms);
      const hosts = new Map<string, number>();
      for (const e of es) if (e.domain) hosts.set(hostOf(e.domain), (hosts.get(hostOf(e.domain)) ?? 0) + e.ms);
      const domain = [...hosts].sort((a, b) => b[1] - a[1])[0]?.[0] ?? null;
      const via = [...new Set(es.filter((e) => (e.kind ?? "window") === "window").map((e) => (e.domain ? e.app : `${e.app} app`)))];
      return { key, name: thingName(key, es), ms: es.reduce((a, e) => a + e.ms, 0), entries: es, intent: intentOf(key, es), domain, bundle: es[0].bundle_id, via };
    });
    // Things of one intent sit together (Messenger, then WhatsApp), intents by their time.
    const intentMs = new Map<string, number>();
    for (const t of things) intentMs.set(t.intent.id, (intentMs.get(t.intent.id) ?? 0) + t.ms);
    const shared = (t: Thing) => t.intent.id !== OTHER.id && things.some((x) => x !== t && x.intent.id === t.intent.id);
    things.sort((a, b) => (a.intent.id === b.intent.id ? b.ms - a.ms : intentMs.get(b.intent.id)! - intentMs.get(a.intent.id)!));
    // Misc is for odds and ends: a short thing that shares its intent with another (a minute of
    // WhatsApp next to Messenger) stays with it, so Misc never mixes it into unrelated time.
    const short = (t: Thing) => t.ms < MISC_UNDER && !shared(t);
    const small = things.filter(short).sort((a, b) => b.ms - a.ms);
    // One short thing is a row like the others: a Misc row of one thing would only hide its name.
    const big = small.length > 1 ? things.filter((t) => !short(t)) : things;
    const misc: Thing | null =
      small.length > 1
        ? { key: MISC_KEY, name: "Misc", ms: small.reduce((a, t) => a + t.ms, 0), entries: small.flatMap((t) => t.entries), intent: OTHER, domain: null, bundle: "", via: small.map((t) => t.name), parts: small }
        : null;
    out.push({ device, ms: things.reduce((a, t) => a + t.ms, 0), things: big, misc });
  }
  return out.sort((a, b) => b.ms - a.ms);
}

/** Time per intent across every thing (Misc counted by its own things), largest first. */
export function intentTotals(entries: Entry[]): (Intent & { ms: number })[] {
  const m = new Map<string, Intent & { ms: number }>();
  for (const g of groupByDevice(entries))
    for (const t of [...g.things, ...(g.misc ? smallThings(g.misc) : [])]) {
      const x = m.get(t.intent.id) ?? { ...t.intent, ms: 0 };
      x.ms += t.ms;
      m.set(t.intent.id, x);
    }
  return [...m.values()].sort((a, b) => (a.id === "other" ? 1 : b.id === "other" ? -1 : b.ms - a.ms));
}

/** The things inside a Misc row, each with its own intent, largest first. */
export function smallThings(misc: Thing): Thing[] {
  return misc.parts ?? [];
}

/** Only the entries whose thing has this intent, decided per thing like the totals. */
export function entriesOfIntent(entries: Entry[], id: string): Entry[] {
  return groupByDevice(entries).flatMap((g) => [...g.things, ...(g.misc ? smallThings(g.misc) : [])].filter((t) => t.intent.id === id).flatMap((t) => t.entries));
}
