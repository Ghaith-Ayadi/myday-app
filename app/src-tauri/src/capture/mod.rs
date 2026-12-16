//! The capture thread: samples the machine every couple of seconds and writes sessions.

pub mod calls;
pub mod claude;
pub mod session;
pub mod notion;
pub mod private;
pub mod profiles;
pub mod sites;
pub mod slack;
pub mod workfolder;

#[cfg(target_os = "macos")]
pub mod macos;

pub mod windows;

/// On Windows and the iPhone nothing is read over Accessibility; only the types the shared code names exist.
#[cfg(not(target_os = "macos"))]
pub mod macos {
    #[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
    pub struct AxField {
        pub role: String,
        pub description: String,
        pub value: String,
        #[serde(default)]
        pub state: String,
    }
}

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::store;
use session::{Focus, Sample, Tracker};

pub const INTERVAL: Duration = Duration::from_secs(2);
/// No input for this long ends the session (backdated to the last input).
pub const IDLE_THRESHOLD_SECS: f64 = 300.0;
/// A gap this long between samples is treated as sleep.
const MAX_GAP_MS: i64 = 30_000;

/// Apps that mean nobody is working, even with input (the lock screen, the screen saver).
const IGNORED: &[&str] = &["com.apple.loginwindow", "com.apple.ScreenSaver.Engine"];

/// Myday itself (and Uptime, which may run beside it). Looking at your day is not a new activity:
/// while one of these is in front, the time goes to whatever was in front before.
const SELF_APPS: &[&str] = &["com.pedanticdesign.myday", "com.ghaithayadi.uptime"];

/// What counts as in front: the app itself, or for Myday's own windows the focus before them.
pub fn carry_self(front_bundle: Option<&str>, fresh: Option<Focus>, last: &Option<Focus>) -> Option<Focus> {
    match front_bundle {
        Some(b) if SELF_APPS.contains(&b) => last.clone(),
        _ => fresh,
    }
}

/// What the UI shows about capture right now.
#[derive(Debug, Clone, Serialize, Default)]
pub struct Status {
    pub running: bool,
    pub active: bool,
    pub app_name: Option<String>,
    /// The app being recorded (its bundle id), so a screenshot is only taken of that app's window.
    pub bundle_id: Option<String>,
    pub title: Option<String>,
    pub domain: Option<String>,
    pub project: Option<String>,
    pub account: Option<String>,
    pub idle_secs: f64,
    pub locked: bool,
    pub accessibility: bool,
    /// A private browser window is in front: nothing is recorded or screenshotted for it.
    pub private: bool,
    pub last_error: Option<String>,
    pub db_path: String,
}

pub type SharedStatus = Arc<Mutex<Status>>;

/// Messages to the capture thread.
enum Command {
    Stop,
    /// Close the open session; the next sample starts a fresh one. Sent after deleting time, so
    /// nothing keeps writing into a row that no longer exists.
    Reset,
    SetExcluded(HashSet<String>),
}

pub struct Capture {
    commands: Sender<Command>,
    handle: Option<JoinHandle<()>>,
}

impl Capture {
    pub fn start(db_path: PathBuf, status: SharedStatus) -> Capture {
        let (tx, rx) = mpsc::channel::<Command>();
        let handle = std::thread::Builder::new()
            .name("myday-capture".into())
            .spawn(move || run(db_path, status, rx))
            .expect("spawn capture thread");
        Capture { commands: tx, handle: Some(handle) }
    }

    pub fn reset(&self) {
        let _ = self.commands.send(Command::Reset);
    }

    pub fn set_excluded(&self, bundle_ids: HashSet<String>) {
        let _ = self.commands.send(Command::SetExcluded(bundle_ids));
    }

