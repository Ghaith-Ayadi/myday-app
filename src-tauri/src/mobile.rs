//! The iPhone app: a companion that works alone but is best with the Mac (Q75). It ships no
//! model: it reads Apple Health and visits, sends them to the Mac as encrypted change files, and
//! shows the days the Mac labeled. Screen Time per category needs Apple's Family Controls
//! entitlement and is skipped until that exists.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use myday_core::Event;
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_phone::PhoneExt;

use crate::commands::{self, Db};
use crate::{capture, myday, store, sync};

#[derive(Debug, Default, Serialize)]
pub struct PhoneState {
    paired: bool,
    mac_name: Option<String>,
    fingerprint: Option<String>,
    health: String,
    location: String,
    screen_time: String,
    icloud_folder: Option<String>,
    last_sync: Option<i64>,
    peers: Vec<String>,
    /// Why the last round reached no Mac, if it did not.
    unreachable: Option<String>,
    device_id: String,
}

fn db(app: &AppHandle) -> Result<rusqlite::Connection, String> {
    store::open(&app.state::<Db>().path).map_err(|e| e.to_string())
}

#[tauri::command]
async fn phone_state(app: AppHandle) -> Result<PhoneState, String> {
    let c = db(&app)?;
    let p = app.phone().permissions().unwrap_or_default();
    let st = app.state::<Db>().sync.lock().ok().and_then(|s| s.as_ref().and_then(|s| s.status.lock().ok().map(|x| x.clone()))).unwrap_or_default();
    Ok(PhoneState {
        paired: myday::setting(&c, "paired").as_deref() == Some("1"),
        mac_name: myday::setting(&c, "paired_mac"),
        fingerprint: Some(st.fingerprint.clone()),
        health: if p.health.is_empty() { "unknown".into() } else { p.health },
        location: if p.location.is_empty() { "unknown".into() } else { p.location },
        screen_time: "unavailable".into(),
        icloud_folder: myday::setting(&c, "sync_folder"),
        last_sync: st.last_sync,
        peers: st.peers,
        unreachable: st.unreachable,
        device_id: myday::device_id(&c),
    })
}

/// The exact telemetry payloads, for "See exactly what's sent" in Setup.
#[tauri::command]
async fn telemetry_preview(app: AppHandle) -> Result<serde_json::Value, String> {
    Ok(crate::telemetry::preview(&db(&app)?))
}

/// A web view error, sent as a crash report when those are on (scrubbed, file name and line only).
#[tauri::command]
async fn telemetry_js_error(app: AppHandle, message: String, source: Option<String>, line: Option<u32>) {
    if let Ok(c) = db(&app) {
        crate::telemetry::record_js_error(&c, &app.state::<Db>().path, &message, source.as_deref(), line);
    }
}

/// A breadcrumb from the web view (a screen or a step), kept on the phone for a later crash report.
#[tauri::command]
async fn telemetry_crumb(app: AppHandle, text: String) {
    crate::telemetry::crumb(&app.state::<Db>().path, &text);
}

/// Usage counters from the web view (time in MyDay, screens opened), kept only while usage
/// numbers are on.
#[tauri::command]
async fn telemetry_bump(app: AppHandle, key: String, n: i64) {
    if crate::telemetry::ui_key_ok(&key) && (0..=3600).contains(&n) {
        if let Ok(c) = db(&app) {
            crate::telemetry::bump(&c, &key, n);
        }
    }
}

#[tauri::command]
async fn request_health(app: AppHandle) -> Result<String, String> {
    let r = app.phone().request_health().map_err(|e| e.to_string())?;
    refresh(&app, "setup");
    Ok(r)
}

/// A watch, ring or band that shares with Apple Health, by brand.
#[derive(Debug, Serialize)]
pub struct Wearable {
    brand: String,
    /// Its guide's slug on trymyday.com/guides/, if it has one.
    guide: Option<String>,
    /// sleep | steps | workout
    kinds: Vec<String>,
    /// Its newest sample (Unix ms).
    last: i64,
}

