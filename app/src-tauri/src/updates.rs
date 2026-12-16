//! Self-update. Checks the release feed a minute after launch and every hour of clock time
//! (unless the person switched checks off: then only "Check now" asks, see `checks_on`). The
//! hour counts by the wall clock, looked at every 5 minutes, so a Mac that slept through it
//! checks within minutes of waking: a sleeping thread's timer stops while the Mac sleeps, which
//! left a tester a version behind for most of a day (Dec 10). It installs a newer
//! version in the background and restarts into it once no MyDay window is in use. Updates are
//! verified against the public key in `tauri.conf.json` before anything is replaced, and the
//! database is backed up first: no backup, no update. The data folder
//! (`~/Library/Application Support/Myday`) is never touched by an update, only the app bundle.
//!
//! Only an official build updates itself (see `official`). A copy someone built from source is
//! signed by them, or not at all: replacing it with the feed's copy would swap in an app signed
//! by someone else, macOS would ask for every permission again, and it is not what they built.
//! Such a copy is updated the way it was made: pull and build again. A fork that publishes its
//! own releases puts its own key and feed in `tauri.conf.json` and builds with the same switch.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::UpdaterExt;

const FIRST_CHECK: Duration = Duration::from_secs(60);

/// "Update now" was pressed: restart into an installed update at once, even with a window open
/// (the person asked for it), instead of waiting until no MyDay window is in use.
static RESTART_NOW: AtomicBool = AtomicBool::new(false);

/// "Update now": install what the feed has (or what is already installed) and restart at once.
pub fn update_now(app: AppHandle) {
    RESTART_NOW.store(true, Ordering::SeqCst);
    // A check already installing, or an install waiting to restart, sees the flag; else this one installs.
    tauri::async_runtime::block_on(check_and_install(app, true));
}
/// Hourly, so a release reaches testers within the hour (it was 6 hours until Dec 14 2026).
const EVERY: Duration = Duration::from_secs(60 * 60);
/// How often the update thread looks at the clock to see whether `EVERY` has passed.
const TICK: Duration = Duration::from_secs(5 * 60);

