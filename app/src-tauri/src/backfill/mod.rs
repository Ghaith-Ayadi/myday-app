//! History backfill: when MyDay is installed and given Full Disk Access, about 28 days before the
//! install are imported as estimated windows, newest day first, in the background. The windows are
//! rows of `sessions` with `estimated = 1`, so they are labeled by the same engine as tracked time.
//!
//! Sources, all read only: the Mac's own Biome App.InFocus stream (the backbone), Chrome and Safari
//! history (what page was in front, from visit times), Claude Code and git (which project), and
//! Calendar (meetings the Mac was left alone for). The iPhone's synced stream is imported by
//! `biome::import` and stays measured, not estimated.

pub mod browser;
pub mod dwell;
pub mod mac;
pub mod traces;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use tauri::Emitter;

use crate::{capture, myday};
use dwell::Visit;
use mac::Span;
use traces::{CalEvent, Traces};

const BACKFILL_DAYS: i64 = 28;
const SETTING: &str = "backfill";
const CHROME: &str = "com.google.Chrome";
const SAFARI: &str = "com.apple.Safari";
const CALENDAR: &str = "com.apple.iCal";
/// Event length cap: a "tomorrow all day" meeting that is not flagged all-day is not 14 hours.
const MAX_EVENT_MS: i64 = 8 * 3_600_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Counts {
    pub mac_focus: i64,
    pub chrome: i64,
    pub safari: i64,
    pub iphone: i64,
    pub git: i64,
    pub claude: i64,
    pub calendar: i64,
    pub windows_written: i64,
}

/// `state`: waiting_fda | pending | running | done | error. Times are Unix ms.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackfillStatus {
    pub state: String,
    pub installed_at: Option<i64>,
    pub range_start: Option<i64>,
    pub range_end: Option<i64>,
    pub days_total: i64,
    pub days_done: i64,
    pub done_dates: Vec<String>,
    pub counts: Counts,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub error: Option<String>,
}

impl Default for BackfillStatus {
    fn default() -> Self {
        BackfillStatus {
            state: "pending".into(),
            installed_at: None,
            range_start: None,
            range_end: None,
            days_total: 0,
            days_done: 0,
            done_dates: Vec::new(),
            counts: Counts::default(),
            started_at: None,
            finished_at: None,
            error: None,
        }
    }
}

pub fn load_status(conn: &Connection) -> Option<BackfillStatus> {
    myday::setting(conn, SETTING).and_then(|s| serde_json::from_str(&s).ok())
}

fn save_status(conn: &Connection, s: &BackfillStatus) -> rusqlite::Result<()> {
    myday::set_setting(conn, SETTING, &serde_json::to_string(s).unwrap_or_default())
}

/// What the run reads. Real: this Mac. Tests: Vecs per day.
pub trait Sources {
    /// Called once with the whole range, before the first day (build indexes, copy databases).
    fn prepare(&mut self, _start: i64, _end: i64) {}
    /// Foreground spans inside `[from, to)`, system surfaces already left out.
    fn mac_spans(&mut self, from: i64, to: i64) -> Vec<Span>;
    /// Visits in `[from, to)`, sorted by time.
    fn chrome_visits(&mut self, from: i64, to: i64) -> Vec<Visit>;
    fn safari_visits(&mut self, from: i64, to: i64) -> Vec<Visit>;
    fn calendar(&mut self, from: i64, to: i64) -> Vec<CalEvent>;
    fn traces(&self) -> &Traces;
}

pub struct Opts {
    /// Overrides the stored install moment (Unix ms).
    pub installed_at: Option<i64>,
    /// An explicit `(start, end)` range: skips the tracked-time check and any resume.
    pub range: Option<(i64, i64)>,
    /// Called after each day and on state changes.
    pub on_day: Option<Box<dyn Fn(&BackfillStatus) + Send + Sync>>,
    /// Pause between days, to stay light.
    pub sleep_ms: u64,
    /// Import the iPhone stream first (the thread does; tests with synthetic sources do not).
    pub import_iphone: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { installed_at: None, range: None, on_day: None, sleep_ms: 0, import_iphone: false }
    }
}

/// One window to write.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub source: &'static str,
    pub bundle: String,
    pub app: String,
    pub title: Option<String>,
    pub url: Option<String>,
    pub domain: Option<String>,
    pub project: Option<String>,
    pub account: Option<String>,
    pub remote: Option<String>,
    pub start: i64,
    pub end: i64,
}

