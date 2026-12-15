/** Turning raw identifiers (bundle ids, rule conditions, event kinds) into words a person would write. */
import { BUNDLE_LOGO } from "./logoData";

/** Bundle id to display name, learned from every window the UI has seen (app_name) plus a few known ones. */
const NAMES: Record<string, string> = {
  "com.tinyspeck.slackmacgap": "Slack",
  "com.anthropic.claudefordesktop": "Claude",
  "com.google.Chrome": "Google Chrome",
  "com.apple.Safari": "Safari",
  "com.apple.Terminal": "Terminal",
  "com.microsoft.VSCode": "VS Code",
  "com.todesktop.230313mzl4w4u92": "Cursor",
  "com.openai.chat": "ChatGPT",
  "net.whatsapp.WhatsApp": "WhatsApp",
  "com.burbn.instagram": "Instagram",
  "com.apple.mobilephone": "Phone",
  "com.apple.MobileSMS": "Messages",
  "com.google.Gmail": "Gmail",
  "com.tinyspeck.chatlyio": "Slack",
  "com.apple.dt.Xcode": "Xcode",
  "us.zoom.xos": "Zoom",
  "company.thebrowser.Browser": "Arc",
  "notion.id": "Notion",
  "com.figma.Desktop": "Figma",
  "com.spotify.client": "Spotify",
  "com.hnc.Discord": "Discord",
  "md.obsidian": "Obsidian",
  "ru.keepcoder.Telegram": "Telegram",
  "com.microsoft.teams2": "Microsoft Teams",
  "com.linear": "Linear",
  "com.github.GitHubClient": "GitHub Desktop",
};

/** Remember what the Mac calls these apps. */
export function learnNames(pairs: Iterable<[string, string]>) {
  for (const [b, n] of pairs) if (b && n && n !== b) NAMES[b] = n;
}

const BUNDLE_RE = /\b(?:com|net|org|us|ru|company)\.[A-Za-z0-9-]+(?:\.[A-Za-z0-9_-]+)*\b/g;

export function isBundle(s: string) {
  return new RegExp(`^${BUNDLE_RE.source}$`).test(s);
}

/** "com.tinyspeck.slackmacgap" reads "Slack". */
export function appName(bundle: string) {
  if (NAMES[bundle]) return NAMES[bundle];
  const logo = BUNDLE_LOGO[bundle];
  if (logo) return logo.replace(/-icon$/, "").split("-").map((w) => w[0].toUpperCase() + w.slice(1)).join(" ");
  const parts = bundle.split(".").filter((p) => !/^(com|net|org|io|app|mac|desktop|client|osx|macos)$/i.test(p));
  const last = (parts[parts.length - 1] ?? bundle).replace(/(mac|macgap|desktop|app)$/i, "") || parts[parts.length - 1] || bundle;
  return last[0].toUpperCase() + last.slice(1);
}

/** A rule as a person would say it: "app com.tinyspeck.slackmacgap, account Pinecrest" reads "Slack, Pinecrest account". */
export function humanRule(text: string) {
  const parts = text.split(/,\s+/).map((p) => {
    let m = p.match(/^app\s+(.+)$/);
    if (m) return appName(m[1].trim());
    m = p.match(/^account\s+(.+)$/);
    if (m) return `${m[1].trim()} account`;
    m = p.match(/^title has\s+"(.+)"$/);
    if (m) return `titles with "${m[1]}"`;
    return p.replace(BUNDLE_RE, (b) => appName(b));
  });
  return parts.join(", ");
}

/** A label's reason without raw identifiers. */
export function humanWhy(why: string) {
  // "qwen3.5-2b-q4_k_m" reads "Qwen 2B".
  return humanRule(why.replace(/\bqwen[\d.]*-(\d+(?:\.\d+)?)b[\w.-]*/gi, "Qwen $1B"));
}

/** Event kinds in words: "health.steps" reads "Steps". */
export function eventName(kind: string) {
  const whole: Record<string, string> = { call: "Call", "mic.in_use": "Microphone on", "place.visit": "Place" };
  if (whole[kind]) return whole[kind];
  const k = kind.replace(/^(health|phone|place|calendar)\./, "");
  const map: Record<string, string> = {
    steps: "Steps",
    sleep: "Sleep",
    sleep_asleep: "Sleep",
    sleep_in_bed: "In bed",
    workout: "Workout",
    walking: "Walking",
    running: "Running",
    cycling: "Cycling",
    flights: "Flights climbed",
    distance: "Distance",
    active_energy: "Active energy",
    mindful: "Mindfulness",
    visit: "Place",
    app: "iPhone",
    event: "Calendar",
  };
  return map[k] ?? (k.charAt(0).toUpperCase() + k.slice(1)).replace(/_/g, " ");
}