    /// Closes the open session and waits for the last write.
    pub fn shutdown(&mut self) {
        let _ = self.commands.send(Command::Stop);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn run(db_path: PathBuf, status: SharedStatus, commands: mpsc::Receiver<Command>) {
    let conn = match store::open(&db_path) {
        Ok(c) => c,
        Err(e) => {
            set_error(&status, format!("Cannot open the database: {e}"));
            return;
        }
    };
    let excluded: HashSet<String> = store::excluded(&conn).map(|v| v.into_iter().map(|e| e.bundle_id).collect()).unwrap_or_default();
    let mut writer = store::Writer::new(conn);
    let mut tracker = Tracker::new(IDLE_THRESHOLD_SECS, MAX_GAP_MS);
    let ports = crate::myday::setting(writer.conn(), PortMemory::KEY).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
    let mut probe = Probe { excluded, ports, ..Probe::default() };
    let sample_file = db_path.with_file_name("last-sample.json");
    let mut last_written: Option<Option<Focus>> = None;
    // Calls heard from the microphone, whichever app is in front (see `calls`).
    let catalog = myday_core::catalog::Catalog::shipped();
    let mut call_tracker = calls::CallTracker::new();
    let device = crate::myday::device_id(writer.conn());

    if let Ok(mut s) = status.lock() {
        s.running = true;
        s.db_path = db_path.display().to_string();
    }

    let mut paused_until: i64 = 0;
    let mut checked_pause = 0u32;
    loop {
        let mut sample = probe.sample();
        // "Pause for an hour" (Q19): nothing is recorded until then. Checked every ~30 s.
        if checked_pause % 15 == 0 {
            if let Ok(c) = store::open(&db_path) {
                paused_until = crate::myday::setting(&c, "paused_until").and_then(|v| v.parse().ok()).unwrap_or(0);
                // Exclusions can come from the phone too.
                if let Ok(list) = store::excluded(&c) {
                    probe.excluded = list.into_iter().map(|e| e.bundle_id).collect();
                }
            }
        }
        checked_pause = checked_pause.wrapping_add(1);
        if probe.ports_dirty {
            probe.ports_dirty = false;
            if let Ok(json) = serde_json::to_string(&probe.ports) {
                let _ = crate::myday::set_setting(writer.conn(), PortMemory::KEY, &json);
            }
        }
        if sample.at < paused_until {
            sample.focus = None;
        }
        let on_mic = if sample.at < paused_until { Vec::new() } else { mic_calls(&probe.excluded, &catalog) };
        let spans = call_tracker.observe(sample.at, &on_mic);
        write_calls(writer.conn(), &device, &spans);
        // On a call nobody types: a quiet keyboard is not time away while one is going. The screen
        // lock still ends the session.
        if call_tracker.live() {
            sample.idle_secs = 0.0;
        }
        // Debug only: the window's accessibility texts, refreshed every sample while debugging.
        if probe.debug {
            if let Some(fields) = &probe.debug_fields {
                // One file per app, so a visit to another app does not overwrite it.
                let app = sample.focus.as_ref().map_or("none", |f| f.bundle_id.as_str());
                let name = format!("last-ax-{}.json", app.replace(['/', '.'], "_"));
                let _ = std::fs::write(sample_file.with_file_name(name), serde_json::to_vec_pretty(fields).unwrap_or_default());
            }
        }
        probe.debug_fields = None;
        // What capture sees, for checking it against reality. Written only when it changes.
        if last_written.as_ref() != Some(&sample.focus) {
            let json = serde_json::json!({
                "debug_toolbar": serde_json::Value::Null,
                "at": sample.at,
                "accessibility": probe.accessibility,
                "idle_secs": sample.idle_secs,
                "locked": sample.screen_locked,
                "focus": sample.focus,
            });
            let _ = std::fs::write(&sample_file, serde_json::to_vec_pretty(&json).unwrap_or_default());
            last_written = Some(sample.focus.clone());
        }
        let writes = tracker.observe(&sample);
        let write_error = writer.apply(&writes).err().map(|e| format!("Write failed: {e}"));

        if let Ok(mut s) = status.lock() {
            let f = tracker.current_focus();
            s.active = tracker.is_active();
            s.app_name = f.map(|f| f.app_name.clone());
            s.bundle_id = f.map(|f| f.bundle_id.clone());
            s.title = f.and_then(|f| f.title.clone());
            s.domain = f.and_then(|f| f.domain.clone());
            s.private = f.is_some_and(|f| f.private);
            s.project = f.and_then(|f| f.project.clone());
            s.account = f.and_then(|f| f.account.clone());
            s.idle_secs = sample.idle_secs;
            s.locked = sample.screen_locked;
            s.accessibility = probe.accessibility;
            s.last_error = write_error;
        }

        match commands.recv_timeout(INTERVAL) {
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Command::Reset) => {
                let _ = writer.apply(&tracker.stop(now_ms()));
            }
            Ok(Command::SetExcluded(set)) => {
                probe.excluded = set;
                let _ = writer.apply(&tracker.stop(now_ms()));
            }
            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => break,
        }
    }

    let _ = writer.apply(&tracker.stop(now_ms()));
    write_calls(writer.conn(), &device, &call_tracker.stop());
    if let Ok(mut s) = status.lock() {
        s.running = false;
        s.active = false;
    }
}

/// The calling apps on the microphone now, without MyDay itself and the apps the person excluded.
fn mic_calls(excluded: &HashSet<String>, catalog: &myday_core::catalog::Catalog) -> Vec<(String, String)> {
    #[cfg(target_os = "macos")]
    let users = macos::mic_users().unwrap_or_default();
    #[cfg(not(target_os = "macos"))]
    let users: Vec<(i32, String)> = Vec::new();
    calls::calls_now(&users, catalog, &private::is_browser, &|b| SELF_APPS.contains(&b) || excluded.contains(b))
}

/// Stores calls as `mic.in_use` events; the same call again moves its end.
fn write_calls(conn: &rusqlite::Connection, device: &str, spans: &[calls::CallSpan]) {
    for s in spans {
        if let Err(e) = crate::myday::insert_event(conn, &s.event(device, crate::myday::local_offset_min(s.start))) {
            log::warn!("Could not store a call: {e}");
        }
    }
}

fn set_error(status: &SharedStatus, msg: String) {
    log::error!("{msg}");
    if let Ok(mut s) = status.lock() {
        s.last_error = Some(msg);
    }
}

/// Reads the machine and caches the expensive parts: the browser tab is only re-read when the
/// app or window title changes, or every 10 seconds.
#[derive(Default)]
struct Probe {
    /// The last focus that was not Myday itself.
    last_focus: Option<Focus>,
    accessibility: bool,
    accessibility_checked: Option<std::time::Instant>,
    web_apps_checked: Option<std::time::Instant>,
    tab_cache: Option<TabCache>,
    title_cache: Option<TitleCache>,
    claude: Option<claude::Sessions>,
    slack: Option<slack::SlackState>,
    notion: Option<notion::NotionState>,
    /// Development builds only, when a `debug` file sits next to the database: samples then include
    /// what Accessibility sees in the window in front. Always false in a release build.
    debug: bool,
    debug_fields: Option<Vec<macos::AxField>>,
    claude_threads: Option<std::collections::HashMap<String, String>>,
    /// The Electron app whose accessibility tree has been switched on.
    electron_enabled: Option<i32>,
    #[cfg(target_os = "macos")]
    claude_screen_cache: Option<(i32, std::time::Instant, claude::Screen)>,
    /// Bundle ids the person chose never to record.
    excluded: HashSet<String>,
    /// Port of a dev server on this Mac to the project folder serving it, re-read every 30 s.
    local_servers: std::collections::HashMap<u16, (std::time::Instant, Option<String>)>,
    /// The folder each port was last seen serving, for when lsof later finds nothing.
    ports: PortMemory,
    /// `ports` changed and should be saved.
    ports_dirty: bool,
    /// The working folders of a terminal app's shells, per pid, re-read every 30 s. Keyed by the
    /// process, not the window title: agent spinners change the title every sample, and a key with
    /// the title ran `ps` and `lsof` every 2 s. The title still picks among the folders each sample.
    terminal_folders: std::collections::HashMap<i32, (std::time::Instant, Vec<String>)>,
    /// The terminal you last typed into and its folder, re-read every 10 s or when you type into
    /// another one (see `typed_folder`).
    typed_tty: Option<(String, std::time::Instant, Option<String>)>,
    /// The folder last typed into from each app (pid; titles change with every agent spinner),
    /// kept while you read without typing (an agent working, scrolling back): up to 15 minutes.
    typed_window: std::collections::HashMap<i32, (std::time::Instant, String)>,
    #[cfg(target_os = "macos")]
    toolbar_cache: Option<(i32, Option<String>, std::time::Instant, Vec<macos::AxField>)>,
    /// UI Automation, made on first use on the capture thread.
    #[cfg(target_os = "windows")]
    uia: Option<windows::Uia>,
}

/// The last title read per process. Accessibility reads sometimes come back empty for one sample
/// (a timeout, a window mid-animation); without this, each blip would split the session.
struct TitleCache {
    pid: i32,
    title: String,
    at: std::time::Instant,
}

struct TabCache {
    bundle_id: String,
    title: Option<String>,
    tab: Option<(String, String, bool)>,
    at: std::time::Instant,
}

impl Probe {
    /// A page on a site the person excluded is skipped entirely: no focus, so no time, title,
    /// address, screenshot or screen text. Forgets the last focus too, so clicking MyDay from that
    /// page does not carry the page before it.
    fn skip_excluded_site(&mut self, focus: Option<Focus>) -> Option<Focus> {
        let excluded = &self.excluded;
        let out = focus.as_ref().and_then(|f| f.domain.as_deref()).is_some_and(|d| sites::excluded(d, &|k| excluded.contains(k)));
        if out {
            self.last_focus = None;
            return None;
        }
        focus
    }

    /// The work folder of a terminal or editor window: the window's document (the proxy icon),
    /// else a path in its title ("host: ~/code/x"), else, for a terminal, its shells' folder (the
    /// one the title names, or the only one). Raised to the repo; only inside the home folder.
    #[cfg(target_os = "macos")]
    fn window_folder(&mut self, pid: i32, bundle: &str, title: Option<&str>) -> Option<String> {
        let home = std::env::var("HOME").ok()?;
        if let Some(doc) = macos::window_document(pid) {
            let p = std::path::Path::new(&doc);
            let dir = if p.is_dir() { Some(p) } else { p.parent() };
            if let Some(f) = dir.and_then(|d| project_root(&d.to_string_lossy(), &home)) {
                return Some(f);
            }
        }
        if let Some(f) = title.and_then(|t| title_folder(t, &home)) {
            return Some(f);
        }
        if !is_terminal(bundle) {
            return None;
        }
        let cwds = match self.terminal_folders.get(&pid) {
            Some((at, cwds)) if at.elapsed() < Duration::from_secs(30) => cwds.clone(),
            _ => {
                let cwds = shell_folders(pid);
                if self.terminal_folders.len() > 64 {
                    self.terminal_folders.clear();
                }
                self.terminal_folders.insert(pid, (std::time::Instant::now(), cwds.clone()));
                cwds
            }
        };
        let named = title.and_then(|t| cwds.iter().find(|c| title_names(t, c)));
        let f = named.or_else(|| {
            let roots: HashSet<String> = cwds.iter().filter_map(|c| project_root(c, &home)).collect();
            (roots.len() == 1).then(|| cwds.iter().find(|c| project_root(c, &home).is_some()).unwrap())
        });
        f.and_then(|c| project_root(c, &home))
    }

