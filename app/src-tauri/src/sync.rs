//! Sync on the Mac (spec section 11): every change worth sharing is recorded, written out as an
//! encrypted change file, and offered directly to your other devices on the same Wi-Fi (Bonjour,
//! on only once a device is paired or the pairing code is shown: see `open_lan`). The iCloud
//! Drive folder is switched off for now (see `cloud_dir`). There is no Myday server, and nothing
//! syncs through the internet.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use myday_core::sync::{decrypt, encrypt, file_name, new_id, parse_file_name, safe_file_name, to_apply, Change, ChangeFile, SyncKey};
use myday_core::Event;
use rusqlite::{params, Connection};
use serde::Serialize;

use crate::myday;

pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS changes (
    seq       INTEGER PRIMARY KEY AUTOINCREMENT,
    id        TEXT NOT NULL UNIQUE,
    at        INTEGER NOT NULL,
    kind      TEXT NOT NULL,
    target    TEXT,
    data      TEXT NOT NULL,
    file_seq  INTEGER
);
-- For `compact` and `flush`: without them each flush compared every change with every other
-- (18,000 rows, reading past each one's data), which took minutes and kept a core busy (Dec 14).
CREATE INDEX IF NOT EXISTS changes_by_target ON changes (kind, target, seq);
CREATE INDEX IF NOT EXISTS changes_by_file ON changes (file_seq);
CREATE TABLE IF NOT EXISTS sync_seen (id TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS sync_files (name TEXT PRIMARY KEY, at INTEGER NOT NULL);
-- This device's change files that a Mac took (answered 201), by the address it was reached at,
-- so a phone sends each file once instead of every one of them every round.
CREATE TABLE IF NOT EXISTS sync_pushed (peer TEXT NOT NULL, name TEXT NOT NULL, PRIMARY KEY (peer, name));
-- Days as the Mac labeled them, kept on the phone (which has no model).
CREATE TABLE IF NOT EXISTS day_snapshots (date TEXT PRIMARY KEY, json TEXT NOT NULL, at INTEGER NOT NULL, device_id TEXT NOT NULL);
-- What sync did and saw, the newest 500 rows (see `log`): every round, on the Mac every request
-- it answered, on the phone every wake. `detail` is JSON. The same thing again soon after is
-- counted on its row (`times`, last at `until`) instead of written again.
CREATE TABLE IF NOT EXISTS sync_log (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    at      INTEGER NOT NULL,
    device  TEXT NOT NULL,
    what    TEXT NOT NULL,
    detail  TEXT NOT NULL,
    times   INTEGER NOT NULL DEFAULT 1,
    until   INTEGER NOT NULL
);
"#;

const SERVICE: &str = "_myday._tcp.local.";

/// Set when a phone pushes a file, so the Mac imports it (and answers with its days) right away.
/// Bumped whenever change files from another device were applied, so a view can re-render.
pub static APPLIED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The Mac's sync port on the local network.
pub const LAN_PORT: u16 = 47821;
/// The port this Mac serves on (LAN_PORT unless it was taken), 0 until it serves.
static SERVED_PORT: AtomicU16 = AtomicU16::new(0);

static INCOMING: AtomicBool = AtomicBool::new(false);
/// Days to share in the next round without waiting for their timer: `SHARE_RECENT` when you step
/// away from the Mac (locked or idle), so the phone gets your last stretch before the Mac sleeps;
/// `SHARE_ALL` after an edit, which may touch any published day. 0: none.
static SHARE_NOW: AtomicU8 = AtomicU8::new(0);
const SHARE_RECENT: u8 = 1;
const SHARE_ALL: u8 = 2;

/// Starts the Mac's local network side (server and Bonjour), set by `start`; run once by `open_lan`.
#[cfg(desktop)]
static LAN_STARTER: std::sync::OnceLock<Box<dyn Fn() + Send + std::marker::Sync>> = std::sync::OnceLock::new();
#[cfg(desktop)]
static LAN_OPENED: std::sync::Once = std::sync::Once::new();
#[cfg(desktop)]
static LAN_DAEMON: std::sync::OnceLock<mdns_sd::ServiceDaemon> = std::sync::OnceLock::new();

/// Opens this Mac to the local network: the sync server on `LAN_PORT` and the Bonjour
/// announcement. Until then a Mac on café Wi-Fi listens on no port and announces nothing. Called
/// once a device is paired (at launch, or when one first shows up) and when the pairing code is
/// shown or a recovery phrase entered, since a phone pairs over this very connection. Once open it
/// stays open for the run. Does nothing on the phone, which only dials out.
pub fn open_lan() {
    #[cfg(desktop)]
    if let Some(start) = LAN_STARTER.get() {
        LAN_OPENED.call_once(|| start());
    }
}

/// Whether any other device has ever synced with this one.
pub fn paired(conn: &Connection) -> bool {
    conn.query_row("SELECT COUNT(*) FROM devices WHERE kind != 'mac' OR id != ?1", [myday::device_id(conn)], |r| r.get::<_, i64>(0)).unwrap_or(0) > 0
}

/// The setting a phone keeps: when a sync round of its own last reached the Mac (Unix ms).
pub const REACHED_MAC_AT: &str = "reached_mac_at";

/// You stepped away from the Mac (or asked for the phone's data): share today and yesterday now
/// and run a sync round. Older days keep their 30-minute timer: stepping away changes none of
/// them, and rebuilding two weeks on every short break kept a core busy (Dec 14).
pub fn share_now() {
    SHARE_NOW.fetch_max(SHARE_RECENT, Ordering::SeqCst);
    INCOMING.store(true, Ordering::SeqCst);
}

/// An edit on the Mac: share every published day in the next round, since the edit may be on any.
pub fn share_all_now() {
    SHARE_NOW.store(SHARE_ALL, Ordering::SeqCst);
    INCOMING.store(true, Ordering::SeqCst);
}

pub fn dir(db_path: &Path) -> PathBuf {
    db_path.with_file_name("sync")
}

/// iCloud Drive's own folder for Myday: `iCloud Drive/Myday`. The iPhone app picks the same
/// folder once in Files.
pub fn icloud_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let drive = home.join("Library/Mobile Documents/com~apple~CloudDocs");
    drive.is_dir().then(|| drive.join("Myday"))
}

/// The cloud folder in use: none. iCloud Drive sync is off for everyone for now (Ayadi, Dec 7
/// 2026: a copy in iCloud is data on the internet, however well encrypted), so devices sync only
/// with each other on the same Wi-Fi. The old settings (`sync_icloud` on the Mac, `sync_folder`
/// picked on the phone) are left as they are but no longer read; files already in an iCloud
/// folder stay there, untouched, until the person deletes them.
pub fn cloud_dir(_conn: &Connection) -> Option<PathBuf> {
    None
}

fn key_path(db_path: &Path) -> PathBuf {
    dir(db_path).join("key")
}

/// What is wrong with the sync key file, for Settings. None when it reads fine.
static KEY_PROBLEM: Mutex<Option<String>> = Mutex::new(None);

pub fn key_problem() -> Option<String> {
    KEY_PROBLEM.lock().ok().and_then(|p| p.clone())
}

/// The sync key, made on first use. Kept in a file only this user can read.
///
/// A new key is made only when there is no key file at all. A file that is there but cannot be
/// read, or is not a key (a write cut short by a full disk), is left exactly as it is: replacing
/// it would quietly cut this device off from every device it is paired with, and lose the one copy
/// of the old key. Sync then stops with a message (`key_problem`) until the key is restored by
/// pairing again or from the recovery phrase.
pub fn key(db_path: &Path) -> SyncKey {
    let path = key_path(db_path);
    let problem = match std::fs::read(&path) {
        Ok(b) => match <[u8; 32]>::try_from(b.as_slice()) {
            Ok(k) => {
                if let Ok(mut p) = KEY_PROBLEM.lock() {
                    *p = None;
                }
                return SyncKey::from_bytes(k);
            }
            Err(_) => format!("it holds {} bytes, not a key", b.len()),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let k = SyncKey::generate();
            match save_key(db_path, &k) {
                Ok(()) => return k,
                Err(e) => format!("a new one could not be written: {e}"),
            }
        }
        Err(e) => e.to_string(),
    };
    log::error!("sync key {}: {problem}", path.display());
    if let Ok(mut p) = KEY_PROBLEM.lock() {
        *p = Some(format!("The sync key on this device cannot be used ({problem}). Nothing was changed. Pair again, or enter your recovery phrase, to restore it."));
    }
    // A key for this run only, so nothing is read or written with a half-read one. It opens no
    // other device's files and no other device opens what it writes.
    static STAND_IN: std::sync::OnceLock<SyncKey> = std::sync::OnceLock::new();
    STAND_IN.get_or_init(SyncKey::generate).clone()
}

/// Writes the key: to a file of its own made for this user only, flushed, then moved into place,
/// so the key file is always either the old key or the new one, never part of one.
pub fn save_key(db_path: &Path, k: &SyncKey) -> std::io::Result<()> {
    let path = key_path(db_path);
    std::fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&tmp)?;
        f.write_all(k.bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, &path)?;
    if let Ok(mut p) = KEY_PROBLEM.lock() {
        *p = None;
    }
    Ok(())
}

/// Records a change to share with your other devices.
pub fn record(conn: &Connection, kind: &str, target: Option<&str>, data: &serde_json::Value) {
    let _ = conn.execute_batch(SCHEMA);
    let _ = conn.execute(
        "INSERT INTO changes (id, at, kind, target, data) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![new_id(), crate::capture::now_ms(), kind, target, data.to_string()],
    );
}

/// How many rows the sync log keeps: the newest.
pub const LOG_ROWS: i64 = 500;
/// The same thing again within this long is counted on its row, not written again. A Mac runs a
/// round a minute and a paired phone asks it something every 25 seconds: a row each would leave
/// 500 rows covering two hours, and the stall this log is for (8 Dec) lasted six. A longer
/// silence starts a new row, so a stretch when a device was not heard from still shows as a gap.
const LOG_REPEAT_MS: i64 = 10 * 60_000;

/// Writes one row of the sync log: what sync did or saw (`what`: "round", "served", "wake",
/// "health") on `device`, with the particulars as JSON. Never an error: the log must not break
/// what it logs.
pub fn log(conn: &Connection, device: &str, at: i64, what: &str, detail: &serde_json::Value) {
    let detail = detail.to_string();
    let write = || -> rusqlite::Result<()> {
        let same = conn.query_row("SELECT id, until FROM sync_log WHERE device = ?1 AND what = ?2 AND detail = ?3 ORDER BY id DESC LIMIT 1", params![device, what, detail], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)));
        match same {
            Ok((id, last)) if at >= last && at - last <= LOG_REPEAT_MS => {
                conn.execute("UPDATE sync_log SET times = times + 1, until = ?2 WHERE id = ?1", params![id, at])?;
            }
            Ok(_) | Err(rusqlite::Error::QueryReturnedNoRows) => {
                conn.execute("INSERT INTO sync_log (at, device, what, detail, times, until) VALUES (?1, ?2, ?3, ?4, 1, ?1)", params![at, device, what, detail])?;
                trim_log(conn)?;
            }
            Err(e) => return Err(e),
        }
        Ok(())
    };
    // A database from before the log has no table yet: make it and write again.
    if write().is_err() {
        let _ = conn.execute_batch(SCHEMA);
        let _ = write();
    }
}

fn trim_log(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM sync_log WHERE id NOT IN (SELECT id FROM sync_log ORDER BY id DESC LIMIT ?1)", [LOG_ROWS])?;
    Ok(())
}

/// One read of Health on the phone as the sync log keeps it: what asked for it (`wake`: "health"
/// when Health itself woke the app, "unlock" for the read made again once the phone was unlocked,
/// "steps" for the hourly wake, "refresh" for iOS's background refresh, "pull", "visit", "timer"), how it went, and how many samples of each kind were new. `locked`
/// is a read Health refused because the phone was locked: nothing is lost (the anchors stay), but
/// what Health holds is not in MyDay until a later read. `saved` are the kinds of the events this
/// read stored for the first time ("health.sleep"); visits are not Health's and are left out.
pub fn health_detail(wake: &str, locked: bool, error: Option<&str>, saved: &[String]) -> serde_json::Value {
    let mut d = serde_json::json!({"wake": wake, "read": if error.is_some() { "failed" } else if locked { "locked" } else { "ok" }});
    if let Some(e) = error {
        d["why"] = serde_json::json!(e.chars().take(200).collect::<String>());
    }
    let mut new = serde_json::Map::new();
    for kind in saved.iter().filter_map(|k| k.strip_prefix("health.")) {
        let n = new.get(kind).and_then(|v| v.as_i64()).unwrap_or(0);
        new.insert(kind.to_string(), serde_json::json!(n + 1));
    }
    if !new.is_empty() {
        d["new"] = serde_json::Value::Object(new);
    }
    d
}

/// A sync log row (at, what, detail, times, until) the Mac should hear of: a round that reached no
/// Mac, a Health read that failed, one that Health asked for and the lock refused, and the read
/// made again on unlock (so the Mac sees whether it got what the lock held back). A locked read
/// on any other wake (a visit with the phone in a pocket) is the ordinary case and stays here.
fn log_to_hand(r: &(i64, String, serde_json::Value, i64, i64)) -> bool {
    let s = |k: &str| r.2.get(k).and_then(|v| v.as_str());
    match r.1.as_str() {
        "round" => r.2.get("reached").and_then(|v| v.as_bool()) != Some(true),
        "health" => s("read") == Some("failed") || s("wake") == Some("unlock") || (s("read") == Some("locked") && s("wake") == Some("health")),
        _ => false,
    }
}

