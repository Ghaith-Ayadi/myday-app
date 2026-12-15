/** A device's mark in the Devices card: its outline on a soft tile, sized like an app icon. */
export function DeviceMark({ kind, size = 24 }: { kind: "mac" | "phone" | "tv"; size?: number }) {
  const stroke = { fill: "none", stroke: "currentColor", strokeWidth: 1.7, strokeLinecap: "round" as const, strokeLinejoin: "round" as const };
  return (
    <span className="hxj-dev" style={{ width: size, height: size, borderRadius: size * 0.28 }} aria-hidden="true">
      <svg width={size * 0.62} height={size * 0.62} viewBox="0 0 24 24">
        {kind === "phone" ? (
          <>
            <rect x="7" y="3" width="10" height="18" rx="2.4" {...stroke} />
            <path d="M11 18h2" {...stroke} />
          </>
        ) : kind === "tv" ? (
          <>
            <rect x="3" y="5" width="18" height="12" rx="1.8" {...stroke} />
            <path d="M8 21h8" {...stroke} />
          </>
        ) : (
          <>
            <rect x="4.5" y="5" width="15" height="10.5" rx="1.6" {...stroke} />
            <path d="M2.5 19h19" {...stroke} />
          </>
        )}
      </svg>
    </span>
  );
}
