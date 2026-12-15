/** Apps and Sites by time for a range (the legacy Day tab, Week, the old phone Today). */
import { useCallback, useEffect, useMemo, useState } from "react";
import { md, type BreakdownFilter, type Entry } from "./api";
import { durText } from "./bdText.ts";
import { AppIcon, SiteAvatar, useAppIcons } from "./ui";

/** Apps and Sites by time for a range, from the breakdown; each opens its own breakdown. */
export function UsageLists({ start, end, refresh, onOpen }: { start: number; end: number; refresh: number; onOpen: (t: { title: string; filter: BreakdownFilter }) => void }) {
  const [entries, setEntries] = useState<Entry[] | null>(null);
  const [allApps, setAllApps] = useState(false);
  const [allSites, setAllSites] = useState(false);
  const load = useCallback(() => {
    md.breakdown(start, end)
      .then(setEntries)
      .catch(() => setEntries([]));
  }, [start, end]);
  useEffect(load, [load, refresh]);
  const icons = useAppIcons(entries?.map((e) => e.bundle_id) ?? []);
  const apps = useMemo(() => {
    const m = new Map<string, { bundle: string; name: string; ms: number; accounts: Map<string, number> }>();
    for (const e of entries ?? []) {
      const a = m.get(e.bundle_id) ?? { bundle: e.bundle_id, name: e.app, ms: 0, accounts: new Map() };
      a.ms += e.ms;
      if (e.account) a.accounts.set(e.account, (a.accounts.get(e.account) ?? 0) + e.ms);
      m.set(e.bundle_id, a);
    }
    return [...m.values()].sort((a, b) => b.ms - a.ms);
  }, [entries]);
  const sites = useMemo(() => {
    const m = new Map<string, number>();
    for (const e of entries ?? []) if (e.domain) m.set(e.domain, (m.get(e.domain) ?? 0) + e.ms);
    return [...m].sort((a, b) => b[1] - a[1]);
  }, [entries]);
  const maxA = Math.max(1, ...apps.map((a) => a.ms));
  const maxS = Math.max(1, ...sites.map((s) => s[1]));
  if (!entries) return null;
  return (
    <div className="m-split" style={{ marginTop: 24 }}>
      <div>
        <h4 className="m-h4">
          Apps <span className="m-right m-small">{apps.length}</span>
        </h4>
        {apps.length === 0 && <div className="m-empty">No apps recorded.</div>}
        <div className="m-list">
          {(allApps ? apps : apps.slice(0, 8)).map((a) => (
            <button className="it m-rowbtn" key={a.bundle} onClick={() => onOpen({ title: a.name, filter: { app: a.bundle } })}>
              <div style={{ minWidth: 0 }}>
                <span className="m-rowx" style={{ gap: 8 }}>
                  <AppIcon bundle={a.bundle} name={a.name} icons={icons} size={18} />
                  <span className="m-ellip">{a.name}</span>
                  {[...a.accounts].slice(0, 3).map(([acc, ms]) => (
                    <span key={acc} className="m-tag" title={`${acc}: ${durText(ms)}`}>
                      {acc} {durText(ms)}
                    </span>
                  ))}
                </span>
                <div className="m-bar">
                  <i style={{ width: `${(a.ms / maxA) * 100}%`, background: "var(--other)" }} />
                </div>
              </div>
              <span className="m-num">{durText(a.ms)}</span>
            </button>
          ))}
        </div>
        {apps.length > 8 && (
          <button className="m-btn ghost sm" onClick={() => setAllApps((v) => !v)}>
            {allApps ? "Fewer" : `All ${apps.length} apps`}
          </button>
        )}
      </div>
      <div>
        <h4 className="m-h4">
          Sites <span className="m-right m-small">{sites.length}</span>
        </h4>
        {sites.length === 0 && <div className="m-empty">No sites recorded.</div>}
        <div className="m-list">
          {(allSites ? sites : sites.slice(0, 8)).map(([d, ms]) => (
            <button className="it m-rowbtn" key={d} onClick={() => onOpen({ title: d, filter: { domain: d } })}>
              <div style={{ minWidth: 0 }}>
                <span className="m-rowx" style={{ gap: 8 }}>
                  <SiteAvatar domain={d} size={18} />
                  <span className="m-ellip">{d}</span>
                </span>
                <div className="m-bar">
                  <i style={{ width: `${(ms / maxS) * 100}%`, background: "var(--other)" }} />
                </div>
              </div>
              <span className="m-num">{durText(ms)}</span>
            </button>
          ))}
        </div>
        {sites.length > 8 && (
          <button className="m-btn ghost sm" onClick={() => setAllSites((v) => !v)}>
            {allSites ? "Fewer" : `All ${sites.length} sites`}
          </button>
        )}
      </div>
    </div>
  );
}
