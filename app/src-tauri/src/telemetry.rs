//! App reports to PostHog: crash reports and one daily summary of how MyDay is running. On by
//! default, everywhere, with one switch to turn them off (Settings › Privacy on the Mac, Setup on
//! the iPhone; the Mac's switch turns the iPhone's off too). Ayadi, 15-16 Dec 2026: "we follow the
//! standard set by Mozilla and Proton". So nothing about the person's day is ever sent: no window
//! title, URL, app or site name, place, person, project or client name, screenshot, message, hours,
//! or how often they switch apps or tabs. Only how MyDay itself runs and is used.
//!
//! - Crash reports: a Rust panic or a web view error, as a PostHog `$exception`: the kind of
//!   error, a scrubbed message (quoted text, paths and long numbers removed) and where in MyDay's
//!   code it happened.
//! - Daily summary: once a day, how MyDay did yesterday, built on this device by
//!   [`daily_summary`]: how often it was sure, how often and how it was corrected (work vs play,
//!   project, client, as kinds never names), Quick check, how often MyDay was opened and for how
//!   long, which screens, whether the iPhone is paired and its data arriving, whether MyDay keeps
//!   itself up to date. And one `app_updated` event (from and to version) on a new version's first
//!   start.
//! - Switching off ([`switched_off`]) works like Firefox's deletion request: one last
//!   `telemetry_off` event names the install's random id so its reports can be deleted, local
//!   counters and unsent crash files are thrown away, and the id is forgotten. Switching back on
//!   starts a new id.
//!
//! Events go to the PostHog project with `app = "myday"`, a random id made only for this
//! (`telemetry_id`, not the sync device id), no person profile, no GeoIP and no IP kept. Sending
//! uses the system `curl` (macOS, and Windows 10 1803+), so no HTTP stack is added to the app. The
//! iPhone has no `curl`: it hands the request to `URLSession` through the phone plugin
//! ([`set_poster`]).
//!
//! - Freezes: a watchdog ([`watch_main_thread`]) pings the main thread every 2 s. When a ping
//!   waits 10 s, it saves a crash report of kind "hang" (no message, no window, just where: the
//!   main thread) and sends it like any crash report, so a deadlock like "Open my day" on Windows
//!   gets reported while the app is still stuck.

use crate::{capture, myday, store};
use rusqlite::Connection;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// PostHog's project token is write-only and public by design (web pages ship it). A build can
/// point elsewhere with MYDAY_POSTHOG_KEY / MYDAY_POSTHOG_HOST.
const KEY: &str = match option_env!("MYDAY_POSTHOG_KEY") {
    Some(k) => k,
    None => "phc_v7Edsy7uGdH6D4LdVUYmEBsYBZkCFjWjAsrPuJSSZg3A",
};
const HOST: &str = match option_env!("MYDAY_POSTHOG_HOST") {
    Some(h) => h,
    None => "https://eu.i.posthog.com",
};

/// The one switch the UI may set (see commands::set_setting): "off" stops everything, anything
/// else (and never set) is on. A new key, so the old opt-in boxes (`telemetry_crash`,
/// `telemetry_usage`, off by default) don't carry over.
pub const SWITCH: &str = "telemetry";
/// On the iPhone: the Mac's switch, as the Mac last sent it. Off there turns the phone off too.
pub const MAC_SWITCH: &str = "mac_telemetry";

/// Web view errors sent per launch, so a render loop cannot flood anything.
const JS_MAX_PER_LAUNCH: usize = 20;
static JS_SENT: AtomicUsize = AtomicUsize::new(0);

/// Sends one request (URL, JSON body) and returns the HTTP status. Set on the iPhone, where there
/// is no `curl` to run.
pub type Poster = Box<dyn Fn(&str, &str) -> Result<u16, String> + Send + Sync>;
static POSTER: OnceLock<Poster> = OnceLock::new();

pub fn set_poster(f: Poster) {
    let _ = POSTER.set(f);
}

/// Whether reports go out: on unless switched off here (or, on the iPhone, on the Mac).
pub fn enabled(conn: &Connection) -> bool {
    let off = |k: &str| myday::setting(conn, k).as_deref() == Some("off");
    !off(SWITCH) && !(cfg!(mobile) && off(MAC_SWITCH))
}

/// The switch went off (here, or on the Mac for an iPhone): the install's last report asks for its
/// reports to be deleted, then everything kept for later reports goes, and the id is forgotten so
/// switching back on starts a new one. Sent from its own thread; nothing waits for the network.
pub fn switched_off(conn: &Connection, db_path: &Path) {
    let _ = conn.execute_batch(COUNTS);
    let _ = conn.execute("DELETE FROM telemetry_counts", []);
    // Only next to a real database (an in-memory one has no folder of its own).
    let dir = Some(crash_dir(db_path)).filter(|_| db_path.parent().is_some_and(|p| !p.as_os_str().is_empty()));
    if let Some(Ok(entries)) = dir.map(std::fs::read_dir) {
        for e in entries.flatten() {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let Some(id) = myday::setting(conn, "telemetry_id") else { return };
    let _ = conn.execute("DELETE FROM settings WHERE key IN ('telemetry_id', 'telemetry_daily_sent', 'telemetry_last_sent')", []);
    let request = body_for(&id, "telemetry_off", Map::new());
    let _ = std::thread::Builder::new().name("telemetry".into()).spawn(move || {
        if let Err(e) = post(&request) {
            log::warn!("telemetry: deletion request not sent: {e}");
        }
    });
}

/// A random id made once for telemetry only, so its events cannot be tied to sync or anything else.
fn distinct_id(conn: &Connection) -> String {
    if let Some(id) = myday::setting(conn, "telemetry_id") {
        return id;
    }
    use std::hash::{BuildHasher, Hasher};
    let part = |salt: u64| {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(salt);
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        h.write_u32(std::process::id());
        h.finish()
    };
    let id = format!("{:016x}{:016x}", part(1), part(2));
    let _ = myday::set_setting(conn, "telemetry_id", &id);
    id
}

fn os() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        std::env::consts::OS
    }
}