impl Row {
    fn key(&self) -> String {
        format!("{}:{}:{}", self.source, self.bundle, self.start)
    }
}

/// Apps whose time is attached to a repo when a trace says which.
fn wants_project(bundle: &str) -> bool {
    matches!(
        bundle,
        "com.apple.Terminal"
            | "com.googlecode.iterm2"
            | "com.mitchellh.ghostty"
            | "dev.warp.Warp-Stable"
            | "com.microsoft.VSCode"
            | "com.todesktop.230313mzl4w4u92"
            | "dev.zed.Zed"
            | "com.apple.dt.Xcode"
            | "com.anthropic.claudefordesktop"
    ) || bundle.starts_with("com.jetbrains.")
}

/// MyDay itself (and the app it grew from): live capture never records its own windows.
fn is_myday(bundle: &str) -> bool {
    bundle.starts_with("com.pedanticdesign.") || bundle == "com.ghaithayadi.uptime"
}

/// Surfaces of the system that are not "using an app" on the Mac.
pub fn system_surface(bundle: &str) -> bool {
    crate::biome::ignored(bundle)
        || is_myday(bundle)
        || matches!(
            bundle,
            "com.apple.loginwindow"
                | "com.apple.ScreenSaver.Engine"
                | "com.apple.dock"
                | "com.apple.Dock"
                | "com.apple.notificationcenterui"
                | "com.apple.controlcenter"
                | "com.apple.systemuiserver"
                | "com.apple.UserNotificationCenter"
                | "com.apple.LocalAuthentication.UIAgent"
                | "com.apple.coreservices.uiagent"
                | "com.apple.accessibility.universalAccessAuthWarn"
                | "com.apple.SecurityAgent"
                | "com.apple.screencaptureui"
                | "com.apple.WindowManager"
                | "com.apple.universalaccessd"
        )
}

/// Time in `[a, b)` not covered by the sorted, non-overlapping `taken` intervals.
fn subtract(a: i64, b: i64, taken: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    let mut cursor = a;
    for &(s, e) in taken {
        if e <= cursor {
            continue;
        }
        if s >= b {
            break;
        }
        if s > cursor {
            out.push((cursor, s.min(b)));
        }
        cursor = cursor.max(e);
        if cursor >= b {
            break;
        }
    }
    if cursor < b {
        out.push((cursor, b));
    }
    out
}

