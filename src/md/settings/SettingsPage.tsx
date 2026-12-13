/**
 * Settings: one page of the main window. A sidebar to jump and a search box on the left, every
 * section on one scroll on the right. It replaced the gear menu's Rules, Sources and Privacy and AI
 * pages and the separate Settings window (Nov 30 2026).
 *
 * Places: "#day/view/settings/<place>" opens it at a section. Old names still work: the Settings
 * window's panes (clients, play, permissions, excluded...), "find-projects", and the old pages
 * ("privacy" lands on Claude, "sources" on What MyDay reads).
 */
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import "./settings.css";
import { isWindows } from "../../platform";
import { ClaudeSection } from "./ClaudeSection";
import { DevicesSection } from "./DevicesSection";
import { PermissionsSection } from "./PermissionsSection";
import { ChangelogSection, DataSection, GeneralSection, LabelingSection, PlanSection, PrivacySection, ProjectsSection, RulesSection, SourcesSection, UpdatesSection } from "./sections";

export type SectionId = "general" | "plan" | "permissions" | "sources" | "devices" | "projects" | "rules" | "labeling" | "claude" | "privacy" | "data" | "changelog" | "updates";

type Section = { id: SectionId; label: string; sub: string; color: string; icon: string; gap?: boolean };
export const SECTIONS: Section[] = [
  { id: "general", label: "General", sub: "How MyDay runs on this computer.", color: "#8e8e93", icon: "M8 2.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11Zm0 2v3.6l2.4 1.4" },
  { id: "plan", label: "Plan", sub: "Your trial, or your copy built from the code.", color: "#ff6a1a", icon: "M3 5h10v7H3zM3 7.5h10M5.5 10h2" },
  { id: "permissions", label: "Permissions", sub: "What macOS lets MyDay read right now, and why each one matters.", color: "#e5484d", icon: "M4.5 7.5h7v6h-7zM6 7.5V5.5a2 2 0 0 1 4 0v2", gap: true },
  { id: "sources", label: "What MyDay reads", sub: "Each source and the permission behind it.", color: "#30d158", icon: "M8 2 3 4v4c0 3 2.2 5.2 5 6 2.8-.8 5-3 5-6V4L8 2Z" },
  { id: "devices", label: "Devices and sync", sub: "Your iPhone, your TV, and how your devices stay in step. No MyDay server in between.", color: "#0a84ff", icon: "M5 2.5h6v11H5zM7.5 11.5h1" },
  { id: "projects", label: "Projects", sub: "All work belongs to a project. Each one is your own or a client's.", color: "#4766d1", icon: "M5.5 7a2 2 0 1 0 0-4 2 2 0 0 0 0 4Zm5.5 0a2 2 0 1 0 0-4 2 2 0 0 0 0 4ZM2 13c0-2 1.6-3.5 3.5-3.5S9 11 9 13m-1.5-1.8c.6-1 1.9-1.7 3.5-1.7 1.9 0 3.5 1.5 3.5 3.5" },
  { id: "rules", label: "Rules", sub: "What gets sorted where. Checked top to bottom, first match wins, and changes apply to past time too.", color: "#5e5ce6", icon: "M3 4h10M3 8h6M3 12h8m2-5 2 1.5-2 1.5" },
  { id: "labeling", label: "Labeling", sub: "How MyDay decides, and when it asks you.", color: "#bf5af2", icon: "M3 8.5 6.5 12 13 4.5", gap: true },
  { id: "claude", label: "Claude", sub: "Ask Claude about your day. MyDay runs a small server on this computer that Claude talks to.", color: "#d97757", icon: "M8 2.5v11M2.5 8h11M4.1 4.1l7.8 7.8M11.9 4.1l-7.8 7.8" },
  { id: "privacy", label: "Privacy", sub: "What MyDay keeps, what it leaves alone, and what you share with the developer.", color: "#ff453a", icon: "M8 2.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11ZM4.2 4.2l7.6 7.6", gap: true },
  { id: "data", label: "Your data", sub: "One SQLite file on this computer. Yours to read, export or hand to Claude.", color: "#64d2ff", icon: "M3 4.5C3 3.7 5.2 3 8 3s5 .7 5 1.5S10.8 6 8 6 3 5.3 3 4.5Zm0 0v7c0 .8 2.2 1.5 5 1.5s5-.7 5-1.5v-7M3 8c0 .8 2.2 1.5 5 1.5S13 8.8 13 8" },
  { id: "updates", label: "Updates and about", sub: "Updates install themselves and keep your permissions.", color: "#8e8e93", icon: "M13 8a5 5 0 1 1-1.5-3.6M13 2.5V5h-2.5" },
  { id: "changelog", label: "Changelog", sub: "What changed in the last updates.", color: "#ff9f0a", icon: "M4 3.5h8v9H4zM6 6h4M6 8.5h4M6 11h2" },
];