/// On the phone, after a round that got through: the rows the Mac should hear of since the last
/// hand-over (see `log_to_hand`), and every wake and Health read from the first of those on, are
/// recorded as one change for the Mac. The Mac's log then shows what the phone tried while it
/// could not reach it, and when a night that Health held behind the lock was read after all.
/// True when there was something to hand over. A Mac from before the log skips the change (an
/// unknown kind, checked at 1.0.11).
fn hand_over(conn: &Connection, device: &str) -> bool {
    let mark: i64 = myday::setting(conn, "sync_log_handed").and_then(|s| s.parse().ok()).unwrap_or(0);
    let rows: Vec<(i64, String, serde_json::Value, i64, i64)> = conn
        .prepare("SELECT at, what, detail, times, until FROM sync_log WHERE device = ?1 AND until > ?2 ORDER BY id")
        .and_then(|mut s| {
            s.query_map(params![device, mark], |r| {
                let detail: String = r.get(2)?;
                Ok((r.get(0)?, r.get(1)?, serde_json::from_str(&detail).unwrap_or(serde_json::Value::Null), r.get(3)?, r.get(4)?))
            })?
            .collect()
        })
        .unwrap_or_default();
    let Some(since) = rows.iter().filter(|r| log_to_hand(r)).map(|r| r.0).min() else { return false };
    let mut hand: Vec<serde_json::Value> = rows
        .iter()
        .filter(|r| log_to_hand(r) || (matches!(r.1.as_str(), "wake" | "health") && r.4 >= since))
        .map(|(at, what, detail, times, until)| serde_json::json!({"at": at, "what": what, "detail": detail, "times": times, "until": until}))
        .collect();
    // The newest hundred: rows that repeat are already counted on one row, so this is hours.
    let skip = hand.len().saturating_sub(100);
    hand.drain(..skip);
    record(conn, "sync_log", None, &serde_json::json!({"rows": hand}));
    let newest = rows.iter().map(|r| r.4).max().unwrap_or(mark);
    let _ = myday::set_setting(conn, "sync_log_handed", &newest.to_string());
    true
}

/// On the Mac: the rows a phone handed over (`hand_over`), kept in this Mac's log under the
/// phone's id. A row handed again after it grew replaces its earlier copy.
fn take_log(conn: &Connection, device: &str, rows: &serde_json::Value) -> rusqlite::Result<()> {
    conn.execute_batch(SCHEMA)?;
    for r in rows.as_array().into_iter().flatten().take(200) {
        let (Some(at), Some(what), Some(detail)) = (r["at"].as_i64(), r["what"].as_str(), r.get("detail")) else { continue };
        let detail = detail.to_string();
        // Only what a phone's log holds, and nothing long: this came over the network.
        if !matches!(what, "round" | "wake" | "health") || detail.len() > 4000 {
            continue;
        }
        conn.execute("DELETE FROM sync_log WHERE device = ?1 AND what = ?2 AND at = ?3", params![device, what, at])?;
        conn.execute(
            "INSERT INTO sync_log (at, device, what, detail, times, until) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![at, device, what, detail, r["times"].as_i64().unwrap_or(1).max(1), r["until"].as_i64().unwrap_or(at).max(at)],
        )?;
    }
    trim_log(conn)
}

fn outbox(db_path: &Path) -> PathBuf {
    dir(db_path).join("out")
}

fn inbox(db_path: &Path) -> PathBuf {
    dir(db_path).join("in")
}

/// Writes unsent changes into one new change file, in the outbox and (if on) iCloud Drive.
pub fn flush(conn: &Connection, db_path: &Path) -> rusqlite::Result<Option<String>> {
    conn.execute_batch(SCHEMA)?;
    let device = myday::device_id(conn);
    let rows: Vec<(i64, Change)> = conn
        .prepare("SELECT seq, id, at, kind, target, data FROM changes WHERE file_seq IS NULL ORDER BY seq LIMIT 5000")?
        .query_map([], |r| {
            let data: String = r.get(5)?;
            Ok((r.get(0)?, Change { id: r.get(1)?, device_id: device.clone(), at: r.get(2)?, kind: r.get(3)?, target: r.get(4)?, data: serde_json::from_str(&data).unwrap_or(serde_json::Value::Null) }))
        })?
        .collect::<rusqlite::Result<_>>()?;
    if rows.is_empty() {
        return Ok(None);
    }
    let seq: u64 = myday::setting(conn, "sync_seq").and_then(|s| s.parse().ok()).unwrap_or(0) + 1;
    let file = ChangeFile { v: 1, device_id: device.clone(), seq, created: crate::capture::now_ms(), changes: rows.iter().map(|r| r.1.clone()).collect() };
    let bytes = encrypt(&key(db_path), &file);
    let name = file.file_name();
    let mut dirs = vec![outbox(db_path)];
    dirs.extend(cloud_dir(conn));
    for d in dirs {
        let _ = std::fs::create_dir_all(&d);
        let tmp = d.join(format!(".{name}.tmp"));
        if std::fs::write(&tmp, &bytes).is_ok() {
            let _ = std::fs::rename(&tmp, d.join(&name));
        }
    }
    let last = rows.last().map(|r| r.0).unwrap_or(0);
    conn.execute("UPDATE changes SET file_seq = ?1 WHERE file_seq IS NULL AND seq <= ?2", params![seq as i64, last])?;
    myday::set_setting(conn, "sync_seq", &seq.to_string())?;
    compact(conn, db_path, &device);
    Ok(Some(name))
}

/// Days and the config are re-shared whole, so an older copy is dead weight: drop the data of
/// superseded copies, and delete change files that hold nothing else, so a device catching up
/// downloads only what still matters.
///
/// Only the files that held a copy emptied now can have died now: earlier files were dealt with
/// by earlier runs. (Looking at every file each time read the whole table once per change and
/// deleted thousands of long-gone files again on every flush: minutes of a busy core, Dec 14.)
fn compact(conn: &Connection, db_path: &Path, device: &str) {
    let superseded = "kind IN ('day', 'config') AND data != 'null'
         AND EXISTS (SELECT 1 FROM changes y WHERE y.kind = changes.kind AND y.target = changes.target AND y.seq > changes.seq)";
    let touched: Vec<i64> = conn
        .prepare(&format!("SELECT DISTINCT file_seq FROM changes WHERE file_seq IS NOT NULL AND {superseded}"))
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
        .unwrap_or_default();
    let _ = conn.execute(&format!("UPDATE changes SET data = 'null' WHERE {superseded}"), []);
    let dead: Vec<i64> = touched
        .into_iter()
        .filter(|seq| conn.query_row("SELECT EXISTS (SELECT 1 FROM changes WHERE file_seq = ?1 AND data != 'null')", [seq], |r| r.get::<_, bool>(0)).is_ok_and(|live| !live))
        .collect();
    let mut dirs = vec![outbox(db_path)];
    dirs.extend(cloud_dir(conn));
    for seq in dead {
        let name = file_name(device, seq as u64);
        for d in &dirs {
            let _ = std::fs::remove_file(d.join(&name));
        }
    }
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct ImportReport {
    pub files: usize,
    pub changes: usize,
    pub events: usize,
    pub errors: Vec<String>,
}

/// Reads change files from other devices in the inbox and (if on) iCloud Drive, and applies them.
pub fn import(conn: &Connection, db_path: &Path) -> rusqlite::Result<ImportReport> {
    conn.execute_batch(SCHEMA)?;
    let me = myday::device_id(conn);
    let k = key(db_path);
    let mut report = ImportReport::default();
    let mut dirs = vec![inbox(db_path)];
    dirs.extend(cloud_dir(conn));
    let mut changes: Vec<Change> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for d in dirs {
        let Ok(list) = std::fs::read_dir(&d) else { continue };
        for entry in list.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some((device, _)) = parse_file_name(&name) else { continue };
            if device == me {
                continue;
            }
            let seen: bool = conn.query_row("SELECT COUNT(*) FROM sync_files WHERE name = ?1", [&name], |r| r.get::<_, i64>(0))? > 0;
            if seen || names.contains(&name) {
                continue;
            }
            let Ok(bytes) = std::fs::read(entry.path()) else { continue };
            match decrypt(&k, &name, &bytes) {
                Ok(f) => {
                    report.files += 1;
                    // Only ever forward: a phone that was out of reach sends its queued files in
                    // one go, and read_dir hands them over in no set order, so the last file read
                    // is often not the newest.
                    let _ = conn.execute(
                        "INSERT INTO devices (id, kind, name, created_at, last_seen) VALUES (?1, ?2, ?2, ?3, ?3) ON CONFLICT(id) DO UPDATE SET last_seen = MAX(COALESCE(last_seen, 0), ?3)",
                        params![f.device_id, if f.device_id.starts_with("iphone") { "iphone" } else { "mac" }, f.created],
                    );
                    changes.extend(f.changes);
                    names.push(name);
                }
                Err(e) => report.errors.push(format!("{name}: {e}")),
            }
        }
    }
    let seen = |id: &str| conn.query_row("SELECT COUNT(*) FROM sync_seen WHERE id = ?1", [id], |r| r.get::<_, i64>(0)).unwrap_or(0) > 0;
    let apply = to_apply(&seen, changes);
    for c in &apply {
        report.changes += 1;
        if apply_change(conn, c)? {
            report.events += 1;
        }
        conn.execute("INSERT OR IGNORE INTO sync_seen (id) VALUES (?1)", [&c.id])?;
    }
    let now = crate::capture::now_ms();
    for n in names {
        conn.execute("INSERT OR IGNORE INTO sync_files (name, at) VALUES (?1, ?2)", params![n, now])?;
    }
    if report.files > 0 {
        APPLIED.fetch_add(1, Ordering::SeqCst);
    }
    Ok(report)
}