/// The wearables seen writing to Apple Health in the last 30 days. None found while Health is on
/// likely means the watch or ring is not shared with Health, so the app points to the guides.
#[tauri::command]
async fn health_devices(app: AppHandle) -> Result<Vec<Wearable>, String> {
    let sources = app.phone().health_sources().map_err(|e| e.to_string())?;
    let mut out: Vec<Wearable> = Vec::new();
    for s in sources {
        let Some(b) = myday_core::wearables::brand(&s.bundle, &s.name, s.product.as_deref()) else { continue };
        match out.iter_mut().find(|w| w.brand == b.name) {
            Some(w) => {
                w.last = w.last.max(s.last);
                for k in s.kinds {
                    if !w.kinds.contains(&k) {
                        w.kinds.push(k);
                    }
                }
            }
            None => out.push(Wearable { brand: b.name.into(), guide: b.guide.map(Into::into), kinds: s.kinds, last: s.last }),
        }
    }
    out.sort_by(|a, b| b.last.cmp(&a.last));
    Ok(out)
}

/// The setting that holds "Don't show again" for the late-sleep notice ("off").
const LATE_SLEEP_NOTICE: &str = "late_sleep_notice";

/// Whether to say, quietly, that last night's sleep has not reached Apple Health: a wearable's
/// app usually sends it, it is late morning, and no night is in. With the likely cause
/// (`wearables::late_sleep`). Nothing once you said "Don't show again".
#[tauri::command]
async fn late_sleep(app: AppHandle) -> Result<Option<myday_core::wearables::LateSleep>, String> {
    let c = db(&app)?;
    if myday::setting(&c, LATE_SLEEP_NOTICE).as_deref() == Some("off") {
        return Ok(None);
    }
    let sources = app.phone().health_sources().map_err(|e| e.to_string())?;
    let p = app.phone().permissions().unwrap_or_default();
    let (midnight, _) = myday::day_bounds(&myday::today())?;
    let list: Vec<myday_core::wearables::SleepSource> = sources.iter().map(|s| myday_core::wearables::SleepSource { bundle: &s.bundle, name: &s.name, product: s.product.as_deref(), sleep_last: s.sleep_last }).collect();
    Ok(myday_core::wearables::late_sleep(&list, midnight, capture::now_ms(), &p.background_refresh, p.low_power))
}

#[tauri::command]
async fn request_location(app: AppHandle) -> Result<String, String> {
    app.phone().request_location().map_err(|e| e.to_string())
}

#[tauri::command]
async fn scan_pairing(app: AppHandle) -> Result<Option<String>, String> {
    app.phone().scan_qr().map_err(|e| e.to_string())
}

/// Opens trymyday.com (or any https link) in Safari, or MyDay's page in the Settings app for
/// "app-settings:" (for a permission that was turned off).
#[tauri::command]
async fn open_link(app: AppHandle, url: String) -> Result<bool, String> {
    app.phone().open_url(&url).map_err(|e| e.to_string())
}

/// Shares a story image: Instagram Stories when `mode` is "instagram" and there is a Meta App ID,
/// else the share sheet. The link goes on the clipboard.
#[tauri::command]
#[allow(unused_variables)]
async fn share_story(
    app: AppHandle,
    png: String,
    name: String,
    mode: String,
    link: Option<String>,
    instagram_app_id: Option<String>,
    anchor: Option<serde_json::Value>,
) -> Result<String, String> {
    app.phone()
        .share_image(&png, &name, link.as_deref(), mode == "instagram", instagram_app_id.as_deref().filter(|s| !s.is_empty()))
        .map_err(|e| e.to_string())
}

