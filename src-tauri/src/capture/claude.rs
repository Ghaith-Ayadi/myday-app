//! Context for the Claude desktop app, whose window title is always just "Claude".
//!
//! The app keeps one small JSON file per Code session and per Cowork task under
//! `~/Library/Application Support/Claude/`. Code sessions carry `lastFocusedAt`, set when you open
//! one; Cowork tasks only `lastActivityAt`. The newest of those is what is on screen. Chat
//! conversations are not stored locally, so time in Chat is credited to the last session opened.
//!
//! The app can be signed in to several accounts. `config.json` names the active one
//! (`lastKnownAccountUuid`), and session files live under `<kind>/<account>/<org>/`, so only the
//! active account's sessions are considered.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde::Deserialize;

pub const BUNDLE_ID: &str = "com.anthropic.claudefordesktop";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Context {
    /// "Code: Productivity monitoring app".
    pub title: String,
    /// The folder the session works in, when it has one.
    pub project: Option<String>,
    /// The signed-in account's id, the same even in Chat.
    pub account: Option<String>,
}

/// What Claude's window shows, read over Accessibility: the project page that is open and the
/// thread open beside it. Matched by labels Claude gives these controls, never by position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    pub project: Option<String>,
    pub thread: Option<String>,
    /// A Code session open in the main pane ("<title>, rename session").
    pub session: Option<String>,
}

/// Finds the project ("<name>, rename project" button) and the thread (the heading after the
/// "Threads" button, or the heading with a "Resolve" button next to it). Both may be missing:
/// then the caller falls back to the session files.
pub fn read_screen(fields: &[super::macos::AxField]) -> Screen {
    let role = |f: &super::macos::AxField| f.role.split('@').next().unwrap_or("").to_string();
    let renamed = |suffix: &str| {
        fields.iter().find_map(|f| {
            (role(f) == "AXButton")
                .then(|| f.description.strip_suffix(suffix))
                .flatten()
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
        })
    };
    let project = renamed(", rename project");
    let session = renamed(", rename session");
    let heading_after = |i: usize| {
        fields[i + 1..].iter().take(4).find(|f| role(f) == "AXHeading").map(|f| f.value.trim().to_string()).filter(|t| !t.is_empty())
    };
    // The side panel beside a project page (Dec 2026): "Threads" is a tab, and the open thread's
    // header is "Move Thread", "Back", "Connected", then a button labelled with the thread's title.
    // A control's label, like the project's: no heading or text is read for it.
    let side_panel = || {
        let i = fields.iter().position(|f| role(f) == "AXButton" && f.description.trim() == "Move Thread")?;
        fields[i + 1..].iter().take(5).find_map(|f| {
            let label = f.value.trim();
            (role(f) == "AXButton" && f.description.trim().is_empty() && !label.is_empty() && label != "Load earlier messages").then(|| label.to_string())
        })
    };
    let thread = fields
        .iter()
        .position(|f| role(f) == "AXButton" && f.value.trim() == "Threads")
        .and_then(heading_after)
        .or_else(side_panel)
        .or_else(|| {
            // Any window: the thread title is the element right before Claude's "Resolve" button
            // (a heading in the main window, a menu button in a popped-out thread window).
            fields.iter().enumerate().find_map(|(i, f)| {
                // "Resolve", or "Resolved, reopen thread" once it is resolved.
                let resolve_next = fields[i + 1..].iter().take(2).any(|n| role(n) == "AXButton" && n.description.starts_with("Resolve"));
                let titled = matches!(role(f).as_str(), "AXHeading" | "AXPopUpButton" | "AXStaticText") && f.description.is_empty();
                (titled && resolve_next && !f.value.trim().is_empty()).then(|| f.value.trim().to_string())
            })
        });
    Screen { project, thread, session }
}