/// Applies one change from another device. Returns true for a new event.
fn apply_change(conn: &Connection, c: &Change) -> rusqlite::Result<bool> {
    match c.kind.as_str() {
        "event" => {
            if let Ok(e) = serde_json::from_value::<Event>(c.data.clone()) {
                return myday::insert_event(conn, &e);
            }
        }
        "day" => {
            // Only phones keep the Mac's days; a Mac labels its own.
            if cfg!(mobile) {
                if let Some(date) = c.target.as_deref().and_then(|t| t.strip_prefix("day:")) {
                    conn.execute(
                        "INSERT INTO day_snapshots (date, json, at, device_id) VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(date) DO UPDATE SET json = ?2, at = ?3, device_id = ?4 WHERE excluded.at >= day_snapshots.at",
                        params![date, c.data.to_string(), c.at, c.device_id],
                    )?;
                }
            }
        }
        "device" => {
            let name = c.data.get("name").and_then(|v| v.as_str()).unwrap_or("iPhone");
            let kind = c.data.get("kind").and_then(|v| v.as_str()).unwrap_or("iphone");
            conn.execute(
                "INSERT INTO devices (id, kind, name, created_at, last_seen) VALUES (?1, ?2, ?3, ?4, ?4) ON CONFLICT(id) DO UPDATE SET name = ?3, last_seen = MAX(COALESCE(last_seen, 0), ?4)",
                params![c.device_id, kind, name, c.at],
            )?;
        }
        "add_block" => {
            let g = |k: &str| c.data.get(k).cloned().unwrap_or(serde_json::Value::Null);
            if let (Some(s), Some(e), Some(cat)) = (g("start").as_i64(), g("end").as_i64(), g("category").as_str()) {
                myday::add_block(conn, s, e, cat, g("project").as_str(), g("note").as_str())?;
            }
        }
        "fix" => {
            let g = |k: &str| c.data.get(k).cloned().unwrap_or(serde_json::Value::Null);
            if let (Some(s), Some(e), Some(cat)) = (g("start").as_i64(), g("end").as_i64(), g("category").as_str()) {
                let ids: Vec<i64> = serde_json::from_value(g("window_ids")).unwrap_or_default();
                if !ids.is_empty() {
                    // From the phone: the Mac's own window ids, as shown in its cards.
                    let always = g("always").as_bool().unwrap_or(false);
                    let _ = myday::fix_block_inner(conn, s, e, &ids, cat, g("project").as_str(), always, true, false);
                    return Ok(false);
                }
                // Each fixed window as its own span. Changes with neither windows nor window ids
                // are from the echo bug and would relabel a whole card: ignored.
                let Ok(spans) = serde_json::from_value::<Vec<(i64, i64)>>(g("windows")) else { return Ok(false) };
                for (a, b) in spans {
                    let _ = myday::fix_block_inner(conn, a, b, &[], cat, g("project").as_str(), false, true, false);
                }
            }
        }
        // The Mac's "Ask iPhone to resend": read Health for the past week again on the next refresh.
        "resend" => {
            if cfg!(mobile) && c.data.get("what").and_then(|v| v.as_str()) == Some("health") {
                myday::set_setting(conn, "health_rescan", "0")?;
            }
        }
        "config" => {
            if cfg!(mobile) {
                myday::set_setting(conn, "mac_config", &c.data.to_string())?;
                // The Mac's report switch: off there is off here too (one switch for both).
                if let Some(v) = c.data.get("telemetry").and_then(|v| v.as_str()).filter(|v| matches!(*v, "on" | "off")) {
                    let was_on = crate::telemetry::enabled(conn);
                    myday::set_setting(conn, crate::telemetry::MAC_SWITCH, v)?;
                    if was_on && !crate::telemetry::enabled(conn) {
                        if let Some(path) = conn.path().filter(|p| !p.is_empty()) {
                            crate::telemetry::switched_off(conn, std::path::Path::new(path));
                        }
                    }
                }
                // The Mac's addresses as it saw them, so a phone keeps a good one after the Mac
                // moves to a new address (iCloud, or while the old one still answers). Only a
                // newer config than the last one used moves them.
                let addrs = parse_peers(c.data.get("lan_addrs").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| v.as_str()));
                let newer = myday::setting(conn, "mac_addrs_at").and_then(|s| s.parse::<i64>().ok()).is_none_or(|at| c.at >= at);
                if !addrs.is_empty() && newer {
                    myday::set_setting(conn, "mac_addrs", &peers_setting(&addrs))?;
                    myday::set_setting(conn, "mac_addrs_at", &c.at.to_string())?;
                }
            }
        }
        // Edits made on the phone, applied by the Mac (which owns rules, exclusions and windows).
        "op" if cfg!(desktop) => {
            let op = c.data.get("op").and_then(|v| v.as_str()).unwrap_or("");
            let d = &c.data;
            let now = crate::capture::now_ms();
            let when = |k: &str| serde_json::from_value::<crate::rules::Conditions>(d.get(k).cloned().unwrap_or_default()).unwrap_or_default();
            let s = |k: &str| d.get(k).and_then(|v| v.as_str()).map(String::from);
            let i = |k: &str| d.get(k).and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|x| x.parse().ok())));
            let _ = match op {
                "category_rule_remove" => s("id").map(|id| myday::remove_category_rule(conn, &id)).transpose().map(|_| ()),
                "play_add" => crate::rules::add_play(conn, &when("when"), &s("label").unwrap_or_default(), now).map(|_| ()),
                "play_remove" => i("id").map(|id| crate::rules::remove_play(conn, id)).transpose().map(|_| ()),
                "project_rule_add" => s("project").map(|p| crate::rules::add(conn, &p, &when("when"), &s("label").unwrap_or_default(), now).map(|_| ())).transpose().map(|_| ()),
                "project_rule_remove" => i("id").map(|id| crate::rules::remove(conn, id)).transpose().map(|_| ()),
                "default_project" => {
                    let id: Option<i64> = s("name").and_then(|n| conn.query_row("SELECT id FROM clients WHERE name = ?1", [n], |r| r.get(0)).ok());
                    crate::rules::set_default_client(conn, id)
                }
                "exclude" => match (s("bundle_id"), s("name")) {
                    // A site from the phone: stored under its plain domain, as on the Mac.
                    (Some(b), Some(n)) => match crate::capture::sites::domain_of_key(&b).map(crate::capture::sites::normalize) {
                        Some(None) => Ok(()),
                        Some(Some(dom)) => crate::store::set_excluded(conn, &crate::capture::sites::key(&dom), &dom, d.get("excluded").and_then(|v| v.as_bool()).unwrap_or(true), now),
                        None => crate::store::set_excluded(conn, &b, &n, d.get("excluded").and_then(|v| v.as_bool()).unwrap_or(true), now),
                    },
                    _ => Ok(()),
                },
                "delete_time" => {
                    let sel: crate::store::Selector = serde_json::from_value(d.get("selector").cloned().unwrap_or_default()).unwrap_or_default();
                    let range = i("start").zip(i("end"));
                    let mut owned = rusqlite::Connection::open(conn_path(conn))?;
                    crate::store::delete_time(&mut owned, &sel, range).map(|_| ())
                }
                "delete_windows" => {
                    let ids: Vec<i64> = d.get("ids").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
                    let mut owned = rusqlite::Connection::open(conn_path(conn))?;
                    crate::store::delete_windows(&mut owned, &ids, i("start").zip(i("end"))).map(|_| ())
                }
                // Quick check answers to repo, account and link cards made on the phone.
                "qc_repo" => match (s("repo"), s("project")) {
                    (Some(r), Some(p)) => myday::answer_repo_project(conn, &r, &p).map(|_| ()).map_err(|_| rusqlite::Error::InvalidQuery),
                    _ => Ok(()),
                },
                "qc_account" => match (s("bundle_id"), s("name")) {
                    (Some(b), Some(n)) => myday::answer_account(conn, &b, &n, s("project").as_deref()).map_err(|_| rusqlite::Error::InvalidQuery),
                    _ => Ok(()),
                },
                "qc_link" => match (s("claude_project"), s("repo")) {
                    (Some(cp), Some(r)) => match s("not_repo").filter(|x| !x.trim().is_empty()) {
                        Some(no) => myday::link_claude_project_no(conn, &cp, &no),
                        None => myday::link_claude_project(conn, &cp, &r),
                    },
                    _ => Ok(()),
                },
                _ => Ok(()),
            };
        }
        // A Quick check skip made on the phone: not asked again on any device that day.
        "qc_skip" if cfg!(desktop) => {
            if let (Some(k), Some(s)) = (c.data["key"].as_str(), c.data["start"].as_i64()) {
                myday::quick_check_skip(conn, k, s)?;
            }
        }
        "card_name" if cfg!(desktop) => {
            if let (Some(s), Some(e), Some(n)) = (c.data["start"].as_i64(), c.data["end"].as_i64(), c.data["name"].as_str()) {
                myday::rename_card(conn, s, e, n)?;
            }
        }
        "project" => {
            let g = |k: &str| c.data.get(k).and_then(|v| v.as_str().map(String::from));
            if let (Some(op), Some(name)) = (g("op"), g("name")) {
                let _ = myday::project_op(conn, &op, &name, g("new_name").as_deref(), g("color").as_deref(), c.data.get("archived").and_then(|v| v.as_bool()), g("kind").as_deref());
            }
        }
        "rule" => {
            if let (Some(when), Some(cat)) = (c.data.get("when").and_then(|w| serde_json::from_value(w.clone()).ok()), c.data.get("category").and_then(|v| v.as_str())) {
                let label = c.data.get("label").and_then(|v| v.as_str()).unwrap_or("");
                let _ = myday::add_category_rule(conn, &when, cat, c.data.get("project").and_then(|v| v.as_str()), label);
            }
        }
        // What a phone tried while it could not reach this Mac, handed over once it got through.
        "sync_log" if cfg!(desktop) => {
            if let Some(rows) = c.data.get("rows") {
                take_log(conn, &c.device_id, rows)?;
            }
        }
        "setting" => {
            if let (Some(k), Some(v)) = (c.target.as_deref(), c.data.get("value").and_then(|v| v.as_str())) {
                // Only settings that are meant to hold on every device (Q19).
                if matches!(k, "paused_until") {
                    // Dated when the other device paused, so the span starts then, not on arrival.
                    myday::set_paused_until(conn, v, c.at)?;
                }
            }
        }
        _ => {}
    }
    Ok(false)
}

fn conn_path(conn: &Connection) -> PathBuf {
    conn.path().map(PathBuf::from).unwrap_or_default()
}

/// The Mac's rules and exclusions, for the phone's rules editor. Shared when they change.
pub fn publish_config(conn: &Connection) {
    let Ok(mut cfg) = config(conn) else { return };
    // Where this Mac answers now: a phone whose saved address went stale picks it up here.
    if cfg!(desktop) {
        let port = SERVED_PORT.load(Ordering::SeqCst);
        let addrs: Vec<String> = lan_addrs().into_iter().map(|a| format!("{a}:{port}")).collect();
        if let (Some(o), false) = (cfg.as_object_mut(), addrs.is_empty() || port == 0) {
            o.insert("lan_addrs".into(), serde_json::json!(addrs));
        }
    }
    let hash = format!("{:x}", sha_of(&cfg.to_string()));
    if myday::setting(conn, "published_config").as_deref() == Some(hash.as_str()) {
        return;
    }
    record(conn, "config", Some("config"), &cfg);
    let _ = myday::set_setting(conn, "published_config", &hash);
}

pub fn config(conn: &Connection) -> rusqlite::Result<serde_json::Value> {
    Ok(serde_json::json!({
        "category_rules": myday::category_rules(conn)?,
        "project_rules": crate::rules::list(conn)?,
        "play_rules": crate::rules::play_rules(conn)?,
        "default_project": crate::rules::default_client(conn)?.map(|c| c.name),
        "excluded": crate::store::excluded(conn)?,
        "projects": myday::project_infos(conn),
        // The Mac's "Share app reports" switch holds for the iPhone too: off on the Mac turns the
        // phone's reports off.
        "telemetry": if myday::setting(conn, crate::telemetry::SWITCH).as_deref() == Some("off") { "off" } else { "on" },
    }))
}