    /// The folder of the terminal typed into in the last 3 seconds: the tty that last read a
    /// keystroke (its access time, the same clock `w` uses for idle time), the foreground process
    /// on it, that process's folder raised to its repo. Nothing when no terminal was typed into
    /// lately, so other apps are untouched.
    #[cfg(target_os = "macos")]
    fn typed_folder(&mut self) -> Option<String> {
        let home = std::env::var("HOME").ok()?;
        // One capture interval and a bit: a terminal typed into just before switching apps
        // doesn't lend its folder to the next app.
        let tty = last_typed_tty(&home, Duration::from_secs(3))?;
        if let Some((t, at, f)) = &self.typed_tty {
            if *t == tty && at.elapsed() < Duration::from_secs(10) {
                return f.clone();
            }
        }
        let f = tty_folder(&tty, &home);
        self.typed_tty = Some((tty, std::time::Instant::now(), f.clone()));
        f
    }

    #[cfg(target_os = "macos")]
    fn local_server(&mut self, port: u16) -> Option<String> {
        match self.local_servers.get(&port) {
            Some((at, folder)) if at.elapsed() < Duration::from_secs(30) => folder.clone(),
            _ => {
                let now = now_ms();
                let folder = match serving_folder(port) {
                    Some(f) => {
                        self.ports_dirty |= self.ports.seen(port, &f, now);
                        Some(f)
                    }
                    None => self.ports.recall(port, now),
                };
                self.local_servers.insert(port, (std::time::Instant::now(), folder.clone()));
                folder
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn sample(&mut self) -> Sample {
        let at = now_ms();
        let idle_secs = macos::idle_seconds();
        let screen_locked = macos::screen_locked();

        // Which apps open web links here (every browser, known by name or not), asked at the
        // start and every ten minutes: a browser installed since is picked up.
        if self.web_apps_checked.map_or(true, |t| t.elapsed() > Duration::from_secs(600)) {
            private::set_web_apps(macos::web_apps());
            self.web_apps_checked = Some(std::time::Instant::now());
        }
        if self.accessibility_checked.map_or(true, |t| t.elapsed() > Duration::from_secs(10)) {
            // Development builds only: the dumps hold text from the window in front (Slack and
            // Claude included), so a shipped build can never be switched into writing them.
            self.debug = cfg!(debug_assertions) && crate::store::default_path().with_file_name("debug").exists();
            self.accessibility = macos::accessibility_trusted();
            self.accessibility_checked = Some(std::time::Instant::now());
        }

        let front = if screen_locked { None } else { macos::frontmost_app() };
        let front_bundle = front.as_ref().map(|a| a.bundle_id.clone());
        let focus = if screen_locked {
            None
        } else {
            front
                .filter(|a| !IGNORED.contains(&a.bundle_id.as_str()) && !SELF_APPS.contains(&a.bundle_id.as_str()) && !self.excluded.contains(&a.bundle_id))
                .map(|app| {
                let mut title = if self.accessibility { self.title_for(app.pid) } else { None };
                let mut url = None;
                let mut project = None;
                let mut account = None;

                // A private browser window is counted as time only. Decided first, from the title and
                // Accessibility, so nothing else about the window is read once it is private.
                let mut private = private::is_browser(&app.bundle_id)
                    && private::is_private(
                        &app.bundle_id,
                        title.as_deref(),
                        &private::AxInfo { mode: None, markers: if self.accessibility && private::reads_markers(&app.bundle_id) { macos::window_markers(app.pid) } else { Vec::new() } },
                    );

                let profiled = CHROME_FAMILY.contains(&app.bundle_id.as_str());
                let scriptable = macos::is_scriptable_browser(&app.bundle_id);
                // The browser's own answer comes before any address is read: the tab answer says
                // whether the front window is private (it then carries no address or title). The
                // address bar is read only once the browser said the window is not private, or for
                // a browser that can't be asked, once the title and Accessibility said so.
                let tab = if !private && scriptable { self.tab_for(&app.bundle_id, &title) } else { None };
                if tab.as_ref().is_some_and(|t| t.2) {
                    private = true;
                }
                let confirmed = !private && (tab.is_some() || !scriptable);
                if profiled && self.accessibility && confirmed {
                    // Chrome-family: read the address bar of this exact process over Accessibility.
                    let fields = self.toolbar_for(app.pid, &title);
                    url = macos::address_bar(&fields);
                    let bundle = app.bundle_id.clone();
                    account = title.as_deref().and_then(|t| window_profile(t, &app.name, &|p| profiles::is_profile(&bundle, p)));
                    title = title.map(|t| page_title(&t, &app.name));
                    if self.debug {
                        self.debug_fields = Some(fields);
                    }
                }
                if !private && url.is_none() {
                    if let Some((tab_url, tab_title, _)) = tab {
                        let bundle = app.bundle_id.clone();
                        match title.as_deref().filter(|_| profiled).map(|w| browser_profile(w, &tab_title, &|p| profiles::is_profile(&bundle, p))) {
                            // Not Chrome-family, or no window title (no Accessibility): trust the tab.
                            None => url = Some(tab_url),
                            Some(Ok(profile)) => {
                                url = Some(tab_url);
                                account = profile;
                                // The page title as the browser names the tab, without what the
                                // window title adds after it.
                                if !tab_title.trim().is_empty() {
                                    title = Some(tab_title.trim().to_string());
                                }
                            }
                            // The tab does not belong to the window in front (a second instance of
                            // the browser answered): drop it rather than credit the wrong page.
                            Some(Err(())) => {}
                        }
                    }
                }
                if private {
                    title = None;
                    url = None;
                    account = None;
                }
                if app.bundle_id == claude::BUNDLE_ID {
                    // Only what the window shows counts; nothing is guessed. A thread (with its
                    // project, from the screen or remembered), else a project page, else a Code
                    // session open in the main pane, else just "Claude".
                    let sessions = self.claude.get_or_insert_with(|| claude::Sessions::new(claude::Sessions::default_root()));
                    account = sessions.account();
                    title = Some("Claude".into());
                    project = None;
                    if self.accessibility {
                        let screen = self.claude_screen(app.pid);
                        let known = screen.thread.as_ref().and_then(|t| self.thread_projects().get(t).cloned());
                        if let (Some(t), Some(p)) = (&screen.thread, &screen.project) {
                            if known.as_ref() != Some(p) {
                                self.remember_thread(t, p);
                            }
                        }
                        if let Some(t) = &screen.thread {
                            title = Some(format!("Thread: {t}"));
                            project = screen.project.clone().or(known);
                        } else if let Some(p) = &screen.project {
                            title = Some("Project chat".into());
                            project = Some(p.clone());
                        } else if let Some(name) = &screen.session {
                            let sessions = self.claude.as_mut().unwrap();
                            match sessions.by_title(name) {
                                Some(ctx) => {
                                    title = Some(ctx.title);
                                    project = ctx.project;
                                    account = ctx.account.or(account);
                                }
                                None => title = Some(format!("Code: {name}")),
                            }
                        } else if self.debug {
                            if let Some(fields) = &self.debug_fields {
                                let path = crate::store::default_path().with_file_name("last-ax-claude-unmatched.json");
                                let _ = std::fs::write(path, serde_json::to_vec_pretty(fields).unwrap_or_default());
                            }
                        }
                    }
                } else if app.bundle_id == notion::BUNDLE_ID {
                    let state = self.notion.get_or_insert_with(|| {
                        let (s, d) = notion::NotionState::default_paths();
                        notion::NotionState::new(s, d)
                    });
                    account = state.workspace(title.as_deref());
                } else if app.bundle_id == slack::BUNDLE_ID {
                    let state = self.slack.get_or_insert_with(|| slack::SlackState::new(slack::SlackState::default_path()));
                    account = state.workspace();
                    title = title.and_then(|t| slack::conversation(&t));
                    if self.debug && self.accessibility {
                        if self.electron_enabled != Some(app.pid) {
                            macos::enable_electron_accessibility(app.pid);
                            self.electron_enabled = Some(app.pid);
                        }
                        self.debug_fields = Some(macos::window_texts(app.pid, 400));
                    }
                }

                // A terminal or an editor: the folder its window is in (GH #25), so the matcher
                // can map its repo to a project like a Claude Code session's.
                // Typing into a terminal right now, in whatever app draws it (a terminal, an
                // editor's terminal, a multiplexer like tmux or Herdr, an agent workspace): the
                // folder of the shell or agent that read the keystrokes. Multiplexers run their
                // panes outside the window's own processes, so this is the one signal that sees
                // which pane is in front (a tester, 8 Dec: 3h36m in Herdr, all No project).
                #[cfg(target_os = "macos")]
                if project.is_none() && !private && !private::is_browser(&app.bundle_id) {
                    let key = app.pid;
                    match self.typed_folder() {
                        Some(f) => {
                            if self.typed_window.len() > 64 {
                                self.typed_window.clear();
                            }
                            self.typed_window.insert(key, (std::time::Instant::now(), f.clone()));
                            project = Some(f);
                        }
                        None => project = self.typed_window.get(&key).filter(|(at, _)| at.elapsed() < Duration::from_secs(15 * 60)).map(|(_, f)| f.clone()),
                    }
                }
                if project.is_none() && !private && self.accessibility && folder_app(&app.bundle_id) {
                    project = self.window_folder(app.pid, &app.bundle_id, title.as_deref());
                }

                // A page from a dev server on this Mac belongs to the project serving it.
                if project.is_none() {
                    if let Some(port) = url.as_deref().and_then(local_port) {
                        project = self.local_server(port);
                    }
                }

                Focus {
                    project: project.filter(|_| !private),
                    account,
                    domain: url.as_deref().and_then(domain_of),
                    url: url.as_deref().map(clean_url),
                    title,
                    private,
                    bundle_id: app.bundle_id,
                    app_name: app.name,
                }
            })
        };

        let focus = self.skip_excluded_site(focus);
        let focus = carry_self(front_bundle.as_deref(), focus, &self.last_focus);
        if focus.is_some() && !front_bundle.as_deref().is_some_and(|b| SELF_APPS.contains(&b)) {
            self.last_focus = focus.clone();
        }
        Sample { at, focus, idle_secs, screen_locked }
    }

    /// Windows: the program and window title in front, and idle time. No browser address, no
    /// Accessibility reads, no Chrome profile (see `windows.rs` for what is missing and why).
    #[cfg(target_os = "windows")]
    fn sample(&mut self) -> Sample {
        let at = now_ms();
        let idle_secs = windows::idle_seconds();
        let screen_locked = windows::screen_locked();
        let front = if screen_locked { None } else { windows::frontmost_app() };
        let front_bundle = front.as_ref().map(|a| a.bundle_id.clone());
        let front_carried = front.as_ref().is_some_and(|a| windows::carried(&a.bundle_id, a.title.as_deref()));
        let focus = front
            .filter(|a| !windows::IGNORED.contains(&a.bundle_id.as_str()) && !SELF_APPS.contains(&a.bundle_id.as_str()) && !windows::carried(&a.bundle_id, a.title.as_deref()) && !self.excluded.contains(&a.bundle_id))
            .map(|app| {
                let mut title = app.title.clone();
                let mut account = None;
                // Windows titles carry the private-window markers ("(Incognito)", "[InPrivate]",
                // "Private Browsing"), so the title alone decides, before anything else is kept.
                let private = private::is_browser(&app.bundle_id) && private::is_private(&app.bundle_id, title.as_deref(), &private::AxInfo::default());
                let mut url = None;
                if private::is_browser(&app.bundle_id) && !private {
                    url = self.win_address(&app.bundle_id, app.hwnd, &title);
                }
                if CHROME_FAMILY.contains(&app.bundle_id.as_str()) {
                    title = title.map(|t| page_title(&t, &app.name));
                } else if app.bundle_id.starts_with("org.mozilla.") {
                    // "Page — Mozilla Firefox"
                    title = title.map(|t| t.trim_end_matches("Mozilla Firefox").trim_end().trim_end_matches(['—', '-']).trim_end().to_string());
                }
                if app.bundle_id == claude::BUNDLE_ID {
                    title = Some("Claude".into());
                } else if app.bundle_id == slack::BUNDLE_ID {
                    title = title.and_then(|t| slack::conversation(&t));
                }
                if private {
                    title = None;
                    url = None;
                    account = None;
                }
                // A page from a dev server on this computer belongs to the project serving it (only
                // remembered ports on Windows: there is no lsof).
                let project = url.as_deref().and_then(local_port).and_then(|port| self.ports.recall(port, at));
                Focus { project, account, domain: url.as_deref().and_then(domain_of), url: url.as_deref().map(clean_url), title, private, bundle_id: app.bundle_id, app_name: app.name }
            });
        let focus = self.skip_excluded_site(focus);
        let carried = front_carried || front_bundle.as_deref().is_some_and(|b| SELF_APPS.contains(&b));
        let focus = if carried { self.last_focus.clone() } else { focus };
        if focus.is_some() && !carried {
            self.last_focus = focus.clone();
        }
        Sample { at, focus, idle_secs, screen_locked }
    }

    /// The browser's address over UI Automation, re-read when the title changes or every 5 s.
    #[cfg(target_os = "windows")]
    fn win_address(&mut self, bundle_id: &str, hwnd: isize, title: &Option<String>) -> Option<String> {
        if let Some(c) = &self.tab_cache {
            if c.bundle_id == bundle_id && &c.title == title && c.at.elapsed() < Duration::from_secs(5) {
                return c.tab.as_ref().map(|t| t.0.clone());
            }
        }
        if self.uia.is_none() {
            self.uia = windows::Uia::new();
        }
        let url = self.uia.as_ref().and_then(|u| u.address_bar(hwnd)).as_deref().and_then(windows::address_to_url);
        self.tab_cache = Some(TabCache {
            bundle_id: bundle_id.to_string(),
            title: title.clone(),
            tab: url.clone().map(|u| (u, String::new(), false)),
            at: std::time::Instant::now(),
        });
        url
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    fn sample(&mut self) -> Sample {
        Sample { at: now_ms(), focus: None, idle_secs: 0.0, screen_locked: false }
    }

    #[cfg(target_os = "macos")]
    fn title_for(&mut self, pid: i32) -> Option<String> {
        match macos::window_title(pid) {
            Some(title) => {
                self.title_cache = Some(TitleCache { pid, title: title.clone(), at: std::time::Instant::now() });
                Some(title)
            }
            None => self
                .title_cache
                .as_ref()
                .filter(|c| c.pid == pid && c.at.elapsed() < Duration::from_secs(10))
                .map(|c| c.title.clone()),
        }
    }

    /// Claude's project and thread on screen, read at most every 6 seconds (the window tree can be
    /// large). Switches on Electron's accessibility tree the first time. Only names are read: see
    /// `macos::claude_names`.
    #[cfg(target_os = "macos")]
    fn claude_screen(&mut self, pid: i32) -> claude::Screen {
        if let Some((p, at, screen)) = &self.claude_screen_cache {
            if *p == pid && at.elapsed() < Duration::from_secs(6) {
                return screen.clone();
            }
        }
        if self.electron_enabled != Some(pid) {
            macos::enable_electron_accessibility(pid);
            self.electron_enabled = Some(pid);
        }
        // Names only (project, thread, session): the words of the conversation are never read.
        let fields = macos::claude_names(pid);
        let screen = claude::read_screen(&fields);
        if self.debug {
            self.debug_fields = Some(fields);
        }
        self.claude_screen_cache = Some((pid, std::time::Instant::now(), screen.clone()));
        screen
    }

    /// Which project each Claude thread belongs to, as seen in the main window. Kept in
    /// `claude-threads.json` next to the database so it survives restarts.
    fn thread_projects(&mut self) -> &std::collections::HashMap<String, String> {
        self.claude_threads.get_or_insert_with(|| {
            std::fs::read(crate::store::default_path().with_file_name("claude-threads.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default()
        })
    }

    fn remember_thread(&mut self, thread: &str, project: &str) {
        let _ = self.thread_projects();
        if let Some(map) = &mut self.claude_threads {
            map.insert(thread.to_string(), project.to_string());
            let _ = std::fs::write(
                crate::store::default_path().with_file_name("claude-threads.json"),
                serde_json::to_vec_pretty(map).unwrap_or_default(),
            );
        }
    }

    /// The toolbar of the window in front, re-read when the window title changes or every 5 seconds.
    #[cfg(target_os = "macos")]
    fn toolbar_for(&mut self, pid: i32, title: &Option<String>) -> Vec<macos::AxField> {
        if let Some((p, t, at, fields)) = &self.toolbar_cache {
            if *p == pid && t == title && at.elapsed() < Duration::from_secs(5) {
                return fields.clone();
            }
        }
        let fields = macos::toolbar_fields(pid);
        self.toolbar_cache = Some((pid, title.clone(), std::time::Instant::now(), fields.clone()));
        fields
    }

    /// The front tab's URL and title.
    #[cfg(target_os = "macos")]
    fn tab_for(&mut self, bundle_id: &str, title: &Option<String>) -> Option<(String, String, bool)> {
        if let Some(c) = &self.tab_cache {
            if c.bundle_id == bundle_id && &c.title == title && c.at.elapsed() < Duration::from_secs(10) {
                return c.tab.clone();
            }
        }
        let tab = macos::browser_tab(bundle_id).map(|t| (t.url, t.title, t.private));
        self.tab_cache = Some(TabCache {
            bundle_id: bundle_id.to_string(),
            title: title.clone(),
            tab: tab.clone(),
            at: std::time::Instant::now(),
        });
        tab
    }
}

/// Browsers that title windows "<tab title> - <profile>" when several profiles are open.
const CHROME_FAMILY: &[&str] = &[
    "com.google.Chrome",
    "com.google.Chrome.beta",
    "com.google.Chrome.dev",
    "com.brave.Browser",
    "com.microsoft.edgemac",
    "com.vivaldi.Vivaldi",
    "org.chromium.Chromium",
];

/// The profile of a Chrome-family window. With one profile Chrome titles windows
/// "<tab> - Google Chrome"; with several, "<tab> - Google Chrome - <profile>". Only a name
/// `is_profile` accepts (one the browser really has, `profiles::is_profile`) counts.
pub fn window_profile(window_title: &str, app_name: &str, is_profile: &dyn Fn(&str) -> bool) -> Option<String> {
    if window_title.ends_with(&format!(" - {app_name}")) {
        return None;
    }
    let (_, profile) = window_title.rsplit_once(&format!(" - {app_name} - "))?;
    let profile = profile.trim();
    (!profile.is_empty() && is_profile(profile)).then(|| profile.to_string())
}

/// Just the page: "Inbox - Gmail - Audio playing - Google Chrome - Work" gives "Inbox - Gmail".
pub fn page_title(window_title: &str, app_name: &str) -> String {
    let mut t = match window_title.rfind(&format!(" - {app_name}")) {
        Some(i) => &window_title[..i],
        None => window_title,
    };
    while let Some((head, last)) = t.rsplit_once(" - ") {
        if BROWSER_INDICATORS.iter().any(|i| i.eq_ignore_ascii_case(last.trim())) {
            t = head;
        } else {
            break;
        }
    }
    t.trim().to_string()
}

/// Chrome puts what it is doing at the end of the window title ("Audio playing"); none of it is a
/// profile name.
const BROWSER_INDICATORS: &[&str] = &[
    "Audio playing",
    "Audio muted",
    "Camera recording",
    "Microphone recording",
    "Camera or microphone recording",
    "Camera and microphone recording",
    "Sharing screen",
    "Sharing tab",
    "Sharing window",
    "Sharing your screen",
    "Bluetooth device connected",
    "USB device connected",
    "Serial port connected",
    "HID device connected",
    "Network error",
    "Incognito",
    "Google Chrome",
];

/// The browser profile, from the window title. With more than one profile open, Chrome titles each
/// window "<tab title> - <profile>", with whatever Chrome adds in between ("High memory usage -
/// 954 MB"): the last part `is_profile` accepts is the profile. `Ok(None)` means none is named;
/// `Err` means the tab is not the one in this window at all.
pub fn browser_profile(window_title: &str, tab_title: &str, is_profile: &dyn Fn(&str) -> bool) -> Result<Option<String>, ()> {
    let window = window_title.trim();
    let tab = tab_title.trim();
    if tab.is_empty() {
        return Ok(None);
    }
    let Some(rest) = window.strip_prefix(tab) else { return Err(()) };
    let parts: Vec<&str> = rest
        .split(" - ")
        .flat_map(|p| p.split(" \u{2013} "))
        .map(str::trim)
        .filter(|p| !p.is_empty() && !BROWSER_INDICATORS.iter().any(|i| i.eq_ignore_ascii_case(p)))
        .collect();
    Ok(parts.iter().rev().find(|p| is_profile(p)).map(|p| p.to_string()))
}

/// The address as MyDay keeps it: where the page is, without what was asked of it. The query
/// string and the fragment go (they carry search terms, sign-in codes, reset links and document
/// ids), and so does a user name or password written into the address.
pub fn clean_url(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(mut u) => {
            u.set_query(None);
            u.set_fragment(None);
            let _ = u.set_username("");
            let _ = u.set_password(None);
            u.to_string()
        }
        Err(_) => url.split(['?', '#']).next().unwrap_or(url).to_string(),
    }
}

/// `https://www.github.com/x` gives `github.com`. A dev server on this Mac keeps its port
/// (`localhost:3000`), since each port is usually a different app.
pub fn domain_of(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?.to_lowercase();
    if is_local_host(&host) {
        return Some(match parsed.port_or_known_default() {
            Some(port) => format!("{host}:{port}"),
            None => host,
        });
    }
    Some(host.strip_prefix("www.").unwrap_or(&host).to_string())
}

/// localhost, 127.0.0.1, ::1, 0.0.0.0 and *.localhost.
pub fn is_local_host(host: &str) -> bool {
    let h = host.trim_start_matches('[').trim_end_matches(']');
    matches!(h, "localhost" | "127.0.0.1" | "::1" | "0.0.0.0") || h.ends_with(".localhost")
}

/// The port of a URL served by this Mac.
fn local_port(url: &str) -> Option<u16> {
    let parsed = url::Url::parse(url).ok()?;
    is_local_host(parsed.host_str()?).then(|| parsed.port_or_known_default()).flatten()
}

/// Dev-server ports to the folder last seen serving them and when (Unix ms), saved in settings,
/// so a page whose server has stopped (or that lsof missed) keeps its project for 12 hours.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct PortMemory(HashMap<u16, (String, i64)>);

impl PortMemory {
    const KEY: &'static str = "local_servers";
    const KEEP_MS: i64 = 12 * 3_600_000;

    /// Notes `folder` serving `port`. True when worth saving: a new folder, or the last save is
    /// over 10 minutes old.
    fn seen(&mut self, port: u16, folder: &str, now: i64) -> bool {
        let changed = self.0.get(&port).is_none_or(|(f, at)| f != folder || now - at > 10 * 60_000);
        if changed {
            self.0.insert(port, (folder.to_string(), now));
            self.0.retain(|_, (_, at)| now - *at < Self::KEEP_MS);
        }
        changed
    }

    /// The folder `port` was serving up to 12 hours ago.
    fn recall(&self, port: u16, now: i64) -> Option<String> {
        self.0.get(&port).filter(|(_, at)| now - at < Self::KEEP_MS).map(|(f, _)| f.clone())
    }
}

/// Terminals: their window is a shell in some folder.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn is_terminal(bundle: &str) -> bool {
    matches!(
        bundle,
        "com.apple.Terminal" | "com.googlecode.iterm2" | "com.mitchellh.ghostty" | "dev.warp.Warp-Stable" | "net.kovidgoyal.kitty" | "org.alacritty" | "io.alacritty" | "com.github.wez.wezterm" | "co.zeit.hyper" | "com.raphaelamorim.rio"
    )
}

/// Apps whose window works in a folder: terminals and code editors.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn folder_app(bundle: &str) -> bool {
    is_terminal(bundle)
        || matches!(
            bundle,
            "com.microsoft.VSCode" | "com.microsoft.VSCodeInsiders" | "com.todesktop.230313mzl4w4u92" | "dev.zed.Zed" | "com.apple.dt.Xcode" | "com.exafunction.windsurf" | "com.sublimetext.4" | "com.panic.Nova" | "com.barebones.bbedit" | "com.vscodium"
        )
        || bundle.starts_with("com.jetbrains.")
}

/// A folder written in a window title: "host: ~/code/x", "~/code/x — zsh", "/Users/me/code/x".
/// The longest leading part of the path that is a folder on disk, raised to its repo.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn title_folder(title: &str, home: &str) -> Option<String> {
    for (i, _) in title.match_indices(['~', '/']) {
        let rest = &title[i..];
        // A path starts a word: at the start, or after a space, a colon or a bracket.
        let before = title[..i].chars().last();
        if before.is_some_and(|c| !(c.is_whitespace() || ":([\"'".contains(c))) {
            continue;
        }
        let path = if let Some(r) = rest.strip_prefix('~') {
            if !(r.is_empty() || r.starts_with('/')) {
                continue;
            }
            format!("{home}{r}")
        } else {
            rest.to_string()
        };
        // Cut at the title's separators, then shorten word by word until a folder exists.
        let path = path.split([' ', '—', '–', '|', ')', ']', '"', '\'']).next().unwrap_or("").trim_end_matches(['/', ':', ',']).to_string();
        let mut p = std::path::PathBuf::from(&path);
        while !p.as_os_str().is_empty() {
            if p.is_dir() {
                return project_root(&p.to_string_lossy(), home);
            }
            if !p.pop() {
                break;
            }
        }
    }
    None
}

/// True when a title ends with, or says as a word, the last name of `folder` ("host: myday",
/// "myday — zsh").
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn title_names(title: &str, folder: &str) -> bool {
    let name = myday_core::model::folder_name(folder);
    !name.is_empty() && title.split(|c: char| c.is_whitespace() || ":/—–|()[]".contains(c)).any(|w| w == name)
}

/// The working folders of the shells under a terminal app (its child processes and theirs).
#[cfg(target_os = "macos")]
fn shell_folders(pid: i32) -> Vec<String> {
    use std::process::Command;
    let Ok(out) = Command::new("/bin/ps").args(["-A", "-o", "pid=,ppid="]).output() else { return Vec::new() };
    let pairs: Vec<(i32, i32)> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
        })
        .collect();
    let mut tree = vec![pid];
    let mut i = 0;
    while i < tree.len() && tree.len() < 200 {
        let parent = tree[i];
        tree.extend(pairs.iter().filter(|(_, pp)| *pp == parent).map(|(p, _)| *p));
        i += 1;
    }
    let kids: Vec<String> = tree[1..].iter().map(|p| p.to_string()).collect();
    if kids.is_empty() {
        return Vec::new();
    }
    let Ok(out) = Command::new("/usr/sbin/lsof").args(["-a", "-p", &kids.join(","), "-d", "cwd", "-Fn"]).output() else { return Vec::new() };
    let mut out: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.strip_prefix('n').map(String::from)).collect();
    out.sort();
    out.dedup();
    out
}

