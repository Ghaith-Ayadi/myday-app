/**
 * What's new: the notes for each release, bundled with the app so they show offline, right after an
 * update. One file per version in ./notes: `next.json` while a version is being made, renamed to
 * `<version>.json` by `npm run release` (scripts/release.sh), which also turns it into the GitHub
 * release notes. Images go in ./media and are named in the notes' `image`.
 *
 * Points are in order of how notable they are: the card's title is the first one or two `short`s
 * (as many as fit on one line), its text lists the next ones, and the window shows them all.
 */
const files = import.meta.glob<Notes>("./notes/*.json", { eager: true, import: "default" });
const media = import.meta.glob<string>("./media/*", { eager: true, import: "default", query: "?url" });

export type PointKind = "new" | "better" | "fixed";
/** What a point's button does: open Find my projects, start the 4-week history import, show how to
 *  connect Claude, or open What MyDay reads to allow the permissions MyDay is missing. */
export type CtaAction = "find-projects" | "backfill" | "connect-mcp" | "permissions";
export const CTA_ACTIONS: CtaAction[] = ["find-projects", "backfill", "connect-mcp", "permissions"];
/** `image` names a screenshot in ./media shown with the point; `imageUrl` is filled in by notesFor. */
export type Point = { kind: PointKind; short: string; title: string; body: string; image?: string; image_alt?: string; imageUrl?: string | null; cta?: { label: string; action: CtaAction } };
export type Notes = { image?: string; image_alt?: string; date?: string; points: Point[] };
export type Release = Notes & { version: string; label: string; imageUrl: string | null };
const pkgVersion = Object.values(import.meta.glob<string>("../../package.json", { eager: true, import: "version" }))[0] ?? "";

/** The notes for a version ("next" for the one being made), or null when it has none. */
export function notesFor(version: string): Release | null {
  const n = files[`./notes/${version}.json`];
  if (!n || !n.points?.length) return null;
  const imageUrl = n.image ? (media[`./media/${n.image}`] ?? null) : null;
  const points = n.points.map((p) => (p.image ? { ...p, imageUrl: media[`./media/${p.image}`] ?? null } : p));
  return { ...n, points, version, label: version === "next" ? nextVersion(pkgVersion) : version, imageUrl };
}

/** The notes still being written are shown as the next patch version (1.0.7 -> 1.0.8). */
function nextVersion(v: string) {
  const p = v.split(".").map(Number);
  return p.length === 3 && p.every((x) => Number.isFinite(x)) ? `${p[0]}.${p[1]}.${p[2] + 1}` : "next";
}

/** "Plus smarter AI chat titles, 629 more work apps and 4 more." for the points after the title. */
export function cardText(points: Point[], inTitle: number) {
  const rest = points.slice(inTitle).map((p) => lower(p.short));
  if (rest.length === 0) return "";
  const shown = rest.slice(0, 3);
  const more = rest.length - shown.length;
  const list = more > 0 ? [...shown, `${more} more`] : shown;
  return `Plus ${list.length === 1 ? list[0] : `${list.slice(0, -1).join(", ")} and ${list[list.length - 1]}`}.`;
}

/** The card's title for the first `n` points. */
export function cardTitle(points: Point[], n: number) {
  const s = points.slice(0, n).map((p, i) => (i === 0 ? p.short : lower(p.short)));
  return s.join(" and ");
}

/** Lower-cases the first letter unless the first word is an acronym or a number ("AI", "629"). */
function lower(s: string) {
  const w = s.split(" ")[0];
  if (w.length > 1 && w === w.toUpperCase()) return s;
  return s.charAt(0).toLowerCase() + s.slice(1);
}

export const RELEASES_URL = "https://github.com/Ghaith-Ayadi/myday-releases/releases";

/** Where the full changelog lives on the web. */
export const CHANGELOG_URL = "https://trymyday.com/changelog.html";

export type ChangelogEntry = { version: string; date: string | null; points: Point[] };
type OldReleases = { releases: { version: string; date: string; points: Point[] }[] };
const old = Object.values(import.meta.glob<OldReleases>("./changelog.json", { eager: true, import: "default" }))[0];

function cmpVersion(a: string, b: string) {
  const pa = a.split(".").map(Number);
  const pb = b.split(".").map(Number);
  for (let i = 0; i < 3; i++) if ((pa[i] ?? 0) !== (pb[i] ?? 0)) return (pa[i] ?? 0) - (pb[i] ?? 0);
  return 0;
}

/** Every released version up to the running one, newest first: notes files plus the releases from
 *  before notes existed (changelog.json). The notes still being written ("next") are left out. */
export function changelog(upTo: string = pkgVersion): ChangelogEntry[] {
  const byVersion = new Map<string, ChangelogEntry>();
  for (const r of old?.releases ?? []) byVersion.set(r.version, { version: r.version, date: r.date, points: r.points });
  for (const [path, n] of Object.entries(files)) {
    const v = path.match(/\/(\d+\.\d+\.\d+)\.json$/)?.[1];
    if (v && n.points?.length) byVersion.set(v, { version: v, date: n.date ?? null, points: n.points });
  }
  return [...byVersion.values()].filter((e) => !upTo || cmpVersion(e.version, upTo) <= 0).sort((a, b) => cmpVersion(b.version, a.version));
}
