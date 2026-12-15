/**
 * Real logos only: app icons from the apps themselves, site favicons the Mac fetched once, and
 * where those are missing or too small, brand logos bundled from open sets (gilbarbara/logos, CC0;
 * simple-icons, CC0). Last resort is a neutral globe or app glyph, never a letter.
 */
import { useEffect, useState, type ReactNode } from "react";
import { siCursor, siGoogledocs, siImdb, siMax, siPlex, siSubstack, siTwitch, siWikipedia } from "simple-icons";
import { md } from "./api";
import { BUNDLE_LOGO, DOMAIN_LOGO, LOGOS } from "./logoData";
import { hostOf, lookup, siteNames } from "./sites.ts";

export { hostOf, siteNames };

type SimpleIcon = { path: string; hex: string; title: string };
/** Brands the logos set lacks, from simple-icons (one color). */
const SIMPLE: Record<string, SimpleIcon> = {
  "docs.google.com": siGoogledocs,
  "wikipedia.org": siWikipedia,
  "substack.com": siSubstack,
  "twitch.tv": siTwitch,
  "imdb.com": siImdb,
};

/** Hand-drawn marks for brands neither set carries: a colored tile and a small glyph. */
const CUSTOM: Record<string, { bg: string; body: ReactNode }> = {
  amazon: {
    bg: "#232f3e",
    body: (
      <>
        <text x="12" y="14.5" textAnchor="middle" fontSize="13" fontWeight="600" fill="#fff" fontFamily="system-ui, sans-serif">a</text>
        <path d="M5.5 17.2c4 2.4 9 2.4 13 0" fill="none" stroke="#ff9900" strokeWidth="1.7" strokeLinecap="round" />
      </>
    ),
  },
  prime: {
    bg: "#00a8e1",
    body: (
      <>
        <path d="M7 8.5v7M7 8.5h2.4a2 2 0 0 1 0 4H7" fill="none" stroke="#fff" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
        <path d="M13 8.5l4 3.5-4 3.5z" fill="#fff" />
      </>
    ),
  },
  disney: {
    bg: "#113ccf",
    body: <text x="12" y="16" textAnchor="middle" fontSize="11" fontWeight="600" fill="#fff" fontFamily="system-ui, sans-serif">D+</text>,
  },
};
const CUSTOM_DOMAIN: Record<string, string> = { "amazon.com": "amazon", "amazon.fr": "amazon", "amazon.co.uk": "amazon", "amazon.de": "amazon", "primevideo.com": "prime", "disneyplus.com": "disney" };

function CustomMark({ k, size, title }: { k: string; size: number; title?: string }) {
  const c = CUSTOM[k];
  return (
    <span className="m-logo-tile" style={{ width: size, height: size, background: c.bg, boxShadow: "none" }} title={title}>
      <svg width={size * 0.8} height={size * 0.8} viewBox="0 0 24 24" aria-hidden="true">
        {c.body}
      </svg>
    </span>
  );
}

/** TV app names (as the engine and the TV lane spell them) to their brand. */
const TV_BRAND: Record<string, { logo?: string; simple?: SimpleIcon; custom?: string }> = {
  youtube: { logo: "youtube-icon" },
  netflix: { logo: "netflix-icon" },
  spotify: { logo: "spotify-icon" },
  plex: { simple: siPlex },
  max: { simple: siMax },
  twitch: { simple: siTwitch },
  "prime video": { custom: "prime" },
  "disney+": { custom: "disney" },
};

/** The brand logo tile of a TV app, by its name ("YouTube", "Netflix on TV", "TV \u00b7 Plex"); null when unknown. */
export function tvBrandTile(name: string | null | undefined, size: number) {
  const n = (name ?? "").replace(/ on TV$/i, "").replace(/^TV \u00b7 /, "").trim().toLowerCase();
  const b = TV_BRAND[n];
  if (!b) return null;
  if (b.custom) return <CustomMark k={b.custom} size={size} title={name ?? undefined} />;
  return (
    <Tile size={size} title={name ?? undefined}>
      {b.logo ? <LogoSvg name={b.logo} size={size} /> : <SimpleSvg icon={b.simple!} size={size} />}
    </Tile>
  );
}

/** Calm, deep colors for monograms (white letters read on all of them). */
const MONO_COLORS = ["#2f6fb0", "#3a8a6b", "#b0583a", "#7a5cb0", "#b08a2f", "#3a8a9a", "#b0507a", "#5c6cb0"];
/** A deterministic color for a name. */
export function monoColor(key: string): string {
  let h = 0;
  for (const ch of key.toLowerCase()) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return MONO_COLORS[h % MONO_COLORS.length];
}

/** A rounded square with one letter: sites and projects without a logo share this look. */
export function Monogram({ letter, color, size, title }: { letter: string; color: string; size: number; title?: string }) {
  return (
    <span className="m-pmark" style={{ width: size, height: size, fontSize: size * 0.55, background: color }} title={title}>
      {letter}
    </span>
  );
}

/** The first letter of a site's own name (messenger.com gives M, docs.google.com gives G). */
function siteLetter(host: string) {
  const parts = host.split(".");
  const label = parts.length > 2 && parts[parts.length - 2].length <= 3 ? parts[parts.length - 3] : parts[Math.max(0, parts.length - 2)] || parts[0];
  return (label[0] || "?").toUpperCase();
}

