/** Settings › Claude: connect Claude Desktop in one click, Claude Code with one command, what Claude
 *  gets, a read-only switch, and the last questions it asked. */
import { useCallback, useEffect, useState } from "react";
import { Group, Row, Toggle } from "../../Settings";
import { md, type ClaudeApps, type McpCall } from "../api";
import { errText, MydayMark, useVisibleInterval } from "../ui";
import { ago, Blk } from "./sections";

const TOOL: Record<string, string> = {
  get_day: "Read a day",
  get_week: "Read a week",
  get_range: "Read a stretch of days",
  list_projects: "Read your projects",
  find_time: "Looked up an app or site",
  list_unsure: "Listed unsure time",
  list_rules: "Read your rules",
  get_categories: "Read your categories",
  add_rule: "Added a rule",
  remove_rule: "Removed a rule",
  relabel: "Relabeled time",
};

const EXAMPLES: [string, string][] = [
  ["Where did Tuesday go?", "6 h 10 m of work, mostly before lunch, then 1 h 40 m of YouTube after 21:00."],
  ["How much client work this week?", "14 h 20 m, mostly Tuesday and Thursday afternoons."],
];

function Copy({ text, label = "Copy" }: { text: string; label?: string }) {
  const [done, setDone] = useState(false);
  return (
    <button
      className="btn ghost"
      disabled={!text}
      onClick={() =>
        navigator.clipboard?.writeText(text).then(() => {
          setDone(true);
          window.setTimeout(() => setDone(false), 1600);
        })
      }
    >
      {done ? "Copied" : label}
    </button>
  );
}

function ClaudeMark() {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
      <path d="M8 1.5v13M1.5 8h13M3.4 3.4l9.2 9.2M12.6 3.4l-9.2 9.2" stroke="#fff" strokeWidth="1.8" strokeLinecap="round" />
    </svg>
  );
}

