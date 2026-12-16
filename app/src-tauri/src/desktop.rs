//! The Mac app: menu bar popover, Day, Welcome and Settings windows, capture, the batch engine,
//! screenshots and sync.

use crate::commands::{self, Db};
use crate::{biome, capture, menubar, mcp, myday, rules, screens, store, sync, tv, updates};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_positioner::{Position, WindowExt};

use capture::{Capture, SharedStatus, Status};

pub(crate) const POPOVER: &str = "popover";
/// Set to redraw the menu bar icon now (after its style changes).
pub(crate) static MENUBAR_NUDGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const SETTINGS: &str = "settings";
const DAY: &str = "day";
const WELCOME: &str = "welcome";
const WHATS_NEW: &str = "whats-new";
/// The popover window: the card plus room on its left for submenus.
const POPOVER_WIDTH: f64 = 660.0;
const CARD_WIDTH: f64 = 340.0;
const POPOVER_HEIGHT: f64 = 560.0;

// ---- Window labels ----------------------------------------------------------------------------
//
// Each window is built under a fresh label ("popover-12", "day-13"). The Tauri runtime finds the
// window an AppKit event belongs to by the NSWindow's address, and never forgets an address. When a
// window closes and the next one is built before its "destroyed" event is handled, the new window
// can sit at the same address and receive that event: the new window disappears and the closed one
// stays registered. That is what left the popover dead until Quit: "Open my day" closed the
// popover and built the main window in one go, the main window vanished 60 ms later, and the
// popover's label stayed taken, so every tray click "closed" a window that was no longer there.
// So: wait for a window to be gone before building the next one (`close_then`), and look windows up
// by kind, skipping any that no longer answer (`live`), so a stuck label can never block a new one.