/** Old places (the Settings window's panes and the gear menu's pages) and where they live now. */
const ALIASES: Record<string, SectionId> = {
  clients: "projects",
  "find-projects": "projects",
  play: "rules",
  excluded: "privacy",
  privacy: "claude",
  mcp: "claude",
  "connect-mcp": "claude",
  iphone: "devices",
  health: "devices",
  sync: "devices",
  tv: "devices",
};

export type Place = { section: SectionId; project: string | null; find: boolean; nonce: number };

/** "claude", "clients/Altavia", "find-projects": the section to land on, and what to do there. */
export function placeOf(raw: string): Place {
  const [head, ...rest] = raw.split("/");
  const section = (SECTIONS.some((s) => s.id === head) ? head : ALIASES[head]) as SectionId | undefined;
  let project: string | null = null;
  try {
    project = head === "clients" && rest.length ? decodeURIComponent(rest.join("/")) : null;
  } catch {
    project = null;
  }
  return { section: section ?? "general", project, find: head === "find-projects", nonce: Date.now() };
}

function Glyph({ d, size = 14 }: { d: string; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true">
      <path d={d} fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

function SectionBox({ s, children }: { s: Section; children: ReactNode }) {
  return (
    <section className="m-set-sec" id={`set-${s.id}`} data-sec={s.id}>
      <header className="m-set-sec-h">
        <span className="m-set-ico" style={{ background: s.color }}>
          <Glyph d={s.icon} size={16} />
        </span>
        <h2>{s.label}</h2>
        <p className="m-set-sub">{s.sub}</p>
      </header>
      {children}
    </section>
  );
}

export function SettingsPage({ place, unsure, onQuickCheck }: { place: Place | null; unsure?: number; onQuickCheck?: () => void }) {
  const [q, setQ] = useState("");
  const [on, setOn] = useState<SectionId>(place?.section ?? "general");
  const [empty, setEmpty] = useState<Set<SectionId>>(new Set());
  const body = useRef<HTMLDivElement>(null);
  // Permissions are the Mac's (Windows asks for none).
  const sections = isWindows ? SECTIONS.filter((s) => s.id !== "permissions") : SECTIONS;

  const jump = (id: SectionId, smooth = true) => {
    const el = document.getElementById(`set-${id}`);
    if (!el) return;
    el.scrollIntoView({ behavior: smooth ? "smooth" : "auto", block: "start" });
    setOn(id);
  };

  // Land on the asked-for place once the page has drawn.
  useEffect(() => {
    if (!place) return;
    const t = window.setTimeout(() => jump(place.section, false), 60);
    return () => window.clearTimeout(t);
  }, [place?.nonce]);

  // The section under the top of the window is the one lit in the sidebar.
  useEffect(() => {
    const onScroll = () => {
      const shown = sections.filter((s) => !document.getElementById(`set-${s.id}`)?.hidden);
      let cur: SectionId = (shown[0] ?? sections[0]).id;
      for (const s of shown) {
        const el = document.getElementById(`set-${s.id}`);
        if (el && el.getBoundingClientRect().top <= 160) cur = s.id;
      }
      if (window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 4) {
        const last = [...sections].reverse().find((s) => !document.getElementById(`set-${s.id}`)?.hidden);
        if (last) cur = last.id;
      }
      setOn(cur);
    };
    window.addEventListener("scroll", onScroll, { passive: true });
    return () => window.removeEventListener("scroll", onScroll);
  }, [sections]);

  // Search: hide every block whose words don't match, and sections left with nothing. Blocks
  // load on their own, so this runs again whenever the page's content changes.
  useLayoutEffect(() => {
    const root = body.current;
    if (!root) return;
    const run = () => {
      const needle = q.trim().toLowerCase();
      const gone = new Set<SectionId>();
      root.querySelectorAll<HTMLElement>(".m-set-sec").forEach((sec) => {
        const id = sec.dataset.sec as SectionId;
        const title = SECTIONS.find((s) => s.id === id)?.label.toLowerCase() ?? "";
        const blocks = sec.querySelectorAll<HTMLElement>(":scope > .m-set-blk");
        let any = !needle || title.includes(needle);
        blocks.forEach((b) => {
          const hit = !needle || title.includes(needle) || (b.textContent ?? "").toLowerCase().includes(needle);
          if (b.hidden === hit) b.hidden = !hit;
          any ||= hit;
        });
        if (sec.hidden === any) sec.hidden = !any;
        if (!any) gone.add(id);
      });
      setEmpty((prev) => (prev.size === gone.size && [...gone].every((x) => prev.has(x)) ? prev : gone));
      window.dispatchEvent(new Event("scroll"));
    };
    run();
    if (!q.trim()) return;
    const mo = new MutationObserver(() => mo && run());
    mo.observe(root, { childList: true, subtree: true, characterData: true });
    return () => mo.disconnect();
  }, [q]);

  const nothing = q.trim() !== "" && empty.size === sections.length;

  return (
    <div className="m-set mset">
      <aside className="m-set-side">
        {/* MyDay is in beta: said here, above the title, not in the top bar (Ayadi, Dec 11). */}
        <span className="m-set-beta">Beta</span>
        <h1 className="m-set-title">Settings</h1>
        <div className="m-set-search">
          <Glyph d="M7 2.5a4.5 4.5 0 1 0 0 9 4.5 4.5 0 0 0 0-9Zm3.3 7.8 3.2 3.2" />
          <input
            type="search"
            placeholder="Search settings"
            aria-label="Search settings"
            value={q}
            onChange={(e) => {
              setQ(e.target.value);
              window.scrollTo({ top: 0 });
            }}
          />
        </div>
        <nav className="m-set-nav" aria-label="Settings sections">
          {sections.map((s) => (
            <div key={s.id} className={s.gap ? "gap" : ""}>
              <button className={`${on === s.id ? "on" : ""}${empty.has(s.id) ? " dim" : ""}`} onClick={() => jump(s.id)} disabled={empty.has(s.id)}>
                <span className="m-set-ico" style={{ background: s.color }}>
                  <Glyph d={s.icon} />
                </span>
                {s.label}
              </button>
            </div>
          ))}
        </nav>
      </aside>
      <div className="m-set-body" ref={body}>
        {nothing && <p className="m-set-none">No setting matches “{q.trim()}”.</p>}
        {sections.map((s) => (
          <SectionBox key={s.id} s={s}>
            {s.id === "general" && <GeneralSection />}
            {s.id === "plan" && <PlanSection />}
            {s.id === "permissions" && (
              <div className="m-set-blk">
                <div className="m-set-card">
                  <PermissionsSection />
                </div>
              </div>
            )}
            {s.id === "sources" && <SourcesSection onPhone={() => jump("devices")} />}
            {s.id === "devices" && <DevicesSection />}
            {s.id === "projects" && <ProjectsSection project={place?.section === "projects" ? place.project : null} find={place?.find ? place.nonce : 0} />}
            {s.id === "rules" && <RulesSection />}
            {s.id === "labeling" && <LabelingSection unsure={unsure} onQuickCheck={onQuickCheck} />}
            {s.id === "claude" && <ClaudeSection />}
            {s.id === "privacy" && <PrivacySection />}
            {s.id === "data" && <DataSection />}
            {s.id === "changelog" && <ChangelogSection />}
            {s.id === "updates" && <UpdatesSection />}
          </SectionBox>
        ))}
      </div>
    </div>
  );
}
