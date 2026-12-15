/**
 * "More ···": the destructive actions, never beside label choices, each confirmed with its exact
 * scope. Delete is Mac only; the phone can still ask its Mac never to record a site or app.
 */
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Selector } from "../../api";
import { md } from "../api";
import { appName } from "../human";
import { hostOf } from "../sites.ts";
import { dur, type PEntry } from "./model";

export type MoreItem = { key: string; label: string; confirm: string; danger: boolean; run: () => Promise<unknown>; done: string };

/** What can be done to these entries, as menu items with their confirm lines. */
export function moreItems(list: PEntry[], range: { start: number; end: number; label: string }, mobile: boolean): MoreItem[] {
  const wins = list.filter((e) => (e.kind ?? "window") === "window" && e.window_ids.length);
  if (!wins.length) return [];
  const ms = wins.reduce((a, e) => a + e.ms, 0);
  const domains = [...new Set(wins.map((e) => e.domain).filter(Boolean))] as string[];
  const bundles = [...new Set(wins.map((e) => e.bundle_id))];
  const site = domains.length === 1 && wins.every((e) => e.domain) ? hostOf(domains[0]) : null;
  const app = bundles.length === 1 && !wins.some((e) => e.domain) ? { bundle: bundles[0], name: wins[0].app || appName(bundles[0]) } : null;
  const what = list.length === 1 ? list[0].label : site ?? app?.name ?? `${list.length} things`;
  const out: MoreItem[] = [];
  if (!mobile) {
    const ids = [...new Set(wins.flatMap((e) => e.window_ids))];
    out.push({
      key: "delete",
      label: "Delete this time…",
      confirm: `Delete ${dur(ms)} of ${what} from ${range.label}? This cannot be undone.`,
      danger: true,
      run: () => md.deleteWindows(ids, { start: range.start, end: range.end }),
      done: `Deleted ${dur(ms)} of ${what}.`,
    });
    const sel: Selector | null = site ? { domain: domains[0] } : app ? { app: app.bundle } : null;
    if (sel)
      out.push({
        key: "delete-all",
        label: "Delete it on every day…",
        confirm: `Delete all recorded time for ${site ?? app!.name}, on every day? This cannot be undone.`,
        danger: true,
        run: () => md.deleteTime(sel),
        done: `Deleted all time for ${site ?? app!.name}.`,
      });
  }
  const send = mobile ? " on your Mac" : "";
  if (site)
    out.push({
      key: "never-site",
      label: `Never record ${site}…`,
      confirm: `Skip ${site} entirely${send}, even in a normal window: no time, title, address or screenshot from now on. Its past time stays; undo it in Settings.`,
      danger: true,
      run: () => (mobile ? md.remoteOp({ op: "exclude", data: { bundle_id: `site:${site}`, name: site, excluded: true } }) : md.setExcluded(`site:${site}`, site, true)),
      done: `${site} will not be recorded any more.`,
    });
  if (app)
    out.push({
      key: "never-app",
      label: `Never record ${app.name}…`,
      confirm: `Stop recording ${app.name}${send}? Its past time stays; undo it in Settings.`,
      danger: true,
      run: () => (mobile ? md.remoteOp({ op: "exclude", data: { bundle_id: app.bundle, name: app.name, excluded: true } }) : md.setExcluded(app.bundle, app.name, true)),
      done: `${app.name} will not be recorded any more.`,
    });
  return out;
}

/** A plain menu action, run at once: "Add time here", "Select all". */
export type MoreAction = { label: string; run: () => void };

export function MoreMenu({ anchor, items, actions, onPick, onClose }: { anchor: HTMLElement; items: MoreItem[]; actions: MoreAction[]; onPick: (it: MoreItem) => void; onClose: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ top: number; left: number } | null>(null);
  useLayoutEffect(() => {
    const r = anchor.getBoundingClientRect();
    const h = box.current?.offsetHeight ?? 200;
    const w = box.current?.offsetWidth ?? 284;
    // Below the button when it fits (the header), above it otherwise.
    const below = r.bottom + 6 + h <= window.innerHeight - 8;
    setPos({ top: below ? r.bottom + 6 : Math.max(8, r.top - 6 - h), left: Math.min(Math.max(8, r.right - w), window.innerWidth - w - 8) });
  }, [anchor, items.length]);
  useEffect(() => {
    box.current?.querySelector("button")?.focus();
    const off = (e: PointerEvent) => !box.current?.contains(e.target as Node) && !anchor.contains(e.target as Node) && onClose();
    const esc = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      onClose();
    };
    document.addEventListener("pointerdown", off, true);
    window.addEventListener("keydown", esc, true);
    return () => {
      document.removeEventListener("pointerdown", off, true);
      window.removeEventListener("keydown", esc, true);
    };
  }, [anchor, onClose]);
  return createPortal(
    <div ref={box} className="sp-menu" role="menu" aria-label="More" style={pos ? pos : { visibility: "hidden", top: 0, left: 0 }}>
      {actions.map((a) => (
        <button
          key={a.label}
          role="menuitem"
          className="sp-act"
          onClick={() => {
            a.run();
            onClose();
          }}
        >
          {a.label}
        </button>
      ))}
      {actions.length > 0 && items.length > 0 && <hr />}
      {items.map((it) => (
        <button
          key={it.key}
          role="menuitem"
          className={`sp-act ${it.danger ? "danger" : ""}`}
          onClick={() => {
            onPick(it);
            onClose();
          }}
        >
          {it.label}
        </button>
      ))}
    </div>,
    document.body,
  );
}
