//! The local SQLite database. Plain tables, plain names, Unix milliseconds, so the file can be read
//! with `sqlite3` (or by Claude) without the app.

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::capture::session::Write;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS sessions (
    id          INTEGER PRIMARY KEY,
    bundle_id   TEXT    NOT NULL,
    app_name    TEXT    NOT NULL,
    title       TEXT,
    url         TEXT,
    domain      TEXT,
    project     TEXT,
    account     TEXT,
    started_at  INTEGER NOT NULL,
    ended_at    INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS sessions_started_at ON sessions(started_at);
CREATE INDEX IF NOT EXISTS sessions_ended_at   ON sessions(ended_at);

CREATE TABLE IF NOT EXISTS breaks (
    id          INTEGER PRIMARY KEY,
    kind        TEXT    NOT NULL CHECK (kind IN ('idle', 'locked', 'sleep')),
    started_at  INTEGER NOT NULL,
    ended_at    INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS breaks_started_at ON breaks(started_at);

-- Apps that are never recorded.
CREATE TABLE IF NOT EXISTS excluded (
    bundle_id  TEXT PRIMARY KEY,
    name       TEXT NOT NULL,
    added_at   INTEGER NOT NULL
);

-- Display names for ids the apps store, e.g. a Claude account id to "Personal".
CREATE TABLE IF NOT EXISTS labels (
    key    TEXT PRIMARY KEY,
    label  TEXT NOT NULL
);

DROP VIEW IF EXISTS sessions_local;
CREATE VIEW sessions_local AS
SELECT s.id, s.app_name, s.bundle_id, s.title, s.domain, s.project,
       COALESCE(l.label, s.account) AS account, s.url,
       datetime(s.started_at / 1000, 'unixepoch', 'localtime') AS started,
       datetime(s.ended_at   / 1000, 'unixepoch', 'localtime') AS ended,
       round((s.ended_at - s.started_at) / 1000.0) AS seconds
FROM sessions s LEFT JOIN labels l ON l.key = s.account;
"#;

/// Where the database lives: `~/Library/Application Support/Myday/myday.sqlite`.
/// Debug builds use `myday-dev.sqlite` so development never touches real data.
/// On Windows: `%APPDATA%\\Myday\\myday.sqlite`.
pub fn default_path() -> PathBuf {
    let file = if cfg!(debug_assertions) { "myday-dev.sqlite" } else { "myday.sqlite" };
    #[cfg(windows)]
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("Myday").join(file);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join("Library/Application Support/Myday").join(file)
}

/// Uptime's database, which Myday copies once on its first run.
pub fn uptime_path() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join("Library/Application Support/Uptime/uptime.sqlite")
}

/// On the first run, copies Uptime's history into Myday's database. Uptime's file is opened read
/// only and never changed, so Uptime keeps running beside Myday. `VACUUM INTO` takes a consistent
/// snapshot even while Uptime writes. Debug builds copy too, into the dev file.
pub fn migrate_from_uptime(dest: &Path) {
    let src = uptime_path();
    if dest.exists() || !src.exists() {
        return;
    }
    if let Some(dir) = dest.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = dest.with_extension("migrating");
    let _ = std::fs::remove_file(&tmp);
    let copied = Connection::open_with_flags(&src, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .and_then(|c| c.execute("VACUUM INTO ?1", params![tmp.to_string_lossy()]).map(|_| ()));
    match copied {
        Ok(()) => {
            if std::fs::rename(&tmp, dest).is_ok() {
                if let Ok(c) = Connection::open(dest) {
                    let _ = c.execute_batch("CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);");
                    let _ = c.execute(
                        "INSERT OR REPLACE INTO settings (key, value) VALUES ('migrated_from_uptime', ?1)",
                        params![crate::capture::now_ms().to_string()],
                    );
                }
            }
        }
        Err(e) => {
            log::error!("could not copy Uptime's data: {e}");
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// The schema version this build writes (`PRAGMA user_version`). Bump it with every migration step
/// in `migrate_steps`, so older databases are backed up before they change.
/// Version 8 added `sessions.private` (a private browser window: time only).
/// Version 9 merged exact duplicate rules (same client and conditions) into the oldest one.
/// Version 10 added history import columns (`estimated`, `backfill_key`, `git_remote`) and
/// `clients.kind` (personal or client project).
/// Version 11 took query strings, fragments and logins out of stored addresses.
pub const SCHEMA_VERSION: i64 = 11;

/// How many copies `backup` keeps next to the database.
const KEEP_BACKUPS: usize = 10;

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    backup_before_migrate(path)?;
    let conn = Connection::open(path)?;
    // The schema is brought up to date once per file per launch. Every command and every
    // background loop opens its own connection; running the whole migration each time took the
    // write lock and recreated a view (a schema change every other connection then has to reload),
    // so a dozen requests at once queued behind each other.
    static MIGRATED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    let known = MIGRATED.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|p| p == path);
    if known && schema_is_current(&conn) {
        tune(&conn)?;
    } else {
        open_conn(&conn)?;
        let mut done = MIGRATED.lock().unwrap_or_else(|e| e.into_inner());
        if !done.iter().any(|p| p == path) {
            done.push(path.to_path_buf());
        }
    }
    Ok(conn)
}

/// Whether the file still carries this build's schema: false for a file that was deleted and made
/// again since this launch migrated it (tests do that), so it is migrated again.
fn schema_is_current(conn: &Connection) -> bool {
    conn.busy_timeout(std::time::Duration::from_secs(5)).is_ok() && conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).is_ok_and(|v| v >= SCHEMA_VERSION)
}

/// The per-connection settings, for a file whose schema is already current. WAL is a property of
/// the file and was set when it was migrated.
fn tune(conn: &Connection) -> rusqlite::Result<()> {
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")
}

/// Copies an older database aside before this build upgrades it, once per file per launch. If the
/// copy fails the database is not opened, so a migration never runs without a way back.
fn backup_before_migrate(path: &Path) -> rusqlite::Result<()> {
    static DONE: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    if !path.exists() {
        return Ok(());
    }
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    if done.iter().any(|p| p == path) {
        return Ok(());
    }
    let version: i64 = {
        let c = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        c.query_row("PRAGMA user_version", [], |r| r.get(0))?
    };
    if version > 0 && version < SCHEMA_VERSION {
        if let Err(e) = backup(path, &format!("schema-v{version}")) {
            log::error!("not upgrading {} without a backup: {e}", path.display());
            return Err(rusqlite::Error::InvalidPath(path.to_path_buf()));
        }
    } else if version > SCHEMA_VERSION {
        log::warn!("{} is from a newer MyDay (schema {version}, this build knows {SCHEMA_VERSION})", path.display());
    }
    done.push(path.to_path_buf());
    Ok(())
}

/// Writes a consistent copy of the database to `backups/<name>-<time>-<tag>.sqlite` beside it, checks
/// the copy, and keeps the newest `KEEP_BACKUPS`. Safe while the app is writing (`VACUUM INTO`).
pub fn backup(path: &Path, tag: &str) -> Result<PathBuf, String> {
    let dir = path.parent().unwrap_or(Path::new(".")).join("backups");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("myday");
    let tag: String = tag.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
    let dest = dir.join(format!("{stem}-{}-{tag}.sqlite", chrono::Local::now().format("%Y%m%d-%H%M%S%3f")));
    let tmp = dest.with_extension("partial");
    let _ = std::fs::remove_file(&tmp);
    let copied = (|| -> rusqlite::Result<String> {
        let src = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        src.busy_timeout(std::time::Duration::from_secs(10))?;
        src.execute("VACUUM INTO ?1", params![tmp.to_string_lossy()])?;
        Connection::open(&tmp)?.query_row("PRAGMA quick_check", [], |r| r.get(0))
    })();
    match copied {
        Ok(ok) if ok == "ok" => {}
        Ok(bad) => {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("backup failed its check: {bad}"));
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.to_string());
        }
    }
    std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
    let prefix = format!("{stem}-");
    let mut old: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            n.starts_with(&prefix) && n.ends_with(".sqlite")
        })
        .collect();
    old.sort();
    let extra = old.len().saturating_sub(KEEP_BACKUPS);
    for p in &old[..extra] {
        let _ = std::fs::remove_file(p);
    }
    log::info!("backed up the database to {}", dest.display());
    Ok(dest)
}