/// Joins the Mac's sync group from its QR code.
#[tauri::command]
async fn pair(app: AppHandle, payload: String) -> Result<String, String> {
    let (key, label) = myday_core::sync::SyncKey::from_qr(&payload).map_err(|e| e.to_string())?;
    let (mac, addrs) = label.split_once('|').map(|(n, a)| (n.to_string(), a.to_string())).unwrap_or((label.clone(), String::new()));
    let path = app.state::<Db>().path.clone();
    let changed = sync::key(&path) != key;
    sync::save_key(&path, &key).map_err(|e| format!("The key could not be saved: {e}"))?;
    let c = db(&app)?;
    if changed {
        // What this phone already wrote is sealed with its old key: queue it again under the new one.
        sync::requeue(&c, &path);
    }
    myday::set_setting(&c, "paired", "1").map_err(|e| e.to_string())?;
    myday::set_setting(&c, "paired_mac", &mac).map_err(|e| e.to_string())?;
    if !addrs.is_empty() {
        myday::set_setting(&c, "mac_addrs", &addrs).map_err(|e| e.to_string())?;
        myday::set_setting(&c, "mac_addrs_at", &capture::now_ms().to_string()).map_err(|e| e.to_string())?;
    }
    announce(&c);
    restart_sync(&app);
    Ok(key.fingerprint())
}

#[tauri::command]
async fn pair_phrase(app: AppHandle, phrase: String) -> Result<String, String> {
    let path = app.state::<Db>().path.clone();
    let fp = sync::restore(&path, &phrase)?;
    let c = db(&app)?;
    myday::set_setting(&c, "paired", "1").map_err(|e| e.to_string())?;
    announce(&c);
    restart_sync(&app);
    Ok(fp)
}

#[tauri::command]
async fn pick_icloud_folder(app: AppHandle) -> Result<Option<String>, String> {
    let picked = app.phone().pick_folder().map_err(|e| e.to_string())?;
    if let Some(p) = &picked {
        myday::set_setting(&db(&app)?, "sync_folder", p).map_err(|e| e.to_string())?;
    }
    Ok(picked)
}

/// Pulls Health and visits now, then syncs (pull to refresh, Q71).
#[tauri::command]
async fn refresh_phone(app: AppHandle) {
    let _ = tauri::async_runtime::spawn_blocking(move || refresh(&app, "pull")).await;
}

/// Tells the Mac about this phone once.
fn announce(c: &rusqlite::Connection) {
    if myday::setting(c, "announced").is_none() {
        sync::record(c, "device", None, &serde_json::json!({"name": myday::device_name(), "kind": "iphone"}));
        let _ = myday::set_setting(c, "announced", "1");
    }
}

fn restart_sync(app: &AppHandle) {
    let path = app.state::<Db>().path.clone();
    *app.state::<Db>().sync.lock().unwrap() = Some(sync::start(path));
}

fn event(device: &str, kind: &str, id: &str, start: i64, end: i64, value: Option<f64>, label: Option<String>, source: Option<String>) -> Event {
    Event {
        id: format!("{device}:{id}"),
        device_id: device.to_string(),
        kind: kind.to_string(),
        start,
        end,
        utc_offset_min: myday::local_offset_min(start),
        zone: myday::zone_name(),
        value,
        label,
        source,
        estimated: false,
    }
}

/// Within about 150 m (coordinates are rounded to 0.001 degrees on the phone).
fn near(a: (f64, f64), b: (f64, f64)) -> bool {
    let dlat = (a.0 - b.0) * 111_000.0;
    let dlon = (a.1 - b.1) * 111_000.0 * a.0.to_radians().cos();
    dlat * dlat + dlon * dlon < 150.0 * 150.0
}

