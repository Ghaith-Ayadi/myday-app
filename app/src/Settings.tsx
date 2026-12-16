import { THIS_MAC, isWindows } from "./platform";
import { useEffect, useMemo, useRef, useState } from "react";
import { api, type Client, type Conditions, type Excluded, type PlayRule, type Rule, type Status, type Summary, type UpdateState } from "./api";
import { AppIcon } from "./App";
import { invalidateProjects, ProjectMark, SiteAvatar } from "./md/ui";
import { md, type CategoryRuleView, type ProjectKind } from "./md/api";
import { ProjectsSheet } from "./md/ProjectsStep";

/* Settings panes shared by Settings (a page of the main window, src/md/settings): grouped rows in
   the manner of macOS System Settings. */

/* ---------- building blocks ---------- */

export function Group({ title, note, children }: { title?: React.ReactNode; note?: React.ReactNode; children: React.ReactNode }) {
  return (
    <section className="grp">
      {title && <h2>{title}</h2>}
      <div className="grp-box">{children}</div>
      {note && <p className="grp-note">{note}</p>}
    </section>
  );
}

export function Row({ label, hint, children, lead }: { label: React.ReactNode; hint?: React.ReactNode; children?: React.ReactNode; lead?: React.ReactNode }) {
  return (
    <div className="grow">
      {lead}
      <div className="grow-l">
        <span>{label}</span>
        {hint && <span className="grow-hint">{hint}</span>}
      </div>
      {children && <div className="grow-r">{children}</div>}
    </div>
  );
}

export function Toggle({ on, onChange, disabled }: { on: boolean; onChange: (v: boolean) => void; disabled?: boolean }) {
  return (
    <button role="switch" aria-checked={on} disabled={disabled} className={`switch ${on ? "on" : ""}`} onClick={() => onChange(!on)}>
      <i />
    </button>
  );
}