/// The Mac's view of a day, on the phone, if one arrived.
#[allow(dead_code)]
pub fn snapshot(conn: &Connection, date: &str) -> Option<(serde_json::Value, i64)> {
    conn.execute_batch(SCHEMA).ok()?;
    conn.query_row("SELECT json, at FROM day_snapshots WHERE date = ?1", [date], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .ok()
        .and_then(|(j, at)| serde_json::from_str(&j).ok().map(|v| (v, at)))
}

/// Shares the last days as the Mac sees them, so the iPhone shows the merged, labeled day
/// without a model of its own. Only when a day changed.
pub fn publish_days(conn: &Connection, now: i64) {
    publish_days_inner(conn, now, 0)
}

/// `fresh`: `SHARE_RECENT` shares today and yesterday even if shared less than 5 minutes ago,
/// `SHARE_ALL` every day whatever its wait; 0 follows the timers.
fn publish_days_inner(conn: &Connection, now: i64, fresh: u8) {
    let today = myday::date_of(now);
    // Two weeks, so the phone's Week has every day; unchanged days are skipped by their hash.
    for d in (0..14).rev().map(|i| myday::shift_date(&today, -i)) {
        // Building a day reads all of its rows, and a round runs every minute (more often while a
        // phone sends files): rebuilding two weeks each round kept a core busy (Dec 10). Today and
        // yesterday at most every 5 minutes, older days every 30; stepping away shares today and
        // yesterday at once, an edit on the Mac every day (`fresh`).
        let stamp_key = format!("published_at_day:{d}");
        let recent = d == today || d == myday::shift_date(&today, -1);
        let every = if recent { 5 * 60_000 } else { 30 * 60_000 };
        let now_anyway = fresh >= SHARE_ALL || (fresh >= SHARE_RECENT && recent);
        if !now_anyway && myday::setting(conn, &stamp_key).and_then(|v| v.parse::<i64>().ok()).is_some_and(|t| now - t < every) {
            continue;
        }
        // Built, changed or not: the wait above counts from here.
        let _ = myday::set_setting(conn, &stamp_key, &now.to_string());
        let Ok(v) = myday::build_day(conn, &d, now) else { continue };
        let mut light = serde_json::to_value(&v).unwrap_or_default();
        // The phone needs totals, ribbon, lanes and cards; not window ids or project logos.
        if let Some(o) = light.as_object_mut() {
            // Icons for the apps on this day, so the phone shows real logos.
            if d == today || d == myday::shift_date(&today, -1) {
                let mut icons = serde_json::Map::new();
                for c in &v.day.cards {
                    for t in &c.top {
                        if !icons.contains_key(&t.bundle_id) {
                            if let Some(url) = myday::icon_data_url(&conn_path(conn), &t.bundle_id) {
                                icons.insert(t.bundle_id.clone(), serde_json::Value::String(url));
                            }
                        }
                    }
                }
                o.insert("icons".into(), serde_json::Value::Object(icons));
                // Site icons too, only the ones already cached (never fetched here).
                let mut sites = serde_json::Map::new();
                let dir = conn_path(conn).with_file_name("icons").join("sites");
                for c in &v.day.cards {
                    for t in &c.top {
                        if let Some(dom) = t.domain.as_deref().map(|d| d.trim_start_matches("www.").to_lowercase()) {
                            if !sites.contains_key(&dom) && dir.join(format!("{dom}.img")).exists() {
                                if let Some(url) = myday::cached_site_icon_data_url(&conn_path(conn), &dom) {
                                    sites.insert(dom, serde_json::Value::String(url));
                                }
                            }
                        }
                    }
                }
                o.insert("site_icons".into(), serde_json::Value::Object(sites));
            } else {
                o.remove("projects");
            }
            // Today's Quick check as the Mac would ask it (the phone has no windows to ask about),
            // so the phone's sheet shows the same blocks its "N to check" counts.
            if d == today {
                if let Ok(q) = myday::quick_check(conn, now, true) {
                    o.insert("unsure_blocks".into(), serde_json::json!(q.questions.len()));
                    o.insert("quick_check".into(), serde_json::to_value(&q).unwrap_or_default());
                }
            }
            // Every entry of the day, so the phone can drill into any total and reclass.
            if let Ok((s, e)) = myday::day_bounds(&d) {
                // Attributed like the tiles, so a total and its panel agree on the phone.
                if let Ok(mut entries) = myday::day_entries(conn, s, e) {
                    entries.truncate(if d == today { 400 } else { 250 });
                    o.insert("entries".into(), serde_json::to_value(&entries).unwrap_or_default());
                }
            }
            // Older days only need totals for Week; cards and lanes are for Today and yesterday.
            if d != today && d != myday::shift_date(&today, -1) {
                if let Some(day) = o.get_mut("day").and_then(|v| v.as_object_mut()) {
                    day.insert("cards".into(), serde_json::json!([]));
                    day.insert("lanes".into(), serde_json::json!([]));
                    day.insert("ribbon".into(), serde_json::json!([]));
                }
            }
        }
        let hash = format!("{:x}", sha_of(&light.to_string()));
        let target = format!("day:{d}");
        if myday::setting(conn, &format!("published_{target}")).as_deref() == Some(hash.as_str()) {
            continue;
        }
        record(conn, "day", Some(&target), &light);
        let _ = myday::set_setting(conn, &format!("published_{target}"), &hash);
    }
}

fn sha_of(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct SyncStatus {
    pub fingerprint: String,
    pub icloud_available: bool,
    pub icloud_on: bool,
    pub lan_port: Option<u16>,
    pub peers: Vec<String>,
    pub last_sync: Option<i64>,
    pub last_error: Option<String>,
    /// On the phone: why the last round reached no Mac ("Can't reach your Mac at …"), else None.
    pub unreachable: Option<String>,
    pub sent_files: u64,
    pub received_files: i64,
}

pub struct Sync {
    pub status: Arc<Mutex<SyncStatus>>,
    pub nudge: Arc<AtomicBool>,
    /// Devices on the local network in this sync group, as (address, port). The Mac finds them
    /// with Bonjour; the iPhone app hands them in from its own browser.
    pub peers: Arc<Mutex<Vec<(String, u16)>>>,
    /// On the phone: why its last look for the Mac found nothing (Local Network off, say).
    pub browse_error: Arc<Mutex<Option<String>>>,
    /// Rounds started and finished. A round that started after a nudge has sent what was recorded
    /// before it: the phone waits for one before iOS takes its background time away.
    pub started: Arc<AtomicU64>,
    pub finished: Arc<AtomicU64>,
}

impl Sync {
    pub fn rounds(&self) -> Rounds {
        Rounds { nudge: self.nudge.clone(), started: self.started.clone(), finished: self.finished.clone() }
    }
}

/// A handle on the sync loop's rounds, to wait on without holding the app's sync lock.
#[derive(Clone)]
pub struct Rounds {
    nudge: Arc<AtomicBool>,
    started: Arc<AtomicU64>,
    finished: Arc<AtomicU64>,
}

impl Rounds {
    /// Asks for a round now and waits (up to `limit`) until one that started after this call has
    /// finished. False when none did in time.
    pub fn round_now(&self, limit: Duration) -> bool {
        let after = self.started.load(Ordering::SeqCst);
        self.nudge.store(true, Ordering::SeqCst);
        let t0 = std::time::Instant::now();
        while t0.elapsed() < limit {
            if self.finished.load(Ordering::SeqCst) > after {
                return true;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        false
    }
}

/// Starts the sync loop: every few minutes (or when nudged) publish, flush, fetch from peers,
/// import. Also serves this Mac's change files on the local network.
pub fn start(db_path: PathBuf) -> Sync {
    let status = Arc::new(Mutex::new(SyncStatus::default()));
    let nudge = Arc::new(AtomicBool::new(true));
    let peers: Arc<Mutex<Vec<(String, u16)>>> = Arc::new(Mutex::new(Vec::new()));
    let browse_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let k = key(&db_path);
    let group = k.group_id();

    // Local network (the Mac only; phones push to the Mac and fetch from it): serve files,
    // announce and browse with Bonjour. Nothing listens or announces until it is needed: a device
    // is paired, or the pairing code is on screen (see `open_lan`).
    #[cfg(desktop)]
    {
        let (db, peers, status, group) = (db_path.clone(), peers.clone(), status.clone(), group.clone());
        let _ = LAN_STARTER.set(Box::new(move || {
            let Some(port) = serve(db.clone()) else { return };
            if let Ok(mut s) = status.lock() {
                s.lan_port = Some(port);
            }
            let Some(d) = mdns_sd::ServiceDaemon::new().ok() else { return };
            let host = format!("myday-{}.local.", &group[..6]);
            let me = Connection::open(&db).ok().map(|c| myday::device_id(&c)).unwrap_or_else(|| "mac".into());
            let props = [("group", group.as_str()), ("device", me.as_str())];
            if let Ok(info) = mdns_sd::ServiceInfo::new(SERVICE, &me, &host, "", port, &props[..]).map(|i| i.enable_addr_auto()) {
                let _ = d.register(info);
            }
            if let Ok(rx) = d.browse(SERVICE) {
                let peers = peers.clone();
                let group = group.clone();
                let me = me.clone();
                std::thread::Builder::new()
                    .name("myday-bonjour".into())
                    .spawn(move || {
                        while let Ok(ev) = rx.recv() {
                            if let mdns_sd::ServiceEvent::ServiceResolved(info) = ev {
                                let same = info.get_property_val_str("group") == Some(group.as_str());
                                let other = info.get_property_val_str("device") != Some(me.as_str());
                                if same && other {
                                    if let Some(addr) = info.get_addresses().iter().find(|a| a.is_ipv4()) {
                                        let entry = (addr.to_string(), info.get_port());
                                        let mut p = peers.lock().unwrap();
                                        if !p.contains(&entry) {
                                            p.push(entry);
                                        }
                                    }
                                }
                            }
                        }
                    })
                    .ok();
            }
            // The daemon announces for as long as it lives: for the rest of the run.
            let _ = LAN_DAEMON.set(d);
        }));
        if Connection::open(&db_path).is_ok_and(|c| paired(&c)) {
            open_lan();
        }
    }
    let _ = &group;
    if let Ok(mut s) = status.lock() {
        s.fingerprint = k.fingerprint();
        s.icloud_available = icloud_dir().is_some();
    }

    // The phone listens for the Mac's new files and syncs the moment one appears.
    #[cfg(not(desktop))]
    {
        let (lp_peers, lp_nudge, lp_db) = (peers.clone(), nudge.clone(), db_path.clone());
        std::thread::Builder::new()
            .name("myday-longpoll".into())
            .spawn(move || {
                let mut seen = String::new();
                loop {
                    let peer = lp_peers.lock().ok().and_then(|p| p.first().cloned());
                    let Some((addr, port)) = peer else {
                        std::thread::sleep(Duration::from_secs(5));
                        continue;
                    };
                    match http_get_timeout(&addr, port, &format!("/wait?after={seen}"), 35, 4096, &lp_db) {
                        Some(b) => {
                            let newest = String::from_utf8_lossy(&b).trim().to_string();
                            if !newest.is_empty() && newest > seen {
                                if !seen.is_empty() {
                                    lp_nudge.store(true, Ordering::SeqCst);
                                }
                                seen = newest;
                            }
                        }
                        None => std::thread::sleep(Duration::from_secs(10)),
                    }
                }
            })
            .ok();
    }
    let st = status.clone();
    let nd = nudge.clone();
    let out_peers = peers.clone();
    let out_browse = browse_error.clone();
    let started = Arc::new(AtomicU64::new(0));
    let finished = Arc::new(AtomicU64::new(0));
    let (st_started, st_finished) = (started.clone(), finished.clone());
    std::thread::Builder::new()
        .name("myday-sync".into())
        .spawn(move || {
            let mut tick = 0u64;
            // The Mac's last known addresses (from the pairing code, a Bonjour find or the Mac's
            // config), until Bonjour finds the Mac itself.
            if let Ok(c) = Connection::open(&db_path) {
                if let Some(a) = myday::setting(&c, "mac_addrs") {
                    let seeded = parse_peers(a.split(','));
                    if let Ok(mut p) = peers.lock() {
                        if p.is_empty() {
                            *p = seeded;
                        }
                    }
                }
            }
            loop {
                // What starts a round, in this order: someone asked for one (a refresh, a wake, a
                // new file on the Mac), a phone just sent a file in, or the minute came round.
                let trigger = if nd.swap(false, Ordering::SeqCst) {
                    Some("nudge")
                } else if INCOMING.swap(false, Ordering::SeqCst) {
                    Some("incoming")
                } else if tick % 12 == 0 {
                    Some("timer")
                } else {
                    None
                };
                if let Some(trigger) = trigger {
                    st_started.fetch_add(1, Ordering::SeqCst);
                    let result = (|| -> Result<(u64, i64, Option<String>), String> {
                        let conn = crate::store::open(&db_path).map_err(|e| e.to_string())?;
                        conn.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
                        // Read what arrived first, so a newly paired phone gets its days this round.
                        let mut got = import(&conn, &db_path).map_err(|e| e.to_string())?.files as i64;
                        let paired = paired(&conn);
                        // A device paired (or arrived through iCloud) since launch: open up now.
                        if cfg!(desktop) && paired {
                            open_lan();
                        }
                        let icloud = cloud_dir(&conn).is_some();
                        let fresh = SHARE_NOW.swap(0, Ordering::SeqCst);
                        if cfg!(desktop) && (paired || icloud) {
                            publish_days_inner(&conn, crate::capture::now_ms(), fresh);
                            publish_config(&conn);
                        }
                        let sent = flush(&conn, &db_path).map_err(|e| e.to_string())?.is_some() as u64;
                        let tried = peers.lock().unwrap().clone();
                        let reach = reach(&conn, &tried, &db_path);
                        let reached = reach.reached;
                        let r = import(&conn, &db_path).map_err(|e| e.to_string())?;
                        got += r.files as i64;
                        let browse = browse_error.lock().ok().and_then(|b| b.clone());
                        let device = myday::device_id(&conn);
                        log(&conn, &device, crate::capture::now_ms(), "round", &round_detail(trigger, fresh > 0, &tried, &reach, browse.as_deref(), sent, got));
                        // The phone got through after rounds that did not: tell the Mac what it
                        // tried, in the next round (asked for now, while the Mac is in reach).
                        if cfg!(mobile) && reached && hand_over(&conn, &device) {
                            nd.store(true, Ordering::SeqCst);
                        }
                        // The phone says so when it reached no Mac, instead of waiting in silence.
                        let mut unreachable = None;
                        if cfg!(mobile) {
                            // When this phone last got through to the Mac: its "Phone" chip.
                            if reached {
                                let _ = myday::set_setting(&conn, REACHED_MAC_AT, &crate::capture::now_ms().to_string());
                            }
                            unreachable = reach_problem(&tried, reached, browse.as_deref(), &reach.why);
                            if myday::setting(&conn, "sync_unreachable") != unreachable {
                                match &unreachable {
                                    Some(u) => myday::set_setting(&conn, "sync_unreachable", u).map_err(|e| e.to_string())?,
                                    None => {
                                        conn.execute("DELETE FROM settings WHERE key = 'sync_unreachable'", []).map_err(|e| e.to_string())?;
                                    }
                                }
                            }
                            // A newer address may have come in (the Mac's config, a Bonjour find):
                            // the next round tries it.
                            if !reached {
                                let known = myday::setting(&conn, "mac_addrs").map(|a| parse_peers(a.split(','))).unwrap_or_default();
                                if !known.is_empty() && known != tried {
                                    if let Ok(mut p) = peers.lock() {
                                        *p = known;
                                    }
                                }
                            }
                        }
                        Ok((sent, got, unreachable))
                    })();
                    if let Ok(mut s) = st.lock() {
                        match result {
                            Ok((sent, got, unreachable)) => {
                                s.sent_files += sent;
                                s.received_files += got;
                                s.last_sync = Some(crate::capture::now_ms());
                                s.last_error = key_problem().or(unreachable.clone());
                                s.unreachable = unreachable;
                            }
                            Err(e) => {
                                // A round that broke before it reached anyone says so in the log too.
                                if let Ok(c) = Connection::open(&db_path) {
                                    let _ = c.busy_timeout(Duration::from_secs(2));
                                    log(&c, &myday::device_id(&c), crate::capture::now_ms(), "round", &serde_json::json!({"trigger": trigger, "reached": false, "why": [e]}));
                                }
                                s.last_error = key_problem().or(Some(e));
                            }
                        }
                        s.peers = peers.lock().unwrap().iter().map(|(a, p)| format!("{a}:{p}")).collect();
                        s.icloud_available = icloud_dir().is_some();
                        if let Ok(c) = Connection::open(&db_path) {
                            s.icloud_on = cloud_dir(&c).is_some();
                        }
                    }
                    st_finished.fetch_add(1, Ordering::SeqCst);
                }
                tick += 1;
                std::thread::sleep(Duration::from_secs(5));
            }
        })
        .ok();
    Sync { status, nudge, peers: out_peers, browse_error: out_browse, started, finished }
}

/// What a round's calls to the other devices came to.
#[derive(Debug, Default)]
struct Reach {
    /// Whether any of them answered.
    reached: bool,
    /// Change files brought in from them, and files of this device's they took.
    fetched: usize,
    pushed: usize,
    /// For each one that did not answer, where and why ("192.168.0.34: no answer (...)").
    why: Vec<String>,
}

/// Asks each known device for its new change files and sends it this device's.
fn reach(conn: &Connection, tried: &[(String, u16)], db_path: &Path) -> Reach {
    let mut r = Reach::default();
    for (addr, port) in tried {
        let host = addr.trim_end_matches('.');
        for done in [fetch_from(addr, *port, db_path).map(|n| (n, 0)), push_to(conn, addr, *port, db_path).map(|n| (0, n))] {
            match done {
                Ok((fetched, pushed)) => {
                    r.reached = true;
                    r.fetched += fetched;
                    r.pushed += pushed;
                }
                Err(e) => {
                    let why = format!("{host}: {e}");
                    if !r.why.contains(&why) {
                        r.why.push(why);
                    }
                }
            }
        }
    }
    r
}

/// A round as the sync log keeps it: what started it, who was tried, whether anyone answered and
/// if not why, and the files that moved. `sent` is the change file written this round (0 or 1),
/// `received` the files from other devices read in. `away` marks the Mac's round on stepping away.
fn round_detail(trigger: &str, away: bool, tried: &[(String, u16)], reach: &Reach, browse: Option<&str>, sent: u64, received: i64) -> serde_json::Value {
    let mut d = serde_json::json!({
        "trigger": trigger,
        "peers": tried.iter().map(|(a, p)| format!("{}:{p}", a.trim_end_matches('.'))).collect::<Vec<_>>(),
        "reached": reach.reached,
        "sent": sent,
        "pushed": reach.pushed,
        "fetched": reach.fetched,
        "received": received,
    });
    if !reach.why.is_empty() {
        d["why"] = serde_json::json!(reach.why);
    }
    if let Some(b) = browse.map(str::trim).filter(|b| !b.is_empty()) {
        d["browse"] = serde_json::json!(b);
    }
    if away {
        d["away"] = serde_json::json!(true);
    }
    d
}

/// "host:port" entries (a Bonjour find, the pairing code, the `mac_addrs` setting) as (host, port).
/// Blank and malformed entries are skipped, and repeats kept once.
pub fn parse_peers<S: AsRef<str>>(list: impl IntoIterator<Item = S>) -> Vec<(String, u16)> {
    let mut out: Vec<(String, u16)> = Vec::new();
    for p in list {
        let Some((h, n)) = p.as_ref().trim().rsplit_once(':') else { continue };
        let Ok(n) = n.parse::<u16>() else { continue };
        let h = h.trim();
        if h.is_empty() || n == 0 {
            continue;
        }
        let e = (h.to_string(), n);
        if !out.contains(&e) {
            out.push(e);
        }
    }
    out
}

/// The `mac_addrs` setting for a list of peers: "host:port,host:port".
pub fn peers_setting(peers: &[(String, u16)]) -> String {
    peers.iter().map(|(h, p)| format!("{h}:{p}")).collect::<Vec<_>>().join(",")
}

/// Why a phone's round reached no Mac, in words, or None when one answered (or there was none to
/// try and nothing went wrong looking for one: not paired over Wi-Fi). `browse` is the Bonjour
/// error, if the look for the Mac on this Wi-Fi failed; `why` is what each connection attempt got
/// (`Reach::why`), turned into what to do by `reach_advice` when Bonjour had nothing to say.
pub fn reach_problem(tried: &[(String, u16)], reached: bool, browse: Option<&str>, why: &[String]) -> Option<String> {
    if reached {
        return None;
    }
    let browse = browse.map(str::trim).filter(|b| !b.is_empty());
    if tried.is_empty() {
        return browse.map(String::from);
    }
    let hosts: Vec<&str> = tried.iter().map(|(h, _)| h.trim_end_matches('.')).collect();
    let mut msg = format!("Can't reach your Mac at {}.", hosts.join(" or "));
    if let Some(b) = browse.or_else(|| reach_advice(why)) {
        msg.push(' ');
        msg.push_str(b);
    }
    Some(msg)
}

/// What to do, from the system's own reason a connection to the Mac failed, or None when the
/// reasons say nothing clear.
///
/// "No route to host" to an address on the phone's own Wi-Fi is what iOS answers when MyDay's
/// Local Network access is off. Ayadi's phone (8 Dec) did that all morning, on the Mac's Wi-Fi,
/// with the Mac awake and answering, until he switched Local Network off and on for MyDay. iOS can
/// show the switch on while it still blocks, so the advice says to flip it. Bonjour usually gives
/// no error in that state, which is why this does not wait for one.
pub fn reach_advice(why: &[String]) -> Option<&'static str> {
    let any = |codes: &[&str]| why.iter().any(|w| codes.iter().any(|c| w.contains(c)));
    if any(&["os error 65)"]) {
        return Some("iOS is most likely blocking MyDay on this Wi-Fi: in Settings › Privacy & Security › Local Network, turn MyDay off and on again.");
    }
    if any(&["os error 61)"]) {
        return Some("Your Mac is there but MyDay is not running on it: open MyDay on the Mac.");
    }
    if any(&["os error 60)", "os error 64)", "timed out"]) {
        return Some("Your Mac may be asleep or on another Wi-Fi.");
    }
    None
}

/// A tiny HTTP server: `GET /files` lists this Mac's change files, `GET /files/<name>` returns
/// one, `PUT /files/<name>` takes one from a phone. Every file is encrypted with the sync key, so
/// the network sees nothing readable.
///
/// It listens on the whole local network, so it takes little on trust:
/// - at most `MAX_CONNECTIONS` at a time, each with a time limit; request lines and headers are
///   short or the connection is dropped;
/// - a list, a wait or a file is only given to a caller that proves it holds the sync key
///   (`SyncKey::lan_proof`), once every paired device has shown it can (see `auth_required`);
/// - a file that is sent in is read only as far as it arrives, and kept only if the key opens it.
#[cfg(desktop)]
fn serve(db_path: PathBuf) -> Option<u16> {
    // A fixed port, so the address in a pairing code stays good across restarts.
    let listener = TcpListener::bind(("0.0.0.0", LAN_PORT)).or_else(|_| TcpListener::bind("0.0.0.0:0")).ok()?;
    let port = listener.local_addr().ok()?.port();
    SERVED_PORT.store(port, Ordering::SeqCst);
    std::thread::Builder::new()
        .name("myday-lan".into())
        .spawn(move || {
            static OPEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            for stream in listener.incoming() {
                // accept can keep failing (out of file descriptors): wait instead of spinning a core.
                let Ok(stream) = stream else {
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                };
                // A caller from outside the local network is closed unanswered.
                if !stream.peer_addr().is_ok_and(|a| local_address(a.ip())) {
                    continue;
                }
                // Too many at once: this one is closed unanswered. A paired phone holds one or two.
                if OPEN.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                    OPEN.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                let db = db_path.clone();
                let spawned = std::thread::Builder::new().name("myday-lan-conn".into()).spawn(move || {
                    let _ = handle(stream, &db);
                    OPEN.fetch_sub(1, Ordering::SeqCst);
                });
                if spawned.is_err() {
                    OPEN.fetch_sub(1, Ordering::SeqCst);
                }
            }
        })
        .ok()?;
    Some(port)
}

/// Connections served at once.
#[cfg(desktop)]
const MAX_CONNECTIONS: usize = 24;
/// The longest request line or header line read, and the most header lines.
#[cfg(desktop)]
const MAX_LINE: u64 = 8 * 1024;
#[cfg(desktop)]
const MAX_HEADERS: usize = 64;

/// One line of a request, or an error when it is longer than `MAX_LINE`.
#[cfg(desktop)]
fn request_line(reader: &mut BufReader<TcpStream>) -> std::io::Result<String> {
    let mut line = String::new();
    reader.by_ref().take(MAX_LINE).read_line(&mut line)?;
    if line.len() as u64 >= MAX_LINE && !line.ends_with('\n') {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "line too long"));
    }
    Ok(line)
}

/// Whether a caller has to prove it holds the sync key before it is told anything. It does when
/// no device is paired. Devices running a MyDay from before proofs existed cannot give one, so
/// with such devices paired it starts off and switches on,
/// for good, the moment every other device heard from in the last 90 days has given one.
/// `proved` is the device whose proof was just checked, if any.
#[cfg(desktop)]
fn auth_required(conn: &Connection, proved: Option<&str>, now: i64) -> bool {
    if myday::setting(conn, "sync_auth_required").as_deref() == Some("1") {
        return true;
    }
    if let Some(device) = proved {
        let _ = myday::set_setting(conn, &format!("sync_proved:{device}"), &now.to_string());
    }
    let me = myday::device_id(conn);
    let recent: Vec<String> = conn
        .prepare("SELECT id FROM devices WHERE id != ?1 AND COALESCE(last_seen, created_at) > ?2")
        .and_then(|mut s| s.query_map(params![me, now - 90 * 24 * 3600 * 1000], |r| r.get(0))?.collect())
        .unwrap_or_default();
    // No device to make room for (nothing paired yet, or none heard from in 90 days): only a
    // caller that proves the key is answered. A phone pairing now runs a MyDay that proves it.
    if recent.is_empty() {
        return true;
    }
    let all_can = recent.iter().all(|d| myday::setting(conn, &format!("sync_proved:{d}")).is_some());
    if all_can {
        let _ = myday::set_setting(conn, "sync_auth_required", "1");
    }
    // This request is still judged by the old rule when the switch flipped on it: the next one is not.
    false
}

/// One request as the sync log keeps it: what was asked, by which device when it proved the key,
/// and the status it got.
#[cfg(desktop)]
#[derive(Default)]
struct Served {
    ask: std::cell::RefCell<String>,
    from: std::cell::RefCell<Option<String>>,
    status: std::cell::Cell<u16>,
}

/// What a request asked for, in one of a few fixed shapes: the file name and anything else a
/// caller chose is left out, so a stranger on the network writes nothing of its own to the log
/// and a phone catching up on sixty files is one counted row.
#[cfg(desktop)]
fn ask_of(method: &str, path: &str) -> String {
    let m = if matches!(method, "GET" | "PUT") { method } else { "other" };
    let p = match path.split('?').next().unwrap_or("") {
        "/wait" => "/wait",
        "/files" => "/files",
        p if p.starts_with("/files/") => "/files/*",
        _ => "other",
    };
    format!("{m} {p}")
}

/// Answers one connection (`answer`) and writes it to the sync log: the caller's address, what
/// it asked and the status, so the Mac's side shows when a phone got through and when it did not.
#[cfg(desktop)]
fn handle(stream: TcpStream, db_path: &Path) -> std::io::Result<()> {
    let peer = stream.peer_addr().map(|a| a.ip().to_string()).unwrap_or_default();
    let served = Served::default();
    let result = answer(stream, db_path, &served);
    // A connection that asked nothing (opened and closed) is not a request.
    if !served.ask.borrow().is_empty() {
        if let Ok(c) = Connection::open(db_path) {
            let _ = c.busy_timeout(Duration::from_secs(2));
            let mut d = serde_json::json!({"peer": peer, "ask": *served.ask.borrow(), "status": served.status.get()});
            if let Some(from) = served.from.borrow().as_deref() {
                d["from"] = serde_json::json!(from);
            }
            log(&c, &myday::device_id(&c), crate::capture::now_ms(), "served", &d);
        }
    }
    result
}

#[cfg(desktop)]
fn answer(mut stream: TcpStream, db_path: &Path, served: &Served) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let line = request_line(&mut reader)?;
    let mut parts = line.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    if !method.is_empty() {
        *served.ask.borrow_mut() = ask_of(method, path);
    }
    let mut len = 0usize;
    let mut proof = String::new();
    let mut headers = 0;
    loop {
        let h = request_line(&mut reader)?;
        if h.trim().is_empty() {
            break;
        }
        headers += 1;
        if headers > MAX_HEADERS {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "too many headers"));
        }
        let Some((name, value)) = h.split_once(':') else { continue };
        match name.trim().to_lowercase().as_str() {
            "content-length" => len = value.trim().parse().unwrap_or(0),
            "x-myday-proof" => proof = value.trim().to_string(),
            _ => {}
        }
    }
    let respond = |s: &mut TcpStream, code: &str, body: &[u8]| {
        served.status.set(code.split(' ').next().and_then(|c| c.parse().ok()).unwrap_or(0));
        let head = format!("HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
        s.write_all(head.as_bytes()).and_then(|_| s.write_all(body))
    };
    // Reading is for devices that hold the key. (A file sent in proves itself: the key must open it.)
    if method == "GET" {
        let now = crate::capture::now_ms();
        let proved = key(db_path).check_lan_proof(&proof, method, path, now);
        *served.from.borrow_mut() = proved.clone();
        let required = crate::store::open(db_path).map(|c| auth_required(&c, proved.as_deref(), now)).unwrap_or(false);
        if proved.is_none() && required {
            return respond(&mut stream, "401 Unauthorized", b"");
        }
    }
    match (method, path) {
        // Long poll: answers as soon as this Mac has a change file newer than `after` (or after
        // 25 s), so a phone hears about new data at once instead of on its next round.
        ("GET", p) if p.starts_with("/wait") => {
            let after = p.split_once("after=").map(|x| x.1.to_string()).unwrap_or_default();
            let newest = || -> String {
                std::fs::read_dir(outbox(db_path)).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".myday")).max().unwrap_or_default()).unwrap_or_default()
            };
            let t0 = std::time::Instant::now();
            let mut n = newest();
            while n <= after && t0.elapsed() < Duration::from_secs(25) {
                std::thread::sleep(Duration::from_millis(500));
                n = newest();
            }
            respond(&mut stream, "200 OK", n.as_bytes())
        }
        ("GET", "/files") => {
            let mut names: Vec<String> = std::fs::read_dir(outbox(db_path)).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".myday")).collect()).unwrap_or_default();
            names.sort();
            respond(&mut stream, "200 OK", names.join("\n").as_bytes())
        }
        ("GET", p) if p.starts_with("/files/") => {
            let name = &p[7..];
            if !safe_file_name(name) {
                return respond(&mut stream, "400 Bad Request", b"");
            }
            match std::fs::read(outbox(db_path).join(name)) {
                Ok(b) => respond(&mut stream, "200 OK", &b),
                Err(_) => respond(&mut stream, "404 Not Found", b""),
            }
        }
        ("PUT", p) if p.starts_with("/files/") => {
            let name = p[7..].to_string();
            if !safe_file_name(&name) || len > MAX_FILE_BYTES as usize {
                return respond(&mut stream, "400 Bad Request", b"");
            }
            // Memory is taken as the bytes arrive, not for the size the sender claims.
            let mut body = Vec::with_capacity(len.min(64 * 1024));
            reader.by_ref().take(len as u64).read_to_end(&mut body)?;
            if body.len() != len || decrypt(&key(db_path), &name, &body).is_err() {
                return respond(&mut stream, "403 Forbidden", b"");
            }
            let d = inbox(db_path);
            let _ = std::fs::create_dir_all(&d);
            std::fs::write(d.join(&name), &body)?;
            INCOMING.store(true, Ordering::SeqCst);
            respond(&mut stream, "201 Created", b"")
        }
        _ => respond(&mut stream, "404 Not Found", b""),
    }
}