/// The windows for one stretch `[from, to)` of one day.
pub fn day_rows(src: &mut dyn Sources, from: i64, to: i64, excluded: &dyn Fn(&str) -> bool, app_name: &mut dyn FnMut(&str) -> String) -> (Vec<Row>, Counts) {
    let mut counts = Counts::default();
    let raw: Vec<Span> = src.mac_spans(from, to).into_iter().filter(|s| !system_surface(&s.bundle) && !excluded(&s.bundle)).collect();
    counts.mac_focus = raw.len() as i64;
    let lead = dwell::CARRY_MS;
    let chrome = src.chrome_visits(from - lead, to);
    let safari = src.safari_visits(from - lead, to);
    // Cut idle stretches: a span keeps IDLE_GAP after its last sign of activity. Browser visits count
    // for that browser, commits for terminals, editors and Claude. Claude Code lines do not: agents
    // write them while you are away, so they only say which repo, not that you were there.
    let spans: Vec<Span> = raw
        .iter()
        .flat_map(|s| {
            let extra: Vec<i64> = if s.bundle == CHROME || s.bundle == SAFARI {
                let vs = if s.bundle == CHROME { &chrome } else { &safari };
                vs.iter().map(|v| v.at).filter(|t| *t > s.start && *t < s.end).collect()
            } else if wants_project(&s.bundle) {
                src.traces().commits(s.start, s.end)
            } else {
                Vec::new()
            };
            mac::trim_idle(s, &extra, mac::IDLE_GAP_MS)
        })
        .collect();
    counts.chrome = chrome.iter().filter(|v| v.at >= from).count() as i64;
    counts.safari = safari.iter().filter(|v| v.at >= from).count() as i64;
    let mut rows: Vec<Row> = Vec::new();
    let base = |bundle: &str, app: String, source: &'static str, start: i64, end: i64| Row {
        source,
        bundle: bundle.to_string(),
        app,
        title: None,
        url: None,
        domain: None,
        project: None,
        account: None,
        remote: None,
        start,
        end,
    };
    for span in &spans {
        let app = app_name(&span.bundle);
        if span.bundle == CHROME || span.bundle == SAFARI {
            let (visits, source) = if span.bundle == CHROME { (&chrome, "chrome") } else { (&safari, "safari") };
            for p in dwell::absorb_short(dwell::pieces(span.start, span.end, visits)) {
                // A page on an excluded site is skipped entirely, as capture does.
                if p.visit.as_ref().and_then(|v| capture::domain_of(&v.url)).is_some_and(|d| capture::sites::excluded(&d, excluded)) {
                    continue;
                }
                let mut r = base(&span.bundle, app.clone(), if p.visit.is_some() { source } else { "biome" }, p.start, p.end);
                if let Some(v) = p.visit {
                    r.title = v.title.clone();
                    r.url = Some(capture::clean_url(&v.url));
                    r.domain = capture::domain_of(&v.url);
                    r.account = v.account.clone();
                }
                rows.push(r);
            }
        } else if wants_project(&span.bundle) {
            // Long spans are looked at in ten-minute pieces, each placed by what you were doing around then.
            let step = if span.end - span.start > 20 * 60_000 { 10 * 60_000 } else { span.end - span.start };
            let mut at = span.start;
            let mut pieces: Vec<Row> = Vec::new();
            while at < span.end {
                let end = (at + step).min(span.end);
                let mut r = base(&span.bundle, app.clone(), "biome", at, end);
                if let Some(repo) = src.traces().pick(at, end) {
                    r.project = Some(repo.path.clone());
                    r.remote = repo.remote.clone();
                }
                match pieces.last_mut() {
                    Some(last) if last.project == r.project && last.end == r.start => last.end = r.end,
                    _ => pieces.push(r),
                }
                at = end;
            }
            rows.extend(pieces);
        } else {
            rows.push(base(&span.bundle, app, "biome", span.start, span.end));
        }
    }
    // Calendar: the parts of an event no foreground span covers.
    let mut taken: Vec<(i64, i64)> = spans.iter().map(|s| (s.start, s.end)).collect();
    taken.sort();
    let mut events = src.calendar(from, to);
    events.sort_by_key(|e| e.start);
    for e in events {
        let (a, b) = (e.start.max(from), e.end.min(e.start + MAX_EVENT_MS).min(to));
        if b <= a {
            continue;
        }
        let free: Vec<(i64, i64)> = subtract(a, b, &taken).into_iter().filter(|(s, t)| t - s >= mac::MIN_SPAN_MS).collect();
        if free.is_empty() {
            continue;
        }
        counts.calendar += 1;
        for (s, t) in free {
            let mut r = base(CALENDAR, "Calendar".into(), "calendar", s, t);
            r.title = Some(e.title.clone());
            rows.push(r);
            taken.push((s, t));
        }
        taken.sort();
    }
    rows.sort_by_key(|r| r.start);
    (rows, counts)
}

fn add_counts(a: &mut Counts, b: &Counts) {
    a.mac_focus += b.mac_focus;
    a.chrome += b.chrome;
    a.safari += b.safari;
    a.calendar += b.calendar;
    a.windows_written += b.windows_written;
}

/// Local start and end of a date. Where midnight does not exist (a DST change at 00:00) the day
/// starts at the first valid instant: 00:00, else 01:00. `None` when even that fails.
fn day_window(date: &str) -> Option<(i64, i64)> {
    let at = |d: &str| myday::day_bounds(d).ok().map(|b| b.0).or_else(|| local_hour(d, 1));
    let start = at(date)?;
    let end = at(&myday::shift_date(date, 1))?;
    (end > start).then_some((start, end))
}

/// The instant of `hour`:00 local on `date`.
fn local_hour(date: &str, hour: u32) -> Option<i64> {
    use chrono::TimeZone;
    let d = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    chrono::Local.from_local_datetime(&d.and_hms_opt(hour, 0, 0)?).earliest().map(|t| t.timestamp_millis())
}

/// The whole job, synchronously, on this Mac's real sources.
pub fn run_once(conn: &Connection, opts: &Opts) -> Result<BackfillStatus, String> {
    let mut src = Real::new();
    run_with(conn, opts, &mut src)
}

