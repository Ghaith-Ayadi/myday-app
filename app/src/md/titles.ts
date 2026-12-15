/** Window titles as people read them. Pure, so the side panel's model and the Quick check share it. */
import type { Entry } from "./api";
import { hostOf, siteNames } from "./sites.ts";

/** The title without a trailing site or app name: "Lina | Messenger" reads "Lina". */
export function cleanTitle(e: Pick<Entry, "title" | "domain" | "app">) {
  let t = (e.title ?? "").trim();
  const host = e.domain ? hostOf(e.domain) : "";
  if (!t) return host || e.app;
  const base = host.split(".").slice(-2, -1)[0] ?? "";
  const names = [e.app, host, base, ...(host ? siteNames(host) : []), "Google Search", "Google Docs", "Google Sheets", "Google Slides", "Google Drive", "Gmail", "Google Calendar"]
    .filter(Boolean)
    .map((x) => x.toLowerCase().replace(/[\s.]/g, ""));
  for (let i = 0; i < 2; i++) {
    const m = t.match(/^(.*\S)\s+(?:\||-|–|—|·|•|:)\s+([^|]{1,40})$/);
    if (!m) break;
    const tail = m[2].toLowerCase().replace(/[\s.]/g, "");
    if (!names.some((n) => n.length >= 2 && (tail === n || (n.length >= 4 && tail.includes(n)) || (tail.length >= 4 && n.includes(tail))))) break;
    t = m[1];
  }
  return t === host || t === `www.${host}` ? host : t;
}
