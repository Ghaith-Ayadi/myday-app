/* The Day home's parts since Dec 10 (Ayadi, "Reimagine the MyDay home screen", round 6): the night
   inside the band's sleep box, the bento as one row, and the four cards under it (Projects, Apps,
   Sites, Devices), where the biggest of each gets a tile of its own. */
import { useState, type ReactNode } from "react";
import sleepSvg from "../assets/cast/sleep.svg?raw";
import { dur } from "./shared";

const BUILTIN = new Set(["work", "play", "people", "sleep", "move", "other", "unsorted", "untracked"]);
/** A built-in category's colour follows the theme (the CSS variables); a user's own keeps its colour. */
export const tone = (key: string, own: string) => (BUILTIN.has(key) ? `var(--${key})` : own);

/** The sleep character, lying down, without its square behind it, so the sky shows through. */
const SLEEPER = sleepSvg
  .replace(/<metadata>[\s\S]*?<\/metadata>/, "")
  .replace(/<rect width="100" height="100" fill="#[0-9A-Fa-f]+"\/>/, "")
  .replace("<svg ", '<svg aria-hidden="true" ');

/** An upright crescent: a full disc with a second one cut out of its right side. */
export function Moon({ size = 18, color = "#fff1b8" }: { size?: number; color?: string }) {
  return (
    <svg className="hxj-moon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
      <path d="M15.5 3.2a9 9 0 1 0 5.3 15.3A7.4 7.4 0 0 1 15.5 3.2z" fill={color} />
    </svg>
  );
}

/** Stars at fixed places (share of the box's width and height), so the sky is the same every day. */
const STARS: [number, number, number][] = [
  // A few over the words, high up, the rest to their right, where the sky is open.
  [6, 12, 0.6], [17, 9, 0.8], [26, 14, 0.5], [33, 8, 0.7],
  [44, 30, 0.9], [47, 72, 0.5], [51, 16, 0.6], [55, 52, 0.8], [58, 84, 0.4], [62, 28, 0.7], [65, 64, 0.5], [68, 12, 0.6],
  [71, 44, 0.9], [74, 78, 0.5], [77, 22, 0.6], [80, 58, 0.8], [83, 36, 0.5], [86, 80, 0.6], [89, 18, 0.9], [92, 52, 0.5], [95, 72, 0.7], [97, 34, 0.5],
];

/** The inside of the band's sleep box: the sky, the moon, the sleeper and the length. Below
 *  roughly two hours of band the sleeper and the words go, and only the sky stays. */
export function Night({ width, label }: { width: number; label: ReactNode }) {
  return (
    <>
      <span className="hxj-sky" aria-hidden="true">
        {STARS.map(([x, y, o]) => (
          <i key={`${x}-${y}`} style={{ left: `${x}%`, top: `${y}%`, opacity: o }} />
        ))}
        <Moon size={20} />
      </span>
      {width > 9 && <span className="hxj-sleeper" dangerouslySetInnerHTML={{ __html: SLEEPER }} />}
      {width > 14 && <span className="hxj-night-label">{label}</span>}
    </>
  );
}

export type CardItem = { key: string; name: string; sub?: string; ms: number; color: string; mark: (size: number) => ReactNode; onOpen?: () => void };

/** One card: its biggest item as a tile with a big number, the next ones as rows filled to their
 *  share of that biggest one, and "N more" to open the rest in place. */
export function WinCard({ title, total, items, empty }: { title: string; total: string; items: CardItem[]; empty: string }) {
  const [all, setAll] = useState(false);
  const [top, ...rest] = items;
  const shown = all ? rest : rest.slice(0, 4);
  const Tag = (p: { item: CardItem; className: string; children: ReactNode; style?: React.CSSProperties }) =>
    p.item.onOpen ? (
      <button type="button" className={p.className} style={p.style} onClick={p.item.onOpen}>
        {p.children}
      </button>
    ) : (
      <div className={p.className} style={p.style}>
        {p.children}
      </div>
    );
  return (
    <section className="hxj-card">
      <header>
        <h2>{title}</h2>
        <span>{total}</span>
      </header>
      {!top && <p className="hxj-card-empty">{empty}</p>}
      {top && (
        <Tag item={top} className="hxj-win" style={{ ["--c" as string]: top.color }}>
          <span className="mk">{top.mark(40)}</span>
          <span className="n">
            <b>{top.name}</b>
            {top.sub && <small>{top.sub}</small>}
          </span>
          <span className="v">{dur(top.ms)}</span>
        </Tag>
      )}
      {shown.map((it) => (
        <Tag key={it.key} item={it} className="hxj-row" style={{ ["--c" as string]: it.color, ["--w" as string]: `${Math.max(12, Math.round((100 * it.ms) / Math.max(1, top.ms)))}%` }}>
          <span className="mk">{it.mark(24)}</span>
          <span className="n">
            <b>{it.name}</b>
            {it.sub && <small>{it.sub}</small>}
          </span>
          <span className="v">{dur(it.ms)}</span>
        </Tag>
      ))}
      {rest.length > 4 && (
        <button type="button" className="hxj-more" onClick={() => setAll((v) => !v)}>
          {all ? "Show fewer" : `${rest.length - 4} more`}
        </button>
      )}
    </section>
  );
}