/// Home: where most nights were spent (the hours from midnight to 6 AM), once at least two such
/// hours are seen. None until then, and those visits go by letters like the rest.
fn home_spot(visits: &[tauri_plugin_phone::Visit]) -> Option<(f64, f64)> {
    let now = capture::now_ms();
    let mut spots: Vec<((f64, f64), i64)> = Vec::new();
    for v in visits {
        let end = if v.departed == 0 { now } else { v.departed };
        let mut night = 0;
        // Each local midnight the visit touches, plus the six hours after it.
        let offset = myday::local_offset_min(v.arrived) as i64 * 60_000;
        let day = 24 * 3600 * 1000;
        let mut midnight = (v.arrived + offset).div_euclid(day) * day - offset;
        while midnight < end {
            night += (end.min(midnight + 6 * 3600 * 1000) - v.arrived.max(midnight)).max(0);
            midnight += day;
        }
        if night == 0 {
            continue;
        }
        match spots.iter_mut().find(|(p, _)| near(*p, (v.lat, v.lon))) {
            Some(s) => s.1 += night,
            None => spots.push(((v.lat, v.lon), night)),
        }
    }
    spots.into_iter().max_by_key(|s| s.1).filter(|s| s.1 >= 2 * 3600 * 1000).map(|s| s.0)
}