export function useStatus() {
  const [s, setS] = useState<Status | null>(null);
  useEffect(() => {
    let alive = true;
    const load = () => api.status().then((x) => alive && setS(x));
    load();
    const id = window.setInterval(load, 2000);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, []);
  return s;
}

/** What MyDay has seen in the last 7 days: the vocabulary for rule suggestions. */
function useSeen() {
  const [seen, setSeen] = useState<Summary | null>(null);
  useEffect(() => {
    const end = Date.now();
    api.summary(end - 7 * 86_400_000, end, 1).then(setSeen);
  }, []);
  return seen;
}

/* ---------- panes ---------- */

/** `find` changes each time something asks to open Find my projects (What's new, a deep link). */
export function Clients({ focus, find }: { focus?: { name: string } | null; find?: number }) {
  const [view, setView] = useState<{ rules: Rule[]; clients: Client[]; default_client: number | null } | null>(null);
  const [catRules, setCatRules] = useState<CategoryRuleView[]>([]);
  const [renaming, setRenaming] = useState<number | null>(null);
  const [deleting, setDeleting] = useState<number | null>(null);
  const [open, setOpen] = useState<number | null>(null);
  const [flash, setFlash] = useState<number | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [finding, setFinding] = useState(false);
  const seen = useSeen();
  const [adding, setAdding] = useState(false);
  const [newName, setNewName] = useState("");
  const [newKind, setNewKind] = useState<ProjectKind>("personal");
  const [focusName, setFocusName] = useState<string | null>(null);
  useEffect(() => {
    if (find) setFinding(true);
  }, [find]);
  const load = () => {
    // The day, week and month views keep project looks in a shared cache: drop it so they follow.
    invalidateProjects();
    // Rules made in Rules or by an assistant over MCP name the project too: count and show them
    // here, so a project they made doesn't read "No rules yet" (a tester's Client, Product, Tooling).
    md.listCategoryRules().then(setCatRules).catch(() => setCatRules([]));
    return api.listRules().then(setView);
  };
  const setKind = async (c: Client, kind: ProjectKind) => {
    try {
      setErr(null);
      await md.projectOp({ op: "kind", name: c.name, kind });
    } catch (e) {
      setErr(String(e));
    }
    load();
  };
  useEffect(() => {
    load();
    // Slack workspace icons for clients without a logo, then show them.
    api.fillSlackLogos().then(load);
  }, []);
  // Landing on a project from another window: scroll to it and light it up for a moment.
  const want = focusName ?? focus?.name ?? null;
  const focusId = want && view ? view.clients.find((c) => c.name.toLowerCase() === want.toLowerCase())?.id ?? null : null;
  useEffect(() => {
    if (focusId === null) return;
    setFlash(focusId);
    document.getElementById(`client-${focusId}`)?.scrollIntoView({ block: "center", behavior: "smooth" });
    const t = window.setTimeout(() => setFlash(null), 1800);
    return () => window.clearTimeout(t);
  }, [focus, focusName, focusId]);
  const rename = async (c: Client, to: string) => {
    setRenaming(null);
    const name = to.trim();
    if (!name || name === c.name) return;
    try {
      setErr(null);
      await md.projectOp({ op: "rename", name: c.name, newName: name });
    } catch (e) {
      setErr(/UNIQUE/i.test(String(e)) ? `There is already a project called ${name}.` : String(e));
    }
    load();
  };
  const remove = async (c: Client) => {
    setDeleting(null);
    try {
      setErr(null);
      await md.projectOp({ op: "delete", name: c.name });
    } catch (e) {
      setErr(String(e));
    }
    load();
  };
  if (!view) return null;
  const rulesOf = (id: number) => view.rules.filter((r) => r.client_id === id);
  const catRulesOf = (c: Client) => catRules.filter((r) => r.project === c.name);
  const addProject = async () => {
    const name = newName.trim();
    if (!name) return;
    if (view.clients.some((c) => c.name.toLowerCase() === name.toLowerCase())) {
      setErr(`There is already a project called ${name}.`);
      return;
    }
    try {
      setErr(null);
      // Just the project: rules come later, from its row, from Rules, or from fixing a card.
      await md.projectOp({ op: "add", name });
      if (newKind !== "personal") await md.projectOp({ op: "kind", name, kind: newKind });
      setAdding(false);
      setNewName("");
      setNewKind("personal");
    } catch (e) {
      setErr(String(e));
    }
    await load();
    setFocusName(name);
  };
  // A click anywhere on a project's row opens its rules, except on the row's own controls.
  const toggle = (e: React.MouseEvent, id: number) => {
    if ((e.target as HTMLElement).closest("button, input, label, select, a, .mark-pop")) return;
    setOpen((o) => (o === id ? null : id));
  };
  return (
    <>
      {finding && (
        <ProjectsSheet
          existing={view.clients.map((c) => c.name)}
          onClose={(changed) => {
            setFinding(false);
            if (changed) load();
          }}
        />
      )}
      <Group>
        <Row label="Add a project" hint="Name it and say whether it's yours or a client's. Rules can come later.">
          {!adding && (
            <button className="btn" onClick={() => setAdding(true)}>
              Add a project
            </button>
          )}
        </Row>
        {adding && (
          <div className="rule-form add-project">
            <div className="cond">
              <input
                className="field"
                placeholder="Project name"
                autoFocus
                value={newName}
                onChange={(e) => setNewName(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") addProject();
                  else if (e.key === "Escape") setAdding(false);
                }}
              />
              <span className="m-set-seg" role="radiogroup" aria-label="The project is">
                {(["personal", "client"] as const).map((k) => (
                  <button key={k} role="radio" aria-checked={newKind === k} className={newKind === k ? "on" : ""} onClick={() => setNewKind(k)}>
                    {k === "personal" ? "Personal" : "Client"}
                  </button>
                ))}
              </span>
              <button className="btn" disabled={!newName.trim()} onClick={addProject}>
                Add project
              </button>
              <button
                className="btn ghost"
                onClick={() => {
                  setAdding(false);
                  setErr(null);
                }}
              >
                Cancel
              </button>
            </div>
          </div>
        )}
        <Row label="Find my projects" hint={`Suggests projects from the last 4 weeks on ${THIS_MAC}: browser profiles, Slack and Notion workspaces, repos.`}>
          <button className="btn" onClick={() => setFinding(true)}>
            Find my projects
          </button>
        </Row>
      </Group>
      <Group note={err ?? "Click a project to see its rules. Click its mark to add or remove a logo, and double-click its name to rename it; its rules and past time follow. The bin deletes a project and its rules."}>
        {view.clients.length === 0 && <Row label="No projects yet" hint="Add one above, or let MyDay find them." />}
        {view.clients.map((c) => {
          const own = rulesOf(c.id);
          const more = catRulesOf(c);
          // Counted together; `rules` below is the sum, for the row's count and the delete note.
          const rules = { length: own.length + more.length };
          const isOpen = open === c.id;
          return (
            <div key={c.id} id={`client-${c.id}`} className={`client-row${flash === c.id ? " flash" : ""}${isOpen ? " open" : ""}`} onClick={(e) => toggle(e, c.id)}>
              <Row
                label={
                  renaming === c.id ? (
                    <input
                      className="field client-name-in"
                      defaultValue={c.name}
                      autoFocus
                      onFocus={(e) => e.target.select()}
                      onBlur={(e) => rename(c, e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                        else if (e.key === "Escape") setRenaming(null);
                      }}
                    />
                  ) : (
                    <span className="client-name" title="Double-click to rename" onDoubleClick={() => setRenaming(c.id)}>
                      {c.name}
                    </span>
                  )
                }
                hint={
                  <span className="rules-count">
                    <span className="chev" aria-hidden="true">
                      {isOpen ? "▾" : "▸"}
                    </span>
                    {rules.length === 0 ? "No rules yet" : `${rules.length} rule${rules.length === 1 ? "" : "s"}`}
                  </span>
                }
                lead={<ClientMark client={c} onChange={load} />}
              >
                <span className="m-set-seg" role="radiogroup" aria-label={`${c.name} is`}>
                  {(["personal", "client"] as const).map((k) => (
                    <button key={k} role="radio" aria-checked={(c.kind ?? "personal") === k} className={(c.kind ?? "personal") === k ? "on" : ""} onClick={() => setKind(c, k)}>
                      {k === "personal" ? "Personal" : "Client"}
                    </button>
                  ))}
                </span>
                {!c.logo && <ClientLook client={c} onChange={load} />}
                {deleting === c.id ? (
                  <span className="del-confirm">
                    <button className="btn danger" onClick={() => remove(c)}>
                      Delete {c.name}
                    </button>
                    <button className="btn ghost" onClick={() => setDeleting(null)}>
                      Keep
                    </button>
                  </span>
                ) : (
                  <button className="btn ghost m-set-iconbtn" aria-label={`Delete ${c.name}`} title="Delete project" onClick={() => setDeleting(c.id)}>
                    <BinIcon />
                  </button>
                )}
              </Row>
              {deleting === c.id && (
                <p className="grp-note del-note">
                  {rules.length > 0 ? `Its ${rules.length} rule${rules.length === 1 ? "" : "s"} go too. ` : ""}Past time isn't deleted: MyDay sorts it again without {c.name}.
                </p>
              )}
              {isOpen && <ClientRules client={c} rules={own} more={more} seen={seen} onChange={load} />}
            </div>
          );
        })}
      </Group>
      <Group title="Everything else">
        <Row label="Time no rule matches" hint="Play time never counts toward a project.">
          <select
            className="select"
            value={view.default_client ?? ""}
            onChange={async (e) => {
              await api.setDefaultClient(e.target.value === "" ? null : Number(e.target.value));
              load();
            }}
          >
            <option value="">Unassigned</option>
            {view.clients.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name}
              </option>
            ))}
          </select>
        </Row>
      </Group>
    </>
  );
}

function BinIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M2.5 4h11M6.5 4V2.5h3V4M4 4l.7 9.5h6.6L12 4M6.8 6.5v4.5M9.2 6.5v4.5" />
    </svg>
  );
}

/** One project's rules, shown under its row: remove any, or add one. */
function ClientRules({ client, rules, more = [], seen, onChange }: { client: Client; rules: Rule[]; more?: CategoryRuleView[]; seen: Summary | null; onChange: () => void }) {
  const [cond, setCond] = useState<{ when: Conditions; label: string } | null>(null);
  const [formKey, setFormKey] = useState(0);
  const [err, setErr] = useState<string | null>(null);
  const add = async () => {
    if (!cond) return;
    try {
      setErr(null);
      await api.addRule(client.name, cond.when, cond.label);
      setCond(null);
      setFormKey((k) => k + 1);
    } catch (e) {
      setErr(String(e));
    }
    onChange();
  };
  return (
    <div className="client-rules">
      {more.map((r) => (
        <div key={r.id} className="client-rule">
          <span>{r.label}</span>
          <button
            className="icon-btn"
            aria-label="Remove rule"
            title="Remove rule"
            onClick={async () => {
              await md.removeCategoryRule(r.id);
              onChange();
            }}
          >
            ×
          </button>
        </div>
      ))}
      {rules.length + more.length === 0 && <p className="client-rules-empty">No rules yet. MyDay puts time here when a rule says so, or when you move a card here.</p>}
      {rules.map((r) => (
        <div key={r.id} className="client-rule">
          <span>{r.label || describe(r)}</span>
          <button
            className="icon-btn"
            aria-label="Remove rule"
            title="Remove rule"
            onClick={async () => {
              await api.removeRule(r.id);
              onChange();
            }}
          >
            ×
          </button>
        </div>
      ))}
      <div className="client-rule-add" key={formKey}>
        <span className="verb">Time counts when</span>
        <ConditionInput seen={seen} onChange={setCond} />
        <button className="btn" disabled={!cond} onClick={add}>
          Add rule
        </button>
      </div>
      {err && (
        <p className="grp-note" role="alert" style={{ color: "var(--red, #d33)" }}>
          {err}
        </p>
      )}
    </div>
  );
}

/** Reads a picked image as a square 88 px PNG data: URL. A blob: URL can't load here: the app's
 *  CSP allows images only from the app itself and data: URLs, so the picture never loaded. */
function readLogo(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(new Error("Couldn't read that file."));
    reader.onload = () => {
      const img = new Image();
      img.onerror = () => reject(new Error("That file isn't an image MyDay can read. Try a PNG or JPEG."));
      img.onload = () => {
        const size = 88;
        const canvas = document.createElement("canvas");
        canvas.width = canvas.height = size;
        const ctx = canvas.getContext("2d");
        if (!ctx) return reject(new Error("Couldn't read that file."));
        const side = Math.min(img.width, img.height);
        ctx.drawImage(img, (img.width - side) / 2, (img.height - side) / 2, side, side, 0, 0, size, size);
        resolve(canvas.toDataURL("image/png"));
      };
      img.src = String(reader.result);
    };
    reader.readAsDataURL(file);
  });
}