/// Settings and schema for an open connection (also used on in-memory test databases).
pub fn open_conn(conn: &Connection) -> rusqlite::Result<()> {
    // The wait comes first: switching a new file to WAL takes a lock, and the Mac's commands now
    // open connections in parallel too, so a second open must wait for it instead of failing.
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    // SQLite does not always wait on that lock (it skips the busy handler where waiting could
    // deadlock), so a busy answer is tried again for up to 2 s.
    let mut tries = 0;
    loop {
        match conn.pragma_update(None, "journal_mode", "WAL") {
            Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::DatabaseBusy && tries < 100 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            r => break r?,
        }
    }
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    migrate(conn)
}

/// Brings any older database up to the current schema, in one write transaction. Every open runs
/// it, and the iPhone opens several connections at once on launch: without the transaction two of
/// them could interleave the schema's `DROP VIEW` / `CREATE VIEW` and fail with "view
/// sessions_local already exists". `BEGIN IMMEDIATE` takes the write lock first, so the others
/// wait (busy timeout) and then find the schema already current.
fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("BEGIN IMMEDIATE")?;
    match migrate_steps(conn) {
        Ok(()) => conn.execute_batch("COMMIT"),
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

/// Version 2 added `sessions.project`, version 3 `sessions.account` and `labels`.
fn migrate_steps(conn: &Connection) -> rusqlite::Result<()> {
    let has_sessions: bool =
        conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'sessions'", [], |r| r.get::<_, i64>(0))? > 0;
    if has_sessions {
        for column in ["project", "account"] {
            let exists = conn.prepare("SELECT 1 FROM pragma_table_info('sessions') WHERE name = ?1")?.exists([column])?;
            if !exists {
                conn.execute_batch(&format!("ALTER TABLE sessions ADD COLUMN {column} TEXT"))?;
            }
        }
    }
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    conn.execute_batch(SCHEMA)?;
    conn.execute_batch(crate::rules::SCHEMA)?;
    for (column, ty) in [("device_id", "TEXT NOT NULL DEFAULT ''"), ("utc_offset_min", "INTEGER NOT NULL DEFAULT 0"), ("tz", "TEXT NOT NULL DEFAULT ''"), ("private", "INTEGER NOT NULL DEFAULT 0")] {
        let exists = conn.prepare("SELECT 1 FROM pragma_table_info('sessions') WHERE name = ?1")?.exists([column])?;
        if !exists {
            conn.execute_batch(&format!("ALTER TABLE sessions ADD COLUMN {column} {ty}"))?;
            if column == "utc_offset_min" {
                // Older rows: the offset this Mac has now is the best guess.
                conn.execute("UPDATE sessions SET utc_offset_min = ?1", params![crate::myday::local_offset_min(crate::capture::now_ms())])?;
            }
        }
    }
    // History backfill: windows imported for the days before install are estimated, keyed so a
    // rerun replaces them instead of doubling them.
    for (column, ty) in [("estimated", "INTEGER NOT NULL DEFAULT 0"), ("backfill_key", "TEXT"), ("git_remote", "TEXT")] {
        let exists = conn.prepare("SELECT 1 FROM pragma_table_info('sessions') WHERE name = ?1")?.exists([column])?;
        if !exists {
            conn.execute_batch(&format!("ALTER TABLE sessions ADD COLUMN {column} {ty}"))?;
        }
    }
    conn.execute_batch("CREATE UNIQUE INDEX IF NOT EXISTS sessions_backfill_key ON sessions(backfill_key) WHERE backfill_key IS NOT NULL")?;
    conn.execute_batch(crate::myday::SCHEMA)?;
    conn.execute_batch(crate::sync::SCHEMA)?;
    let has_archived = conn.prepare("SELECT 1 FROM pragma_table_info('clients') WHERE name = 'archived'")?.exists([])?;
    if !has_archived {
        conn.execute_batch("ALTER TABLE clients ADD COLUMN archived INTEGER NOT NULL DEFAULT 0")?;
    }
    for column in ["logo", "icon", "color"] {
        let exists = conn.prepare("SELECT 1 FROM pragma_table_info('clients') WHERE name = ?1")?.exists([column])?;
        if !exists {
            conn.execute_batch(&format!("ALTER TABLE clients ADD COLUMN {column} TEXT"))?;
        }
    }
    // A project is your own (personal) or for someone else (client).
    if !conn.prepare("SELECT 1 FROM pragma_table_info('clients') WHERE name = 'kind'")?.exists([])? {
        conn.execute_batch("ALTER TABLE clients ADD COLUMN kind TEXT NOT NULL DEFAULT 'personal'")?;
    }
    crate::rules::seed_play(conn, crate::capture::now_ms())?;
    crate::myday::migrate_accounts(conn)?;
    crate::myday::migrate_matcher_to_v3(conn)?;
    if has_sessions && version < 6 {
        // Dev servers on this Mac were one "localhost"; give each its port.
        let rows: Vec<(i64, String)> = conn
            .prepare("SELECT id, url FROM sessions WHERE url IS NOT NULL AND (domain IN ('localhost', '127.0.0.1', '0.0.0.0', '[::1]') OR domain LIKE '%.localhost')")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, url) in rows {
            if let Some(d) = crate::capture::domain_of(&url) {
                conn.execute("UPDATE sessions SET domain = ?1 WHERE id = ?2", params![d, id])?;
            }
        }
    }
    if has_sessions && version > 0 && version < 9 {
        let merged = crate::rules::merge_duplicates(conn)?;
        if merged > 0 {
            log::info!("merged {merged} duplicate rules");
        }
    }
    if has_sessions && version < 11 {
        // Addresses are kept without their query string, fragment or login from now on
        // (`capture::clean_url`); the ones already stored are brought in line.
        let rows: Vec<(i64, String)> = conn
            .prepare("SELECT id, url FROM sessions WHERE url LIKE '%?%' OR url LIKE '%#%' OR url LIKE '%@%'")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut cleaned = 0;
        for (id, url) in rows {
            let clean = crate::capture::clean_url(&url);
            if clean != url {
                conn.execute("UPDATE sessions SET url = ?1 WHERE id = ?2", params![clean, id])?;
                cleaned += 1;
            }
        }
        if cleaned > 0 {
            log::info!("took the query string off {cleaned} stored addresses");
        }
    }
    // A database from a newer build keeps its version, so that build still sees it as current.
    if version < SCHEMA_VERSION {
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    }
    Ok(())
}