/// The terminal device (e.g. "ttys004") of this user that read a keystroke within `within`: the
/// newest access time among /dev/ttys*. A shell or agent reads its tty only when you type.
/// Unix only (tty access times); Windows has no /dev/ttys*.
#[cfg(unix)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn last_typed_tty(home: &str, within: Duration) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let me = std::fs::metadata(home).ok()?.uid();
    let now = SystemTime::now();
    std::fs::read_dir("/dev")
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("ttys"))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            (m.uid() == me).then_some(())?;
            Some((m.accessed().ok()?, e.file_name().to_string_lossy().into_owned()))
        })
        .filter(|(t, _)| now.duration_since(*t).map_or(true, |d| d <= within))
        .max_by_key(|(t, _)| *t)
        .map(|(_, n)| n)
}

/// The folder of the foreground process on terminal `tty` (ps marks it "+"), raised to its repo.
/// When several share the foreground (a pipeline), the deepest folder wins.
#[cfg(target_os = "macos")]
fn tty_folder(tty: &str, home: &str) -> Option<String> {
    use std::process::Command;
    let out = Command::new("/bin/ps").args(["-A", "-o", "pid=,stat=,tty="]).output().ok()?;
    let pids = fg_pids(&String::from_utf8_lossy(&out.stdout), tty);
    if pids.is_empty() {
        return None;
    }
    let out = Command::new("/usr/sbin/lsof").args(["-a", "-p", &pids.join(","), "-d", "cwd", "-Fn"]).output().ok()?;
    let cwds: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.strip_prefix('n').map(String::from)).collect();
    cwds.iter().filter_map(|c| project_root(c, home)).max_by_key(|c| c.len())
}