const saveLook = (client: Client, patch: Partial<{ logo: string | null; icon: string | null; color: string | null }>) =>
  api.setClientLook(client.id, { logo: client.logo ?? null, icon: client.icon ?? null, color: client.color ?? null, ...patch });

/** The project's mark. With a logo: hover shows a bin, a click asks to remove it. Without: hover
 *  shows +, a click picks an image. */
function ClientMark({ client, onChange }: { client: Client; onChange: () => void }) {
  const [confirming, setConfirming] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const pick = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    try {
      setErr(null);
      await saveLook(client, { logo: await readLogo(file) });
      onChange();
    } catch (x) {
      setErr(x instanceof Error ? x.message : String(x));
    }
  };
  useEffect(() => {
    if (!confirming) return;
    const away = (e: MouseEvent) => {
      if (!(e.target as HTMLElement).closest(`#mark-${client.id}`)) setConfirming(false);
    };
    window.addEventListener("mousedown", away);
    return () => window.removeEventListener("mousedown", away);
  }, [confirming, client.id]);
  const plus = (
    <svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
      <path d="M8 3v10M3 8h10" />
    </svg>
  );
  return (
    <span className="mark-wrap" id={`mark-${client.id}`}>
      {client.logo ? (
        <button className="mark-btn" aria-label={`Remove the logo of ${client.name}`} title="Remove logo" onClick={() => setConfirming((v) => !v)}>
          <ProjectMark name={client.name} info={client} size={28} />
          <span className="mark-over">
            <BinIcon />
          </span>
        </button>
      ) : (
        <label className="mark-btn" aria-label={`Add a logo to ${client.name}`} title="Add a logo">
          <ProjectMark name={client.name} info={client} size={28} />
          <span className="mark-over">{plus}</span>
          <input type="file" accept="image/*" hidden onChange={pick} />
        </label>
      )}
      {confirming && (
        <span className="mark-pop" role="dialog" aria-label="Remove logo">
          <button
            className="btn danger"
            onClick={async () => {
              setConfirming(false);
              await saveLook(client, { logo: null });
              onChange();
            }}
          >
            Remove logo
          </button>
          <button className="btn ghost" onClick={() => setConfirming(false)}>
            Keep
          </button>
        </span>
      )}
      {err && (
        <span className="mark-pop mark-err" role="alert" onClick={() => setErr(null)}>
          {err}
        </span>
      )}
    </span>
  );
}

/** Icon and color, for a project with no logo. */
function ClientLook({ client, onChange }: { client: Client; onChange: () => void }) {
  return (
    <div className="look">
      <input
        className="field icon-in"
        placeholder={client.name.charAt(0).toUpperCase()}
        defaultValue={client.icon ?? ""}
        maxLength={2}
        title="Icon: an emoji or up to two letters"
        onBlur={async (e) => {
          if (e.target.value === (client.icon ?? "")) return;
          await saveLook(client, { icon: e.target.value || null });
          onChange();
        }}
      />
      <input
        className="swatch"
        type="color"
        value={client.color ?? "#3d7be0"}
        title="Color"
        onChange={async (e) => {
          await saveLook(client, { color: e.target.value });
          onChange();
        }}
      />
    </div>
  );
}

type Field = "domain" | "app" | "account" | "project" | "title";
const FIELDS: { id: Field; label: string; verb: string }[] = [
  { id: "domain", label: "Website", verb: "is" },
  // Mac apps only: an iPhone app is changed from its row in a day's breakdown (a tester looked here for TikTok).
  { id: "app", label: "Mac app", verb: "is" },
  { id: "account", label: "Account", verb: "is" },
  { id: "project", label: "Folder", verb: "is in" },
  { id: "title", label: "Window title", verb: "contains" },
];

/** Suggestions for a field, from what was seen this week: [value stored, text shown]. */
function suggestions(seen: Summary | null, field: Field): [string, string][] {
  if (!seen) return [];
  switch (field) {
    case "domain":
      return seen.sites.map((s) => [s.key, s.name]);
    case "app":
      return seen.apps.map((a) => [a.key, a.name]);
    case "account":
      return seen.accounts.map((a) => [a.key.slice(a.key.indexOf("|") + 1), `${a.name} (${a.app ?? "app"})`]);
    case "project":
      return seen.projects.map((p) => [p.key, p.key.replace(/^\/Users\/[^/]+/, "~")]);
    default:
      return [];
  }
}