/// Applies tracker writes. Keeps the id of the open session between calls.
pub struct Writer {
    conn: Connection,
    open_id: Option<i64>,
}

impl Writer {
    pub fn new(conn: Connection) -> Self {
        Writer { conn, open_id: None }
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn apply(&mut self, writes: &[Write]) -> rusqlite::Result<()> {
        if writes.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        for w in writes {
            match w {
                Write::OpenSession { focus, start } => {
                    tx.execute(
                        "INSERT INTO sessions (bundle_id, app_name, title, url, domain, project, account, started_at, ended_at, utc_offset_min, tz, private)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9, ?10, ?11)",
                        params![focus.bundle_id, focus.app_name, focus.title, focus.url, focus.domain, focus.project, focus.account, start, crate::myday::local_offset_min(*start), crate::myday::zone_name(), focus.private],
                    )?;
                    self.open_id = Some(tx.last_insert_rowid());
                }
                Write::ExtendSession { end } | Write::CloseSession { end } => {
                    if let Some(id) = self.open_id {
                        tx.execute("UPDATE sessions SET ended_at = ?1 WHERE id = ?2", params![end, id])?;
                    }
                    if matches!(w, Write::CloseSession { .. }) {
                        self.open_id = None;
                    }
                }
                Write::Break { kind, start, end } => {
                    tx.execute(
                        "INSERT INTO breaks (kind, started_at, ended_at) VALUES (?1, ?2, ?3)",
                        params![kind.as_str(), start, end],
                    )?;
                }
            }
        }
        tx.commit()
    }
}

#[derive(Debug, Serialize, Clone, PartialEq)]
pub struct Total {
    /// Bundle id for apps, domain for websites, folder for projects, app and account for accounts.
    pub key: String,
    pub name: String,
    pub ms: i64,
    /// For accounts, the app the account belongs to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

#[derive(Debug, Serialize, Clone, PartialEq)]
pub struct Summary {
    pub start: i64,
    pub end: i64,
    pub total_ms: i64,
    pub apps: Vec<Total>,
    pub sites: Vec<Total>,
    /// Time per project folder; `name` is the folder name, `key` the full path.
    pub projects: Vec<Total>,
    /// Time per app account: Chrome profile, Slack workspace, Claude account (labelled).
    pub accounts: Vec<Total>,
    /// Active time per bucket, `buckets` equal slices of the range (24 for a day, 7 for a week).
    pub buckets: Vec<i64>,
    pub session_count: i64,
    /// Start of the first and end of the last session in range, or `None` when nothing was tracked.
    pub first_at: Option<i64>,
    pub last_at: Option<i64>,
    /// Time per window title (for Claude, per session), only when the summary is for one app.
    pub titles: Vec<Total>,
    /// Time per client by the rules, work time only; `key` is the client id, "0" for unclaimed.
    pub clients: Vec<Total>,
    /// Time that play rules match (YouTube, Instagram, …), and the rest.
    pub play_ms: i64,
    pub work_ms: i64,
    /// The play part of each bucket.
    pub play_buckets: Vec<i64>,
}

/// Limits a summary to work or play time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Work,
    Play,
}

/// A domain on this Mac, such as `localhost:3000`.
pub(crate) fn is_local_domain(domain: &str) -> bool {
    crate::capture::is_local_host(domain.rsplit_once(':').map_or(domain, |(h, _)| h))
}

/// The client id summaries use for time no rule claims.
pub const UNASSIGNED: i64 = 0;

/// Window titles listed in an app's summary; the rest are left out.
const MAX_TITLES: usize = 30;

/// Time per app, per website and per bucket for `[start, end)`, clipping sessions that cross the
/// edges. With `app` (a bundle id), only that app's time, plus its window titles.
pub fn summary(
    conn: &Connection,
    start: i64,
    end: i64,
    buckets: usize,
    app: Option<&str>,
    client: Option<i64>,
    mode: Option<Mode>,
) -> rusqlite::Result<Summary> {
    let rules = crate::rules::list(conn)?;
    let play_rules = crate::rules::play_rules(conn)?;
    let fallback = crate::rules::default_client(conn)?
        .map(|c| (c.id, c.name))
        .unwrap_or((UNASSIGNED, "Unassigned".to_string()));
    let mut stmt = conn.prepare(
        "SELECT s.bundle_id, s.app_name, s.domain, s.project, s.account, COALESCE(l.label, s.account),
                MAX(s.started_at, ?1), MIN(s.ended_at, ?2), s.title
         FROM sessions s LEFT JOIN labels l ON l.key = s.account
         WHERE s.ended_at > ?1 AND s.started_at < ?2 AND (?3 IS NULL OR s.bundle_id = ?3)",
    )?;
    let rows = stmt.query_map(params![start, end, app], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, i64>(6)?,
            r.get::<_, i64>(7)?,
            r.get::<_, Option<String>>(8)?,
        ))
    })?;

    let mut apps: Vec<Total> = Vec::new();
    let mut sites: Vec<Total> = Vec::new();
    let mut projects: Vec<Total> = Vec::new();
    let mut accounts: Vec<Total> = Vec::new();
    let mut titles: Vec<Total> = Vec::new();
    let mut clients: Vec<Total> = Vec::new();
    let mut local_projects: std::collections::HashMap<String, Vec<Total>> = std::collections::HashMap::new();
    let n = buckets.max(1);
    let mut bucket_ms = vec![0i64; n];
    let mut play_buckets = vec![0i64; n];
    let (mut play_ms, mut work_ms) = (0i64, 0i64);
    let span = (end - start).max(1) as f64;
    let mut total = 0i64;
    let mut count = 0i64;
    let mut first_at: Option<i64> = None;
    let mut last_at: Option<i64> = None;

    for row in rows {
        let (bundle, name, domain, project, account, account_label, s, e, title) = row?;
        let ms = e - s;
        if ms <= 0 {
            continue;
        }
        let facts = crate::rules::Facts {
            app: &bundle,
            domain: domain.as_deref(),
            account: account.as_deref(),
            project: project.as_deref(),
            title: title.as_deref(),
        };
        let is_play = play_rules.iter().any(|r| r.when.matches(&facts));
        match mode {
            Some(Mode::Play) if !is_play => continue,
            Some(Mode::Work) if is_play => continue,
            _ => {}
        }
        // Play time belongs to no client.
        let (client_id, client_name) = match crate::rules::classify(&rules, &facts) {
            Some(r) => (r.client_id, r.client.clone()),
            None => fallback.clone(),
        };
        if client.is_some() && (is_play || client != Some(client_id)) {
            continue;
        }
        if is_play {
            play_ms += ms;
        } else {
            work_ms += ms;
            add(&mut clients, &client_id.to_string(), &client_name, ms);
        }
        count += 1;
        first_at = Some(first_at.map_or(s, |f| f.min(s)));
        last_at = Some(last_at.map_or(e, |l| l.max(e)));
        total += ms;
        add(&mut apps, &bundle, &name, ms);
        if let Some(d) = domain {
            add(&mut sites, &d, &d, ms);
            // A dev server's row is named after the projects that served it.
            if let Some(p) = project.as_deref().filter(|_| is_local_domain(&d)) {
                let folder = Path::new(p).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string());
                add(local_projects.entry(d.clone()).or_default(), &folder, &folder, ms);
            }
        }
        if let Some(p) = project {
            let folder = Path::new(&p).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| p.clone());
            add(&mut projects, &p, &folder, ms);
        }
        if let (Some(a), Some(label)) = (account, account_label) {
            let key = format!("{bundle}|{a}");
            match accounts.iter_mut().find(|t| t.key == key) {
                Some(t) => t.ms += ms,
                None => accounts.push(Total { key, name: label, ms, app: Some(name.clone()) }),
            }
        }
        if app.is_some() || client.is_some() || mode.is_some() {
            let t = title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| "No title".into());
            add(&mut titles, &t, &t, ms);
        }
        // Spread the session over the buckets it covers.
        let mut cur = s;
        while cur < e {
            let i = (((cur - start) as f64 / span) * n as f64).floor() as usize;
            let i = i.min(n - 1);
            let bucket_end = start + ((i as f64 + 1.0) * span / n as f64).ceil() as i64;
            let stop = e.min(bucket_end.max(cur + 1));
            bucket_ms[i] += stop - cur;
            if is_play {
                play_buckets[i] += stop - cur;
            }
            cur = stop;
        }
    }

    apps.sort_by(|a, b| b.ms.cmp(&a.ms));
    for site in sites.iter_mut() {
        if let Some(mut names) = local_projects.remove(&site.key) {
            names.sort_by(|a, b| b.ms.cmp(&a.ms));
            let names: Vec<String> = names.into_iter().map(|t| t.name).collect();
            site.name = format!("{} · {}", site.key, names.join(", "));
        }
    }
    sites.sort_by(|a, b| b.ms.cmp(&a.ms));
    let projects = merge_project_rows(projects, &crate::myday::claude_links(conn));
    let mut projects = projects;
    projects.sort_by(|a, b| b.ms.cmp(&a.ms));
    accounts.sort_by(|a, b| b.ms.cmp(&a.ms));
    titles.sort_by(|a, b| b.ms.cmp(&a.ms));
    titles.truncate(MAX_TITLES);
    clients.sort_by(|a, b| b.ms.cmp(&a.ms));
    Ok(Summary { start, end, total_ms: total, apps, sites, projects, accounts, buckets: bucket_ms, session_count: count, first_at, last_at, titles, clients, play_ms, work_ms, play_buckets })
}

