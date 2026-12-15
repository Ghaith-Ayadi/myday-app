import { useEffect, useId, useState, type ReactNode } from "react";
import { siClaude, siCursor, siStrava, siYoutube } from "simple-icons";
import { BRAND_ORANGE, DOME_PATH } from "./ui";

/*
 * The welcome cards' illustrations: three small looping scenes in MyDay's own language (the Dome
 * logo, category colors, timeline blocks, app icons). Each is a pure function of the loop time
 * `t` (seconds), driven by requestAnimationFrame. With reduced motion each shows one still frame.
 */

const W = 240;
const H = 120;

const clamp01 = (x: number) => Math.max(0, Math.min(1, x));
const seg = (t: number, a: number, b: number) => clamp01((t - a) / (b - a));
const lerp = (a: number, b: number, u: number) => a + (b - a) * u;
const eOutCubic = (u: number) => 1 - (1 - u) ** 3;
const eInCubic = (u: number) => u ** 3;
const eOutQuad = (u: number) => 1 - (1 - u) ** 2;
const eInQuad = (u: number) => u * u;
const eInOutCubic = (u: number) => (u < 0.5 ? 4 * u ** 3 : 1 - (-2 * u + 2) ** 3 / 2);
const eOutBack = (u: number) => {
  const c1 = 1.70158;
  const c3 = c1 + 1;
  return 1 + c3 * (u - 1) ** 3 + c1 * (u - 1) ** 2;
};

function reducedMotion() {
  return typeof window !== "undefined" && !!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
}

/** Loop time in seconds, 0..dur. `?vig=<seconds>` in the URL freezes every vignette (for stills).
 *  `pre` is the frame shown while waiting out `delay` (and where the loop starts), so a vignette
 *  is never blank before it moves. */