/// The foreground pids on `tty` in `ps -o pid=,stat=,tty=` output (ps writes "s004" for ttys004).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn fg_pids(ps: &str, tty: &str) -> Vec<String> {
    ps.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let (pid, stat, t) = (it.next()?, it.next()?, it.next()?);
            let same = t == tty || format!("tty{t}") == tty;
            (same && stat.contains('+')).then(|| pid.to_string())
        })
        .collect()
}

/// The project folder of the process listening on `port`: its working directory, raised to the
/// enclosing git repository. Only folders inside the home folder count, so system services and
/// Docker (working directory "/") give nothing.
#[cfg(target_os = "macos")]
fn serving_folder(port: u16) -> Option<String> {
    use std::process::Command;
    let home = std::env::var("HOME").ok()?;
    let out = Command::new("/usr/sbin/lsof").args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN", "-Fp"]).output().ok()?;
    let pids: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.strip_prefix('p').map(String::from)).collect();
    pids.iter().find_map(|pid| {
        let out = Command::new("/usr/sbin/lsof").args(["-a", "-p", pid, "-d", "cwd", "-Fn"]).output().ok()?;
        let cwd = String::from_utf8_lossy(&out.stdout).lines().find_map(|l| l.strip_prefix('n').map(String::from))?;
        project_root(&cwd, &home)
    })
}