/// Which recorded time to delete. Every field set must match; at least one must be set.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct Selector {
    /// Bundle id.
    pub app: Option<String>,
    pub domain: Option<String>,
    pub project: Option<String>,
    /// The raw account value as stored (not its label).
    pub account: Option<String>,
    /// A window title; an empty string means sessions with no title.
    pub title: Option<String>,
}

impl Selector {
    fn where_clause(&self) -> Option<(String, Vec<String>)> {
        let mut parts = Vec::new();
        let mut args = Vec::new();
        for (column, value) in [("bundle_id", &self.app), ("domain", &self.domain), ("project", &self.project), ("account", &self.account)] {
            if let Some(v) = value {
                args.push(v.clone());
                parts.push(format!("{column} = ?{}", args.len() + 2));
            }
        }
        match self.title.as_deref() {
            Some("") => parts.push("(title IS NULL OR title = '')".into()),
            Some(t) => {
                args.push(t.to_string());
                parts.push(format!("title = ?{}", args.len() + 2));
            }
            None => {}
        }
        (!parts.is_empty()).then(|| (parts.join(" AND "), args))
    }
}

/// Deletes the selected time in `[start, end)`, or all of it when no range is given. Sessions that
/// cross the range edges are trimmed (or split), never removed whole. Returns the milliseconds
/// removed.
pub fn delete_time(conn: &mut Connection, selector: &Selector, range: Option<(i64, i64)>) -> rusqlite::Result<i64> {
    let Some((filter, args)) = selector.where_clause() else { return Ok(0) };
    let (start, end) = range.unwrap_or((i64::MIN, i64::MAX));
    let tx = conn.transaction()?;
    let mut removed = 0i64;
    {
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(start), Box::new(end)];
        for a in &args {
            params.push(Box::new(a.clone()));
        }
        let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
        let mut stmt = tx.prepare(&format!(
            "SELECT id, started_at, ended_at FROM sessions WHERE ended_at > ?1 AND started_at < ?2 AND {filter}"
        ))?;
        let rows: Vec<(i64, i64, i64)> = stmt
            .query_map(refs.as_slice(), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        drop(stmt);
        removed += cut_sessions(&tx, &rows, start, end)?;
    }
    tx.commit()?;
    Ok(removed)
}

/// Removes `[start, end)` from each session: a session inside it goes, one crossing an edge is
/// trimmed, one covering it is split in two. Returns the milliseconds removed.
fn cut_sessions(tx: &rusqlite::Transaction, rows: &[(i64, i64, i64)], start: i64, end: i64) -> rusqlite::Result<i64> {
    let mut removed = 0i64;
    for &(id, s, e) in rows {
        removed += e.min(end) - s.max(start);
        match (s < start, e > end) {
            (false, false) => {
                tx.execute("DELETE FROM sessions WHERE id = ?1", params![id])?;
            }
            (true, false) => {
                tx.execute("UPDATE sessions SET ended_at = ?1 WHERE id = ?2", params![start, id])?;
            }
            (false, true) => {
                tx.execute("UPDATE sessions SET started_at = ?1 WHERE id = ?2", params![end, id])?;
            }
            (true, true) => {
                tx.execute(
                    "INSERT INTO sessions (bundle_id, app_name, title, url, domain, project, account, started_at, ended_at, private, estimated, git_remote, device_id, utc_offset_min, tz)
                     SELECT bundle_id, app_name, title, url, domain, project, account, ?1, ended_at, private, estimated, git_remote, device_id, utc_offset_min, tz FROM sessions WHERE id = ?2",
                    params![end, id],
                )?;
                tx.execute("UPDATE sessions SET ended_at = ?1 WHERE id = ?2", params![start, id])?;
            }
        }
    }
    Ok(removed)
}