/// The largest change file a device takes or sends.
const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
/// The largest list of file names read from another device.
const MAX_LIST_BYTES: u64 = 1024 * 1024;

fn http_get(addr: &str, port: u16, path: &str, max: u64, db_path: &Path) -> Option<Vec<u8>> {
    http_get_timeout(addr, port, path, 15, max, db_path)
}

/// The header that proves, to the device asked, that this one holds the sync key.
fn proof_header(db_path: &Path, method: &str, path: &str) -> String {
    let device = Connection::open(db_path).ok().map(|c| myday::device_id(&c)).unwrap_or_default();
    format!("X-Myday-Proof: {}\r\n", key(db_path).lan_proof(&device, method, path, crate::capture::now_ms()))
}

/// A connection to `addr:port`. A Mac's Bonjour name (myday-xxxxxx.local.) resolves to a dozen
/// link-local IPv6 addresses before its one IPv4 address, and the Mac listens on IPv4 only: the
/// first address alone never answered (7 Dec). So IPv4 addresses go first, then at most two IPv6.
/// Whether an address belongs to a local network: private (10/8, 172.16/12, 192.168/16,
/// fd00::/8), link-local (169.254/16, fe80::/10) or this computer. Sync talks to nothing else, so
/// a pasted or stale address can never send it over the internet.
pub fn local_address(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_loopback(),
        std::net::IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            v6.is_loopback() || (first & 0xff00) == 0xfd00 || (first & 0xffc0) == 0xfe80 || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_private() || v4.is_link_local() || v4.is_loopback())
        }
    }
}

fn connect(addr: &str, port: u16) -> Option<TcpStream> {
    connect_why(addr, port).ok()
}

/// `connect`, saying why when it fails: the name gave no address, the address is not on a local
/// network, or nothing answered there (with the system's own words: refused, timed out, no
/// route to host). The sync log keeps it, since "can't reach your Mac" alone says nothing.
fn connect_why(addr: &str, port: u16) -> Result<TcpStream, String> {
    use std::net::ToSocketAddrs;
    let found: Vec<std::net::SocketAddr> = (addr, port).to_socket_addrs().map_err(|e| format!("no address for this name ({e})"))?.collect();
    // Only addresses on a local network (see `local_address`): never a public one.
    let all: Vec<&std::net::SocketAddr> = found.iter().filter(|a| local_address(a.ip())).collect();
    if all.is_empty() {
        return Err(if found.is_empty() { "no address for this name".into() } else { "not an address on a local network".into() });
    }
    let v4 = all.iter().filter(|a| a.is_ipv4());
    let v6 = all.iter().filter(|a| a.is_ipv6()).take(2);
    let mut why = String::new();
    for sa in v4.chain(v6) {
        match TcpStream::connect_timeout(sa, Duration::from_secs(3)) {
            Ok(s) => return Ok(s),
            Err(e) => why = format!("no answer ({e})"),
        }
    }
    Err(why)
}

/// A GET's body, or None when the answer is not a 200 or is larger than `max` bytes. The other
/// end is whatever answered on the local network: nothing it sends is trusted to be small.
fn http_get_timeout(addr: &str, port: u16, path: &str, secs: u64, max: u64, db_path: &Path) -> Option<Vec<u8>> {
    http_get_why(addr, port, path, secs, max, db_path).ok()
}