/// `cwd` raised to the nearest folder with a `.git`, staying inside `home`; `cwd` itself when
/// there is none. Nothing for `home` itself or anything outside it.
fn project_root(cwd: &str, home: &str) -> Option<String> {
    let home = std::path::Path::new(home);
    let cwd = std::path::Path::new(cwd);
    if !cwd.starts_with(home) || cwd == home {
        return None;
    }
    let root = cwd.ancestors().take_while(|a| *a != home).find(|a| a.join(".git").exists()).unwrap_or(cwd);
    Some(root.to_string_lossy().into_owned())
}

#[cfg(test)]
mod self_tests {
    use super::*;

    #[test]
    fn a_page_on_an_excluded_site_is_skipped_entirely() {
        let page = |domain: &str| Focus { bundle_id: "com.google.Chrome".into(), app_name: "Google Chrome".into(), title: Some("Page".into()), domain: Some(domain.into()), url: Some(format!("https://{domain}/")), project: None, account: None, private: false };
        let mut probe = Probe { excluded: [sites::key("youtube.com")].into_iter().collect(), ..Probe::default() };
        probe.last_focus = Some(page("github.com"));
        assert_eq!(probe.skip_excluded_site(Some(page("m.youtube.com"))), None);
        assert_eq!(probe.last_focus, None, "clicking MyDay from the page does not carry the page before it");
        assert_eq!(probe.skip_excluded_site(Some(page("github.com"))), Some(page("github.com")));
        assert_eq!(probe.skip_excluded_site(None), None);
    }