/// The whole job with the given sources (what the tests use).
pub fn run_with(conn: &Connection, opts: &Opts, src: &mut dyn Sources) -> Result<BackfillStatus, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let now = capture::now_ms();
    let me = myday::device_id(conn);
    let tracked_start: Option<i64> = conn
        .query_row("SELECT MIN(started_at) FROM sessions WHERE estimated = 0 AND (device_id = ?1 OR device_id = '')", [&me], |r| r.get(0))
        .map_err(e)?;
    // The install moment: the first tracked time (or now), kept once chosen.
    let installed_at = match (opts.installed_at, myday::setting(conn, "installed_at").and_then(|s| s.parse::<i64>().ok())) {
        (Some(v), _) => v,
        (None, Some(v)) => v,
        (None, None) => {
            let v = tracked_start.unwrap_or(now).min(now);
            myday::set_setting(conn, "installed_at", &v.to_string()).map_err(e)?;
            v
        }
    };
    let (range_start, range_end) = match opts.range {
        Some(r) => r,
        None => {
            let day = myday::date_of(installed_at);
            let start = day_window(&myday::shift_date(&day, -BACKFILL_DAYS)).ok_or("no local start for the first day")?.0;
            (start, tracked_start.unwrap_or(now))
        }
    };
    let mut status = load_status(conn).unwrap_or_default();
    let same_range = status.range_start == Some(range_start) && status.range_end == Some(range_end) && opts.range.is_none();
    if !same_range || status.state == "done" {
        status = BackfillStatus::default();
    }
    if status.done_dates.is_empty() {
        // A fresh start (or a reset): the accumulating counts begin again.
        status.counts = Counts::default();
    }
    status.installed_at = Some(installed_at);
    status.range_start = Some(range_start);
    status.range_end = Some(range_end);
    status.state = "running".into();
    status.started_at = Some(now);
    status.finished_at = None;
    status.error = None;

    // The days, newest first: from the one holding the last moment back to the first one.
    let mut dates: Vec<String> = Vec::new();
    if range_end > range_start {
        let first = myday::date_of(range_start);
        let mut d = myday::date_of(range_end - 1);
        loop {
            dates.push(d.clone());
            if d <= first || dates.len() > 400 {
                break;
            }
            d = myday::shift_date(&d, -1);
        }
    }
    status.days_total = dates.len() as i64;
    status.days_done = status.done_dates.iter().filter(|d| dates.contains(d)).count() as i64;
    save_status(conn, &status).map_err(e)?;
    let emit = |s: &BackfillStatus| {
        if let Some(f) = &opts.on_day {
            f(s);
        }
    };
    emit(&status);

    let result = (|| -> Result<(), String> {
        if opts.import_iphone && opts.range.is_none() {
            let _ = crate::biome::import(conn);
        }
        status.counts.iphone = conn
            .query_row("SELECT COUNT(*) FROM events WHERE kind = 'phone.app' AND started_at < ?1", [installed_at], |r| r.get(0))
            .map_err(e)?;
        src.prepare(range_start, range_end);
        status.counts.claude = src.traces().claude_count;
        status.counts.git = src.traces().git_count;

        let excluded: std::collections::HashSet<String> = conn
            .prepare("SELECT bundle_id FROM excluded")
            .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
            .unwrap_or_default();
        let zone = myday::zone_name();
        let mut names: HashMap<String, String> = HashMap::new();
        let catalog = myday_core::catalog::Catalog::shipped();
        for date in &dates {
            if status.done_dates.contains(date) {
                continue;
            }
            let Some((day_start, day_end)) = day_window(date) else {
                // A day that has no usable local time at all: nothing to import, nothing to retry.
                status.done_dates.push(date.clone());
                status.days_done = status.done_dates.iter().filter(|d| dates.contains(d)).count() as i64;
                save_status(conn, &status).map_err(e)?;
                continue;
            };
            let (from, to) = (day_start.max(range_start), day_end.min(range_end));
            let mut tracked_name = |bundle: &str| -> String {
                names
                    .entry(bundle.to_string())
                    .or_insert_with(|| {
                        let own: Option<String> = conn.query_row("SELECT app_name FROM sessions WHERE bundle_id = ?1 AND estimated = 0 LIMIT 1", [bundle], |r| r.get(0)).ok();
                        own.unwrap_or_else(|| crate::biome::name_of(bundle, &catalog).0)
                    })
                    .clone()
            };
            let (rows, mut counts) = day_rows(src, from, to, &|b| excluded.contains(b), &mut tracked_name);
            let tx = conn.unchecked_transaction().map_err(e)?;
            tx.execute("DELETE FROM sessions WHERE estimated = 1 AND started_at >= ?1 AND started_at < ?2", params![day_start, day_end]).map_err(e)?;
            {
                let mut ins = tx
                    .prepare(
                        "INSERT OR IGNORE INTO sessions (bundle_id, app_name, title, url, domain, project, account, started_at, ended_at, utc_offset_min, tz, device_id, estimated, backfill_key, git_remote)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 1, ?13, ?14)",
                    )
                    .map_err(e)?;
                let paused = myday::pauses(conn);
                for r in rows.iter().filter(|r| r.end > r.start && r.start >= from && r.end <= to) {
                    // Time that falls in a pause stays empty.
                    let Some((start, end)) = myday::outside_pauses(&paused, r.start, r.end) else { continue };
                    let n = ins
                        .execute(params![r.bundle, r.app, r.title, r.url, r.domain, r.project, r.account, start, end, myday::local_offset_min(start), zone, me, r.key(), r.remote])
                        .map_err(e)?;
                    counts.windows_written += n as i64;
                }
            }
            tx.commit().map_err(e)?;
            add_counts(&mut status.counts, &counts);
            status.done_dates.push(date.clone());
            status.days_done = status.done_dates.iter().filter(|d| dates.contains(d)).count() as i64;
            save_status(conn, &status).map_err(e)?;
            emit(&status);
            if opts.sleep_ms > 0 {
                std::thread::sleep(Duration::from_millis(opts.sleep_ms));
            }
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            status.state = "done".into();
            status.finished_at = Some(capture::now_ms());
        }
        Err(msg) => {
            status.state = "error".into();
            status.error = Some(msg);
            status.finished_at = Some(capture::now_ms());
        }
    }
    save_status(conn, &status).map_err(e)?;
    emit(&status);
    match &status.error {
        Some(m) => Err(m.clone()),
        None => Ok(status),
    }
}