/// `http_get_timeout`, saying why when there is no body: see `connect_why`, or what it answered.
fn http_get_why(addr: &str, port: u16, path: &str, secs: u64, max: u64, db_path: &Path) -> Result<Vec<u8>, String> {
    let mut s = connect_why(addr, port)?;
    s.set_read_timeout(Some(Duration::from_secs(secs))).map_err(|e| e.to_string())?;
    write!(s, "GET {path} HTTP/1.1\r\nHost: {addr}\r\n{}Connection: close\r\n\r\n", proof_header(db_path, "GET", path)).map_err(|e| format!("the request was not sent ({e})"))?;
    // Headers are a few hundred bytes; one more than the limit tells "too large" from "exactly it".
    let limit = max + 16 * 1024;
    let mut buf = Vec::new();
    s.take(limit + 1).read_to_end(&mut buf).map_err(|e| format!("connected, then no full answer ({e})"))?;
    if buf.len() as u64 > limit {
        return Err("the answer was too large".into());
    }
    let split = buf.windows(4).position(|w| w == b"\r\n\r\n").ok_or("connected, then no answer")?;
    let head = String::from_utf8_lossy(&buf[..split]);
    if !head.starts_with("HTTP/1.1 200") {
        // The status only ("401 Unauthorized": this device's key is not the Mac's), never more of
        // what an unknown answerer sent.
        let status: String = head.lines().next().unwrap_or("").trim_start_matches("HTTP/1.1").trim().chars().filter(|c| c.is_ascii_alphanumeric() || *c == ' ').take(40).collect();
        return Err(format!("answered {status}"));
    }
    if (buf.len() - split - 4) as u64 > max {
        return Err("the answer was too large".into());
    }
    Ok(buf[split + 4..].to_vec())
}

/// Which of the names another device lists are worth fetching: real change file names only (see
/// `safe_file_name`), not ones already here, newest first, at most 60 a round.
fn names_to_fetch(list: &str, inbox: &Path) -> Vec<String> {
    let mut names: Vec<&str> = list.lines().map(str::trim).filter(|n| safe_file_name(n) && !inbox.join(n).exists()).collect();
    names.sort();
    names.dedup();
    names.into_iter().rev().take(60).map(String::from).collect()
}

/// Fetches the change files a device has that this one lacks: how many came, or why it did not
/// answer.
fn fetch_from(addr: &str, port: u16, db_path: &Path) -> Result<usize, String> {
    let list = http_get_why(addr, port, "/files", 15, MAX_LIST_BYTES, db_path)?;
    let d = inbox(db_path);
    let _ = std::fs::create_dir_all(&d);
    let k = key(db_path);
    let mut fetched = 0;
    // Newest first, a bounded number per round: a device that fell behind gets today's day
    // in the first round instead of replaying history in order.
    for name in names_to_fetch(&String::from_utf8_lossy(&list), &d) {
        let Some(b) = http_get(addr, port, &format!("/files/{name}"), MAX_FILE_BYTES, db_path) else { continue };
        // Only what this device's key opens is kept: anything else on the network that answers
        // as a peer can put nothing on disk.
        if decrypt(&k, &name, &b).is_err() {
            continue;
        }
        let tmp = d.join(format!(".{name}.tmp"));
        if std::fs::write(&tmp, &b).is_ok() && std::fs::rename(&tmp, d.join(&name)).is_ok() {
            fetched += 1;
        }
    }
    Ok(fetched)
}

/// Sends the Mac this device's change files it has not taken yet, oldest first. A file counts as
/// taken once the Mac answered 201; until then it is sent again next round. (`GET /files` lists
/// only the Mac's own files, so it cannot tell which of ours it has.) How many it took, or why
/// the Mac did not answer at all.
fn push_to(conn: &Connection, addr: &str, port: u16, db_path: &Path) -> Result<usize, String> {
    let list = http_get_why(addr, port, "/files", 15, MAX_LIST_BYTES, db_path)?;
    let theirs: Vec<String> = String::from_utf8_lossy(&list).lines().map(String::from).collect();
    let peer = format!("{addr}:{port}");
    let Ok(ours) = std::fs::read_dir(outbox(db_path)) else { return Ok(0) };
    let mut names: Vec<(String, PathBuf)> = ours.flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())).collect();
    names.sort();
    let mut pushed = 0;
    for (name, path) in names {
        if theirs.contains(&name) || !safe_file_name(&name) {
            continue;
        }
        let taken = conn.query_row("SELECT COUNT(*) FROM sync_pushed WHERE peer = ?1 AND name = ?2", params![peer, name], |r| r.get::<_, i64>(0)).unwrap_or(0) > 0;
        if taken {
            continue;
        }
        let Ok(body) = std::fs::read(&path) else { continue };
        let Some(mut s) = connect(addr, port) else { return Ok(pushed) };
        let _ = s.set_read_timeout(Some(Duration::from_secs(15)));
        let _ = write!(s, "PUT /files/{name} HTTP/1.1\r\nHost: {addr}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
        let _ = s.write_all(&body);
        let mut answer = Vec::new();
        let _ = s.take(4096).read_to_end(&mut answer);
        if answer.starts_with(b"HTTP/1.1 201") {
            let _ = conn.execute("INSERT OR IGNORE INTO sync_pushed (peer, name) VALUES (?1, ?2)", params![peer, name]);
            pushed += 1;
        }
    }
    Ok(pushed)
}

/// This Mac's IPv4 addresses on the local network.
pub fn lan_addrs() -> Vec<String> {
    let mut out = Vec::new();
    #[cfg(target_os = "macos")]
    for i in 0..8 {
        if let Ok(o) = std::process::Command::new("/usr/sbin/ipconfig").args(["getifaddr", &format!("en{i}")]).output() {
            let a = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !a.is_empty() && !out.contains(&a) {
                out.push(a);
            }
        }
    }
    out
}

/// The pairing QR code as an SVG, and the recovery phrase.
#[derive(Debug, Serialize)]
pub struct Pairing {
    pub qr_svg: String,
    pub phrase: String,
    pub fingerprint: String,
}

pub fn pairing(db_path: &Path, device_name: &str) -> Pairing {
    let k = key(db_path);
    let payload = k.qr_payload(device_name);
    let qr_svg = qrcode::QrCode::new(payload.as_bytes())
        .map(|c| c.render::<qrcode::render::svg::Color>().min_dimensions(220, 220).quiet_zone(true).build())
        .unwrap_or_default();
    Pairing { qr_svg, phrase: k.phrase(), fingerprint: k.fingerprint() }
}

/// Restores the key from a recovery phrase (after a reinstall, or to join another Mac's group).
pub fn restore(db_path: &Path, phrase: &str) -> Result<String, String> {
    let k = SyncKey::from_phrase(phrase).map_err(|e| e.to_string())?;
    let changed = key(db_path) != k;
    save_key(db_path, &k).map_err(|e| format!("The key could not be saved: {e}"))?;
    // Joining a group means syncing with it.
    open_lan();
    if changed {
        if let Ok(conn) = crate::store::open(db_path) {
            requeue(&conn, db_path);
        }
    }
    Ok(k.fingerprint())
}

