/** Hosts and the names sites give themselves. Pure (no React), so the grouping and its tests can use them. */

export function hostOf(domain: string) {
  return domain.trim().toLowerCase().replace(/^https?:\/\//, "").replace(/^www\./, "").split("/")[0];
}

/** Looks the host up, then each parent domain (mail.google.com, then google.com). */
export function lookup<T>(map: Record<string, T>, domain: string): T | undefined {
  const parts = hostOf(domain).split(".");
  for (let i = 0; i < parts.length - 1; i++) {
    const hit = map[parts.slice(i).join(".")];
    if (hit) return hit;
  }
  return undefined;
}

/** How sites name themselves at the end of page titles ("... | Hacker News", "... - YouTube"). */
const SITE_NAMES: Record<string, string[]> = {
  "news.ycombinator.com": ["Hacker News"],
  "youtube.com": ["YouTube"],
  "github.com": ["GitHub"],
  "messenger.com": ["Messenger"],
  "facebook.com": ["Facebook"],
  "reddit.com": ["Reddit"],
  "x.com": ["X", "Twitter"],
  "twitter.com": ["X", "Twitter"],
  "linkedin.com": ["LinkedIn"],
  "mail.google.com": ["Gmail"],
  "docs.google.com": ["Google Docs", "Google Sheets", "Google Slides"],
  "google.com": ["Google Search", "Google"],
  "notion.so": ["Notion"],
  "figma.com": ["Figma"],
  "slack.com": ["Slack"],
  "discord.com": ["Discord"],
  "stackoverflow.com": ["Stack Overflow"],
  "wikipedia.org": ["Wikipedia"],
  "medium.com": ["Medium"],
  "substack.com": ["Substack"],
  "netflix.com": ["Netflix"],
  "spotify.com": ["Spotify"],
  "chatgpt.com": ["ChatGPT"],
  "claude.ai": ["Claude"],
  "perplexity.ai": ["Perplexity"],
  "whatsapp.com": ["WhatsApp"],
  "instagram.com": ["Instagram"],
  "linear.app": ["Linear"],
  "vercel.com": ["Vercel"],
};

/** Names a site uses for itself in titles. */
export function siteNames(domain: string): string[] {
  return lookup(SITE_NAMES, domain) ?? [];
}

/** The site an app is named after ("Instagram" is instagram.com), for a phone or TV app's logo; null when none. */
export function domainOfName(name: string): string | null {
  const n = name.trim().toLowerCase();
  if (!n || n.length < 2) return null;
  for (const [d, names] of Object.entries(SITE_NAMES)) if (names.some((x) => x.toLowerCase() === n)) return d;
  return null;
}