/// Reads new Health samples and visits into events, records them for the Mac, and asks for a sync
/// round. Returns a handle to wait for that round on. `why` is what asked for the read (the wake's
/// reason, "pull" for pull to refresh), kept with the read in the sync log.
fn refresh(app: &AppHandle, why: &str) -> Option<sync::Rounds> {
    let c = db(app).ok()?;
    // A native crash (Swift, WebKit, an abort) leaves no report of ours: iOS hands its own over on
    // a later launch (MetricKit). Saved with the app's crash reports, sent if crash reports are on.
    if let Ok(reports) = app.phone().take_crashes() {
        if !reports.is_empty() {
            let path = app.state::<Db>().path.clone();
            std::thread::spawn(move || {
                if let Ok(c) = store::open(&path) {
                    crate::telemetry::save_native_crashes(&c, &path, &reports);
                }
            });
        }
    }
    // Paused: Health and places are not read (what they hold about the paused span is cut out
    // when it is read later).
    if myday::paused_now(&c, capture::now_ms()) {
        return None;
    }
    let device = myday::device_id(&c);
    let now = capture::now_ms();
    // Steps are read by date, from an hour before the last read (36 h more on the phone's side).
    // Rescan the past week once: earlier builds dropped In Bed sleep, so those nights never came.
    let rescan = myday::setting(&c, "health_rescan").as_deref() != Some("2");
    let since: i64 = myday::setting(&c, "health_since")
        .and_then(|s| s.parse().ok())
        .filter(|_| !rescan)
        .unwrap_or(now - 7 * 24 * 3600 * 1000);
    // Sleep, workouts and mindful minutes go by Health's anchors, kept here and moved only once
    // what they cover is saved: a read cut short reads the same samples again.
    let anchors: std::collections::HashMap<String, String> = HEALTH_TYPES
        .iter()
        .filter_map(|t| myday::setting(&c, &format!("health_anchor_{t}")).map(|a| (t.to_string(), a)))
        .collect();
    let mut fresh = Vec::new();
    let read = app.phone().health_read(since, &anchors);
    if let Ok(r) = &read {
        for s in &r.samples {
            let kind = match s.kind.as_str() {
                "sleep" => "health.sleep",
                "workout" => "health.workout",
                "steps" => "health.steps",
                "mindful" => "health.mindful",
                _ => continue,
            };
            fresh.push(event(&device, kind, &s.id, s.start, s.end, s.value, s.label.clone(), s.source.clone()));
        }
    }
    // The phone's own motion (walking, a drive) and MyDay on screen: you were up, and the phone
    // knows it before Health or the Mac hear of it (Dec 9: the Mac slept to 11:27 and called the
    // night over then, though the phone was in use from 08:19). Read for the past two days at
    // first, then from an hour before the last read; a stretch keeps its id as it grows.
    let motion_since: i64 = myday::setting(&c, "motion_since").and_then(|s| s.parse().ok()).unwrap_or(now - 48 * 3600 * 1000);
    let motion = app.phone().motion_since(motion_since);
    if let Ok(m) = &motion {
        for s in m.stretches.iter().filter(|s| s.end > s.start) {
            fresh.push(event(&device, "motion.active", &format!("motion-{}", s.start), s.start, s.end, None, Some(s.kind.clone()), Some("iPhone".into())));
        }
        if m.active {
            // One stretch per sitting: a read within three minutes of the last one on screen
            // extends it (each turn on screen is two minutes apart).
            let open: Option<(i64, i64)> = myday::setting(&c, "open_run").and_then(|v| v.split_once(':').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))));
            let start = open.filter(|(_, end)| now - end < 3 * 60 * 1000).map(|(s, _)| s).unwrap_or(now);
            fresh.push(event(&device, "phone.open", &format!("open-{start}"), start, now.max(start + 60 * 1000), None, Some("MyDay".into()), Some("MyDay".into())));
            let _ = myday::set_setting(&c, "open_run", &format!("{start}:{now}"));
        }
    }
    // Visits are named from all the phone keeps (Home needs the nights, letters the first visit),
    // then the recent ones sent. Names never come from a lookup: "Home", else "Place A", "Place B".
    if let Ok(all) = app.phone().visits_since(0) {
        let home = home_spot(&all);
        let names = myday::place_names(&all.iter().map(|v| (v.lat, v.lon, v.arrived)).collect::<Vec<_>>(), home);
        for (v, name) in all.iter().zip(names).filter(|(v, _)| v.departed == 0 || v.departed >= since) {
            // Still there: counted up to now. Same id, so the Mac updates it as it grows.
            let end = if v.departed == 0 { now } else { v.departed };
            fresh.push(event(&device, "place.visit", &v.id, v.arrived, end, None, Some(format!("{}|other", name.replace('|', " "))), None));
        }
    }
    let mut saved = true;
    let mut new_kinds: Vec<String> = Vec::new();
    for e in fresh {
        match myday::insert_event(&c, &e) {
            Ok(true) => {
                sync::record(&c, "event", None, &serde_json::to_value(&e).unwrap_or_default());
                new_kinds.push(e.kind.clone());
            }
            Ok(false) => {}
            Err(err) => {
                log::warn!("event not saved: {err}");
                saved = false;
            }
        }
    }
    match &read {
        // Only once every sample is saved do the anchors and the steps' start move on.
        Ok(r) if saved => {
            for (t, a) in &r.anchors {
                let _ = myday::set_setting(&c, &format!("health_anchor_{t}"), a);
            }
            for t in &r.reset {
                let _ = c.execute("DELETE FROM settings WHERE key = ?1", [format!("health_anchor_{t}")]);
            }
            // A read the lock refused read nothing: the steps' start and the one-time rescan
            // wait for a read that Health let through.
            if !r.locked {
                let _ = myday::set_setting(&c, "health_since", &(now - 3600 * 1000).to_string());
                let _ = myday::set_setting(&c, "health_rescan", "2");
            }
        }
        Ok(_) => {}
        Err(e) => log::warn!("health read failed: {e}"),
    }
    // Up to when the phone's own motion and Health are in, for the sleep estimate: this read, if
    // it saved what it got and the lock let Health through or motion answered.
    let health_ok = matches!(&read, Ok(r) if !r.locked);
    let motion_ok = matches!(&motion, Ok(m) if m.status == "granted");
    if saved && (health_ok || motion_ok) {
        let _ = myday::set_setting(&c, "own_read_at", &now.to_string());
    }
    if saved && motion_ok {
        let _ = myday::set_setting(&c, "motion_since", &(now - 3600 * 1000).to_string());
    }
    // Every read goes in the sync log: what asked for it, whether the lock refused it, and what
    // was new. A night Health held while the phone was locked shows there, with the read that
    // got it in the end.
    let failed = read.as_ref().err().map(|e| e.to_string());
    let locked = read.as_ref().map(|r| r.locked).unwrap_or(false);
    sync::log(&c, &device, now, "health", &sync::health_detail(why, locked, failed.as_deref(), &new_kinds));
    let state = app.state::<Db>();
    // Look for the Mac first (a few seconds), without holding the sync lock.
    let group = sync::key(&state.path).group_id();
    let scan = app.phone().find_macs(&group);
    let found = scan.as_ref().map(|f| sync::parse_peers(&f.value)).unwrap_or_default();
    // Found: that address is the one to keep, also for the next launch (the pairing code's goes
    // stale when the Mac gets a new one). Not found: the last known stays, and why is kept for
    // the "Can't reach the Mac" message.
    if !found.is_empty() {
        let keep = sync::peers_setting(&found);
        if myday::setting(&c, "mac_addrs").as_deref() != Some(keep.as_str()) {
            let _ = myday::set_setting(&c, "mac_addrs", &keep);
            let _ = myday::set_setting(&c, "mac_addrs_at", &capture::now_ms().to_string());
        }
    }
    let browse_error = match &scan {
        Ok(f) if found.is_empty() => f.error.clone(),
        Ok(_) => None,
        Err(e) => Some(format!("MyDay could not look for your Mac on this Wi-Fi ({e}).")),
    };
    let guard = state.sync.lock();
    let Ok(Some(s)) = guard.as_deref() else { return None };
    if let Ok(mut b) = s.browse_error.lock() {
        *b = browse_error;
    }
    if !found.is_empty() {
        *s.peers.lock().unwrap() = found;
    }
    s.nudge.store(true, Ordering::SeqCst);
    Some(s.rounds())
}