/** Picks a field and a value; resolves the shown text back to the stored value. */
function ConditionInput({ seen, onChange }: { seen: Summary | null; onChange: (c: { when: Conditions; label: string } | null) => void }) {
  const [field, setField] = useState<Field>("domain");
  const [text, setText] = useState("");
  const options = useMemo(() => suggestions(seen, field), [seen, field]);
  useEffect(() => {
    const t = text.trim();
    if (!t) return onChange(null);
    const hit = options.find(([, shown]) => shown === t);
    let value = hit ? hit[0] : t;
    if (field === "project") value = value.replace(/^~/, "/Users/" + (seen?.projects[0]?.key.split("/")[2] ?? ""));
    if (field === "domain") value = value.replace(/^https?:\/\//, "").replace(/^www\./, "").split("/")[0].toLowerCase();
    const f = FIELDS.find((x) => x.id === field)!;
    onChange({ when: { [field]: value }, label: `${f.label} ${f.verb} ${hit ? hit[1] : t}` });
  }, [field, text, options]);
  const listId = `opts-${field}`;
  return (
    <div className="cond">
      <select
        className="select"
        value={field}
        onChange={(e) => {
          setField(e.target.value as Field);
          setText("");
        }}
      >
        {FIELDS.map((f) => (
          <option key={f.id} value={f.id}>
            {f.label}
          </option>
        ))}
      </select>
      <span className="verb">{FIELDS.find((f) => f.id === field)!.verb}</span>
      <input
        className="field"
        list={listId}
        value={text}
        placeholder={field === "title" ? "text in the title" : "pick or type"}
        onChange={(e) => setText(e.target.value)}
      />
      <datalist id={listId}>
        {options.map(([v, shown]) => (
          <option key={v} value={shown} />
        ))}
      </datalist>
      {field === "app" && (
        // The week's apps with their logos: easier to spot than a name in a list.
        <div className="cond-apps" role="listbox" aria-label="Apps this week">
          {options
            .filter(([, shown]) => !text.trim() || shown.toLowerCase().includes(text.trim().toLowerCase()))
            .slice(0, 12)
            .map(([v, shown]) => (
              <button type="button" key={v} className={`cond-app ${text === shown ? "on" : ""}`} role="option" aria-selected={text === shown} onClick={() => setText(shown)} title={shown}>
                <AppIcon bundleId={v} name={shown} />
                <span>{shown}</span>
              </button>
            ))}
        </div>
      )}
      {field === "project" && (
        <button
          type="button"
          className="btn ghost"
          onClick={async () => {
            const f = await md.chooseFolder().catch(() => null);
            if (f) setText(f);
          }}
        >
          Choose…
        </button>
      )}
    </div>
  );
}

export function RulesPane() {
  const seen = useSeen();
  const [view, setView] = useState<{ rules: Rule[]; clients: Client[]; default_client: number | null } | null>(null);
  const [cond, setCond] = useState<{ when: Conditions; label: string } | null>(null);
  const [client, setClient] = useState("");
  const [newClient, setNewClient] = useState("");
  const [formKey, setFormKey] = useState(0);
  const load = () => api.listRules().then(setView);
  useEffect(() => {
    load();
  }, []);
  if (!view) return null;
  const target = client === "__new" ? newClient.trim() : client;
  const add = async () => {
    if (!cond || !target) return;
    await api.addRule(target, cond.when, cond.label);
    setFormKey((k) => k + 1);
    setCond(null);
    setNewClient("");
    load();
  };
  return (
    <>
      <Group title="New rule" note="New rules go on top, so a specific rule beats an older general one.">
        <div className="rule-form" key={formKey}>
          <ConditionInput seen={seen} onChange={setCond} />
          <div className="cond">
            <span className="verb">goes to</span>
            <select className="select" value={client} onChange={(e) => setClient(e.target.value)}>
              <option value="" disabled>
                Project…
              </option>
              {view.clients.map((c) => (
                <option key={c.id} value={c.name}>
                  {c.name}
                </option>
              ))}
              <option value="__new">New project…</option>
            </select>
            {client === "__new" && <input className="field" placeholder="Project name" value={newClient} onChange={(e) => setNewClient(e.target.value)} />}
            <button className="btn" disabled={!cond || !target} onClick={add}>
              Add rule
            </button>
          </div>
        </div>
      </Group>
      <Group title="Rules" note="Checked top to bottom; the first match wins. Changes apply to all past time too.">
        {view.rules.length === 0 && <Row label="No rules yet" />}
        {view.rules.length > 0 && (
          <RuleList
            rules={view.rules}
            clients={view.clients}
            onPlace={async (id, to) => {
              // Show the new order at once; the database follows.
              setView((v) => {
                if (!v) return v;
                const rules = [...v.rules];
                const i = rules.findIndex((r) => r.id === id);
                rules.splice(to, 0, ...rules.splice(i, 1));
                return { ...v, rules };
              });
              await api.placeRule(id, to);
              load();
            }}
            onRemove={async (id) => { await api.removeRule(id); load(); }}
          />
        )}
      </Group>
    </>
  );
}


const RULE_APPS = ["Google Chrome", "Chrome", "Claude", "Slack"];

/** A rule's label without what its leading app icon already says ("… in Google Chrome", "Slack workspace …", "Folder …"). */
export function ruleText(r: Rule) {
  let s = r.label || describe(r);
  if (r.app) {
    s = s.replace(/ in (Google Chrome|Chrome|Claude|Slack)$/, "");
    const app = RULE_APPS.find((a) => s.startsWith(a + " ") && s !== a);
    if (app) s = s.slice(app.length + 1).replace(/^./, (c) => c.toUpperCase());
  }
  if (r.project?.startsWith("/")) s = s.replace(/^Folder /, "");
  return s;
}

const RuleGlyph = ({ d }: { d: string }) => (
  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <path d={d} />
  </svg>
);
const FOLDER_D = "M3 7.5A1.5 1.5 0 0 1 4.5 6H9l2 2h8.5A1.5 1.5 0 0 1 21 9.5v8a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z";
const TITLE_D = "M5 6h14M12 6v13";

/** What a rule looks at: the app's icon, else the site's, else a folder or a title glyph. */
function RuleLead({ r }: { r: Rule }) {
  let el: React.ReactNode;
  if (r.app) el = <AppIcon bundleId={r.app} name={r.app} />;
  else if (r.project?.startsWith("/")) el = <RuleGlyph d={FOLDER_D} />;
  else if (r.domain) el = <SiteAvatar domain={r.domain} size={18} />;
  else el = <RuleGlyph d={TITLE_D} />;
  return <span className="rule-lead">{el}</span>;
}

const BIN = (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <path d="M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V4h6v3" />
  </svg>
);
const GRIP = (
  <svg width="10" height="14" viewBox="0 0 10 16" fill="currentColor" aria-hidden="true">
    <circle cx="2.5" cy="2.5" r="1.4" /><circle cx="7.5" cy="2.5" r="1.4" />
    <circle cx="2.5" cy="8" r="1.4" /><circle cx="7.5" cy="8" r="1.4" />
    <circle cx="2.5" cy="13.5" r="1.4" /><circle cx="7.5" cy="13.5" r="1.4" />
  </svg>
);

/**
 * The rules in checked order, one line each. Hovering a row shows a grip on its left, as in Notion:
 * drag it to move the rule (a line shows where it lands), or focus it and use the arrow keys.
 */
export function RuleList({ rules, clients, onPlace, onRemove }: { rules: Rule[]; clients: Client[]; onPlace: (id: number, to: number) => void; onRemove: (id: number) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<{ id: number; from: number; slot: number } | null>(null);
  // The gap the pointer is nearest: 0 is above the first row, rules.length below the last.
  const slotAt = (y: number) => {
    const rows = [...(box.current?.querySelectorAll<HTMLElement>(".rule-line") ?? [])];
    const i = rows.findIndex((el) => {
      const r = el.getBoundingClientRect();
      return y < r.top + r.height / 2;
    });
    return i === -1 ? rows.length : i;
  };
  const start = (e: React.PointerEvent, id: number, from: number) => {
    if (e.button !== 0) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    setDrag({ id, from, slot: from });
  };
  const move = (e: React.PointerEvent) => {
    if (!drag) return;
    const slot = slotAt(e.clientY);
    if (slot !== drag.slot) setDrag({ ...drag, slot });
  };
  const end = () => {
    if (!drag) return;
    // Dropping into the gap just above or below itself leaves the rule where it was.
    const to = drag.slot > drag.from ? drag.slot - 1 : drag.slot;
    setDrag(null);
    if (to !== drag.from) onPlace(drag.id, to);
  };
  const lineAt = drag && drag.slot !== drag.from && drag.slot !== drag.from + 1 ? drag.slot : null;
  return (
    <div ref={box} className={`rule-list${drag ? " dragging" : ""}`} onPointerMove={move} onPointerUp={end} onPointerCancel={() => setDrag(null)}>
      {rules.map((r, i) => {
        const text = ruleText(r);
        return (
          <div key={r.id} className={`rule-line${drag?.id === r.id ? " lifted" : ""}${lineAt === i ? " drop-above" : ""}${lineAt === rules.length && i === rules.length - 1 ? " drop-below" : ""}`}>
            <button
              className="rule-grip"
              aria-label={`Move rule ${i + 1}. Drag, or use the up and down arrow keys.`}
              title="Drag to move"
              onPointerDown={(e) => start(e, r.id, i)}
              onKeyDown={(e) => {
                if (e.key === "ArrowUp" && i > 0) { e.preventDefault(); onPlace(r.id, i - 1); }
                if (e.key === "ArrowDown" && i < rules.length - 1) { e.preventDefault(); onPlace(r.id, i + 1); }
              }}
            >
              {GRIP}
            </button>
            <span className="rule-num">{i + 1}</span>
            <RuleLead r={r} />
            <span className="rule-m" title={r.label || text}>{text}</span>
            <span className="rule-chip">
              <ProjectMark name={r.client} info={clients.find((c) => c.name === r.client)} size={14} />
              <span>{r.client}</span>
            </span>
            <button className="icon-btn rule-bin" aria-label="Remove rule" title="Remove rule" onClick={() => onRemove(r.id)}>
              {BIN}
            </button>
          </div>
        );
      })}
    </div>
  );
}

function describe(c: Conditions) {
  return Object.entries(c)
    .filter(([k, v]) => v && ["app", "domain", "account", "project", "title"].includes(k))
    .map(([k, v]) => `${k} ${v}`)
    .join(", ");
}

export function PlayPane() {
  const seen = useSeen();
  const [rules, setRules] = useState<PlayRule[] | null>(null);
  const [cond, setCond] = useState<{ when: Conditions; label: string } | null>(null);
  const [formKey, setFormKey] = useState(0);
  const load = () => api.listPlay().then(setRules);
  useEffect(() => {
    load();
  }, []);
  if (!rules) return null;
  return (
    <>
      <Group title="Counts as play" note="Play is shown apart from work and never counts toward a project.">
        {rules.length === 0 && <Row label="Nothing counts as play" />}
        {rules.map((r) => (
          <Row key={r.id} label={r.label || describe(r)}>
            <button className="icon-btn" aria-label="Remove" onClick={async () => { await api.removePlay(r.id); load(); }}>×</button>
          </Row>
        ))}
      </Group>
      <Group title="Add">
        <div className="rule-form" key={formKey}>
          <div className="cond-line">
            <ConditionInput seen={seen} onChange={setCond} />
            <button
              className="btn"
              disabled={!cond}
              onClick={async () => {
                if (!cond) return;
                await api.addPlay(cond.when, cond.label.replace(/^Website is /, ""));
                setFormKey((k) => k + 1);
                setCond(null);
                load();
              }}
            >
              Add
            </button>
          </div>
        </div>
      </Group>
    </>
  );
}

export function ExcludedPane() {
  const [list, setList] = useState<Excluded[] | null>(null);
  const [site, setSite] = useState("");
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => {
    api.excludedApps().then(setList);
  }, []);
  if (!list) return null;
  const apps = list.filter((e) => !e.bundle_id.startsWith("site:"));
  const sites = list.filter((e) => e.bundle_id.startsWith("site:"));
  const addSite = async () => {
    const typed = site.trim();
    if (!typed) return;
    setErr(null);
    try {
      setList(await api.setExcluded(`site:${typed}`, typed, true));
      setSite("");
    } catch (e) {
      setErr(String(e));
    }
  };
  return (
    <>
      <Group title="Apps" note="To stop recording an app, use ⋯ on its row in the popover. Time recorded before stays until you delete it.">
        {apps.length === 0 && <Row label="Every app is recorded" />}
        {apps.map((e) => (
          <Row key={e.bundle_id} label={e.name} hint={e.bundle_id} lead={<AppIcon bundleId={e.bundle_id} name={e.name} />}>
            <button className="btn ghost" onClick={async () => setList(await api.setExcluded(e.bundle_id, e.name, false))}>
              Record again
            </button>
          </Row>
        ))}
      </Group>
      <Group
        title="Websites"
        note="MyDay skips these entirely, even in a normal window: no time, title, address, screenshot or screen text. Subdomains count too. Firefox shows MyDay no addresses, so exclude Firefox itself if you need to."
      >
        {sites.map((e) => (
          <Row key={e.bundle_id} label={e.name} lead={<SiteAvatar domain={e.name} size={22} />}>
            <button className="btn ghost" onClick={async () => setList(await api.setExcluded(e.bundle_id, e.name, false))}>
              Record again
            </button>
          </Row>
        ))}
        <div className="grow">
          <div className="grow-l">
            <input
              className="field"
              placeholder="Add a website, like youtube.com"
              value={site}
              spellCheck={false}
              autoCapitalize="off"
              autoCorrect="off"
              onChange={(e) => {
                setSite(e.target.value);
                setErr(null);
              }}
              onKeyDown={(e) => e.key === "Enter" && addSite()}
            />
            {err && <span className="grow-hint" style={{ color: "var(--danger, #d33)" }}>{err}</span>}
          </div>
          <div className="grow-r">
            <button className="btn" disabled={!site.trim()} onClick={addSite}>
              Add
            </button>
          </div>
        </div>
      </Group>
    </>
  );
}

export function DataPane() {
  const status = useStatus();
  return (
    <>
      <Group note="Plain SQLite: sessions, breaks, projects, rules. Readable with sqlite3, or by Claude.">
        <Row label="Database" hint={<code className="path">{status?.db_path ?? ""}</code>}>
          <button className="btn ghost" onClick={() => api.revealDatabase()}>
            {isWindows ? "Show in Explorer" : "Show in Finder"}
          </button>
        </Row>
      </Group>
      <HelpImprove />
    </>
  );
}

/** Data you can send us to improve MyDay: files in Downloads, cleaned by your own AI first. */
function HelpImprove() {
  const [days, setDays] = useState(28);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const run = async () => {
    setBusy(true);
    setErr(null);
    try {
      setSaved(await md.exportData(days));
    } catch (e) {
      setErr(typeof e === "string" ? e : e instanceof Error ? e.message : "Could not save the files.");
    }
    setBusy(false);
  };
  return (
    <Group title={<span style={{ textTransform: "none" }}>Help improve MyDay</span>} note="Nothing leaves your Mac. You get one CSV file, clean it with your own AI using the instructions at the top, and send it yourself.">
      <Row
        label="Export my data"
        hint={err ?? (saved ? `Saved to Downloads › ${saved.split("/").filter(Boolean).pop()}` : "App names, window titles and how MyDay labeled them. No web addresses, screenshots or messages.")}
      >
        <select className="select" value={days} onChange={(e) => setDays(Number(e.target.value))} aria-label="Range">
          {[28, 14, 7].map((d) => (
            <option key={d} value={d}>
              Last {d} days
            </option>
          ))}
        </select>
        <button className="btn" disabled={busy} onClick={run}>
          {busy ? "Saving…" : "Export"}
        </button>
      </Row>
      <Row label="I want to contribute more" hint="Sort 50 moments of your days. Takes about 10 minutes.">
        <button className="btn" onClick={() => md.openContribute()}>
          Start
        </button>
      </Row>
    </Group>
  );
}

export function UpdatesPane() {
  const [u, setU] = useState<UpdateState | null>(null);
  const [notes, setNotes] = useState<string | null>(null);
  const [auto, setAuto] = useState<boolean | null>(null);
  const [checks, setChecks] = useState<boolean | null>(null);
  useEffect(() => {
    md.getSetting("update_check")
      .then((v) => setChecks(v !== "off"))
      .catch(() => setChecks(true));
    md.whatsNew()
      .then((w) => setNotes(w.version))
      .catch(() => undefined);
    md.getSetting("auto_update")
      .then((v) => setAuto(v !== "off"))
      .catch(() => setAuto(true));
  }, []);
  useEffect(() => {
    let alive = true;
    const load = () => api.updateState().then((s) => alive && setU(s));
    load();
    const id = window.setInterval(load, 1000);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, []);
  if (!u) return null;
  const busy = u.phase === "checking" || u.phase === "downloading" || u.phase === "restarting";
  const source = u.phase === "source";
  const waiting = u.phase === "available";
  const hint =
    source
      ? "Built from source: this copy does not update itself. Pull the latest and run scripts/install-mac.sh."
      : waiting
      ? `MyDay ${u.available} is out. Update now backs up your data, installs it and restarts MyDay.`
      : u.phase === "checking"
      ? "Checking…"
      : u.phase === "downloading"
        ? `Downloading ${u.available}…`
        : u.phase === "restarting"
          ? `${u.available} is installed. MyDay restarts into it when you leave its windows, or now.`
          : u.phase === "error"
            ? `Check failed: ${u.error ?? "unknown error"}`
            : u.checked_at
              ? `Up to date. Checked at ${new Date(u.checked_at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false })}.`
              : checks === false
                ? "Checks only when you press Check for updates."
                : "Checks a minute after launch, then every hour.";
  return (
    <Group note={source ? undefined : "Updates install themselves and keep your permissions. Your data is backed up before each one, in Application Support/Myday/backups."}>
      <Row label={`MyDay ${u.version}`} hint={hint}>
        {waiting || u.phase === "restarting" ? (
          <button className="btn" onClick={() => api.installUpdate()}>
            Update now
          </button>
        ) : (
          <button className="btn ghost" disabled={busy || source} onClick={() => api.checkForUpdates()}>
            {u.phase === "checking" ? "Checking…" : "Check for updates"}
          </button>
        )}
      </Row>
      {!source && (
        <Row label="Check for updates" hint="On: MyDay asks GitHub every hour whether a new version is out. That request carries nothing about you or your day. Off: it asks only when you press Check for updates.">
          <Toggle
            on={checks !== false}
            disabled={checks === null}
            onChange={(v) => {
              setChecks(v);
              md.setSetting("update_check", v ? "on" : "off").catch(() => undefined);
            }}
          />
        </Row>
      )}
      {!source && checks !== false && (
        <Row label="Install updates automatically" hint="On: a new version installs itself and MyDay restarts when no window is in use. Off: MyDay tells you here and waits for Update now.">
          <Toggle
            on={auto !== false}
            disabled={auto === null}
            onChange={(v) => {
              setAuto(v);
              md.setSetting("auto_update", v ? "on" : "off").catch(() => undefined);
            }}
          />
        </Row>
      )}
      {notes && (
        <Row label="What's new" hint="The notes for this version, with the highlights first.">
          <button className="btn ghost" onClick={() => md.openWhatsNew()}>
            Show
          </button>
        </Row>
      )}
    </Group>
  );
}