/// One element of Claude's window as the reader first meets it, in tree order: a control with its
/// label, or a heading or piece of text whose words have NOT been read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seen {
    /// A button, pop-up button, tab or menu button: (role, description, label). Labels of
    /// controls name things (a project, a session, "Threads", "Resolve"); they are not messages.
    Control(String, String, String),
    /// A heading or static text (role). The conversation is made of these, so nothing of one is
    /// read unless `names_to_read` picks it.
    Unread(String),
}

/// Which unread headings and texts are read: only the ones that can be the name of the thread on
/// screen. That is the first heading within four elements after the "Threads" button, and the
/// heading or text right before a "Resolve" button (within two elements). Everything else, which
/// is where messages to and from Claude are, is never read.
pub fn names_to_read(seen: &[Seen]) -> Vec<usize> {
    let role = |s: &Seen| match s {
        Seen::Control(r, _, _) | Seen::Unread(r) => r.split('@').next().unwrap_or("").to_string(),
    };
    let mut out = Vec::new();
    for (i, s) in seen.iter().enumerate() {
        match s {
            Seen::Control(_, _, label) if role(s) == "AXButton" && label.trim() == "Threads" => {
                if let Some(j) = (i + 1..seen.len().min(i + 5)).find(|&j| role(&seen[j]) == "AXHeading") {
                    if matches!(seen[j], Seen::Unread(_)) {
                        out.push(j);
                    }
                }
            }
            Seen::Unread(_) => {
                let resolve_next = seen[i + 1..].iter().take(2).any(|n| matches!(n, Seen::Control(_, d, _) if role(n) == "AXButton" && d.starts_with("Resolve")));
                if resolve_next {
                    out.push(i);
                }
            }
            _ => {}
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConfigFile {
    last_known_account_uuid: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionFile {
    title: Option<String>,
    cwd: Option<String>,
    cli_session_id: Option<String>,
    last_focused_at: Option<i64>,
    last_activity_at: Option<i64>,
    #[serde(default)]
    is_archived: bool,
    #[serde(default)]
    user_selected_folders: Vec<serde_json::Value>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Code,
    Cowork,
}

#[derive(Clone)]
struct Entry {
    modified: SystemTime,
    account: String,
    /// For Code sessions: the start folder and Claude Code's session id, to find the transcript.
    transcript: Option<(String, String)>,
    /// When the session was last put on screen (Code) or last active (Cowork).
    seen_at: i64,
    context: Option<Context>,
}

/// Scans the session folders, re-reading only files that changed. Rescans at most every 5 seconds.
pub struct Sessions {
    root: PathBuf,
    files: HashMap<PathBuf, Entry>,
    last_scan: Option<Instant>,
    current: Option<Context>,
    account: Option<String>,
    work: super::workfolder::WorkFolders,
}

impl Sessions {
    pub fn new(root: PathBuf) -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        Sessions { root, files: HashMap::new(), last_scan: None, current: None, account: None, work: super::workfolder::WorkFolders::new(home) }
    }

    pub fn default_root() -> PathBuf {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join("Library/Application Support/Claude")
    }

    /// The most recently focused session, as the files tell. Not used to credit time any more
    /// (the window decides); kept for the live test.
    #[allow(dead_code)]
    pub fn current(&mut self) -> Option<Context> {
        if self.last_scan.map_or(true, |t| t.elapsed() > Duration::from_secs(5)) {
            self.scan();
            self.last_scan = Some(Instant::now());
        }
        self.current.clone()
    }

    /// The Code session with this title, preferring the signed-in account, then the most recent.
    /// Its project is the folder it works in, from its transcript.
    pub fn by_title(&mut self, title: &str) -> Option<Context> {
        if self.last_scan.map_or(true, |t| t.elapsed() > Duration::from_secs(5)) {
            self.scan();
            self.last_scan = Some(Instant::now());
        }
        let want = format!("Code: {}", title.trim());
        let active = self.account.clone();
        let best = self
            .files
            .values()
            .filter(|e| e.context.as_ref().is_some_and(|c| c.title == want))
            .max_by_key(|e| (active.as_deref() == Some(e.account.as_str()), e.seen_at))?;
        let mut c = best.context.clone()?;
        if let Some((start, id)) = &best.transcript {
            if let Some(folder) = self.work.for_session(start, id) {
                c.project = Some(folder);
            }
        }
        c.account = active.or(c.account);
        Some(c)
    }

    /// The signed-in account, even when nothing else is known.
    pub fn account(&mut self) -> Option<String> {
        if self.last_scan.is_none() {
            self.scan();
            self.last_scan = Some(Instant::now());
        }
        self.account.clone()
    }

    fn scan(&mut self) {
        self.account = std::fs::read(self.root.join("config.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<ConfigFile>(&b).ok())
            .and_then(|c| c.last_known_account_uuid);

        let mut seen: HashMap<PathBuf, Entry> = HashMap::new();
        for (dir, kind) in [("claude-code-sessions", Kind::Code), ("local-agent-mode-sessions", Kind::Cowork)] {
            for (account, path) in session_files(&self.root.join(dir)) {
                let Ok(modified) = std::fs::metadata(&path).and_then(|m| m.modified()) else { continue };
                let entry = match self.files.get(&path) {
                    Some(e) if e.modified == modified => e.clone(),
                    _ => read(&path, kind, account, modified),
                };
                seen.insert(path, entry);
            }
        }
        let active = self.account.clone();
        let best = seen
            .values()
            .filter(|e| e.context.is_some() && active.as_ref().map_or(true, |a| *a == e.account))
            .max_by_key(|e| e.seen_at);
        let session = best.and_then(|e| {
            let mut c = e.context.clone()?;
            // The folder the session works in, which is not always the one it started in.
            if let Some((start, id)) = &e.transcript {
                if let Some(folder) = self.work.for_session(start, id) {
                    c.project = Some(folder);
                }
            }
            Some(c)
        });
        // With no session at all (only Chat used so far), still report the account.
        self.current = match session {
            Some(mut c) => {
                c.account = active.or(c.account);
                Some(c)
            }
            None => active.map(|a| Context { title: "Chat".into(), project: None, account: Some(a) }),
        };
        self.files = seen;
    }
}

/// `<root>/<account>/<org>/local_*.json`, with the account folder name.
fn session_files(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let Ok(accounts) = std::fs::read_dir(dir) else { return out };
    for account in accounts.flatten() {
        let account_id = account.file_name().to_string_lossy().into_owned();
        let Ok(orgs) = std::fs::read_dir(account.path()) else { continue };
        for org in orgs.flatten() {
            let Ok(files) = std::fs::read_dir(org.path()) else { continue };
            for f in files.flatten() {
                let name = f.file_name();
                let name = name.to_string_lossy();
                if name.starts_with("local_") && name.ends_with(".json") {
                    out.push((account_id.clone(), f.path()));
                }
            }
        }
    }
    out
}

fn read(path: &Path, kind: Kind, account: String, modified: SystemTime) -> Entry {
    let parsed = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<SessionFile>(&b).ok());
    let Some(s) = parsed.filter(|s| !s.is_archived) else {
        return Entry { modified, account, transcript: None, seen_at: 0, context: None };
    };
    let seen_at = match kind {
        Kind::Code => s.last_focused_at.unwrap_or(0),
        Kind::Cowork => s.last_activity_at.unwrap_or(0),
    };
    let label = match kind {
        Kind::Code => "Code",
        Kind::Cowork => "Cowork",
    };
    // A Cowork task's own cwd is an internal folder; the folder the person picked is the project.
    let project = match kind {
        Kind::Code => s.cwd.clone(),
        Kind::Cowork => s
            .user_selected_folders
            .first()
            .and_then(|v| v.as_str().map(String::from).or_else(|| v.get("path").and_then(|p| p.as_str()).map(String::from))),
    };
    let title = s.title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| "Untitled".into());
    let transcript = match (kind, &s.cwd, &s.cli_session_id) {
        (Kind::Code, Some(cwd), Some(id)) => Some((cwd.clone(), id.clone())),
        _ => None,
    };
    let context = Context { title: format!("{label}: {}", title.trim()), project, account: Some(account.clone()) };
    Entry { modified, account, transcript, seen_at, context: Some(context) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("uptime-claude-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn write(root: &Path, kind_dir: &str, name: &str, json: &str) {
        write_for(root, kind_dir, "acct", name, json)
    }

    fn write_for(root: &Path, kind_dir: &str, account: &str, name: &str, json: &str) {
        let dir = root.join(kind_dir).join(account).join("org");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(name), json).unwrap();
    }

    #[test]
    fn picks_the_most_recently_focused_code_session() {
        let r = root();
        write(&r, "claude-code-sessions", "local_a.json", r#"{"title":"Old","cwd":"/a","lastFocusedAt":100,"lastActivityAt":900}"#);
        write(&r, "claude-code-sessions", "local_b.json", r#"{"title":"Uptime","cwd":"/code/Uptime","lastFocusedAt":500,"extra":{"x":1}}"#);
        let mut s = Sessions::new(r.clone());
        assert_eq!(s.current(), Some(Context { title: "Code: Uptime".into(), project: Some("/code/Uptime".into()), account: Some("acct".into()) }));
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn cowork_wins_when_active_more_recently() {
        let r = root();
        write(&r, "claude-code-sessions", "local_a.json", r#"{"title":"Code one","cwd":"/a","lastFocusedAt":100}"#);
        write(&r, "local-agent-mode-sessions", "local_c.json", r#"{"title":"Research","cwd":"/internal","lastActivityAt":200,"userSelectedFolders":["/Users/x/Docs"]}"#);
        let mut s = Sessions::new(r.clone());
        assert_eq!(s.current(), Some(Context { title: "Cowork: Research".into(), project: Some("/Users/x/Docs".into()), account: Some("acct".into()) }));
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn archived_broken_and_other_files_are_skipped() {
        let r = root();
        write(&r, "claude-code-sessions", "local_a.json", r#"{"title":"Archived","lastFocusedAt":900,"isArchived":true}"#);
        write(&r, "claude-code-sessions", "local_b.json", "{not json");
        write(&r, "claude-code-sessions", "scheduled-tasks.json", r#"{"title":"No","lastFocusedAt":999}"#);
        write(&r, "claude-code-sessions", "local_c.json", r#"{"title":"","lastFocusedAt":10}"#);
        let mut s = Sessions::new(r.clone());
        assert_eq!(s.current(), Some(Context { title: "Code: Untitled".into(), project: None, account: Some("acct".into()) }));
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn only_the_active_accounts_sessions_count() {
        let r = root();
        write_for(&r, "claude-code-sessions", "work", "local_w.json", r#"{"title":"Work thing","cwd":"/w","lastFocusedAt":900}"#);
        write_for(&r, "claude-code-sessions", "me", "local_m.json", r#"{"title":"Mine","cwd":"/m","lastFocusedAt":100}"#);
        std::fs::write(r.join("config.json"), r#"{"lastKnownAccountUuid":"me","other":1}"#).unwrap();
        let mut s = Sessions::new(r.clone());
        assert_eq!(s.current(), Some(Context { title: "Code: Mine".into(), project: Some("/m".into()), account: Some("me".into()) }));
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn an_account_with_no_sessions_is_chat() {
        let r = root();
        write_for(&r, "claude-code-sessions", "work", "local_w.json", r#"{"title":"Work thing","lastFocusedAt":900}"#);
        std::fs::create_dir_all(&r).unwrap();
        std::fs::write(r.join("config.json"), r#"{"lastKnownAccountUuid":"new"}"#).unwrap();
        let mut s = Sessions::new(r.clone());
        assert_eq!(s.current(), Some(Context { title: "Chat".into(), project: None, account: Some("new".into()) }));
        let _ = std::fs::remove_dir_all(r);
    }

    fn ax(role: &str, description: &str, value: &str) -> super::super::macos::AxField {
        super::super::macos::AxField { role: role.into(), description: description.into(), value: value.into(), state: String::new() }
    }

    #[test]
    fn screen_reads_project_and_thread_by_label() {
        // Shaped like a real sample: sidebar first, project header, a chat, then the thread pane.
        let fields = vec![
            ax("AXHeading@13", "", "Claude Code"),
            ax("AXButton@23", "Pinecrest", "Pinecrest"),
            ax("AXPopUpButton@24", "More options for Pinecrest", "More options for Pinecrest"),
            ax("AXHeading@29", "My wesbite", "My wesbite"),
            ax("AXButton@30", "My wesbite, rename project", "My wesbite, rename project"),
            ax("AXHeading@36", "", "You said: ok."),
            ax("AXButton@28", "", "Threads"),
            ax("AXPopUpButton@28", "Linked to a Mac", "Linked to a Mac"),
            ax("AXHeading@28", "", "Redesign Glade investor deck"),
            ax("AXButton@29", "Resolve", "Resolve"),
        ];
        assert_eq!(
            read_screen(&fields),
            Screen { project: Some("My wesbite".into()), thread: Some("Redesign Glade investor deck".into()), session: None }
        );
    }

    #[test]
    fn the_side_panel_beside_a_project_page_gives_its_thread() {
        // Shaped like Ayadi's window (Dec 9 2026): project page, composer, then the side panel with
        // the Threads tab and the open thread's header. No Resolve button.
        let fields = vec![
            ax("AXButton@18", "Back", "Back"),
            ax("AXButton@31", "My wesbite, rename project", "My wesbite, rename project"),
            ax("AXPopUpButton@33", "Model: Opus 5.5", "Model: Opus 5.5"),
            ax("AXRadioButton@31", "", "Threads"),
            ax("AXStaticText@33", "", "1"),
            ax("AXRadioButton@31", "", "Context"),
            ax("AXStaticText@33", "", "2"),
            ax("AXPopUpButton@31", "New tab", "New tab"),
            ax("AXPopUpButton@30", "Expand", "Expand"),
            ax("AXButton@30", "Toggle side panel 3 unread threads", "Toggle side panel 3 unread threads"),
            ax("AXButton@27", "Move Thread", "Move Thread"),
            ax("AXButton@27", "Back", "Back"),
            ax("AXPopUpButton@27", "Connected", "Connected"),
            ax("AXHeading@27", "", "A heading in the header"),
            ax("AXButton@28", "", "Restyle Lakeside proposal PDF like my site"),
            ax("AXPopUpButton@29", "More options", "More options"),
            ax("AXStaticText@32", "", "A message."),
            ax("AXButton@32", "", "Load earlier messages"),
            ax("AXHeading@35", "", "A heading inside a message"),
        ];
        let (read, never) = as_the_app_reads(&fields);
        assert_eq!(
            read_screen(&read),
            Screen { project: Some("My wesbite".into()), thread: Some("Restyle Lakeside proposal PDF like my site".into()), session: None }
        );
        // Still no heading or text is read for it.
        assert!(never.contains(&"A message.".to_string()) && never.contains(&"A heading inside a message".to_string()));
        assert!(!read.iter().any(|f| f.role.starts_with("AXHeading") || f.role.starts_with("AXStaticText")));
        // A header with no title button next to it gives nothing.
        assert_eq!(read_screen(&[ax("AXButton@27", "Move Thread", "Move Thread"), ax("AXButton@32", "", "Load earlier messages")]).thread, None);
    }

    #[test]
    fn a_popped_out_thread_window_gives_its_thread() {
        // Shaped like a real popped-out window: a document, then the thread header.
        let fields = vec![
            ax("AXHeading@15", "", "Mail Sign-up Steps"),
            ax("AXButton@19", "Share", "Share"),
            ax("AXButton@19", "Hide thread", "Hide thread"),
            ax("AXPopUpButton@17", "", "Walk through Workspace and email sign-ups"),
            ax("AXStaticText@19", "", "Walk through Workspace and email sign-ups"),
            ax("AXButton@18", "Resolve", "Resolve"),
        ];
        assert_eq!(read_screen(&fields), Screen { project: None, thread: Some("Walk through Workspace and email sign-ups".into()), session: None });
    }

    #[test]
    fn screen_falls_back_on_resolve_and_handles_nothing() {
        let fields = vec![ax("AXHeading@28", "", "Daily attention brief"), ax("AXButton@29", "Resolve", "Resolve")];
        assert_eq!(read_screen(&fields), Screen { project: None, thread: Some("Daily attention brief".into()), session: None });
        assert_eq!(read_screen(&[ax("AXButton@5", "Back", "Back")]), Screen { project: None, thread: None, session: None });
        // A resolved thread keeps its title.
        let resolved = vec![ax("AXPopUpButton@17", "", "Walk through Workspace and email sign-ups"), ax("AXButton@18", "Resolved, reopen thread", "Resolved, reopen thread")];
        assert_eq!(read_screen(&resolved).thread.as_deref(), Some("Walk through Workspace and email sign-ups"));
        // A Code session in the main pane, with its title in the sidebar too.
        let session = vec![
            ax("AXButton@20", "", "Productivity monitoring app Running"),
            ax("AXHeading@30", "Productivity monitoring app", "Productivity monitoring app"),
            ax("AXButton@31", "Productivity monitoring app, rename session", "Productivity monitoring app, rename session"),
        ];
        assert_eq!(read_screen(&session), Screen { project: None, thread: None, session: Some("Productivity monitoring app".into()) });
    }

    /// The window as the reader meets it: controls with their labels, headings and text unread.
    /// Then only what `names_to_read` picks is read, as the app does it.
    fn as_the_app_reads(fields: &[super::super::macos::AxField]) -> (Vec<super::super::macos::AxField>, Vec<String>) {
        let unread = |f: &super::super::macos::AxField| f.role.starts_with("AXHeading") || f.role.starts_with("AXStaticText");
        let seen: Vec<Seen> = fields.iter().map(|f| if unread(f) { Seen::Unread(f.role.clone()) } else { Seen::Control(f.role.clone(), f.description.clone(), f.value.clone()) }).collect();
        let wanted = names_to_read(&seen);
        let read: Vec<_> = fields.iter().enumerate().filter(|(i, f)| !unread(f) || wanted.contains(i)).map(|(_, f)| f.clone()).collect();
        let never: Vec<String> = fields.iter().enumerate().filter(|(i, f)| unread(f) && !wanted.contains(i)).map(|(_, f)| f.value.clone()).collect();
        (read, never)
    }

    #[test]
    fn only_names_are_read_from_claudes_window_never_messages() {
        // The main window: a project page, a chat with a message, then the thread pane.
        let main = vec![
            ax("AXHeading@13", "", "Claude Code"),
            ax("AXButton@23", "Pinecrest", "Pinecrest"),
            ax("AXHeading@29", "My wesbite", "My wesbite"),
            ax("AXButton@30", "My wesbite, rename project", "My wesbite, rename project"),
            ax("AXHeading@36", "", "You said: ok."),
            ax("AXStaticText@38", "", "Here is the plan for the investor deck, in three parts."),
            ax("AXHeading@38", "", "Part one: the numbers"),
            ax("AXStaticText@39", "", "Revenue grew by a third."),
            ax("AXButton@28", "", "Threads"),
            ax("AXPopUpButton@28", "Linked to a Mac", "Linked to a Mac"),
            ax("AXHeading@28", "", "Redesign Glade investor deck"),
            ax("AXButton@29", "Resolve", "Resolve"),
            ax("AXStaticText@40", "", "And a reply inside the thread."),
        ];
        let (read, never) = as_the_app_reads(&main);
        assert_eq!(read_screen(&read), Screen { project: Some("My wesbite".into()), thread: Some("Redesign Glade investor deck".into()), session: None });
        // Every message, and every heading inside one, stays unread.
        for message in ["You said: ok.", "Here is the plan for the investor deck, in three parts.", "Part one: the numbers", "Revenue grew by a third.", "And a reply inside the thread."] {
            assert!(never.iter().any(|n| n == message), "{message} was read");
            assert!(!read.iter().any(|f| f.value == message || f.description == message), "{message} was read");
        }
        // The only heading read is the thread's name.
        assert_eq!(read.iter().filter(|f| f.role.starts_with("AXHeading")).map(|f| f.value.as_str()).collect::<Vec<_>>(), vec!["Redesign Glade investor deck"]);

        // A popped-out thread window: the name is on a pop-up button and in the text before Resolve.
        let popped = vec![
            ax("AXHeading@15", "", "Mail Sign-up Steps"),
            ax("AXStaticText@16", "", "Step one of the document."),
            ax("AXButton@19", "Share", "Share"),
            ax("AXPopUpButton@17", "", "Walk through Workspace and email sign-ups"),
            ax("AXStaticText@19", "", "Walk through Workspace and email sign-ups"),
            ax("AXButton@18", "Resolve", "Resolve"),
        ];
        let (read, never) = as_the_app_reads(&popped);
        assert_eq!(read_screen(&read).thread.as_deref(), Some("Walk through Workspace and email sign-ups"));
        assert_eq!(never, vec!["Mail Sign-up Steps", "Step one of the document."]);

        // A thread named by a heading alone, a resolved one, a Code session, and nothing at all.
        let (read, _) = as_the_app_reads(&[ax("AXHeading@28", "", "Daily attention brief"), ax("AXButton@29", "Resolve", "Resolve")]);
        assert_eq!(read_screen(&read).thread.as_deref(), Some("Daily attention brief"));
        let (read, _) = as_the_app_reads(&[ax("AXStaticText@17", "", "A thread"), ax("AXButton@18", "Resolved, reopen thread", "Resolved, reopen thread")]);
        assert_eq!(read_screen(&read).thread.as_deref(), Some("A thread"));
        let (read, never) = as_the_app_reads(&[
            ax("AXButton@20", "", "Productivity monitoring app Running"),
            ax("AXHeading@30", "Productivity monitoring app", "Productivity monitoring app"),
            ax("AXButton@31", "Productivity monitoring app, rename session", "Productivity monitoring app, rename session"),
            ax("AXStaticText@40", "", "Run the tests again."),
        ]);
        assert_eq!(read_screen(&read).session.as_deref(), Some("Productivity monitoring app"));
        assert_eq!(never.len(), 2);
        assert!(names_to_read(&[]).is_empty());
        // A "Threads" button with no heading near it reads nothing.
        assert!(names_to_read(&[Seen::Control("AXButton@1".into(), String::new(), "Threads".into()), Seen::Unread("AXStaticText@2".into()), Seen::Control("AXButton@2".into(), "Back".into(), "Back".into())]).is_empty());
    }

    /// Runs the screen reader on the debug dump the app wrote. `cargo test screen_live -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn screen_live() {
        let path = crate::store::default_path().with_file_name("last-ax.json");
        let path = path.to_string_lossy().replace("uptime-dev", "uptime");
        let json = std::fs::read(path.replace("uptime.sqlite", "last-ax.json")).unwrap_or_else(|_| std::fs::read(&path).unwrap());
        let fields: Vec<super::super::macos::AxField> = serde_json::from_slice(&json).unwrap();
        println!("{:?}", read_screen(&fields));
    }

    /// Reads this Mac's real Claude sessions. `cargo test claude_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn claude_live() {
        let start = Instant::now();
        let mut s = Sessions::new(Sessions::default_root());
        let first = s.current();
        let cold = start.elapsed();
        s.last_scan = None;
        let again = Instant::now();
        let second = s.current();
        println!("current={first:?} cold={cold:?} warm={:?} files={}", again.elapsed(), s.files.len());
        assert_eq!(first, second);
    }

    #[test]
    fn missing_folder_gives_nothing() {
        let mut s = Sessions::new(PathBuf::from("/nonexistent/uptime"));
        assert_eq!(s.current(), None);
    }
}
