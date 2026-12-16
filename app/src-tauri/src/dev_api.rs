//! `myday --dev-api <port>`: the app's commands over HTTP on 127.0.0.1, for running the UI in a
//! browser with live reload against real data. It works on a COPY of the database (taken with
//! `VACUUM INTO` from a read-only connection), so anything done in the browser (fixes, rules,
//! renames) lands in the copy, never in the real Myday data.
//!
//! What it serves is the person's real day, so it answers only its own UI:
//! - every call carries the token printed at start (`x-myday-token`), which a web page from
//!   anywhere else has no way to know;
//! - the request must be addressed to this computer by name (`Host`), and a browser's `Origin`
//!   must be a page served from this computer, so no other site can call it or read its answers;
//! - screenshot paths are resolved before they are checked, so `..` cannot leave the folder;
//! - the copy of the database is deleted when the server is stopped.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};

use crate::{myday, screens, store};

fn copy_database(real: &Path, sandbox: &Path) -> Result<(), String> {
    let _ = std::fs::create_dir_all(sandbox.parent().unwrap());
    let _ = std::fs::remove_file(sandbox);
    let src = Connection::open_with_flags(real, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| e.to_string())?;
    src.execute("VACUUM INTO ?1", [sandbox.to_string_lossy()]).map_err(|e| e.to_string())?;
    Ok(())
}