/// After this device's key changed: the change files it wrote are sealed with the old key, so they
/// are deleted and everything still worth sharing is queued again, to be written under the new
/// key. Files from other devices waiting in the inbox go too (the new key does not open them),
/// and every device has to prove the new key before it is told anything.
pub fn requeue(conn: &Connection, db_path: &Path) {
    let _ = conn.execute_batch(SCHEMA);
    let me = myday::device_id(conn);
    let mine = |name: &str| parse_file_name(name).is_some_and(|(device, _)| device == me);
    let mut dirs = vec![(outbox(db_path), false), (inbox(db_path), false)];
    // In the cloud folder only this device's own files: the others belong to the other devices.
    dirs.extend(cloud_dir(conn).map(|d| (d, true)));
    for (dir, only_mine) in dirs {
        let Ok(list) = std::fs::read_dir(&dir) else { continue };
        for e in list.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(".myday") && (!only_mine || mine(&name)) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let _ = conn.execute("DELETE FROM changes WHERE data = 'null'", []);
    let _ = conn.execute("UPDATE changes SET file_seq = NULL", []);
    let _ = conn.execute("DELETE FROM sync_pushed", []);
    let _ = conn.execute("DELETE FROM settings WHERE key LIKE 'sync_proved:%'", []);
}

/// Makes a new sync key, for when a device that holds the old one is lost, sold or no longer
/// trusted. From then on that device can read nothing this one writes. Every device you keep has
/// to be paired again (the pairing code and the recovery phrase change with the key). What was
/// already delivered under the old key stays readable to whoever holds it: this cuts off the
/// future, not the past. Returns the new key's fingerprint.
pub fn reset_key(conn: &Connection, db_path: &Path) -> Result<String, String> {
    let k = SyncKey::generate();
    save_key(db_path, &k).map_err(|e| format!("The new key could not be saved: {e}"))?;
    requeue(conn, db_path);
    Ok(k.fingerprint())
}

#[allow(dead_code)]
pub fn file_for(device: &str, seq: u64) -> String {
    file_name(device, seq)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_only_talks_to_local_network_addresses() {
        for a in ["10.0.0.5", "172.20.1.1", "192.168.0.36", "169.254.3.4", "127.0.0.1", "fd12::1", "fe80::1", "::1"] {
            assert!(local_address(a.parse().unwrap()), "{a}");
        }
        for a in ["8.8.8.8", "172.32.0.1", "100.64.0.1", "2001:4860::8888"] {
            assert!(!local_address(a.parse().unwrap()), "{a}");
        }
        assert!(connect("8.8.8.8", 47821).is_none());
    }

    #[test]
    fn peer_lists_parse_and_round_trip_through_the_setting() {
        let found = parse_peers(["192.168.0.36:47821", " myday-1a2b3c.local.:47821 ", "", "no-port", "x:0", "y:99999", "192.168.0.36:47821"]);
        assert_eq!(found, vec![("192.168.0.36".to_string(), 47821), ("myday-1a2b3c.local.".to_string(), 47821)]);
        let kept = peers_setting(&found);
        assert_eq!(kept, "192.168.0.36:47821,myday-1a2b3c.local.:47821");
        assert_eq!(parse_peers(kept.split(',')), found);
        assert!(parse_peers("".split(',')).is_empty());
    }

    #[test]
    fn a_phone_that_reaches_no_mac_says_where_it_looked_and_why() {
        let old = vec![("192.168.0.34".to_string(), 47821)];
        assert_eq!(reach_problem(&old, true, Some("Local Network is off"), &[]), None);
        assert_eq!(reach_problem(&old, false, None, &[]).as_deref(), Some("Can't reach your Mac at 192.168.0.34."));
        assert_eq!(
            reach_problem(&old, false, Some("Turn on Local Network for MyDay."), &[]).as_deref(),
            Some("Can't reach your Mac at 192.168.0.34. Turn on Local Network for MyDay.")
        );
        let two = vec![("192.168.0.34".to_string(), 47821), ("myday-1a2b3c.local.".to_string(), 47821)];
        assert_eq!(reach_problem(&two, false, Some("  "), &[]).as_deref(), Some("Can't reach your Mac at 192.168.0.34 or myday-1a2b3c.local."));
        // Nothing to try: only a failed look for the Mac is worth saying (else it is not paired
        // over Wi-Fi at all).
        assert_eq!(reach_problem(&[], false, None, &[]), None);
        assert_eq!(reach_problem(&[], false, Some("Turn on Local Network for MyDay."), &[]).as_deref(), Some("Turn on Local Network for MyDay."));
    }

    #[test]
    fn a_phone_that_reaches_no_mac_says_what_to_do_from_the_system_reason() {
        let old = vec![("192.168.0.34".to_string(), 47821)];
        let why = |w: &str| vec![format!("192.168.0.34: no answer ({w})")];
        // 8 Dec: Local Network blocked, Bonjour silent, every connect "No route to host".
        let blocked = reach_problem(&old, false, None, &why("No route to host (os error 65)")).unwrap();
        assert!(blocked.starts_with("Can't reach your Mac at 192.168.0.34. iOS is most likely blocking MyDay"), "{blocked}");
        assert!(blocked.contains("Local Network"), "{blocked}");
        assert!(reach_advice(&why("Connection refused (os error 61)")).unwrap().contains("not running"));
        assert!(reach_advice(&why("Operation timed out (os error 60)")).unwrap().contains("asleep"));
        assert!(reach_advice(&why("Host is down (os error 64)")).unwrap().contains("asleep"));
        // Local Network wins over the others: it is the one the person can fix on the phone.
        let mixed = vec!["a: no answer (Operation timed out (os error 60))".to_string(), "b: no answer (No route to host (os error 65))".to_string()];
        assert!(reach_advice(&mixed).unwrap().contains("Local Network"));
        // A Bonjour error is more specific than a guess, and an unclear reason adds nothing.
        assert_eq!(reach_problem(&old, false, Some("Bonjour says no."), &why("No route to host (os error 65)")).as_deref(), Some("Can't reach your Mac at 192.168.0.34. Bonjour says no."));
        assert_eq!(reach_problem(&old, false, None, &why("answered 401 Unauthorized")).as_deref(), Some("Can't reach your Mac at 192.168.0.34."));
        // os error 650 is not 65.
        assert_eq!(reach_advice(&why("something (os error 650)")), None);
    }

    #[test]
    fn a_real_refused_connection_reads_as_mac_not_running() {
        // A port nothing listens on: the system's own words, as connect_why keeps them.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let e = connect_why("127.0.0.1", port).err().unwrap();
        assert!(reach_advice(&[format!("127.0.0.1: {e}")]).unwrap().contains("not running"), "{e}");
    }

    #[test]
    fn a_name_with_ipv6_first_still_reaches_an_ipv4_only_server() {
        // Like the Mac's Bonjour name: "localhost" gives ::1 before 127.0.0.1, and this server
        // listens on IPv4 only, as the Mac's does.
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        assert!(connect("localhost", port).is_some());
        assert!(connect("127.0.0.1", port).is_some());
    }

    #[test]
    fn fetch_and_push_tell_a_mac_that_does_not_answer() {
        let dir = std::env::temp_dir().join(format!("myday-sync-reach-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("myday.sqlite");
        let conn = crate::store::open(&db).unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        // A port nothing listens on any more.
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert!(fetch_from("127.0.0.1", port, &db).is_err());
        assert!(push_to(&conn, "127.0.0.1", port, &db).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The sync log's rows, oldest first: (device, what, detail, times, at, until).
    fn log_rows(conn: &Connection) -> Vec<(String, String, serde_json::Value, i64, i64, i64)> {
        conn.prepare("SELECT device, what, detail, times, at, until FROM sync_log ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, serde_json::from_str(&r.get::<_, String>(2)?).unwrap(), r.get(3)?, r.get(4)?, r.get(5)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn the_sync_log_keeps_only_the_newest_500_rows() {
        let conn = Connection::open_in_memory().unwrap();
        // No table yet, as on a database from before the log: the first row makes it.
        for i in 0..520i64 {
            log(&conn, "mac-1", 1_000 + i, "round", &serde_json::json!({"n": i}));
        }
        let rows = log_rows(&conn);
        assert_eq!(rows.len() as i64, LOG_ROWS);
        assert_eq!(rows.first().unwrap().2["n"], 20, "the oldest twenty are gone");
        assert_eq!(rows.last().unwrap().2["n"], 519);
    }

    #[test]
    fn the_same_thing_again_soon_is_counted_not_written_again() {
        let conn = Connection::open_in_memory().unwrap();
        let quiet = serde_json::json!({"trigger": "timer", "reached": true});
        let t = 1_796_700_000_000i64;
        // A round a minute for an hour, with one that failed in the middle.
        for m in 0..60 {
            if m == 30 {
                log(&conn, "mac-1", t + m * 60_000, "round", &serde_json::json!({"trigger": "timer", "reached": false}));
            } else {
                log(&conn, "mac-1", t + m * 60_000, "round", &quiet);
            }
        }
        let rows = log_rows(&conn);
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!((rows[0].3, rows[0].4, rows[0].5), (59, t, t + 59 * 60_000));
        assert_eq!((rows[1].2["reached"].as_bool(), rows[1].3, rows[1].4), (Some(false), 1, t + 30 * 60_000));
        // Not heard from for longer than ten minutes: a new row, so the silence shows as a gap.
        log(&conn, "mac-1", t + 80 * 60_000, "round", &quiet);
        // Another device, or another kind of row, is never counted on this one.
        log(&conn, "iphone-1", t + 80 * 60_000, "round", &quiet);
        log(&conn, "mac-1", t + 80 * 60_000, "served", &quiet);
        let rows = log_rows(&conn);
        assert_eq!(rows.len(), 5);
        assert_eq!((rows[2].3, rows[2].4), (1, t + 80 * 60_000));
    }

    #[test]
    fn a_round_that_reaches_no_mac_records_where_it_looked_and_why() {
        let dir = std::env::temp_dir().join(format!("myday-sync-log-round-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("myday.sqlite");
        let conn = crate::store::open(&db).unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        // A port nothing listens on any more, and an address that is not on a local network.
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let tried = vec![("127.0.0.1".to_string(), port), ("8.8.8.8".to_string(), 47821)];
        let r = reach(&conn, &tried, &db);
        assert!(!r.reached);
        assert_eq!(r.why.len(), 2, "one reason for each address, said once: {:?}", r.why);
        assert!(r.why[0].starts_with("127.0.0.1: no answer ("), "{:?}", r.why);
        assert_eq!(r.why[1], "8.8.8.8: not an address on a local network");
        log(&conn, "iphone-1", 5_000, "round", &round_detail("nudge", false, &tried, &r, Some("Turn on Local Network for MyDay."), 1, 0));
        let rows = log_rows(&conn);
        let d = &rows[0].2;
        assert_eq!((rows[0].0.as_str(), rows[0].1.as_str(), rows[0].4), ("iphone-1", "round", 5_000));
        assert_eq!(d["trigger"], "nudge");
        assert_eq!(d["reached"], false);
        assert_eq!(d["peers"], serde_json::json!([format!("127.0.0.1:{port}"), "8.8.8.8:47821"]));
        assert_eq!(d["why"].as_array().unwrap().len(), 2);
        assert_eq!(d["browse"], "Turn on Local Network for MyDay.");
        assert_eq!((d["sent"].as_i64(), d["pushed"].as_i64(), d["fetched"].as_i64(), d["received"].as_i64()), (Some(1), Some(0), Some(0), Some(0)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(desktop)]
    #[test]
    fn the_mac_logs_each_request_it_answers() {
        let dir = std::env::temp_dir().join(format!("myday-sync-log-served-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (mac, phone, other) = (dir.join("mac").join("myday.sqlite"), dir.join("phone").join("myday.sqlite"), dir.join("other").join("myday.sqlite"));
        for d in [&mac, &phone, &other] {
            std::fs::create_dir_all(d.parent().unwrap()).unwrap();
        }
        let conn = crate::store::open(&mac).unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        save_key(&phone, &key(&mac)).unwrap();
        let pc = crate::store::open(&phone).unwrap();
        pc.execute_batch(SCHEMA).unwrap();
        crate::store::open(&other).unwrap();
        record(&pc, "rule", Some("x"), &serde_json::json!({}));
        flush(&pc, &phone).unwrap().unwrap();
        let port = serve(mac.clone()).unwrap();
        // A phone's round, twice, then a stranger with another key.
        for _ in 0..2 {
            assert_eq!(fetch_from("127.0.0.1", port, &phone), Ok(0));
            push_to(&pc, "127.0.0.1", port, &phone).unwrap();
        }
        assert_eq!(fetch_from("127.0.0.1", port, &other), Err("answered 401 Unauthorized".to_string()));
        // The row is written after the answer is sent: give the last one a moment.
        let mut rows = Vec::new();
        for _ in 0..40 {
            rows = log_rows(&conn);
            if rows.iter().any(|r| r.2["status"] == 401) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let me = myday::device_id(&conn);
        assert!(rows.iter().all(|r| r.0 == me && r.1 == "served" && r.2["peer"] == "127.0.0.1"), "{rows:?}");
        let got = |ask: &str, status: u16| rows.iter().find(|r| r.2["ask"] == ask && r.2["status"] == status).map(|r| (r.3, r.2["from"].as_str().map(String::from)));
        // Four lists (a fetch and a push each round) on one row, from the phone that proved the key.
        assert_eq!(got("GET /files", 200), Some((4, Some(myday::device_id(&pc)))));
        // The file itself, by no name: taken once, since the phone does not send it again.
        assert_eq!(got("PUT /files/*", 201), Some((1, None)));
        assert_eq!(got("GET /files", 401), Some((1, None)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_phone_hands_the_mac_the_rounds_that_did_not_reach_it() {
        let dir = std::env::temp_dir().join(format!("myday-sync-log-hand-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (mac, phone) = (dir.join("mac").join("myday.sqlite"), dir.join("phone").join("myday.sqlite"));
        for d in [&mac, &phone] {
            std::fs::create_dir_all(d.parent().unwrap()).unwrap();
        }
        let mc = crate::store::open(&mac).unwrap();
        save_key(&phone, &key(&mac)).unwrap();
        let pc = crate::store::open(&phone).unwrap();
        pc.execute_batch(SCHEMA).unwrap();
        let me = myday::device_id(&pc);
        let t = 1_796_700_000_000i64;
        let min = 60_000;
        let ok = serde_json::json!({"trigger": "nudge", "reached": true});
        let failed = serde_json::json!({"trigger": "nudge", "reached": false, "why": ["192.168.0.34: no answer (No route to host (os error 65))"]});
        let wake = |reason: &str, round: &str| serde_json::json!({"reason": reason, "background": true, "round": round});
        // In reach in the morning: nothing to hand over.
        log(&pc, &me, t, "wake", &wake("health", "done"));
        log(&pc, &me, t, "round", &ok);
        assert!(!hand_over(&pc, &me));
        // Then three rounds that reached nobody, each after a wake, and back in reach.
        for m in [60, 62, 64] {
            log(&pc, &me, t + m * min, "wake", &wake("visit", "not done in 20 s"));
            log(&pc, &me, t + m * min, "round", &failed);
        }
        log(&pc, &me, t + 400 * min, "round", &ok);
        assert!(hand_over(&pc, &me));
        assert!(!hand_over(&pc, &me), "handed once");
        // The change travels as any other does, and the Mac keeps the rows under the phone's id.
        let name = flush(&pc, &phone).unwrap().unwrap();
        std::fs::create_dir_all(inbox(&mac)).unwrap();
        std::fs::copy(outbox(&phone).join(&name), inbox(&mac).join(&name)).unwrap();
        import(&mc, &mac).unwrap();
        let rows = log_rows(&mc);
        assert_eq!(rows.len(), 2, "the failed rounds and their wakes, not the good ones: {rows:?}");
        assert!(rows.iter().all(|r| r.0 == me));
        let round = rows.iter().find(|r| r.1 == "round").unwrap();
        assert_eq!((round.3, round.4, round.5), (3, t + 60 * min, t + 64 * min));
        assert_eq!(round.2["why"][0], "192.168.0.34: no answer (No route to host (os error 65))");
        let woke = rows.iter().find(|r| r.1 == "wake").unwrap();
        assert_eq!((woke.2["reason"].as_str(), woke.2["round"].as_str(), woke.3), (Some("visit"), Some("not done in 20 s"), 3));
        // A Mac from before the log is handed a kind it does not know: it skips it, no error.
        let unknown = Change { id: "u1".into(), device_id: me.clone(), at: t, kind: "a_kind_from_a_newer_myday".into(), target: None, data: serde_json::json!({"rows": []}) };
        assert_eq!(apply_change(&mc, &unknown).unwrap(), false);
        // Rows a caller made up (another kind of row, or a huge one) are not kept.
        take_log(&mc, &me, &serde_json::json!([{"at": 1, "what": "served", "detail": {}}, {"at": 2, "what": "round", "detail": "x".repeat(5000)}])).unwrap();
        assert_eq!(log_rows(&mc).len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_health_read_is_logged_with_what_asked_for_it_and_what_was_new() {
        let saved: Vec<String> = ["health.sleep", "health.sleep", "health.steps", "place.visit"].iter().map(|s| s.to_string()).collect();
        assert_eq!(health_detail("unlock", false, None, &saved), serde_json::json!({"wake": "unlock", "read": "ok", "new": {"sleep": 2, "steps": 1}}));
        // Nothing new, or a read the lock refused: no count at all, so the same read again is
        // counted on one row.
        assert_eq!(health_detail("timer", false, None, &[]), serde_json::json!({"wake": "timer", "read": "ok"}));
        assert_eq!(health_detail("health", true, None, &[]), serde_json::json!({"wake": "health", "read": "locked"}));
        let failed = health_detail("pull", false, Some(&"x".repeat(900)), &[]);
        assert_eq!((failed["read"].as_str(), failed["why"].as_str().map(str::len)), (Some("failed"), Some(200)));
    }

    #[test]
    fn a_night_health_held_behind_the_lock_shows_on_the_mac_with_the_read_that_got_it() {
        let dir = std::env::temp_dir().join(format!("myday-sync-log-health-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (mac, phone) = (dir.join("mac").join("myday.sqlite"), dir.join("phone").join("myday.sqlite"));
        for d in [&mac, &phone] {
            std::fs::create_dir_all(d.parent().unwrap()).unwrap();
        }
        let mc = crate::store::open(&mac).unwrap();
        save_key(&phone, &key(&mac)).unwrap();
        let pc = crate::store::open(&phone).unwrap();
        pc.execute_batch(SCHEMA).unwrap();
        let me = myday::device_id(&pc);
        let t = 1_796_700_000_000i64;
        let min = 60_000;
        let ok = serde_json::json!({"trigger": "nudge", "reached": true});
        let wake = |reason: &str| serde_json::json!({"reason": reason, "background": true, "round": "done"});
        let carry = |name: String| {
            std::fs::create_dir_all(inbox(&mac)).unwrap();
            std::fs::copy(outbox(&phone).join(&name), inbox(&mac).join(&name)).unwrap();
            import(&mc, &mac).unwrap();
        };
        // A visit wakes the phone in a pocket: Health is locked, as it always is there. Not news.
        log(&pc, &me, t, "health", &health_detail("visit", true, None, &[]));
        log(&pc, &me, t, "wake", &wake("visit"));
        // So does the hourly wake on new steps: a locked read there is the ordinary case too.
        log(&pc, &me, t + min, "health", &health_detail("steps", true, None, &[]));
        log(&pc, &me, t + min, "wake", &wake("steps"));
        log(&pc, &me, t, "round", &ok);
        assert!(!hand_over(&pc, &me));
        // Health wakes the phone for a new night while it is locked: the read gets nothing.
        log(&pc, &me, t + 60 * min, "health", &health_detail("health", true, None, &[]));
        log(&pc, &me, t + 60 * min, "wake", &wake("health"));
        log(&pc, &me, t + 60 * min, "round", &ok);
        assert!(hand_over(&pc, &me));
        carry(flush(&pc, &phone).unwrap().unwrap());
        let rows = log_rows(&mc);
        assert_eq!(rows.len(), 2, "the locked read and its wake, not the visit an hour before: {rows:?}");
        let read = rows.iter().find(|r| r.1 == "health").unwrap();
        assert_eq!((read.0.as_str(), read.2["wake"].as_str(), read.2["read"].as_str(), read.4), (me.as_str(), Some("health"), Some("locked"), t + 60 * min));
        // The phone is unlocked a few seconds later, while the app still runs: the read is made
        // again and brings the night. The Mac hears of that read too.
        let night: Vec<String> = vec!["health.sleep".to_string(); 3];
        log(&pc, &me, t + 61 * min, "health", &health_detail("unlock", false, None, &night));
        log(&pc, &me, t + 61 * min, "wake", &wake("unlock"));
        log(&pc, &me, t + 61 * min, "round", &ok);
        assert!(hand_over(&pc, &me));
        assert!(!hand_over(&pc, &me), "handed once");
        carry(flush(&pc, &phone).unwrap().unwrap());
        let rows = log_rows(&mc);
        let again = rows.iter().find(|r| r.1 == "health" && r.2["wake"] == "unlock").unwrap();
        assert_eq!((again.2["read"].as_str(), again.2["new"]["sleep"].as_i64(), again.4), (Some("ok"), Some(3), t + 61 * min));
        assert!(rows.iter().any(|r| r.1 == "wake" && r.2["reason"] == "unlock"), "{rows:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn todays_mac_view_carries_the_quick_check_its_count_comes_from() {
        let dir = std::env::temp_dir().join(format!("myday-sync-qc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::store::open(&dir.join("myday.sqlite")).unwrap();
        let today = myday::day_bounds("2026-11-20").unwrap().0;
        let now = today + 20 * 3_600_000;
        conn.execute(
            "INSERT INTO sessions (bundle_id, app_name, title, domain, started_at, ended_at, estimated) VALUES ('com.google.Chrome', 'Chrome', 'x', 'mystery-site.example', ?1, ?2, 0)",
            params![today + 11 * 3_600_000, today + 11 * 3_600_000 + 20 * 60_000],
        )
        .unwrap();
        publish_days(&conn, now);
        let json: String = conn.query_row("SELECT data FROM changes WHERE kind = 'day' AND target = 'day:2026-11-20'", [], |r| r.get(0)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        let q: myday::QuickCheckView = serde_json::from_value(v["quick_check"].clone()).unwrap();
        assert_eq!(q.questions.len(), 1);
        assert_eq!(v["unsure_blocks"].as_u64(), Some(q.questions.len() as u64));
        assert!(!q.questions[0].window_ids.is_empty(), "the phone answers with the Mac's window ids");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compact_drops_files_that_hold_only_superseded_days() {
        let dir = std::env::temp_dir().join(format!("myday-sync-compact-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("myday.sqlite");
        let conn = crate::store::open(&db).unwrap();
        record(&conn, "day", Some("2026-12-14"), &serde_json::json!({"v": 1}));
        let a = flush(&conn, &db).unwrap().unwrap();
        record(&conn, "day", Some("2026-12-14"), &serde_json::json!({"v": 2}));
        record(&conn, "rule", Some("r"), &serde_json::json!({"n": 1}));
        let b = flush(&conn, &db).unwrap().unwrap();
        // A held only the first copy of the day: gone. B holds the newest copy.
        assert!(!outbox(&db).join(&a).exists());
        assert!(outbox(&db).join(&b).exists());
        record(&conn, "day", Some("2026-12-14"), &serde_json::json!({"v": 3}));
        let c = flush(&conn, &db).unwrap().unwrap();
        // B's day is superseded now, but its rule still matters: B stays.
        assert!(outbox(&db).join(&b).exists());
        assert!(outbox(&db).join(&c).exists());
        let live: Vec<String> = conn.prepare("SELECT data FROM changes WHERE kind = 'day' ORDER BY seq").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(live, vec!["null".to_string(), "null".to_string(), r#"{"v":3}"#.to_string()]);
        // The lookups compact makes go through indexes, not a scan of every change.
        let plan: Vec<String> = conn
            .prepare("EXPLAIN QUERY PLAN SELECT EXISTS (SELECT 1 FROM changes WHERE file_seq = 1 AND data != 'null')")
            .unwrap()
            .query_map([], |r| r.get(3))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(plan.iter().any(|p| p.contains("changes_by_file")), "{plan:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_key_cuts_off_the_old_one_and_queues_everything_again() {
        let dir = std::env::temp_dir().join(format!("myday-sync-reset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("myday.sqlite");
        let conn = crate::store::open(&db).unwrap();
        let old = key(&db);
        record(&conn, "rule", Some("x"), &serde_json::json!({"n": 1}));
        let first = flush(&conn, &db).unwrap().unwrap();
        let sealed = std::fs::read(outbox(&db).join(&first)).unwrap();
        assert!(decrypt(&old, &first, &sealed).is_ok());
        std::fs::create_dir_all(inbox(&db)).unwrap();
        std::fs::write(inbox(&db).join("iphone-aa-0000000001.myday"), b"sealed with the old key").unwrap();
        myday::set_setting(&conn, "sync_proved:iphone-aa", "1").unwrap();

        let fingerprint = reset_key(&conn, &db).unwrap();
        let new = key(&db);
        assert_ne!(new, old);
        assert_eq!(fingerprint, new.fingerprint());
        // Nothing sealed with the old key is left to hand out or to try again.
        assert!(!outbox(&db).join(&first).exists());
        assert!(std::fs::read_dir(inbox(&db)).unwrap().next().is_none());
        assert!(myday::setting(&conn, "sync_proved:iphone-aa").is_none());
        // The same change goes out again, under a new name, and only the new key opens it.
        let second = flush(&conn, &db).unwrap().unwrap();
        assert_ne!(second, first);
        let sealed = std::fs::read(outbox(&db).join(&second)).unwrap();
        assert!(decrypt(&old, &second, &sealed).is_err());
        assert_eq!(decrypt(&new, &second, &sealed).unwrap().changes.len(), 1);
        // The recovery phrase follows the key.
        assert_ne!(old.phrase(), new.phrase());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_key_file_is_left_alone_and_sync_says_so() {
        let dir = std::env::temp_dir().join(format!("myday-sync-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("myday.sqlite");
        // No file yet: a key is made, saved for this user only, and read back the same.
        let k = key(&db);
        assert_eq!(key(&db), k);
        assert_eq!(std::fs::read(key_path(&db)).unwrap().len(), 32);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(key_path(&db)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // A write cut short: the file stays as it is, the key in use opens nothing of the old one's.
        std::fs::write(key_path(&db), b"half a key").unwrap();
        let stand_in = key(&db);
        assert_ne!(stand_in, k);
        assert_eq!(key(&db), stand_in, "the same stand-in for the whole run");
        assert_eq!(std::fs::read(key_path(&db)).unwrap(), b"half a key");
        assert!(key_problem().is_some_and(|p| p.contains("recovery phrase")));
        // The recovery phrase puts the real key back.
        assert_eq!(restore(&db, &k.phrase()).unwrap(), k.fingerprint());
        assert_eq!(key(&db), k);
        assert!(key_problem().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(desktop)]
    #[test]
    fn the_lan_server_asks_for_proof_once_every_paired_device_can_give_one() {
        let dir = std::env::temp_dir().join(format!("myday-sync-lan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("myday.sqlite");
        let conn = crate::store::open(&db).unwrap();
        let now = crate::capture::now_ms();
        // No other device yet: there is nobody to make room for, so proof is required, but the
        // switch for good stays off (an older phone paired later still gets in until it updates).
        assert!(auth_required(&conn, None, now));
        assert!(myday::setting(&conn, "sync_auth_required").is_none());
        // Two paired phones, one on an older MyDay that cannot prove the key yet.
        for id in ["iphone-new", "iphone-old"] {
            conn.execute("INSERT INTO devices (id, kind, name, created_at, last_seen) VALUES (?1, 'iphone', 'iPhone', ?2, ?2)", params![id, now]).unwrap();
        }
        assert!(!auth_required(&conn, Some("iphone-new"), now));
        assert!(!auth_required(&conn, None, now), "the older phone still gets in");
        // It updates and proves the key: from the next request on, proof is required for good.
        assert!(!auth_required(&conn, Some("iphone-old"), now));
        assert!(auth_required(&conn, None, now));
        assert!(auth_required(&conn, Some("iphone-new"), now));

        // End to end over the loopback: with the key a list comes back, without it nothing does.
        std::fs::create_dir_all(outbox(&db)).unwrap();
        std::fs::write(outbox(&db).join("mac-aa-0000000001.myday"), b"x").unwrap();
        let port = serve(db.clone()).unwrap();
        let list = http_get("127.0.0.1", port, "/files", MAX_LIST_BYTES, &db).unwrap();
        assert_eq!(String::from_utf8_lossy(&list), "mac-aa-0000000001.myday");
        let other = dir.join("other").join("myday.sqlite");
        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        crate::store::open(&other).unwrap();
        assert!(http_get("127.0.0.1", port, "/files", MAX_LIST_BYTES, &other).is_none(), "another key proves nothing");
        // A request line that never ends is dropped, not read into memory.
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let _ = s.write_all(&vec![b'A'; 64 * 1024]);
        let mut answer = Vec::new();
        let _ = s.read_to_end(&mut answer);
        assert!(answer.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_phone_sends_each_file_once_the_mac_took_it() {
        let dir = std::env::temp_dir().join(format!("myday-sync-push-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (mac, phone) = (dir.join("mac").join("myday.sqlite"), dir.join("phone").join("myday.sqlite"));
        for d in [&mac, &phone] {
            std::fs::create_dir_all(d.parent().unwrap()).unwrap();
        }
        crate::store::open(&mac).unwrap();
        save_key(&phone, &key(&mac)).unwrap();
        let conn = crate::store::open(&phone).unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        record(&conn, "rule", Some("x"), &serde_json::json!({}));
        let name = flush(&conn, &phone).unwrap().unwrap();
        let port = serve(mac.clone()).unwrap();
        push_to(&conn, "127.0.0.1", port, &phone).unwrap();
        assert!(inbox(&mac).join(&name).exists(), "the Mac got the file");
        // The Mac has it (its inbox is emptied here to see what comes next): not sent again.
        std::fs::remove_file(inbox(&mac).join(&name)).unwrap();
        push_to(&conn, "127.0.0.1", port, &phone).unwrap();
        assert!(!inbox(&mac).join(&name).exists());
        // A Mac at another address has not taken it yet.
        conn.execute("DELETE FROM sync_pushed", []).unwrap();
        push_to(&conn, "127.0.0.1", port, &phone).unwrap();
        assert!(inbox(&mac).join(&name).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_from_another_device_cannot_leave_the_inbox() {
        let dir = std::env::temp_dir().join(format!("myday-sync-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mac-aa-0000000001.myday"), b"x").unwrap();
        let list = "mac-aa-0000000001.myday\nmac-aa-0000000002.myday\n../../evil-0000000003.myday\n/tmp/evil-0000000004.myday\n.mac-aa-0000000005.myday\nmac-aa-0000000006.myday\r\nnot a file\n";
        // Already here, or not a plain change file name: skipped. Newest first.
        assert_eq!(names_to_fetch(list, &dir), vec!["mac-aa-0000000006.myday", "mac-aa-0000000002.myday"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_phone_file_round_trips_into_events() {
        let dir = std::env::temp_dir().join(format!("myday-sync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("myday.sqlite");
        let conn = crate::store::open(&db).unwrap();
        let k = key(&db);
        let ev = Event { id: "iphone-1:sleep:1".into(), device_id: "iphone-1".into(), kind: "health.sleep".into(), start: 1, end: 2, ..Default::default() };
        let file = ChangeFile {
            v: 1,
            device_id: "iphone-1".into(),
            seq: 1,
            created: 5,
            changes: vec![
                Change { id: "c1".into(), device_id: "iphone-1".into(), at: 1, kind: "event".into(), target: None, data: serde_json::to_value(&ev).unwrap() },
                Change { id: "c2".into(), device_id: "iphone-1".into(), at: 1, kind: "device".into(), target: None, data: serde_json::json!({"name": "Ayadi's iPhone", "kind": "iphone"}) },
            ],
        };
        std::fs::create_dir_all(inbox(&db)).unwrap();
        std::fs::write(inbox(&db).join(file.file_name()), encrypt(&k, &file)).unwrap();
        let r = import(&conn, &db).unwrap();
        assert_eq!((r.files, r.changes, r.events), (1, 2, 1));
        // Again: nothing new.
        assert_eq!(import(&conn, &db).unwrap().files, 0);
        assert_eq!(myday::events(&conn, 0, 10).unwrap().len(), 1);
        // A fix from another device is applied but not sent back (no echo loop).
        let fix = ChangeFile { v: 1, device_id: "iphone-1".into(), seq: 2, created: 6, changes: vec![Change { id: "c3".into(), device_id: "iphone-1".into(), at: 2, kind: "fix".into(), target: None, data: serde_json::json!({"start": 0, "end": 10, "category": "play", "windows": [[0, 5], [6, 10]]}) }] };
        std::fs::write(inbox(&db).join(fix.file_name()), encrypt(&k, &fix)).unwrap();
        import(&conn, &db).unwrap();
        let echoed: i64 = conn.query_row("SELECT COUNT(*) FROM changes WHERE kind = 'fix'", [], |r| r.get(0)).unwrap();
        assert_eq!(echoed, 0);
        assert_eq!(myday::overrides(&conn, 0, 20).unwrap().len(), 2);
        record(&conn, "rule", Some("x"), &serde_json::json!({}));
        let name = flush(&conn, &db).unwrap().unwrap();
        assert!(outbox(&db).join(&name).exists());
        assert!(flush(&conn, &db).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_late_old_file_does_not_move_last_seen_back() {
        let dir = std::env::temp_dir().join(format!("myday-sync-seen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("myday.sqlite");
        let conn = crate::store::open(&db).unwrap();
        let k = key(&db);
        std::fs::create_dir_all(inbox(&db)).unwrap();
        let put = |seq: u64, created: i64, at: i64| {
            let ev = Event { id: format!("iphone-1:e{seq}"), device_id: "iphone-1".into(), kind: "health.sleep".into(), start: 1, end: 2, ..Default::default() };
            let mut changes = vec![Change { id: format!("c{seq}"), device_id: "iphone-1".into(), at, kind: "event".into(), target: None, data: serde_json::to_value(&ev).unwrap() }];
            if seq == 1 {
                changes.push(Change { id: "dev".into(), device_id: "iphone-1".into(), at, kind: "device".into(), target: None, data: serde_json::json!({"name": "iPhone", "kind": "iphone"}) });
            }
            let f = ChangeFile { v: 1, device_id: "iphone-1".into(), seq, created, changes };
            std::fs::write(inbox(&db).join(f.file_name()), encrypt(&k, &f)).unwrap();
        };
        let seen = || conn.query_row("SELECT last_seen FROM devices WHERE id = 'iphone-1'", [], |r| r.get::<_, i64>(0)).unwrap();
        put(2, 2_000, 1_900);
        import(&conn, &db).unwrap();
        assert_eq!(seen(), 2_000);
        // An older file, carrying the phone's first announcement, read after the newer one.
        put(1, 1_000, 900);
        import(&conn, &db).unwrap();
        assert_eq!(seen(), 2_000);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