/// The web view's process ended in the background and a reload is waiting for the foreground.
static WEB_RELOAD_PENDING: AtomicBool = AtomicBool::new(false);

/// Reloads the page once the app is no longer in the background. WebKit may report the end only as
/// the app comes back (after `willEnterForeground`), so this asks UIKit every half second rather
/// than waiting for one notification. The thread is frozen with the app while it is suspended.
fn reload_when_foreground(webview: tauri::Webview) {
    if WEB_RELOAD_PENDING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(500));
        let (tx, rx) = std::sync::mpsc::channel();
        if webview.run_on_main_thread(move || { let _ = tx.send(app_in_background()); }).is_err() {
            WEB_RELOAD_PENDING.store(false, Ordering::SeqCst);
            return;
        }
        if rx.recv().unwrap_or(true) {
            continue;
        }
        WEB_RELOAD_PENDING.store(false, Ordering::SeqCst);
        let w = webview.clone();
        let _ = webview.run_on_main_thread(move || {
            if let Err(e) = w.reload() {
                log::warn!("reload on return failed: {e}");
            }
        });
        return;
    });
}

/// Whether iOS has the app in the background (`UIApplicationStateBackground`). Called from WebKit's
/// navigation delegate, so on the main thread, where UIApplication may be asked.
#[cfg(target_os = "ios")]
fn app_in_background() -> bool {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    unsafe {
        let app: *mut AnyObject = msg_send![class!(UIApplication), sharedApplication];
        if app.is_null() {
            return false;
        }
        let state: isize = msg_send![app, applicationState];
        state == 2
    }
}

#[cfg(not(target_os = "ios"))]
fn app_in_background() -> bool {
    false
}

/// The Health types read by anchor.
const HEALTH_TYPES: [&str; 3] = ["sleep", "workout", "mindful"];