/// This Mac's real sources.
pub struct Real {
    home: PathBuf,
    mac: Option<mac::MacStream>,
    chrome: Option<browser::Chrome>,
    safari: Option<browser::Safari>,
    traces: Traces,
}

impl Real {
    pub fn new() -> Real {
        Real { home: std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default(), mac: None, chrome: None, safari: None, traces: Traces::default() }
    }
}

impl Default for Real {
    fn default() -> Self {
        Real::new()
    }
}

impl Sources for Real {
    fn prepare(&mut self, start: i64, end: i64) {
        browser::clean_temp();
        self.mac = Some(mac::MacStream::open());
        self.chrome = Some(browser::Chrome::open());
        self.safari = Some(browser::Safari::open());
        self.traces = traces::build(&self.home, start, end);
    }

    fn mac_spans(&mut self, from: i64, to: i64) -> Vec<Span> {
        self.mac.get_or_insert_with(mac::MacStream::open).spans(from, to, &system_surface)
    }

    fn chrome_visits(&mut self, from: i64, to: i64) -> Vec<Visit> {
        self.chrome.get_or_insert_with(browser::Chrome::open).visits(from, to)
    }

    fn safari_visits(&mut self, from: i64, to: i64) -> Vec<Visit> {
        self.safari.get_or_insert_with(browser::Safari::open).visits(from, to)
    }

    fn calendar(&mut self, from: i64, to: i64) -> Vec<CalEvent> {
        traces::calendar(&self.home, from, to)
    }

    fn traces(&self) -> &Traces {
        &self.traces
    }
}

// The background thread and its commands.

static RUNNING: AtomicBool = AtomicBool::new(false);
static RERUN: AtomicBool = AtomicBool::new(false);

fn lower_priority() {
    // Utility QoS on this thread only (setpriority(PRIO_PROCESS) would slow the whole app on macOS).
    #[cfg(target_os = "macos")]
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
    }
}

fn emit_status(app: &tauri::AppHandle, s: &BackfillStatus) {
    let _ = app.emit("backfill-progress", s);
}

/// Whether the import runs by itself ("auto") or waits to be asked for ("offer"). Decided once, at
/// the first launch that has the import: someone already set up before it (onboarded, no import
/// yet) is offered it in What's new; a new install runs it once Full Disk Access is on. Asking
/// for it (`backfill_rerun`) turns it to "auto".
pub const MODE: &str = "backfill_mode";

pub fn mode(conn: &Connection) -> String {
    if let Some(m) = myday::setting(conn, MODE) {
        return m;
    }
    let existing = myday::setting(conn, "onboarded").as_deref() == Some("1") && load_status(conn).is_none();
    let m = if existing { "offer" } else { "auto" };
    let _ = myday::set_setting(conn, MODE, m);
    m.into()
}