    #[test]
    fn the_typed_terminal_is_its_foreground_process() {
        let ps = "  101 Ss   s004\n  202 S+   s004\n  203 S+   s004\n  303 S+   s005\n  404 S    ??\n";
        assert_eq!(fg_pids(ps, "ttys004"), vec!["202", "203"]);
        assert_eq!(fg_pids(ps, "ttys005"), vec!["303"]);
        assert!(fg_pids(ps, "ttys009").is_empty());
    }

    #[test]
    fn a_terminal_title_names_its_folder() {
        let home = std::env::temp_dir().join(format!("myday-tf-{}", std::process::id()));
        std::fs::create_dir_all(home.join("code/Kontra/.git")).unwrap();
        std::fs::create_dir_all(home.join("code/Kontra/src/app")).unwrap();
        let h = home.to_string_lossy().to_string();
        let repo = home.join("code/Kontra").to_string_lossy().to_string();
        assert_eq!(title_folder("mohameds-MacBook-Pro.local: ~/code/Kontra/src/app", &h), Some(repo.clone()));
        assert_eq!(title_folder("~/code/Kontra — zsh", &h), Some(repo.clone()));
        assert_eq!(title_folder(&format!("{h}/code/Kontra/src (main)"), &h), Some(repo.clone()));
        // No path, the home folder itself, or a word that only looks like one: nothing.
        assert_eq!(title_folder("✳ Fix the login bug", &h), None);
        assert_eq!(title_folder("host: ~", &h), None);
        assert_eq!(title_folder("Notes — Obsidian 1.7.4", &h), None);
        assert!(title_names("mohameds-MacBook-Pro.local: Kontra", &repo));
        assert!(!title_names("Kontract notes", &repo));
        assert!(is_terminal("com.mitchellh.ghostty") && folder_app("com.jetbrains.goland") && !folder_app("com.google.Chrome"));
        std::fs::remove_dir_all(&home).ok();
    }


    fn f(app: &str) -> Focus {
        Focus { bundle_id: app.into(), app_name: app.into(), title: None, url: None, domain: None, project: None, account: None, private: false }
    }

    #[test]
    fn an_address_is_kept_without_its_query_fragment_or_login() {
        assert_eq!(clean_url("https://accounts.example.com/reset?token=abc123&email=a%40b.co#step2"), "https://accounts.example.com/reset");
        assert_eq!(clean_url("https://user:secret@github.com/Owner/repo/pull/5?diff=split"), "https://github.com/Owner/repo/pull/5");
        assert_eq!(clean_url("http://localhost:3000/#/settings"), "http://localhost:3000/");
        assert_eq!(clean_url("https://mail.google.com/mail/u/0/#inbox/FMfcgzQ"), "https://mail.google.com/mail/u/0/");
        assert_eq!(clean_url("not a url?x=1#y"), "not a url");
        // The site and a dev server's port are read the same way afterwards.
        assert_eq!(domain_of(&clean_url("https://www.GitHub.com/a/b?c=1")).as_deref(), Some("github.com"));
        assert_eq!(local_port(&clean_url("http://localhost:3000/w?x=1")), Some(3000));
    }

    #[test]
    fn myday_in_front_keeps_the_previous_activity() {
        let last = Some(f("com.todesktop.cursor"));
        assert_eq!(carry_self(Some("com.pedanticdesign.myday"), None, &last), last);
        assert_eq!(carry_self(Some("com.ghaithayadi.uptime"), None, &last), last);
        assert_eq!(carry_self(Some("com.apple.Safari"), Some(f("com.apple.Safari")), &last), Some(f("com.apple.Safari")));
        // The lock screen is still nobody.
        assert_eq!(carry_self(Some("com.apple.loginwindow"), None, &last), None);
    }
}

#[cfg(test)]
mod tests {
    use super::{browser_profile, domain_of};

    /// What the system lists as browsers on this Mac, and which of them can be asked about a
    /// private window the way Chrome can. `cargo test web_apps_live -- --ignored --nocapture`
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn web_apps_live() {
        let apps = super::macos::web_apps();
        super::private::set_web_apps(apps.clone());
        for a in &apps {
            println!("WEBAPP {a} known_by_name={} asks_like_chrome={}", !super::private::reads_markers(a) || a.starts_with("com.apple.Safari"), super::macos::is_scriptable_browser(a));
        }
        assert!(apps.iter().any(|a| a.eq_ignore_ascii_case("com.apple.Safari")), "{apps:?}");
    }