pub fn run() {
    let db_path = store::default_path();
    crate::telemetry::install_panic_hook(db_path.clone());
    crate::telemetry::rotate_crumbs(&db_path);
    let ended_path = db_path.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_phone::init())
        // WebKit ends the page's process with no crash report and the screen stays black until the
        // page is loaded again. Almost always this is iOS reclaiming a suspended app's web process
        // (Dec 10-11: 17 ends on one iPhone, every one after the app sat in the background,
        // none while on screen). In the background, reloading only starts a new web process that
        // iOS ends again before it draws, so the reload waits for the app to be back on screen.
        // Only an end with the app on screen is a failure worth a report.
        .on_web_content_process_terminate(move |webview| {
            if app_in_background() {
                crate::telemetry::crumb(&ended_path, "web view process ended (background)");
                reload_when_foreground(webview.clone());
                return;
            }
            log::warn!("web view process ended on screen; reloading");
            crate::telemetry::record_webview_ended(&ended_path);
            if let Err(e) = webview.reload() {
                log::warn!("reload after the web view ended failed: {e}");
            }
        })
        .manage(Db { path: db_path.clone(), sync: Mutex::new(None) })
        .invoke_handler(tauri::generate_handler![
            commands::day,
            commands::client_log,
            commands::list_projects,
            commands::project_op,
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
            commands::set_setting,
            commands::get_setting,
            commands::list_categories,
            commands::add_category,
            commands::remove_category,
            commands::list_category_rules,
            commands::add_category_rule,
            commands::remove_category_rule,
            commands::sync_status,
            commands::sync_now,
            commands::pairing,
            commands::restore_phrase,
            phone_state,
            request_health,
            health_devices,
            late_sleep,
            request_location,
            scan_pairing,
            open_link,
            pair,
            pair_phrase,
            pick_icloud_folder,
            refresh_phone,
            share_story,
            telemetry_preview,
            telemetry_js_error,
            telemetry_bump,
            telemetry_crumb
        ])
        .setup(move |app| {
            // The config has no windows (the Mac makes its own); the phone needs its one view.
            tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("index.html".into())).build()?;
            if let Ok(c) = store::open(&db_path) {
                // The Keychain's id wins over the database's, so a reinstall is the same phone.
                let current = myday::device_id(&c);
                match app.phone().stable_id(&current) {
                    Ok(id) if id != current => myday::adopt_device_id(&c, &current, &id),
                    Ok(_) => {}
                    Err(e) => log::warn!("no stable device id: {e}"),
                }
                if myday::setting(&c, "paired").as_deref() == Some("1") {
                    announce(&c);
                }
            }
            *app.state::<Db>().sync.lock().unwrap() = Some(sync::start(db_path.clone()));
            // Opt-in telemetry (both off until switched on; crash reports follow the Mac's choice): crash reports, freezes and
            // the daily summary, sent through URLSession since iOS has no curl.
            let poster = app.handle().clone();
            crate::telemetry::set_poster(Box::new(move |url, body| poster.phone().post_json(url, body).map_err(|e| e.to_string())));
            crate::telemetry::start(db_path.clone());
            crate::telemetry::watch_main_thread(app.handle().clone(), db_path.clone());
            // Every two minutes while the app runs, and at once when Health writes sleep or a
            // workout, a visit ends or the app goes to or from the background: iOS stops the app
            // soon after it leaves the screen, so each wake reads, sends and only then lets go.
            // A closed app is woken by iOS's background refresh, asked for every 15 minutes
            // ("refresh"), and about hourly by Health's word on new steps ("steps"), so a phone
            // lying still or in a pocket still sends what it has through the day.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                // What woke the loop this time, and whether the app was in the background then
                // (not known for the launch itself).
                let mut wake: (String, Option<bool>) = ("launch".into(), None);
                loop {
                    let round = match refresh(&handle, &wake.0) {
                        Some(rounds) if rounds.round_now(Duration::from_secs(20)) => "done",
                        Some(_) => "not done in 20 s",
                        None => "none",
                    };
                    // Each wake goes in the sync log with how its round ended: a phone that woke
                    // in the background and never finished a round is the stall to look for.
                    if let Ok(c) = db(&handle) {
                        sync::log(&c, &myday::device_id(&c), capture::now_ms(), "wake", &serde_json::json!({"reason": wake.0, "background": wake.1, "round": round}));
                    }
                    let _ = handle.phone().background_done();
                    wake = match handle.phone().wait_wake(120) {
                        Ok(w) => (w.reason, Some(w.background)),
                        Err(_) => {
                            std::thread::sleep(Duration::from_secs(120));
                            ("timer".into(), None)
                        }
                    };
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Myday");
}