fn s(a: &Value, k: &str) -> Option<String> {
    a.get(k).and_then(|v| v.as_str()).map(String::from)
}
fn i(a: &Value, k: &str) -> i64 {
    a.get(k).and_then(|v| v.as_i64()).unwrap_or(0)
}
fn b(a: &Value, k: &str) -> bool {
    a.get(k).and_then(|v| v.as_bool()).unwrap_or(false)
}
fn ids(a: &Value, k: &str) -> Vec<i64> {
    a.get(k).and_then(|v| v.as_array()).map(|v| v.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default()
}
fn strs(a: &Value, k: &str) -> Vec<String> {
    a.get(k).and_then(|v| v.as_array()).map(|v| v.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// One command. `None` means "not served here" (the browser then uses its preview data).
fn call(db: &Path, real: &Path, cmd: &str, a: &Value) -> Option<Result<Value, String>> {
    let c = match store::open(db) {
        Ok(c) => c,
        Err(e) => return Some(Err(e.to_string())),
    };
    let now = crate::capture::now_ms();
    let e = |e: rusqlite::Error| e.to_string();
    let v = |x: Result<Value, String>| Some(x);
    let ser = |x: &dyn erased::Ser| x.to_value();
    match cmd {
        "day" => v(myday::build_day(&c, &s(a, "date").unwrap_or_else(myday::today), now).map(|d| ser(&d))),
        "week" => v(myday::build_week(&c, &s(a, "date").unwrap_or_else(myday::today), now).map(|d| ser(&d))),
        "block_detail" => v(myday::block_detail(&c, i(a, "start"), i(a, "end"), &screens::dir(real)).map(|d| ser(&d))),
        "breakdown" => v(myday::breakdown(&c, i(a, "start"), i(a, "end"), s(a, "category").as_deref(), s(a, "project").as_deref(), s(a, "app").as_deref(), s(a, "domain").as_deref()).map(|d| ser(&d)).map_err(e)),
        "list_projects" => v(Ok(ser(&myday::project_infos(&c)))),
        "list_categories" => v(Ok(ser(&myday::categories(&c)))),
        "list_category_rules" => v(myday::category_rules(&c).map(|d| ser(&d)).map_err(e)),
        "link_qr" => v(crate::commands::link_qr(s(a, "url").unwrap_or_default()).map(|x| json!(x))),
        "list_class_defaults" => v(Ok(ser(&myday::class_default_list(&c)))),
        "set_class_default" => v(myday::set_class_default(&c, &s(a, "class").unwrap_or_default(), s(a, "category").as_deref()).map(|_| Value::Null)),
        "rules_view" => v(crate::sync::config(&c).map_err(e)),
        "app_icons" => v(Ok(json!(strs(a, "bundleIds").into_iter().filter_map(|x| myday::icon_data_url(real, &x).map(|u| (x, u))).collect::<std::collections::HashMap<_, _>>()))),
        "site_icons" => v(Ok(json!(myday::site_icons(real, &strs(a, "domains").into_iter().take(80).collect::<Vec<_>>(), myday::icons_may_fetch(&c))))),
        "screenshots" => v(screens::list(&c, i(a, "start"), i(a, "end")).map(|d| ser(&d)).map_err(e)),
        "screenshot_thumb" => {
            use base64::Engine;
            let Some(p) = inside(&screens::dir(real), &s(a, "path").unwrap_or_default()) else { return v(Ok(Value::Null)) };
            v(Ok(screens::thumb(&p).and_then(|t| std::fs::read(t).ok()).map(|b| json!(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(b)))).unwrap_or(Value::Null)))
        }
        "screenshot_data" => {
            use base64::Engine;
            let Some(p) = inside(&screens::dir(real), &s(a, "path").unwrap_or_default()) else { return v(Ok(Value::Null)) };
            v(Ok(std::fs::read(&p).ok().map(|b| json!(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(b)))).unwrap_or(Value::Null)))
        }
        "quick_check" => v(myday::quick_check(&c, now, b(a, "force")).map(|d| ser(&d))),
        "phone_data" => v(Ok(json!({"readable": crate::biome::readable(), "latest": crate::biome::latest(), "last_sync": crate::biome::last_sync()}))),
        "get_setting" => v(Ok(json!(myday::setting(&c, &s(a, "key").unwrap_or_default())))),
        "sync_version" => v(Ok(json!(0))),
        // Writes go to the sandbox copy only.
        "fix_block" | "quick_check_answer" => v(myday::fix_block(&c, i(a, "start"), i(a, "end"), &ids(a, "windowIds"), &s(a, "category").unwrap_or_default(), s(a, "project").as_deref(), b(a, "always"), cmd == "fix_block" && b(a, "span")).map(|x| json!(x))),
        "delete_windows" => {
            let range = a.get("start").and_then(|x| x.as_i64()).zip(a.get("end").and_then(|x| x.as_i64()));
            v(store::open(db).and_then(|mut w| store::delete_windows(&mut w, &ids(a, "ids"), range)).map(|x| json!(x)).map_err(e))
        }
        "add_block" => v(myday::add_block(&c, i(a, "start"), i(a, "end"), &s(a, "category").unwrap_or_default(), s(a, "project").as_deref(), s(a, "note").as_deref()).map(|_| Value::Null).map_err(e)),
        "remove_override" => v(myday::remove_override(&c, &s(a, "id").unwrap_or_default()).map(|_| Value::Null).map_err(e)),
        "rename_card" => v(myday::rename_card(&c, i(a, "start"), i(a, "end"), &s(a, "name").unwrap_or_default()).map(|_| Value::Null).map_err(e)),
        "quick_check_link" => v(myday::link_claude_project(&c, &s(a, "claudeProject").unwrap_or_default(), &s(a, "repo").unwrap_or_default()).map(|_| Value::Null).map_err(e)),
        "quick_check_repo" => v(myday::answer_repo_project(&c, &s(a, "repo").unwrap_or_default(), &s(a, "project").unwrap_or_default()).map(|_| Value::Null)),
        "quick_check_account" => v(myday::answer_account(&c, &s(a, "bundleId").unwrap_or_default(), &s(a, "name").unwrap_or_default(), s(a, "project").as_deref()).map(|_| Value::Null)),
        "quick_check_skip" => v(myday::quick_check_skip(&c, &s(a, "key").unwrap_or_default(), i(a, "start")).map(|_| Value::Null).map_err(e)),
        "set_setting" => v(myday::set_setting(&c, &s(a, "key").unwrap_or_default(), &s(a, "value").unwrap_or_default()).map(|_| Value::Null).map_err(e)),
        "add_category_rule" => {
            let when: crate::rules::Conditions = serde_json::from_value(a.get("when").cloned().unwrap_or_default()).unwrap_or_default();
            v(myday::add_category_rule(&c, &when, &s(a, "category").unwrap_or_default(), s(a, "project").as_deref(), "").map(|x| json!(x)).map_err(e))
        }
        "project_op" => v(myday::project_op(&c, &s(a, "op").unwrap_or_default(), &s(a, "name").unwrap_or_default(), s(a, "newName").as_deref(), s(a, "color").as_deref(), a.get("archived").and_then(|x| x.as_bool()), s(a, "kind").as_deref()).map(|_| Value::Null)),
        "discover_projects" => v(Ok(serde_json::to_value(crate::discover::discover_projects()).unwrap_or(Value::Null))),
        "apply_projects" => v(serde_json::from_value::<crate::discover::Confirmed>(a.get("confirmed").cloned().unwrap_or(Value::Null))
            .map_err(|x| x.to_string())
            .and_then(|conf| crate::discover::apply(&c, &conf))
            .map(|ids| json!(ids))),
        _ => None,
    }
}

mod erased {
    pub trait Ser {
        fn to_value(&self) -> serde_json::Value;
    }
    impl<T: serde::Serialize> Ser for T {
        fn to_value(&self) -> serde_json::Value {
            serde_json::to_value(self).unwrap_or_default()
        }
    }
}

/// `path` as a real file inside `dir`, or None. Both are resolved first (symlinks and `..`), so a
/// path that only starts with the folder's name cannot reach outside it.
fn inside(dir: &Path, path: &str) -> Option<PathBuf> {
    let dir = dir.canonicalize().ok()?;
    let p = Path::new(path).canonicalize().ok()?;
    (p.starts_with(&dir) && p.is_file()).then_some(p)
}

/// Whether a browser's `Origin` is a page served from this computer (the dev server).
fn local_origin(origin: &str) -> bool {
    let Some(rest) = origin.strip_prefix("http://") else { return false };
    let host = match rest.strip_prefix('[') {
        Some(v6) => v6.split_once(']').map(|(h, port)| (h, port)),
        None => Some(rest.split_once(':').unwrap_or((rest, ""))),
    };
    let Some((host, port)) = host else { return false };
    let port = port.trim_start_matches(':');
    matches!(host, "localhost" | "127.0.0.1" | "::1") && port.chars().all(|c| c.is_ascii_digit())
}

/// What a request says about where it comes from.
#[derive(Default)]
struct From {
    host: String,
    origin: Option<String>,
    token: Option<String>,
}

/// Whether a request may be answered: addressed to this computer by name (not through another
/// name that was pointed at 127.0.0.1), from a local page if a browser sent it, and, for a call,
/// carrying the token.
fn allowed(from: &From, port: u16, token: &str, preflight: bool) -> bool {
    let host_ok = [format!("127.0.0.1:{port}"), format!("localhost:{port}")].contains(&from.host);
    let origin_ok = from.origin.as_deref().is_none_or(local_origin);
    // The browser's own check before a call carries no token; the call that follows must.
    let token_ok = preflight || from.token.as_deref().is_some_and(|t| t.len() == token.len() && t.bytes().zip(token.bytes()).fold(0u8, |d, (a, b)| d | (a ^ b)) == 0);
    host_ok && origin_ok && token_ok
}

/// The token for this computer's dev API: kept beside the sandbox copy (readable by this user
/// only) and reused, so a browser tab that already has it keeps working across restarts.
fn token(dir: &Path) -> String {
    let path = dir.join("token");
    if let Ok(t) = std::fs::read_to_string(&path) {
        let t = t.trim().to_string();
        if t.len() >= 32 && t.chars().all(|c| c.is_ascii_hexdigit()) {
            return t;
        }
    }
    let t = myday_core::sync::new_id();
    let _ = std::fs::write(&path, &t);
    restrict(&path, 0o600);
    t
}

fn restrict(path: &Path, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    let _ = (path, mode);
}

/// Deletes the sandbox copy when the server is stopped (Ctrl-C or kill), so a copy of the real
/// database does not stay behind in the temp folder.
#[cfg(unix)]
fn delete_on_exit(sandbox: &Path) {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    static FILES: std::sync::OnceLock<Vec<CString>> = std::sync::OnceLock::new();
    extern "C" fn stop(_: libc::c_int) {
        if let Some(files) = FILES.get() {
            for f in files {
                // SAFETY: unlink and _exit are async-signal-safe; the strings live for the process.
                unsafe { libc::unlink(f.as_ptr()) };
            }
        }
        unsafe { libc::_exit(0) };
    }
    let files = ["", "-wal", "-shm"].iter().filter_map(|suffix| {
        let mut name = sandbox.as_os_str().as_bytes().to_vec();
        name.extend_from_slice(suffix.as_bytes());
        CString::new(name).ok()
    });
    if FILES.set(files.collect()).is_ok() {
        let handler = stop as extern "C" fn(libc::c_int);
        // SAFETY: installs a handler that only calls async-signal-safe functions.
        unsafe {
            libc::signal(libc::SIGINT, handler as libc::sighandler_t);
            libc::signal(libc::SIGTERM, handler as libc::sighandler_t);
            libc::signal(libc::SIGHUP, handler as libc::sighandler_t);
        }
    }
}

#[cfg(not(unix))]
fn delete_on_exit(_sandbox: &Path) {}

/// Serves until stopped. Prints the address and the token to open the UI with.
pub fn serve(port: u16) {
    let real = store::default_path();
    let dir = std::env::temp_dir().join("myday-dev-api");
    let _ = std::fs::create_dir_all(&dir);
    restrict(&dir, 0o700);
    let sandbox = dir.join("myday.sqlite");
    if let Err(e) = copy_database(&real, &sandbox) {
        eprintln!("could not copy the database: {e}");
        return;
    }
    delete_on_exit(&sandbox);
    let token = token(&dir);
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("port {port}: {e}");
            let _ = std::fs::remove_file(&sandbox);
            return;
        }
    };
    println!("myday dev API on http://127.0.0.1:{port}, sandbox copy at {}", sandbox.display());
    println!("open the UI with ?api=http://127.0.0.1:{port}&token={token}");
    for stream in listener.incoming() {
        // accept can keep failing (out of file descriptors): wait instead of spinning a core.
        let Ok(stream) = stream else {
            std::thread::sleep(std::time::Duration::from_millis(200));
            continue;
        };
        let (db, real, token) = (sandbox.clone(), real.clone(), token.clone());
        std::thread::spawn(move || {
            let mut stream = stream;
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(10)));
            let mut reader = BufReader::new(match stream.try_clone() {
                Ok(s) => s,
                Err(_) => return,
            });
            let mut line = String::new();
            if (&mut reader).take(16 * 1024).read_line(&mut line).is_err() {
                return;
            }
            let mut parts = line.split_whitespace();
            let (method, path) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
            let mut len = 0usize;
            let mut from = From::default();
            for _ in 0..100 {
                let mut h = String::new();
                if (&mut reader).take(16 * 1024).read_line(&mut h).is_err() || h.trim().is_empty() {
                    break;
                }
                let Some((name, value)) = h.split_once(':') else { continue };
                let value = value.trim().to_string();
                match name.trim().to_lowercase().as_str() {
                    "content-length" => len = value.parse().unwrap_or(0),
                    "host" => from.host = value.to_lowercase(),
                    "origin" => from.origin = Some(value.to_lowercase()),
                    "x-myday-token" => from.token = Some(value),
                    _ => {}
                }
            }
            let preflight = method == "OPTIONS";
            if !allowed(&from, port, &token, preflight) {
                // No CORS headers: a page from elsewhere cannot even read that it was refused.
                let _ = write!(stream, "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                return;
            }
            let mut body = vec![0u8; len.min(5_000_000)];
            let _ = reader.read_exact(&mut body);
            let cors = match &from.origin {
                Some(o) => format!("Access-Control-Allow-Origin: {o}\r\nVary: Origin\r\nAccess-Control-Allow-Headers: content-type, x-myday-token\r\nAccess-Control-Allow-Methods: POST, OPTIONS\r\n"),
                None => String::new(),
            };
            let (code, out) = if preflight {
                ("204 No Content", String::new())
            } else if let Some(cmd) = path.strip_prefix("/invoke/") {
                let args: Value = serde_json::from_slice(&body).unwrap_or(json!({}));
                match call(&db, &real, cmd, &args) {
                    Some(Ok(v)) => ("200 OK", v.to_string()),
                    Some(Err(e)) => ("500 Internal Server Error", json!({"error": e}).to_string()),
                    None => ("404 Not Found", json!({"error": "not served"}).to_string()),
                }
            } else {
                ("404 Not Found", String::new())
            };
            let _ = write!(stream, "HTTP/1.1 {code}\r\n{cors}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from(host: &str, origin: Option<&str>, token: Option<&str>) -> From {
        From { host: host.into(), origin: origin.map(Into::into), token: token.map(Into::into) }
    }

    #[test]
    fn only_this_computers_own_ui_is_answered() {
        let t = "0123456789abcdef0123456789abcdef";
        // The dev server's page, with the token.
        assert!(allowed(&from("127.0.0.1:1432", Some("http://localhost:1420"), Some(t)), 1432, t, false));
        assert!(allowed(&from("localhost:1432", Some("http://127.0.0.1:5173"), Some(t)), 1432, t, false));
        // curl on this computer: no Origin, but the token.
        assert!(allowed(&from("127.0.0.1:1432", None, Some(t)), 1432, t, false));
        // A page from anywhere else, even one that somehow had the token.
        assert!(!allowed(&from("127.0.0.1:1432", Some("https://example.com"), Some(t)), 1432, t, false));
        assert!(!allowed(&from("127.0.0.1:1432", Some("http://localhost.example.com"), Some(t)), 1432, t, false));
        assert!(!allowed(&from("127.0.0.1:1432", Some("null"), Some(t)), 1432, t, false));
        // No token, a wrong one, or a name that was pointed at 127.0.0.1.
        assert!(!allowed(&from("127.0.0.1:1432", Some("http://localhost:1420"), None), 1432, t, false));
        assert!(!allowed(&from("127.0.0.1:1432", Some("http://localhost:1420"), Some("0123456789abcdef0123456789abcdee")), 1432, t, false));
        assert!(!allowed(&from("evil.example:1432", Some("http://localhost:1420"), Some(t)), 1432, t, false));
        // The browser's check before a call has no token, but still needs a local page.
        assert!(allowed(&from("127.0.0.1:1432", Some("http://localhost:1420"), None), 1432, t, true));
        assert!(!allowed(&from("127.0.0.1:1432", Some("https://example.com"), None), 1432, t, true));
        assert!(local_origin("http://[::1]:1420") && !local_origin("http://[::1].example.com") && !local_origin("https://localhost:1420x"));
    }

    #[test]
    fn a_path_cannot_leave_the_screenshots_folder() {
        let root = std::env::temp_dir().join(format!("myday-dev-api-inside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("screens/2026-12-02")).unwrap();
        std::fs::write(root.join("screens/2026-12-02/1.jpg"), b"x").unwrap();
        std::fs::write(root.join("myday.sqlite"), b"secret").unwrap();
        let dir = root.join("screens");
        assert!(inside(&dir, &root.join("screens/2026-12-02/1.jpg").to_string_lossy()).is_some());
        assert!(inside(&dir, &root.join("screens/../myday.sqlite").to_string_lossy()).is_none());
        assert!(inside(&dir, &root.join("screens/2026-12-02/../../myday.sqlite").to_string_lossy()).is_none());
        assert!(inside(&dir, "/etc/hosts").is_none());
        assert!(inside(&dir, &root.join("screens/2026-12-02/missing.jpg").to_string_lossy()).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