/// Whether this copy belongs to the release feed: a release build made with
/// `MYDAY_OFFICIAL_BUILD=1` (`scripts/release.sh`, and `scripts/install-mac.sh` on the Mac that
/// holds the updater key). `myday --build-info` prints it.
pub fn official() -> bool {
    !cfg!(debug_assertions) && option_env!("MYDAY_OFFICIAL_BUILD") == Some("1")
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct UpdateState {
    pub version: String,
    /// "idle", "checking", "up-to-date", "available" (found, waiting for a click because automatic
    /// updates are off), "downloading", "restarting", "error", or "source" for a copy built from
    /// source, which does not update itself.
    pub phase: String,
    pub available: Option<String>,
    pub checked_at: Option<i64>,
    pub error: Option<String>,
}

pub struct Updates(pub Mutex<UpdateState>);

impl Updates {
    pub fn new(version: String) -> Self {
        Updates(Mutex::new(UpdateState { version, phase: if official() { "idle" } else { "source" }.into(), ..Default::default() }))
    }
}

fn set(app: &AppHandle, f: impl FnOnce(&mut UpdateState)) {
    if let Ok(mut s) = app.state::<Updates>().0.lock() {
        f(&mut s);
    }
}

/// Whether updates install on their own (Settings › Updates; on unless switched off). Off: MyDay
/// still checks, says a version is ready, and installs it only on "Install now".
pub fn automatic() -> bool {
    crate::store::open(&crate::store::default_path()).ok().and_then(|c| crate::myday::setting(&c, "auto_update")).as_deref() != Some("off")
}

/// Whether MyDay asks the release feed on its own (Settings › Updates › Check for updates; on
/// unless switched off). Off: no request at all until the person presses "Check now". A database
/// that can't be read keeps the default, so a broken install still gets its fix.
pub fn checks_on() -> bool {
    crate::store::open(&crate::store::default_path()).ok().and_then(|c| crate::myday::setting(&c, "update_check")).as_deref() != Some("off")
}

/// Starts the background schedule.
pub fn start(app: AppHandle) {
    std::thread::Builder::new()
        .name("myday-updates".into())
        .spawn(move || {
            std::thread::sleep(FIRST_CHECK);
            let mut last: Option<std::time::SystemTime> = None;
            loop {
                // Wall-clock time since the last check, so hours the Mac slept count too.
                let due = last.map_or(true, |t| t.elapsed().map_or(true, |e| e >= EVERY));
                // Read each time, so switching checks off (or on again) takes effect without a restart.
                if due && checks_on() {
                    last = Some(std::time::SystemTime::now());
                    tauri::async_runtime::block_on(check_and_install(app.clone(), automatic()));
                }
                std::thread::sleep(TICK);
            }
        })
        .expect("spawn update thread");
}

/// Keeps what a check found, for the daily summary when usage numbers are on: when the last check
/// ran, what it found, and the feed's version. Version numbers and counts only.
fn note_check(result: &str, feed_version: Option<&str>) {
    let Ok(conn) = crate::store::open(&crate::store::default_path()) else { return };
    let _ = crate::myday::set_setting(&conn, "update_last_check_at", &crate::capture::now_ms().to_string());
    let _ = crate::myday::set_setting(&conn, "update_last_result", result);
    if let Some(v) = feed_version {
        let _ = crate::myday::set_setting(&conn, "update_feed_version", v);
    }
    // checks: the feed was read; errors: a check or an install that failed.
    crate::telemetry::bump(&conn, if result == "error" { "updates.errors" } else { "updates.checks" }, 1);
}

/// What one check found.
enum Found {
    Nothing,
    /// A newer version, left alone because `install` was false.
    Waiting,
    Installed,
}

/// One check. With `install`, a newer version is downloaded and installed, and the app restarts
/// into it (this then does not return); without, it is only reported as available.
pub async fn check_and_install(app: AppHandle, install: bool) {
    if !official() {
        set(&app, |s| s.phase = "source".into());
        return;
    }
    let busy = app.state::<Updates>().0.lock().map(|s| matches!(s.phase.as_str(), "checking" | "downloading" | "restarting")).unwrap_or(false);
    if busy {
        return;
    }
    set(&app, |s| {
        s.phase = "checking".into();
        s.error = None;
    });
    let result = async {
        let update = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?;
        let Some(update) = update else { return Ok::<Found, String>(Found::Nothing) };
        note_check(if install { "installing" } else { "available" }, Some(&update.version));
        if !install {
            set(&app, |s| s.available = Some(update.version.clone()));
            return Ok(Found::Waiting);
        }
        // Keep a copy of the data as it was before this version, in case the new one migrates badly.
        crate::store::backup(&crate::store::default_path(), &format!("before-{}", update.version)).map_err(|e| format!("backup before updating failed, not updating: {e}"))?;
        set(&app, |s| {
            s.phase = "downloading".into();
            s.available = Some(update.version.clone());
        });
        update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
        Ok(Found::Installed)
    }
    .await;

    let now = crate::capture::now_ms();
    match result {
        Ok(Found::Nothing) => {
            note_check("up-to-date", Some(app.package_info().version.to_string().as_str()));
            set(&app, |s| {
                s.phase = "up-to-date".into();
                s.available = None;
                s.checked_at = Some(now);
            })
        }
        Ok(Found::Waiting) => set(&app, |s| {
            s.phase = "available".into();
            s.checked_at = Some(now);
        }),
        Ok(Found::Installed) => {
            set(&app, |s| {
                s.phase = "restarting".into();
                s.checked_at = Some(now);
            });
            // Never pull a window out from under someone reading it, unless they pressed Update now.
            while !RESTART_NOW.load(Ordering::SeqCst) && (crate::popover_open(&app) || app.webview_windows().values().any(|w| w.is_focused().unwrap_or(false))) {
                std::thread::sleep(Duration::from_secs(1));
            }
            crate::stop_capture(&app);
            app.restart();
        }
        Err(e) => {
            log::error!("update check failed: {e}");
            note_check("error", None);
            set(&app, |s| {
                s.phase = "error".into();
                s.error = Some(e);
                s.checked_at = Some(now);
            });
        }
    }
}