/// Deletes the given windows (session ids), only their time inside `[start, end)` when a range is
/// given: a window that runs past the block keeps the part outside it. Returns the ms removed.
pub fn delete_windows(conn: &mut Connection, ids: &[i64], range: Option<(i64, i64)>) -> rusqlite::Result<i64> {
    if ids.is_empty() {
        return Ok(0);
    }
    let (start, end) = range.unwrap_or((i64::MIN, i64::MAX));
    let tx = conn.transaction()?;
    let removed = {
        let mut stmt = tx.prepare("SELECT id, started_at, ended_at FROM sessions WHERE id = ?1 AND ended_at > ?2 AND started_at < ?3")?;
        let mut rows = Vec::new();
        for id in ids {
            if let Some(r) = stmt.query_row(params![id, start, end], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()? {
                rows.push(r);
            }
        }
        drop(stmt);
        cut_sessions(&tx, &rows, start, end)?
    };
    tx.commit()?;
    Ok(removed)
}

#[derive(Debug, Clone, serde::Serialize, PartialEq)]
pub struct Excluded {
    pub bundle_id: String,
    pub name: String,
}

pub fn excluded(conn: &Connection) -> rusqlite::Result<Vec<Excluded>> {
    let mut stmt = conn.prepare("SELECT bundle_id, name FROM excluded ORDER BY name COLLATE NOCASE")?;
    let rows = stmt.query_map([], |r| Ok(Excluded { bundle_id: r.get(0)?, name: r.get(1)? }))?;
    rows.collect()
}

pub fn set_excluded(conn: &Connection, bundle_id: &str, name: &str, excluded: bool, now: i64) -> rusqlite::Result<()> {
    if excluded {
        conn.execute(
            "INSERT INTO excluded (bundle_id, name, added_at) VALUES (?1, ?2, ?3) ON CONFLICT(bundle_id) DO NOTHING",
            params![bundle_id, name, now],
        )?;
    } else {
        conn.execute("DELETE FROM excluded WHERE bundle_id = ?1", params![bundle_id])?;
    }
    Ok(())
}

/// Names an id, e.g. a Claude account id to "Personal". An empty label removes it.
pub fn set_label(conn: &Connection, key: &str, label: &str) -> rusqlite::Result<()> {
    if label.trim().is_empty() {
        conn.execute("DELETE FROM labels WHERE key = ?1", params![key])?;
    } else {
        conn.execute(
            "INSERT INTO labels (key, label) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET label = excluded.label",
            params![key, label.trim()],
        )?;
    }
    Ok(())
}

/// A worktree folder (`<repo>/.claude/worktrees/x`) is its main repo.
fn main_repo_path(p: &str) -> &str {
    p.split_once("/.claude/worktrees/").map_or(p.trim_end_matches('/'), |(main, _)| main)
}

/// The Claude panel's project rows, merged: a worktree folder joins its main repo's row, and a
/// Claude desktop project linked to a repo (`links`: lowercase Claude project name to repo folder)
/// joins that repo's row, so linked work shows as ONE row with the minutes summed.
///
/// Naming: a merged row that holds a linked Claude project is named after the Claude project (the
/// name you gave it in Claude); a row of repo folders only is named after the repo folder. The row
/// key is the repo folder.
pub fn merge_project_rows(rows: Vec<Total>, links: &std::collections::HashMap<String, String>) -> Vec<Total> {
    let mut out: Vec<Total> = Vec::new();
    let mut claude_named: std::collections::HashSet<String> = std::collections::HashSet::new();
    for r in rows {
        let (key, name, from_claude) = if r.key.contains('/') {
            let main = main_repo_path(&r.key).to_string();
            let name = Path::new(&main).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| main.clone());
            (main, name, false)
        } else if let Some(repo) = links.get(&r.key.to_lowercase()).filter(|l| !l.trim().is_empty()) {
            (main_repo_path(repo).to_string(), r.name.clone(), true)
        } else {
            (r.key.clone(), r.name.clone(), false)
        };
        match out.iter_mut().find(|t| t.key == key) {
            Some(t) => {
                t.ms += r.ms;
                if from_claude && claude_named.insert(key.clone()) {
                    t.name = name;
                }
            }
            None => {
                if from_claude {
                    claude_named.insert(key.clone());
                }
                out.push(Total { key, name, ms: r.ms, app: r.app });
            }
        }
    }
    out
}