export function hasBrand(domain: string) {
  return !!lookup(DOMAIN_LOGO, domain) || !!lookup(SIMPLE, domain) || !!lookup(CUSTOM_DOMAIN, domain);
}

function Tile({ size, children, title }: { size: number; children: ReactNode; title?: string }) {
  return (
    <span className="m-logo-tile" style={{ width: size, height: size }} title={title}>
      {children}
    </span>
  );
}

function LogoSvg({ name, size }: { name: string; size: number }) {
  const l = LOGOS[name];
  if (!l) return null;
  const s = Math.round(size * 0.72);
  return <svg width={s} height={s} viewBox={`0 0 ${l.w} ${l.h}`} aria-hidden="true" dangerouslySetInnerHTML={{ __html: l.body }} />;
}

function SimpleSvg({ icon, size }: { icon: SimpleIcon; size: number }) {
  const s = Math.round(size * 0.68);
  return (
    <svg width={s} height={s} viewBox="0 0 24 24" aria-hidden="true">
      <path d={icon.path} fill={`#${icon.hex}`} />
    </svg>
  );
}

/** A neutral globe, for a site with no favicon and no known brand. */
export function Globe({ size = 22 }: { size?: number }) {
  return (
    <span className="m-logo-tile neutral" style={{ width: size, height: size }}>
      <svg width={size * 0.66} height={size * 0.66} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
        <circle cx="12" cy="12" r="9" />
        <path d="M3 12h18M12 3c2.6 2.5 3.9 5.5 3.9 9S14.6 18.5 12 21M12 3C9.4 5.5 8.1 8.5 8.1 12s1.3 6.5 3.9 9" />
      </svg>
    </span>
  );
}

/** A neutral app glyph (a window), for an app the Mac has no icon for and no known brand. */
export function AppGlyph({ size = 22 }: { size?: number }) {
  return (
    <span className="m-logo-tile neutral" style={{ width: size, height: size }}>
      <svg width={size * 0.66} height={size * 0.66} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
        <rect x="3.5" y="5" width="17" height="14" rx="2.5" />
        <path d="M3.5 9h17" />
        <circle cx="6.5" cy="7" r=".6" fill="currentColor" />
        <circle cx="8.6" cy="7" r=".6" fill="currentColor" />
      </svg>
    </span>
  );
}

/** Apps whose logos-set mark is a wordmark: the square simple-icons mark reads better. */
const SIMPLE_APPS: Record<string, SimpleIcon> = { "com.todesktop.230313mzl4w4u92": siCursor };

/** A brand logo for an app with no icon (or for the preview), else the neutral glyph. */
export function AppLogo({ bundle, size = 22, title }: { bundle: string; size?: number; title?: string }) {
  const si = SIMPLE_APPS[bundle];
  if (si)
    return (
      <Tile size={size} title={title}>
        <SimpleSvg icon={si} size={size} />
      </Tile>
    );
  const name = BUNDLE_LOGO[bundle];
  if (name)
    return (
      <Tile size={size} title={title}>
        <LogoSvg name={name} size={size} />
      </Tile>
    );
  return <AppGlyph size={size} />;
}

/** The brand logo for a site, if Myday knows one. */
export function BrandLogo({ domain, size = 22 }: { domain: string; size?: number }) {
  const name = lookup(DOMAIN_LOGO, domain);
  if (name)
    return (
      <Tile size={size} title={hostOf(domain)}>
        <LogoSvg name={name} size={size} />
      </Tile>
    );
  const si = lookup(SIMPLE, domain);
  if (si)
    return (
      <Tile size={size} title={hostOf(domain)}>
        <SimpleSvg icon={si} size={size} />
      </Tile>
    );
  const custom = lookup(CUSTOM_DOMAIN, domain);
  if (custom) return <CustomMark k={custom} size={size} title={hostOf(domain)} />;
  return null;
}

/** Favicons the Mac fetched, by domain, loaded once and shared. */
export function useSiteIcons(domains: string[]) {
  const [icons, setIcons] = useState<Record<string, string>>({});
  const key = [...new Set(domains.filter(Boolean).map(hostOf))].sort().join("|");
  useEffect(() => {
    let alive = true;
    if (!key) return;
    md.siteIcons(key.split("|")).then((r) => alive && setIcons(r));
    return () => {
      alive = false;
    };
  }, [key]);
  return icons;
}

/**
 * A site's logo: the bundled brand logo first, then the favicon the Mac cached (it syncs to the
 * phone), else a letter on a color picked from the host. Never a blank placeholder.
 */
export function SiteIcon({ domain, size = 22 }: { domain: string; size?: number }) {
  const host = hostOf(domain);
  const brand = hasBrand(domain);
  const icons = useSiteIcons(brand ? [] : [domain]);
  const fav = icons[host];
  const [poor, setPoor] = useState(false);
  if (brand) return <BrandLogo domain={domain} size={size} />;
  if (fav && !poor)
    return (
      <span className="m-logo-tile" style={{ width: size, height: size }} title={host}>
        <img src={fav} alt="" style={{ width: size * 0.72, height: size * 0.72 }} onError={() => setPoor(true)} />
      </span>
    );
  return <Monogram letter={siteLetter(host)} color={monoColor(host)} size={size} title={host} />;
}