/// The OS's major version only: "15" on macOS 15.1, "11" on Windows 11.
fn os_version() -> String {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("/usr/bin/sw_vers").arg("-productVersion").output();
        if let Ok(o) = out {
            return String::from_utf8_lossy(&o.stdout).trim().split('.').next().unwrap_or("").to_string();
        }
    }
    #[cfg(target_os = "windows")]
    {
        // "Microsoft Windows [Version 10.0.22631.4460]": build 22000 and up is Windows 11.
        let mut cmd = std::process::Command::new("cmd");
        cmd.args(["/C", "ver"]);
        no_window(&mut cmd);
        if let Ok(o) = cmd.output() {
            let s = String::from_utf8_lossy(&o.stdout);
            let build = s.split('.').nth(2).and_then(|b| b.trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<u32>().ok());
            return match build {
                Some(b) if b >= 22000 => "11".into(),
                Some(_) => "10".into(),
                None => String::new(),
            };
        }
    }
    String::new()
}

#[cfg(target_os = "windows")]
fn no_window(cmd: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
}
#[cfg(not(target_os = "windows"))]
fn no_window(_: &mut std::process::Command) {}

/// What every event carries besides its own properties.
fn base_properties() -> Map<String, Value> {
    let mut p = Map::new();
    p.insert("app".into(), json!("myday"));
    p.insert("app_version".into(), json!(env!("CARGO_PKG_VERSION")));
    p.insert("os".into(), json!(os()));
    p.insert("os_version".into(), json!(os_version()));
    p.insert("arch".into(), json!(std::env::consts::ARCH));
    p.insert("$lib".into(), json!("myday"));
    // No person profile, no location from the IP.
    p.insert("$process_person_profile".into(), json!(false));
    p.insert("$geoip_disable".into(), json!(true));
    p
}

/// The exact request body for one event, as sent (and as shown in the app's preview).
fn body(conn: &Connection, event: &str, props: Map<String, Value>) -> Value {
    body_for(&distinct_id(conn), event, props)
}

fn body_for(id: &str, event: &str, props: Map<String, Value>) -> Value {
    let mut p = base_properties();
    p.extend(props);
    json!({
        "api_key": KEY,
        "event": event,
        "distinct_id": id,
        "timestamp": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        "properties": Value::Object(p),
    })
}