fn add(list: &mut Vec<Total>, key: &str, name: &str, ms: i64) {
    match list.iter_mut().find(|t| t.key == key) {
        Some(t) => t.ms += ms,
        None => list.push(Total { key: key.to_string(), name: name.to_string(), ms, app: None }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::session::{BreakKind, Focus};

    fn focus(name: &str, domain: Option<&str>) -> Focus {
        Focus {
            bundle_id: format!("com.test.{name}"),
            app_name: name.into(),
            title: Some("t".into()),
            url: domain.map(|d| format!("https://{d}/")),
            domain: domain.map(String::from),
            project: None,
            account: None,
            private: false,
        }
    }

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        migrate(&c).unwrap();
        c
    }

    fn writer_with(sessions: &[(Focus, i64, i64)]) -> Writer {
        let mut w = Writer::new(mem());
        for (f, s, e) in sessions {
            w.apply(&[Write::OpenSession { focus: f.clone(), start: *s }, Write::CloseSession { end: *e }]).unwrap();
        }
        w
    }

    #[test]
    fn extend_updates_the_open_session() {
        let mut w = Writer::new(mem());
        w.apply(&[Write::OpenSession { focus: focus("Xcode", None), start: 0 }]).unwrap();
        w.apply(&[Write::ExtendSession { end: 5000 }]).unwrap();
        let end: i64 = w.conn.query_row("SELECT ended_at FROM sessions", [], |r| r.get(0)).unwrap();
        assert_eq!(end, 5000);
    }

    #[test]
    fn writes_after_close_do_not_touch_the_closed_session() {
        let mut w = Writer::new(mem());
        w.apply(&[Write::OpenSession { focus: focus("Xcode", None), start: 0 }, Write::CloseSession { end: 10 }]).unwrap();
        w.apply(&[Write::ExtendSession { end: 999 }]).unwrap();
        let end: i64 = w.conn.query_row("SELECT ended_at FROM sessions", [], |r| r.get(0)).unwrap();
        assert_eq!(end, 10);
    }

    #[test]
    fn breaks_are_stored() {
        let mut w = Writer::new(mem());
        w.apply(&[Write::Break { kind: BreakKind::Sleep, start: 1, end: 2 }]).unwrap();
        let kind: String = w.conn.query_row("SELECT kind FROM breaks", [], |r| r.get(0)).unwrap();
        assert_eq!(kind, "sleep");
    }

    #[test]
    fn summary_totals_apps_and_sites_longest_first() {
        let w = writer_with(&[
            (focus("Safari", Some("github.com")), 0, 1000),
            (focus("Xcode", None), 1000, 4000),
            (focus("Safari", Some("news.ycombinator.com")), 4000, 4500),
        ]);
        let s = summary(&w.conn, 0, 10_000, 10, None, None, None).unwrap();
        assert_eq!(s.total_ms, 4500);
        assert_eq!(s.apps[0].name, "Xcode");
        assert_eq!(s.apps[1], Total { key: "com.test.Safari".into(), name: "Safari".into(), ms: 1500, app: None });
        assert_eq!(s.sites[0].key, "github.com");
        assert_eq!(s.session_count, 3);
        assert_eq!((s.first_at, s.last_at), (Some(0), Some(4500)));
    }

    #[test]
    fn summary_clips_sessions_crossing_the_range() {
        let w = writer_with(&[(focus("Xcode", None), -500, 500), (focus("Xcode", None), 900, 1500)]);
        let s = summary(&w.conn, 0, 1000, 2, None, None, None).unwrap();
        assert_eq!(s.total_ms, 600);
        assert_eq!(s.buckets, vec![500, 100]);
    }

    #[test]
    fn summary_spreads_a_session_across_buckets() {
        let w = writer_with(&[(focus("Xcode", None), 50, 350)]);
        let s = summary(&w.conn, 0, 400, 4, None, None, None).unwrap();
        assert_eq!(s.buckets, vec![50, 100, 100, 50]);
        assert_eq!(s.buckets.iter().sum::<i64>(), s.total_ms);
    }

    #[test]
    fn summary_totals_projects_by_folder_name() {
        let mut f = focus("Claude", None);
        f.project = Some("/Users/x/code/Uptime".into());
        let w = writer_with(&[(f.clone(), 0, 1000), (f, 2000, 2500), (focus("Xcode", None), 3000, 4000)]);
        let s = summary(&w.conn, 0, 10_000, 1, None, None, None).unwrap();
        assert_eq!(s.projects, vec![Total { key: "/Users/x/code/Uptime".into(), name: "Uptime".into(), ms: 1500, app: None }]);
    }

    #[test]
    fn accounts_are_totalled_per_app_and_labelled() {
        let mut claude = focus("Claude", None);
        claude.account = Some("uuid-1".into());
        let mut slack = focus("Slack", None);
        slack.account = Some("Glade Software".into());
        let w = writer_with(&[(claude.clone(), 0, 1000), (claude, 1000, 3000), (slack, 3000, 3500), (focus("Xcode", None), 4000, 5000)]);
        set_label(&w.conn, "uuid-1", "Personal").unwrap();
        let s = summary(&w.conn, 0, 10_000, 1, None, None, None).unwrap();
        assert_eq!(
            s.accounts,
            vec![
                Total { key: "com.test.Claude|uuid-1".into(), name: "Personal".into(), ms: 3000, app: Some("Claude".into()) },
                Total { key: "com.test.Slack|Glade Software".into(), name: "Glade Software".into(), ms: 500, app: Some("Slack".into()) },
            ]
        );
        let shown: String = w.conn.query_row("SELECT account FROM sessions_local WHERE app_name = 'Claude' LIMIT 1", [], |r| r.get(0)).unwrap();
        assert_eq!(shown, "Personal");
        set_label(&w.conn, "uuid-1", "").unwrap();
        assert_eq!(summary(&w.conn, 0, 10_000, 1, None, None, None).unwrap().accounts[0].name, "uuid-1");
    }

    #[test]
    fn an_app_summary_has_only_that_app_and_its_titles() {
        let mut a = focus("Claude", None);
        a.title = Some("Code: Uptime".into());
        let mut b = a.clone();
        b.title = Some("Code: Other".into());
        let w = writer_with(&[(a.clone(), 0, 1000), (b, 1000, 1500), (a, 2000, 3000), (focus("Xcode", None), 3000, 9000)]);
        let s = summary(&w.conn, 0, 10_000, 1, Some("com.test.Claude"), None, None).unwrap();
        assert_eq!(s.total_ms, 2500);
        assert_eq!(s.apps.len(), 1);
        assert_eq!(s.titles.iter().map(|t| (t.name.as_str(), t.ms)).collect::<Vec<_>>(), vec![("Code: Uptime", 2000), ("Code: Other", 500)]);
        assert!(summary(&w.conn, 0, 10_000, 1, None, None, None).unwrap().titles.is_empty());
    }

    #[test]
    fn linked_claude_projects_and_worktrees_merge_into_one_repo_row() {
        let t = |key: &str, name: &str, ms: i64| Total { key: key.into(), name: name.into(), ms, app: None };
        let rows = vec![
            t("/h/code/Myday", "Myday", 100),
            t("/h/code/Myday/.claude/worktrees/matcher-v3", "matcher-v3", 40),
            t("My wesbite", "My wesbite", 25),
            t("/h/code/other", "other", 7),
            t("Unlinked", "Unlinked", 3),
        ];
        let links: std::collections::HashMap<String, String> = [("my wesbite".to_string(), "/h/code/Myday/".to_string()), ("empty".to_string(), String::new())].into();
        let m = merge_project_rows(rows, &links);
        let rows: Vec<(&str, &str, i64)> = m.iter().map(|t| (t.key.as_str(), t.name.as_str(), t.ms)).collect();
        // One row for the repo, named after the Claude project, minutes summed.
        assert_eq!(rows, vec![("/h/code/Myday", "My wesbite", 165), ("/h/code/other", "other", 7), ("Unlinked", "Unlinked", 3)]);
        // Without a Claude project the repo basename is the name; worktrees still merge.
        let m = merge_project_rows(vec![t("/h/code/Myday", "Myday", 1), t("/h/code/Myday/.claude/worktrees/x", "x", 2)], &Default::default());
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].name.as_str(), m[0].ms), ("Myday", 3));
        // A worktree seen before its main repo still merges.
        let m = merge_project_rows(vec![t("/h/code/Myday/.claude/worktrees/x", "x", 2), t("/h/code/Myday", "Myday", 1)], &Default::default());
        assert_eq!((m.len(), m[0].name.as_str(), m[0].ms), (1, "Myday", 3));
    }

    #[test]
    fn the_summary_shows_a_linked_claude_project_as_one_row() {
        let mut a = focus("Claude", None);
        a.project = Some("My wesbite".into());
        let mut b = focus("Claude", None);
        b.project = Some("/h/code/site".into());
        let w = writer_with(&[(a, 0, 1000), (b, 1000, 1600)]);
        assert_eq!(summary(&w.conn, 0, 10_000, 1, None, None, None).unwrap().projects.len(), 2);
        crate::myday::link_claude_project(&w.conn, "My wesbite", "/h/code/site").unwrap();
        let s = summary(&w.conn, 0, 10_000, 1, None, None, None).unwrap();
        assert_eq!(s.projects.iter().map(|t| (t.name.as_str(), t.ms)).collect::<Vec<_>>(), vec![("My wesbite", 1600)]);
    }

    fn spans(c: &Connection) -> Vec<(String, i64, i64)> {
        let mut st = c.prepare("SELECT app_name, started_at, ended_at FROM sessions ORDER BY started_at, app_name").unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(|r| r.unwrap()).collect()
    }

    #[test]
    fn delete_in_range_trims_and_splits() {
        let mut w = writer_with(&[
            (focus("A", None), 0, 100),     // fully before
            (focus("A", None), 50, 150),    // crosses start
            (focus("A", None), 120, 180),   // inside
            (focus("A", None), 190, 300),   // crosses end
            (focus("A", None), 90, 400),    // spans the range
            (focus("B", None), 110, 190),   // other app, untouched
        ]);
        let sel = Selector { app: Some("com.test.A".into()), ..Default::default() };
        let removed = delete_time(&mut w.conn, &sel, Some((100, 200))).unwrap();
        assert_eq!(removed, 50 + 60 + 10 + 100);
        assert_eq!(
            spans(&w.conn),
            vec![
                ("A".into(), 0, 100),
                ("A".into(), 50, 100),
                ("A".into(), 90, 100),
                ("B".into(), 110, 190),
                ("A".into(), 200, 300),
                ("A".into(), 200, 400),
            ]
        );
    }

    #[test]
    fn delete_all_time_by_domain_and_untitled() {
        let mut t = focus("Chrome", Some("x.com"));
        t.title = None;
        let mut w = writer_with(&[(focus("Chrome", Some("x.com")), 0, 10), (focus("Chrome", Some("y.com")), 10, 20), (t, 20, 30)]);
        assert_eq!(delete_time(&mut w.conn, &Selector { domain: Some("x.com".into()), ..Default::default() }, None).unwrap(), 20);
        assert_eq!(spans(&w.conn), vec![("Chrome".into(), 10, 20)]);
        let mut w2 = writer_with(&[(focus("A", None), 0, 10)]);
        w2.conn.execute("UPDATE sessions SET title = NULL", []).unwrap();
        assert_eq!(delete_time(&mut w2.conn, &Selector { app: Some("com.test.A".into()), title: Some(String::new()), ..Default::default() }, None).unwrap(), 10);
    }

    #[test]
    fn delete_windows_by_id_keeps_time_outside_the_block() {
        let mut w = writer_with(&[(focus("A", None), 0, 100), (focus("A", None), 100, 300), (focus("B", None), 150, 180)]);
        let ids: Vec<i64> = w.conn.prepare("SELECT id FROM sessions ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
        // The second A window runs past the block's end: only its part inside goes.
        assert_eq!(delete_windows(&mut w.conn, &[ids[1], ids[2], 9999], Some((50, 200))).unwrap(), 100 + 30);
        assert_eq!(spans(&w.conn), vec![("A".into(), 0, 100), ("A".into(), 200, 300)]);
        assert_eq!(delete_windows(&mut w.conn, &[], None).unwrap(), 0);
        assert_eq!(delete_windows(&mut w.conn, &[ids[0]], None).unwrap(), 100);
        assert_eq!(spans(&w.conn), vec![("A".into(), 200, 300)]);
    }

    #[test]
    fn an_empty_selector_deletes_nothing() {
        let mut w = writer_with(&[(focus("A", None), 0, 10)]);
        assert_eq!(delete_time(&mut w.conn, &Selector::default(), None).unwrap(), 0);
        assert_eq!(spans(&w.conn).len(), 1);
    }

    #[test]
    fn exclusions_round_trip() {
        let w = writer_with(&[]);
        set_excluded(&w.conn, "com.spotify.client", "Spotify", true, 1).unwrap();
        set_excluded(&w.conn, "com.spotify.client", "Spotify", true, 2).unwrap();
        assert_eq!(excluded(&w.conn).unwrap(), vec![Excluded { bundle_id: "com.spotify.client".into(), name: "Spotify".into() }]);
        set_excluded(&w.conn, "com.spotify.client", "Spotify", false, 3).unwrap();
        assert!(excluded(&w.conn).unwrap().is_empty());
    }

    #[test]
    fn summary_totals_and_filters_by_client() {
        let mut ax = focus("Code", None);
        ax.project = Some("/code/Altavia/platform".into());
        let w = writer_with(&[(ax, 0, 3000), (focus("Slack", None), 3000, 4000)]);
        crate::rules::add(&w.conn, "Altavia", &crate::rules::Conditions { project: Some("/code/Altavia".into()), ..Default::default() }, "", 1).unwrap();
        let s = summary(&w.conn, 0, 10_000, 1, None, None, None).unwrap();
        assert_eq!(s.clients.iter().map(|c| (c.name.as_str(), c.ms)).collect::<Vec<_>>(), vec![("Altavia", 3000), ("Unassigned", 1000)]);
        let id: i64 = s.clients[0].key.parse().unwrap();
        let only = summary(&w.conn, 0, 10_000, 1, None, Some(id), None).unwrap();
        assert_eq!((only.total_ms, only.apps.len()), (3000, 1));
        let rest = summary(&w.conn, 0, 10_000, 1, None, Some(UNASSIGNED), None).unwrap();
        assert_eq!(rest.apps[0].name, "Slack");
        crate::rules::set_default_client(&w.conn, Some(id)).unwrap();
        let all = summary(&w.conn, 0, 10_000, 1, None, None, None).unwrap();
        assert_eq!(all.clients.iter().map(|c| (c.name.as_str(), c.ms)).collect::<Vec<_>>(), vec![("Altavia", 4000)]);
    }

    #[test]
    fn play_is_split_out_and_kept_from_clients() {
        let w = writer_with(&[(focus("Chrome", Some("www.youtube.com")), 0, 1000), (focus("Chrome", Some("github.com")), 1000, 4000)]);
        crate::rules::add(&w.conn, "Personal", &crate::rules::Conditions { app: Some("com.test.Chrome".into()), ..Default::default() }, "", 1).unwrap();
        crate::rules::add_play(&w.conn, &crate::rules::Conditions { domain: Some("youtube.com".into()), ..Default::default() }, "", 1).unwrap();
        let s = summary(&w.conn, 0, 4000, 4, None, None, None).unwrap();
        assert_eq!((s.play_ms, s.work_ms, s.total_ms), (1000, 3000, 4000));
        assert_eq!(s.play_buckets, vec![1000, 0, 0, 0]);
        assert_eq!(s.clients[0].ms, 3000, "play time is no client's");
        let play = summary(&w.conn, 0, 4000, 1, None, None, Some(Mode::Play)).unwrap();
        assert_eq!((play.total_ms, play.sites[0].key.as_str()), (1000, "www.youtube.com"));
        assert_eq!(summary(&w.conn, 0, 4000, 1, None, None, Some(Mode::Work)).unwrap().total_ms, 3000);
    }

    #[test]
    fn stored_addresses_lose_their_query_strings_when_an_older_database_is_opened() {
        let c = mem();
        c.execute_batch(
            "INSERT INTO sessions (bundle_id, app_name, url, domain, started_at, ended_at) VALUES
                ('b', 'Chrome', 'https://accounts.example.com/reset?token=abc123#x', 'accounts.example.com', 1, 2),
                ('b', 'Chrome', 'https://github.com/Owner/repo', 'github.com', 3, 4),
                ('b', 'Chrome', NULL, NULL, 5, 6);
             PRAGMA user_version = 10;",
        )
        .unwrap();
        migrate(&c).unwrap();
        let urls: Vec<Option<String>> = c.prepare("SELECT url FROM sessions ORDER BY started_at").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap();
        assert_eq!(urls, vec![Some("https://accounts.example.com/reset".to_string()), Some("https://github.com/Owner/repo".to_string()), None]);
        assert_eq!(c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), SCHEMA_VERSION);
    }

    #[test]
    fn version_1_databases_gain_the_project_column() {
        let dir = std::env::temp_dir().join(format!("uptime-migrate-{}", std::process::id()));
        let path = dir.join("uptime.sqlite");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(
                "CREATE TABLE sessions (id INTEGER PRIMARY KEY, bundle_id TEXT NOT NULL, app_name TEXT NOT NULL, title TEXT, url TEXT, domain TEXT, started_at INTEGER NOT NULL, ended_at INTEGER NOT NULL);
                 INSERT INTO sessions (bundle_id, app_name, started_at, ended_at) VALUES ('a', 'A', 0, 10);
                 CREATE VIEW sessions_local AS SELECT id FROM sessions;
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        }
        let c = open(&path).unwrap();
        let (n, project): (i64, Option<String>) = c.query_row("SELECT COUNT(*), MAX(project) FROM sessions_local", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((n, project), (1, None));
        let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn older_databases_are_backed_up_before_migrating() {
        let dir = std::env::temp_dir().join(format!("myday-backup-{}", std::process::id()));
        let path = dir.join("myday.sqlite");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(
                "CREATE TABLE sessions (id INTEGER PRIMARY KEY, bundle_id TEXT NOT NULL, app_name TEXT NOT NULL, title TEXT, url TEXT, domain TEXT, started_at INTEGER NOT NULL, ended_at INTEGER NOT NULL);
                 INSERT INTO sessions (bundle_id, app_name, started_at, ended_at) VALUES ('a', 'A', 0, 10);
                 PRAGMA user_version = 2;",
            )
            .unwrap();
        }
        open(&path).unwrap();
        let backups: Vec<_> = std::fs::read_dir(dir.join("backups")).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(backups.len(), 1);
        let b = Connection::open(&backups[0]).unwrap();
        let (v, n): (i64, i64) = (b.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap(), b.query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0)).unwrap());
        assert_eq!((v, n), (2, 1), "the backup is the database as it was");
        open(&path).unwrap();
        assert_eq!(std::fs::read_dir(dir.join("backups")).unwrap().count(), 1, "current databases are not copied again");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn version_7_databases_gain_the_private_column_after_a_backup() {
        let dir = std::env::temp_dir().join(format!("myday-private-migrate-{}", std::process::id()));
        let path = dir.join("myday.sqlite");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(
                "CREATE TABLE sessions (id INTEGER PRIMARY KEY, bundle_id TEXT NOT NULL, app_name TEXT NOT NULL, title TEXT, url TEXT, domain TEXT, project TEXT, account TEXT, started_at INTEGER NOT NULL, ended_at INTEGER NOT NULL);
                 INSERT INTO sessions (bundle_id, app_name, title, started_at, ended_at) VALUES ('a', 'A', 'kept', 0, 10);
                 PRAGMA user_version = 7;",
            )
            .unwrap();
        }
        let c = open(&path).unwrap();
        let (title, private): (String, i64) = c.query_row("SELECT title, private FROM sessions", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((title.as_str(), private), ("kept", 0));
        assert_eq!(c.query_row::<i64, _, _>("PRAGMA user_version", [], |r| r.get(0)).unwrap(), SCHEMA_VERSION);
        let backups: Vec<_> = std::fs::read_dir(dir.join("backups")).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(backups.len(), 1, "the v7 file was copied aside before it changed");
        let b = Connection::open(&backups[0]).unwrap();
        assert_eq!(b.query_row::<i64, _, _>("PRAGMA user_version", [], |r| r.get(0)).unwrap(), 7);
        assert!(!b.prepare("SELECT 1 FROM pragma_table_info('sessions') WHERE name = 'private'").unwrap().exists([]).unwrap(), "the backup is the old schema");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn version_8_databases_merge_duplicate_rules_after_a_backup() {
        let dir = std::env::temp_dir().join(format!("myday-rules-migrate-{}", std::process::id()));
        let path = dir.join("myday.sqlite");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(
                "CREATE TABLE sessions (id INTEGER PRIMARY KEY, bundle_id TEXT NOT NULL, app_name TEXT NOT NULL, title TEXT, url TEXT, domain TEXT, project TEXT, account TEXT, started_at INTEGER NOT NULL, ended_at INTEGER NOT NULL, private INTEGER NOT NULL DEFAULT 0);
                 CREATE TABLE clients (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, created_at INTEGER NOT NULL);
                 INSERT INTO clients (id, name, created_at) VALUES (3, 'Glade', 0);
                 CREATE TABLE rules (id INTEGER PRIMARY KEY, position REAL NOT NULL, client_id INTEGER NOT NULL REFERENCES clients(id) ON DELETE CASCADE, app TEXT, domain TEXT, account TEXT, project TEXT, title TEXT, label TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL);
                 INSERT INTO rules (id, position, client_id, app, domain, label, created_at) VALUES
                   (36, -24, 3, 'com.google.Chrome', 'glade-website-gules.vercel.app', 'a', 1),
                   (37, -25, 3, 'com.google.Chrome', 'glade-website-phi.vercel.app', 'b', 2),
                   (38, -26, 3, 'com.google.Chrome', 'glade-website-gules.vercel.app', 'a', 3);
                 PRAGMA user_version = 8;",
            )
            .unwrap();
        }
        let c = open(&path).unwrap();
        let rows: Vec<(i64, f64)> = c.prepare("SELECT id, position FROM rules ORDER BY id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
        assert_eq!(rows, vec![(36, -26.0), (37, -25.0)], "the oldest id stays, with the twins' best position");
        assert_eq!(c.query_row::<i64, _, _>("PRAGMA user_version", [], |r| r.get(0)).unwrap(), SCHEMA_VERSION);
        let backups: Vec<_> = std::fs::read_dir(dir.join("backups")).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(backups.len(), 1);
        let b = Connection::open(&backups[0]).unwrap();
        assert_eq!(b.query_row::<i64, _, _>("SELECT COUNT(*) FROM rules", [], |r| r.get(0)).unwrap(), 3, "the backup still has the twins");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_private_focus_is_stored_with_no_title_url_or_domain() {
        let mut w = Writer::new(mem());
        let f = Focus { bundle_id: "com.google.Chrome".into(), app_name: "Chrome".into(), title: None, url: None, domain: None, project: None, account: None, private: true };
        w.apply(&[Write::OpenSession { focus: f, start: 0 }, Write::CloseSession { end: 5000 }]).unwrap();
        let (t, u, d, p): (Option<String>, Option<String>, Option<String>, i64) =
            w.conn.query_row("SELECT title, url, domain, private FROM sessions", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        assert_eq!((t, u, d, p), (None, None, None, 1));
    }

    #[test]
    fn backups_keep_the_newest_ten() {
        let dir = std::env::temp_dir().join(format!("myday-prune-{}", std::process::id()));
        let path = dir.join("myday.sqlite");
        let _ = std::fs::remove_dir_all(&dir);
        open(&path).unwrap();
        for i in 0..12 {
            backup(&path, &format!("before-1.0.{i}")).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let mut names: Vec<String> = std::fs::read_dir(dir.join("backups")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names.len(), KEEP_BACKUPS);
        assert!(names[0].ends_with("before-1.0.2.sqlite") && names[9].ends_with("before-1.0.11.sqlite"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Opens a COPY of a real database (path in MYDAY_MIGRATE_COPY) through `open`, the way the app
    /// does. Run by hand: `MYDAY_MIGRATE_COPY=/tmp/copy.sqlite cargo test --lib migrates_a_copy -- --ignored`.
    #[test]
    #[ignore]
    fn migrates_a_copy_of_a_real_database() {
        let path = PathBuf::from(std::env::var("MYDAY_MIGRATE_COPY").expect("MYDAY_MIGRATE_COPY"));
        let conn = open(&path).unwrap();
        let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        assert!(path.parent().unwrap().join("backups").read_dir().map(|d| d.count() > 0).unwrap_or(false));
    }

    #[test]
    fn newer_databases_keep_their_version() {
        let c = Connection::open_in_memory().unwrap();
        open_conn(&c).unwrap();
        c.pragma_update(None, "user_version", SCHEMA_VERSION + 3).unwrap();
        open_conn(&c).unwrap();
        let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, SCHEMA_VERSION + 3);
    }

    #[test]
    fn open_creates_the_file_and_view() {
        let dir = std::env::temp_dir().join(format!("uptime-test-{}", std::process::id()));
        let path = dir.join("nested/uptime.sqlite");
        let conn = open(&path).unwrap();
        conn.execute_batch("SELECT * FROM sessions_local").unwrap();
        assert!(path.exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod concurrent_open {
    /// Many connections opening the same new file at once all succeed (the iPhone does this on launch).
    #[test]
    fn parallel_opens_do_not_race_on_the_view() {
        let dir = std::env::temp_dir().join(format!("myday-open-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("t.sqlite");
        for _ in 0..5 {
            let hs: Vec<_> = (0..8).map(|_| { let p = path.clone(); std::thread::spawn(move || super::open(&p).map(|_| ())) }).collect();
            for h in hs {
                h.join().unwrap().unwrap();
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