/// Removes the history copies "Your projects" made in an earlier run of the app that ended before
/// it could remove them (`myday-discover-<process id>` in the temp folder). Not this run's own.
fn clean_discover_temp() {
    let mine = format!("myday-discover-{}", std::process::id());
    let Ok(list) = std::fs::read_dir(std::env::temp_dir()) else { return };
    for e in list.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let old_run = name.strip_prefix("myday-discover-").is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()));
        if old_run && name != mine {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Starts the backfill thread: waits for Full Disk Access, then runs unless it has already finished.
/// Calling it while the thread is alive does nothing. Offered but not asked for: does nothing.
pub fn start(db_path: PathBuf, app: tauri::AppHandle) {
    // The past weeks come from the Mac's own Screen Time stream; Windows keeps no such history.
    if !cfg!(target_os = "macos") {
        return;
    }
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    // Copies of the browsing history an earlier run or a crash left in the temp folder go now,
    // not at the next import (which may never come: the import runs once).
    browser::clean_temp();
    clean_discover_temp();
    let spawned = std::thread::Builder::new().name("myday-backfill".into()).spawn(move || {
        lower_priority();
        let mut failures = 0;
        // One connection for the life of the thread: opening runs the migration, so not every minute.
        let conn = loop {
            match crate::store::open(&db_path) {
                Ok(c) => break c,
                Err(_) => std::thread::sleep(Duration::from_secs(60)),
            }
        };
        if RERUN.load(Ordering::SeqCst) {
            let _ = myday::set_setting(&conn, MODE, "auto");
        } else if mode(&conn) == "offer" {
            RUNNING.store(false, Ordering::SeqCst);
            return;
        }
        loop {
            // Paused: no import of any kind until tracking resumes.
            if myday::paused_now(&conn, capture::now_ms()) {
                std::thread::sleep(Duration::from_secs(60));
                continue;
            }
            // Full Disk Access: the Mac's own stream is readable only with it.
            if !crate::biome::local_readable() {
                let mut s = load_status(&conn).unwrap_or_default();
                if s.state != "waiting_fda" && s.state != "done" {
                    s.state = "waiting_fda".into();
                    let _ = save_status(&conn, &s);
                    emit_status(&app, &s);
                }
                std::thread::sleep(Duration::from_secs(60));
                continue;
            }
            if load_status(&conn).is_some_and(|s| s.state == "done") && !RERUN.swap(false, Ordering::SeqCst) {
                break;
            }
            RERUN.store(false, Ordering::SeqCst);
            let handle = app.clone();
            let opts = Opts { sleep_ms: 200, import_iphone: true, on_day: Some(Box::new(move |s| emit_status(&handle, s))), ..Default::default() };
            match run_once(&conn, &opts) {
                Ok(_) => {
                    failures = 0;
                    if !RERUN.load(Ordering::SeqCst) {
                        break;
                    }
                }
                Err(msg) => {
                    log::error!("backfill: {msg}");
                    failures += 1;
                    if failures >= 3 {
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(300));
                }
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
    });
    if spawned.is_err() {
        RUNNING.store(false, Ordering::SeqCst);
    }
}

#[tauri::command]
pub async fn backfill_status(state: tauri::State<'_, crate::commands::Db>) -> Result<BackfillStatus, String> {
    let c = crate::store::open(&state.path).map_err(|e| e.to_string())?;
    // Set up before the import existed and not asked for yet: "offered" (What's new offers it).
    let offered = load_status(&c).is_none() && mode(&c) == "offer";
    Ok(load_status(&c).unwrap_or_else(|| BackfillStatus {
        state: if offered {
            "offered".into()
        } else if crate::biome::local_readable() {
            "pending".into()
        } else {
            "waiting_fda".into()
        },
        ..Default::default()
    }))
}

/// Dev: runs the backfill again. The status goes back to pending; the rows stay and are replaced day
/// by day. Idempotent: calling it while a run is going queues one more pass.
#[tauri::command]
pub async fn backfill_rerun(app: tauri::AppHandle, state: tauri::State<'_, crate::commands::Db>) -> Result<BackfillStatus, String> {
    let c = crate::store::open(&state.path).map_err(|e| e.to_string())?;
    let mut s = load_status(&c).unwrap_or_default();
    let running = RUNNING.load(Ordering::SeqCst) && s.state == "running";
    if !running {
        s = BackfillStatus { installed_at: s.installed_at, ..Default::default() };
        save_status(&c, &s).map_err(|e| e.to_string())?;
        emit_status(&app, &s);
    }
    RERUN.store(true, Ordering::SeqCst);
    start(state.path.clone(), app);
    Ok(s)
}

#[cfg(test)]
mod tests;