fn post(body: &Value) -> Result<(), String> {
    use std::io::Write;
    if let Some(send) = POSTER.get() {
        let code = send(&format!("{HOST}/i/v0/e/"), &body.to_string())?;
        return if (200..300).contains(&code) { Ok(()) } else { Err(format!("PostHog answered {code}")) };
    }
    let mut cmd = std::process::Command::new(if cfg!(target_os = "windows") { "curl.exe" } else { "/usr/bin/curl" });
    cmd.args(["-sS", "-m", "15", "-o", if cfg!(target_os = "windows") { "NUL" } else { "/dev/null" }, "-w", "%{http_code}", "-X", "POST", "-H", "Content-Type: application/json", "--data-binary", "@-"])
        .arg(format!("{HOST}/i/v0/e/"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    no_window(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    child.stdin.take().ok_or("no stdin")?.write_all(body.to_string().as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let code = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if code.starts_with('2') {
        Ok(())
    } else {
        Err(format!("PostHog answered {code}: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

// ---------------------------------------------------------------------------------------------
// Crash reports
// ---------------------------------------------------------------------------------------------

/// Removes anything that could be the person's data from an error message: quoted text (titles,
/// names), paths, URLs, emails and long numbers. Keeps the shape ("called `Option::unwrap()` on a
/// `None` value") and caps the length.
pub fn scrub(msg: &str) -> String {
    let mut out = String::with_capacity(msg.len());
    let mut chars = msg.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' | '\'' | '“' | '‘' => {
                let close = match c {
                    '“' => '”',
                    '‘' => '’',
                    _ => c,
                };
                let mut inner = String::new();
                let mut closed = false;
                for n in chars.by_ref() {
                    if n == close {
                        closed = true;
                        break;
                    }
                    inner.push(n);
                }
                if closed {
                    out.push_str("\"…\"");
                } else {
                    out.push(c);
                    out.push_str(&inner);
                }
            }
            _ => out.push(c),
        }
    }
    let words: Vec<String> = out
        .split(' ')
        .map(|w| {
            let looks_private = w.contains('/') && w.len() > 1 // paths, URLs
                || w.contains('\\') && w.len() > 2 // Windows paths
                || w.contains('@') && w.contains('.') // emails
                || w.contains("://")
                || w.chars().filter(|c| c.is_ascii_digit()).count() >= 6; // ids, phone numbers, times
            if looks_private {
                "…".to_string()
            } else {
                w.to_string()
            }
        })
        .collect();
    let s = words.join(" ");
    if s.chars().count() > 300 {
        s.chars().take(300).collect::<String>() + "…"
    } else {
        s
    }
}

/// A source location is only kept when it is MyDay's own file, made relative ("src/myday.rs").
fn own_file(path: &str) -> Option<String> {
    let p = path.replace('\\', "/");
    for root in ["src-tauri/src/", "crates/myday-core/src/", "crates/"] {
        if let Some(i) = p.find(root) {
            return Some(p[i..].to_string());
        }
    }
    if p.starts_with("src/") {
        return Some(p);
    }
    None
}

fn crash_dir(db_path: &Path) -> PathBuf {
    db_path.with_file_name("crashes")
}

/// Records Rust panics on disk (on this computer only) and sends them if crash reports are on.
/// Chains the previous hook, so panics still print as before.
pub fn install_panic_hook(db_path: PathBuf) {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let raw = if let Some(s) = info.payload().downcast_ref::<&str>() {
            s.to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "panic".to_string()
        };
        let (file, line) = info.location().map(|l| (own_file(l.file()), l.line())).unwrap_or((None, 0));
        let report = json!({
            "kind": "panic",
            "message": scrub(&raw),
            "file": file,
            "line": line,
            "thread": std::thread::current().name().map(|n| if n == "main" { "main" } else { "other" }).unwrap_or("other"),
            "at": capture::now_ms(),
        });
        let dir = crash_dir(&db_path);
        if std::fs::create_dir_all(&dir).is_ok() {
            let _ = std::fs::write(dir.join(format!("{}.json", capture::now_ms())), report.to_string());
        }
        // Try to send now (a panic on a worker thread leaves the app running); whatever is left
        // goes on the next launch.
        let db = db_path.clone();
        let _ = std::thread::Builder::new().name("telemetry".into()).spawn(move || {
            if let Ok(c) = store::open(&db) {
                flush_crashes(&c, &db);
            }
        });
        prev(info);
    }));
}

/// Saves crash reports iOS handed over (MetricKit, see the phone plugin's `takeCrashes`) next to
/// the app's own, then sends them if crash reports are on. Only the shape of the crash is kept:
/// what killed the app, iOS's scrubbed reason and the crashed thread as binary + offset.
pub fn save_native_crashes(conn: &Connection, db_path: &Path, reports: &[Value]) {
    if reports.is_empty() {
        return;
    }
    let dir = crash_dir(db_path);
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    for (i, r) in reports.iter().enumerate() {
        let frames: Vec<Value> = r["frames"].as_array().map(|f| f.iter().take(60).map(|x| json!({ "binary": x["binary"].as_str().unwrap_or("?"), "symbol": x["symbol"].as_str().unwrap_or(""), "own": x["own"].as_bool().unwrap_or(false), "offset": x["offset"].as_i64().unwrap_or(0) })).collect()).unwrap_or_default();
        let report = json!({
            "kind": "native",
            "exception": scrub(r["exception"].as_str().unwrap_or("")),
            "reason": scrub(r["reason"].as_str().unwrap_or("")),
            "objc": scrub(r["objc"].as_str().unwrap_or("")),
            "app_build": r["app_build"].as_str().unwrap_or(""),
            "frames": frames,
            // What the app was doing before it quit on its own (no crash report from iOS).
            "crumbs": if r["kind"] == "exit" { last_crumbs(db_path) } else { Vec::new() },
            "at": r["at"].as_i64().unwrap_or_else(capture::now_ms),
        });
        let _ = std::fs::write(dir.join(format!("{}-{i}-native.json", capture::now_ms())), report.to_string());
    }
    flush_crashes(conn, db_path);
}

/// Breadcrumbs: the last screens and steps of this run ("day 2026-12-09", "panel open"), kept on
/// this device only. Sent only inside a crash report, and only when crash reports are on. They
/// say what the app was doing when it ended without a crash report (an `exit`).
const CRUMBS_KEPT: usize = 40;

fn crumbs_file(db_path: &Path, prev: bool) -> PathBuf {
    crash_dir(db_path).join(if prev { "crumbs.prev.txt" } else { "crumbs.txt" })
}

/// At launch: the last run's crumbs move aside for a report about how it ended.
pub fn rotate_crumbs(db_path: &Path) {
    let _ = std::fs::create_dir_all(crash_dir(db_path));
    let _ = std::fs::rename(crumbs_file(db_path, false), crumbs_file(db_path, true));
}

pub fn crumb(db_path: &Path, text: &str) {
    let path = crumbs_file(db_path, false);
    let mut lines: Vec<String> = std::fs::read_to_string(&path).unwrap_or_default().lines().map(String::from).collect();
    let t = chrono::Local::now().format("%H:%M:%S");
    lines.push(format!("{t} {}", scrub(&text.chars().take(120).collect::<String>())));
    let skip = lines.len().saturating_sub(CRUMBS_KEPT);
    let _ = std::fs::create_dir_all(crash_dir(db_path));
    let _ = std::fs::write(&path, lines[skip..].join("\n"));
}

fn crumbs_now(db_path: &Path) -> Vec<String> {
    std::fs::read_to_string(crumbs_file(db_path, false)).unwrap_or_default().lines().map(String::from).collect()
}

/// iOS ended the web view's own process (WebKit does this quietly, with no crash report, when a
/// page goes over its memory: Dec 10, the day before went black). Saved with the breadcrumbs of
/// this run and sent from another thread if crash reports are on.
pub fn record_webview_ended(db_path: &Path) {
    crumb(db_path, "web view process ended");
    let report = json!({ "kind": "webview", "crumbs": crumbs_now(db_path), "at": capture::now_ms() });
    let dir = crash_dir(db_path);
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(dir.join(format!("{}-webview.json", capture::now_ms())), report.to_string());
    }
    let db = db_path.to_path_buf();
    let _ = std::thread::Builder::new().name("telemetry".into()).spawn(move || {
        if let Ok(c) = store::open(&db) {
            flush_crashes(&c, &db);
        }
    });
}

fn last_crumbs(db_path: &Path) -> Vec<String> {
    std::fs::read_to_string(crumbs_file(db_path, true)).unwrap_or_default().lines().map(String::from).collect()
}

/// A web view error (window error or unhandled rejection), sent when reports are on.
pub fn record_js_error(conn: &Connection, db_path: &Path, message: &str, source: Option<&str>, line: Option<u32>) {
    crumb(db_path, &format!("js error: {message}"));
    if !enabled(conn) || JS_SENT.fetch_add(1, Ordering::Relaxed) >= JS_MAX_PER_LAUNCH {
        return;
    }
    // The bundle's file name ("assets/index-3f2a.js"), never a full URL.
    let file = source.and_then(|s| s.rsplit('/').next()).map(|s| s.split('?').next().unwrap_or(s).to_string());
    let report = json!({ "kind": "js", "message": scrub(message), "file": file, "line": line.unwrap_or(0), "at": capture::now_ms() });
    let dir = crash_dir(db_path);
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(dir.join(format!("{}-js.json", capture::now_ms())), report.to_string());
    }
    flush_crashes(conn, db_path);
}

fn exception_props(r: &Value) -> Map<String, Value> {
    let kind = r["kind"].as_str().unwrap_or("panic");
    let message = r["message"].as_str().unwrap_or("");
    let file = r["file"].as_str().unwrap_or("unknown");
    let line = r["line"].as_u64().unwrap_or(0);
    let mut p = Map::new();
    if kind == "hang" {
        let secs = r["secs"].as_u64().unwrap_or(0);
        p.insert(
            "$exception_list".into(),
            json!([{
                "type": "Hang",
                "value": format!("main thread did not answer for {secs} s"),
                "mechanism": { "handled": false, "synthetic": true },
                "stacktrace": { "type": "raw", "frames": [{ "filename": "main thread", "lineno": 0, "in_app": true, "platform": "custom", "lang": "rust", "function": "" }] },
            }]),
        );
        p.insert("$exception_level".into(), json!("fatal"));
        p.insert("$exception_fingerprint".into(), json!("hang:main"));
        p.insert("source".into(), json!("watchdog"));
        p.insert("hang_secs".into(), json!(secs));
        p.insert("uptime_min".into(), r["uptime_min"].clone());
        return p;
    }
    if kind == "webview" {
        p.insert(
            "$exception_list".into(),
            json!([{
                "type": "WebViewProcessEnded",
                "value": "iOS ended the web view's process (usually memory); the page was reloaded",
                "mechanism": { "handled": true, "synthetic": true },
                "stacktrace": { "type": "raw", "frames": [{ "filename": "web view", "lineno": 0, "in_app": true, "platform": "custom", "lang": "javascript", "function": "" }] },
            }]),
        );
        p.insert("$exception_level".into(), json!("fatal"));
        p.insert("$exception_fingerprint".into(), json!("webview:ended"));
        p.insert("source".into(), json!("ios"));
        p.insert("crumbs".into(), r["crumbs"].clone());
        return p;
    }
    if kind == "native" {
        let exception = r["exception"].as_str().filter(|s| !s.is_empty()).unwrap_or("crash");
        let objc = r["objc"].as_str().unwrap_or("");
        let reason = r["reason"].as_str().unwrap_or("");
        let value = [objc, reason].iter().copied().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" | ");
        let raw: Vec<&Value> = r["frames"].as_array().map(|f| f.iter().collect()).unwrap_or_default();
        // PostHog lists frames outermost first, the crashing one last.
        let frames: Vec<Value> = raw
            .iter()
            .rev()
            .map(|f| {
                let bin = f["binary"].as_str().unwrap_or("?");
                let sym = f["symbol"].as_str().filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| format!("{bin} + {}", f["offset"].as_i64().unwrap_or(0)));
                json!({ "filename": bin, "function": sym, "lineno": 0, "in_app": f["own"].as_bool().unwrap_or(false), "platform": "custom", "lang": "swift" })
            })
            .collect();
        // One issue per crash place: the first frame in MyDay's own binary, else the top frame.
        let top = raw.iter().find(|f| f["own"].as_bool().unwrap_or(false)).or(raw.first());
        let at = top.map(|f| format!("{}+{}", f["binary"].as_str().unwrap_or("?"), f["offset"].as_i64().unwrap_or(0))).unwrap_or_default();
        p.insert(
            "$exception_list".into(),
            json!([{
                "type": exception,
                "value": if value.is_empty() { exception.to_string() } else { value },
                "mechanism": { "handled": false, "synthetic": false },
                "stacktrace": { "type": "raw", "frames": frames },
            }]),
        );
        p.insert("$exception_level".into(), json!("fatal"));
        p.insert("$exception_fingerprint".into(), json!(format!("native:{exception}:{at}")));
        p.insert("source".into(), json!("ios"));
        p.insert("crashed_build".into(), r["app_build"].clone());
        p.insert("crashed_at".into(), r["at"].clone());
        if let Some(c) = r["crumbs"].as_array().filter(|c| !c.is_empty()) {
            p.insert("crumbs".into(), json!(c));
        }
        return p;
    }
    p.insert(
        "$exception_list".into(),
        json!([{
            "type": if kind == "js" { "WebViewError" } else { "panic" },
            "value": message,
            "mechanism": { "handled": false, "synthetic": false },
            "stacktrace": { "type": "raw", "frames": [{ "filename": file, "lineno": line, "in_app": true, "platform": "custom", "lang": if kind == "js" { "javascript" } else { "rust" }, "function": "" }] },
        }]),
    );
    p.insert("$exception_level".into(), json!(if kind == "js" { "error" } else { "fatal" }));
    // One issue per place in the code, whatever the scrubbed message says.
    p.insert("$exception_fingerprint".into(), json!(format!("{kind}:{file}:{line}")));
    p.insert("source".into(), json!(if kind == "js" { "webview" } else { "rust" }));
    p
}