function useLoop(dur: number, still: number, delay = 0, pre = 0) {
  const fixed = typeof location !== "undefined" ? new URLSearchParams(location.search).get("vig") : null;
  const frozen = reducedMotion() || fixed != null;
  const [t, setT] = useState(fixed != null ? Number(fixed) % dur : frozen ? still : pre);
  useEffect(() => {
    if (frozen) return;
    let raf = 0;
    const t0 = performance.now() + delay;
    const tick = (now: number) => {
      setT(now < t0 ? pre : (pre + (now - t0) / 1000) % dur);
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [dur, frozen, delay, pre]);
  return t;
}

function Frame({ children, label }: { children: ReactNode; label: string }) {
  return (
    <svg className="m-vig2" viewBox={`0 0 ${W} ${H}`} role="img" aria-label={label}>
      <rect x="0.5" y="0.5" width={W - 1} height={H - 1} rx="14" fill="var(--surface)" stroke="var(--line)" />
      {children}
    </svg>
  );
}

/* ---------- the Dome, the MyDay logo ---------- */

/** The Dome `size` wide, centred on cx,cy, filled with brand orange from the bottom up to `fill`
 *  (0..1); the rest is faint. */
function BrandDome({ cx, cy, size, fill = 1 }: { cx: number; cy: number; size: number; fill?: number }) {
  const clip = `bdome${useId().replace(/:/g, "")}`;
  const s = size / 60;
  const f = clamp01(fill);
  return (
    <g transform={`translate(${cx} ${cy}) scale(${s}) translate(-50 -49)`}>
      {f < 1 && (
        <>
          <defs>
            <clipPath id={clip}>
              <rect x="20" y={76 - 54 * f} width="60" height={54 * f + 2} />
            </clipPath>
          </defs>
          <path d={DOME_PATH} fill="var(--faint)" fillOpacity={0.3} />
        </>
      )}
      {f > 0 && <path d={DOME_PATH} fill={BRAND_ORANGE} clipPath={f < 1 ? `url(#${clip})` : undefined} />}
    </g>
  );
}

/* ---------- app icons, drawn small ---------- */

type Icon = "cursor" | "youtube" | "excel" | "claude" | "moon" | "strava";

/** A simple-icons mark (24×24) drawn `size` wide, centred on 0,0. */
function Mark({ path, fill, size = 10 }: { path: string; fill: string; size?: number }) {
  const k = size / 24;
  return <path d={path} fill={fill} transform={`translate(${-size / 2} ${-size / 2}) scale(${k})`} />;
}

/** The real app logos, on their app-icon tiles. */
function AppGlyph({ kind }: { kind: Icon }) {
  const bg = { cursor: "#0b0b0c", youtube: "#ffffff", excel: "#107c41", claude: "#f4f0e8", moon: "var(--sleep)", strava: "#fc4c02" }[kind];
  return (
    <>
      <rect x="-8" y="-8" width="16" height="16" rx="4.2" fill={bg} stroke={kind === "youtube" || kind === "claude" ? "#000" : "#fff"} strokeOpacity={kind === "youtube" || kind === "claude" ? 0.1 : 0.14} strokeWidth=".6" />
      {kind === "cursor" && <Mark path={siCursor.path} fill="#fff" size={10} />}
      {kind === "youtube" && <Mark path={siYoutube.path} fill={`#${siYoutube.hex}`} size={11.5} />}
      {kind === "claude" && <Mark path={siClaude.path} fill={`#${siClaude.hex}`} size={10.5} />}
      {kind === "strava" && <Mark path={siStrava.path} fill="#fff" size={10} />}
      {kind === "excel" && (
        <>
          {/* Excel: the green tile with its white sheet edge and the bold X */}
          <rect x="1.2" y="-5.2" width="4.6" height="10.4" rx=".8" fill="#fff" opacity=".28" />
          <rect x="-6" y="-5" width="9" height="10" rx="1.4" fill="#0b5a2f" />
          <path d="M-4.2 -3 L-2.6 -3 L-1.5 -1 L-0.4 -3 L1.2 -3 L-0.7 0 L1.2 3 L-0.4 3 L-1.5 1 L-2.6 3 L-4.2 3 L-2.3 0 Z" fill="#fff" />
        </>
      )}
      {kind === "moon" && <path d="M1.4 -4.8 A5 5 0 1 0 4.6 2.6 A4 4 0 0 1 1.4 -4.8 Z" fill="#fff" />}
    </>
  );
}

const fmtHM = (m: number) => {
  const r = Math.round(m / 5) * 5;
  const h = Math.floor(r / 60);
  return h ? `${h}h ${String(r % 60).padStart(2, "0")}m` : `${r}m`;
};

/* ---------- 1. It sorts your time ---------- */

const LANES = [
  { name: "Work", c: "var(--work)", y: 17 },
  { name: "Play", c: "var(--play)", y: 41 },
  { name: "Sleep", c: "var(--sleep)", y: 65 },
  { name: "Move", c: "var(--move)", y: 89 },
];
const CHIPS: { icon: Icon; lane: number; add: number; x: number; y: number; r: number }[] = [
  { icon: "cursor", lane: 0, add: 160, x: 24, y: 30, r: -14 },
  { icon: "youtube", lane: 1, add: 95, x: 56, y: 22, r: 11 },
  { icon: "moon", lane: 2, add: 450, x: 20, y: 64, r: 9 },
  { icon: "excel", lane: 0, add: 45, x: 50, y: 56, r: -7 },
  { icon: "strava", lane: 3, add: 35, x: 28, y: 96, r: 13 },
  { icon: "claude", lane: 0, add: 205, x: 58, y: 90, r: -10 },
];
const BAR_X = 112;
const BAR_W = 84;
const PX_PER_MIN = BAR_W / 520;
const SORT_DUR = 6.4;
const flyAt = (k: number) => 0.8 + k * 0.42;

export function VignetteSort({ delay = 0 }: { delay?: number }) {
  const t = useLoop(SORT_DUR, 5.0, delay, 0.75);
  const fade = 1 - eInOutCubic(seg(t, 5.7, 6.3));
  // Minutes each lane has received by now (each landing grows its bar with a small overshoot).
  const grown = (k: number, ease = eOutBack) => CHIPS[k].add * ease(seg(t, flyAt(k) + 0.5, flyAt(k) + 0.9));
  const laneTotal = (l: number, ease = eOutBack) => CHIPS.reduce((a, c, k) => (c.lane === l ? a + grown(k, ease) : a), 0);
  const laneEnd = (l: number, upTo: number) => BAR_X + CHIPS.reduce((a, c, k) => (c.lane === l && k < upTo ? a + c.add : a), 0) * PX_PER_MIN;
  const sq = seg(t, 3.75, 4.15);
  return (
    <Frame label="App icons sorted into Work, Play, Sleep and Move, totals counting up, and the MyDay dome filling in">
      <g opacity={fade}>
        {LANES.map((l, i) => {
          const tot = laneTotal(i);
          const shown = laneTotal(i, eOutCubic);
          // A soft flash on the lane each time something lands.
          const flash = a0(t, i);
          return (
            <g key={l.name}>
              <text x={BAR_X - 6} y={l.y + 4} textAnchor="end" fontSize="8.5" fill="var(--muted)" fontWeight={500}>
                {l.name}
              </text>
              <rect x={BAR_X} y={l.y - 4} width={BAR_W} height="9" rx="4.5" fill="var(--sunk)" />
              {tot > 0.5 && <rect x={BAR_X} y={l.y - 4} width={Math.max(9, tot * PX_PER_MIN)} height="9" rx="4.5" fill={l.c} />}
              {flash > 0 && <rect x={BAR_X - 2} y={l.y - 6} width={BAR_W + 4} height="13" rx="6.5" fill={l.c} opacity={0.14 * flash} />}
              <text x={W - 10} y={l.y + 3.5} textAnchor="end" fontSize="8" fill={shown > 0.5 ? "var(--fg)" : "var(--faint)"} className="m-vig-num">
                {shown > 0.5 ? fmtHM(shown) : "0m"}
              </text>
            </g>
          );
        })}

        {CHIPS.map((c, k) => {
          const appear = eOutBack(seg(t, 0.08 + k * 0.07, 0.45 + k * 0.07));
          const u = seg(t, flyAt(k), flyAt(k) + 0.62);
          if (u >= 1 || appear <= 0) return null;
          const e = eInOutCubic(u);
          const x1 = laneEnd(c.lane, k) + 4;
          const y1 = LANES[c.lane].y + 0.5;
          const cxp = (c.x + x1) / 2;
          const cyp = Math.min(c.y, y1) - 26;
          const x = (1 - e) ** 2 * c.x + 2 * (1 - e) * e * cxp + e * e * x1;
          const y = (1 - e) ** 2 * c.y + 2 * (1 - e) * e * cyp + e * e * y1;
          // A gentle idle bob before take-off.
          const bob = u === 0 ? Math.sin((t + k) * 3.1) * 1.2 : 0;
          const s = appear * lerp(1, 0.55, eInCubic(u));
          const o = 1 - seg(u, 0.82, 1);
          return (
            <g key={k} transform={`translate(${x} ${y + bob}) rotate(${lerp(c.r, 0, e)}) scale(${s})`} opacity={o} className="m-vig-chip">
              <AppGlyph kind={c.icon} />
            </g>
          );
        })}

        {sq > 0 && (
          <g opacity={sq} transform={`translate(42 60) scale(${lerp(0.7, 1, eOutBack(sq))}) translate(-42 -60)`}>
            <BrandDome cx={42} cy={56} size={56} fill={eOutCubic(seg(t, 3.9, 4.9))} />
            <text x="42" y="96" textAnchor="middle" fontSize="9" fontWeight={600} fill="var(--fg)" opacity={seg(t, 4.9, 5.2)} className="m-vig-num">
              Today
            </text>
          </g>
        )}
      </g>
    </Frame>
  );
}
// The lane flash peaks just after a landing: 0 when nothing landed recently.
function a0(t: number, lane: number) {
  let v = 0;
  CHIPS.forEach((c, k) => {
    if (c.lane !== lane) return;
    const u = seg(t, flyAt(k) + 0.45, flyAt(k) + 1.05);
    if (u > 0 && u < 1) v = Math.max(v, Math.sin(Math.PI * u));
  });
  return v;
}

/* ---------- 2. It stays on your Mac ---------- */

const LOCK_DUR = 5.6;
const DOME = { cx: 120, cy: 86, rx: 82, ry: 74 };
const SPARKS = [
  { at: 0.0, deg: 64, c: "var(--work)" },
  { at: 1.1, deg: 124, c: "var(--play)" },
  { at: 2.2, deg: 42, c: "var(--people)" },
  { at: 3.3, deg: 146, c: "var(--move)" },
  { at: 4.35, deg: 96, c: "var(--sleep)" },
];
const ORIGIN = { x: 120, y: 52 };

export function VignetteLock({ delay = 0 }: { delay?: number }) {
  const t = useLoop(LOCK_DUR, 0.75, delay);
  const gid = useId().replace(/:/g, "");
  const live = new Date().getHours();
  let shake = 0;
  let glow: string | null = null;
  let glowO = 0;
  const parts = SPARKS.map((p, k) => {
    const l = (t - p.at + LOCK_DUR) % LOCK_DUR;
    if (l > 1.8) return null;
    const a = (p.deg * Math.PI) / 180;
    const hx = DOME.cx + DOME.rx * 0.95 * Math.cos(a);
    const hy = DOME.cy - DOME.ry * 0.95 * Math.sin(a);
    let x: number;
    let y: number;
    let s = 1;
    if (l < 0.75) {
      const u = eOutQuad(l / 0.75);
      x = lerp(ORIGIN.x, hx, u);
      y = lerp(ORIGIN.y, hy, u) - Math.sin(Math.PI * u) * 6;
      s = lerp(0.4, 1, eOutCubic(seg(l, 0, 0.25)));
    } else {
      const u = seg(l, 0.75, 1.5);
      const e = eInQuad(u);
      x = lerp(hx, ORIGIN.x, e);
      y = lerp(hy, ORIGIN.y + 4, e) - Math.sin(Math.PI * u) * 10;
      s = lerp(1, 0.2, eInCubic(u));
    }
    const hit = seg(l, 0.75, 1.3);
    if (hit > 0 && hit < 1) shake = Math.max(shake, Math.sin(Math.PI * hit));
    const back = seg(l, 1.45, 1.8);
    if (back > 0 && back < 1) {
      glow = p.c;
      glowO = Math.sin(Math.PI * back);
    }
    return (
      <g key={k}>
        {hit > 0 && hit < 1 && (
          <>
            <ellipse cx={hx} cy={hy} rx={3 + 13 * eOutCubic(hit)} ry={2 + 8 * eOutCubic(hit)} fill="none" stroke={p.c} strokeWidth={1.4} opacity={0.8 * (1 - hit)} transform={`rotate(${90 - p.deg} ${hx} ${hy})`} />
            <circle cx={hx} cy={hy} r={2.2} fill="#fff" opacity={1 - hit} />
          </>
        )}
        {l < 1.5 && <rect x="-3" y="-3" width="6" height="6" rx="1.8" fill={p.c} transform={`translate(${x} ${y}) rotate(${l * 260}) scale(${s})`} />}
      </g>
    );
  });
  return (
    <Frame label="A Mac under a glass dome: bits of your day try to leave, bounce off the glass and fall back in. 0 bytes sent.">
      <defs>
        <linearGradient id={`dome${gid}`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="var(--live)" stopOpacity=".13" />
          <stop offset="1" stopColor="var(--live)" stopOpacity=".02" />
        </linearGradient>
      </defs>
      <ellipse cx="120" cy="88" rx="58" ry="4" fill="var(--fg)" opacity=".06" />
      {/* the Mac */}
      <rect x="86" y="31" width="68" height="46" rx="4.5" fill="#1d1d1f" stroke="var(--faint)" strokeOpacity=".7" />
      <rect x="89.5" y="34.5" width="61" height="39" rx="1.8" fill="var(--surface)" />
      {glow && <rect x="89.5" y="34.5" width="61" height="39" rx="1.8" fill={glow} opacity={0.22 * glowO} />}
      <BrandDome cx={120} cy={50} size={22} fill={(live + 1) / 24} />
      <rect x="99" y="66" width="18" height="3" rx="1.5" fill="var(--work)" />
      <rect x="119" y="66" width="9" height="3" rx="1.5" fill="var(--play)" />
      <rect x="130" y="66" width="11" height="3" rx="1.5" fill="var(--move)" />
      <path d="M76 77 H164 L160.5 82 Q160 83 158.5 83 H81.5 Q80 83 79.5 82 Z" fill="var(--faint)" opacity=".55" />
      <rect x="112" y="77" width="16" height="1.6" rx=".8" fill="var(--faint)" opacity=".5" />
      {/* the glass */}
      <path d={`M${DOME.cx - DOME.rx} ${DOME.cy} A${DOME.rx} ${DOME.ry} 0 0 1 ${DOME.cx + DOME.rx} ${DOME.cy} Z`} fill={`url(#dome${gid})`} />
      <path d={`M${DOME.cx - DOME.rx} ${DOME.cy} A${DOME.rx} ${DOME.ry} 0 0 1 ${DOME.cx + DOME.rx} ${DOME.cy}`} fill="none" stroke="var(--live)" strokeOpacity={0.45 + 0.35 * shake} strokeWidth={1.4 + shake} />
      <path d="M58 64 A66 60 0 0 1 92 24" fill="none" stroke="#fff" strokeOpacity=".7" strokeWidth="2.6" strokeLinecap="round" />
      <path d="M63 76 A64 58 0 0 1 61 68" fill="none" stroke="#fff" strokeOpacity=".5" strokeWidth="2" strokeLinecap="round" />
      <line x1="22" y1={DOME.cy} x2={W - 22} y2={DOME.cy} stroke="var(--line)" />
      {parts}
      {/* the counter */}
      <g transform={`translate(${W - 12} ${H - 13})`}>
        <circle cx="-73" cy="-2.6" r="2.4" fill="var(--live)" />
        <text x="0" y="0" textAnchor="end" fontSize="8.5" fill="var(--muted)" className="m-vig-num">
          <tspan fill="var(--fg)" fontWeight={600} dx="0" style={{ fontSize: `${8.5 + shake * 1.5}px` }}>
            0
          </tspan>{" "}
          bytes sent
        </text>
      </g>
    </Frame>
  );
}

/* ---------- 3. It asks, rarely ---------- */

const ASK_DUR = 6;
const V = 300 / 2.8;
const LABEL_X = 150;
const ROW_Y = 84;
// Distance the stream has moved by t: steady, easing to a stop for the question, easing out again.
function streamAt(t: number) {
  const T = 0.4;
  if (t <= 1.2) return V * t;
  if (t <= 1.6) {
    const tau = t - 1.2;
    return V * (1.2 + tau - (tau * tau) / (2 * T));
  }
  if (t <= 4.4) return V * 1.4;
  if (t <= 4.8) {
    const tau = t - 4.4;
    return V * (1.4 + (tau * tau) / (2 * T));
  }
  return V * (1.6 + (t - 4.8));
}
// The pattern of blocks, 300 px long, laid out from the one it asks about (whose centre stops
// exactly on the labeler when the stream pauses at 1.6 s), 3.5 px apart.
const STREAM: { x: number; w: number; c: string; q?: boolean }[] = (() => {
  const seq: [number, string, boolean?][] = [
    [36, "var(--work)", true],
    [18, "var(--people)"],
    [40, "var(--work)"],
    [20, "var(--play)"],
    [30, "var(--work)"],
    [16, "var(--move)"],
    [34, "var(--work)"],
    [26, "var(--play)"],
    [22, "var(--work)"],
    [23, "var(--move)"],
  ];
  let x = (((LABEL_X + 50 + streamAt(1.6) - 18) % 300) + 300) % 300;
  return seq.map(([w, c, q]) => {
    const b = { x, w, c, q };
    x = (x + w + 3.5) % 300;
    return b;
  });
})();

export function VignetteAsk({ delay = 0 }: { delay?: number }) {
  const t = useLoop(ASK_DUR, 3.3, delay);
  const off = streamAt(t);
  const answered = t > 3.95 || t < 0.6;
  const cardIn = eOutBack(seg(t, 1.75, 2.15));
  const swipe = seg(t, 3.5, 3.95);
  const press = Math.sin(Math.PI * seg(t, 3.22, 3.42));
  const chosen = t > 3.3 && t < 3.95;
  const cur = eInOutCubic(seg(t, 2.35, 3.15));
  const curX = lerp(W + 6, 96, cur);
  const curY = lerp(H + 10, 41, cur) + Math.sin(Math.PI * cur) * -6;
  const curO = seg(t, 2.3, 2.45) * (1 - seg(t, 3.6, 3.85));
  const qBadge = seg(t, 1.45, 1.7) * (1 - seg(t, 3.5, 3.7));
  const clip = `m-vig-row-${useId().replace(/:/g, "")}`;
  return (
    <Frame label="A row of time blocks labels itself; one pauses with a question, Work · MyDay or Play, gets answered with a swipe, and the row moves on">
      <text x="12" y={H - 10} fontSize="7.5" fill="var(--muted)" className="m-vig-num">
        {128 + Math.floor((off % 300) / 33)} labeled
      </text>
      <text x={W - 12} y={H - 10} textAnchor="end" fontSize="7.5" fill={t > 1.6 && t < 4.4 ? "#c98410" : "var(--muted)"} className="m-vig-num">
        {t > 1.6 ? 1 : 0} asked
      </text>
      {/* the labeler: everything left of it has a label */}
      <line x1={LABEL_X} y1={ROW_Y - 13} x2={LABEL_X} y2={ROW_Y + 14} stroke="var(--faint)" strokeDasharray="2 3" />
      <BrandDome cx={LABEL_X} cy={ROW_Y + 22} size={13} />
      <defs>
        <clipPath id={clip}>
          <rect x="12" y={ROW_Y - 40} width={W - 24} height="80" rx="6" />
        </clipPath>
      </defs>
      <rect x="12" y={ROW_Y - 9} width={W - 24} height="18" rx="6" fill="var(--sunk)" opacity=".55" />
      <g clipPath={`url(#${clip})`}>
      {STREAM.map((b, k) => {
        const x = ((((b.x - off) % 300) + 300) % 300) - 50;
        if (x > W || x + b.w < 0) return null;
        let p = clamp01((LABEL_X - x - 2) / 10);
        if (b.q) p = answered && x < LABEL_X + 20 ? (t > 3.95 ? seg(t, 3.95, 4.15) : 1) : 0;
        const pop = 1 + 0.35 * Math.sin(Math.PI * (b.q ? seg(t, 3.95, 4.25) : clamp01((LABEL_X - x - 2) / 16)));
        const cy = ROW_Y;
        const h = 12 * (p > 0 && p < 1 ? pop : b.q ? pop : 1);
        return (
          <g key={k}>
            <rect x={x} y={cy - h / 2} width={b.w} height={h} rx="3" fill="var(--untracked)" />
            {p > 0 && <rect x={x} y={cy - h / 2} width={b.w} height={h} rx="3" fill={b.c} opacity={p} />}
            {b.q && qBadge > 0 && (
              <g transform={`translate(${x + b.w / 2} ${cy - 15 + Math.sin(t * 6) * 1.2}) scale(${eOutBack(qBadge)})`}>
                <circle r="6" fill="#f2a531" />
                <text y="3" textAnchor="middle" fontSize="8.5" fontWeight={600} fill="#fff">
                  ?
                </text>
              </g>
            )}
          </g>
        );
      })}
      </g>
      {/* the question card */}
      {cardIn > 0 && swipe < 1 && (
        <g
          transform={`translate(${lerp(0, -175, eInCubic(swipe))} ${lerp(0, -6, swipe)}) rotate(${lerp(chosen ? -2.5 * press : 0, -20, eInCubic(swipe))} 120 60) translate(120 34) scale(${cardIn}) translate(-120 -34)`}
          opacity={1 - seg(swipe, 0.55, 1)}
          className="m-vig-card"
        >
          <rect x="62" y="8" width="116" height="50" rx="8" fill="var(--surface)" stroke="var(--line)" />
          <text x="70" y="21" fontSize="7" fill="var(--muted)" className="m-vig-num">
            11:40 · YouTube
          </text>
          <text x="70" y="31" fontSize="8.5" fontWeight={600} fill="var(--fg)">
            Work or play?
          </text>
          <g>
            <rect x="68" y="37" width="58" height="15" rx="5" fill={chosen ? "var(--work)" : "var(--sunk)"} />
            <circle cx="75" cy="44.5" r="2.3" fill={chosen ? "#fff" : "var(--work)"} />
            <text x="80" y="47.3" fontSize="7.4" fill={chosen ? "#fff" : "var(--fg)"}>
              Work · MyDay
            </text>
            <rect x="130" y="37" width="42" height="15" rx="5" fill="var(--sunk)" />
            <circle cx="138" cy="44.5" r="2.3" fill="var(--play)" />
            <text x="143" y="47.3" fontSize="7.4" fill="var(--fg)">
              Play
            </text>
          </g>
        </g>
      )}
      {/* the pointer */}
      {curO > 0 && (
        <g transform={`translate(${curX} ${curY}) scale(${1 - 0.15 * press})`} opacity={curO}>
          {press > 0 && <circle r={4 + 6 * press} fill="var(--work)" opacity={0.25 * press} />}
          <path d="M0 0 L0 11 L3 8.3 L5.2 13 L7 12.2 L4.9 7.6 L9 7.4 Z" fill="#1d1d1f" stroke="#fff" strokeWidth="1" strokeLinejoin="round" />
        </g>
      )}
    </Frame>
  );
}