static WINDOW_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A label for a new window of `kind` that no earlier window used.
fn fresh_label(kind: &str) -> String {
    format!("{kind}-{}", WINDOW_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// Whether `label` names a window of `kind`: "kind" itself or "kind-<n>".
fn is_kind(label: &str, kind: &str) -> bool {
    label == kind || label.strip_prefix(kind).and_then(|r| r.strip_prefix('-')).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The window of `kind` that is on screen or in the Dock. A window whose close went astray is
/// still listed but answers neither, and is skipped.
fn live(app: &AppHandle, kind: &str) -> Option<tauri::WebviewWindow> {
    app.webview_windows()
        .into_iter()
        .filter(|(l, _)| is_kind(l, kind))
        .map(|(_, w)| w)
        .find(|w| w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(false))
}

/// Whether the menu bar popover is open.
pub(crate) fn popover_open(app: &AppHandle) -> bool {
    live(app, POPOVER).is_some()
}

/// Closes `windows`, then runs `then` once they are gone (at most 1.5 s later), so the next window
/// is never built while a close is still on its way. Runs `then` right away when there is nothing
/// to close; otherwise on its own thread, which is fine for building windows.
fn close_then(app: &AppHandle, windows: Vec<tauri::WebviewWindow>, then: impl FnOnce(&AppHandle) + Send + 'static) {
    if windows.is_empty() {
        then(app);
        return;
    }
    let labels: Vec<String> = windows.iter().map(|w| w.label().to_string()).collect();
    for w in &windows {
        let _ = w.close();
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let until = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < until && labels.iter().any(|l| app.get_webview_window(l).is_some()) {
            std::thread::sleep(Duration::from_millis(15));
        }
        // A moment more, so the closed window's last events are handled before a new one exists.
        std::thread::sleep(Duration::from_millis(30));
        then(&app);
    });
}

/// Whether no window that keeps MyDay in the Dock is open (the main window, Welcome, What's new).
#[cfg(target_os = "macos")]
fn no_dock_windows(app: &AppHandle) -> bool {
    [DAY, WELCOME, SETTINGS, WHATS_NEW].iter().all(|k| live(app, k).is_none())
}

struct AppState {
    status: SharedStatus,
    capture: Mutex<Option<Capture>>,
    db_path: std::path::PathBuf,
    /// When the popover last closed because it lost focus. A tray click right after that is the
    /// same click that blurred it, and must not reopen it.
    last_blur_close: Mutex<Option<Instant>>,
    /// When the popover last opened. Windows can take focus back from it right after it opens (the
    /// tray overflow or the tray menu closing), and that blur must not close it.
    popover_opened: Mutex<Option<Instant>>,
    /// Which side of the card submenus open on, decided when the popover is placed.
    submenu_right: Mutex<bool>,
}

// Commands that read the database, the disk or another program are `async`: Tauri runs a plain
// command on the main thread, where every MyDay window gets its clicks. Settings asks for a dozen
// of them at once (the 7-day summary alone takes 1 to 2 s), which froze the main window: clicks
// queued up and landed late, so Settings seemed to open and close on its own. Only quick reads of
// in-memory state and calls that need the main thread (permission prompts) stay plain.
#[tauri::command]
fn get_status(state: tauri::State<AppState>) -> Status {
    state.status.lock().map(|s| s.clone()).unwrap_or_default()
}

#[tauri::command]
/// The Apps and Week tabs: the same v3 accounting as the Today tab, the Day window and the phone.
async fn summary(
    handle: AppHandle,
    start: i64,
    end: i64,
    buckets: usize,
    app: Option<String>,
    project: Option<String>,
    category: Option<String>,
) -> Result<store::Summary, String> {
    // A week of labeling takes a second or two: on a thread for slow work, not one that serves requests.
    let path = handle.state::<AppState>().db_path.clone();
    commands::slow(path, move |path| {
        let conn = store::open(&path).map_err(|e| e.to_string())?;
        myday::summary(&conn, start, end, buckets, app.as_deref(), project.as_deref(), category.as_deref())
    })
    .await
}

#[tauri::command]
async fn set_label(app: AppHandle, key: String, label: String) -> Result<(), String> {
    let state = app.state::<AppState>();
    let conn = store::open(&state.db_path).map_err(|e| e.to_string())?;
    store::set_label(&conn, &key, &label).map_err(|e| e.to_string())
}

/// Deletes recorded time; `start`/`end` limit it to a range, otherwise all time. Returns ms removed.
#[tauri::command]
async fn delete_time(app: AppHandle, selector: store::Selector, start: Option<i64>, end: Option<i64>) -> Result<i64, String> {
    let state = app.state::<AppState>();
    let mut conn = store::open(&state.db_path).map_err(|e| e.to_string())?;
    let range = start.zip(end);
    let removed = store::delete_time(&mut conn, &selector, range).map_err(|e| e.to_string())?;
    if let Some(c) = state.capture.lock().ok().as_ref().and_then(|c| c.as_ref()) {
        c.reset();
    }
    Ok(removed)
}

/// Deletes the chosen windows of a block (their time inside it), from block detail.
#[tauri::command]
async fn delete_windows(app: AppHandle, ids: Vec<i64>, start: Option<i64>, end: Option<i64>) -> Result<i64, String> {
    let state = app.state::<AppState>();
    let mut conn = store::open(&state.db_path).map_err(|e| e.to_string())?;
    let removed = store::delete_windows(&mut conn, &ids, start.zip(end)).map_err(|e| e.to_string())?;
    if let Some(c) = state.capture.lock().ok().as_ref().and_then(|c| c.as_ref()) {
        c.reset();
    }
    Ok(removed)
}

#[tauri::command]
async fn excluded_apps(app: AppHandle) -> Result<Vec<store::Excluded>, String> {
    let state = app.state::<AppState>();
    let conn = store::open(&state.db_path).map_err(|e| e.to_string())?;
    store::excluded(&conn).map_err(|e| e.to_string())
}

/// A site comes as `site:<what the person typed>`: stored under its plain domain, named by it.
fn site_or_app(bundle_id: String, name: String) -> Result<(String, String), String> {
    match capture::sites::domain_of_key(&bundle_id) {
        Some(typed) => {
            let d = capture::sites::normalize(typed).ok_or_else(|| format!("\"{}\" is not a website address. Try one like youtube.com.", typed.trim()))?;
            Ok((capture::sites::key(&d), d))
        }
        None => Ok((bundle_id, name)),
    }
}

#[tauri::command]
async fn set_excluded(app: AppHandle, bundle_id: String, name: String, excluded: bool) -> Result<Vec<store::Excluded>, String> {
    let state = app.state::<AppState>();
    let conn = store::open(&state.db_path).map_err(|e| e.to_string())?;
    let (bundle_id, name) = site_or_app(bundle_id, name)?;
    store::set_excluded(&conn, &bundle_id, &name, excluded, capture::now_ms()).map_err(|e| e.to_string())?;
    let list = store::excluded(&conn).map_err(|e| e.to_string())?;
    if let Some(c) = state.capture.lock().ok().as_ref().and_then(|c| c.as_ref()) {
        c.set_excluded(list.iter().map(|e| e.bundle_id.clone()).collect());
    }
    Ok(list)
}

#[derive(serde::Serialize)]
struct RulesView {
    rules: Vec<rules::Rule>,
    clients: Vec<rules::Client>,
    default_client: Option<i64>,
}

#[tauri::command]
async fn list_rules(app: AppHandle) -> Result<RulesView, String> {
    let state = app.state::<AppState>();
    let conn = store::open(&state.db_path).map_err(|e| e.to_string())?;
    let e = |e: rusqlite::Error| e.to_string();
    Ok(RulesView {
        rules: rules::list(&conn).map_err(e)?,
        clients: rules::clients(&conn).map_err(e)?,
        default_client: rules::default_client(&conn).map_err(e)?.map(|c| c.id),
    })
}

#[tauri::command]
async fn list_play(app: AppHandle) -> Result<Vec<rules::PlayRule>, String> {
    let state = app.state::<AppState>();
    let conn = store::open(&state.db_path).map_err(|e| e.to_string())?;
    rules::play_rules(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_play(app: AppHandle, when: rules::Conditions, label: String) -> Result<i64, String> {
    let state = app.state::<AppState>();
    let conn = store::open(&state.db_path).map_err(|e| e.to_string())?;
    rules::add_play(&conn, &when, &label, capture::now_ms()).map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_play(app: AppHandle, id: i64) -> Result<(), String> {
    let state = app.state::<AppState>();
    let conn = store::open(&state.db_path).map_err(|e| e.to_string())?;
    rules::remove_play(&conn, id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_client_look(app: AppHandle, id: i64, logo: Option<String>, icon: Option<String>, color: Option<String>) -> Result<(), String> {
    let state = app.state::<AppState>();
    let conn = store::open(&state.db_path).map_err(|e| e.to_string())?;
    rules::set_look(&conn, id, logo.as_deref(), icon.as_deref(), color.as_deref()).map_err(|e| e.to_string())
}

/// Fetches Slack workspace icons for clients that have no logo, off the main thread.
#[tauri::command]
async fn fill_slack_logos(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let path = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = store::open(&path).map_err(|e| e.to_string())?;
        rules::fill_slack_logos(&conn).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_default_client(app: AppHandle, id: Option<i64>) -> Result<(), String> {
    let state = app.state::<AppState>();
    let conn = store::open(&state.db_path).map_err(|e| e.to_string())?;
    rules::set_default_client(&conn, id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_rule(app: AppHandle, client: String, when: rules::Conditions, label: String) -> Result<i64, String> {
    let state = app.state::<AppState>();
    let conn = store::open(&state.db_path).map_err(|e| e.to_string())?;
    rules::add(&conn, &client, &when, &label, capture::now_ms()).map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_rule(app: AppHandle, id: i64) -> Result<(), String> {
    let state = app.state::<AppState>();
    let conn = store::open(&state.db_path).map_err(|e| e.to_string())?;
    rules::remove(&conn, id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn move_rule(app: AppHandle, id: i64, up: bool) -> Result<(), String> {
    let state = app.state::<AppState>();
    let mut conn = store::open(&state.db_path).map_err(|e| e.to_string())?;
    rules::shift(&mut conn, id, up).map_err(|e| e.to_string())
}

#[tauri::command]
async fn place_rule(app: AppHandle, id: i64, to: usize) -> Result<(), String> {
    let state = app.state::<AppState>();
    let mut conn = store::open(&state.db_path).map_err(|e| e.to_string())?;
    rules::place(&mut conn, id, to).map_err(|e| e.to_string())
}

#[tauri::command]
fn request_accessibility() -> bool {
    #[cfg(target_os = "macos")]
    return capture::macos::request_accessibility();
    #[cfg(not(target_os = "macos"))]
    false
}

#[tauri::command]
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
fn open_privacy_settings(pane: String) {
    let anchor = match pane.as_str() {
        "automation" => "Privacy_Automation",
        "screen_recording" => "Privacy_ScreenCapture",
        "full_disk_access" => "Privacy_AllFiles",
        _ => "Privacy_Accessibility",
    };
    #[cfg(target_os = "macos")]
    capture::macos::open_url(&format!("x-apple.systempreferences:com.apple.preference.security?{anchor}"));
}

#[tauri::command]
fn reveal_database(state: tauri::State<AppState>) {
    #[cfg(target_os = "macos")]
    capture::macos::reveal(&state.db_path);
    // Explorer opens the folder with the database selected.
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", state.db_path.display())).spawn();
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = state;
}

#[tauri::command]
fn autostart_enabled(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let launcher = app.autolaunch();
    let result = if enabled { launcher.enable() } else { launcher.disable() };
    result.map_err(|e| e.to_string())?;
    Ok(launcher.is_enabled().unwrap_or(enabled))
}

/// The app's icon as a data URL (cached next to the database).
#[tauri::command]
async fn app_icon(state: tauri::State<'_, AppState>, bundle_id: String) -> Result<Option<String>, ()> {
    Ok(myday::icon_data_url(&state.db_path, &bundle_id))
}

#[tauri::command]
fn submenu_side(state: tauri::State<AppState>) -> &'static str {
    if state.submenu_right.lock().map(|r| *r).unwrap_or(true) {
        "right"
    } else {
        "left"
    }
}

#[tauri::command]
fn update_state(app: AppHandle) -> updates::UpdateState {
    app.state::<updates::Updates>().0.lock().map(|s| s.clone()).unwrap_or_default()
}

/// Makes a new sync key (a device holding the old one is lost or no longer yours), then restarts
/// MyDay so the new key is the one announced on the network. Devices you keep pair again.
#[tauri::command]
async fn reset_sync_key(app: AppHandle) -> Result<String, String> {
    let path = app.state::<AppState>().db_path.clone();
    let fingerprint = commands::slow(path, |path| sync::reset_key(&store::open(&path).map_err(|e| e.to_string())?, &path)).await?;
    let handle = app.clone();
    std::thread::spawn(move || {
        // Long enough for the page to say what happened.
        std::thread::sleep(Duration::from_millis(2500));
        stop_capture(&handle);
        handle.restart();
    });
    Ok(fingerprint)
}

/// Restarts MyDay once, at the end of Setup's permissions (a tester, 8 Dec: it restarted about four
/// times while she allowed them). Screen Recording and Full Disk Access only fully apply to a
/// fresh process, so Setup asks people to choose "Later" in macOS's Quit & Reopen prompt and
/// restarts here when they click Next. Setup has saved its step, so it opens where it was.
#[tauri::command]
async fn restart_app(app: AppHandle) {
    let handle = app.clone();
    std::thread::spawn(move || {
        // Long enough for the page to say it is restarting.
        std::thread::sleep(Duration::from_millis(900));
        stop_capture(&handle);
        handle.restart();
    });
}

/// "Check for updates": only looks. A newer version shows in Settings with "Update now".
#[tauri::command]
fn check_for_updates(app: AppHandle) {
    std::thread::spawn(move || tauri::async_runtime::block_on(updates::check_and_install(app, false)));
}

/// "Update now": backs up, installs and restarts into the new version right away.
#[tauri::command]
fn install_update(app: AppHandle) {
    std::thread::spawn(move || updates::update_now(app));
}


// ---- MyDay ----------------------------------------------------------------------------------

fn conn(state: &tauri::State<AppState>) -> Result<rusqlite::Connection, String> {
    store::open(&state.db_path).map_err(|e| e.to_string())
}










#[derive(serde::Serialize)]
struct Permissions {
    accessibility: bool,
    screen_recording: bool,
    /// Automation is granted per browser on first use; we can only say whether it was asked.
    automation_asked: bool,
    full_disk_access: bool,
    /// Browsers that said no to Automation since MyDay started (their sites never show up), by
    /// name ("Chrome"). Found when MyDay reads one, so a browser not used yet is not in it.
    automation_denied: Vec<String>,
}

fn permissions() -> Permissions {
    #[cfg(target_os = "macos")]
    let accessibility = capture::macos::accessibility_trusted();
    #[cfg(not(target_os = "macos"))]
    let accessibility = false;
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    // Readable only with Full Disk Access.
    let fda = std::fs::read_dir(home.join("Library/Safari")).is_ok() || std::fs::File::open(home.join("Library/Application Support/com.apple.TCC/TCC.db")).is_ok();
    #[cfg(target_os = "macos")]
    let automation_denied = capture::macos::automation_denied().into_iter().map(|(_, name)| name).collect();
    #[cfg(not(target_os = "macos"))]
    let automation_denied = Vec::new();
    Permissions { accessibility, screen_recording: screens::can_capture(), automation_asked: false, full_disk_access: fda, automation_denied }
}

/// The permissions MyDay needs that macOS does not grant right now: Screen Recording, Accessibility
/// and Full Disk Access. Empty before onboarding and off the Mac. After an update signed
/// differently, System Settings can still show MyDay switched on while macOS no longer trusts it,
/// so this asks macOS, not the settings list.
fn missing_permissions(c: &rusqlite::Connection) -> Vec<&'static str> {
    if !cfg!(target_os = "macos") || myday::setting(c, "onboarded").as_deref() != Some("1") {
        return Vec::new();
    }
    missing_of(&permissions())
}

/// The needed permissions `p` says macOS refuses.
fn missing_of(p: &Permissions) -> Vec<&'static str> {
    let mut out = Vec::new();
    if !p.screen_recording {
        out.push("screen_recording");
    }
    if !p.accessibility {
        out.push("accessibility");
    }
    if !p.full_disk_access {
        out.push("full_disk_access");
    }
    out
}

/// "Later" on the missing permissions card hides it, and its menu bar dot, until this time (Unix ms).
fn permissions_snoozed(c: &rusqlite::Connection) -> bool {
    myday::setting(c, "perms_snoozed_until").and_then(|v| v.parse::<i64>().ok()).is_some_and(|t| t > capture::now_ms())
}

/// Missing permissions the menu bar should flag with its dot: some, and not put off with "Later".
fn permissions_nag(c: &rusqlite::Connection) -> bool {
    !permissions_snoozed(c) && !missing_permissions(c).is_empty()
}

/// Of the missing permissions, those System Settings shows switched on for MyDay: macOS's own
/// permission list (TCC.db, readable with Full Disk Access) says allowed, yet macOS does not trust
/// this copy. That is a grant left from a copy signed differently (an update, 1.0.11's Developer
/// ID): toggling does nothing, removing MyDay with − and adding it back does (a tester, 9 Dec:
/// "already allowed, but still show to check"). Empty when the list can't be read.
#[cfg(target_os = "macos")]
fn stale_permissions(missing: &[&'static str]) -> Vec<&'static str> {
    let path = "/Library/Application Support/com.apple.TCC/TCC.db";
    let open = |uri: &str| rusqlite::Connection::open_with_flags(uri, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI);
    let Ok(db) = open(&format!("file:{}?mode=ro", path.replace(' ', "%20"))).or_else(|_| open(&format!("file:{}?immutable=1", path.replace(' ', "%20")))) else {
        return Vec::new();
    };
    missing
        .iter()
        .copied()
        .filter(|k| {
            let service = match *k {
                "screen_recording" => "kTCCServiceScreenCapture",
                "accessibility" => "kTCCServiceAccessibility",
                _ => return false,
            };
            db.query_row("SELECT MAX(auth_value) FROM access WHERE service = ?1 AND client = 'com.pedanticdesign.myday'", [service], |r| r.get::<_, Option<i64>>(0))
                .ok()
                .flatten()
                .is_some_and(|v| v == 2)
        })
        .collect()
}

#[derive(serde::Serialize)]
struct PermissionCheck {
    /// screen_recording, accessibility, full_disk_access: what MyDay needs and macOS refuses.
    missing: Vec<&'static str>,
    /// Of `missing`, the ones switched on in System Settings but not trusted (see `stale_permissions`).
    stale: Vec<&'static str>,
    /// Put off with "Later": the card stays hidden until then.
    snoozed: bool,
    /// Each permission as macOS answers now, for Settings › Permissions (also before onboarding).
    state: Permissions,
}

/// For the popover's missing permissions card, the main window's red "2 Permissions" chip and
/// Settings › Permissions (after an update, or a permission turned off). Asks macOS each time.
#[tauri::command]
async fn permission_check(app: AppHandle) -> Result<PermissionCheck, String> {
    let state = app.state::<AppState>();
    let c = conn(&state)?;
    let p = permissions();
    let onboarded = cfg!(target_os = "macos") && myday::setting(&c, "onboarded").as_deref() == Some("1");
    let missing = if onboarded { missing_of(&p) } else { Vec::new() };
    #[cfg(target_os = "macos")]
    let stale = stale_permissions(&missing);
    #[cfg(not(target_os = "macos"))]
    let stale = Vec::new();
    Ok(PermissionCheck { missing, stale, snoozed: permissions_snoozed(&c), state: p })
}

/// "Later" on the missing permissions card: hide it and the dot for `hours`.
#[tauri::command]
async fn permission_snooze(app: AppHandle, hours: i64) -> Result<(), String> {
    let state = app.state::<AppState>();
    let c = conn(&state)?;
    let until = capture::now_ms() + hours.clamp(1, 24 * 7) * 3_600_000;
    myday::set_setting(&c, "perms_snoozed_until", &until.to_string()).map_err(|e| e.to_string())?;
    MENUBAR_NUDGE.store(true, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

#[derive(serde::Serialize)]
struct SetupState {
    onboarded: bool,
    ai: String,
    permissions: Permissions,
    catalog_size: usize,
    migrated_from_uptime: bool,
    device_id: String,
    self_built: bool,
    support_asked: bool,
    /// A paired iPhone has sent something.
    phone_paired: bool,
    /// Whole days since MyDay first ran (the support ask waits for day 3, Q93).
    days_since_first_run: i64,
    /// "Remind me later" for the support ask, Unix ms.
    support_remind_at: Option<i64>,
}

/// Not signed with a Developer ID: built from source (Q93). Asked of `codesign` once per launch;
/// the answer cannot change while the app runs, and Settings asks for the setup state often.
fn self_built() -> bool {
    static BUILT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *BUILT.get_or_init(|| {
        cfg!(debug_assertions) || !std::process::Command::new("/usr/bin/codesign").args(["-dv", "/Applications/MyDay.app"]).output().map(|o| String::from_utf8_lossy(&o.stderr).contains("Developer ID")).unwrap_or(false)
    })
}

#[tauri::command]
async fn setup_state(app: AppHandle) -> Result<SetupState, String> {
    let state = app.state::<AppState>();
    let c = conn(&state)?;
    let g = |k: &str| myday::setting(&c, k);
    let mut p = permissions();
    p.automation_asked = g("automation_asked").is_some();
    Ok(SetupState {
        onboarded: g("onboarded").as_deref() == Some("1"),
        ai: g("ai").unwrap_or_else(|| "local".into()),
        permissions: p,
        catalog_size: myday_core::catalog::Catalog::shipped().len(),
        migrated_from_uptime: g("migrated_from_uptime").is_some(),
        device_id: myday::device_id(&c),
        // Not signed with a Developer ID: built from source (Q93).
        self_built: self_built(),
        support_asked: g("support_asked").is_some(),
        days_since_first_run: {
            let first = g("first_run_at").and_then(|v| v.parse::<i64>().ok()).unwrap_or_else(|| {
                let now = capture::now_ms();
                let _ = myday::set_setting(&c, "first_run_at", &now.to_string());
                now
            });
            (capture::now_ms() - first) / 86_400_000
        },
        support_remind_at: g("support_remind_at").and_then(|v| v.parse().ok()).filter(|v: &i64| *v > 0),
        phone_paired: c.query_row("SELECT COUNT(*) FROM devices WHERE kind = 'iphone'", [], |r| r.get::<_, i64>(0)).unwrap_or(0) > 0,
    })
}



/// The exact telemetry payloads (an example crash report, yesterday's real summary), for the
/// onboarding step and Settings › Privacy.
#[tauri::command]
async fn telemetry_preview(app: AppHandle) -> Result<serde_json::Value, String> {
    let path = app.state::<AppState>().db_path.clone();
    commands::slow(path, |path| Ok(crate::telemetry::preview(&store::open(&path).map_err(|e| e.to_string())?))).await
}

/// A web view error, sent as a crash report when those are on (scrubbed, file name and line only).
#[tauri::command]
async fn telemetry_js_error(app: AppHandle, message: String, source: Option<String>, line: Option<u32>) {
    // Sending waits on the network (up to 15 s): never on a thread that serves requests.
    let path = app.state::<AppState>().db_path.clone();
    let _ = commands::slow(path, move |path| {
        if let Ok(c) = store::open(&path) {
            crate::telemetry::record_js_error(&c, &path, &message, source.as_deref(), line);
        }
        Ok(())
    })
    .await;
}

/// Usage counters from the web view: seconds with a MyDay window in front, screens opened. Kept
/// only while usage numbers are on.
#[tauri::command]
async fn telemetry_bump(app: AppHandle, key: String, n: i64) {
    let state = app.state::<AppState>();
    if crate::telemetry::ui_key_ok(&key) && (0..=3600).contains(&n) {
        if let Ok(c) = conn(&state) {
            crate::telemetry::bump(&c, &key, n);
        }
    }
}

/// Asks for one permission. Screen Recording and Accessibility show the system prompt; the others
/// open the right pane of System Settings.
#[tauri::command]
fn request_permission(state: tauri::State<AppState>, kind: String) -> bool {
    let granted = match kind.as_str() {
        "screen_recording" => {
            let ok = screens::request_capture();
            if !ok {
                #[cfg(target_os = "macos")]
                capture::macos::open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture");
            }
            ok
        }
        "accessibility" => request_accessibility(),
        "automation" => {
            if let Ok(c) = conn(&state) {
                let _ = myday::set_setting(&c, "automation_asked", "1");
            }
            // Any question to a running browser shows the prompt. Only how many windows it has is
            // asked: nothing about a page (and so nothing about a private window) is read here.
            for name in ["Google Chrome", "Safari", "Arc"] {
                let running = std::process::Command::new("/usr/bin/pgrep").args(["-x", name]).status().is_ok_and(|s| s.success());
                if running {
                    let script = format!("tell application \"{name}\" to count windows");
                    let _ = std::process::Command::new("/usr/bin/osascript").args(["-e", &script]).output();
                }
            }
            true
        }
        "full_disk_access" => {
            #[cfg(target_os = "macos")]
            capture::macos::open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles");
            permissions().full_disk_access
        }
        _ => false,
    };
    // The menu bar dot also stands for missing permissions: redraw it soon.
    MENUBAR_NUDGE.store(true, std::sync::atomic::Ordering::SeqCst);
    granted
}







/// Asks for a folder with the system's picker, for a folder rule ("my own folders", a tester).
/// None when the person cancels.
#[tauri::command]
async fn choose_folder() -> Result<Option<String>, String> {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("/usr/bin/osascript")
            .args(["-e", "POSIX path of (choose folder with prompt \"Time in this folder counts for the project\")"])
            .output()
            .map_err(|e| e.to_string())?;
        // Cancel exits non-zero with "User canceled" (-128).
        if !out.status.success() {
            return Ok(None);
        }
        let p = String::from_utf8_lossy(&out.stdout).trim().trim_end_matches('/').to_string();
        Ok((!p.is_empty()).then_some(p))
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("Type the folder's path instead.".into())
    }
}

#[tauri::command]
async fn mcp_config() -> serde_json::Value {
    mcp::config_snippet()
}





#[derive(serde::Serialize)]
struct Storage {
    screenshots_bytes: u64,
    database_bytes: u64,
}

#[tauri::command]
async fn storage(app: AppHandle) -> Result<Storage, String> {
    // Adds up every screenshot file: a walk of a few thousand files.
    let path = app.state::<AppState>().db_path.clone();
    commands::slow(path, |path| Ok(Storage { screenshots_bytes: screens::usage_bytes(&path), database_bytes: std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) })).await
}

#[tauri::command]
async fn flush_screenshots(app: AppHandle) -> Result<usize, String> {
    let path = app.state::<AppState>().db_path.clone();
    commands::slow(path, |path| Ok(screens::flush(&store::open(&path).map_err(|e| e.to_string())?, &path))).await
}

/// The opt-in cleanup behind Settings > Privacy: removes screenshots and read text of private
/// windows taken before they were left alone. Returns the rows removed.
#[tauri::command]
async fn purge_private_screenshots(app: AppHandle) -> Result<usize, String> {
    let path = app.state::<AppState>().db_path.clone();
    commands::slow(path, |path| screens::purge_private(&store::open(&path).map_err(|e| e.to_string())?).map(|(rows, _)| rows).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn screenshot_data(app: AppHandle, path: String) -> Option<String> {
    let state = app.state::<AppState>();
    use base64::Engine;
    let p = std::path::PathBuf::from(&path);
    if !p.starts_with(screens::dir(&state.db_path)) || path.contains("..") {
        return None;
    }
    commands::slow(p, |p| Ok(std::fs::read(&p).ok().map(|b| format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(b))))).await.ok().flatten()
}

#[derive(serde::Serialize)]
struct PhoneData {
    /// Full Disk Access lets MyDay read the iPhone's app time.
    readable: bool,
    /// The newest iPhone app record on this Mac, and when the iPhone last synced (Unix ms).
    latest: Option<i64>,
    last_sync: Option<i64>,
}

/// How fresh the iPhone's app time is, so the app can say "Phone data as of 17:29".
#[tauri::command]
async fn phone_data() -> PhoneData {
    PhoneData { readable: biome::readable(), latest: biome::latest(), last_sync: biome::last_sync() }
}

/// The sync worker's status and "round now" flag, when sync is set up.
type SyncHandles = (Option<Arc<Mutex<sync::SyncStatus>>>, Option<Arc<std::sync::atomic::AtomicBool>>);
fn sync_handles(app: &AppHandle) -> Result<SyncHandles, String> {
    let db_state = app.state::<Db>();
    let guard = db_state.sync.lock().map_err(|e| e.to_string())?;
    Ok(match guard.as_ref() {
        Some(s) => (Some(s.status.clone()), Some(s.nudge.clone())),
        None => (None, None),
    })
}

/// What reaches this Mac from the iPhone without the iPhone doing anything: the app time macOS
/// syncs by itself, and a sync round (iCloud and the local network) for whatever the iPhone left
/// there, waiting up to 10 s for it. The iPhone itself cannot be woken from the Mac: what it has
/// not sent yet arrives when it next syncs (opened, or woken by iOS). `meanwhile` runs while the
/// round is under way (the Computer chip's sort reads the TVs there).
fn fetch_phone(db: &std::path::Path, (status, nudge): SyncHandles, meanwhile: impl FnOnce()) {
    let before = status.as_ref().and_then(|s| s.lock().ok().and_then(|x| x.last_sync));
    if let Some(n) = &nudge {
        n.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    // Share today with the phone in that round too, so its view of the day moves as well.
    sync::share_now();
    if biome::readable() {
        if let Ok(c) = store::open(db) {
            let _ = biome::import(&c);
        }
    }
    meanwhile();
    if let Some(st) = status {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(10) {
            if st.lock().ok().and_then(|x| x.last_sync) != before {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// The Computer chip clicked: fetch every late source now instead of on its timer (the iPhone's
/// share as in `fetch_phone`, all TVs in use) and stamp the day as sorted.
///
/// The same run sorts the day again when the app is opened: the window asks with
/// `if_older_than_ms` (10 minutes) each time it comes to the front, and nothing runs when the
/// last sort is newer than that. One run at a time: a second call waits for the first and then
/// finds the day just sorted. Returns whether this call sorted; a run stamps `sorted_at`.
/// The Phone and TV chips do not come here: each fetches only its own device (`phone_fetch`,
/// `tv_refresh`), so a click on one never shows as a sort on the Computer chip.
#[tauri::command]
async fn settle_now(app: AppHandle, if_older_than_ms: Option<i64>) -> Result<bool, String> {
    static ONE: Mutex<()> = Mutex::new(());
    let db = app.state::<AppState>().db_path.clone();
    let sorted_at = |db: &std::path::Path| store::open(db).ok().and_then(|c| myday::setting(&c, myday::SORTED_AT)).and_then(|v| v.parse::<i64>().ok());
    // Not due: answer at once, without waiting on a run under way.
    if let Some(age) = if_older_than_ms {
        if !myday::sort_due(sorted_at(&db), capture::now_ms(), age) {
            return Ok(false);
        }
    }
    let handles = sync_handles(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        // Another window's run ended while this one waited: the day is sorted, nothing to add.
        if !myday::sort_due(sorted_at(&db), capture::now_ms(), if_older_than_ms.unwrap_or(5_000)) {
            return false;
        }
        // Stamped as the run starts, so the day shared with the phone in this run's round already
        // carries it, and a window asking meanwhile is told at once that a sort is not due.
        if let Ok(c) = store::open(&db) {
            let _ = myday::set_setting(&c, myday::SORTED_AT, &capture::now_ms().to_string());
        }
        fetch_phone(&db, handles, || {
            if tv::any_known(&db) {
                tv::tick(&db, true);
            }
        });
        true
    })
    .await
    .map_err(|e| e.to_string())
}

/// The Phone chip clicked: fetch what the iPhone has handed over (`fetch_phone`), without sorting
/// the day. The window reloads the day afterwards and compares the Phone chip's time to tell a
/// fresh sync from one that has to wait for the iPhone.
#[tauri::command]
async fn phone_fetch(app: AppHandle) -> Result<(), String> {
    let db = app.state::<AppState>().db_path.clone();
    let handles = sync_handles(&app)?;
    tauri::async_runtime::spawn_blocking(move || fetch_phone(&db, handles, || ())).await.map_err(|e| e.to_string())
}

/// The TVs you added, as of the last read (instant, no network).
#[tauri::command]
async fn tv_status(app: AppHandle) -> tv::TvReport {
    let state = app.state::<AppState>();
    tv::report(&state.db_path)
}

/// Reads the TVs you added: those that are due, or all of them with `force`. Looks for no new TV.
#[tauri::command]
async fn tv_refresh(state: tauri::State<'_, AppState>, force: bool) -> Result<tv::TvReport, String> {
    let db = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || tv::tick(&db, force)).await.map_err(|e| e.to_string())
}

/// "Add a TV": looks for Android TVs on this network, once (about 4 s).
#[tauri::command]
async fn tv_scan(state: tauri::State<'_, AppState>) -> Result<Vec<tv::Found>, String> {
    let db = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || tv::scan(&db)).await.map_err(|e| e.to_string())
}

/// Adds a TV picked from `tv_scan` and reads it (the TV then asks to allow this computer).
#[tauri::command]
async fn tv_add(state: tauri::State<'_, AppState>, tv: tv::Tv) -> Result<tv::TvReport, String> {
    let db = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || tv::add(&db, &tv)).await.map_err(|e| e.to_string())?
}

/// Forgets a TV; the time already read from it stays.
#[tauri::command]
async fn tv_remove(state: tauri::State<'_, AppState>, id: String) -> Result<tv::TvReport, String> {
    let db = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || tv::remove(&db, &id)).await.map_err(|e| e.to_string())?
}

/// Whether to ask "Do you have an Android TV?" now (day two, a week later, then monthly).
#[tauri::command]
async fn tv_prompt(app: AppHandle) -> Result<tv::Prompt, String> {
    let state = app.state::<AppState>();
    Ok(tv::prompt(&conn(&state)?, &state.db_path, capture::now_ms()))
}

/// The answer: "yes", "later" or "never".
#[tauri::command]
async fn tv_prompt_answer(app: AppHandle, answer: String) -> Result<(), String> {
    let state = app.state::<AppState>();
    tv::prompt_answer(&conn(&state)?, &answer, capture::now_ms())
}

#[tauri::command]
async fn screenshots(app: AppHandle, start: i64, end: i64) -> Result<Vec<screens::Shot>, String> {
    let path = app.state::<AppState>().db_path.clone();
    commands::slow(path, move |path| screens::list(&store::open(&path).map_err(|e| e.to_string())?, start, end).map_err(|e| e.to_string())).await
}

/// A small JPEG of a screenshot as a data URL (made once, kept next to it).
#[tauri::command]
async fn screenshot_thumb(state: tauri::State<'_, AppState>, path: String) -> Result<Option<String>, ()> {
    use base64::Engine;
    let p = std::path::PathBuf::from(&path);
    if !p.starts_with(screens::dir(&state.db_path)) || path.contains("..") {
        return Ok(None);
    }
    // The first time, the small copy is made by another program.
    Ok(commands::slow(p, |p| Ok(screens::thumb(&p).and_then(|t| std::fs::read(t).ok()).map(|b| format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(b))))).await.ok().flatten())
}

#[tauri::command]
async fn delete_screenshot(app: AppHandle, path: String) -> Result<(), String> {
    let state = app.state::<AppState>();
    let p = std::path::PathBuf::from(&path);
    if !p.starts_with(screens::dir(&state.db_path)) || path.contains("..") {
        return Err("not a screenshot".into());
    }
    screens::delete(&conn(&state)?, &p);
    Ok(())
}

/// For the "Hey, we know you have Claude" card: Claude on this Mac, and MyDay connected to it yet.
#[tauri::command]
async fn claude_status() -> serde_json::Value {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    let (installed, connected) = mcp::claude_status(&home);
    serde_json::json!({"installed": installed, "connected": connected})
}

/// Settings › Claude: Claude Desktop and Claude Code on this Mac, and whether each has MyDay.
#[tauri::command]
async fn claude_apps() -> mcp::ClaudeApps {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    mcp::claude_apps(&home)
}

/// Adds MyDay to Claude Desktop (or takes it out). Claude reads its settings when it starts.
#[tauri::command]
async fn claude_connect(on: bool) -> Result<mcp::ClaudeApps, String> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).ok_or("No home folder")?;
    mcp::set_desktop_connected(&home, on)?;
    Ok(mcp::claude_apps(&home))
}

/// Takes back one change Claude made (Settings › Claude, Recent questions): the log line made at `at`.
#[tauri::command]
async fn mcp_undo(app: AppHandle, at: i64) -> Result<String, String> {
    let path = app.state::<AppState>().db_path.clone();
    commands::slow(path, move |path| mcp::undo(&store::open(&path).map_err(|e| e.to_string())?, at)).await
}

#[tauri::command]
async fn claude_code_command() -> String {
    mcp::claude_code_command()
}

// Commands that open a window are async: on Windows a synchronous command that builds a
// WebView2 window deadlocks the main thread, so MyDay froze after Setup's last click.
#[tauri::command]
async fn open_day(app: AppHandle, date: Option<String>) {
    show_day(&app, date);
}

/// The main window at a view: Month, Week, or Settings at a section ("settings/claude").
/// "privacy" and "sources" are the old pages, now sections of Settings. "check": today, with the
/// Quick check deck open.
#[tauri::command]
async fn open_day_view(app: AppHandle, view: String) -> Result<(), String> {
    let ok = ["privacy", "month", "week", "sources", "settings", "check"].contains(&view.as_str())
        || view.strip_prefix("settings/").is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '/' || c == '%' || c == '.' || c == '_'));
    if !ok {
        return Err(format!("no view {view}"));
    }
    show_day_at(&app, Some(format!("day/view/{view}")));
    Ok(())
}

/// The main window with a breakdown open in its side panel: what a row in the menu bar's
/// breakdown names (an app, a site, a project or a category), on `date`, for `days` days.
#[tauri::command]
async fn open_breakdown(app: AppHandle, date: String, kind: String, value: String, days: Option<u32>) -> Result<(), String> {
    let date_ok = date.len() == 10 && date.chars().enumerate().all(|(i, c)| if i == 4 || i == 7 { c == '-' } else { c.is_ascii_digit() });
    if !date_ok || !["app", "site", "project", "category"].contains(&kind.as_str()) || value.is_empty() {
        return Err("nothing to open".into());
    }
    let value: String = url::form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>().replace('+', "%20");
    let days = days.unwrap_or(1).clamp(1, 31);
    let tail = if days > 1 { format!("/{days}") } else { String::new() };
    show_day_at(&app, Some(format!("day/{date}/{kind}/{value}{tail}")));
    Ok(())
}

/// "I want to contribute more": the card deck, in the Day window.
#[tauri::command]
async fn open_contribute(app: AppHandle) {
    show_day_at(&app, Some("contribute".into()));
}

#[tauri::command]
async fn finish_onboarding(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let c = conn(&state)?;
    myday::set_setting(&c, "onboarded", "1").map_err(|e| e.to_string())?;
    // A new user starts on this version: its What's new is not news to them.
    if !myday::WHATS_NEW.is_empty() {
        let _ = myday::set_setting(&c, "whats_new_seen", myday::WHATS_NEW);
    }
    let welcome: Vec<_> = live(&app, WELCOME).into_iter().collect();
    close_then(&app, welcome, |app| show_day(app, None));
    Ok(())
}

#[derive(serde::Serialize)]
struct WhatsNewState {
    /// The version whose notes this build carries (src/whatsnew/notes/<version>.json), if any.
    version: Option<&'static str>,
    /// Not yet dismissed or read: the popover shows the card and the menu bar icon its dot.
    pending: bool,
}

#[tauri::command]
async fn whats_new(app: AppHandle) -> Result<WhatsNewState, String> {
    let state = app.state::<AppState>();
    let c = conn(&state)?;
    Ok(WhatsNewState { version: (!myday::WHATS_NEW.is_empty()).then_some(myday::WHATS_NEW), pending: myday::whats_new_pending(&c) })
}

/// Dismissed: no card and no dot until the next version with notes.
#[tauri::command]
async fn whats_new_seen(app: AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    mark_whats_new_seen(&conn(&state)?)
}

fn mark_whats_new_seen(c: &rusqlite::Connection) -> Result<(), String> {
    if !myday::WHATS_NEW.is_empty() {
        myday::set_setting(c, "whats_new_seen", myday::WHATS_NEW).map_err(|e| e.to_string())?;
    }
    MENUBAR_NUDGE.store(true, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

/// The What's new window (from the popover card or Settings); opening it counts as seen.
#[tauri::command]
async fn open_whats_new(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<(), String> {
    mark_whats_new_seen(&conn(&state)?)?;
    hide_popover(&app);
    show_whats_new(&app);
    Ok(())
}

fn show_whats_new(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(w) = live(app, WHATS_NEW) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let built = WebviewWindowBuilder::new(app, fresh_label(WHATS_NEW), WebviewUrl::App("index.html#whats-new".into()))
        .title("What's new in MyDay")
        .inner_size(640.0, 820.0)
        .min_inner_size(520.0, 560.0)
        .resizable(true)
        .mac_title_bar()
        .center()
        .build();
    match built {
        Ok(w) => {
            back_to_menu_bar_on_close(app, &w);
            let _ = w.set_focus();
        }
        Err(e) => log::error!("what's new window: {e}"),
    }
}

/// When `w` closes and no other Dock window is open, MyDay goes back to living in the menu bar.
fn back_to_menu_bar_on_close(app: &AppHandle, w: &tauri::WebviewWindow) {
    let handle = app.clone();
    w.on_window_event(move |e| {
        if let WindowEvent::Destroyed = e {
            #[cfg(target_os = "macos")]
            if no_dock_windows(&handle) {
                let _ = handle.set_activation_policy(tauri::ActivationPolicy::Accessory);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = &handle;
        }
    });
}

#[tauri::command]
fn close_whats_new(app: AppHandle) {
    if let Some(w) = live(&app, WHATS_NEW) {
        let _ = w.close();
    }
}

/// Whether the menu bar behind the tray icon is dark (it follows the wallpaper as well as the
/// system appearance, so ask the icon's own button).
#[cfg(target_os = "macos")]
fn menubar_is_dark(app: &AppHandle) -> bool {
    let Some(tray) = app.tray_by_id("myday") else { return false };
    tray.with_inner_tray_icon(|t| {
        use objc2_app_kit::{NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua};
        let Some(mtm) = objc2::MainThreadMarker::new() else { return false };
        let Some(button) = t.ns_status_item().and_then(|item| item.button(mtm)) else { return false };
        // SAFETY: AppKit's appearance name constants, valid for the life of the process.
        let (light, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
        let names = objc2_foundation::NSArray::from_slice(&[light, dark]);
        button.effectiveAppearance().bestMatchFromAppearancesWithNames(&names).is_some_and(|n| &*n == dark)
    })
    .unwrap_or(false)
}

#[cfg(not(target_os = "macos"))]
fn menubar_is_dark(_app: &AppHandle) -> bool {
    false
}

/// Opens the Day window (the main window), or brings it forward.
fn show_day(app: &AppHandle, date: Option<String>) {
    show_day_at(app, date.map(|d| format!("day/{d}")));
}

/// `show_day` at a page of the window (`#hash`), the day by default.
fn show_day_at(app: &AppHandle, hash: Option<String>) {
    // The popover is only hidden (it stays warm), so no window is destroyed while this one is
    // built (see `close_then` for why that matters).
    hide_popover(app);
    open_day_window(app, hash);
}

fn open_day_window(app: &AppHandle, hash: Option<String>) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(w) = live(app, DAY) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        if let Some(h) = hash {
            let _ = w.eval(format!("window.location.hash = {}", serde_json::to_string(&h).unwrap_or_default()));
        }
        return;
    }
    let url = format!("index.html#{}", hash.as_deref().unwrap_or("day"));
    let built = WebviewWindowBuilder::new(app, fresh_label(DAY), WebviewUrl::App(url.into()))
        .title("MyDay")
        .inner_size(1180.0, 820.0)
        .min_inner_size(860.0, 560.0)
        .resizable(true)
        .mac_title_bar()
        .center()
        .build();
    match built {
        Ok(w) => {
            back_to_menu_bar_on_close(app, &w);
            let _ = w.set_focus();
        }
        Err(e) => log::error!("day window: {e}"),
    }
}

fn show_welcome(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(w) = live(app, WELCOME) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let built = WebviewWindowBuilder::new(app, fresh_label(WELCOME), WebviewUrl::App("index.html#welcome".into()))
        .title("Welcome to MyDay")
        .inner_size(1040.0, 720.0)
        .min_inner_size(900.0, 640.0)
        .resizable(true)
        .mac_title_bar()
        .center()
        .build();
    if let Ok(w) = built {
        let _ = w.set_focus();
    }
}

/// Opens an https link in the default browser (the repo, the X post for the support ask).
#[tauri::command]
fn open_link(url: String) -> bool {
    if !url.starts_with("https://") || url.contains('\n') {
        return false;
    }
    #[cfg(target_os = "macos")]
    capture::macos::open_url(&url);
    true
}

#[tauri::command]
async fn open_welcome(app: AppHandle) {
    show_welcome(&app);
}

/// Ends the open session and stops sampling, before quitting or restarting.
pub(crate) fn stop_capture(app: &AppHandle) {
    if let Some(mut c) = app.state::<AppState>().capture.lock().ok().and_then(|mut c| c.take()) {
        c.shutdown();
    }
}

/// Opens the Settings window, or brings it forward.
fn show_settings(app: &AppHandle) {
    show_settings_at(app, None);
}

/// Opens Settings at a place given as a hash ("#settings/clients/<project>"). Settings is a page
/// of the main window now: "#settings/<place>" becomes "#day/view/settings/<place>".
fn show_settings_at(app: &AppHandle, hash: Option<&str>) {
    let place = hash.and_then(|h| h.strip_prefix("#settings")).map(|r| r.trim_start_matches('/')).unwrap_or("");
    let place: String = place.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '/' | '%' | '.' | '_')).collect();
    show_day_at(app, Some(if place.is_empty() { "day/view/settings".into() } else { format!("day/view/settings/{place}") }));
}

#[tauri::command]
async fn open_settings(app: AppHandle, hash: Option<String>) {
    show_settings_at(&app, hash.as_deref());
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

/// Moves the popover under the tray icon and says whether submenus open to the right.
fn place_popover(app: &AppHandle, window: &tauri::WebviewWindow) -> bool {
    let Ok(scale) = window.scale_factor() else { return true };
    let icon = app
        .tray_by_id("myday")
        .and_then(|t| t.rect().ok().flatten())
        .map(|r| (r.position.to_physical::<f64>(scale), r.size.to_physical::<f64>(scale)));
    let on_screen = |p: &tauri::PhysicalPosition<f64>| {
        app.available_monitors().ok().is_some_and(|ms| {
            ms.iter().any(|m| {
                let (mx, my) = (m.position().x as f64, m.position().y as f64);
                p.x >= mx && p.x < mx + m.size().width as f64 && p.y >= my && p.y < my + m.size().height as f64
            })
        })
    };
    // On Windows the icon often sits in the hidden-icons overflow, or the card is opened from the
    // tray menu: the icon has no usable position then, and the pointer is where the user clicked.
    let icon = icon.filter(|(p, _)| on_screen(p)).or_else(|| {
        app.cursor_position().ok().filter(|p| on_screen(p)).map(|p| (p, tauri::PhysicalSize::new(0.0, 0.0)))
    });
    let Some((pos, size)) = icon else {
        // No icon position known: the positioner's guess, card centered.
        let _ = window.move_window(Position::TrayBottomCenter);
        return true;
    };
    let center = pos.x + size.width / 2.0;
    let bottom = pos.y + size.height;
    let monitor = app.available_monitors().ok().and_then(|ms| {
        ms.into_iter().find(|m| {
            let (mx, mw) = (m.position().x as f64, m.size().width as f64);
            let (my, mh) = (m.position().y as f64, m.size().height as f64);
            center >= mx && center < mx + mw && pos.y >= my && pos.y < my + mh
        })
    });
    let (left, right_edge) = monitor
        .as_ref()
        .map(|m| (m.position().x as f64, m.position().x as f64 + m.size().width as f64))
        .unwrap_or((f64::MIN / 4.0, f64::MAX / 4.0));
    // The Windows taskbar is usually at the bottom of the screen: placed under the icon, the card
    // would open below the screen and never be seen. An icon in the lower half opens it above.
    let icon_low = monitor.as_ref().is_some_and(|m| pos.y > m.position().y as f64 + m.size().height as f64 / 2.0);
    let height = window.outer_size().map(|s| s.height as f64).unwrap_or(POPOVER_HEIGHT * scale);
    let card = CARD_WIDTH * scale;
    let room = (POPOVER_WIDTH - CARD_WIDTH) * scale;
    let margin = 4.0 * scale;
    let card_x = (center - card / 2.0).min(right_edge - card - margin).max(left + margin);
    let submenu_right = card_x + card + room <= right_edge;
    let x = if submenu_right { card_x } else { card_x - room };
    let y = if icon_low { pos.y - height - margin } else { bottom };
    let _ = window.set_position(tauri::PhysicalPosition::new(x.round() as i32, y.round() as i32));
    submenu_right
}

fn toggle_popover(app: &AppHandle) {
    if let Some(w) = live(app, POPOVER) {
        hide_popover_window(&w);
        return;
    }
    let state = app.state::<AppState>();
    let just_closed = state
        .last_blur_close
        .lock()
        .ok()
        .and_then(|t| *t)
        .is_some_and(|t| t.elapsed() < Duration::from_millis(250));
    if just_closed {
        return;
    }
    // One popover is kept warm, hidden between glances: building a web view on each click took
    // 0.3 to 0.7 s before the first paint and longer before the day showed. Hidden, it already
    // holds the last day it drew and only refreshes it (`useVisibleInterval` reloads when shown).
    let Some(window) = warm_popover(app).or_else(|| build_popover(app)) else { return };
    // The window is the card plus room for submenus on one side. The card sits right under the
    // ring icon, kept on screen; submenus open to the right like macOS menus unless the screen
    // ends there, in which case the room goes on the left.
    let right = place_popover(app, &window);
    if let Ok(mut side) = app.state::<AppState>().submenu_right.lock() {
        *side = right;
    }
    if let Ok(mut t) = app.state::<AppState>().popover_opened.lock() {
        *t = Some(Instant::now());
    }
    let _ = window.emit_to(window.label(), "glance-shown", right);
    let _ = window.show();
    let _ = window.set_focus();
}

/// The hidden popover kept for the next click: a popover window that still answers (one whose
/// close went astray answers nothing and is skipped).
fn warm_popover(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    app.webview_windows().into_iter().filter(|(l, _)| is_kind(l, POPOVER)).map(|(_, w)| w).find(|w| w.is_visible().is_ok())
}

/// Hides the popover and tells its page, which puts its card back to the plain glance (no open
/// cards, menus or messages) while nobody sees it.
fn hide_popover_window(w: &tauri::WebviewWindow) {
    let _ = w.hide();
    let _ = w.emit_to(w.label(), "glance-hidden", ());
}

/// Hides the popover if it is open (before another window opens, or from the page itself).
fn hide_popover(app: &AppHandle) {
    if let Some(w) = live(app, POPOVER) {
        hide_popover_window(&w);
    }
}

#[tauri::command]
fn close_popover(app: AppHandle) {
    hide_popover(&app);
}
/// Builds the popover, hidden. Built once at launch and kept; rebuilt only if it was lost.
fn build_popover(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    let window = match WebviewWindowBuilder::new(app, fresh_label(POPOVER), WebviewUrl::App("index.html".into()))
        .title("MyDay")
        .inner_size(POPOVER_WIDTH, POPOVER_HEIGHT)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .build()
    {
        Ok(w) => w,
        Err(e) => {
            log::error!("popover: {e}");
            return None;
        }
    };
    let handle = app.clone();
    let label = window.label().to_string();
    window.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            let state = handle.state::<AppState>();
            let fresh = cfg!(target_os = "windows") && state.popover_opened.lock().ok().and_then(|t| *t).is_some_and(|t| t.elapsed() < Duration::from_millis(600));
            if fresh {
                // Windows took focus back as the card opened: take it again instead of closing.
                let h = handle.clone();
                let label = label.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(120));
                    if let Some(w) = h.get_webview_window(&label) {
                        let _ = w.set_focus();
                    }
                });
                return;
            }
            if let Some(w) = handle.get_webview_window(&label) {
                if !w.is_visible().unwrap_or(false) {
                    return;
                }
                if let Ok(mut t) = handle.state::<AppState>().last_blur_close.lock() {
                    *t = Some(Instant::now());
                }
                hide_popover_window(&w);
            }
        }
    });
    Some(window)
}

pub fn run() {
    let db_path = store::default_path();
    store::migrate_from_uptime(&db_path);
    // Panics are noted on this computer; they are sent only if crash reports are on.
    crate::telemetry::install_panic_hook(db_path.clone());
    let status: SharedStatus = Arc::new(Mutex::new(Status::default()));

    let app = tauri::Builder::default()
        // Launching MyDay again opens the popover, or Settings with `--settings`.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if args.iter().any(|a| a == "--settings") {
                show_settings(app);
            } else if args.iter().any(|a| a == "--day") {
                show_day(app, None);
            } else {
                toggle_popover(app);
            }
        }))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_positioner::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState {
            status: status.clone(),
            capture: Mutex::new(None),
            db_path: db_path.clone(),
            last_blur_close: Mutex::new(None),
            popover_opened: Mutex::new(None),
            submenu_right: Mutex::new(true),
        })
        .manage(Db { path: db_path.clone(), sync: Mutex::new(None) })
        .invoke_handler(tauri::generate_handler![
            crate::share::share_story,
            get_status,
            summary,
            set_label,
            delete_time,
            delete_windows,
            list_rules,
            set_client_look,
            fill_slack_logos,
            set_default_client,
            list_play,
            add_play,
            remove_play,
            add_rule,
            remove_rule,
            move_rule,
            place_rule,
            excluded_apps,
            set_excluded,
            request_accessibility,
            open_privacy_settings,
            reveal_database,
            autostart_enabled,
            set_autostart,
            update_state,
            open_settings,
            submenu_side,
            app_icon,
            check_for_updates,
            install_update,
            reset_sync_key,
            quit,
            commands::day,
            commands::client_log,
            commands::list_projects,
            commands::project_op,
            commands::discover_projects,
            commands::apply_projects,
            commands::app_icons,
            commands::breakdown,
            commands::rules_view,
            commands::remote_op,
            commands::rename_card,
            commands::sync_version,
            commands::site_icons,
            commands::week,
            commands::block_detail,
            commands::panel_events,
            commands::fix_block,
            commands::add_block,
            commands::remove_override,
            commands::quick_check,
            commands::quick_check_answer,
            commands::quick_check_skip,
            commands::quick_check_link,
            commands::quick_check_repo,
            commands::quick_check_account,
            crate::contribute::contribute_deck,
            crate::contribute::contribute_answer,
            crate::contribute::contribute_export,
            crate::contribute::export_data,
            setup_state,
            commands::set_setting,
            commands::get_setting,
            request_permission,
            commands::list_categories,
            commands::add_category,
            commands::remove_category,
            commands::list_category_rules,
            commands::list_class_defaults,
            commands::link_qr,
            restart_app,
            commands::set_class_default,
            commands::add_category_rule,
            commands::remove_category_rule,
            mcp_config,
            choose_folder,
            open_breakdown,
            commands::sync_status,
            commands::sync_now,
            commands::pairing,
            commands::restore_phrase,
            storage,
            flush_screenshots,
            purge_private_screenshots,
            screenshot_data,
            open_day,
            open_day_view,
            claude_status,
            claude_apps,
            claude_connect,
            claude_code_command,
            mcp_undo,
            commands::phone_freshness,
            commands::ask_phone_resend,
            open_contribute,
            whats_new,
            whats_new_seen,
            permission_check,
            permission_snooze,
            open_whats_new,
            close_whats_new,
            close_popover,
            screenshots,
            phone_data,
            settle_now,
            phone_fetch,
            crate::backfill::backfill_status,
            crate::backfill::backfill_rerun,
            tv_status,
            tv_refresh,
            tv_scan,
            tv_add,
            tv_remove,
            tv_prompt,
            tv_prompt_answer,
            screenshot_thumb,
            delete_screenshot,
            finish_onboarding,
            open_welcome,
            open_link,
            telemetry_preview,
            telemetry_js_error,
            telemetry_bump
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            {
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                capture::macos::disable_app_nap();
            }

            // Opt-in telemetry: leftover crash reports and the daily summary (both off by default).
            crate::telemetry::start(db_path.clone());
            // Freezes count as crashes: a stuck main thread is reported (when crash reports are on).
            crate::telemetry::watch_main_thread(app.handle().clone(), db_path.clone());

            // Slack workspace icons as logos for clients that have none.
            let logos_db = db_path.clone();
            std::thread::spawn(move || {
                if let Ok(conn) = store::open(&logos_db) {
                    let _ = rules::fill_slack_logos(&conn);
                }
            });

            // Start at login from the first run on; the popover has a switch to turn it off. While it
            // is on, re-register on every launch so the login item follows the app if it moves (for
            // example from a build folder to /Applications). Debug builds never register themselves.
            if !cfg!(debug_assertions) {
                let first_run_marker = db_path.with_file_name(".autostart-set");
                let launcher = app.autolaunch();
                if !first_run_marker.exists() || launcher.is_enabled().unwrap_or(false) {
                    if let Some(home) = std::env::var_os("HOME") {
                        let _ = std::fs::create_dir_all(std::path::Path::new(&home).join("Library/LaunchAgents"));
                    }
                    let _ = launcher.disable();
                    match launcher.enable() {
                        Ok(()) => {
                            let _ = std::fs::create_dir_all(db_path.parent().unwrap());
                            let _ = std::fs::write(&first_run_marker, b"1");
                        }
                        Err(e) => log::error!("could not register the login item: {e}"),
                    }
                }
            }

            let quit_item = MenuItem::with_id(app, "quit", "Quit MyDay", true, Some("CmdOrCtrl+Q"))?;
            let open_item = MenuItem::with_id(app, "open", "Open MyDay", true, None::<&str>)?;
            let day_item = MenuItem::with_id(app, "day", "Day window", true, Some("CmdOrCtrl+D"))?;
            let settings_item = MenuItem::with_id(app, "settings", "Settings…", true, Some("CmdOrCtrl+,"))?;
            let menu = Menu::with_items(app, &[&open_item, &day_item, &settings_item, &PredefinedMenuItem::separator(app)?, &quit_item])?;

            TrayIconBuilder::with_id("myday")
                .icon(tauri::include_image!("icons/tray.png"))
                .icon_as_template(true)
                .tooltip("MyDay")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "quit" => app.exit(0),
                    "open" => toggle_popover(app),
                    "settings" => show_settings(app),
                    "day" => show_day(app, None),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    tauri_plugin_positioner::on_tray_event(tray.app_handle(), &event);
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        toggle_popover(tray.app_handle());
                    }
                })
                .build(app)?;

            // iPhone app time from the Mac's synced Biome stream (needs Full Disk Access), every 2 min.
            // Mac only: Windows has no Biome stream and no Safari.
            let biome_db = db_path.clone();
            if cfg!(target_os = "macos") {
            std::thread::Builder::new()
                .name("myday-biome".into())
                .spawn(move || loop {
                    let readable = biome::readable();
                    let phones = biome::iphones();
                    let result = if readable {
                        store::open(&biome_db).map_err(|e| e.to_string()).and_then(|c| biome::import(&c).map_err(|e| e.to_string()))
                    } else {
                        Err("cannot read the Biome folder (Full Disk Access)".into())
                    };
                    // What happened, for Sources and for checking (biome-status.json next to the database).
                    let status = serde_json::json!({"at": capture::now_ms(), "readable": readable, "iphones": phones, "added": result.as_ref().ok(), "error": result.as_ref().err(), "latest": biome::latest()});
                    let _ = std::fs::write(biome_db.with_file_name("biome-status.json"), status.to_string());
                    // Safari windows checked against Safari's history: a page it never kept was private.
                    if let Ok(c) = store::open(&biome_db) {
                        let n = capture::private::check_safari(&c, capture::now_ms());
                        if n > 0 {
                            log::info!("{n} Safari window(s) were private: kept as time only");
                        }
                    }
                    std::thread::sleep(Duration::from_secs(120));
                })
                .ok();
            }

            // History backfill: about 28 days before install, once Full Disk Access is granted.
            crate::backfill::start(db_path.clone(), app.handle().clone());

            // Android TV app time, only for TVs you added (Settings › Devices): each is read every
            // few hours (sooner after the Mac wakes, since the clock jumped). The TV keeps days of
            // history, so a closed laptop only delays the read. With no TV added this loop does
            // nothing: MyDay never searches the network on a timer.
            let tv_db = db_path.clone();
            std::thread::Builder::new()
                .name("myday-tv".into())
                .spawn(move || {
                    let mut last = std::time::SystemTime::now();
                    let mut ticks = 0u32;
                    loop {
                        let woke = last.elapsed().map(|d| d > Duration::from_secs(5 * 60)).unwrap_or(false);
                        if ticks % 10 == 0 || woke {
                            if tv::any_known(&tv_db) {
                                tv::tick(&tv_db, false);
                            }
                            ticks = 0;
                        }
                        ticks += 1;
                        last = std::time::SystemTime::now();
                        std::thread::sleep(Duration::from_secs(60));
                    }
                })
                .ok();

            // The menu bar icon (the Dome), redrawn every two minutes (and at once after a style change).
            let tray_app = app.handle().clone();
            let tray_db = db_path.clone();
            std::thread::Builder::new()
                .name("myday-menubar".into())
                .spawn(move || loop {
                    // Some(menu bar is dark) while What's new or a missing permission has a dot to show.
                    let mut dot: Option<bool> = None;
                    if let Ok(c) = store::open(&tray_db) {
                        let now = capture::now_ms();
                        // Windows has no template icons; a black Dome would vanish on the dark taskbar.
                        let color = cfg!(windows) || myday::setting(&c, "menubar_style").as_deref() == Some("color");
                        dot = (myday::whats_new_pending(&c) || permissions_nag(&c)).then(|| menubar_is_dark(&tray_app));
                        if let Ok(v) = myday::build_day(&c, &myday::today(), now) {
                            let h = menubar::hours(&v.day.ribbon, v.day.start, now);
                            let current = ((now - v.day.start) / 3_600_000).clamp(0, 23) as usize;
                            if let Some((px, w, hgt)) = menubar::render(&menubar::svg_with_dot(&h, current, color, dot)) {
                                if let Some(tray) = tray_app.tray_by_id("myday") {
                                    // With the dot the icon has two colours, so it cannot be a template.
                                    let _ = tray.set_icon_with_as_template(Some(tauri::image::Image::new_owned(px, w, hgt)), !color && dot.is_none());
                                }
                            }
                        }
                    }
                    for i in 0..120 {
                        if MENUBAR_NUDGE.swap(false, std::sync::atomic::Ordering::SeqCst) {
                            break;
                        }
                        // The dot's Dome is drawn in the menu bar's colour: redraw soon after it changes.
                        if i % 5 == 4 && dot.is_some_and(|d| d != menubar_is_dark(&tray_app)) {
                            break;
                        }
                        std::thread::sleep(Duration::from_secs(1));
                    }
                })
                .ok();

            app.manage(updates::Updates::new(app.package_info().version.to_string()));
            // Official builds keep themselves up to date; dev builds and copies built from source
            // never replace themselves.
            if updates::official() {
                updates::start(app.handle().clone());
            }

            let capture = Capture::start(db_path.clone(), status.clone());
            *app.state::<AppState>().capture.lock().unwrap() = Some(capture);
            // The on-device model (Qwen) is gone: drop MyDay's own copy of it (or its link to the
            // benchmark's copy, which stays). Only this one file, in MyDay's own folder.
            let _ = std::fs::remove_file(db_path.with_file_name("models").join("Qwen3.5-2B-Q4_K_M.gguf"));
            screens::start(db_path.clone(), status.clone());
            #[cfg(windows)]
            capture::windows::start_calls(db_path.clone());
            *app.state::<Db>().sync.lock().unwrap() = Some(sync::start(db_path.clone()));
            // Stepping away (screen locked, or 45 s idle, before the Mac sleeps) shares today at
            // once, so the phone has your last few minutes instead of a copy up to 5 minutes old.
            {
                let status = status.clone();
                std::thread::Builder::new()
                    .name("myday-away".into())
                    .spawn(move || {
                        let mut away = false;
                        loop {
                            std::thread::sleep(std::time::Duration::from_secs(5));
                            let now_away = status.lock().map(|s| s.locked || s.idle_secs >= 45.0).unwrap_or(false);
                            if now_away && !away {
                                sync::share_now();
                            }
                            away = now_away;
                        }
                    })
                    .ok();
            }

            // First run: the welcome window; later runs open quietly into the menu bar.
            let onboarded = store::open(&db_path).ok().and_then(|c| myday::setting(&c, "onboarded")).as_deref() == Some("1");
            if !onboarded {
                show_welcome(app.handle());
            }
            // The popover is built now, hidden, so the first click shows it at once.
            build_popover(app.handle());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building MyDay");

    app.run(|app, event| match event {
        // Closing the popover closes the last window; the app keeps running in the menu bar.
        RunEvent::ExitRequested { api, code: None, .. } => api.prevent_exit(),
        RunEvent::Exit => stop_capture(app),
        _ => {}
    });
}

/// The Mac's see-through title bar (content runs under the traffic lights). Other systems keep
/// their normal title bar.
trait MacTitleBar {
    fn mac_title_bar(self) -> Self;
}

impl<'a, R: tauri::Runtime, M: tauri::Manager<R>> MacTitleBar for WebviewWindowBuilder<'a, R, M> {
    #[cfg(target_os = "macos")]
    fn mac_title_bar(self) -> Self {
        self.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true)
    }

    #[cfg(not(target_os = "macos"))]
    fn mac_title_bar(self) -> Self {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_kinds_by_label() {
        assert!(is_kind("popover", POPOVER));
        assert!(is_kind("popover-12", POPOVER));
        assert!(!is_kind("popover-", POPOVER));
        assert!(!is_kind("popover-x", POPOVER));
        assert!(is_kind("whats-new-3", WHATS_NEW));
        assert!(!is_kind("day-3", WHATS_NEW));
        assert!(!is_kind("daytime", DAY));
        let (a, b) = (fresh_label(DAY), fresh_label(DAY));
        assert!(a != b && is_kind(&a, DAY) && is_kind(&b, DAY));
    }
}
