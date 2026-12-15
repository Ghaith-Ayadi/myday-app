/**
 * The popover's side panel ("flyout"): shared by the Apps tab rows and the Today glance, so both
 * open the same panel the same way (120 ms hover delay, 250 ms close, kept open while the pointer
 * is in it, click also opens).
 */
import { createContext, useContext, useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import type { Total } from "./api";

/** app, client, mode: the Apps tab (Uptime). mdcat, mdproj: the Today glance (Myday's day). */
export type FlyKind = "app" | "client" | "mode" | "mdcat" | "mdproj";
export type FlyState = { item: Total; top: number; kind: FlyKind };

export const FlyoutContext = createContext<{
  open: (item: Total, top: number, kind: FlyKind) => void;
  closeSoon: () => void;
  keep: () => void;
  current: string | null;
}>({ open: () => {}, closeSoon: () => {}, keep: () => {}, current: null });

/** A row's top edge, measured from the stage the flyout is placed in. */
export function rowTop(row: HTMLElement) {
  const stage = row.closest(".stage") as HTMLElement | null;
  return row.getBoundingClientRect().top - (stage?.getBoundingClientRect().top ?? 0);
}

/** The open flyout and its controls; `resetKey` changing (a new day or week) closes it. */
export function useFlyoutState(resetKey: string) {
  const [fly, setFly] = useState<FlyState | null>(null);
  const closeTimer = useRef<number | undefined>(undefined);
  const flyout = useMemo(
    () => ({
      open: (item: Total, top: number, kind: FlyKind) => {
        window.clearTimeout(closeTimer.current);
        setFly((f) => (f?.item.key === item.key && f.kind === kind ? f : { item, top, kind }));
      },
      closeSoon: () => {
        window.clearTimeout(closeTimer.current);
        closeTimer.current = window.setTimeout(() => setFly(null), 250);
      },
      keep: () => window.clearTimeout(closeTimer.current),
      current: fly ? `${fly.kind}:${fly.item.key}` : null,
    }),
    [fly],
  );
  useEffect(() => {
    const close = () => setFly(null);
    window.addEventListener("uptime:close-flyout", close);
    return () => window.removeEventListener("uptime:close-flyout", close);
  }, []);
  useEffect(() => setFly(null), [resetKey]);
  return { fly, flyout };
}

/**
 * Hover and click handlers for a row that opens a flyout, plus whether it is the open one.
 * `enabled: false` gives a row that only closes other flyouts when hovered (as Uptime's did).
 */
export function useFlyRow(nested = false) {
  const fly = useContext(FlyoutContext);
  const hoverTimer = useRef<number | undefined>(undefined);
  return (item: Total, kind: FlyKind, enabled = true) => ({
    isOpen: enabled && fly.current === `${kind}:${item.key}`,
    props: {
      "aria-haspopup": enabled ? ("menu" as const) : undefined,
      "aria-expanded": enabled ? fly.current === `${kind}:${item.key}` : undefined,
      onMouseEnter: (e: MouseEvent<HTMLElement>) => {
        window.clearTimeout(hoverTimer.current);
        if (!enabled) {
          if (!nested) fly.closeSoon();
          return;
        }
        const top = rowTop(e.currentTarget);
        hoverTimer.current = window.setTimeout(() => fly.open(item, top, kind), 120);
      },
      onMouseLeave: () => {
        window.clearTimeout(hoverTimer.current);
        // Leaving the row closes its flyout unless the pointer moves into it (or onto another row).
        if (enabled) fly.closeSoon();
      },
      onClick: enabled ? (e: MouseEvent<HTMLElement>) => fly.open(item, rowTop(e.currentTarget), kind) : undefined,
    },
  });
}