    /// `cargo test icons_live -- --ignored --nocapture`
    #[test]
    #[ignore]
    #[cfg(target_os = "macos")]
    fn icons_live() {
        let dir = std::env::temp_dir().join("uptime-icons-test");
        for id in ["com.anthropic.claudefordesktop", "com.google.Chrome", "com.apple.systempreferences", "com.apple.finder", "no.such.app"] {
            let png = super::macos::app_icon_png(id, &dir);
            println!("{id}: {:?} bytes", png.as_ref().map(|b| b.len()));
            if let Some(b) = png { std::fs::write(dir.join(format!("{id}.out.png")), b).unwrap(); }
        }
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn address_bar_finds_the_url_field() {
        use super::macos::{address_bar, AxField};
        let f = |role: &str, description: &str, value: &str| AxField { role: role.into(), description: description.into(), value: value.into(), state: String::new() };
        let toolbar = vec![
            f("AXButton", "Back", ""),
            f("AXButton", "Reload", ""),
            f("AXTextField", "Address and search bar", "github.com/Ghaith-Ayadi/Uptime"),
            f("AXButton", "Ghaith", ""),
        ];
        assert_eq!(address_bar(&toolbar).as_deref(), Some("https://github.com/Ghaith-Ayadi/Uptime"));
        // A localized description still works when the value looks like an address.
        assert_eq!(address_bar(&[f("AXTextField", "Adressleiste", "https://news.ycombinator.com/")]).as_deref(), Some("https://news.ycombinator.com/"));
        // A search being typed is not an address.
        assert_eq!(address_bar(&[f("AXTextField", "Address and search bar", "time tracker mac")]), None);
        assert_eq!(address_bar(&[f("AXTextField", "Find in page", "hello")]), None);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn window_profile_from_title() {
        use super::window_profile;
        let title = "Instagram - Audio playing - Google Chrome - Ghaith (\u{1F7E1} Personal)";
        let any = |_: &str| true;
        assert_eq!(window_profile(title, "Google Chrome", &any).as_deref(), Some("Ghaith (\u{1F7E1} Personal)"));
        assert_eq!(window_profile("Instagram - Google Chrome", "Google Chrome", &any), None);
        assert_eq!(window_profile("Docs - Brave Browser - Work", "Brave Browser", &any).as_deref(), Some("Work"));
        assert_eq!(window_profile("Sign in to whop.com", "Google Chrome", &any), None);
        // A name the browser has no profile for is not an account.
        assert_eq!(window_profile("Docs - Google Chrome - 954 MB", "Google Chrome", &|p| p == "Work"), None);
    }

    #[test]
    fn page_title_drops_app_profile_and_indicators() {
        use super::page_title;
        assert_eq!(page_title("Inbox - Gmail - Audio playing - Google Chrome - Work", "Google Chrome"), "Inbox - Gmail");
        assert_eq!(page_title("Instagram - Google Chrome", "Google Chrome"), "Instagram");
        assert_eq!(page_title("Plain title", "Google Chrome"), "Plain title");
    }

    #[test]
    fn browser_profile_from_window_title() {
        let any = |_: &str| true;
        assert_eq!(browser_profile("Inbox - Gmail", "Inbox - Gmail", &any), Ok(None));
        assert_eq!(browser_profile("Inbox - Gmail - Work", "Inbox - Gmail", &any), Ok(Some("Work".into())));
        assert_eq!(browser_profile("Lofi - YouTube - Audio playing - Personal", "Lofi - YouTube", &any), Ok(Some("Personal".into())));
        assert_eq!(browser_profile("Lofi - YouTube - Audio playing", "Lofi - YouTube", &any), Ok(None));
        assert_eq!(browser_profile("Docs \u{2013} Altavia", "Docs", &any), Ok(Some("Altavia".into())));
        assert_eq!(browser_profile("Something else - Work", "Inbox", &any), Err(()));
        assert_eq!(browser_profile("Anything", "", &any), Ok(None));
        // Chrome's memory note is not a profile; the real one is found wherever it sits.
        let known = |p: &str| ["Work", "Ghaith (Personal)"].contains(&p);
        let stripe = "Atlas \u{2013} Pedantic design, LLC \u{2013} Stripe";
        assert_eq!(browser_profile(&format!("{stripe} - High memory usage - 954 MB"), stripe, &known), Ok(None));
        assert_eq!(browser_profile(&format!("{stripe} - High memory usage - 954 MB - Work"), stripe, &known), Ok(Some("Work".into())));
        assert_eq!(browser_profile(&format!("{stripe} - Ghaith (Personal) - High memory usage - 954 MB"), stripe, &known), Ok(Some("Ghaith (Personal)".into())));
    }

    /// Reads this Mac for real. Run with `cargo test probe_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    #[cfg(target_os = "macos")]
    fn probe_live() {
        let mut p = super::Probe::default();
        for _ in 0..3 {
            let s = p.sample();
            println!("at={} idle={:.1}s locked={} accessibility={} focus={:?}", s.at, s.idle_secs, s.screen_locked, p.accessibility, s.focus);
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        let s = p.sample();
        assert!(s.at > 0 && s.idle_secs >= 0.0);
    }

    #[test]
    fn domain_strips_www_and_path() {
        assert_eq!(domain_of("https://www.GitHub.com/a/b?c=1").as_deref(), Some("github.com"));
        assert_eq!(domain_of("http://localhost:3000/").as_deref(), Some("localhost:3000"));
        assert_eq!(domain_of("https://127.0.0.1/x").as_deref(), Some("127.0.0.1:443"));
        assert_eq!(domain_of("http://app.localhost:5173").as_deref(), Some("app.localhost:5173"));
        assert_eq!(super::local_port("https://localhost:3000/w"), Some(3000));
        assert_eq!(super::local_port("https://github.com/"), None);
        assert_eq!(domain_of("not a url"), None);
    }

    #[test]
    fn ports_remember_their_folder_for_12_hours() {
        let mut m = super::PortMemory::default();
        let h = 3_600_000;
        assert!(m.seen(4322, "/u/glade-website", 0));
        assert!(!m.seen(4322, "/u/glade-website", 60_000), "a minute later is not worth a save");
        assert!(m.seen(4322, "/u/other", 120_000), "a new folder is");
        assert_eq!(m.recall(4322, 11 * h).as_deref(), Some("/u/other"));
        assert_eq!(m.recall(4322, 13 * h), None);
        assert_eq!(m.recall(3000, 0), None);
        // Saved as JSON in settings and read back.
        let back: super::PortMemory = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(back, m);
        // Old ports are dropped on the next save.
        m.seen(3000, "/u/x", 13 * h);
        assert_eq!(m.0.len(), 1);
    }

    #[test]
    fn project_root_stays_in_home() {
        let home = std::env::temp_dir().join(format!("uptime-root-{}", std::process::id()));
        let app = home.join("code/Repo/app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(home.join("code/Repo/.git")).unwrap();
        let h = home.to_string_lossy().to_string();
        assert_eq!(super::project_root(&app.to_string_lossy(), &h), Some(home.join("code/Repo").to_string_lossy().into_owned()));
        assert_eq!(super::project_root("/", &h), None);
        assert_eq!(super::project_root(&h, &h), None);
        let loose = home.join("loose");
        std::fs::create_dir_all(&loose).unwrap();
        assert_eq!(super::project_root(&loose.to_string_lossy(), &h), Some(loose.to_string_lossy().into_owned()));
        let _ = std::fs::remove_dir_all(home);
    }
}