export function ClaudeSection() {
  const [apps, setApps] = useState<ClaudeApps | null>(null);
  const [cmd, setCmd] = useState("");
  const [json, setJson] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<string | null>(null);
  const [write, setWrite] = useState<boolean | null>(null);
  const [log, setLog] = useState<McpCall[]>([]);
  const [other, setOther] = useState(false);

  const load = useCallback(() => {
    md.claudeApps()
      .then(setApps)
      .catch(() => undefined);
    md.getSetting("mcp_log")
      .then((v) => setLog(v ? (JSON.parse(v) as McpCall[]) : []))
      .catch(() => undefined);
  }, []);
  useEffect(() => {
    load();
    md.claudeCodeCommand()
      .then(setCmd)
      .catch(() => undefined);
    md.mcpConfig()
      .then((c) => setJson(JSON.stringify(c, null, 2)))
      .catch(() => undefined);
    // Off unless switched on: an assistant only reads.
    md.getSetting("mcp_write")
      .then((v) => setWrite(v === "on"))
      .catch(() => setWrite(false));
  }, [load]);
  useVisibleInterval(load, 10_000, [load]);

  const connect = async (on: boolean) => {
    setBusy(true);
    setMsg(null);
    try {
      setApps(await md.claudeConnect(on));
      setMsg(on ? "Added. Quit Claude and open it again, then ask it about your day." : "Removed. Quit Claude and open it again to finish.");
    } catch (e) {
      setMsg(errText(e));
    }
    setBusy(false);
  };
  const any = !!apps && (apps.desktop_connected || apps.code_connected);

  return (
    <>
      <Blk>
        <div className="m-set-claude">
          <div className="m-set-claude-l">
            <div className="m-set-claude-top">
              <span className="m-set-pairico">
                <span className="dome">
                  <MydayMark size={18} />
                </span>
                <span className="plus">+</span>
                <span className="cl">
                  <ClaudeMark />
                </span>
              </span>
              <h3>{any ? "Claude is connected" : "Connect Claude"}</h3>
            </div>
            <div className="m-set-claude-rows">
              <Row
                label="Claude Desktop"
                hint={
                  apps?.desktop_connected
                    ? "Connected. MyDay is in Claude's settings."
                    : apps && !apps.desktop_installed
                      ? "Not on this computer. Get it at claude.ai/download, then come back here."
                      : "Adds MyDay to Claude's settings for you. Quit and reopen Claude once."
                }
              >
                {apps?.desktop_connected ? (
                  <>
                    <span className="pill ok">Connected</span>
                    <button className="btn ghost" disabled={busy} onClick={() => connect(false)}>
                      Remove
                    </button>
                  </>
                ) : apps && !apps.desktop_installed ? (
                  <button className="btn ghost" onClick={() => md.openLink("https://claude.ai/download")}>
                    Get Claude
                  </button>
                ) : (
                  <button className="btn m-set-orange" disabled={busy || !apps} onClick={() => connect(true)}>
                    {busy ? "Adding…" : "Add to Claude Desktop"}
                  </button>
                )}
              </Row>
              <Row
                label="Claude Code"
                hint={
                  apps?.code_connected ? (
                    "Connected for every folder."
                  ) : (
                    <>
                      Paste this in Terminal once:
                      <code className="m-set-cmd">{cmd}</code>
                    </>
                  )
                }
              >
                {apps?.code_connected ? <span className="pill ok">Connected</span> : <Copy text={cmd} />}
              </Row>
              <Row label="Another app that speaks MCP" hint={other ? <pre className="m-pre m-set-json">{json}</pre> : "Copy the settings by hand."}>
                {other && <Copy text={json} />}
                <button className="btn ghost" onClick={() => setOther(!other)}>
                  {other ? "Hide" : "Show"}
                </button>
              </Row>
            </div>
            {msg && <p className="grp-note">{msg}</p>}
          </div>
          <div className="m-set-claude-r" aria-label="Example questions">
            <span className="grow-hint">Then ask, in any chat:</span>
            {EXAMPLES.map(([q, a]) => (
              <div key={q}>
                <div className="m-set-q">{q}</div>
                <div className="m-set-a">
                  <i>✳</i>
                  <span>{a}</span>
                </div>
              </div>
            ))}
          </div>
        </div>
      </Blk>
      <Blk>
        <Group title="What Claude gets">
          <div className="m-set-can">
            <div>
              <h4>Can read</h4>
              <ul>
                <li>Each day's blocks, with names and top apps</li>
                <li>Totals per category and project, by day and week</li>
                <li>Time MyDay is unsure about</li>
                <li>Your rules and categories</li>
              </ul>
            </div>
            <div>
              <h4>Never gets</h4>
              <ul>
                <li>Screenshots or text read from your screen</li>
                <li>Window titles, emails, phone numbers or file paths</li>
                <li>Anything while MyDay is quit</li>
              </ul>
            </div>
          </div>
          <Row label="Let Claude change rules and fix time" hint="Off unless you turn it on: Claude can only read. When on, Claude can add or remove rules and relabel up to a day at a time, and every change is listed below with an Undo. Deleting time and raising your level always need this computer.">
            <Toggle
              on={!!write}
              disabled={write === null}
              onChange={(v) => {
                setWrite(v);
                md.setSetting("mcp_write", v ? "on" : "off").catch(() => undefined);
              }}
            />
          </Row>
        </Group>
      </Blk>
      {log.length > 0 && (
        <Blk>
          <Group title="Recent questions" note={msg ?? undefined}>
            {log.slice(0, 6).map((c, i) => (
              <Row key={`${c.at}-${i}`} label={`${TOOL[c.tool] ?? c.tool}${c.what ? `: ${c.what}` : ""}`} hint={c.undone ? "Undone." : c.ok ? undefined : "Not done: Claude is set to read only, or it failed."}>
                <span className="grow-hint">{ago(c.at)}</span>
                {c.ok && !!c.undo && !c.undone && (
                  <button
                    className="btn ghost"
                    onClick={() =>
                      md
                        .mcpUndo(c.at)
                        .then(setMsg)
                        .catch((e) => setMsg(errText(e)))
                        .finally(load)
                    }
                  >
                    Undo
                  </button>
                )}
              </Row>
            ))}
          </Group>
        </Blk>
      )}
    </>
  );
}