/// Sends saved crash reports when reports are on; deletes them unsent when off, so nothing waits on
/// disk for a later "on".
pub fn flush_crashes(conn: &Connection, db_path: &Path) {
    let dir = crash_dir(db_path);
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    let send = enabled(conn);
    for e in entries.flatten() {
        let path = e.path();
        if path.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        if send {
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let Ok(report) = serde_json::from_str::<Value>(&text) else {
                let _ = std::fs::remove_file(&path);
                continue;
            };
            match post(&body(conn, "$exception", exception_props(&report))) {
                Ok(()) => {
                    let _ = std::fs::remove_file(&path);
                    let _ = myday::set_setting(conn, "telemetry_last_sent", &capture::now_ms().to_string());
                }
                Err(err) => {
                    log::warn!("telemetry: crash report not sent: {err}");
                    return;
                }
            }
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The daily summary
// ---------------------------------------------------------------------------------------------

/// Built-in categories are sent by id; categories the person added are all "custom", since their
/// names are theirs.
const BUILTIN: &[&str] = &["work", "play", "sleep", "move", "people", "other", "untracked", "away"];

fn cat_id(c: &str) -> &str {
    if BUILTIN.contains(&c) {
        c
    } else {
        "custom"
    }
}

fn pct(part: usize, whole: usize) -> i64 {
    if whole == 0 {
        0
    } else {
        ((part as f64) * 100.0 / (whole as f64)).round() as i64
    }
}

// Counters kept on this device between summaries: corrections, Quick check answers, time in
// MyDay, screens opened. Nothing is counted while reports are off.
const COUNTS: &str = "CREATE TABLE IF NOT EXISTS telemetry_counts (day TEXT NOT NULL, key TEXT NOT NULL, n INTEGER NOT NULL, PRIMARY KEY (day, key))";

pub fn bump(conn: &Connection, key: &str, n: i64) {
    if n <= 0 || !enabled(conn) {
        return;
    }
    let _ = conn.execute_batch(COUNTS);
    let _ = conn.execute(
        "INSERT INTO telemetry_counts (day, key, n) VALUES (?1, ?2, ?3) ON CONFLICT(day, key) DO UPDATE SET n = n + ?3",
        rusqlite::params![myday::today(), key, n],
    );
}

/// Counters the web view may bump: seconds with a MyDay window in front, and screens opened.
pub fn ui_key_ok(key: &str) -> bool {
    key == "myday_secs" || key.strip_prefix("screen.").is_some_and(|s| (1..=24).contains(&s.len()) && s.chars().all(|c| c.is_ascii_lowercase() || c == '-' || c == '_'))
}

fn counts(conn: &Connection, day: &str) -> Vec<(String, i64)> {
    let _ = conn.execute_batch(COUNTS);
    conn.prepare("SELECT key, n FROM telemetry_counts WHERE day = ?1 ORDER BY key")
        .and_then(|mut s| s.query_map([day], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .unwrap_or_default()
}

/// personal | client, for a project name (projects live in `clients`).
fn project_kind(conn: &Connection, name: &str) -> String {
    conn.query_row("SELECT kind FROM clients WHERE name = ?1", [name], |r| r.get(0)).unwrap_or_else(|_| "personal".into())
}

/// What kind of change a correction was, as counter keys: the category move ("work_to_play")
/// and the project move by kind ("client_to_personal", "client_to_other_client"). Never names.
pub fn correction_keys(old_cat: &str, old_kind: Option<&str>, old_project: Option<&str>, new_cat: &str, new_kind: Option<&str>, new_project: Option<&str>) -> Vec<String> {
    let mut keys = vec!["corrections.total".to_string()];
    if old_cat != new_cat {
        keys.push(format!("corrections.category.{}_to_{}", cat_id(old_cat), cat_id(new_cat)));
    } else {
        keys.push("corrections.category.same".into());
    }
    let kind = |k: Option<&str>| if k == Some("client") { "client" } else { "personal" };
    let p = match (old_project, new_project) {
        (None, None) => None,
        (None, Some(_)) => Some(format!("none_to_{}", kind(new_kind))),
        (Some(_), None) => Some(format!("{}_to_none", kind(old_kind))),
        (Some(a), Some(b)) if a == b => None,
        (Some(_), Some(_)) if kind(old_kind) == kind(new_kind) => Some(format!("{}_to_other_{}", kind(old_kind), kind(new_kind))),
        (Some(_), Some(_)) => Some(format!("{}_to_{}", kind(old_kind), kind(new_kind))),
    };
    if let Some(p) = p {
        keys.push(format!("corrections.project.{p}"));
    }
    keys
}

/// Counts one correction (Day view, Quick check, the phone): what MyDay said before, against the
/// fix. `source` is where it was made ("fix" or "quick_check").
pub fn note_fix(conn: &Connection, start: i64, end: i64, window_ids: &[i64], category: &str, project: Option<&str>, always: bool, source: &str) {
    if !enabled(conn) {
        return;
    }
    let Ok(view) = myday::build_day(conn, &myday::date_of(start), capture::now_ms()) else { return };
    // The card the fix lands on: the one holding its windows, else the one overlapping it most.
    let card = view
        .day
        .cards
        .iter()
        .filter(|c| window_ids.is_empty() || c.window_ids.iter().any(|w| window_ids.contains(w)))
        .max_by_key(|c| (c.end.min(end) - c.start.max(start)).max(0));
    let Some(card) = card else { return };
    let new_project = project.filter(|p| !p.trim().is_empty() && category == "work");
    let old_kind = card.project.as_deref().map(|p| project_kind(conn, p));
    let new_kind = new_project.map(|p| project_kind(conn, p));
    for k in correction_keys(&card.category, old_kind.as_deref(), card.project.as_deref(), category, new_kind.as_deref(), new_project) {
        bump(conn, &k, 1);
    }
    bump(conn, &format!("corrections.from.{source}"), 1);
    if always {
        bump(conn, "corrections.always_rule", 1);
    }
}

/// Yesterday (or `date`) as product numbers: how sure MyDay was, what got corrected, how MyDay was
/// used. Not the person's own numbers: no hours, no active hours, no time per category.
pub fn daily_summary(conn: &Connection, date: &str) -> Result<Map<String, Value>, String> {
    let view = myday::build_day(conn, date, capture::now_ms())?;
    let day = &view.day;

    // Blocks MyDay labeled (not away or sleep), and how sure it was about each.
    let blocks: Vec<_> = day.cards.iter().filter(|c| c.category != "away" && c.category != "sleep" && !c.window_ids.is_empty()).collect();
    let n = blocks.len();
    let unsure = blocks.iter().filter(|c| c.unsure_ms > 0).count();
    let cant_tell = blocks.iter().filter(|c| c.unsure_ms > 0 && c.confidence <= 0.0).count();
    // Blocks you corrected (whenever you did it).
    let overrides: Vec<(i64, i64)> = conn
        .prepare("SELECT started_at, ended_at FROM overrides WHERE ended_at > ?1 AND started_at < ?2")
        .and_then(|mut s| s.query_map([day.start, day.end], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .unwrap_or_default();
    let corrected = blocks.iter().filter(|c| overrides.iter().any(|(s, e)| *s < c.end && *e > c.start)).count();
    // Work blocks no project claims (none, or the catch-all), as a share of Work blocks: shows when
    // projects aren't being found (a tester's week of "No project"). A share of blocks, never time.
    let catch_all = crate::rules::default_client(conn).ok().flatten().map(|c| c.name);
    let work: Vec<_> = blocks.iter().filter(|c| c.category == "work").collect();
    let no_project = work.iter().filter(|c| c.project.is_none() || c.project == catch_all).count();
    // How many questions Quick check had that day (answered and skipped are counted as they happen).
    let qc_had = myday::quick_check_had(conn, date, capture::now_ms()).ok();

    // Counters from that day, grouped by their first part.
    let mut groups: Map<String, Value> = Map::new();
    let mut secs_in_myday = 0;
    let mut opens = 0;
    for (k, v) in counts(conn, date) {
        if k.starts_with("screen.") {
            opens += v;
        }
        if k == "myday_secs" {
            secs_in_myday = v;
            continue;
        }
        let mut parts = k.splitn(3, '.');
        let (g, sub, rest) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next());
        let entry = groups.entry(g.to_string()).or_insert_with(|| json!({}));
        match rest {
            Some(r) => {
                let inner = entry.as_object_mut().unwrap().entry(sub.to_string()).or_insert_with(|| json!({}));
                inner.as_object_mut().unwrap().insert(r.to_string(), json!(v));
            }
            None => {
                entry.as_object_mut().unwrap().insert(sub.to_string(), json!(v));
            }
        }
    }
    let contrib: i64 = conn.query_row("SELECT COUNT(*) FROM contrib_answers WHERE created_at >= ?1 AND created_at < ?2", [day.start, day.end], |r| r.get(0)).unwrap_or(0);

    let g = |k: &str| myday::setting(conn, k);
    let phone_paired = conn.query_row("SELECT COUNT(*) FROM devices WHERE kind = 'iphone'", [], |r| r.get::<_, i64>(0)).unwrap_or(0) > 0;
    let mac_paired = conn.query_row("SELECT COUNT(*) FROM devices WHERE kind = 'mac' AND id != ?1", [myday::device_id(conn)], |r| r.get::<_, i64>(0)).unwrap_or(0) > 0;
    let days_since_install = g("first_run_at").and_then(|v| v.parse::<i64>().ok()).map(|f| (capture::now_ms() - f) / 86_400_000);
    let has_client = conn.query_row("SELECT COUNT(*) FROM clients WHERE kind = 'client'", [], |r| r.get::<_, i64>(0)).unwrap_or(0) > 0;

    let mut p = Map::new();
    p.insert("day".into(), json!(date));
    p.insert(
        "matcher".into(),
        json!({
            "engine": g("matcher").unwrap_or_else(|| "v3".into()),
            "sure_pct": pct(n - unsure, n),
            "unsure_pct": pct(unsure - cant_tell, n),
            "cant_tell_pct": pct(cant_tell, n),
            "corrected_pct": pct(corrected, n),
            "work_no_project_pct": pct(no_project, work.len()),
        }),
    );
    p.insert("corrections".into(), groups.remove("corrections").unwrap_or_else(|| json!({ "total": 0 })));
    let mut qc = groups.remove("quick_check").unwrap_or_else(|| json!({}));
    if let (Some(o), Some(had)) = (qc.as_object_mut(), qc_had) {
        o.insert("questions".into(), json!(had));
    }
    p.insert("quick_check".into(), qc);
    p.insert("contribute_cards".into(), json!(contrib));
    // Time spent in MyDay's own windows, to the nearest 5 minutes.
    p.insert("minutes_in_myday".into(), json!(((secs_in_myday as f64) / 300.0).round() as i64 * 5));
    // How many times a MyDay window came to the front (the sum of the screens below).
    p.insert("opens".into(), json!(opens));
    p.insert("screens_opened".into(), groups.remove("screen").unwrap_or_else(|| json!({})));
    p.insert(
        "setup".into(),
        json!({
            "screenshots": g("screenshots").as_deref() != Some("off"),
            "icloud_sync": false,
            "iphone_paired": phone_paired,
            "mac_paired": mac_paired,
            "has_client_projects": has_client,
        }),
    );
    p.insert("days_since_install".into(), json!(days_since_install));
    p.insert("iphone".into(), iphone_health(conn, capture::now_ms()));
    p.insert("updates".into(), updates_health(conn, groups.remove("updates"), capture::now_ms()));
    Ok(p)
}

/// Whether the iPhone link works, seen from this Mac: hours since the phone was last heard from, and
/// hours since the newest sleep, steps, workout and place arrived (null: never). Freshness only:
/// no amounts, no times of day, no places.
fn iphone_health(conn: &Connection, now: i64) -> Value {
    let f = crate::commands::phone_freshness_of(conn, now);
    let hours = |t: Option<i64>| t.map(|t| ((now - t).max(0) as f64 / 3_600_000.0).round() as i64);
    let last_heard = f.phones.iter().filter_map(|p| p.last_seen).max();
    let mut feeds = Map::new();
    for feed in &f.feeds {
        let name = feed.kind.split('.').nth(1).unwrap_or(&feed.kind).to_string();
        feeds.insert(format!("{name}_age_hours"), json!(hours(feed.latest)));
    }
    json!({ "phones": f.phones.len(), "last_heard_hours": hours(last_heard), "data": feeds })
}

/// Whether MyDay keeps itself up to date: hours since the last update check, what it found, the
/// feed's newest version, the day's checks and failed checks, and the person's update settings.
fn updates_health(conn: &Connection, counted: Option<Value>, now: i64) -> Value {
    let g = |k: &str| myday::setting(conn, k);
    let since = g("update_last_check_at").and_then(|v| v.parse::<i64>().ok()).map(|t| ((now - t).max(0) as f64 / 3_600_000.0).round() as i64);
    let mut u = json!({
        "hours_since_check": since,
        "last_result": g("update_last_result"),
        "feed_version": g("update_feed_version"),
        "checks": 0,
        "errors": 0,
    });
    if let (Some(o), Some(Value::Object(c))) = (u.as_object_mut(), counted) {
        o.extend(c);
    }
    #[cfg(desktop)]
    if let Some(o) = u.as_object_mut() {
        o.insert("automatic".into(), json!(crate::updates::automatic()));
        o.insert("checks_on".into(), json!(crate::updates::checks_on()));
    }
    u
}

/// The first launch of a new version sends `app_updated` (from, to), when reports are on, so
/// how long testers take to get a release is known. The version seen is kept either way.
fn note_version(conn: &Connection) {
    let now_v = env!("CARGO_PKG_VERSION");
    let before = myday::setting(conn, "telemetry_seen_version");
    if before.as_deref() == Some(now_v) {
        return;
    }
    if let Some(from) = before.filter(|_| enabled(conn)) {
        let mut p = Map::new();
        p.insert("from".into(), json!(from));
        p.insert("to".into(), json!(now_v));
        if let Err(e) = post(&body(conn, "app_updated", p)) {
            log::warn!("telemetry: app_updated not sent: {e}");
            return; // try again next hour
        }
    }
    let _ = myday::set_setting(conn, "telemetry_seen_version", now_v);
}

/// The two payloads exactly as they would be sent, for "See exactly what's sent".
pub fn preview(conn: &Connection) -> Value {
    let yesterday = myday::shift_date(&myday::today(), -1);
    let usage = daily_summary(conn, &yesterday).map(|p| body(conn, "daily_summary", p)).unwrap_or_else(|e| json!({ "error": e }));
    let example = json!({ "kind": "panic", "message": scrub("called `Option::unwrap()` on a `None` value"), "file": "src-tauri/src/myday.rs", "line": 1207 });
    let crash = body(conn, "$exception", exception_props(&example));
    json!({ "crash": crash, "usage": usage })
}

/// Once a day: yesterday's summary, if reports are on and it was not sent yet.
fn send_daily(conn: &Connection) {
    // The Mac waits for the end of onboarding; the iPhone has no onboarding flag.
    if !enabled(conn) || (!cfg!(mobile) && myday::setting(conn, "onboarded").as_deref() != Some("1")) {
        return;
    }
    let yesterday = myday::shift_date(&myday::today(), -1);
    if myday::setting(conn, "telemetry_daily_sent").as_deref() == Some(yesterday.as_str()) {
        return;
    }
    let props = match daily_summary(conn, &yesterday) {
        Ok(p) => p,
        Err(e) => {
            log::warn!("telemetry: no summary for {yesterday}: {e}");
            return;
        }
    };
    match post(&body(conn, "daily_summary", props)) {
        Ok(()) => {
            let _ = myday::set_setting(conn, "telemetry_daily_sent", &yesterday);
            let _ = conn.execute("DELETE FROM telemetry_counts WHERE day <= ?1", [&yesterday]);
            let _ = myday::set_setting(conn, "telemetry_last_sent", &capture::now_ms().to_string());
        }
        Err(e) => log::warn!("telemetry: summary not sent: {e}"),
    }
}

/// Runs for the life of the app: leftover crash reports and the daily summary, checked hourly.
pub fn start(db_path: PathBuf) {
    let _ = std::thread::Builder::new().name("telemetry".into()).spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        loop {
            if let Ok(c) = store::open(&db_path) {
                flush_crashes(&c, &db_path);
                note_version(&c);
                send_daily(&c);
            }
            std::thread::sleep(Duration::from_secs(3600));
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Freezes
// ---------------------------------------------------------------------------------------------

/// How long the main thread may take to answer a ping before it counts as frozen.
const HANG_AFTER: Duration = Duration::from_secs(10);
const PING_EVERY: Duration = Duration::from_secs(2);

/// Watches the main thread (the one that runs the windows): every 2 s it queues a ping there, and
/// when one waits 10 s, saves a "hang" crash report and sends it right away (from another thread,
/// so a stuck app still reports). One report per freeze. Sleep, App Nap and an iPhone app
/// suspended in the background stop this thread too, so a long gap in its own ticks starts over
/// instead of counting as a freeze.
pub fn watch_main_thread<R: tauri::Runtime>(app: tauri::AppHandle<R>, db_path: PathBuf) {
    let started = std::time::Instant::now();
    let _ = std::thread::Builder::new().name("watchdog".into()).spawn(move || {
        let mut tick = std::time::Instant::now();
        // The ping in flight: when it was queued, and the flag the main thread sets on answering.
        let mut ping: Option<(std::time::Instant, Arc<AtomicBool>)> = None;
        let mut reported = false;
        loop {
            std::thread::sleep(PING_EVERY);
            let now = std::time::Instant::now();
            let gap = now.duration_since(tick);
            tick = now;
            if gap > PING_EVERY * 3 {
                // This thread was asleep too (the computer slept, or iOS suspended the app).
                ping = None;
                reported = false;
                continue;
            }
            match &ping {
                Some((_, answered)) if answered.load(Ordering::SeqCst) => reported = false,
                Some((sent, _)) => {
                    let waited = now.duration_since(*sent);
                    if !reported && waited >= HANG_AFTER {
                        reported = true;
                        record_hang(&db_path, waited.as_secs(), now.duration_since(started).as_secs() / 60);
                    }
                    continue;
                }
                None => {}
            }
            let answered = Arc::new(AtomicBool::new(false));
            let flag = answered.clone();
            if app.run_on_main_thread(move || flag.store(true, Ordering::SeqCst)).is_err() {
                return; // The app is closing.
            }
            ping = Some((now, answered));
        }
    });
}

/// Saves a freeze report (seconds waited and minutes since launch, nothing else) and sends it now
/// if reports are on; otherwise [`flush_crashes`] deletes it.
fn record_hang(db_path: &Path, secs: u64, uptime_min: u64) {
    log::warn!("watchdog: main thread has not answered for {secs} s");
    let report = json!({ "kind": "hang", "secs": secs, "uptime_min": uptime_min, "at": capture::now_ms() });
    let dir = crash_dir(db_path);
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(dir.join(format!("{}-hang.json", capture::now_ms())), report.to_string());
    }
    // Its own thread: on the iPhone sending goes through the main thread, which is the one stuck,
    // so the report waits on disk for the next launch without holding up the watchdog.
    let db = db_path.to_path_buf();
    let _ = std::thread::Builder::new().name("telemetry".into()).spawn(move || {
        if let Ok(c) = store::open(&db) {
            flush_crashes(&c, &db);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_native_crash_keeps_its_shape_and_frames() {
        let r = json!({ "kind": "native", "exception": "EXC_CRASH / SIGABRT", "reason": "", "objc": "", "app_build": "202612092000", "at": 1, "frames": [{ "binary": "libsystem_kernel.dylib", "offset": 10 }, { "binary": "MyDay", "own": true, "offset": 4242 }, { "binary": "dyld", "offset": 1 }] });
        let p = exception_props(&r);
        let e = &p["$exception_list"][0];
        assert_eq!(e["type"], "EXC_CRASH / SIGABRT");
        assert_eq!(e["stacktrace"]["frames"].as_array().unwrap().len(), 3);
        assert_eq!(e["stacktrace"]["frames"][2]["filename"], "libsystem_kernel.dylib");
        assert!(e["stacktrace"]["frames"].as_array().unwrap().iter().all(|f| f["lang"] == "swift"));
        assert_eq!(p["$exception_fingerprint"], "native:EXC_CRASH / SIGABRT:MyDay+4242");
    }

    #[test]
    fn a_hang_report_says_only_how_long() {
        let p = exception_props(&json!({ "kind": "hang", "secs": 12, "uptime_min": 3, "at": 1 }));
        assert_eq!(p["$exception_fingerprint"], json!("hang:main"));
        assert_eq!(p["$exception_list"][0]["type"], json!("Hang"));
        assert_eq!(p["$exception_list"][0]["value"], json!("main thread did not answer for 12 s"));
        assert_eq!(p["hang_secs"], json!(12));
    }

    #[test]
    fn crash_frames_carry_a_language() {
        // PostHog drops "custom" frames without `lang` (Dec 6 2026: every report came in unusable).
        for (r, lang) in [
            (json!({ "kind": "panic", "message": "x", "file": "a.rs", "line": 3 }), "rust"),
            (json!({ "kind": "js", "message": "x", "file": "index.js", "line": 3 }), "javascript"),
            (json!({ "kind": "hang", "secs": 12, "uptime_min": 5 }), "rust"),
        ] {
            let p = exception_props(&r);
            assert_eq!(p["$exception_list"][0]["stacktrace"]["frames"][0]["lang"], lang);
        }
    }

    #[test]
    fn scrub_removes_private_bits() {
        assert_eq!(scrub("called `Option::unwrap()` on a `None` value"), "called `Option::unwrap()` on a `None` value");
        assert_eq!(scrub("no window \"Inbox – ayadi@example.com\" found"), "no window \"…\" found");
        assert_eq!(scrub("open /Users/ayadi/Library/x.db failed"), "open … failed");
        assert_eq!(scrub("bad url https://example.com/a?b=1"), "bad url …");
        assert_eq!(scrub("mail me at a@b.co"), "mail me at …");
        assert_eq!(scrub("id 1732712345678 missing"), "id … missing");
        assert_eq!(scrub(r"C:\Users\me\x failed"), "… failed");
        assert!(scrub(&"x".repeat(400)).chars().count() <= 301);
    }

    #[test]
    fn only_own_files_are_kept() {
        assert_eq!(own_file("/Users/me/code/Myday/src-tauri/src/myday.rs").as_deref(), Some("src-tauri/src/myday.rs"));
        assert_eq!(own_file(r"C:\b\Myday\crates\myday-core\src\day.rs").as_deref(), Some("crates/myday-core/src/day.rs"));
        assert_eq!(own_file("/rustc/abc/library/core/src/option.rs"), None);
    }

    #[test]
    fn corrections_name_kinds_not_projects() {
        assert_eq!(correction_keys("play", None, None, "work", Some("client"), Some("Acme")), vec!["corrections.total", "corrections.category.play_to_work", "corrections.project.none_to_client"]);
        assert_eq!(correction_keys("work", Some("client"), Some("Acme"), "work", Some("client"), Some("Globex")), vec!["corrections.total", "corrections.category.same", "corrections.project.client_to_other_client"]);
        assert_eq!(correction_keys("work", Some("client"), Some("Acme"), "work", None, Some("MyDay")), vec!["corrections.total", "corrections.category.same", "corrections.project.client_to_personal"]);
        assert_eq!(correction_keys("Commute", None, None, "other", None, None), vec!["corrections.total", "corrections.category.custom_to_other"]);
        assert_eq!(pct(1, 3), 33);
        assert_eq!(pct(1, 0), 0);
        assert!(ui_key_ok("myday_secs") && ui_key_ok("screen.day") && !ui_key_ok("screen.Acme Corp") && !ui_key_ok("title"));
    }

    #[test]
    fn summary_has_no_names() {
        let conn = Connection::open_in_memory().unwrap();
        store::open_conn(&conn).unwrap();
        let p = daily_summary(&conn, "2026-11-26").unwrap();
        let b = body(&conn, "daily_summary", p);
        let text = b.to_string();
        for k in ["\"title\"", "\"url\"", "\"domain\"", "\"app_name\"", "\"project\"", "\"client\"", "\"label\"", "\"name\"", "\"hours\""] {
            assert!(!text.contains(k), "{k} in {text}");
        }
        assert_eq!(b["properties"]["app"], "myday");
        assert_eq!(b["properties"]["$process_person_profile"], false);
        assert!(b["properties"].get("hours").is_none());
        // a tester's gaps: Quick check's question count, the No-project share, iPhone freshness.
        assert_eq!(b["properties"]["quick_check"]["questions"], 0);
        assert_eq!(b["properties"]["matcher"]["work_no_project_pct"], 0);
        assert_eq!(b["properties"]["iphone"]["phones"], 0);
        assert!(b["properties"]["iphone"]["data"]["sleep_age_hours"].is_null());
        // Updates: nothing checked yet.
        assert_eq!(b["properties"]["updates"]["checks"], 0);
        assert!(b["properties"]["updates"]["hours_since_check"].is_null());
    }

    #[test]
    fn updates_report_the_last_check_and_the_days_counts() {
        let conn = Connection::open_in_memory().unwrap();
        store::open_conn(&conn).unwrap();
        let now = 1_765_000_000_000;
        myday::set_setting(&conn, "update_last_check_at", &(now - 7 * 3_600_000).to_string()).unwrap();
        myday::set_setting(&conn, "update_last_result", "up-to-date").unwrap();
        myday::set_setting(&conn, "update_feed_version", "1.1.1").unwrap();
        let u = updates_health(&conn, Some(json!({ "checks": 3, "errors": 1 })), now);
        assert_eq!(u["hours_since_check"], 7);
        assert_eq!(u["last_result"], "up-to-date");
        assert_eq!(u["feed_version"], "1.1.1");
        assert_eq!((u["checks"].as_i64(), u["errors"].as_i64()), (Some(3), Some(1)));
    }

    #[test]
    fn reports_are_on_until_switched_off_and_switching_off_forgets_the_install() {
        let conn = Connection::open_in_memory().unwrap();
        store::open_conn(&conn).unwrap();
        // Never asked: on. The old opt-in boxes don't count.
        myday::set_setting(&conn, "telemetry_crash", "off").unwrap();
        myday::set_setting(&conn, "telemetry_usage", "off").unwrap();
        assert!(enabled(&conn));
        bump(&conn, "screen.day", 2);
        assert_eq!(counts(&conn, &myday::today()), vec![("screen.day".to_string(), 2)]);
        let id = distinct_id(&conn);
        // Off: nothing counted, counters and the id gone, the deletion request names the old id.
        myday::set_setting(&conn, SWITCH, "off").unwrap();
        assert!(!enabled(&conn));
        let dir = std::env::temp_dir().join(format!("myday-tel-{}", std::process::id()));
        switched_off(&conn, &dir.join("myday.sqlite"));
        assert!(counts(&conn, &myday::today()).is_empty());
        assert!(myday::setting(&conn, "telemetry_id").is_none());
        bump(&conn, "screen.day", 1);
        assert!(counts(&conn, &myday::today()).is_empty());
        assert_eq!(body_for(&id, "telemetry_off", Map::new())["distinct_id"], id.as_str());
        // Back on: a new id.
        myday::set_setting(&conn, SWITCH, "on").unwrap();
        assert!(enabled(&conn));
        assert_ne!(distinct_id(&conn), id);
    }

    #[test]
    fn the_summary_says_how_often_myday_was_opened_and_nothing_about_switching() {
        let conn = Connection::open_in_memory().unwrap();
        store::open_conn(&conn).unwrap();
        let day = myday::today();
        bump(&conn, "screen.day", 3);
        bump(&conn, "screen.settings", 1);
        let p = daily_summary(&conn, &day).unwrap();
        assert_eq!(p["opens"], 4);
        assert!(p.get("switches").is_none());
        assert_eq!(p["setup"]["mac_paired"], false);
    }
}
