//! Myday's tables and the glue between them and `myday-core`: reading windows, events and fixes,
//! labeling them, building days and weeks, and storing your fixes.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use chrono::{Datelike, Local, NaiveDate, TimeZone};
use myday_core::catalog::Catalog;
use myday_core::classifier::{Fix, Learner};
use myday_core::day::{self, Day, DayInput, Fresh};
use myday_core::label::{Engine, When};
use myday_core::merge::Policy;
use myday_core::rules::{Conditions, Rule, RuleSet};
use myday_core::sync::new_id;
use myday_core::quick_check::{self, Question};
use myday_core::{builtin_categories, cat, window_categories, Away, CategoryDef, CategoryKind, Event, Label, Labeled, Override, Source, Window, HOUR};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = r#"
-- Devices that write into this database (this Mac, paired phones).
CREATE TABLE IF NOT EXISTS devices (
    id          TEXT PRIMARY KEY,
    kind        TEXT NOT NULL,
    name        TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    last_seen   INTEGER
);

-- Events from other sources: iPhone, Apple Health, places, calendar. Append-only.
CREATE TABLE IF NOT EXISTS events (
    id              TEXT PRIMARY KEY,
    device_id       TEXT NOT NULL,
    kind            TEXT NOT NULL,
    started_at      INTEGER NOT NULL,
    ended_at        INTEGER NOT NULL,
    utc_offset_min  INTEGER NOT NULL DEFAULT 0,
    zone            TEXT NOT NULL DEFAULT '',
    value           REAL,
    label           TEXT,
    source          TEXT,
    estimated       INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS events_started_at ON events(started_at);

-- Your edits of spans of time; they beat every engine (Q29, Q31).
CREATE TABLE IF NOT EXISTS overrides (
    id          TEXT PRIMARY KEY,
    started_at  INTEGER NOT NULL,
    ended_at    INTEGER NOT NULL,
    category    TEXT NOT NULL,
    project     TEXT,
    kind        TEXT NOT NULL DEFAULT 'relabel',
    note        TEXT,
    created_at  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS overrides_started_at ON overrides(started_at);

-- Every fix, the per-user classifier's training data. Stays on this Mac (and your devices).
CREATE TABLE IF NOT EXISTS fixes (
    id          TEXT PRIMARY KEY,
    key         TEXT NOT NULL,
    text        TEXT NOT NULL,
    category    TEXT NOT NULL,
    project     TEXT,
    secs        REAL NOT NULL,
    created_at  INTEGER NOT NULL
);

-- Labels from the batch model, stored with the model version (Q31).
CREATE TABLE IF NOT EXISTS ai_labels (
    window_id   INTEGER PRIMARY KEY,
    category    TEXT NOT NULL,
    project     TEXT,
    confidence  REAL NOT NULL,
    model       TEXT NOT NULL,
    created_at  INTEGER NOT NULL
);

-- Rules to any category, made by fixes and Quick check's "always". Checked before play and project rules.
CREATE TABLE IF NOT EXISTS category_rules (
    id          TEXT PRIMARY KEY,
    position    REAL NOT NULL,
    category    TEXT NOT NULL,
    project     TEXT,
    app         TEXT,
    domain      TEXT,
    account     TEXT,
    folder      TEXT,
    title       TEXT,
    label       TEXT NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL
);

-- Categories you added (Commute, Travel, Wellness). The built-in ones are not stored.
CREATE TABLE IF NOT EXISTS categories (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    color       TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('exclusive', 'overlay')),
    position    REAL NOT NULL
);

-- Quick check questions you skipped, so they are not asked again.
CREATE TABLE IF NOT EXISTS quick_check_skips (
    key         TEXT NOT NULL,
    day         TEXT NOT NULL,
    PRIMARY KEY (key, day)
);

-- Cards from "Help improve MyDay" (I want to contribute more): your answers, kept so a card is not asked twice.
CREATE TABLE IF NOT EXISTS contrib_answers (
    card_key            TEXT PRIMARY KEY,
    round               INTEGER NOT NULL,
    started_at          INTEGER NOT NULL,
    ended_at            INTEGER NOT NULL,
    verdict             TEXT NOT NULL,
    category            TEXT,
    project             TEXT,
    note                TEXT,
    matcher_category    TEXT,
    matcher_project     TEXT,
    matcher_confidence  REAL,
    matcher_source      TEXT,
    created_at          INTEGER NOT NULL
);

-- Session names: yours (renamed) or the local model's (checked against the titles). Anchored to a
-- time span; a card takes the name that covers most of it, yours first.
CREATE TABLE IF NOT EXISTS card_names (
    id          TEXT PRIMARY KEY,
    started_at  INTEGER NOT NULL,
    ended_at    INTEGER NOT NULL,
    name        TEXT NOT NULL,
    source      TEXT NOT NULL CHECK (source IN ('user', 'ai')),
    model       TEXT,
    created_at  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS card_names_started_at ON card_names(started_at);

-- Text read from Lite screenshots, per window. Never synced.
CREATE TABLE IF NOT EXISTS screen_text (
    id          INTEGER PRIMARY KEY,
    at          INTEGER NOT NULL,
    window_id   INTEGER,
    path        TEXT,
    text        TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS screen_text_at ON screen_text(at);

-- Matcher v3: accounts (Chrome profiles, Slack workspaces, Claude accounts) and whether each is
-- dedicated to one project. An account not listed counts as mixed until you say otherwise.
CREATE TABLE IF NOT EXISTS accounts (
    bundle_id   TEXT NOT NULL,
    pattern     TEXT NOT NULL,
    dedicated   TEXT,
    -- dedicated | mixed | unknown (seen in your windows, not asked about yet)
    kind        TEXT NOT NULL DEFAULT 'mixed',
    -- 1: the pattern is the whole account name; 0: a fragment of it
    exact       INTEGER NOT NULL DEFAULT 0,
    asked       INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (bundle_id, pattern)
);
"#;

/// Brings the accounts table up to date. Repairs rows that existed before the `kind` and `asked`
/// columns: they read as 'mixed' and not asked (idempotent: a dedicated row is dedicated, and a row
/// that is not 'unknown' was asked, since nothing else writes asked = 0 for a known account).
///
/// Builds up to 1.0.9 also wrote a fixed list of accounts into every database. That list was one
/// person's own (their clients' Chrome profiles and Slack workspaces), so the app ships none now,
/// and once per database the rows that list wrote are taken out again. Those rows are the only
/// ones with `exact = 0` (every answer and every setup row is written with `exact = 1`). They stay
/// where they are in use: in a database that has a project one of them points at.
pub fn migrate_accounts(conn: &Connection) -> rusqlite::Result<()> {
    for (column, ty) in [("kind", "TEXT NOT NULL DEFAULT 'mixed'"), ("exact", "INTEGER NOT NULL DEFAULT 0"), ("asked", "INTEGER NOT NULL DEFAULT 0")] {
        if !conn.prepare("SELECT 1 FROM pragma_table_info('accounts') WHERE name = ?1")?.exists([column])? {
            conn.execute_batch(&format!("ALTER TABLE accounts ADD COLUMN {column} {ty}"))?;
        }
    }
    // The old seed's Notion row had no workspace name, so it matched nothing and only shadowed.
    conn.execute("DELETE FROM accounts WHERE bundle_id = 'notion.id' AND pattern = ''", [])?;
    conn.execute("UPDATE accounts SET kind = 'dedicated' WHERE dedicated IS NOT NULL AND kind != 'dedicated'", [])?;
    conn.execute("UPDATE accounts SET asked = 1 WHERE kind != 'unknown' AND asked = 0", [])?;
    if setting(conn, "accounts_seed_cleared").is_none() {
        let in_use: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM accounts a JOIN clients c ON c.name = a.dedicated COLLATE NOCASE WHERE a.exact = 0 AND a.kind = 'dedicated')",
            [],
            |r| r.get(0),
        )?;
        if !in_use {
            let n = conn.execute("DELETE FROM accounts WHERE exact = 0 AND kind != 'unknown'", [])?;
            if n > 0 {
                log::info!("removed {n} account rows an older build wrote by default");
            }
        }
        set_setting(conn, "accounts_seed_cleared", "1")?;
    }
    Ok(())
}

/// The accounts table as the v3 engine reads it. A recorded 'unknown' row (an account seen but not
/// asked about) is left out: it acts as mixed anyway, and it must never shadow a row you add later.
pub fn accounts(conn: &Connection) -> rusqlite::Result<myday_core::matcher_v3::Accounts> {
    let list = conn
        .prepare("SELECT bundle_id, pattern, dedicated, exact FROM accounts WHERE kind != 'unknown'")?
        .query_map([], |r| Ok(myday_core::matcher_v3::Account { bundle_id: r.get(0)?, pattern: r.get::<_, String>(1)?.to_lowercase(), dedicated: r.get(2)?, exact: r.get::<_, i64>(3)? != 0 }))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(myday_core::matcher_v3::Accounts { list })
}

/// Adds or updates a real account row (a real row replaces a recorded 'unknown' one of the same identity).
pub fn set_account(conn: &Connection, bundle_id: &str, pattern: &str, dedicated: Option<&str>, exact: bool) -> rusqlite::Result<()> {
    let kind = if dedicated.is_some() { "dedicated" } else { "mixed" };
    conn.execute(
        "INSERT INTO accounts (bundle_id, pattern, dedicated, kind, exact, asked) VALUES (?1, ?2, ?3, ?4, ?5, 1)
         ON CONFLICT(bundle_id, pattern) DO UPDATE SET dedicated = ?3, kind = ?4, exact = ?5, asked = 1",
        params![bundle_id, pattern.to_lowercase(), dedicated, kind, exact as i64],
    )?;
    Ok(())
}

/// Records accounts seen in windows that the table does not know, as 'unknown' and not asked about,
/// so the app can ask later. They count as mixed meanwhile.
fn record_unknown_accounts(conn: &Connection, pairs: &[(String, String)]) {
    for (bundle, name) in pairs {
        let _ = conn.execute("INSERT OR IGNORE INTO accounts (bundle_id, pattern, dedicated, kind, exact, asked) VALUES (?1, ?2, NULL, 'unknown', 1, 0)", params![bundle, name]);
    }
}

/// The answer to an account question: the account is dedicated to `project`, or mixed when `project`
/// is None or blank. A real row (asked 1) replaces the recorded 'unknown' one; the engine cache key
/// hashes the accounts rows, so windows relabel on the next read.
pub fn answer_account(conn: &Connection, bundle_id: &str, name: &str, project: Option<&str>) -> Result<(), String> {
    let project = project.map(str::trim).filter(|p| !p.is_empty());
    if bundle_id.trim().is_empty() || name.trim().is_empty() {
        return Err("an account needs a bundle id and a name".into());
    }
    set_account(conn, bundle_id, name.trim(), project, true).map_err(|e| e.to_string())
}

/// Accounts seen but never asked about (recorded 'unknown', asked 0), as (bundle id, lowercase name).
pub fn unasked_accounts(conn: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    conn.prepare("SELECT bundle_id, pattern FROM accounts WHERE kind = 'unknown' AND asked = 0 ORDER BY bundle_id, pattern")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect()
}

/// Which labeling engine runs: "v3" (the default, the master model) or "v2" (the fallback you can
/// pick in settings).
pub fn matcher_is_v3(conn: &Connection) -> bool {
    setting(conn, "matcher").as_deref() != Some("v2")
}

/// Once per database: moves an existing install to the v3 matcher. Recorded with the
/// `matcher_v3_migrated` flag, so a later choice of v2 in settings sticks.
pub fn migrate_matcher_to_v3(conn: &Connection) -> rusqlite::Result<()> {
    if setting(conn, "matcher_v3_migrated").is_some() {
        return Ok(());
    }
    set_setting(conn, "matcher", "v3")?;
    set_setting(conn, "matcher_v3_migrated", "1")
}

/// The Git repositories on this Mac that your windows and rules point into: the deepest folder with a
/// `.git` at or above each folder, up to your home folder. Each folder is looked up once.
fn repo_roots(conn: &Connection) -> Vec<String> {
    let mut folders: Vec<String> = conn
        .prepare("SELECT DISTINCT project FROM sessions WHERE project LIKE '/%'")
        .and_then(|mut s| s.query_map([], |r| r.get::<_, String>(0))?.collect())
        .unwrap_or_default();
    for t in ["rules", "category_rules"] {
        let column = if t == "rules" { "project" } else { "folder" };
        if let Ok(mut s) = conn.prepare(&format!("SELECT DISTINCT {column} FROM {t} WHERE {column} LIKE '/%'")) {
            folders.extend(s.query_map([], |r| r.get::<_, String>(0)).into_iter().flatten().flatten());
        }
    }
    let finder = myday_core::matcher_v3::RepoFinder::on_disk(&std::env::var("HOME").unwrap_or_default());
    let roots: std::collections::BTreeSet<String> = folders.iter().filter_map(|f| finder.find(f, &[])).collect();
    roots.into_iter().collect()
}

/// The Claude desktop projects you linked to repos: lowercase project name to repo folder.
pub fn claude_links(conn: &Connection) -> HashMap<String, String> {
    setting(conn, "claude_repo_links").and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

/// Claude desktop projects answered "no, not a repo" in Quick check (lowercase names): never asked again.
pub fn claude_no_links(conn: &Connection) -> Vec<String> {
    setting(conn, "claude_repo_no_links").and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

/// Pairs answered "no" in Quick check, lowercase "claude project|repo": only that pair is not asked again.
pub fn claude_no_pairs(conn: &Connection) -> Vec<String> {
    setting(conn, "claude_repo_no_pairs").and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

/// "No" to one link question: this Claude project is not this repo. Only that pair is blocked.
pub fn link_claude_project_no(conn: &Connection, claude_project: &str, repo: &str) -> rusqlite::Result<()> {
    let pair = no_pair(claude_project, repo);
    let mut no = claude_no_pairs(conn);
    if !no.contains(&pair) {
        no.push(pair);
    }
    set_setting(conn, "claude_repo_no_pairs", &serde_json::to_string(&no).unwrap_or_default())
}

fn no_pair(claude_project: &str, repo: &str) -> String {
    format!("{claude_project}|{}", repo.trim_end_matches('/')).to_lowercase()
}

/// The answer to a Quick check link question. A repo folder says a Claude desktop project is that
/// repo, so both resolve to one project. An empty `repo` is the answer "no": the question is not asked again.
pub fn link_claude_project(conn: &Connection, claude_project: &str, repo: &str) -> rusqlite::Result<()> {
    let name = claude_project.to_lowercase();
    if repo.trim().is_empty() {
        let mut no = claude_no_links(conn);
        if !no.contains(&name) {
            no.push(name);
        }
        return set_setting(conn, "claude_repo_no_links", &serde_json::to_string(&no).unwrap_or_default());
    }
    let mut links = claude_links(conn);
    links.insert(name.clone(), repo.trim_end_matches('/').to_string());
    let no: Vec<String> = claude_no_links(conn).into_iter().filter(|k| *k != name).collect();
    set_setting(conn, "claude_repo_no_links", &serde_json::to_string(&no).unwrap_or_default())?;
    set_setting(conn, "claude_repo_links", &serde_json::to_string(&links).unwrap_or_default())
}

/// The answer to an unknown repo question: the repo folder is `project`. Stored as a folder rule on
/// exactly that repo (work, that project), which the v3 engine reads as the explicit repo rule at the
/// top of the repo rung.
pub fn answer_repo_project(conn: &Connection, repo: &str, project: &str) -> Result<String, String> {
    let (repo, project) = (repo.trim_end_matches('/'), project.trim());
    if !repo.starts_with('/') || project.is_empty() {
        return Err("a repo folder and a project are needed".into());
    }
    let when = Conditions { project: Some(repo.to_string()), ..Default::default() };
    let label = format!("Repo {} is {project}", myday_core::model::folder_name(repo));
    let id = add_category_rule(conn, &when, cat::WORK, Some(project), &label).map_err(|e| e.to_string())?;
    crate::sync::record(conn, "rule", Some(&id), &serde_json::json!({"when": when, "category": cat::WORK, "project": project, "label": label}));
    Ok(id)
}

/// One cached engine per database file, keyed by path, holding the fingerprint it was built from.
/// One slot per file (not one for the process) so two databases open at once, like parallel
/// tests or the dev API's sandbox copy beside the app's own file, never evict each other.
type V3Cache = Mutex<HashMap<String, (String, std::sync::Arc<myday_core::matcher_v3::EngineV3>)>>;
static ENGINE_V3: OnceLock<V3Cache> = OnceLock::new();

/// A fingerprint of everything the v3 engine is built from: the full contents of every row of the
/// rules, fixes, accounts, projects and play rules, the alias, default and Claude link settings, and
/// the folders the repo roots are computed from. Any edit, even one that keeps the length, changes it.
fn v3_fingerprint(conn: &Connection) -> rusqlite::Result<String> {
    use rusqlite::types::ValueRef;
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let queries = [
        "SELECT * FROM fixes",
        "SELECT * FROM rules",
        "SELECT * FROM category_rules",
        "SELECT * FROM play_rules",
        "SELECT * FROM clients",
        "SELECT * FROM accounts",
        "SELECT * FROM labels ORDER BY key",
        "SELECT key, value FROM settings WHERE key IN ('project_aliases', 'default_client', 'claude_repo_links', 'class_defaults')",
        "SELECT DISTINCT project FROM sessions WHERE project LIKE '/%' ORDER BY project",
    ];
    for (n, sql) in queries.iter().enumerate() {
        n.hash(&mut h);
        let Ok(mut st) = conn.prepare(sql) else { continue };
        let cols = st.column_count();
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            for i in 0..cols {
                match r.get_ref(i)? {
                    ValueRef::Null => 0u8.hash(&mut h),
                    ValueRef::Integer(v) => v.hash(&mut h),
                    ValueRef::Real(v) => v.to_bits().hash(&mut h),
                    ValueRef::Text(t) => t.hash(&mut h),
                    ValueRef::Blob(b) => b.hash(&mut h),
                }
            }
            1u8.hash(&mut h);
        }
    }
    Ok(format!("{:016x}", h.finish()))
}

/// The v3 engine: the v2 engine's rules, catalog and classifier, with account rules that hold a
/// Claude account id read by name (stored rows are not touched). Cached; rebuilt when rules,
/// fixes, accounts, projects or aliases change.
pub fn engine_v3(conn: &Connection) -> rusqlite::Result<std::sync::Arc<myday_core::matcher_v3::EngineV3>> {
    // The cache is for the one database file the app runs on; in-memory databases are never cached.
    let Some(path) = conn.path().filter(|p| !p.is_empty()) else { return Ok(std::sync::Arc::new(build_engine_v3(conn)?)) };
    let fingerprint = v3_fingerprint(conn)?;
    let cache = ENGINE_V3.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some((f, e)) = cache.lock().unwrap().get(path) {
        if *f == fingerprint {
            return Ok(e.clone());
        }
    }
    let built = std::sync::Arc::new(build_engine_v3(conn)?);
    cache.lock().unwrap().insert(path.to_string(), (fingerprint, built.clone()));
    Ok(built)
}

/// A fresh v3 engine (no cache), for tests that change its parts.
pub fn build_engine_v3(conn: &Connection) -> rusqlite::Result<myday_core::matcher_v3::EngineV3> {
    let mut base = engine(conn)?;
    // Rules written for an account id (Claude's rules hold the account's UUID) are read by the
    // name that id goes by: windows carry the label where there is one (see `windows`).
    let names: HashMap<String, String> = conn
        .prepare("SELECT key, label FROM labels")
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .unwrap_or_default();
    base.rules = myday_core::matcher_v3::with_account_names(std::mem::take(&mut base.rules), &names);
    let mut aliases = myday_core::matcher_v3::default_aliases();
    if let Some(user) = setting(conn, "project_aliases").and_then(|j| serde_json::from_str::<HashMap<String, Vec<String>>>(&j).ok()) {
        for (p, a) in user {
            aliases.entry(p).or_default().extend(a);
        }
    }
    let mut e = myday_core::matcher_v3::EngineV3::with_options(base, accounts(conn)?, aliases, repo_roots(conn));
    e.claude_links = claude_links(conn);
    e.class_defaults = class_defaults(conn);
    // Apps on no list say what they are through their App Store category (a new coding tool that
    // calls itself a developer tool is Work, fairly sure). Only this Mac's installed apps answer.
    #[cfg(target_os = "macos")]
    {
        e.app_kinds = myday_core::matcher_v3::AppKinds::with_probe(crate::capture::macos::declared_category);
    }
    Ok(e)
}

/// Your own defaults for whole kinds of apps and sites ("social feeds are Work"), from Settings >
/// Rules: the `class_defaults` setting, a JSON object of class name to category id. Unknown
/// classes and categories are left out, so a stale value never labels anything.
pub fn class_defaults(conn: &Connection) -> HashMap<myday_core::matcher_v3::Class, String> {
    let known: Vec<String> = categories(conn).into_iter().map(|c| c.id).collect();
    setting(conn, "class_defaults")
        .and_then(|j| serde_json::from_str::<HashMap<String, String>>(&j).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, c)| known.contains(c))
        .filter_map(|(k, c)| serde_json::from_value::<myday_core::matcher_v3::Class>(serde_json::Value::String(k)).ok().map(|k| (k, c)))
        .collect()
}

/// Sets (or with None clears) your default for one class. Errors on an unknown class or category.
pub fn set_class_default(conn: &Connection, class: &str, category: Option<&str>) -> Result<(), String> {
    use myday_core::matcher_v3::Class;
    let k: Class = serde_json::from_value(serde_json::Value::String(class.to_string())).map_err(|_| format!("Unknown kind: {class}"))?;
    if !Class::CHANGEABLE.contains(&k) {
        return Err(format!("{} has no default to change", k.group_name()));
    }
    let mut map: HashMap<String, String> = setting(conn, "class_defaults").and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    match category {
        Some(c) => {
            if !categories(conn).iter().any(|x| x.id == c && x.kind == CategoryKind::Exclusive) {
                return Err(format!("Unknown category: {c}"));
            }
            map.insert(k.name(), c.to_string());
        }
        None => {
            map.remove(&k.name());
        }
    }
    set_setting(conn, "class_defaults", &serde_json::to_string(&map).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// One group of apps and sites whose default you can change, for Settings > Rules.
#[derive(Debug, Clone, Serialize)]
pub struct ClassDefault {
    /// The class id stored in `class_defaults` ("scrolling").
    pub id: String,
    /// What it is called ("social feeds").
    pub name: String,
    /// The built-in category, when the class has one (AI chats and email have none: they go by
    /// what is in them).
    pub builtin: Option<String>,
    /// Your own choice, when you made one.
    pub yours: Option<String>,
    /// A few well-known members, for recognizing the group.
    pub examples: Vec<String>,
}

/// The groups of apps and sites with their built-in default and yours.
pub fn class_default_list(conn: &Connection) -> Vec<ClassDefault> {
    use myday_core::matcher_v3::Class;
    let yours = class_defaults(conn);
    let catalog = CATALOG.get_or_init(|| std::sync::Arc::new(Catalog::shipped())).clone();
    Class::CHANGEABLE
        .iter()
        .map(|c| {
            let mut examples: Vec<String> = Vec::new();
            // Members that already count as the built-in default first (Product Hunt is a feed
            // that counts as Work, so it would mislead as an example of social feeds being Play).
            let mut members: Vec<_> = catalog.entries().iter().filter(|e| e.class == Some(*c) && !e.system).collect();
            members.sort_by_key(|e| Some(e.default.as_str()) != c.category());
            for e in members {
                if !examples.contains(&e.name) && examples.len() < 5 {
                    examples.push(e.name.clone());
                }
            }
            ClassDefault { id: c.name(), name: c.group_name().to_string(), builtin: c.category().map(str::to_string), yours: yours.get(c).cloned(), examples }
        })
        .collect()
}

/// iPhone app time has no window for the matcher, so your rules and defaults are applied here: a
/// rule on the app alone (newest first), else your default for the app's kind. The event keeps
/// its name; only the category after the "|" changes.
fn relabel_phone_apps(conn: &Connection, events: &mut [Event], catalog: &Catalog) {
    let rules: Vec<(String, String)> = category_rules(conn)
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.when.domain.is_none() && r.when.title.is_none() && r.when.account.is_none() && r.when.project.is_none())
        .filter_map(|r| r.when.app.map(|a| (a, r.category)))
        .collect();
    let defaults = class_defaults(conn);
    if rules.is_empty() && defaults.is_empty() {
        return;
    }
    for e in events.iter_mut().filter(|e| e.kind == "phone.app") {
        let Some(bundle) = e.source.clone().filter(|b| !b.is_empty()) else { continue };
        let category = rules.iter().find(|(a, _)| *a == bundle).map(|(_, c)| c.clone()).or_else(|| {
            let probe = Window { bundle_id: bundle.clone(), ..Default::default() };
            catalog.lookup(&probe).and_then(|x| x.class).and_then(|c| defaults.get(&c).cloned())
        });
        if let Some(c) = category {
            let name = e.label.as_deref().and_then(|l| l.split_once('|')).map(|(n, _)| n.to_string()).or_else(|| e.label.clone()).unwrap_or_default();
            e.label = Some(format!("{name}|{c}"));
        }
    }
}

/// OCR text per window (the screen_text table, Mac only), for the v3 engine's project words. Never
/// shown, never quoted in a trace.
fn screen_texts(conn: &Connection, windows: &[Window]) -> HashMap<i64, String> {
    let mut out: HashMap<i64, String> = HashMap::new();
    let ids: std::collections::HashSet<i64> = windows.iter().map(|w| w.id).collect();
    let (Some(lo), Some(hi)) = (windows.iter().map(|w| w.start).min(), windows.iter().map(|w| w.end).max()) else { return out };
    let Ok(mut st) = conn.prepare("SELECT window_id, text FROM screen_text WHERE window_id IS NOT NULL AND at >= ?1 AND at <= ?2 AND text != ''") else { return out };
    let Ok(rows) = st.query_map(params![lo, hi], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))) else { return out };
    for (id, text) in rows.flatten() {
        if ids.contains(&id) {
            let e = out.entry(id).or_default();
            if e.len() < 6000 {
                e.push('\n');
                e.push_str(text.chars().take(6000 - e.len().min(5999)).collect::<String>().as_str());
            }
        }
    }
    out
}

pub fn local_offset_min(utc_ms: i64) -> i32 {
    Local.timestamp_millis_opt(utc_ms).single().map(|t| t.offset().local_minus_utc() / 60).unwrap_or(0)
}

pub fn zone_name() -> String {
    iana_time_zone::get_timezone().unwrap_or_default()
}

/// Local midnight to the next local midnight for `date` (YYYY-MM-DD), as UTC ms.
pub fn day_bounds(date: &str) -> Result<(i64, i64), String> {
    let d = NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|e| e.to_string())?;
    let at = |d: NaiveDate| {
        Local
            .from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap())
            .earliest()
            .map(|t| t.timestamp_millis())
            .ok_or_else(|| "no such local time".to_string())
    };
    Ok((at(d)?, at(d.succ_opt().ok_or("date out of range")?)?))
}

pub fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

pub fn date_of(utc_ms: i64) -> String {
    Local.timestamp_millis_opt(utc_ms).single().map(|t| t.format("%Y-%m-%d").to_string()).unwrap_or_else(today)
}

pub fn shift_date(date: &str, days: i64) -> String {
    NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(|d| (d + chrono::Duration::days(days)).format("%Y-%m-%d").to_string())
        .unwrap_or_else(|_| today())
}

/// The version whose What's new notes this build carries, "" when none (set by build.rs).
pub const WHATS_NEW: &str = env!("MYDAY_WHATS_NEW");

/// After an update: this build has notes, the user is past onboarding and has not dismissed or
/// read them. New users are marked as having seen their first version's notes when they finish
/// onboarding.
pub fn whats_new_pending(conn: &Connection) -> bool {
    !WHATS_NEW.is_empty() && setting(conn, "onboarded").as_deref() == Some("1") && setting(conn, "whats_new_seen").as_deref() != Some(WHATS_NEW)
}

pub fn setting(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten()
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", params![key, value])?;
    Ok(())
}

/// This Mac's device id, made once.
pub fn device_id(conn: &Connection) -> String {
    if let Some(id) = setting(conn, "device_id") {
        // Windows builds before 1.1.1 named the PC "iPhone".
        #[cfg(target_os = "windows")]
        let _ = conn.execute("UPDATE devices SET name = ?2 WHERE id = ?1 AND name = 'iPhone'", params![id, device_name()]);
        return id;
    }
    let kind = if cfg!(target_os = "ios") { "iphone" } else { "mac" };
    let id = format!("{kind}-{}", &new_id()[..12]);
    let _ = set_setting(conn, "device_id", &id);
    let _ = conn.execute("INSERT OR IGNORE INTO devices (id, kind, name, created_at) VALUES (?1, ?2, ?3, ?4)", params![id, kind, device_name(), crate::capture::now_ms()]);
    id
}

/// Takes `id` as this device's id in place of `old` (the iPhone's Keychain id after a reinstall),
/// moving what was recorded under `old` with it.
pub fn adopt_device_id(conn: &Connection, old: &str, id: &str) {
    let _ = set_setting(conn, "device_id", id);
    let _ = conn.execute("UPDATE OR IGNORE devices SET id = ?2 WHERE id = ?1", params![old, id]);
    let _ = conn.execute("DELETE FROM devices WHERE id = ?1", [old]);
    let _ = conn.execute("UPDATE events SET device_id = ?2 WHERE device_id = ?1", params![old, id]);
    let _ = conn.execute("UPDATE sessions SET device_id = ?2 WHERE device_id = ?1", params![old, id]);
}

/// This device's name as its owner set it ("Ayadi's MacBook Pro").
pub fn device_name() -> String {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("/usr/sbin/scutil")
            .args(["--get", "ComputerName"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "This Mac".into())
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var("COMPUTERNAME").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "This PC".into())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        "iPhone".into()
    }
}

pub fn categories(conn: &Connection) -> Vec<CategoryDef> {
    let mut all = builtin_categories();
    let extra: Vec<CategoryDef> = conn
        .prepare("SELECT id, name, color, kind FROM categories ORDER BY position")
        .and_then(|mut s| {
            s.query_map([], |r| {
                let kind: String = r.get(3)?;
                Ok(CategoryDef { id: r.get(0)?, name: r.get(1)?, color: r.get(2)?, kind: if kind == "overlay" { CategoryKind::Overlay } else { CategoryKind::Exclusive }, builtin: false })
            })?
            .collect()
        })
        .unwrap_or_default();
    // User categories go before Other and Untracked.
    let at = all.iter().position(|c| c.id == cat::OTHER).unwrap_or(all.len());
    for (i, c) in extra.into_iter().enumerate() {
        all.insert(at + i, c);
    }
    all
}

pub fn add_category(conn: &Connection, name: &str, color: &str, overlay: bool) -> rusqlite::Result<String> {
    let id: String = name.trim().to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    if id.is_empty() || builtin_categories().iter().any(|c| c.id == id) {
        return Err(rusqlite::Error::InvalidParameterName("that name is taken".into()));
    }
    let pos: f64 = conn.query_row("SELECT COALESCE(MAX(position), 0) + 1 FROM categories", [], |r| r.get(0))?;
    conn.execute(
        "INSERT INTO categories (id, name, color, kind, position) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, name.trim(), color, if overlay { "overlay" } else { "exclusive" }, pos],
    )?;
    Ok(id)
}

pub fn remove_category(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM categories WHERE id = ?1", [id])?;
    Ok(())
}

/// Every rule in check order: category rules (newest first), play rules, project rules.
pub fn rule_set(conn: &Connection) -> rusqlite::Result<RuleSet> {
    let mut rules: Vec<Rule> = conn
        .prepare("SELECT id, category, project, app, domain, account, folder, title, label FROM category_rules ORDER BY position DESC")?
        .query_map([], |r| {
            Ok(Rule {
                id: format!("c:{}", r.get::<_, String>(0)?),
                category: r.get(1)?,
                project: r.get(2)?,
                when: Conditions { app: r.get(3)?, domain: r.get(4)?, account: r.get(5)?, project: r.get(6)?, title: r.get(7)? },
                label: r.get(8)?,
                sets_category: true,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    for p in crate::rules::play_rules(conn)? {
        rules.push(Rule { id: format!("p:{}", p.id), when: p.when.clone(), category: cat::PLAY.into(), project: None, label: p.label.clone(), sets_category: true });
    }
    for r in crate::rules::list(conn)? {
        rules.push(Rule { id: format!("r:{}", r.id), when: r.when.clone(), category: cat::WORK.into(), project: Some(r.client.clone()), label: r.label.clone(), sets_category: false });
    }
    let default_project = crate::rules::default_client(conn)?.map(|c| c.name);
    Ok(RuleSet { rules, default_project })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryRuleView {
    pub id: String,
    pub category: String,
    pub project: Option<String>,
    pub label: String,
    /// The conditions, not flattened: `when.project` is a folder, not the rule's project.
    pub when: Conditions,
}

pub fn category_rules(conn: &Connection) -> rusqlite::Result<Vec<CategoryRuleView>> {
    conn.prepare("SELECT id, category, project, app, domain, account, folder, title, label FROM category_rules ORDER BY position DESC")?
        .query_map([], |r| {
            Ok(CategoryRuleView {
                id: r.get(0)?,
                category: r.get(1)?,
                project: r.get(2)?,
                label: r.get(8)?,
                when: Conditions { app: r.get(3)?, domain: r.get(4)?, account: r.get(5)?, project: r.get(6)?, title: r.get(7)? },
            })
        })?
        .collect()
}

pub fn add_category_rule(conn: &Connection, when: &Conditions, category: &str, project: Option<&str>, label: &str) -> rusqlite::Result<String> {
    if when.is_empty() {
        return Err(rusqlite::Error::InvalidParameterName("a rule needs a condition".into()));
    }
    // A rule for the same conditions replaces the old one.
    conn.execute(
        "DELETE FROM category_rules WHERE app IS ?1 AND domain IS ?2 AND account IS ?3 AND folder IS ?4 AND title IS ?5",
        params![when.app, when.domain, when.account, when.project, when.title],
    )?;
    let id = new_id();
    let pos: f64 = conn.query_row("SELECT COALESCE(MAX(position), 0) + 1 FROM category_rules", [], |r| r.get(0))?;
    let label = if label.is_empty() { when.describe() } else { label.to_string() };
    conn.execute(
        "INSERT INTO category_rules (id, position, category, project, app, domain, account, folder, title, label, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![id, pos, category, project, when.app, when.domain, when.account, when.project, when.title, label, crate::capture::now_ms()],
    )?;
    if let Some(p) = project.filter(|_| category == cat::WORK) {
        ensure_project(conn, p)?;
    }
    Ok(id)
}

pub fn remove_category_rule(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM category_rules WHERE id = ?1", [id])?;
    Ok(())
}

/// Projects live in the `clients` table (renamed in the UI, Q30).
pub fn ensure_project(conn: &Connection, name: &str) -> rusqlite::Result<()> {
    if !name.trim().is_empty() {
        conn.execute("INSERT OR IGNORE INTO clients (name, created_at) VALUES (?1, ?2)", params![name.trim(), crate::capture::now_ms()])?;
    }
    Ok(())
}

/// Your fixes, the classifier's training data. Bulk copies made by the sync echo bug (more than
/// five fixes with the same moment and project) are left out: they are not things you said.
pub fn fixes(conn: &Connection) -> rusqlite::Result<Vec<Fix>> {
    conn.prepare(
        "SELECT key, text, category, project, secs FROM fixes f
         WHERE (SELECT COUNT(*) FROM fixes g WHERE g.created_at = f.created_at AND IFNULL(g.project, '') = IFNULL(f.project, '')) <= 5
         ORDER BY created_at",
    )?
        .query_map([], |r| Ok(Fix { key: r.get(0)?, text: r.get(1)?, category: r.get(2)?, project: r.get(3)?, secs: r.get(4)? }))?
        .collect()
}

/// A private browser window as the rest of the app sees it: time only. Whatever an older row or a
/// synced one carries, no title, address, domain, project or account gets past here, and the
/// stand-in app id keeps rules and Quick check answers from attaching to the real browser.
pub fn hide_private(mut w: Window) -> Window {
    w.private = true;
    w.bundle_id = crate::capture::private::BUNDLE_ID.into();
    w.app_name = crate::capture::private::NAME.into();
    w.title = None;
    w.domain = None;
    w.project = None;
    w.account = None;
    w.screen_text = None;
    w
}

/// What a private window is labeled: Other, and unsure on purpose so Quick check may ask. Your own
/// fix (a relabel) still wins over it.
fn private_label() -> Label {
    Label {
        category: "other".into(),
        project: None,
        confidence: 0.5,
        source: Source::Default,
        why: "Private browsing: counted as time only".into(),
        model: None,
        trace: Vec::new(),
        split: None,
    }
}

fn mark_private(mut ls: Vec<Labeled>) -> Vec<Labeled> {
    for l in ls.iter_mut().filter(|l| l.window.private && l.label.source != Source::Edit) {
        l.label = private_label();
    }
    ls
}

pub fn windows(conn: &Connection, start: i64, end: i64) -> rusqlite::Result<Vec<Window>> {
    let me = device_id(conn);
    conn.prepare(
        "SELECT s.id, s.device_id, s.bundle_id, s.app_name, s.title, s.domain, s.project, COALESCE(l.label, s.account), s.started_at, s.ended_at, s.utc_offset_min, s.private
         FROM sessions s LEFT JOIN labels l ON l.key = s.account
         WHERE s.ended_at > ?1 AND s.started_at < ?2 ORDER BY s.started_at",
    )?
    .query_map(params![start, end], |r| {
        let device: String = r.get(1)?;
        let private = r.get::<_, i64>(11)? != 0;
        let w = Window {
            id: r.get(0)?,
            device_id: if device.is_empty() { me.clone() } else { device },
            bundle_id: r.get(2)?,
            app_name: r.get(3)?,
            title: r.get(4)?,
            domain: r.get(5)?,
            project: r.get(6)?,
            account: r.get(7)?,
            start: r.get(8)?,
            end: r.get(9)?,
            utc_offset_min: r.get(10)?,
            screen_text: None,
            private,
        };
        Ok(if private { hide_private(w) } else { w })
    })?
    .collect()
}

pub fn away(conn: &Connection, start: i64, end: i64) -> rusqlite::Result<Vec<Away>> {
    conn.prepare("SELECT kind, started_at, ended_at FROM breaks WHERE ended_at > ?1 AND started_at < ?2 ORDER BY started_at")?
        .query_map(params![start, end], |r| Ok(Away { kind: r.get(0)?, start: r.get(1)?, end: r.get(2)? }))?
        .collect()
}

pub fn events(conn: &Connection, start: i64, end: i64) -> rusqlite::Result<Vec<Event>> {
    conn.prepare(
        "SELECT id, device_id, kind, started_at, ended_at, utc_offset_min, zone, value, label, source, estimated FROM events
         WHERE ended_at >= ?1 AND started_at < ?2 ORDER BY started_at",
    )?
    .query_map(params![start, end], |r| {
        Ok(Event {
            id: r.get(0)?,
            device_id: r.get(1)?,
            kind: r.get(2)?,
            start: r.get(3)?,
            end: r.get(4)?,
            utc_offset_min: r.get(5)?,
            zone: r.get(6)?,
            value: r.get(7)?,
            label: r.get(8)?,
            source: r.get(9)?,
            estimated: r.get::<_, i64>(10)? != 0,
        })
    })?
    .collect()
}

/* ---------- Pause ---------- */

/// The spans tracking was paused, oldest first: the `pause_log` setting, kept by
/// `set_paused_until`. Pause means nothing is recorded for that time, by any source: capture stops,
/// and data that arrives later about a paused span (iPhone app use from Biome, Health, places, the
/// TV, browser history) is cut out of it when stored.
pub fn pauses(conn: &Connection) -> Vec<(i64, i64)> {
    setting(conn, "pause_log").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Whether tracking is paused at `now`.
pub fn paused_now(conn: &Connection, now: i64) -> bool {
    setting(conn, "paused_until").and_then(|v| v.parse::<i64>().ok()).is_some_and(|t| t > now)
}

/// Sets `paused_until` (a time in ms; a past time or "0" resumes) and keeps the pause log in step:
/// a new pause starts a span at `now`, a longer one stretches the open span, resuming early
/// closes it at `now`. The last 500 spans are kept.
pub fn set_paused_until(conn: &Connection, value: &str, now: i64) -> rusqlite::Result<()> {
    let until = value.trim().parse::<i64>().unwrap_or(0);
    let mut log = pauses(conn);
    let open = log.last().is_some_and(|&(s, e)| s <= now && e > now);
    if until > now {
        match log.last_mut() {
            Some(last) if open => last.1 = until,
            _ => log.push((now, until)),
        }
    } else if open {
        if let Some(last) = log.last_mut() {
            last.1 = now;
        }
    }
    log.retain(|&(s, e)| e > s);
    if log.len() > 500 {
        log.drain(..log.len() - 500);
    }
    set_setting(conn, "pause_log", &serde_json::to_string(&log).unwrap_or_else(|_| "[]".into()))?;
    set_setting(conn, "paused_until", value)
}

/// `start..end` with paused time cut out. A span wholly inside a pause is None; one that a pause
/// cuts keeps its longest unpaused piece (a night's sleep stays a night when you paused for
/// half an hour at 11 PM).
pub fn outside_pauses(pauses: &[(i64, i64)], start: i64, end: i64) -> Option<(i64, i64)> {
    let mut pieces = vec![(start, end)];
    for &(ps, pe) in pauses {
        pieces = pieces
            .into_iter()
            .flat_map(|(s, e)| {
                if pe <= s || ps >= e {
                    vec![(s, e)]
                } else {
                    [(s, ps.max(s)), (pe.min(e), e)].into_iter().filter(|(a, b)| b > a).collect()
                }
            })
            .collect();
    }
    if start == end {
        // A moment (a count with no span): kept unless it falls in a pause.
        return (!pauses.iter().any(|&(ps, pe)| start >= ps && start < pe)).then_some((start, end));
    }
    pieces.into_iter().max_by_key(|(s, e)| e - s)
}

/// Stores an event if its id is new. Returns whether it was new. Time that falls in a pause is
/// cut out first (see `pauses`); an event wholly inside one is not stored.
pub fn insert_event(conn: &Connection, e: &Event) -> rusqlite::Result<bool> {
    let log = pauses(conn);
    let clipped;
    let e = if log.is_empty() {
        e
    } else {
        let Some((start, end)) = outside_pauses(&log, e.start, e.end) else { return Ok(false) };
        clipped = Event { start, end, ..e.clone() };
        &clipped
    };
    let n = conn.execute(
        // The same id again with a later end or a new label updates it (a visit still going, a
        // place that got its name); an identical one changes nothing and is not sent on.
        "INSERT INTO events (id, device_id, kind, started_at, ended_at, utc_offset_min, zone, value, label, source, estimated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT(id) DO UPDATE SET ended_at = excluded.ended_at, label = excluded.label, value = excluded.value
         WHERE events.ended_at IS NOT excluded.ended_at OR events.label IS NOT excluded.label OR events.value IS NOT excluded.value",
        params![e.id, e.device_id, e.kind, e.start, e.end, e.utc_offset_min, e.zone, e.value, e.label, e.source, e.estimated as i64],
    )?;
    Ok(n > 0)
}

pub fn overrides(conn: &Connection, start: i64, end: i64) -> rusqlite::Result<Vec<Override>> {
    conn.prepare("SELECT id, started_at, ended_at, category, project, kind, note FROM overrides WHERE ended_at > ?1 AND started_at < ?2 ORDER BY created_at")?
        .query_map(params![start, end], |r| Ok(Override { id: r.get(0)?, start: r.get(1)?, end: r.get(2)?, category: r.get(3)?, project: r.get(4)?, kind: r.get(5)?, note: r.get(6)? }))?
        .collect()
}

pub fn ai_labels(conn: &Connection, start: i64, end: i64) -> rusqlite::Result<HashMap<i64, Label>> {
    let rows: Vec<(i64, Label)> = conn
        .prepare(
            "SELECT a.window_id, a.category, a.project, a.confidence, a.model FROM ai_labels a JOIN sessions s ON s.id = a.window_id
             WHERE s.ended_at > ?1 AND s.started_at < ?2",
        )?
        .query_map(params![start, end], |r| {
            let model: String = r.get(4)?;
            Ok((r.get(0)?, Label { category: r.get(1)?, project: r.get(2)?, confidence: r.get(3)?, source: Source::Ai, why: format!("Labeled by {model} while you were away"), model: Some(model), trace: Vec::new(), split: None }))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows.into_iter().collect())
}

pub fn store_ai_label(conn: &Connection, window_id: i64, category: &str, project: Option<&str>, confidence: f64, model: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO ai_labels (window_id, category, project, confidence, model, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![window_id, category, project, confidence, model, crate::capture::now_ms()],
    )?;
    Ok(())
}

struct LearnerCache {
    count: usize,
    last: i64,
    learner: Learner,
}

static LEARNER: OnceLock<Mutex<Option<LearnerCache>>> = OnceLock::new();
static CATALOG: OnceLock<std::sync::Arc<Catalog>> = OnceLock::new();

/// The label engine with your rules and a classifier trained on every fix so far. The classifier
/// is retrained only when fixes change.
pub fn engine(conn: &Connection) -> rusqlite::Result<Engine> {
    let (count, last): (i64, i64) = conn.query_row("SELECT COUNT(*), COALESCE(MAX(created_at), 0) FROM fixes", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let cache = LEARNER.get_or_init(|| Mutex::new(None));
    let learner = {
        let mut guard = cache.lock().unwrap();
        let fresh = matches!(&*guard, Some(c) if c.count == count as usize && c.last == last);
        if !fresh {
            let learner = Learner::train(&fixes(conn)?);
            *guard = Some(LearnerCache { count: count as usize, last, learner });
        }
        guard.as_ref().unwrap().learner.clone()
    };
    let catalog = CATALOG.get_or_init(|| std::sync::Arc::new(Catalog::shipped())).clone();
    let cats = window_categories(&categories(conn));
    let mut engine = Engine::new(rule_set(conn)?, catalog, learner, cats);
    for c in crate::rules::clients(conn)? {
        if !engine.project_names.contains(&c.name) {
            engine.project_names.push(c.name);
        }
    }
    Ok(engine)
}

/// Labels windows: edits, rules, stored AI labels, then the fast engine.
/// Claude threads whose window showed no project take the one known for the thread: the
/// remembered thread list (`claude-threads.json`), else any other window of the same thread that
/// had one (read from the screen, or set by a fix), else the project picker in the window's
/// screenshots when it names exactly one known Claude project. Left alone otherwise: the engine
/// then tries the neighbours, and never the default project.
fn fill_claude_threads(conn: &Connection, windows: &mut [Window]) {
    fill_claude_threads_with(conn, windows, true)
}

/// `from_fix`: false leaves out the project your fixes gave a thread (used when scoring against
/// your own answers, so an answer does not feed itself).
pub(crate) fn fill_claude_threads_with(conn: &Connection, windows: &mut [Window], from_fix: bool) {
    const APP: &str = "com.anthropic.claudefordesktop";
    if !windows.iter().any(|w| w.bundle_id == APP && w.project.is_none() && w.title.as_deref().is_some_and(|t| t.starts_with("Thread: "))) {
        return;
    }
    let memory: HashMap<String, String> = conn
        .path()
        .filter(|p| !p.is_empty())
        .map(|p| std::path::Path::new(p).with_file_name("claude-threads.json"))
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let mut known: Vec<String> = conn
        .prepare("SELECT DISTINCT project FROM sessions WHERE bundle_id = ?1 AND project IS NOT NULL AND project NOT LIKE '%/%'")
        .and_then(|mut s| s.query_map([APP], |r| r.get::<_, String>(0))?.collect())
        .unwrap_or_default();
    known.extend(memory.values().cloned());
    known.sort();
    known.dedup();
    for w in windows.iter_mut().filter(|w| w.bundle_id == APP && w.project.is_none()) {
        let Some(thread) = w.title.as_deref().and_then(|t| t.strip_prefix("Thread: ")).map(str::to_string) else { continue };
        let from_history = || {
            conn.query_row(
                "SELECT project FROM sessions WHERE bundle_id = ?1 AND title = ?2 AND project IS NOT NULL ORDER BY started_at DESC LIMIT 1",
                params![APP, format!("Thread: {thread}")],
                |r| r.get::<_, String>(0),
            )
            .ok()
        };
        let from_fix_project = || {
            conn.query_row(
                "SELECT o.project FROM sessions s JOIN overrides o ON o.kind = 'relabel' AND o.project IS NOT NULL
                   AND o.started_at <= (s.started_at + s.ended_at) / 2 AND o.ended_at > (s.started_at + s.ended_at) / 2
                 WHERE s.bundle_id = ?1 AND s.title = ?2 ORDER BY o.created_at DESC LIMIT 1",
                params![APP, format!("Thread: {thread}")],
                |r| r.get::<_, String>(0),
            )
            .ok()
        };
        w.project = memory.get(&thread).cloned().or_else(from_history).or_else(|| if from_fix { from_fix_project() } else { None }).or_else(|| picker_project(conn, w.id, &known));
    }
}

/// The Claude project picker sits in the toolbar, so it is among the first lines read from the
/// window's screenshots. The known project those lines name, when every screenshot agrees on one.
fn picker_project(conn: &Connection, window_id: i64, known: &[String]) -> Option<String> {
    let texts: Vec<String> = conn
        .prepare("SELECT text FROM screen_text WHERE window_id = ?1 AND text != ''")
        .and_then(|mut s| s.query_map([window_id], |r| r.get(0))?.collect())
        .ok()?;
    let mut found: Vec<&String> = texts
        .iter()
        .flat_map(|t| t.lines().take(15))
        .filter_map(|l| {
            let l = l.trim();
            let l = l.strip_suffix(" v").or_else(|| l.strip_suffix('⌄')).unwrap_or(l).trim();
            known.iter().find(|k| k.eq_ignore_ascii_case(l))
        })
        .collect();
    found.sort();
    found.dedup();
    (found.len() == 1).then(|| found[0].clone())
}

/// Matcher v3 over windows already filled with their Claude threads. Screen text is loaded for the
/// engine only and cleared again: no OCR leaves the labeller.
pub fn label_windows_v3(conn: &Connection, e: &myday_core::matcher_v3::EngineV3, mut windows: Vec<Window>, ov: &[Override], ai: &HashMap<i64, Label>) -> rusqlite::Result<Vec<Labeled>> {
    let mut texts = screen_texts(conn, &windows);
    for w in windows.iter_mut() {
        w.screen_text = texts.remove(&w.id);
    }
    let labels = e.label_all(&windows, ov, ai);
    record_unknown_accounts(conn, &e.unknown_accounts(&windows));
    for w in windows.iter_mut() {
        w.screen_text = None;
    }
    Ok(mark_private(windows.into_iter().zip(labels).map(|(window, label)| Labeled { window, label }).collect()))
}

/// A labeled window with what the engine said before your edit, when an edit changed it.
pub struct Judged {
    pub window: Window,
    pub label: Label,
    /// The label without your edit; `None` when no edit applied (it is `label`).
    pub matcher: Option<Label>,
}

impl Judged {
    pub fn matcher(&self) -> &Label {
        self.matcher.as_ref().unwrap_or(&self.label)
    }
}

/// Labels windows with the engine the `matcher` setting names. `engine` is the old engine, used only
/// when the setting is not "v3" (`labeled` skips building it then).
pub fn label_windows(conn: &Connection, engine: &Engine, windows: Vec<Window>, start: i64, end: i64) -> rusqlite::Result<Vec<Labeled>> {
    Ok(judge_windows(conn, engine, windows, start, end)?.into_iter().map(|j| Labeled { window: j.window, label: j.label }).collect())
}

/// `label_windows`, keeping the engine's own label beside the final one (for data contributions).
pub fn judge_windows(conn: &Connection, engine: &Engine, mut windows: Vec<Window>, start: i64, end: i64) -> rusqlite::Result<Vec<Judged>> {
    fill_claude_threads(conn, &mut windows);
    let ov = overrides(conn, start, end)?;
    let ai = ai_labels(conn, start, end)?;
    if matcher_is_v3(conn) {
        let e = engine_v3(conn)?;
        // The matcher's own label (no edits) is kept beside the final one, as on the v2 path.
        let bare: Vec<Override> = ov.iter().filter(|o| o.kind != "relabel").cloned().collect();
        let has_edit = ov.iter().any(|o| o.kind == "relabel");
        let plain = if has_edit { Some(label_windows_v3(conn, &e, windows.clone(), &bare, &ai)?) } else { None };
        let fin = label_windows_v3(conn, &e, windows, &ov, &ai)?;
        return Ok(fin
            .into_iter()
            .enumerate()
            .map(|(i, l)| {
                let mid = l.window.start + (l.window.end - l.window.start) / 2;
                let edited = ov.iter().any(|o| o.kind == "relabel" && o.start <= mid && o.end > mid);
                let matcher = if edited { plain.as_ref().map(|p| p[i].label.clone()) } else { None };
                Judged { window: l.window, label: l.label, matcher }
            })
            .collect());
    }
    let near: Vec<_> = windows.iter().map(|w| engine.neighbour_project(w, &windows)).collect();
    Ok(windows
        .into_iter()
        .zip(near)
        .map(|(w, near)| {
            let mid = w.start + (w.end - w.start) / 2;
            let edit = ov.iter().rev().find(|o| o.kind == "relabel" && o.start <= mid && o.end > mid);
            let matcher = edit.map(|_| engine.label_with(&w, None, ai.get(&w.id), near.clone()));
            let mut label = engine.label_with(&w, edit, ai.get(&w.id), near);
            if w.private && label.source != Source::Edit {
                label = private_label();
            }
            Judged { window: w, label, matcher }
        })
        .collect())
}

pub fn policy(conn: &Connection) -> Policy {
    setting(conn, "merge_policy").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectInfo {
    pub name: String,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub logo: Option<String>,
    #[serde(default)]
    pub archived: bool,
    /// personal | client
    #[serde(default = "personal_kind")]
    pub kind: String,
}

fn personal_kind() -> String {
    "personal".into()
}

#[derive(Debug, Clone, Serialize)]
pub struct DayView {
    pub date: String,
    pub day: Day,
    pub categories: Vec<CategoryDef>,
    pub projects: Vec<ProjectInfo>,
    /// Unsure minutes and blocks, for the Quick check prompt.
    pub unsure_blocks: usize,
    pub unsure_ms: i64,
    pub is_today: bool,
    pub devices: Vec<DeviceInfo>,
    /// Today, and a past day still settling: the time up to which every source of data has
    /// reported (the iPhone's sync, its app time, a TV in use), so the day before it will not change
    /// by itself. Now when nothing is behind; the day's end when the day is complete. None on the
    /// phone (the Mac's view carries it) and on a settled past day.
    pub sorted_until: Option<i64>,
    /// The sources behind `sorted_until`, each with how recent its data is. By name, for apps
    /// from before `sources`; new code reads `sources`.
    pub settle: Vec<SettleSource>,
    /// Today, and a past day still settling, on the Mac: when it last fetched every late source
    /// and sorted the day (`settle_now`: a click on a chip, or opening the app after 10 minutes).
    /// None before the first sort, on the phone (the Mac's view carries it) and on a settled day.
    pub sorted_at: Option<i64>,
    /// The devices the day is built from, by kind, each with when it last reported: the chips
    /// beside the date ("Computer", "Phone", "TV"). Empty where `sorted_at` is None by rule.
    pub sources: Vec<DaySource>,
    /// Time inside the day that is estimated (backfilled from before MyDay was installed).
    pub estimated_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceInfo {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub last_seen: Option<i64>,
}

pub fn devices(conn: &Connection) -> Vec<DeviceInfo> {
    conn.prepare("SELECT id, kind, name, last_seen FROM devices ORDER BY created_at")
        .and_then(|mut s| s.query_map([], |r| Ok(DeviceInfo { id: r.get(0)?, kind: r.get(1)?, name: r.get(2)?, last_seen: r.get(3)? }))?.collect())
        .unwrap_or_default()
}

pub fn project_infos(conn: &Connection) -> Vec<ProjectInfo> {
    conn.prepare("SELECT name, color, icon, logo, archived, kind FROM clients ORDER BY archived, name COLLATE NOCASE")
        .and_then(|mut s| s.query_map([], |r| Ok(ProjectInfo { name: r.get(0)?, color: r.get(1)?, icon: r.get(2)?, logo: r.get(3)?, archived: r.get::<_, i64>(4)? != 0, kind: r.get(5)? }))?.collect())
        .unwrap_or_default()
}

/// Project changes from the app or another device: add, rename, color, archive, kind, delete.
pub fn project_op(conn: &Connection, op: &str, name: &str, new_name: Option<&str>, color: Option<&str>, archived: Option<bool>, kind: Option<&str>) -> Result<(), String> {
    let e = |e: rusqlite::Error| e.to_string();
    let name = name.trim();
    if name.is_empty() {
        return Err("a project needs a name".into());
    }
    match op {
        "add" => {
            ensure_project(conn, name).map_err(e)?;
            if let Some(c) = color {
                conn.execute("UPDATE clients SET color = ?2 WHERE name = ?1", params![name, c]).map_err(e)?;
            }
        }
        "rename" => {
            let to = new_name.map(str::trim).filter(|n| !n.is_empty()).ok_or("a new name is needed")?;
            conn.execute("UPDATE clients SET name = ?2 WHERE name = ?1", params![name, to]).map_err(e)?;
            for table in ["category_rules", "overrides", "fixes", "ai_labels"] {
                conn.execute(&format!("UPDATE {table} SET project = ?2 WHERE project = ?1"), params![name, to]).map_err(e)?;
            }
        }
        "color" => {
            ensure_project(conn, name).map_err(e)?;
            conn.execute("UPDATE clients SET color = ?2 WHERE name = ?1", params![name, color]).map_err(e)?;
        }
        "archive" => {
            conn.execute("UPDATE clients SET archived = ?2 WHERE name = ?1", params![name, archived.unwrap_or(true) as i64]).map_err(e)?;
        }
        "delete" => {
            // The project, its own rules and every pointer to it go; the time itself stays and is
            // sorted again by what's left. A category rule keeps its category without the project.
            let id: Option<i64> = conn.query_row("SELECT id FROM clients WHERE name = ?1", params![name], |r| r.get(0)).ok();
            if let Some(id) = id {
                conn.execute("DELETE FROM rules WHERE client_id = ?1", params![id]).map_err(e)?;
                conn.execute("DELETE FROM settings WHERE key = 'default_client' AND value = ?1", params![id.to_string()]).map_err(e)?;
                conn.execute("DELETE FROM clients WHERE id = ?1", params![id]).map_err(e)?;
            }
            for table in ["category_rules", "overrides", "fixes", "ai_labels"] {
                conn.execute(&format!("UPDATE {table} SET project = NULL WHERE project = ?1 COLLATE NOCASE"), params![name]).map_err(e)?;
            }
        }
        "kind" => {
            let kind = kind.filter(|k| *k == "personal" || *k == "client").ok_or("a project is personal or client")?;
            ensure_project(conn, name).map_err(e)?;
            conn.execute("UPDATE clients SET kind = ?2 WHERE name = ?1", params![name, kind]).map_err(e)?;
        }
        _ => return Err(format!("unknown project change {op}")),
    }
    Ok(())
}

/// Whether `host` is a site on the public web that MyDay may ask for its icon. Not an address
/// (`192.168.1.1`), not a one-word or home-network name (`router`, `nas.local`, `wiki.corp`): a
/// request to those would be MyDay reaching into a private network because a page was open.
pub fn public_host(host: &str) -> bool {
    let h = host.trim().trim_end_matches('.').to_lowercase();
    if h.is_empty() || h.len() > 253 || !h.contains('.') || h.chars().any(|c| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')) {
        return false;
    }
    if h.parse::<std::net::IpAddr>().is_ok() || h.split('.').any(|l| l.is_empty() || l.starts_with('-') || l.ends_with('-')) {
        return false;
    }
    let tld = h.rsplit('.').next().unwrap_or("");
    // A real top-level name has a letter (so `10.0.0.1`-like names are out) and is not one of the
    // names kept for private networks and testing.
    const PRIVATE: [&str; 13] = ["local", "localhost", "localdomain", "internal", "intranet", "lan", "home", "corp", "private", "test", "example", "invalid", "arpa"];
    tld.chars().any(|c| c.is_ascii_alphabetic()) && !PRIVATE.contains(&tld)
}

/// Whether `url` is an https address on a public host (see `public_host`).
fn public_https(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| u.scheme() == "https" && u.username().is_empty() && u.password().is_none() && u.port_or_known_default() == Some(443) && u.host_str().is_some_and(public_host))
}

/// Names for the phone's visits without asking anyone: "Home" for the spot `home` (where most
/// nights were spent), else "Place A", "Place B", … in the order each spot was first visited, a
/// spot being every visit within about 150 m of its first. `visits` are (latitude, longitude,
/// arrived); the names come back in the same order. No lookup leaves the phone (Apple's
/// geocoder is not used): naming and merging places is the person's job, later.
pub fn place_names(visits: &[(f64, f64, i64)], home: Option<(f64, f64)>) -> Vec<String> {
    let near = |a: (f64, f64), b: (f64, f64)| {
        let dlat = (a.0 - b.0) * 111_000.0;
        let dlon = (a.1 - b.1) * 111_000.0 * a.0.to_radians().cos();
        dlat * dlat + dlon * dlon < 150.0 * 150.0
    };
    let mut order: Vec<usize> = (0..visits.len()).collect();
    order.sort_by_key(|&i| visits[i].2);
    let mut spots: Vec<(f64, f64)> = Vec::new();
    let mut out = vec![String::new(); visits.len()];
    for i in order {
        let p = (visits[i].0, visits[i].1);
        if home.is_some_and(|h| near(h, p)) {
            out[i] = "Home".into();
            continue;
        }
        let n = match spots.iter().position(|s| near(*s, p)) {
            Some(n) => n,
            None => {
                spots.push(p);
                spots.len() - 1
            }
        };
        out[i] = if n < 26 { format!("Place {}", (b'A' + n as u8) as char) } else { format!("Place {}", n + 1) };
    }
    out
}

/// What MyDay says it is when it asks a site for its icon: itself, not a browser.
pub const ICON_USER_AGENT: &str = concat!("MyDay/", env!("CARGO_PKG_VERSION"), " (site icon; +https://trymyday.com/privacy)");

/// Icons for the catalog's sites, built into the app (`scripts/site-icons.py` makes the pack on
/// the build machine), so lists show real logos without MyDay asking any site for anything.
static BUNDLED_SITE_ICONS: &str = include_str!("../data/site-icons.json");

/// The built-in icon for a site, or for the nearest parent domain that has one
/// (docs.github.com finds github.com). Never a request.
pub fn bundled_site_icon(domain: &str) -> Option<&'static str> {
    // One picture is kept once however many domains use it: `domains` points into `icons`.
    #[derive(serde::Deserialize, Default)]
    struct Pack {
        #[serde(default)]
        icons: Vec<String>,
        #[serde(default)]
        domains: HashMap<String, usize>,
    }
    static PACK: OnceLock<Pack> = OnceLock::new();
    let pack = PACK.get_or_init(|| serde_json::from_str(BUNDLED_SITE_ICONS).unwrap_or_default());
    let mut d = domain.trim().trim_start_matches("www.").to_lowercase();
    loop {
        if let Some(u) = pack.domains.get(&d).and_then(|&i| pack.icons.get(i)) {
            return Some(u.as_str());
        }
        // Stop before a bare top-level name ("com") or a two-part one with nothing left to strip.
        let (_, rest) = d.split_once('.')?;
        if !rest.contains('.') {
            return None;
        }
        d = rest.to_string();
    }
}

/// Whether MyDay may ask sites (and Slack's avatar host) for icons it doesn't have built in:
/// Settings › Privacy › Site icons, OFF unless the person switches it on (Ayadi, Dec 7 2026:
/// "fetching off by default with an opt in"). It is a new setting, `site_icons_live`, so every
/// install starts off, including those where the old `site_icons` was on by default. Every path
/// that fetches an icon checks this; built-in and already saved icons are shown either way.
pub fn icons_may_fetch(conn: &Connection) -> bool {
    setting(conn, "site_icons_live").as_deref() == Some("on")
}

/// `icons_may_fetch` for code that holds only the database's path. A database that can't be
/// opened counts as "off": no request without a yes.
pub fn icons_may_fetch_at(db_path: &std::path::Path) -> bool {
    crate::store::open(db_path).is_ok_and(|c| icons_may_fetch(&c))
}

/// One https GET for an icon or the page that names it, at most 400 KB. Redirects are followed by
/// hand, at most three, and each step must again be https on a public host: a site cannot send
/// the request on to a private address or to plain http.
fn fetch_public(url: &str) -> Option<Vec<u8>> {
    let mut url = url.to_string();
    for _ in 0..4 {
        if !public_https(&url) {
            return None;
        }
        let out = std::process::Command::new("/usr/bin/curl")
            .args(["-sS", "--proto", "=https", "--max-redirs", "0", "--max-time", "5", "--max-filesize", "400000", "-A", ICON_USER_AGENT, "-o", "-", "-w", "\n%{http_code} %{redirect_url}", "--"])
            .arg(&url)
            .output()
            .ok()?;
        // The body, then one last line the request adds: the status and where a redirect points.
        let cut = out.stdout.iter().rposition(|b| *b == b'\n')?;
        let tail = String::from_utf8_lossy(&out.stdout[cut + 1..]).to_string();
        let (code, next) = tail.split_once(' ').unwrap_or((tail.as_str(), ""));
        let code: u16 = code.trim().parse().ok()?;
        match code {
            200..=299 if cut > 0 && cut <= 400_000 => return Some(out.stdout[..cut].to_vec()),
            300..=399 if !next.trim().is_empty() => url = next.trim().to_string(),
            _ => return None,
        }
    }
    None
}

/// The address a page names as its icon, made absolute against the page's own site.
fn declared_icon(html: &str, domain: &str) -> Option<String> {
    let lower = html.to_lowercase();
    let mut href = None;
    for (i, _) in lower.match_indices("<link") {
        let tag = &html[i..html[i..].find('>').map(|e| i + e).unwrap_or(html.len())];
        let tl = tag.to_lowercase();
        if tl.contains("rel=\"icon\"") || tl.contains("rel=\"shortcut icon\"") || tl.contains("rel=icon") || tl.contains("apple-touch-icon") {
            if let Some(h) = tag.split("href=").nth(1) {
                let h = h.trim_start_matches(['"', '\'']);
                let h: String = h.chars().take_while(|c| *c != '"' && *c != '\'' && *c != ' ').collect();
                href = Some(h);
                if tl.contains("apple-touch-icon") {
                    break;
                }
            }
        }
    }
    let h = href.filter(|h| !h.is_empty())?;
    let base = url::Url::parse(&format!("https://{domain}/")).ok()?;
    Some(base.join(&h).ok()?.to_string())
}

/// A site's real icon (apple-touch-icon, the page's declared icon, or favicon.ico) as a data URL,
/// fetched once from the site itself and cached in `icons/sites/`. None when the site has none, or
/// when it is not a public site (see `public_host`): those are never asked.
pub fn site_icon_data_url(db_path: &std::path::Path, domain: &str) -> Option<String> {
    site_icon(db_path, domain, true)
}

/// The cached icon only: never a request.
pub fn cached_site_icon_data_url(db_path: &std::path::Path, domain: &str) -> Option<String> {
    site_icon(db_path, domain, false)
}

fn site_icon(db_path: &std::path::Path, domain: &str, fetch: bool) -> Option<String> {
    use base64::Engine;
    let d = domain.trim().trim_start_matches("www.").to_lowercase();
    // A name that is safe as a file name; whether it may be asked for its icon is decided below.
    if d.is_empty() || !d.contains('.') || d.contains("..") || d.chars().any(|c| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')) {
        return None;
    }
    // Built into the app: no request, whatever the switch says.
    if let Some(u) = bundled_site_icon(&d) {
        return Some(u.to_string());
    }
    let dir = db_path.with_file_name("icons").join("sites");
    let file = dir.join(format!("{d}.img"));
    let missing = dir.join(format!("{d}.none"));
    if missing.exists() {
        return None;
    }
    let mime = |b: &[u8]| -> Option<&'static str> {
        if b.starts_with(&[0x89, b'P', b'N', b'G']) {
            Some("image/png")
        } else if b.starts_with(&[0xFF, 0xD8]) {
            Some("image/jpeg")
        } else if b.starts_with(&[0, 0, 1, 0]) {
            Some("image/x-icon")
        } else if b.starts_with(b"GIF") {
            Some("image/gif")
        } else if b.len() > 12 && &b[8..12] == b"WEBP" {
            Some("image/webp")
        } else if String::from_utf8_lossy(&b[..b.len().min(300)]).contains("<svg") {
            Some("image/svg+xml")
        } else {
            None
        }
    };
    let bytes = match std::fs::read(&file) {
        Ok(b) => Some(b),
        // Not cached: asked only of a public site, and only when asking is allowed.
        Err(_) if !fetch || !public_host(&d) => return None,
        Err(_) => {
            let image = |url: &str| fetch_public(url).filter(|b| mime(b).is_some());
            let mut found = None;
            for path in ["/apple-touch-icon.png", "/apple-touch-icon-precomposed.png"] {
                found = image(&format!("https://{d}{path}"));
                if found.is_some() {
                    break;
                }
            }
            if found.is_none() {
                // The icon the page declares, wherever it is hosted, as long as that is public https.
                if let Some(html) = fetch_public(&format!("https://{d}/")) {
                    if let Some(url) = declared_icon(&String::from_utf8_lossy(&html), &d) {
                        found = image(&url);
                    }
                }
            }
            if found.is_none() {
                found = image(&format!("https://{d}/favicon.ico"));
            }
            let _ = std::fs::create_dir_all(&dir);
            match &found {
                Some(b) => {
                    let _ = std::fs::write(&file, b);
                }
                None => {
                    let _ = std::fs::write(&missing, b"");
                }
            }
            found
        }
    };
    let b = bytes?;
    Some(format!("data:{};base64,{}", mime(&b)?, base64::engine::general_purpose::STANDARD.encode(&b)))
}

/// Icons for many sites at once. What is cached comes straight from disk; the rest are fetched a
/// few at a time instead of one after another (each can take several seconds). With `fetch` false
/// nothing is requested at all.
pub fn site_icons(db_path: &std::path::Path, domains: &[String], fetch: bool) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut todo: Vec<&String> = Vec::new();
    for d in domains {
        match cached_site_icon_data_url(db_path, d) {
            Some(u) => {
                out.insert(d.clone(), u);
            }
            None => todo.push(d),
        }
    }
    if !fetch {
        return out;
    }
    for batch in todo.chunks(6) {
        let found: Vec<(String, Option<String>)> = std::thread::scope(|s| {
            let handles: Vec<_> = batch.iter().map(|d| s.spawn(move || ((*d).clone(), site_icon_data_url(db_path, d)))).collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        out.extend(found.into_iter().filter_map(|(d, u)| u.map(|u| (d, u))));
    }
    out
}

/// An app's icon as a PNG data URL, cached in `icons/` next to the database (Mac only).
pub fn icon_data_url(db_path: &std::path::Path, bundle_id: &str) -> Option<String> {
    use base64::Engine;
    if bundle_id.is_empty() || bundle_id.contains('/') || bundle_id.contains("..") {
        return None;
    }
    let dir = db_path.with_file_name("icons");
    let file = dir.join(format!("{bundle_id}.png"));
    let missing = dir.join(format!("{bundle_id}.none"));
    if missing.exists() {
        return None;
    }
    let bytes = match std::fs::read(&file) {
        Ok(b) => Some(b),
        Err(_) => {
            #[cfg(target_os = "macos")]
            let fresh = crate::capture::macos::app_icon_png(bundle_id, &dir.join("tmp"));
            #[cfg(not(target_os = "macos"))]
            let fresh: Option<Vec<u8>> = None;
            let _ = std::fs::create_dir_all(&dir);
            match &fresh {
                Some(b) => {
                    let _ = std::fs::write(&file, b);
                }
                None => {
                    let _ = std::fs::write(&missing, b"");
                }
            }
            fresh
        }
    };
    bytes.map(|b| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(b)))
}

/// Labeled windows for a range, with margins as the day needs.
pub fn labeled(conn: &Connection, start: i64, end: i64) -> rusqlite::Result<Vec<Labeled>> {
    let mut w = windows(conn, start, end)?;
    if matcher_is_v3(conn) {
        fill_claude_threads(conn, &mut w);
        return label_windows_v3(conn, &*engine_v3(conn)?, w, &overrides(conn, start, end)?, &ai_labels(conn, start, end)?);
    }
    let e = engine(conn)?;
    label_windows(conn, &e, w, start, end)
}

/// Everything one day is built from: windows, away spans, events, your added blocks, categories
/// and the merge policy, from 12 h before to 12 h after (the margins find sleep across midnight).
struct DayParts {
    windows: Vec<Labeled>,
    away: Vec<Away>,
    events: Vec<Event>,
    added: Vec<Override>,
    cats: Vec<CategoryDef>,
    policy: Policy,
}

/// The id of the People event made for a chat or call window, so a breakdown finds the window.
const PEOPLE_WINDOW: &str = "window:";

/// The kind of the People event made for a chat app's time on the iPhone (`day::overlay_spans`
/// counts it; nothing stores it).
pub const PHONE_CHAT: &str = "phone.chat";

/// The rule of yours that sorts an iPhone app's time: the first one that holds for the app alone
/// (the phone tells us the app, never a site, an account or a title). A rule you made for
/// WhatsApp on the Mac names the same app on the iPhone.
pub fn phone_rule<'r>(rules: &'r RuleSet, bundle: &str) -> Option<&'r myday_core::rules::Rule> {
    rules.first_match(&Window { bundle_id: bundle.to_string(), ..Default::default() })
}

/// The iPhone's app time as the day reads it. A stored row carries the catalog's category from
/// its import; a rule of yours for the app wins over it here, when time is shown, like every
/// rule (nothing stored changes, so removing the rule puts the catalog's back). And a personal
/// chat app held for 30 seconds or more counts as People on top of whatever its category is,
/// the Mac's rule for chat windows.
fn phone_apps(events: &mut Vec<Event>, catalog: &Catalog, rules: &RuleSet) {
    let mut chats = Vec::new();
    for e in events.iter_mut().filter(|e| e.kind == "phone.app") {
        let Some(bundle) = e.source.clone() else { continue };
        if let Some(r) = phone_rule(rules, &bundle) {
            // An overlay is not a place for time to sit: People is Play, as for windows.
            let category = match r.category.as_str() {
                cat::PEOPLE => cat::PLAY,
                cat::MOVE => cat::OTHER,
                c => c,
            };
            let name = e.label.as_deref().and_then(|l| l.split_once('|')).map(|(n, _)| n.to_string()).unwrap_or_else(|| bundle.clone());
            e.label = Some(format!("{name}|{category}"));
        }
        let chat = catalog.lookup(&Window { bundle_id: bundle, ..Default::default() }).is_some_and(|x| x.is_chat_app());
        if chat && e.end - e.start >= 30_000 {
            let name = e.label.as_deref().and_then(|l| l.split_once('|')).map(|(n, _)| n.to_string());
            chats.push(Event { id: format!("{PHONE_CHAT}:{}", e.id), device_id: e.device_id.clone(), kind: PHONE_CHAT.into(), start: e.start, end: e.end, utc_offset_min: e.utc_offset_min, label: name, source: Some("iPhone".into()), ..Default::default() });
        }
    }
    events.extend(chats);
}

fn day_parts(conn: &Connection, start: i64, end: i64) -> Result<DayParts, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let (ms, me) = (start - 12 * HOUR, end + 12 * HOUR);
    let mut windows = labeled(conn, ms, me).map_err(e)?;
    let mut away = away(conn, ms, me).map_err(e)?;
    let mut events = events(conn, ms, me).map_err(e)?;
    let catalog = CATALOG.get_or_init(|| std::sync::Arc::new(Catalog::shipped())).clone();
    // A call seen before and after a quiet keyboard went on through it: the idle rows inside it
    // go to the window that was in front, and the whole call counts as People (`calls`). Done
    // here, on what was read, so the ribbon, totals, cards, breakdowns and the week all see the
    // same day and nothing stored changes.
    myday_core::calls::apply(&mut windows, &mut away, &mut events, &catalog);
    relabel_phone_apps(conn, &mut events, &catalog);
    // Messaging and calls on the computer count as People too, an overlay on their own category
    // (Play by default, Work once you say so). One rule for every chat and call window, whatever
    // its category: 30 seconds or more, so a glance at a chat is not time with someone. A window
    // you labeled People is already one.
    for l in windows.iter().filter(|l| l.window.ms() >= 30_000 && l.label.category != cat::PEOPLE) {
        if catalog.people(&l.window) || catalog.chat(&l.window) {
            events.push(Event { id: format!("{PEOPLE_WINDOW}{}", l.window.id), device_id: l.window.device_id.clone(), kind: "call".into(), start: l.window.start, end: l.window.end, label: Some(l.window.plain_label()), source: Some(l.window.app_name.clone()), ..Default::default() });
        }
    }
    if events.iter().any(|e| e.kind == "phone.app") {
        phone_apps(&mut events, &catalog, &rule_set(conn).map_err(e)?);
    }
    let added: Vec<Override> = overrides(conn, ms, me).map_err(e)?.into_iter().filter(|o| o.kind == "add").collect();
    Ok(DayParts { windows, away, events, added, cats: categories(conn), policy: policy(conn) })
}

/// How far each source's data reaches, for the sleep estimate (`day::Fresh`): a night is not called
/// over while a device that was quiet has simply not reported yet.
///
/// On the Mac: its own windows up to now; the iPhone's app time up to its last Biome sync to this
/// Mac (`biome_synced_at`); the phone's own motion and Health up to its last file to reach the Mac.
/// On the iPhone: the Mac up to its newest day sent here, and the iPhone's app time as that day
/// says; its own motion and Health up to its last read (`own_read_at`). A phone not heard from in
/// a week is left out (an old phone would flag every night).
pub fn fresh_sources(conn: &Connection, now: i64) -> Vec<Fresh> {
    use myday_core::day::source;
    let week = 7 * 24 * HOUR;
    let recent = |at: i64| now - at < week;
    let num = |k: &str| setting(conn, k).and_then(|s| s.parse::<i64>().ok());
    let mut out = Vec::new();
    let mut add = |s: &str, until: i64| out.push(Fresh { source: s.into(), until });
    if cfg!(mobile) {
        let newest: Option<(String, i64)> = conn.query_row("SELECT json, at FROM day_snapshots ORDER BY at DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?))).optional().ok().flatten();
        if let Some((json, at)) = newest {
            add(source::MAC, at);
            let theirs = serde_json::from_str::<serde_json::Value>(&json).ok().and_then(|v| v.pointer("/day/fresh").cloned()).and_then(|f| serde_json::from_value::<Vec<Fresh>>(f).ok()).unwrap_or_default();
            if let Some(f) = theirs.into_iter().find(|f| f.source == source::IPHONE) {
                add(source::IPHONE, f.until);
            }
        }
        if let Some(at) = num("own_read_at") {
            add(source::MOTION, at);
        }
    } else {
        add(source::MAC, now);
        if let Some(at) = num("biome_synced_at").filter(|at| recent(*at)) {
            add(source::IPHONE, at);
        }
        let phone: Option<i64> = conn.query_row("SELECT MAX(last_seen) FROM devices WHERE kind = 'iphone'", [], |r| r.get(0)).ok().flatten();
        if let Some(at) = phone.filter(|at| recent(*at)) {
            add(source::MOTION, at);
        }
    }
    out
}

pub fn build_day(conn: &Connection, date: &str, now: i64) -> Result<DayView, String> {
    let (start, end) = day_bounds(date)?;
    let DayParts { windows, away, events, added, cats, policy } = day_parts(conn, start, end)?;
    let fresh = fresh_sources(conn, now);
    let mut day = day::build(&DayInput { start, end, now, windows: &windows, away: &away, events: &events, added: &added, categories: &cats, policy: &policy, fresh: &fresh });
    apply_names(conn, &mut day.cards);
    let estimated_ms = mark_estimated(&mut day, &estimated_spans(conn, start - 12 * HOUR, end + 12 * HOUR).map_err(|e| e.to_string())?, start, end);
    // Unsure time only counts where Quick check would ask about it (same predicate).
    let estimated = estimated_ids(conn, start, end).map_err(|e| e.to_string())?;
    let floor = ask_floor(now);
    let going: Vec<String> = windows.iter().filter(|l| l.window.end > now - quick_check::SETTLE_MS).map(|l| l.window.key()).collect();
    let candidates: Vec<&Labeled> = windows.iter().filter(|l| l.window.end > start && l.window.start < end && l.label.to_ask() && askable(&l.window, &estimated, floor, now) && !going.contains(&l.window.key())).collect();
    // Like Quick check, nothing under three minutes in all (the same thing's windows summed).
    let mut per_key: HashMap<String, i64> = HashMap::new();
    for l in &candidates {
        *per_key.entry(l.window.key()).or_default() += l.window.ms();
    }
    let min_ms = (quick_check::MIN_ASK_MINUTES * myday_core::MINUTE as f64) as i64;
    let unsure: Vec<&Labeled> = candidates.into_iter().filter(|l| per_key[&l.window.key()] >= min_ms).collect();
    let mut keys: Vec<String> = unsure.iter().map(|l| l.window.key()).collect();
    keys.sort();
    keys.dedup();
    // Today's "N to check" is what Quick check has to ask now (its threshold, its three-minute
    // floor, your skips, yesterday's leftovers), all of it, not only the cards on show.
    let unsure_blocks = if date == date_of(now) { quick_check_upto(conn, now, true, usize::MAX).map(|v| v.questions.len()).unwrap_or(keys.len()) } else { keys.len() };
    let devices = devices(conn);
    // Today, and a past day while late data can still arrive: who it is built from, and when
    // each last reported.
    #[cfg(desktop)]
    let sources = (date == today() || day.settling).then(|| late_sources(conn, &devices, now));
    #[cfg(not(desktop))]
    let sources: Option<Vec<DaySource>> = None;
    let settle = sources.as_ref().map(|s| (sorted_until(s, start, end, now), settle_names(s, now)));
    Ok(DayView {
        date: date.to_string(),
        unsure_ms: unsure.iter().map(|l| l.window.end.min(end) - l.window.start.max(start)).sum(),
        unsure_blocks,
        day,
        categories: cats,
        projects: project_infos(conn),
        is_today: date == today(),
        estimated_ms,
        devices,
        sorted_until: settle.as_ref().map(|(t, _)| *t),
        settle: settle.map(|(_, s)| s).unwrap_or_default(),
        sorted_at: sources.as_ref().and_then(|s| s.iter().find(|s| s.kind == SOURCE_COMPUTER).map(|s| s.at)),
        sources: sources.unwrap_or_default(),
    })
}

/// One place the day's data still comes from, and how recent its data is (Unix ms).
#[derive(Debug, Clone, Serialize)]
pub struct SettleSource {
    pub name: String,
    pub at: i64,
}

/// The kinds of `DaySource`. The UI shows one chip for each of computer, phone and tv; the
/// phone's app time is a note on the Phone chip, never a chip or a time of its own.
pub const SOURCE_COMPUTER: &str = "computer";
pub const SOURCE_PHONE: &str = "phone";
pub const SOURCE_PHONE_APPS: &str = "phone_apps";
pub const SOURCE_TV: &str = "tv";

/// A device the day is built from and when it last reported (Unix ms). `at` is, by `kind`:
/// computer, when this Mac last fetched everything and sorted the day; phone, when the iPhone
/// last synced with the Mac; phone_apps, when macOS last received the iPhone's app time; tv, when
/// the TV was last read.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DaySource {
    pub kind: &'static str,
    pub name: String,
    pub at: i64,
}

/// A source this far behind does not hold `sorted_until` (an old phone should not hold the day
/// forever), and a TV not read for this long is not in use.
const SETTLE_STALE_MS: i64 = 3 * 24 * HOUR;

/// The setting `settle_now` writes when it ends: when the day was last sorted (Unix ms).
pub const SORTED_AT: &str = "sorted_at";

/// The sources of a day from what is known about each: this Mac's name and last sort, the
/// devices table, when the iPhone's app time last arrived, and the TVs in use with their last
/// read. One phone at most: the one seen most recently (a reinstalled phone leaves an old row
/// behind), however long ago, so a sync that broke stays in sight as it does in Settings. A
/// device the person does not have gets no entry.
pub fn day_sources(devices: &[DeviceInfo], me: &str, sorted_at: Option<i64>, app_time: Option<i64>, tvs: &[(String, i64)], now: i64) -> Vec<DaySource> {
    let mut out = Vec::new();
    if let Some(at) = sorted_at {
        let name = devices.iter().find(|d| d.id == me).map(|d| d.name.clone()).unwrap_or_else(|| "Mac".into());
        out.push(DaySource { kind: SOURCE_COMPUTER, name, at });
    }
    let phone = devices.iter().filter(|d| d.kind == "iphone" && d.last_seen.is_some()).max_by_key(|d| d.last_seen);
    if let Some(d) = phone {
        out.push(DaySource { kind: SOURCE_PHONE, name: d.name.clone(), at: d.last_seen.unwrap_or(now) });
    }
    // With or without the iPhone app: macOS hands over the iPhone's app time by itself.
    if let Some(at) = app_time {
        out.push(DaySource { kind: SOURCE_PHONE_APPS, name: "iPhone app time".into(), at });
    }
    for (name, at) in tvs.iter().filter(|(_, at)| *at > now - SETTLE_STALE_MS) {
        out.push(DaySource { kind: SOURCE_TV, name: name.clone(), at: *at });
    }
    out
}

/// Up to when the day will not change by itself: the oldest of the phone's last sync and the
/// TVs' last reads (now with neither), kept inside the day. The iPhone's app time is left out:
/// iOS sends it about hourly by design, and it used to hold this an hour back all day.
pub fn sorted_until(sources: &[DaySource], start: i64, end: i64, now: i64) -> i64 {
    let upto = sources.iter().filter(|s| (s.kind == SOURCE_PHONE || s.kind == SOURCE_TV) && s.at > now - SETTLE_STALE_MS).map(|s| s.at).min().unwrap_or(now);
    upto.min(now).min(end).max(start)
}

/// `sources` as the list by name that apps from before it read (a phone paired with this Mac
/// that has not been updated): every late source heard from in the last 3 days, not the Mac.
fn settle_names(sources: &[DaySource], now: i64) -> Vec<SettleSource> {
    sources.iter().filter(|s| s.kind != SOURCE_COMPUTER && s.at > now - SETTLE_STALE_MS).map(|s| SettleSource { name: s.name.clone(), at: s.at }).collect()
}

/// On the Mac: the day's sources as they stand. The Mac's own windows are live; what comes later
/// is the iPhone's sync (sleep, steps, workouts, places), its app time (Biome, which macOS
/// receives within the hour or so) and a TV in use. A TV that is off or idle is left out (it
/// keeps its history and fills in at the next read).
#[cfg(desktop)]
fn late_sources(conn: &Connection, devices: &[DeviceInfo], now: i64) -> Vec<DaySource> {
    let app_time = (crate::biome::readable() && !crate::biome::iphones().is_empty()).then(crate::biome::last_sync).flatten();
    let mut tvs: Vec<(String, i64)> = Vec::new();
    if let Some(db) = conn.path().filter(|p| !p.is_empty()) {
        for s in crate::tv::read_status(std::path::Path::new(db)).into_values() {
            if s.state == "ok" && s.added.unwrap_or(0) > 0 {
                if let Some(t) = s.last_pull {
                    tvs.push((s.tv.name.clone(), t));
                }
            }
        }
    }
    tvs.sort();
    let sorted_at = setting(conn, SORTED_AT).and_then(|v| v.parse::<i64>().ok());
    day_sources(devices, &device_id(conn), sorted_at, app_time, &tvs, now)
}

/// Whether a sort is due: never sorted, or longer ago than `max_age_ms` (a clock set back counts
/// as due, so a wrong time cannot hold it off). `settle_now` asks this before an automatic run.
pub fn sort_due(sorted_at: Option<i64>, now: i64, max_age_ms: i64) -> bool {
    sorted_at.is_none_or(|t| now - t > max_age_ms || t > now)
}

#[derive(Debug, Clone, Serialize)]
pub struct WeekDay {
    pub date: String,
    pub weekday: String,
    pub totals: Vec<day::Total>,
    pub projects: Vec<day::Total>,
    pub length_ms: i64,
    pub elapsed_ms: i64,
    pub estimated_ms: i64,
}

/// Seven days ending on `date`'s week (Monday to Sunday).
pub fn build_week(conn: &Connection, date: &str, now: i64) -> Result<Vec<WeekDay>, String> {
    let d = NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|e| e.to_string())?;
    let monday = d - chrono::Duration::days(d.weekday().num_days_from_monday() as i64);
    let mut out = Vec::new();
    for i in 0..7 {
        let day = monday + chrono::Duration::days(i);
        let ds = day.format("%Y-%m-%d").to_string();
        let (start, _) = day_bounds(&ds)?;
        if start > now {
            out.push(WeekDay { date: ds, weekday: day.format("%a").to_string(), totals: Vec::new(), projects: Vec::new(), length_ms: 24 * HOUR, elapsed_ms: 0, estimated_ms: 0 });
            continue;
        }
        let v = build_day(conn, &ds, now)?;
        out.push(WeekDay { date: ds, weekday: day.format("%a").to_string(), totals: v.day.totals, projects: v.day.projects, length_ms: v.day.length_ms, elapsed_ms: v.day.elapsed_ms, estimated_ms: v.estimated_ms });
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct WindowDetail {
    pub window: Window,
    pub label: Label,
    pub url: Option<String>,
    pub screen_text: Option<String>,
    /// Backfilled from before MyDay was installed, not measured.
    pub estimated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct BlockDetail {
    pub start: i64,
    pub end: i64,
    pub windows: Vec<WindowDetail>,
    pub events: Vec<Event>,
    pub screenshots: Vec<String>,
    /// What "always" would make a rule of: the longest window's conditions, in words.
    pub always: Option<AlwaysRule>,
    /// Overlays you added over this time (People from block detail or Quick check), so they can be undone.
    #[serde(default)]
    pub added: Vec<AddedOverlay>,
    /// What the Mac saw while nobody was at it, cut to the block and in order: the screen locked,
    /// the Mac asleep, or no keyboard or mouse. So an Away block can say why it is one.
    #[serde(default)]
    pub away: Vec<Away>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddedOverlay {
    pub id: String,
    pub category: String,
    pub start: i64,
    pub end: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlwaysRule {
    pub when: Conditions,
    pub text: String,
}

/// The rule "always treat this as …" makes: the site, or the app (plus its folder).
pub fn always_rule(w: &Window) -> AlwaysRule {
    let when = match (&w.domain, &w.project) {
        (Some(d), _) => Conditions { domain: Some(d.trim_start_matches("www.").to_string()), ..Default::default() },
        (None, Some(p)) => Conditions { app: Some(w.bundle_id.clone()), project: Some(p.clone()), ..Default::default() },
        (None, None) => Conditions { app: Some(w.bundle_id.clone()), account: w.account.clone(), ..Default::default() },
    };
    let text = match (&w.domain, &w.project, &w.account) {
        (Some(d), _, _) => d.trim_start_matches("www.").to_string(),
        (None, Some(p), _) if claude_project_of(w).is_some() => format!("Claude project {p}"),
        (None, Some(p), _) => format!("{} in {}", w.app_name, myday_core::folder_name(p)),
        (None, None, Some(a)) => format!("{} ({a})", w.app_name),
        _ => w.app_name.clone(),
    };
    AlwaysRule { when, text }
}

/// The events of `[start, end)` as `block_detail` gives them (place visits named, each once), without
/// its windows, screen text, screenshots or away time: what a whole-day panel needs, quickly.
pub fn panel_events(conn: &Connection, start: i64, end: i64) -> Result<Vec<Event>, String> {
    let all = events(conn, start, end).map_err(|e| e.to_string())?;
    let keep: Vec<String> = myday_core::day::place_visits(&all).iter().map(|v| v.id.clone()).collect();
    Ok(all.into_iter().filter(|v| v.kind != "place.visit" || keep.contains(&v.id)).collect())
}

pub fn block_detail(conn: &Connection, start: i64, end: i64, screens_dir: &std::path::Path) -> Result<BlockDetail, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let ls = labeled(conn, start, end).map_err(e)?;
    let urls: HashMap<i64, String> = conn
        .prepare("SELECT id, url FROM sessions WHERE ended_at > ?1 AND started_at < ?2 AND url IS NOT NULL AND private = 0")
        .and_then(|mut s| s.query_map(params![start, end], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(e)?;
    // A private window is time only: nothing kept from before it was left alone (an address, text
    // read from the screen, a screenshot) is handed back with it, by window or by time.
    let texts: HashMap<i64, String> = conn
        .prepare(
            "SELECT t.window_id, group_concat(t.text, char(10)) FROM screen_text t JOIN sessions s ON s.id = t.window_id
             WHERE t.at >= ?1 AND t.at < ?2 AND s.private = 0 GROUP BY t.window_id",
        )
        .and_then(|mut s| s.query_map(params![start, end], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(e)?;
    let shots: Vec<String> = conn
        .prepare(
            "SELECT t.path FROM screen_text t WHERE t.at >= ?1 AND t.at < ?2 AND t.path IS NOT NULL
               AND NOT EXISTS (SELECT 1 FROM sessions s WHERE s.private = 1 AND (s.id = t.window_id OR (s.started_at <= t.at AND s.ended_at >= t.at)))
             ORDER BY t.at",
        )
        .and_then(|mut s| s.query_map(params![start, end], |r| r.get::<_, String>(0))?.collect())
        .map_err(e)?;
    let shots = shots.into_iter().filter(|p| std::path::Path::new(p).starts_with(screens_dir) && std::path::Path::new(p).exists()).collect();
    let always = ls.iter().max_by_key(|l| l.window.end.min(end) - l.window.start.max(start)).map(|l| always_rule(&l.window));
    let estimated = estimated_ids(conn, start, end).map_err(e)?;
    let windows = ls
        .into_iter()
        .map(|l| WindowDetail { estimated: estimated.contains(&l.window.id), url: urls.get(&l.window.id).cloned(), screen_text: texts.get(&l.window.id).map(|t| t.chars().take(2000).collect()), window: l.window, label: l.label })
        .collect();
    // Place visits as the Places lane shows them: named, each once.
    let all = events(conn, start, end).map_err(e)?;
    let keep: Vec<String> = myday_core::day::place_visits(&all).iter().map(|v| v.id.clone()).collect();
    let events = all.into_iter().filter(|v| v.kind != "place.visit" || keep.contains(&v.id)).collect();
    let added = conn
        .prepare("SELECT id, category, started_at, ended_at FROM overrides WHERE kind = 'add' AND ended_at > ?1 AND started_at < ?2")
        .and_then(|mut s| s.query_map(params![start, end], |r| Ok(AddedOverlay { id: r.get(0)?, category: r.get(1)?, start: r.get(2)?, end: r.get(3)? }))?.collect())
        .map_err(e)?;
    // The away rows as the day counts them (`day_parts`), not as stored: a quiet keyboard inside
    // a call is the call, and must not be listed here as time away.
    let (ds, de) = day_bounds(&date_of(start))?;
    let away = day_parts(conn, ds, de)?.away.into_iter().filter(|a| a.end > start && a.start < end).map(|a| Away { kind: a.kind, start: a.start.max(start), end: a.end.min(end) }).collect();
    Ok(BlockDetail { start, end, windows, events, screenshots: shots, always, added, away })
}

/// Your fix of a block: an override for the span, a training fix per window, and with `always`, a
/// rule from the longest window. Returns the rule id when one was made.
#[allow(clippy::too_many_arguments)]
pub fn fix_block(conn: &Connection, start: i64, end: i64, window_ids: &[i64], category: &str, project: Option<&str>, always: bool, span: bool) -> Result<Option<String>, String> {
    fix_block_inner(conn, start, end, window_ids, category, project, always, span, true)
}

/// `record`: false when applying another device's fix, so it is not sent back (an echo loop).
#[allow(clippy::too_many_arguments)]
pub fn fix_block_inner(conn: &Connection, start: i64, end: i64, window_ids: &[i64], category: &str, project: Option<&str>, always: bool, span: bool, record: bool) -> Result<Option<String>, String> {
    // One fix is one write: the override, a training row per window, the change for the other
    // devices and the rule either all land or none does (and the disk is flushed once, not per row).
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let rule = fix_block_writes(&tx, start, end, window_ids, category, project, always, span, record)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(rule)
}

#[allow(clippy::too_many_arguments)]
fn fix_block_writes(conn: &Connection, start: i64, end: i64, window_ids: &[i64], category: &str, project: Option<&str>, always: bool, span: bool, record: bool) -> Result<Option<String>, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let now = crate::capture::now_ms();
    let project = project.filter(|p| !p.trim().is_empty() && category == cat::WORK);
    if let Some(p) = project {
        ensure_project(conn, p).map_err(e)?;
    }
    let ws: Vec<Window> = windows(conn, start, end).map_err(e)?.into_iter().filter(|w| window_ids.is_empty() || window_ids.contains(&w.id)).collect();
    // A span override covers everything in it, other projects included. With windows picked, only
    // those windows change; a bare span is for time nothing recorded (and outside assistants).
    let span = span && window_ids.is_empty();
    // The same relabel twice (from two sync paths) is stored once.
    let insert = |s: i64, en: i64| -> Result<(), String> {
        conn.execute("DELETE FROM overrides WHERE started_at = ?1 AND ended_at = ?2 AND kind = 'relabel'", params![s, en]).map_err(e)?;
        conn.execute(
            "INSERT INTO overrides (id, started_at, ended_at, category, project, kind, note, created_at) VALUES (?1, ?2, ?3, ?4, ?5, 'relabel', NULL, ?6)",
            params![new_id(), s, en, category, project, now],
        )
        .map_err(e)?;
        Ok(())
    };
    if span {
        insert(start, end)?;
    }
    for w in &ws {
        let when = When::of(w.start, w.utc_offset_min);
        let secs = (w.end.min(end) - w.start.max(start)).max(0) as f64 / 1000.0;
        conn.execute(
            "INSERT INTO fixes (id, key, text, category, project, secs, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![new_id(), w.key(), w.features_text(when.local_hour, when.weekend), category, project, secs, now],
        )
        .map_err(e)?;
        if !span {
            // A window-level fix: an override for that window's span.
            insert(w.start, w.end)?;
        }
    }
    if record {
        crate::sync::record(conn, "fix", None, &serde_json::json!({"start": start, "end": end, "category": category, "project": project, "windows": ws.iter().map(|w| (w.start, w.end)).collect::<Vec<_>>()}));
    }
    if always {
        if let Some(w) = ws.iter().max_by_key(|w| w.end.min(end) - w.start.max(start)) {
            let r = always_rule(w);
            let id = add_category_rule(conn, &r.when, category, project, &r.text).map_err(e)?;
            if record {
                crate::sync::record(conn, "rule", Some(&id), &serde_json::json!({"when": r.when, "category": category, "project": project, "label": r.text}));
            }
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// A block you add for time nothing recorded (gym without the phone).
pub fn add_block(conn: &Connection, start: i64, end: i64, category: &str, project: Option<&str>, note: Option<&str>) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO overrides (id, started_at, ended_at, category, project, kind, note, created_at) VALUES (?1, ?2, ?3, ?4, ?5, 'add', ?6, ?7)",
        params![new_id(), start, end, category, project, note, crate::capture::now_ms()],
    )?;
    Ok(())
}

pub fn remove_override(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM overrides WHERE id = ?1", [id])?;
    Ok(())
}

/// Ids of the estimated (backfilled) windows touching `[start, end)`.
fn estimated_ids(conn: &Connection, start: i64, end: i64) -> rusqlite::Result<std::collections::HashSet<i64>> {
    conn.prepare("SELECT id FROM sessions WHERE estimated = 1 AND ended_at > ?1 AND started_at < ?2")?.query_map(params![start, end], |r| r.get(0))?.collect()
}

/// The estimated windows touching `[start, end)` as (start, end) spans.
fn estimated_spans(conn: &Connection, start: i64, end: i64) -> rusqlite::Result<Vec<(i64, i64)>> {
    conn.prepare("SELECT started_at, ended_at FROM sessions WHERE estimated = 1 AND ended_at > ?1 AND started_at < ?2 ORDER BY started_at")?
        .query_map(params![start, end], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect()
}

/// Marks the segments that estimated windows cover by more than half as estimated (the sleep
/// segments already are, from another cause, and stay as they are). Returns the estimated time
/// inside `[start, end)`.
fn mark_estimated(day: &mut Day, spans: &[(i64, i64)], start: i64, end: i64) -> i64 {
    let covered = |a: i64, b: i64| -> i64 { spans.iter().map(|&(s, e)| (e.min(b) - s.max(a)).max(0)).sum() };
    for seg in day.ribbon.iter_mut().chain(day.lanes.iter_mut().flat_map(|l| l.segments.iter_mut())) {
        if !seg.estimated && seg.category != cat::SLEEP && covered(seg.start, seg.end) * 2 > seg.end - seg.start {
            seg.estimated = true;
        }
    }
    covered(start, end)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickCheckView {
    /// morning (yesterday's unsure blocks) | evening (today's, plus yesterday's leftovers) | none
    pub mode: String,
    pub questions: Vec<Question>,
    /// What "always" would make for each question, by key.
    pub always: HashMap<String, String>,
    /// More about a block question's own windows, by key: what its rule would name.
    #[serde(default)]
    pub about: HashMap<String, QuestionAbout>,
    pub date: String,
}

/// What a block question's longest window names, for the card: whether "always" makes a narrow
/// rule (a site, a folder, a Claude project) rather than one for the whole app, and the Claude
/// desktop project it is in, if any.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QuestionAbout {
    pub narrow: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_project: Option<String>,
}

/// The Claude desktop project a window is in: a plain name, not a folder (a Code session's).
pub fn claude_project_of(w: &Window) -> Option<&str> {
    (w.bundle_id == myday_core::matcher_v3::CLAUDE).then_some(()).and(w.project.as_deref()).filter(|p| !p.contains('/') && !p.trim().is_empty())
}

/// Yesterday 00:00 local: nothing older is asked about.
fn ask_floor(now: i64) -> i64 {
    day_bounds(&shift_date(&date_of(now), -1)).map(|b| b.0).unwrap_or(0)
}

/// Whether Quick check may ask about (and the unsure badges count) a window: it ends after `floor`,
/// is not estimated (backfilled), and ended at least `quick_check::SETTLE_MS` before `now`.
fn askable(w: &Window, estimated: &std::collections::HashSet<i64>, floor: i64, now: i64) -> bool {
    w.end > floor && w.end <= now - quick_check::SETTLE_MS && !estimated.contains(&w.id)
}

/// When Quick check may ask (Q91): mornings until noon for yesterday; evenings from 17:00 for today
/// and yesterday's leftovers. `force` shows today's questions whatever the time.
pub fn quick_check(conn: &Connection, now: i64, force: bool) -> Result<QuickCheckView, String> {
    quick_check_upto(conn, now, force, QUICK_CHECK_CARDS)
}

/// The cards Quick check shows at once; answering one brings the next in.
const QUICK_CHECK_CARDS: usize = 12;

/// Quick check with at most `cap` block questions. The glance's "N to check" counts them all
/// (`usize::MAX`): counting only the 12 on show kept it at 12 while the next card took each
/// answered one's place.
fn quick_check_upto(conn: &Connection, now: i64, force: bool, cap: usize) -> Result<QuickCheckView, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let hour = Local.timestamp_millis_opt(now).single().map(|t| t.format("%H").to_string().parse::<i64>().unwrap_or(12)).unwrap_or(12);
    let today = date_of(now);
    let yesterday = shift_date(&today, -1);
    // Nothing older than yesterday is asked about, and never time that was only estimated.
    let floor = ask_floor(now);
    let (mode, dates): (&str, Vec<String>) = if hour < 12 {
        ("morning", vec![yesterday])
    } else if hour >= 17 || force {
        ("evening", vec![today.clone(), yesterday])
    } else {
        ("none", Vec::new())
    };
    let engine = engine(conn).map_err(e)?;
    let cats = categories(conn);
    let mut questions = Vec::new();
    let mut seen: Vec<Labeled> = Vec::new();
    // Every window asked about, by id: the rule "always" makes comes from the longest one.
    let mut asked: HashMap<i64, Window> = HashMap::new();
    for d in &dates {
        let (start, end) = day_bounds(d)?;
        let skipped: Vec<String> = conn
            .prepare("SELECT key FROM quick_check_skips WHERE day = ?1")
            .and_then(|mut s| s.query_map([d], |r| r.get(0))?.collect())
            .map_err(e)?;
        let estimated = estimated_ids(conn, start, end).map_err(e)?;
        let all = windows(conn, start, end).map_err(e)?;
        // A window you are still in (or just left) is not asked about, and neither are earlier
        // windows of the same thing: the answer would cover the one still going.
        let mut skipped = skipped;
        skipped.extend(all.iter().filter(|w| w.end > now - quick_check::SETTLE_MS).map(|w| w.key()));
        let w: Vec<Window> = all.into_iter().filter(|w| askable(w, &estimated, floor, now)).collect();
        let ls = label_windows(conn, &engine, w, start, end).map_err(e)?;
        let mut block_qs = quick_check::questions(&ls, &engine, &skipped, cap, quick_check::MIN_ASK_MINUTES);
        fill_context(&mut block_qs, &ls, &cats);
        let ids: std::collections::HashSet<i64> = block_qs.iter().flat_map(|q| q.window_ids.iter().copied()).collect();
        asked.extend(ls.iter().filter(|l| ids.contains(&l.window.id)).map(|l| (l.window.id, l.window.clone())));
        questions.extend(block_qs);
        if matcher_is_v3(conn) {
            questions.extend(claude_link_questions(conn, &ls, &skipped).map_err(e)?);
            seen.extend(ls.into_iter().filter(|l| l.window.account.is_some()));
        }
    }
    dedupe_link_questions(&mut questions);
    // Account questions first: one answer fixes many windows. A skip on any day keeps one from coming back.
    let account_qs = if matcher_is_v3(conn) { account_questions(conn, &seen).map_err(e)? } else { Vec::new() };
    questions.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    questions.truncate(cap);
    questions.splice(0..0, account_qs);
    let mut always = HashMap::new();
    let mut about = HashMap::new();
    for q in &questions {
        // The same window `fix_block` makes the rule from: the longest of the question's own.
        let longest = q.window_ids.iter().filter_map(|id| asked.get(id)).max_by_key(|w| w.end.min(q.end) - w.start.max(q.start)).cloned();
        let w = longest.unwrap_or_else(|| Window { bundle_id: q.bundle_id.clone(), app_name: q.app.clone(), domain: q.domain.clone(), title: q.title.clone(), ..Default::default() });
        let rule = always_rule(&w);
        always.insert(q.key.clone(), rule.text);
        about.insert(q.key.clone(), QuestionAbout { narrow: rule.when.domain.is_some() || rule.when.project.is_some(), claude_project: claude_project_of(&w).map(str::to_string) });
    }
    Ok(QuickCheckView { mode: mode.into(), questions, always, about, date: today })
}

/// How many block questions Quick check had for `date`, skipped ones included (telemetry: tells a
/// day with nothing to ask from one that was asked and ignored). A count, nothing else.
pub fn quick_check_had(conn: &Connection, date: &str, now: i64) -> Result<usize, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let (start, end) = day_bounds(date)?;
    let engine = engine(conn).map_err(e)?;
    let estimated = estimated_ids(conn, start, end).map_err(e)?;
    let floor = ask_floor(now).min(start);
    let w: Vec<Window> = windows(conn, start, end).map_err(e)?.into_iter().filter(|w| askable(w, &estimated, floor, now)).collect();
    let ls = label_windows(conn, &engine, w, start, end).map_err(e)?;
    Ok(quick_check::questions(&ls, &engine, &[], usize::MAX, quick_check::MIN_ASK_MINUTES).len())
}

/// Each question's "show more": the windows within 30 minutes either side, consecutive ones with the
/// same key merged, with what MyDay called them. A project shows only when real evidence names it.
fn fill_context(qs: &mut [Question], ls: &[Labeled], cats: &[CategoryDef]) {
    const NEAR: i64 = 30 * 60_000;
    const MIN_ROW_MS: i64 = 30_000;
    let hm = |ms: i64| Local.timestamp_millis_opt(ms).single().map(|t| t.format("%H:%M").to_string()).unwrap_or_default();
    let name = |id: &str| cats.iter().find(|c| c.id == id).map_or_else(|| id.to_string(), |c| c.name.clone());
    let mut sorted: Vec<&Labeled> = ls.iter().collect();
    sorted.sort_by_key(|l| l.window.start);
    for q in qs.iter_mut().filter(|q| !q.window_ids.is_empty() && !q.key.starts_with("account:")) {
        let mut rows: Vec<(String, i64, i64, &Labeled)> = Vec::new();
        for l in sorted.iter().filter(|l| l.window.end > q.start - NEAR && l.window.start < q.end + NEAR) {
            let key = l.window.key();
            match rows.last_mut().filter(|r| r.0 == key && r.3.label.category == l.label.category && r.3.label.evidenced_project() == l.label.evidenced_project()) {
                Some(r) => {
                    r.1 += l.window.ms();
                    r.2 = r.2.max(l.window.end);
                }
                None => rows.push((key, l.window.ms(), l.window.end, l)),
            }
        }
        q.context = rows
            .into_iter()
            .filter(|r| r.1 >= MIN_ROW_MS)
            .map(|(key, ms, _, l)| quick_check::Around {
                start: hm(l.window.start),
                minutes: ms as f64 / myday_core::MINUTE as f64,
                app: l.window.app_name.clone(),
                title: l.window.title.clone(),
                label: match l.label.evidenced_project() {
                    Some(p) => format!("{} · {p}", name(&l.label.category)),
                    None => name(&l.label.category),
                },
                here: key == q.key,
            })
            .collect();
    }
}

/// One link question per Claude project, even when several days ask it: the longest co-use wins.
fn dedupe_link_questions(questions: &mut Vec<Question>) {
    questions.sort_by(|a, b| b.minutes.partial_cmp(&a.minutes).unwrap_or(std::cmp::Ordering::Equal));
    let mut seen: Vec<String> = Vec::new();
    questions.retain(|q| match q.key.strip_prefix("link2:") {
        Some(rest) => {
            let cp = rest.split('|').next().unwrap_or("").to_lowercase();
            let fresh = !seen.contains(&cp);
            seen.push(cp);
            fresh
        }
        None => true,
    });
}

/// One question per account seen but never asked about, over the windows being asked about. The
/// options are the live projects, then Mixed.
pub fn account_questions(conn: &Connection, ls: &[Labeled]) -> rusqlite::Result<Vec<Question>> {
    let skipped: Vec<String> = conn.prepare("SELECT key FROM quick_check_skips WHERE key LIKE 'account:%'")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let projects: Vec<String> = project_infos(conn).into_iter().filter(|p| !p.archived).map(|p| p.name).collect();
    // Only accounts the app really has: a browser title can carry text that only looks like a
    // profile ("954 MB" from Chrome's memory note), recorded before capture checked profiles.
    let unasked: Vec<(String, String)> = unasked_accounts(conn)?.into_iter().filter(|(b, n)| crate::capture::profiles::is_profile(b, n)).collect();
    Ok(quick_check::account_questions(ls, &unasked, &projects, &skipped))
}

/// One question per Claude desktop project not yet linked: "Claude project 'X' is repo Y?", offered when
/// windows of both fall within 30 minutes of each other. Answering calls `link_claude_project`.
pub fn claude_link_questions(conn: &Connection, ls: &[Labeled], skipped: &[String]) -> rusqlite::Result<Vec<Question>> {
    Ok(claude_link_questions_with(&*engine_v3(conn)?, claude_links(conn), claude_no_links(conn), claude_no_pairs(conn), ls, skipped))
}

/// Link question keys: "link2:<claude project>|<repo>". The old "link:<claude project>" skips came from
/// the noisy first version of these questions; they are ignored so they cannot block the improved ones.
fn claude_link_questions_with(engine: &myday_core::matcher_v3::EngineV3, links: HashMap<String, String>, no_links: Vec<String>, no_pairs: Vec<String>, ls: &[Labeled], skipped: &[String]) -> Vec<Question> {
    let mut linked: Vec<String> = links.into_keys().collect();
    linked.extend(no_links);
    let mut blocked: Vec<String> = no_pairs;
    blocked.extend(skipped.iter().filter_map(|k| k.strip_prefix("link2:").map(str::to_lowercase)));
    let repo_of = |folder: &str| engine.repo_finder.find(folder, &engine.repo_roots);
    let mapped = |cp: &str| engine.claude_project_mapped(cp);
    let is_blocked = |cp: &str, repo: &str| blocked.contains(&no_pair(cp, repo).to_lowercase());
    quick_check::link_questions(ls, &linked, &mapped, &is_blocked, &repo_of)
        .into_iter()
        .map(|q| {
            let repo_name = myday_core::model::folder_name(&q.repo).to_string();
            let project = engine.repo_project(&q.repo);
            let first = ls.iter().find(|l| l.window.project.as_deref() == Some(q.claude_project.as_str()));
            Question {
                key: format!("link2:{}|{}", q.claude_project, q.repo.trim_end_matches('/')),
                window_ids: Vec::new(),
                start: first.map_or(0, |l| l.window.start),
                end: first.map_or(0, |l| l.window.end),
                label: format!("Claude project '{}' is repo {repo_name}?", q.claude_project),
                app: "Claude".into(),
                bundle_id: "com.anthropic.claudefordesktop".into(),
                domain: None,
                title: Some(q.claude_project.clone()),
                minutes: q.minutes,
                current: quick_check::Answer { category: "work".into(), project: project.clone() },
                confidence: 0.5,
                why: "This repo was used with this Claude project far more than any other".into(),
                options: vec![quick_check::Answer { category: "work".into(), project }],
                score: q.minutes * 0.5,
                repo: Some(q.repo),
                context: Vec::new(),
            }
        })
        .collect()
}

pub fn quick_check_skip(conn: &Connection, key: &str, start: i64) -> rusqlite::Result<()> {
    conn.execute("INSERT OR IGNORE INTO quick_check_skips (key, day) VALUES (?1, ?2)", params![key, date_of(start)])?;
    Ok(())
}

/// Windows that need the batch model: unsure, a minute or longer, no AI label yet, recent.
pub fn batch_queue(conn: &Connection, since: i64, now: i64, limit: usize) -> rusqlite::Result<Vec<Labeled>> {
    let e = engine(conn)?;
    // No local AI over backfilled (estimated) time.
    let estimated = estimated_ids(conn, since, now)?;
    let w: Vec<Window> = windows(conn, since, now)?.into_iter().filter(|w| !estimated.contains(&w.id)).collect();
    let done: std::collections::HashSet<i64> = conn
        .prepare("SELECT window_id FROM ai_labels")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut ls: Vec<Labeled> = label_windows(conn, &e, w, since, now)?
        .into_iter()
        .filter(|l| !l.window.private && l.label.unsure() && l.window.ms() >= 60_000 && !done.contains(&l.window.id) && l.window.end < now - 60_000)
        .collect();
    ls.sort_by_key(|l| -l.window.ms());
    ls.truncate(limit);
    Ok(ls)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v3_is_the_default_matcher_and_existing_installs_switch_once() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        assert!(matcher_is_v3(&conn));
        assert_eq!(setting(&conn, "matcher").as_deref(), Some("v3"));
        // An older install that stored v2 before the migration existed.
        conn.execute("DELETE FROM settings WHERE key = 'matcher_v3_migrated'", []).unwrap();
        set_setting(&conn, "matcher", "v2").unwrap();
        assert!(!matcher_is_v3(&conn));
        migrate_matcher_to_v3(&conn).unwrap();
        assert!(matcher_is_v3(&conn));
        // Choosing v2 afterwards sticks across opens.
        set_setting(&conn, "matcher", "v2").unwrap();
        crate::store::open_conn(&conn).unwrap();
        assert!(!matcher_is_v3(&conn));
    }

    #[test]
    fn private_windows_are_time_only_other_and_unsure() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let t = 1_795_270_000_000;
        conn.execute(
            "INSERT INTO sessions (bundle_id, app_name, title, url, domain, project, account, started_at, ended_at, private)
             VALUES ('com.google.Chrome', 'Chrome', 'SECRET-TITLE', 'https://secret.example/x', 'secret.example', 'SECRET-PROJECT', 'SECRET-ACCOUNT', ?1, ?2, 1)",
            params![t, t + 10 * 60_000],
        )
        .unwrap();
        let ls = labeled(&conn, t - 1000, t + 20 * 60_000).unwrap();
        assert_eq!(ls.len(), 1);
        let w = &ls[0].window;
        assert!(w.private && w.app_name == "Private browsing");
        assert!(w.title.is_none() && w.domain.is_none() && w.project.is_none() && w.account.is_none());
        assert_eq!(ls[0].label.category, "other");
        assert!(ls[0].label.unsure(), "below SURE so Quick check may ask: {}", ls[0].label.confidence);
        // The local labeler never queues it.
        assert!(batch_queue(&conn, t - 1000, t + 3_600_000, 60).unwrap().is_empty());
        // Your own fix still wins.
        fix_block(&conn, t, t + 10 * 60_000, &[], "work", None, false, true).unwrap();
        let fixed = labeled(&conn, t - 1000, t + 20 * 60_000).unwrap();
        assert_eq!(fixed[0].label.category, "work");
    }

    #[test]
    fn day_bounds_are_local_midnights() {
        let (s, e) = day_bounds("2026-11-21").unwrap();
        assert!(e - s >= 23 * HOUR && e - s <= 25 * HOUR);
        assert_eq!(date_of(s), "2026-11-21");
        assert_eq!(shift_date("2026-11-01", -1), "2026-10-31");
    }

    #[test]
    fn quick_check_ignores_old_and_estimated_windows() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let today = day_bounds("2026-11-20").unwrap().0;
        let now = today + 20 * HOUR;
        let add = |domain: &str, start: i64, estimated: i64| {
            conn.execute(
                "INSERT INTO sessions (bundle_id, app_name, title, domain, started_at, ended_at, estimated) VALUES ('com.google.Chrome', 'Chrome', 'x', ?1, ?2, ?3, ?4)",
                params![domain, start, start + 20 * 60_000, estimated],
            )
            .unwrap();
        };
        // Two days ago, tracked and unsure: before yesterday 00:00, never asked about.
        add("old.mystery-site.example", today - 2 * 24 * HOUR + 10 * HOUR, 0);
        // Today, unsure but estimated: never asked about.
        add("estimated.mystery-site.example", today + 9 * HOUR, 1);
        // Today, unsure and tracked: asked about.
        add("tracked.mystery-site.example", today + 11 * HOUR, 0);
        // Under three minutes: never asked about, and not counted as unsure.
        conn.execute(
            "INSERT INTO sessions (bundle_id, app_name, title, domain, started_at, ended_at, estimated) VALUES ('com.google.Chrome', 'Chrome', 'x', 'brief.mystery-site.example', ?1, ?2, 0)",
            params![today + 15 * HOUR, today + 15 * HOUR + 150_000],
        )
        .unwrap();
        // Ended two minutes ago: right now, never asked about.
        add("just-now.mystery-site.example", now - 22 * 60_000, 0);
        // Long over, but the same thing is still going on now: not asked yet either.
        add("still-going.mystery-site.example", today + 13 * HOUR, 0);
        add("still-going.mystery-site.example", now - 10 * 60_000, 0);
        let q = quick_check(&conn, now, true).unwrap();
        let asked: Vec<Option<String>> = q.questions.iter().map(|q| q.domain.clone()).collect();
        assert_eq!(asked, vec![Some("tracked.mystery-site.example".to_string())], "{asked:?}");
        // The unsure badges count exactly what Quick check would ask about.
        let v = build_day(&conn, &date_of(now), now).unwrap();
        assert_eq!((v.unsure_blocks, v.unsure_ms), (1, 20 * 60_000));
        let old = build_day(&conn, &date_of(today - 2 * 24 * HOUR + 10 * HOUR), now).unwrap();
        assert_eq!(old.unsure_blocks, 0);
    }

    #[test]
    fn an_unplaced_claude_project_is_asked_with_its_name_and_the_rule_places_the_rest() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        ensure_project(&conn, "Glade Software").unwrap();
        let today = day_bounds("2026-11-20").unwrap().0;
        let now = today + 20 * HOUR;
        let add = |project: &str, start: i64, mins: i64| {
            conn.execute(
                "INSERT INTO sessions (bundle_id, app_name, title, project, started_at, ended_at) VALUES ('com.anthropic.claudefordesktop', 'Claude', 'Project chat', ?1, ?2, ?3)",
                params![project, start, start + mins * 60_000],
            )
            .unwrap();
        };
        add("Lakeside Site", today + 9 * HOUR, 6);
        add("Lakeside Site", today + 11 * HOUR, 8);
        let q = quick_check(&conn, now, true).unwrap();
        let card = q.questions.iter().find(|x| x.bundle_id == "com.anthropic.claudefordesktop").expect("asked about the Claude project");
        assert_eq!(card.window_ids.len(), 2, "one card for the whole Claude project");
        let about = &q.about[&card.key];
        assert!(about.narrow, "the rule names the Claude project, not the whole app");
        assert_eq!(about.claude_project.as_deref(), Some("Lakeside Site"));
        assert_eq!(q.always[&card.key], "Claude project Lakeside Site");
        // Answered with the rule on: a later window of the same Claude project (any capitals) is placed.
        fix_block(&conn, card.start, card.end, &card.window_ids, "work", Some("Glade Software"), true, false).unwrap();
        add("lakeside site", today + 14 * HOUR, 7);
        let later = labeled(&conn, today + 14 * HOUR, today + 15 * HOUR).unwrap();
        assert_eq!((later[0].label.category.as_str(), later[0].label.project.as_deref()), ("work", Some("Glade Software")));
        let again = quick_check(&conn, now, true).unwrap();
        assert!(again.questions.iter().all(|x| x.bundle_id != "com.anthropic.claudefordesktop"), "not asked again");
        // A plain app with nothing narrower: no project rule is offered.
        let w = Window { bundle_id: "com.apple.Terminal".into(), app_name: "Terminal".into(), ..Default::default() };
        let r = always_rule(&w);
        assert!(r.when.domain.is_none() && r.when.project.is_none());
    }

    #[test]
    fn claude_threads_take_their_known_project() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let t = 1_795_270_000_000;
        let add = |title: &str, project: Option<&str>, start: i64| {
            conn.execute(
                "INSERT INTO sessions (bundle_id, app_name, title, project, started_at, ended_at) VALUES ('com.anthropic.claudefordesktop', 'Claude', ?1, ?2, ?3, ?4)",
                params![title, project, t + start * 60_000, t + (start + 5) * 60_000],
            )
            .unwrap();
            conn.last_insert_rowid()
        };
        // History: the thread showed its project in a later window.
        add("Thread: Design", None, 0);
        add("Thread: Design", Some("MyDay"), 30);
        // A fix: you set an earlier window of this thread to Glade.
        add("Thread: Fix", None, -600);
        conn.execute("INSERT INTO overrides (id, started_at, ended_at, category, project, created_at) VALUES ('o', ?1, ?2, 'work', 'Glade Software', 0)", params![t - 600 * 60_000, t - 590 * 60_000]).unwrap();
        add("Thread: Fix", None, 10);
        // The screenshots: the picker names Pinecrest.
        add("Thread: Picker", Some("Pinecrest"), -900);
        let picker = add("Thread: Brief", None, 20);
        conn.execute("INSERT INTO screen_text (at, window_id, text) VALUES (?1, ?2, ?3)", params![t, picker, "Claude\nFile\nHelp\nPinecrest v\nThreads\nWe talked about MyDay"]).unwrap();
        // Nothing known: left alone.
        add("Thread: Unknown", None, 40);
        let mut ws = windows(&conn, t, t + HOUR).unwrap();
        fill_claude_threads(&conn, &mut ws);
        let project = |title: &str| ws.iter().find(|w| w.title.as_deref() == Some(title)).unwrap().project.clone();
        assert_eq!(project("Thread: Design").as_deref(), Some("MyDay"));
        assert_eq!(project("Thread: Fix").as_deref(), Some("Glade Software"));
        assert_eq!(project("Thread: Brief").as_deref(), Some("Pinecrest"));
        assert_eq!(project("Thread: Unknown"), None);
    }

    #[test]
    fn summary_matches_the_days_tiles_and_projects() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let t = 1_795_270_000_000;
        let add = |bundle: &str, app: &str, title: &str, domain: Option<&str>, project: Option<&str>, from: i64, mins: i64| {
            conn.execute(
                "INSERT INTO sessions (bundle_id, app_name, title, domain, project, started_at, ended_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![bundle, app, title, domain, project, t + from * 60_000, t + (from + mins) * 60_000],
            )
            .unwrap();
        };
        add("com.microsoft.VSCode", "Code", "main.rs", None, Some("/Users/x/code/Myday"), 0, 50);
        add("com.google.Chrome", "Chrome", "Funny video", Some("www.youtube.com"), None, 50, 30);
        add("com.google.Chrome", "Chrome", "Pull request", Some("github.com"), None, 80, 20);
        // Overlapping windows never count twice.
        add("com.apple.Terminal", "Terminal", "cargo", None, Some("/Users/x/code/Myday"), 90, 20);
        let date = date_of(t);
        let (ds, de) = day_bounds(&date).unwrap();
        let v = build_day(&conn, &date, de + 10 * HOUR).unwrap();
        let s = summary(&conn, ds, de, 24, None, None, None).unwrap();
        let tile = |k: &str| v.day.totals.iter().find(|x| x.key == k).map_or(0, |x| x.ms);
        assert!(tile(cat::WORK) > 0 && tile(cat::PLAY) > 0);
        assert_eq!(s.work_ms, tile(cat::WORK));
        assert_eq!(s.play_ms, tile(cat::PLAY));
        assert_eq!(s.buckets.iter().sum::<i64>(), s.total_ms);
        assert_eq!(s.apps.iter().map(|a| a.ms).sum::<i64>(), s.total_ms);
        let mut a: Vec<(String, i64)> = v.day.projects.iter().map(|p| (p.name.clone(), p.ms)).collect();
        let mut b: Vec<(String, i64)> = s.clients.iter().map(|p| (p.name.clone(), p.ms)).collect();
        a.sort();
        b.sort();
        assert_eq!(a, b);
        // A project's panel adds up to its row.
        for c in &s.clients {
            let one = summary(&conn, ds, de, 1, None, Some(&c.key), None).unwrap();
            assert_eq!(one.work_ms, c.ms, "{}", c.key);
        }
    }

    #[test]
    fn a_meeting_with_a_quiet_keyboard_is_one_call_and_never_away() {
        // The shape of a real meeting (8 Dec): the Meet tab in front at the start, for a while in
        // the middle and at the end; notes and a glance elsewhere between; the keyboard quiet for
        // most of it, which capture stored as idle rows.
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let date = "2026-11-20";
        let (ds, de) = day_bounds(date).unwrap();
        let at = |hms: &str| {
            let p: Vec<i64> = hms.split(':').map(|x| x.parse().unwrap()).collect();
            ds + p[0] * HOUR + p[1] * 60_000 + p[2] * 1000
        };
        let win = |bundle: &str, app: &str, title: &str, domain: Option<&str>, s: &str, e: &str| {
            conn.execute("INSERT INTO sessions (bundle_id, app_name, title, domain, started_at, ended_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", params![bundle, app, title, domain, at(s), at(e)]).unwrap();
            conn.last_insert_rowid()
        };
        let idle = |s: &str, e: &str| conn.execute("INSERT INTO breaks (kind, started_at, ended_at) VALUES ('idle', ?1, ?2)", params![at(s), at(e)]).unwrap();
        let meet = |s: &str, e: &str| win("com.google.Chrome", "Google Chrome", "Meet - Dana // Sam", Some("meet.google.com"), s, e);
        win("com.microsoft.VSCode", "Code", "main.rs", None, "15:47:26", "16:01:33");
        let first = meet("16:01:33", "16:02:01");
        idle("16:02:01", "16:07:26");
        idle("16:07:26", "16:12:36");
        win("com.microsoft.VSCode", "Code", "notes.md", None, "16:12:36", "16:15:49");
        idle("16:15:49", "16:20:56");
        win("com.microsoft.VSCode", "Code", "notes.md", None, "16:20:56", "16:31:42");
        meet("16:31:42", "16:40:07");
        idle("16:40:07", "16:45:35");
        idle("16:45:35", "16:52:37");
        win("com.apple.finder", "Finder", "Downloads", None, "16:52:37", "16:52:55");
        idle("16:52:55", "17:03:54");
        win("com.microsoft.VSCode", "Code", "notes.md", None, "17:03:54", "17:04:44");
        idle("17:04:44", "17:13:11");
        meet("17:13:11", "17:18:07");
        let call = at("17:18:07") - at("16:01:33");

        let v = build_day(&conn, date, de + 10 * HOUR).unwrap();
        let tile = |k: &str| v.day.totals.iter().find(|x| x.key == k).map_or(0, |x| x.ms);
        assert_eq!(tile(cat::PEOPLE), call, "People is the whole call");
        // From the first window to the end of the call nothing is away or untracked.
        let (from, to) = (at("15:47:26"), at("17:18:07"));
        assert_eq!(tile(cat::UNTRACKED), 24 * HOUR - (to - from));
        assert!(!v.day.ribbon.iter().any(|s| s.category == cat::UNTRACKED && s.end > from && s.start < to), "{:?}", v.day.ribbon);
        assert!(!v.day.cards.iter().any(|c| c.category == "away" && c.end > from && c.start < to), "{:#?}", v.day.cards);
        assert_eq!(v.day.totals.iter().filter(|t| !t.overlay).map(|t| t.ms).sum::<i64>(), v.day.elapsed_ms);
        // The People panel adds up to the tile and leads back to the call's first window.
        let people = breakdown(&conn, ds, de, Some(cat::PEOPLE), None, None, None).unwrap();
        assert_eq!(people.iter().map(|e| e.ms).sum::<i64>(), call);
        assert!(people.iter().any(|e| e.window_ids.contains(&first)), "{people:#?}");
        // In the When list the call is one row, not one per sighting plus one for the span.
        let rows: Vec<_> = v.day.when.iter().filter(|c| c.lane == "people").collect();
        assert_eq!(rows.iter().map(|c| (c.start, c.end, c.active_ms)).collect::<Vec<_>>(), vec![(at("16:01:33"), at("17:18:07"), call)]);
        // Nothing stored changed: the idle rows are all still there.
        assert_eq!(away(&conn, ds, de).unwrap().len(), 7);
    }

    #[test]
    fn a_chat_is_play_with_people_on_top_and_work_once_you_say_so() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let date = "2026-11-20";
        let (ds, de) = day_bounds(date).unwrap();
        const M: i64 = 60_000;
        let at = |hms: &str| {
            let p: Vec<i64> = hms.split(':').map(|x| x.parse().unwrap()).collect();
            ds + p[0] * HOUR + p[1] * M + p[2] * 1000
        };
        let win = |bundle: &str, app: &str, title: &str, domain: Option<&str>, s: &str, e: &str| {
            conn.execute("INSERT INTO sessions (bundle_id, app_name, title, domain, started_at, ended_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", params![bundle, app, title, domain, at(s), at(e)]).unwrap();
            conn.last_insert_rowid()
        };
        let lina = win("net.whatsapp.WhatsApp", "WhatsApp", "Lina Haddad", None, "11:00:00", "11:12:00");
        // A 20 second glance at another chat is Play, and not time with someone.
        win("net.whatsapp.WhatsApp", "WhatsApp", "Omar Said", None, "11:20:00", "11:20:20");
        win("com.google.Chrome", "Google Chrome", "Sam Lee | Messenger", Some("messenger.com"), "12:00:00", "12:10:00");
        // The chat part of a site the catalog does not flag as People counts too.
        win("com.google.Chrome", "Google Chrome", "Inbox \u{2022} Direct", Some("instagram.com"), "12:10:00", "12:15:00");
        let chats = 12 * M + 20_000 + 10 * M + 5 * M;
        let people = chats - 20_000;
        // Work, Play and People, after checking that the tiles that take turns add up to the day.
        let tiles = || {
            let v = build_day(&conn, date, de + 10 * HOUR).unwrap();
            let t = |k: &str| v.day.totals.iter().find(|x| x.key == k).map_or(0, |x| x.ms);
            assert_eq!(v.day.totals.iter().filter(|t| !t.overlay).map(|t| t.ms).sum::<i64>(), v.day.elapsed_ms, "{:?}", v.day.totals);
            assert!(!v.day.ribbon.iter().any(|s| s.category == cat::PEOPLE), "People never holds the ribbon: {:?}", v.day.ribbon);
            (t(cat::WORK), t(cat::PLAY), t(cat::PEOPLE))
        };
        // By default a chat is Play, and People on top of it.
        assert_eq!(tiles(), (0, chats, people));
        // You move one chat to Work: its time is Work, and it is still People.
        fix_block(&conn, at("11:00:00"), at("11:12:00"), &[lina], "work", Some("Myday"), false, true).unwrap();
        assert_eq!(tiles(), (12 * M, chats - 12 * M, people));
        // You make WhatsApp Work with a rule: every WhatsApp chat is Work, the other apps stay Play.
        add_category_rule(&conn, &crate::rules::Conditions { app: Some("net.whatsapp.WhatsApp".into()), ..Default::default() }, "work", Some("Myday"), "WhatsApp is work").unwrap();
        assert_eq!(tiles(), (12 * M + 20_000, 15 * M, people));
        // The People panel adds up to its tile.
        let panel = breakdown(&conn, ds, de, Some(cat::PEOPLE), None, None, None).unwrap();
        assert_eq!(panel.iter().map(|e| e.ms).sum::<i64>(), people);
    }

    #[test]
    fn a_breakdown_row_says_how_many_sightings_it_adds_up() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let date = "2026-11-20";
        let (ds, de) = day_bounds(date).unwrap();
        let at = |hms: &str| {
            let p: Vec<i64> = hms.split(':').map(|x| x.parse().unwrap()).collect();
            ds + p[0] * HOUR + p[1] * 60_000 + p[2] * 1000
        };
        let win = |bundle: &str, app: &str, title: &str, domain: Option<&str>, s: &str, e: &str| {
            conn.execute("INSERT INTO sessions (bundle_id, app_name, title, domain, started_at, ended_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", params![bundle, app, title, domain, at(s), at(e)]).unwrap();
        };
        // The week view of a calendar, glanced at three times across the day; one page read once.
        for (s, e) in [("10:07:00", "10:07:04"), ("14:30:00", "14:30:03"), ("22:55:00", "22:55:04")] {
            win("com.cron.electron", "Notion Calendar", "Nov 16 to 22, 2026", None, s, e);
        }
        win("com.google.Chrome", "Google Chrome", "A page read once", Some("example.com"), "11:10:00", "11:11:00");
        // An iPhone app opened twice.
        for s in ["12:00:00", "18:00:00"] {
            let ev = Event { id: format!("biome:test:{s}"), device_id: "iphone-biome-test".into(), kind: "phone.app".into(), start: at(s), end: at(s) + 120_000, label: Some("Instagram|play".into()), source: Some("com.burbn.instagram".into()), ..Default::default() };
            assert!(insert_event(&conn, &ev).unwrap());
        }
        // The same in a list of windows and in a list accounted like the tiles.
        for rows in [breakdown(&conn, ds, de, None, None, None, None).unwrap(), day_entries(&conn, ds, de).unwrap()] {
            let row = |title: &str| rows.iter().find(|e| !e.overlay && e.title.as_deref() == Some(title)).unwrap_or_else(|| panic!("no row {title}: {rows:#?}"));
            let week = row("Nov 16 to 22, 2026");
            // Eleven seconds in three glances: first and last are twelve hours apart, and are no span.
            assert_eq!((week.ms, week.times, week.first, week.last), (11_000, 3, at("10:07:00"), at("22:55:04")));
            assert_eq!(week.window_ids.len(), 3);
            assert_eq!(row("A page read once").times, 1);
        }
        let phone = day_entries(&conn, ds, de).unwrap().into_iter().find(|e| e.kind == "iphone" && !e.overlay).unwrap();
        assert_eq!((phone.label.as_str(), phone.ms, phone.times), ("Instagram", 240_000, 2));
        // A list from a Mac of before it has no count: 0, and the panel counts the windows.
        let old: Entry = serde_json::from_str(r#"{"key":"k","label":"l","app":"a","bundle_id":"b","domain":null,"title":null,"project_folder":null,"account":null,"category":"work","project":null,"source":"default","why":"","ms":1,"window_ids":[1,2],"first":0,"last":1}"#).unwrap();
        assert_eq!(old.times, 0);
    }

    #[test]
    fn a_chat_app_on_the_iphone_is_play_with_people_on_top_and_work_once_your_rule_says_so() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let date = "2026-11-20";
        let (ds, de) = day_bounds(date).unwrap();
        const M: i64 = 60_000;
        let at = |hms: &str| {
            let p: Vec<i64> = hms.split(':').map(|x| x.parse().unwrap()).collect();
            ds + p[0] * HOUR + p[1] * M + p[2] * 1000
        };
        // App time as the import stores it: the catalog's name and category for the bundle id.
        let catalog = Catalog::shipped();
        let phone = |bundle: &str, s: &str, e: &str| {
            let (name, category) = crate::biome::name_of(bundle, &catalog);
            let ev = Event { id: format!("biome:test:{bundle}:{s}"), device_id: "iphone-biome-test".into(), kind: "phone.app".into(), start: at(s), end: at(e), label: Some(format!("{name}|{category}")), source: Some(bundle.into()), ..Default::default() };
            assert!(insert_event(&conn, &ev).unwrap());
        };
        phone("net.whatsapp.WhatsApp", "11:00:00", "11:12:00");
        // A 20 second glance at a chat is Play, and not time with someone.
        phone("com.facebook.Messenger", "11:20:00", "11:20:20");
        phone("ph.telegra.Telegraph", "12:00:00", "12:10:00");
        // Not chat apps: Instagram is Play without People, Slack is Work without People.
        phone("com.burbn.instagram", "13:00:00", "13:05:00");
        phone("com.tinyspeck.chatlyio", "14:00:00", "14:04:00");
        let chats = 12 * M + 20_000 + 10 * M;
        let people = 12 * M + 10 * M;
        let tiles = || {
            let v = build_day(&conn, date, de + 10 * HOUR).unwrap();
            let t = |k: &str| v.day.totals.iter().find(|x| x.key == k).map_or(0, |x| x.ms);
            assert_eq!(v.day.totals.iter().filter(|t| !t.overlay).map(|t| t.ms).sum::<i64>(), v.day.elapsed_ms, "{:?}", v.day.totals);
            assert!(!v.day.ribbon.iter().any(|s| s.category == cat::PEOPLE), "People never holds the ribbon: {:?}", v.day.ribbon);
            (t(cat::WORK), t(cat::PLAY), t(cat::OTHER), t(cat::PEOPLE))
        };
        // By default a chat app is Play, never Other, and People on top of it.
        assert_eq!(tiles(), (4 * M, chats + 5 * M, 0, people));
        // The People panel lists the chats as iPhone time and adds up to its tile.
        let panel = breakdown(&conn, ds, de, Some(cat::PEOPLE), None, None, None).unwrap();
        assert_eq!(panel.iter().map(|e| e.ms).sum::<i64>(), people);
        assert!(panel.iter().all(|e| e.kind == "iphone"), "{:?}", panel.iter().map(|e| (&e.label, &e.kind)).collect::<Vec<_>>());
        let mut names: Vec<&str> = panel.iter().map(|e| e.label.as_str()).collect();
        names.sort();
        assert_eq!(names, ["Telegram", "WhatsApp"]);
        // You make WhatsApp Work with a rule: its iPhone time is Work, still People; nothing stored changes.
        let rule = add_category_rule(&conn, &crate::rules::Conditions { app: Some("net.whatsapp.WhatsApp".into()), ..Default::default() }, "work", Some("Myday"), "WhatsApp is work").unwrap();
        assert_eq!(tiles(), (4 * M + 12 * M, chats - 12 * M + 5 * M, 0, people));
        let stored: String = conn.query_row("SELECT label FROM events WHERE source = 'net.whatsapp.WhatsApp'", [], |r| r.get(0)).unwrap();
        assert_eq!(stored, "WhatsApp|play");
        // A rule that needs a title or a site says nothing about the phone, which has neither.
        add_category_rule(&conn, &crate::rules::Conditions { app: Some("ph.telegra.Telegraph".into()), title: Some("standup".into()), ..Default::default() }, "work", Some("Myday"), "Telegram standup").unwrap();
        assert_eq!(tiles(), (4 * M + 12 * M, chats - 12 * M + 5 * M, 0, people));
        // The rule gone, WhatsApp is Play again.
        remove_category_rule(&conn, &rule).unwrap();
        assert_eq!(tiles(), (4 * M, chats + 5 * M, 0, people));
        // Your default for a whole kind (Settings > Rules) reaches the phone too: messaging is
        // Work, so every chat app is, and all of it is still People. Slack and Instagram keep theirs.
        set_class_default(&conn, "messaging", Some("work")).unwrap();
        assert_eq!(tiles(), (4 * M + chats, 5 * M, 0, people));
        // A rule for one app wins over the default for its kind.
        add_category_rule(&conn, &crate::rules::Conditions { app: Some("com.facebook.Messenger".into()), ..Default::default() }, "play", None, "Messenger is play").unwrap();
        assert_eq!(tiles(), (4 * M + chats - 20_000, 5 * M + 20_000, 0, people));
    }

    #[test]
    fn a_fix_with_always_becomes_a_rule_and_relabels() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let t = 1_795_270_000_000;
        conn.execute(
            "INSERT INTO sessions (bundle_id, app_name, title, domain, started_at, ended_at) VALUES ('com.google.Chrome', 'Chrome', 'Claude Code hooks', 'www.youtube.com', ?1, ?2)",
            params![t, t + 20 * 60_000],
        )
        .unwrap();
        let before = labeled(&conn, t - 1, t + HOUR).unwrap();
        assert_eq!(before[0].label.category, "play");
        let id = before[0].window.id;
        let rule = fix_block(&conn, t, t + 20 * 60_000, &[id], "work", Some("Myday"), true, true).unwrap();
        assert!(rule.is_some());
        let after = labeled(&conn, t - 1, t + HOUR).unwrap();
        assert_eq!((after[0].label.category.as_str(), after[0].label.project.as_deref(), after[0].label.source), ("work", Some("Myday"), Source::Edit));
        // Another YouTube window later is work by the rule.
        conn.execute(
            "INSERT INTO sessions (bundle_id, app_name, title, domain, started_at, ended_at) VALUES ('com.google.Chrome', 'Chrome', 'Other video', 'youtube.com', ?1, ?2)",
            params![t + HOUR, t + HOUR + 60_000],
        )
        .unwrap();
        let later = labeled(&conn, t + HOUR - 1, t + 2 * HOUR).unwrap();
        assert_eq!((later[0].label.category.as_str(), later[0].label.source), ("work", Source::Rule));
    }

    #[test]
    fn adding_a_category_rule_twice_keeps_one_row_via_every_path() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let when = crate::rules::Conditions { domain: Some("glade-website-gules.vercel.app".into()), app: Some("com.google.Chrome".into()), ..Default::default() };
        // MCP add_rule, the phone "rule" sync entry and Quick check all call add_category_rule.
        add_category_rule(&conn, &when, "work", Some("Glade"), "").unwrap();
        add_category_rule(&conn, &when, "work", Some("Glade"), "label").unwrap();
        let n = |t: &str| conn.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(n("category_rules"), 1);
        // "Always" from fix_block (Quick check "make this a rule"), twice.
        let t = 1_795_270_000_000;
        conn.execute("INSERT INTO sessions (bundle_id, app_name, title, domain, started_at, ended_at) VALUES ('com.google.Chrome', 'Chrome', 'x', 'a.example', ?1, ?2)", params![t, t + 600_000]).unwrap();
        fix_block(&conn, t, t + 600_000, &[], "work", Some("Glade"), true, false).unwrap();
        let after_one = n("category_rules");
        fix_block(&conn, t, t + 600_000, &[], "work", Some("Glade"), true, false).unwrap();
        assert_eq!(n("category_rules"), after_one);
        // The client rule path (Settings, assign panel, phone project_rule_add).
        crate::rules::add(&conn, "Glade", &when, "x", 1).unwrap();
        crate::rules::add(&conn, "Glade", &when, "x", 2).unwrap();
        assert_eq!(n("rules"), 1);
    }

    #[test]
    fn deleting_a_project_takes_its_rules_and_pointers_but_not_time() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let when = crate::rules::Conditions { domain: Some("glade.example".into()), ..Default::default() };
        crate::rules::add(&conn, "Glade", &when, "x", 1).unwrap();
        crate::rules::add(&conn, "Kestrel", &crate::rules::Conditions { domain: Some("kestrel.example".into()), ..Default::default() }, "y", 1).unwrap();
        add_category_rule(&conn, &when, "work", Some("Glade"), "").unwrap();
        let glade: i64 = conn.query_row("SELECT id FROM clients WHERE name = 'Glade'", [], |r| r.get(0)).unwrap();
        conn.execute("INSERT INTO settings (key, value) VALUES ('default_client', ?1)", params![glade.to_string()]).unwrap();
        project_op(&conn, "delete", "glade", None, None, None, None).unwrap();
        let n = |q: &str| conn.query_row(q, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(n("SELECT COUNT(*) FROM clients WHERE name = 'Glade'"), 0);
        assert_eq!(n("SELECT COUNT(*) FROM clients WHERE name = 'Kestrel'"), 1);
        assert_eq!(n("SELECT COUNT(*) FROM rules"), 1);
        assert_eq!(n("SELECT COUNT(*) FROM settings WHERE key = 'default_client'"), 0);
        assert_eq!(n("SELECT COUNT(*) FROM category_rules WHERE project IS NULL AND category = 'work'"), 1);
    }

    #[test]
    fn the_engine_cache_key_changes_when_a_rule_changes_with_the_same_length() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let when = crate::rules::Conditions { domain: Some("glade.example".into()), ..Default::default() };
        let id = add_category_rule(&conn, &when, "work", None, "").unwrap();
        let before = v3_fingerprint(&conn).unwrap();
        assert_eq!(before, v3_fingerprint(&conn).unwrap(), "stable when nothing changes");
        // work -> play, and a title text edit, both keeping the length.
        conn.execute("UPDATE category_rules SET category = 'play'", []).unwrap();
        let _ = id;
        let after = v3_fingerprint(&conn).unwrap();
        assert_ne!(before, after);
        conn.execute("UPDATE category_rules SET domain = 'alta.example'", []).unwrap();
        assert_ne!(after, v3_fingerprint(&conn).unwrap());
        // An account edit of the same length too.
        set_account(&conn, myday_core::matcher_v3::CLAUDE, "work", Some("Altavia"), true).unwrap();
        let a = v3_fingerprint(&conn).unwrap();
        conn.execute("UPDATE accounts SET dedicated = 'Tallgrass' WHERE dedicated = 'Altavia' AND bundle_id = ?1", [myday_core::matcher_v3::CLAUDE]).unwrap();
        let b = v3_fingerprint(&conn).unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn a_recorded_unknown_account_never_shadows_a_row_added_later() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let chrome = myday_core::matcher_v3::CHROME;
        record_unknown_accounts(&conn, &[(chrome.to_string(), "newclient.com".to_string())]);
        let w = Window { bundle_id: chrome.into(), account: Some("Ghaith (newclient.com)".into()), ..Default::default() };
        // Unknown: acts as mixed (not found).
        assert!(accounts(&conn).unwrap().find(&w).is_none());
        // A fragment row you add later wins over the old exact unknown row.
        set_account(&conn, chrome, "newclient", Some("NewClient"), false).unwrap();
        assert_eq!(accounts(&conn).unwrap().find(&w).and_then(|a| a.dedicated.clone()).as_deref(), Some("NewClient"));
        // A real row on the very same identity replaces the unknown one.
        let w2 = Window { bundle_id: chrome.into(), account: Some("newclient.com".into()), ..Default::default() };
        set_account(&conn, chrome, "newclient.com", Some("Other"), true).unwrap();
        assert_eq!(accounts(&conn).unwrap().find(&w2).and_then(|a| a.dedicated.clone()).as_deref(), Some("Other"));
        let kind: String = conn.query_row("SELECT kind FROM accounts WHERE pattern = 'newclient.com'", [], |r| r.get(0)).unwrap();
        assert_eq!(kind, "dedicated");
    }

    #[test]
    fn an_account_question_is_asked_once_and_the_answer_relabels_its_windows() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let notion = myday_core::matcher_v3::NOTION;
        conn.execute("INSERT INTO clients (id, name, created_at) VALUES (7, 'Altavia', 0)", []).unwrap();
        let t = 1_795_270_000_000;
        conn.execute("INSERT INTO sessions (bundle_id, app_name, title, account, started_at, ended_at) VALUES (?1, 'Notion', 'Roadmap', 'Altavia', ?2, ?3)", params![notion, t, t + 600_000]).unwrap();
        let (lo, hi) = (t - 1000, t + 700_000);
        let ls = |c: &Connection| label_windows_v3(c, &engine_v3(c).unwrap(), windows(c, lo, hi).unwrap(), &[], &HashMap::new()).unwrap();
        let before = ls(&conn);
        assert_eq!(unasked_accounts(&conn).unwrap(), vec![(notion.to_string(), "altavia".to_string())]);
        let qs = account_questions(&conn, &before).unwrap();
        assert_eq!(qs.len(), 1);
        assert!(qs[0].options.iter().any(|o| o.project.as_deref() == Some("Altavia")) && qs[0].options.last().unwrap().category == "mixed");
        // Dedicated: the window gets the project, and the question is gone.
        answer_account(&conn, notion, "Altavia", Some("Altavia")).unwrap();
        let after = ls(&conn);
        assert_eq!(after[0].label.project.as_deref(), Some("Altavia"), "{:?}", after[0].label.trace);
        assert!(account_questions(&conn, &after).unwrap().is_empty());
        // Mixed stops it too, and stays a real row.
        answer_account(&conn, notion, "Altavia", None).unwrap();
        assert!(account_questions(&conn, &ls(&conn)).unwrap().is_empty());
        let (kind, asked): (String, i64) = conn.query_row("SELECT kind, asked FROM accounts WHERE pattern = 'altavia' AND bundle_id = ?1", [notion], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((kind.as_str(), asked), ("mixed", 1));
    }

    #[test]
    fn a_skipped_account_question_is_not_asked_again_and_real_rows_never_ask() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let notion = myday_core::matcher_v3::NOTION;
        record_unknown_accounts(&conn, &[(notion.to_string(), "side".to_string())]);
        let l = |name: &str| Labeled {
            window: Window { id: 1, bundle_id: notion.into(), app_name: "Notion".into(), account: Some(name.into()), start: 0, end: 600_000, ..Default::default() },
            label: myday_core::model::Label { category: "work".into(), project: None, confidence: 0.5, source: myday_core::model::Source::Rule, why: String::new(), model: None, trace: Vec::new(), split: None },
        };
        let qs = account_questions(&conn, &[l("side")]).unwrap();
        assert_eq!(qs.len(), 1);
        quick_check_skip(&conn, &qs[0].key, 0).unwrap();
        assert!(account_questions(&conn, &[l("side")]).unwrap().is_empty());
        // A seeded real row (asked 1) never produces the question.
        set_account(&conn, notion, "real", Some("Altavia"), true).unwrap();
        assert!(account_questions(&conn, &[l("real")]).unwrap().is_empty());
    }

    #[test]
    fn the_accounts_migration_fixes_kind_and_asked_on_rows_that_existed_before() {
        // The table as round 1 made it: no kind, exact or asked.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE clients (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
             INSERT INTO clients (name) VALUES ('Altavia');
             CREATE TABLE accounts (bundle_id TEXT NOT NULL, pattern TEXT NOT NULL, dedicated TEXT, PRIMARY KEY (bundle_id, pattern));
             INSERT INTO accounts VALUES ('b', 'altavia', 'Altavia'), ('b', 'personal', NULL);",
        )
        .unwrap();
        conn.execute("INSERT INTO settings VALUES ('accounts_seeded', '1')", []).unwrap();
        let read = |c: &Connection| -> Vec<(String, String, i64)> {
            c.prepare("SELECT pattern, kind, asked FROM accounts ORDER BY pattern").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap()
        };
        migrate_accounts(&conn).unwrap();
        let fixed = vec![("altavia".to_string(), "dedicated".to_string(), 1), ("personal".to_string(), "mixed".to_string(), 1)];
        assert_eq!(read(&conn), fixed);
        // Idempotent, and a recorded unknown row stays unknown and not asked.
        record_unknown_accounts(&conn, &[("b".into(), "zed".into())]);
        migrate_accounts(&conn).unwrap();
        migrate_accounts(&conn).unwrap();
        let rows = read(&conn);
        assert_eq!(&rows[..1], &fixed[..1]);
        assert_eq!(rows[2], ("zed".to_string(), "unknown".to_string(), 0));
    }

    #[test]
    fn icons_are_only_asked_of_public_sites_over_https() {
        for ok in ["github.com", "www.bbc.co.uk", "sub.domain.example.org", "xn--bcher-kva.de"] {
            assert!(public_host(ok), "{ok}");
        }
        for no in ["localhost", "router", "nas.local", "wiki.corp", "jira.internal", "192.168.1.1", "10.0.0.1", "printer.lan", "my.home", "a..b.com", "-x.com", "example.test", "[::1]", "host:8080", "", "1.2.3.4.5"] {
            assert!(!public_host(no), "{no}");
        }
        assert!(public_https("https://cdn.example.com/icon.png"));
        for no in ["http://example.com/icon.png", "https://192.168.0.10/icon.png", "https://nas.local/icon.png", "https://user:pw@example.com/i.png", "https://example.com:8443/i.png", "file:///etc/hosts", "https://localhost/x"] {
            assert!(!public_https(no), "{no}");
        }
        // A page's icon is made absolute against its own site, whatever form the page gives it.
        let page = |href: &str| format!("<html><head><link rel=\"icon\" href=\"{href}\"></head></html>");
        assert_eq!(declared_icon(&page("/static/fav.png"), "example.com").as_deref(), Some("https://example.com/static/fav.png"));
        assert_eq!(declared_icon(&page("//cdn.example.net/f.png"), "example.com").as_deref(), Some("https://cdn.example.net/f.png"));
        assert_eq!(declared_icon(&page("fav.ico"), "example.com").as_deref(), Some("https://example.com/fav.ico"));
        // One pointing at a private address is found, and then refused by the fetch.
        let inner = declared_icon(&page("http://192.168.1.1/admin.png"), "example.com").unwrap();
        assert!(!public_https(&inner));
        assert!(fetch_public(&inner).is_none());
        assert!(declared_icon("<html></html>", "example.com").is_none());
        // Nothing is ever requested for a site that is not public.
        let dir = std::env::temp_dir().join(format!("myday-icons-{}", std::process::id()));
        assert!(site_icon_data_url(&dir.join("myday.sqlite"), "192.168.1.1").is_none());
        assert!(!dir.join("icons").exists(), "not even a note that it was tried");
    }

    #[test]
    fn block_detail_gives_nothing_back_for_a_private_window() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let t = 1_795_270_000_000i64;
        // A private row as an older build wrote it, with everything attached, and a normal one.
        conn.execute(
            "INSERT INTO sessions (id, bundle_id, app_name, title, url, domain, started_at, ended_at, private) VALUES
                (1, 'com.google.Chrome', 'Chrome', 'SECRET-TITLE', 'https://secret.example/x', 'secret.example', ?1, ?2, 1),
                (2, 'com.google.Chrome', 'Chrome', 'Open page', 'https://open.example/y', 'open.example', ?2, ?3, 0)",
            params![t, t + 600_000, t + 1_200_000],
        )
        .unwrap();
        let dir = std::env::temp_dir().join(format!("myday-private-detail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, at, window) in [("p.jpg", t + 1000, Some(1)), ("p2.jpg", t + 2000, None), ("o.jpg", t + 700_000, Some(2))] {
            std::fs::write(dir.join(name), b"x").unwrap();
            conn.execute("INSERT INTO screen_text (at, window_id, path, text) VALUES (?1, ?2, ?3, ?4)", params![at, window, dir.join(name).to_string_lossy(), format!("TEXT-{name}")]).unwrap();
        }
        let d = block_detail(&conn, t, t + 1_200_000, &dir).unwrap();
        let all = serde_json::to_string(&d).unwrap();
        for secret in ["SECRET", "secret.example", "TEXT-p.jpg", "p.jpg", "p2.jpg"] {
            assert!(!all.contains(secret), "{secret} came back: {all}");
        }
        // The normal window keeps its address, its text and its screenshot.
        assert!(all.contains("https://open.example/y") && all.contains("TEXT-o.jpg") && all.contains("o.jpg"), "{all}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn block_detail_says_what_the_mac_saw_during_an_away_block() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let (ds, _) = day_bounds("2026-11-20").unwrap();
        let at = |hm: &str| {
            let (h, m) = hm.split_once(':').unwrap();
            ds + h.parse::<i64>().unwrap() * HOUR + m.parse::<i64>().unwrap() * 60_000
        };
        let brk = |kind: &str, s: &str, e: &str| conn.execute("INSERT INTO breaks (kind, started_at, ended_at) VALUES (?1, ?2, ?3)", params![kind, at(s), at(e)]).unwrap();
        let win = |title: &str, domain: Option<&str>, s: &str, e: &str| conn.execute("INSERT INTO sessions (bundle_id, app_name, title, domain, started_at, ended_at) VALUES ('com.google.Chrome', 'Google Chrome', ?1, ?2, ?3, ?4)", params![title, domain, at(s), at(e)]).unwrap();
        // A morning like 8 Dec: the Mac slept, woke, went quiet, then sat locked for an hour.
        win("Inbox", Some("mail.example.com"), "11:00", "11:12");
        brk("sleep", "11:12", "11:17");
        win("Inbox", Some("mail.example.com"), "11:17", "11:30");
        brk("idle", "11:30", "11:40");
        brk("locked", "11:40", "12:43");
        let dir = std::env::temp_dir();
        let rows = |s: &str, e: &str| block_detail(&conn, at(s), at(e), &dir).unwrap().away.into_iter().map(|a| (a.kind, a.start, a.end)).collect::<Vec<_>>();
        assert_eq!(rows("11:10", "13:20"), vec![("sleep".to_string(), at("11:12"), at("11:17")), ("idle".to_string(), at("11:30"), at("11:40")), ("locked".to_string(), at("11:40"), at("12:43"))]);
        // Cut to the block, and nothing for a block they do not touch.
        assert_eq!(rows("11:35", "12:00"), vec![("idle".to_string(), at("11:35"), at("11:40")), ("locked".to_string(), at("11:40"), at("12:00"))]);
        assert!(rows("13:00", "13:30").is_empty());
        // A quiet keyboard inside a call is the call: it is not listed as away.
        win("Meet - Dana // Sam", Some("meet.google.com"), "15:00", "15:10");
        brk("idle", "15:10", "15:30");
        win("Meet - Dana // Sam", Some("meet.google.com"), "15:30", "15:40");
        assert!(rows("15:00", "15:40").is_empty());
    }

    #[test]
    fn a_new_database_starts_with_no_accounts_and_no_aliases() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        assert_eq!(conn.query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert!(myday_core::matcher_v3::default_aliases().is_empty());
    }

    #[test]
    fn default_account_rows_from_older_builds_go_unless_their_projects_are_in_use() {
        // What 1.0.9 and earlier left in every database: rows with exact = 0. An answer is exact = 1.
        let old = |c: &Connection| {
            c.execute_batch(
                "INSERT INTO accounts (bundle_id, pattern, dedicated, kind, exact, asked) VALUES
                    ('com.google.Chrome', 'northwind.example', 'Northwind', 'dedicated', 0, 1),
                    ('com.google.Chrome', 'personal', NULL, 'mixed', 0, 1);
                 DELETE FROM settings WHERE key = 'accounts_seed_cleared';",
            )
            .unwrap();
            set_account(c, "com.google.Chrome", "my client", Some("Fernhill"), true).unwrap();
            record_unknown_accounts(c, &[("com.google.Chrome".into(), "seen once".into())]);
        };
        let patterns = |c: &Connection| -> Vec<String> { c.prepare("SELECT pattern FROM accounts ORDER BY pattern").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap() };
        // Nobody here has a Northwind project: the default rows go, the person's own stay.
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        old(&conn);
        migrate_accounts(&conn).unwrap();
        assert_eq!(patterns(&conn), vec!["my client", "seen once"]);
        // Once per database: a row with exact = 0 written later is not touched.
        conn.execute("INSERT INTO accounts (bundle_id, pattern, dedicated, kind, exact, asked) VALUES ('b', 'later', 'Northwind', 'dedicated', 0, 1)", []).unwrap();
        migrate_accounts(&conn).unwrap();
        assert_eq!(patterns(&conn), vec!["later", "my client", "seen once"]);
        // The person the list belonged to has those projects: every row stays.
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        ensure_project(&conn, "northwind").unwrap();
        old(&conn);
        migrate_accounts(&conn).unwrap();
        assert_eq!(patterns(&conn), vec!["my client", "northwind.example", "personal", "seen once"]);
    }

    #[test]
    fn a_rule_for_an_account_id_is_read_by_the_name_the_id_goes_by() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let claude = myday_core::matcher_v3::CLAUDE;
        add_category_rule(&conn, &crate::rules::Conditions { app: Some(claude.into()), account: Some("0000aaaa-1111".into()), ..Default::default() }, "work", Some("Northwind"), "").unwrap();
        let account = |c: &Connection| build_engine_v3(c).unwrap().engine.rules.rules.iter().find_map(|r| r.when.account.clone());
        assert_eq!(account(&conn).as_deref(), Some("0000aaaa-1111"));
        let before = v3_fingerprint(&conn).unwrap();
        crate::store::set_label(&conn, "0000aaaa-1111", "Client account").unwrap();
        assert_eq!(account(&conn).as_deref(), Some("Client account"));
        assert_ne!(before, v3_fingerprint(&conn).unwrap(), "naming an account rebuilds the engine");
    }

    #[test]
    fn a_claude_project_and_a_repo_get_one_link_question_and_the_answer_links_them() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let t = 1_795_270_000_000;
        let add = |bundle: &str, project: &str, start: i64| {
            let mins = if project.contains('/') { 20 } else { 5 };
            conn.execute(
                "INSERT INTO sessions (bundle_id, app_name, title, project, started_at, ended_at) VALUES (?1, 'x', 'Thread: a', ?2, ?3, ?4)",
                params![bundle, project, t + start * 60_000, t + (start + mins) * 60_000],
            )
            .unwrap();
        };
        let repo = "/nowhere/code/Personal/ayadighaith.com";
        add("com.anthropic.claudefordesktop", "My wesbite", 0);
        add("com.anthropic.claudefordesktop", &format!("{repo}/src"), 12);
        // Other repo time elsewhere in the day, so the repo is not the only one seen.
        let other = "/nowhere/code/Personal/other";
        add("com.anthropic.claudefordesktop", &format!("{other}/src"), 600);
        add("com.anthropic.claudefordesktop", &format!("{other}/src"), 700);
        let (lo, hi) = (t - 1_000_000, t + 60_000_000);
        let ls = |c: &Connection| label_windows(c, &engine(c).unwrap(), windows(c, lo, hi).unwrap(), lo, hi).unwrap();
        let mut e = build_engine_v3(&conn).unwrap();
        e.repo_roots.push(repo.to_string());
        e.repo_roots.push(other.to_string());
        let q = claude_link_questions_with(&e, claude_links(&conn), claude_no_links(&conn), claude_no_pairs(&conn), &ls(&conn), &[]);
        assert_eq!(q.len(), 1);
        assert_eq!((q[0].key.as_str(), q[0].repo.as_deref()), (format!("link2:My wesbite|{repo}").as_str(), Some(repo)));
        // Skipped, or linked: no question; the link is stored for the engine to read.
        assert!(claude_link_questions_with(&e, claude_links(&conn), claude_no_links(&conn), claude_no_pairs(&conn), &ls(&conn), &[format!("link2:My wesbite|{repo}")]).is_empty());
        // A skip from the old noisy logic does not block the improved question.
        assert_eq!(claude_link_questions_with(&e, claude_links(&conn), claude_no_links(&conn), claude_no_pairs(&conn), &ls(&conn), &["link:My wesbite".into()]).len(), 1);
        link_claude_project(&conn, "My wesbite", repo).unwrap();
        assert!(claude_link_questions_with(&e, claude_links(&conn), claude_no_links(&conn), claude_no_pairs(&conn), &ls(&conn), &[]).is_empty());
        assert_eq!(build_engine_v3(&conn).unwrap().claude_links.get("my wesbite").map(String::as_str), Some(repo));
    }

    #[test]
    fn no_to_one_pair_blocks_only_that_pair_and_a_rule_mapped_project_is_not_asked() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let t = 1_795_270_000_000;
        let add = |bundle: &str, project: &str, start: i64, mins: i64| {
            conn.execute(
                "INSERT INTO sessions (bundle_id, app_name, title, project, started_at, ended_at) VALUES (?1, 'x', 'Thread: a', ?2, ?3, ?4)",
                params![bundle, project, t + start * 60_000, t + (start + mins) * 60_000],
            )
            .unwrap();
        };
        let (a, b) = ("/nowhere/code/Personal/alpha", "/nowhere/code/Personal/beta");
        add("com.anthropic.claudefordesktop", "Zeta", 0, 5);
        add("com.anthropic.claudefordesktop", "Other", 0, 5);
        add("x", &format!("{a}/src"), 6, 30);
        // Other repo time elsewhere in the day, so alpha is not the only repo seen.
        add("x", &format!("{b}/src"), 600, 90);
        let (lo, hi) = (t - 1_000_000, t + 60_000_000);
        let ls = |c: &Connection| label_windows(c, &engine(c).unwrap(), windows(c, lo, hi).unwrap(), lo, hi).unwrap();
        let mut e = build_engine_v3(&conn).unwrap();
        e.repo_roots.extend([a.to_string(), b.to_string()]);
        let ask = |c: &Connection, e: &myday_core::matcher_v3::EngineV3| claude_link_questions_with(e, claude_links(c), claude_no_links(c), claude_no_pairs(c), &ls(c), &[]);
        let keys = |q: Vec<Question>| q.into_iter().map(|q| q.key).collect::<Vec<_>>();
        assert_eq!(keys(ask(&conn, &e)), vec![format!("link2:Zeta|{a}"), format!("link2:Other|{a}")]);
        // No to Zeta and alpha: Other and alpha still asked.
        link_claude_project_no(&conn, "Zeta", a).unwrap();
        assert_eq!(keys(ask(&conn, &e)), vec![format!("link2:Other|{a}")]);
        // A rule that maps the Claude project "Other" to a project: not asked.
        e.engine.rules.rules.push(Rule {
            id: "Claude project Other".into(),
            when: Conditions { project: Some("Other".into()), ..Default::default() },
            category: "work".into(),
            project: Some("Elsewhere".into()),
            label: "Claude project Other".into(),
            sets_category: true,
        });
        assert!(ask(&conn, &e).is_empty());
    }

    #[test]
    fn a_claude_project_asked_on_two_days_is_one_question() {
        let a = quick_check::Answer { category: "work".into(), project: None };
        let q = |key: &str, minutes: f64| Question { key: key.into(), window_ids: Vec::new(), start: 0, end: 0, label: String::new(), app: String::new(), bundle_id: String::new(), domain: None, title: None, minutes, current: a.clone(), confidence: 0.5, why: String::new(), options: Vec::new(), score: 0.0, repo: None, context: Vec::new() };
        let mut qs = vec![q("link2:Glade|/r/a", 30.0), q("link2:glade|/r/a", 50.0), q("repo:/x", 1.0), q("link2:Other|/r/b", 25.0)];
        dedupe_link_questions(&mut qs);
        let keys: Vec<&str> = qs.iter().map(|q| q.key.as_str()).collect();
        assert_eq!(keys, vec!["link2:glade|/r/a", "link2:Other|/r/b", "repo:/x"]);
    }

    #[test]
    fn answering_no_to_a_link_question_stops_it_for_good_and_a_later_yes_overrides() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let t = 1_795_270_000_000;
        let add = |bundle: &str, project: &str, start: i64| {
            let mins = if project.contains('/') { 20 } else { 5 };
            conn.execute(
                "INSERT INTO sessions (bundle_id, app_name, title, project, started_at, ended_at) VALUES (?1, 'x', 'Thread: a', ?2, ?3, ?4)",
                params![bundle, project, t + start * 60_000, t + (start + mins) * 60_000],
            )
            .unwrap();
        };
        let repo = "/nowhere/code/Personal/ayadighaith.com";
        add("com.anthropic.claudefordesktop", "My wesbite", 0);
        add("com.anthropic.claudefordesktop", &format!("{repo}/src"), 12);
        let other = "/nowhere/code/Personal/other";
        add("com.anthropic.claudefordesktop", &format!("{other}/src"), 600);
        add("com.anthropic.claudefordesktop", &format!("{other}/src"), 700);
        let (lo, hi) = (t - 1_000_000, t + 60_000_000);
        let ls = |c: &Connection| label_windows(c, &engine(c).unwrap(), windows(c, lo, hi).unwrap(), lo, hi).unwrap();
        let mut e = build_engine_v3(&conn).unwrap();
        e.repo_roots.push(repo.to_string());
        e.repo_roots.push(other.to_string());
        let ask = |c: &Connection| claude_link_questions_with(&e, claude_links(c), claude_no_links(c), claude_no_pairs(c), &ls(c), &[]).len();
        assert_eq!(ask(&conn), 1);
        link_claude_project(&conn, "My wesbite", "").unwrap();
        assert_eq!(ask(&conn), 0);
        assert!(claude_links(&conn).is_empty(), "no link was made");
        // The engine does not link it either.
        assert!(build_engine_v3(&conn).unwrap().claude_links.is_empty());
        // A later yes links it and clears the no.
        link_claude_project(&conn, "My wesbite", repo).unwrap();
        assert!(claude_no_links(&conn).is_empty());
        assert_eq!(claude_links(&conn).get("my wesbite").map(String::as_str), Some(repo));
    }

    #[test]
    fn the_repo_answer_becomes_a_repo_rule_the_engine_reads() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let repo = "/nowhere/code/Personal/zeta-lab";
        // The catch-all project exists (the app always has one), so an unnamed repo is asked about.
        conn.execute("INSERT INTO clients (id, name, created_at) VALUES (7, 'Personal', 0)", []).unwrap();
        crate::rules::set_default_client(&conn, Some(7)).unwrap();
        let w = Window { id: 1, bundle_id: "com.anthropic.claudefordesktop".into(), app_name: "Claude".into(), title: Some("Thread: x".into()), project: Some(format!("{repo}/src")), start: 0, end: 600_000, ..Default::default() };
        let label = |c: &Connection| {
            let mut e = build_engine_v3(c).unwrap();
            e.repo_roots.push(repo.to_string());
            e.rebuild();
            e.label(&w, None, None)
        };
        // Before: an unknown repo (the question comes from this).
        let l0 = label(&conn);
        assert_eq!(l0.unknown_repo(), Some(repo), "{:?} {:?}", l0.category, l0.trace);
        let id = answer_repo_project(&conn, repo, "Glade Software").unwrap();
        assert!(!id.is_empty());
        let l = label(&conn);
        assert_eq!((l.category.as_str(), l.project.as_deref()), ("work", Some("Glade Software")));
        assert_eq!(l.unknown_repo(), None, "answered: not asked again");
        // The answer is a folder rule on exactly that repo, and answering again replaces it.
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM category_rules WHERE folder = ?1", [repo], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        answer_repo_project(&conn, repo, "Pinecrest").unwrap();
        assert_eq!(label(&conn).project.as_deref(), Some("Pinecrest"));
        assert!(answer_repo_project(&conn, "relative/path", "X").is_err());
        assert!(answer_repo_project(&conn, repo, "  ").is_err());
    }
}

/// One line of a breakdown: every window with the same app, title, site, folder and account.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub key: String,
    pub label: String,
    pub app: String,
    pub bundle_id: String,
    pub domain: Option<String>,
    pub title: Option<String>,
    pub project_folder: Option<String>,
    pub account: Option<String>,
    pub category: String,
    pub project: Option<String>,
    pub source: Source,
    pub why: String,
    pub ms: i64,
    pub window_ids: Vec<i64>,
    /// The earliest and the latest moment of the row. A row adds up every sighting of the same
    /// thing, so this is not a span of `ms`: see `times`.
    pub first: i64,
    pub last: i64,
    /// How many separate sightings the row adds up: windows, uses of an iPhone app, calls. 0 from
    /// a Mac of before it, where the panel counts the windows instead.
    #[serde(default)]
    pub times: u32,
    /// window, or what else put time in the total: iphone, place, call, mic, calendar, workout,
    /// sleep, added, none. Only windows can be relabeled from a breakdown.
    #[serde(default = "window_kind")]
    pub kind: String,
    /// The iPhone app's own id on an iPhone row, so a rule can be made for it (TikTok is Work).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    /// Move or People time riding on top of another category's (never sent; for summaries).
    #[serde(skip)]
    pub overlay: bool,
    /// When a window row was on screen, cut to the range: draws the panel's day band without a
    /// second, heavier request (`block_detail` for a whole day reads its screen text and files).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spans: Vec<(i64, i64)>,
}

fn window_kind() -> String {
    "window".into()
}

/// Everything that went into a category, a project, an app or a site over `[start, end)`: the
/// windows grouped, longest first, each with its label and why (like Uptime's popover, for any
/// range). Filters that are None match everything.
///
/// A category or a project is accounted like the day's totals (`day::attribute`), so the panel
/// lists exactly what its tile counts: iPhone time, places, sleep and your blocks too, and for
/// People the calls, meetings and chats; an app or a site lists its windows.
pub fn breakdown(conn: &Connection, start: i64, end: i64, category: Option<&str>, project: Option<&str>, app: Option<&str>, domain: Option<&str>) -> rusqlite::Result<Vec<Entry>> {
    if category.is_some() || project.is_some() {
        return accounted(conn, start, end, category, project, app, domain).map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()));
    }
    window_breakdown(conn, start, end, app, domain)
}

/// Every piece of a day's totals as entries, every category, so a phone panel filtered by
/// category adds up to its tile (iPhone Screen Time, calls, added blocks and sleep included).
pub fn day_entries(conn: &Connection, start: i64, end: i64) -> Result<Vec<Entry>, String> {
    accounted(conn, start, end, None, None, None, None)
}

fn window_breakdown(conn: &Connection, start: i64, end: i64, app: Option<&str>, domain: Option<&str>) -> rusqlite::Result<Vec<Entry>> {
    let (category, project): (Option<&str>, Option<&str>) = (None, None);
    let mut out: Vec<Entry> = Vec::new();
    for l in labeled(conn, start, end)? {
        if category.is_some_and(|c| c != l.label.category) {
            continue;
        }
        if project.is_some_and(|p| l.label.project.as_deref().unwrap_or("No project") != p) {
            continue;
        }
        if app.is_some_and(|a| a != l.window.bundle_id) {
            continue;
        }
        if domain.is_some_and(|d| l.window.domain.as_deref() != Some(d)) {
            continue;
        }
        let ms = l.window.end.min(end) - l.window.start.max(start);
        if ms <= 0 {
            continue;
        }
        let key = format!("{}\u{1f}{}\u{1f}{}", l.window.key(), l.label.category, l.label.project.as_deref().unwrap_or(""));
        match out.iter_mut().find(|e| e.key == key) {
            Some(e) => {
                e.ms += ms;
                e.window_ids.push(l.window.id);
                e.times += 1;
                e.first = e.first.min(l.window.start);
                e.last = e.last.max(l.window.end);
                e.spans.push((l.window.start.max(start), l.window.end.min(end)));
            }
            None => out.push(Entry {
                key,
                label: l.window.plain_label(),
                app: l.window.app_name.clone(),
                bundle_id: l.window.bundle_id.clone(),
                domain: l.window.domain.clone(),
                title: l.window.title.clone(),
                project_folder: l.window.project.clone(),
                account: l.window.account.clone(),
                category: l.label.category.clone(),
                project: l.label.project.clone(),
                source: l.label.source,
                why: l.label.why.clone(),
                ms,
                window_ids: vec![l.window.id],
                first: l.window.start,
                last: l.window.end,
                times: 1,
                kind: window_kind(),
                app_id: None,
                overlay: false,
                spans: vec![(l.window.start.max(start), l.window.end.min(end))],
            }),
        }
    }
    out.sort_by(|a, b| b.ms.cmp(&a.ms));
    Ok(out)
}

fn accounted(conn: &Connection, start: i64, end: i64, category: Option<&str>, project: Option<&str>, app: Option<&str>, domain: Option<&str>) -> Result<Vec<Entry>, String> {
    Ok(accounted_in(conn, &[start, end], category, project, app, domain)?.pop().unwrap_or_default())
}

/// `accounted`, cut at `edges` (ascending): one list per slice `[edges[i], edges[i + 1])`, each day
/// loaded once, so an hourly or daily chart adds up to the same totals as the tiles.
fn accounted_in(conn: &Connection, edges: &[i64], category: Option<&str>, project: Option<&str>, app: Option<&str>, domain: Option<&str>) -> Result<Vec<Vec<Entry>>, String> {
    use myday_core::day::Owner;
    let now = crate::capture::now_ms();
    let mut slices: Vec<Vec<Entry>> = vec![Vec::new(); edges.len().saturating_sub(1)];
    // Per slice, the sightings each row has counted already.
    let mut seen: Vec<std::collections::HashSet<String>> = vec![Default::default(); slices.len()];
    let (Some(&start), Some(&end)) = (edges.first(), edges.last()) else { return Ok(slices) };
    let mut date = date_of(start);
    loop {
        let (ds, de) = day_bounds(&date)?;
        if ds >= end {
            break;
        }
        let (s, e) = (start.max(ds), end.min(de));
        if e > s {
            let p = day_parts(conn, ds, de)?;
            let fresh = fresh_sources(conn, now);
            let input = DayInput { start: ds, end: de, now, windows: &p.windows, away: &p.away, events: &p.events, added: &p.added, categories: &p.cats, policy: &p.policy, fresh: &fresh };
            for ((out, seen), cut) in slices.iter_mut().zip(seen.iter_mut()).zip(edges.windows(2)) {
            let (bs, be) = (cut[0].max(s), cut[1].min(e));
            if be <= bs {
                continue;
            }
            for pc in day::attribute(&input, bs, be) {
                if category.is_some_and(|c| c != pc.category) {
                    continue;
                }
                // A chat or call window counted as People comes back as its window.
                let via_event = matches!(pc.owner, Owner::Event(_));
                let win = match pc.owner {
                    Owner::Window(i) => p.windows.get(i),
                    // A call span comes back as its first window, so its rows join that window's.
                    Owner::Event(i) => {
                        let id = &p.events[i].id;
                        id.strip_prefix(PEOPLE_WINDOW).or_else(|| id.strip_prefix(myday_core::calls::CALL_SPAN_ID)).and_then(|x| x.parse::<i64>().ok()).and_then(|id| p.windows.iter().find(|l| l.window.id == id))
                    }
                    _ => None,
                };
                if let Some(pr) = project {
                    // Like the project totals: work time of windows with that project.
                    let Some(l) = win else { continue };
                    if pc.overlay || pc.category != cat::WORK || l.label.project.as_deref().unwrap_or("No project") != pr {
                        continue;
                    }
                }
                if app.is_some() || domain.is_some() {
                    let Some(l) = win else { continue };
                    if app.is_some_and(|a| a != l.window.bundle_id) || domain.is_some_and(|d| l.window.domain.as_deref() != Some(d)) {
                        continue;
                    }
                }
                let sighting = match (win, pc.owner) {
                    (Some(l), _) => format!("w{}", l.window.id),
                    (None, Owner::Event(i)) => format!("e{}", p.events[i].id),
                    (None, Owner::Sleep(i)) => format!("s{ds}:{i}"),
                    (None, Owner::Added(i)) => format!("a{ds}:{i}"),
                    _ => format!("n{}", pc.first),
                };
                let x = match win {
                    Some(l) => {
                        let project = if pc.overlay { None } else { l.label.project.clone() };
                        let (source, why) = if via_event { (Source::Catalog, "Chats and calls count as People".to_string()) } else { (l.label.source, l.label.why.clone()) };
                        Entry {
                            key: format!("{}\u{1f}{}\u{1f}{}", l.window.key(), pc.category, project.as_deref().unwrap_or("")),
                            label: l.window.plain_label(),
                            app: l.window.app_name.clone(),
                            bundle_id: l.window.bundle_id.clone(),
                            domain: l.window.domain.clone(),
                            title: l.window.title.clone(),
                            project_folder: l.window.project.clone(),
                            account: l.window.account.clone(),
                            category: pc.category.clone(),
                            project,
                            source,
                            why,
                            ms: pc.ms,
                            window_ids: vec![l.window.id],
                            first: pc.first,
                            last: pc.last,
                            times: 1,
                            kind: window_kind(),
                            app_id: None,
                            overlay: pc.overlay,
                            spans: vec![(pc.first, pc.last)],
                        }
                    }
                    None => {
                        let app_id = match pc.owner {
                            Owner::Event(i) if p.events[i].kind == "phone.app" => p.events[i].source.clone().filter(|x| !x.trim().is_empty()),
                            _ => None,
                        };
                        let (kind, app, why, source) = match pc.owner {
                            Owner::Event(i) => {
                                let ev = &p.events[i];
                                let src = ev.source.clone().filter(|x| !x.trim().is_empty());
                                match ev.kind.as_str() {
                                    "phone.app" => ("iphone", "iPhone".to_string(), "iPhone Screen Time".to_string(), Source::Catalog),
                                    PHONE_CHAT => ("iphone", "iPhone".to_string(), "A chat app on your iPhone: chats count as People".to_string(), Source::Catalog),
                                    "tv.app" => ("tv", "TV".to_string(), "TV app time".to_string(), Source::Catalog),
                                    "place.visit" => ("place", "Places".into(), "A place you were".into(), Source::Catalog),
                                    "mic.in_use" => ("mic", src.unwrap_or_else(|| "Microphone".into()), "Microphone in use: counted as a call".into(), Source::Catalog),
                                    "calendar.event" => ("calendar", "Calendar".into(), "A calendar event with other people".into(), Source::Catalog),
                                    "health.workout" => ("workout", src.unwrap_or_else(|| "Workouts".into()), "A workout from Apple Health".into(), Source::Catalog),
                                    "call" => ("call", src.unwrap_or_else(|| "Calls".into()), "A call".into(), Source::Catalog),
                                    k => ("event", src.unwrap_or_else(|| k.to_string()), k.to_string(), Source::Catalog),
                                }
                            }
                            Owner::Sleep(_) => ("sleep", "Sleep".into(), pc.detail.clone().unwrap_or_else(|| "Sleep from Apple Health".into()), Source::Catalog),
                            Owner::Added(_) => ("added", "Added by you".into(), "A block you added".into(), Source::Edit),
                            _ => ("none", "Nothing recorded".into(), "No device recorded this time".into(), Source::Default),
                        };
                        Entry {
                            key: format!("{kind}\u{1f}{}\u{1f}{}", pc.label, pc.category),
                            label: pc.label.clone(),
                            app,
                            bundle_id: format!("myday.{kind}"),
                            domain: None,
                            title: Some(pc.label.clone()),
                            project_folder: None,
                            account: None,
                            category: pc.category.clone(),
                            project: None,
                            source,
                            why,
                            ms: pc.ms,
                            window_ids: Vec::new(),
                            first: pc.first,
                            last: pc.last,
                            times: 1,
                            kind: kind.to_string(),
                            app_id,
                            overlay: pc.overlay,
                            spans: Vec::new(),
                        }
                    }
                };
                // One window, one use of an iPhone app or one call is one sighting, however many
                // pieces the day cut it into.
                let fresh = seen.insert(format!("{}\u{1e}{sighting}", x.key));
                match out.iter_mut().find(|o| o.key == x.key) {
                    Some(o) => {
                        o.ms += x.ms;
                        o.times += fresh as u32;
                        o.first = o.first.min(x.first);
                        o.last = o.last.max(x.last);
                        o.spans.extend(x.spans);
                        for id in x.window_ids {
                            if !o.window_ids.contains(&id) {
                                o.window_ids.push(id);
                            }
                        }
                    }
                    None => out.push(x),
                }
            }
            }
        }
        if de >= end {
            break;
        }
        date = shift_date(&date, 1);
    }
    for out in slices.iter_mut() {
        out.sort_by(|a, b| b.ms.cmp(&a.ms));
    }
    Ok(slices)
}

/// The popover's Apps and Week tabs, from the same accounting as the day's tiles and projects
/// (`day::attribute` over the v3 labels, your fixes, rules and added blocks), so Work, Play and
/// each project read the same everywhere. Work and Play are exactly their tiles; the total, the
/// chart and the rows are the screen time behind the exclusive categories other than Sleep and
/// Away (Mac windows, iPhone Screen Time, TV, blocks you added; not places). `project` is a v3
/// project name ("No project" for work without one), `category` a category id.
pub fn summary(conn: &Connection, start: i64, end: i64, buckets: usize, app: Option<&str>, project: Option<&str>, category: Option<&str>) -> Result<crate::store::Summary, String> {
    use crate::store::Total;
    let n = buckets.max(1);
    let span = (end - start).max(1) as i128;
    let edges: Vec<i64> = (0..=n).map(|i| start + (span * i as i128 / n as i128) as i64).collect();
    let slices = accounted_in(conn, &edges, category, project, app, None)?;
    let labels: std::collections::HashMap<String, String> = conn
        .prepare("SELECT key, label FROM labels")
        .and_then(|mut st| st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect())
        .unwrap_or_default();
    let add = |v: &mut Vec<Total>, key: &str, name: &str, ms: i64, app: Option<&str>| match v.iter_mut().find(|t| t.key == key) {
        Some(t) => t.ms += ms,
        None => v.push(Total { key: key.to_string(), name: name.to_string(), ms, app: app.map(str::to_string) }),
    };
    let folder = |p: &str| std::path::Path::new(p).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string());
    let filtered = app.is_some() || project.is_some() || category.is_some();
    let (mut apps, mut sites, mut projects, mut accounts, mut titles, mut clients) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut local_projects: std::collections::HashMap<String, Vec<Total>> = std::collections::HashMap::new();
    let (mut bucket_ms, mut play_buckets) = (vec![0i64; n], vec![0i64; n]);
    let (mut total, mut play_ms, mut work_ms, mut count) = (0i64, 0i64, 0i64, 0i64);
    let (mut first_at, mut last_at): (Option<i64>, Option<i64>) = (None, None);
    for (b, list) in slices.into_iter().enumerate() {
        for e in list.into_iter().filter(|e| !e.overlay && e.category != cat::SLEEP && e.category != cat::UNTRACKED && e.ms > 0) {
            if e.category == cat::PLAY {
                play_ms += e.ms;
                play_buckets[b] += e.ms;
            } else if e.category == cat::WORK {
                work_ms += e.ms;
                // Like the day's projects: work time that windows hold.
                if e.kind == "window" {
                    let name = e.project.as_deref().unwrap_or("No project");
                    add(&mut clients, name, name, e.ms, None);
                }
            }
            // Work and Play above are the tiles to the second; the rows and the chart are screen
            // time, so a place you were (Home all evening) is not an "app".
            if e.kind == "place" || e.kind == "none" {
                continue;
            }
            total += e.ms;
            bucket_ms[b] += e.ms;
            count += e.window_ids.len().max(1) as i64;
            first_at = Some(first_at.map_or(e.first, |f| f.min(e.first)));
            last_at = Some(last_at.map_or(e.last, |l| l.max(e.last)));
            add(&mut apps, &e.bundle_id, &e.app, e.ms, None);
            if let Some(d) = e.domain.as_deref() {
                add(&mut sites, d, d, e.ms, None);
                // A dev server's row is named after the projects that served it.
                if let Some(p) = e.project_folder.as_deref().filter(|_| crate::store::is_local_domain(d)) {
                    let f = folder(p);
                    add(local_projects.entry(d.to_string()).or_default(), &f, &f, e.ms, None);
                }
            }
            if let Some(p) = e.project_folder.as_deref() {
                add(&mut projects, p, &folder(p), e.ms, None);
            }
            if let Some(a) = e.account.as_deref() {
                let name = labels.get(a).map(String::as_str).unwrap_or(a);
                add(&mut accounts, &format!("{}|{a}", e.bundle_id), name, e.ms, Some(&e.app));
            }
            if filtered {
                let t = e.title.as_deref().filter(|t| !t.trim().is_empty()).unwrap_or("No title");
                add(&mut titles, t, t, e.ms, None);
            }
        }
    }
    for site in sites.iter_mut() {
        if let Some(mut names) = local_projects.remove(&site.key) {
            names.sort_by(|a, b| b.ms.cmp(&a.ms));
            site.name = format!("{} · {}", site.key, names.into_iter().map(|t| t.name).collect::<Vec<_>>().join(", "));
        }
    }
    for v in [&mut apps, &mut sites, &mut projects, &mut accounts, &mut titles, &mut clients] {
        v.sort_by(|a, b| b.ms.cmp(&a.ms));
    }
    titles.truncate(30);
    Ok(crate::store::Summary { start, end, total_ms: total, apps, sites, projects, accounts, buckets: bucket_ms, session_count: count, first_at, last_at, titles, clients, play_ms, work_ms, play_buckets })
}

#[cfg(test)]
mod real {
    /// Today's Claude app windows and their labels: `MYDAY_DB=... cargo test real_claude -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_claude() {
        let path = std::env::var("MYDAY_DB").expect("MYDAY_DB");
        let conn = crate::store::open(std::path::Path::new(&path)).unwrap();
        let (s, e) = super::day_bounds(&super::today()).unwrap();
        let eng = super::engine(&conn).unwrap();
        let all = super::windows(&conn, s, e).unwrap();
        for l in super::label_windows(&conn, &eng, all, s, e).unwrap().iter().filter(|l| l.window.bundle_id == "com.anthropic.claudefordesktop") {
            let w = &l.window;
            println!("{} {} min | {:?} {:?} | {} {:?} {:?} {}", w.id, (w.end - w.start) / 60_000, w.title, w.project, l.label.category, l.label.project, l.label.source, l.label.why);
        }
    }

    /// What a day costs to build, piece by piece, on a COPY of the real database:
    /// `MYDAY_DB=<copy> cargo test --release real_day_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_day_cost() {
        let path = std::env::var("MYDAY_DB").expect("MYDAY_DB (a COPY of the database)");
        let conn = crate::store::open(std::path::Path::new(&path)).unwrap();
        let now = crate::capture::now_ms();
        let (s, e) = super::day_bounds(&super::today()).unwrap();
        let t = |what: &str, f: &mut dyn FnMut()| {
            let t0 = std::time::Instant::now();
            f();
            println!("{what:<28} {:>6} ms", t0.elapsed().as_millis());
        };
        t("v3_fingerprint", &mut || drop(super::v3_fingerprint(&conn).unwrap()));
        t("engine_v3 (first)", &mut || drop(super::engine_v3(&conn).unwrap()));
        t("engine_v3 (cached)", &mut || drop(super::engine_v3(&conn).unwrap()));
        t("engine (v2 base)", &mut || drop(super::engine(&conn).unwrap()));
        t("day_parts today", &mut || drop(super::day_parts(&conn, s, e).unwrap()));
        t("quick_check_upto all", &mut || drop(super::quick_check_upto(&conn, now, true, usize::MAX).unwrap()));
        t("build_day today", &mut || drop(super::build_day(&conn, &super::today(), now).unwrap()));
        t("build_day today again", &mut || drop(super::build_day(&conn, &super::today(), now).unwrap()));
        t("build_day yesterday", &mut || drop(super::build_day(&conn, &super::shift_date(&super::today(), -1), now).unwrap()));
        t("breakdown today", &mut || drop(super::breakdown(&conn, s, e, None, None, None, None).unwrap()));
    }

    /// The popover's Apps tab against the day's tiles, old and new: `MYDAY_DB=... cargo test real_summary -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_summary() {
        let path = std::env::var("MYDAY_DB").expect("MYDAY_DB");
        let conn = crate::store::open(std::path::Path::new(&path)).unwrap();
        let (s, e) = super::day_bounds(&super::today()).unwrap();
        let v = super::build_day(&conn, &super::today(), crate::capture::now_ms()).unwrap();
        let m = |x: i64| format!("{}h {:02}m", x / 3_600_000, (x / 60_000) % 60);
        for t in &v.day.totals {
            println!("tile {} {}", t.key, m(t.ms));
        }
        for p in &v.day.projects {
            println!("tile project {} {}", p.name, m(p.ms));
        }
        let old = crate::store::summary(&conn, s, e, 24, None, None, None).unwrap();
        println!("OLD total {} work {} play {}", m(old.total_ms), m(old.work_ms), m(old.play_ms));
        for c in &old.clients {
            println!("OLD client {} {}", c.name, m(c.ms));
        }
        let t0 = std::time::Instant::now();
        let new = super::summary(&conn, s, e, 24, None, None, None).unwrap();
        println!("NEW ({} ms) total {} work {} play {}", t0.elapsed().as_millis(), m(new.total_ms), m(new.work_ms), m(new.play_ms));
        for c in &new.clients {
            println!("NEW project {} {}", c.name, m(c.ms));
        }
        for a in new.apps.iter().take(8) {
            println!("NEW app {} {}", a.name, m(a.ms));
        }
        let (ws, _) = super::day_bounds(&super::shift_date(&super::today(), -6)).unwrap();
        let t0 = std::time::Instant::now();
        let week = super::summary(&conn, ws, e, 7, None, None, None).unwrap();
        println!("WEEK ({} ms) {:?}", t0.elapsed().as_millis(), week.buckets.iter().map(|b| m(*b)).collect::<Vec<_>>());
    }

    /// One day as MyDay builds it, on a COPY of the real database: totals, the ribbon, cards, the
    /// People rows. `MYDAY_DB=<copy> MYDAY_DATE=2026-12-08 cargo test real_day -- --ignored --nocapture`.
    /// MYDAY_NOW (Unix ms) builds it as of then; MYDAY_OUT writes the whole day as JSON.
    #[test]
    #[ignore]
    fn real_day() {
        let path = std::env::var("MYDAY_DB").expect("MYDAY_DB (a COPY of the database)");
        let conn = crate::store::open(std::path::Path::new(&path)).unwrap();
        let date = std::env::var("MYDAY_DATE").unwrap_or_else(|_| super::today());
        let now = std::env::var("MYDAY_NOW").ok().and_then(|n| n.parse().ok()).unwrap_or_else(crate::capture::now_ms);
        let v = super::build_day(&conn, &date, now).unwrap();
        let d = &v.day;
        let m = |x: i64| format!("{}h {:02}m", x / 3_600_000, (x / 60_000) % 60);
        let t = |ms: i64| {
            let s = (ms - d.start) / 1000;
            format!("{:02}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
        };
        println!("DAY {date} as of {} (elapsed {})", t(now), m(d.elapsed_ms));
        for x in &d.totals {
            println!("total {:<10} {}{}", x.key, m(x.ms), if x.overlay { "  (overlay)" } else { "" });
        }
        let exclusive: i64 = d.totals.iter().filter(|x| !x.overlay).map(|x| x.ms).sum();
        println!("exclusive totals sum {} ({})", m(exclusive), if exclusive == d.elapsed_ms { "= elapsed" } else { "NOT elapsed" });
        for s in &d.ribbon {
            println!("ribbon {}-{} {:<10} {}", t(s.start), t(s.end), s.category, m(s.end - s.start));
        }
        for c in &d.cards {
            println!("card {}-{} {:<8} {} | {} windows", t(c.start), t(c.end), c.category, c.name.chars().take(60).collect::<String>(), c.window_ids.len());
        }
        for w in d.when.iter().filter(|w| w.lane == "people") {
            println!("people {}-{} active {} in {} pieces | {}", t(w.start), t(w.end), m(w.active_ms), w.bursts.len(), w.label.chars().take(60).collect::<String>());
        }
        if let Ok(out) = std::env::var("MYDAY_OUT") {
            std::fs::write(out, serde_json::to_string(&v).unwrap()).unwrap();
        }
    }

    /// Two guards on joining calls, over every day of a COPY of the real database: a day with no
    /// call keeps its exclusive totals to the millisecond, and every day's painted seconds (the
    /// exclusive tiles plus what is painted with an overlay's code) still make the elapsed day.
    /// Then how far apart the sightings of one call were, against the 45-minute link.
    /// `MYDAY_DB=<copy> cargo test real_call_guards -- --ignored --nocapture`. MYDAY_NOW as in real_day.
    #[test]
    #[ignore]
    fn real_call_guards() {
        use myday_core::calls;
        use super::{day, DayInput, Override, HOUR};
        let path = std::env::var("MYDAY_DB").expect("MYDAY_DB (a COPY of the database)");
        let conn = crate::store::open(std::path::Path::new(&path)).unwrap();
        let now = std::env::var("MYDAY_NOW").ok().and_then(|n| n.parse().ok()).unwrap_or_else(crate::capture::now_ms);
        let (first, last): (i64, i64) = conn.query_row("SELECT MIN(started_at), MAX(ended_at) FROM sessions", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        let catalog = myday_core::catalog::Catalog::shipped();
        let (cats, policy) = (super::categories(&conn), super::policy(&conn));
        let m = |x: i64| format!("{}h {:02}m {:02}s", x / 3_600_000, (x / 60_000) % 60, (x / 1000) % 60);
        let mut date = super::date_of(first);
        let end_date = super::date_of(last);
        let (mut days, mut no_call, mut changed_no_call, mut not_adding_up) = (0, 0, 0, 0);
        println!("date       | call | exclusive totals changed by the fix          | exclusive + overlay-painted = elapsed");
        loop {
            let (start, end) = super::day_bounds(&date).unwrap();
            let (ms, me) = (start - 12 * HOUR, end + 12 * HOUR);
            // The day as stored, with no call joined: what trunk painted.
            let windows = super::labeled(&conn, ms, me).unwrap();
            let away = super::away(&conn, ms, me).unwrap();
            let events = super::events(&conn, ms, me).unwrap();
            let added: Vec<Override> = super::overrides(&conn, ms, me).unwrap().into_iter().filter(|o| o.kind == "add").collect();
            let has_call = calls::call_spans(&windows, &catalog).iter().any(|s| s.end > start && s.start < end);
            let before = day::build(&DayInput { start, end, now, windows: &windows, away: &away, events: &events, added: &added, categories: &cats, policy: &policy, fresh: &[] });
            // And as the app builds it now.
            let p = super::day_parts(&conn, start, end).unwrap();
            let after = day::build(&DayInput { start, end, now, windows: &p.windows, away: &p.away, events: &p.events, added: &p.added, categories: &p.cats, policy: &p.policy, fresh: &[] });
            let diffs: Vec<String> = after.totals.iter().filter(|t| !t.overlay).filter_map(|t| {
                let was = before.totals.iter().find(|b| b.key == t.key).map(|b| b.ms).unwrap_or(0);
                (was != t.ms).then(|| format!("{} {:+}s", t.key, (t.ms - was) / 1000))
            }).collect();
            let exclusive: i64 = after.totals.iter().filter(|t| !t.overlay).map(|t| t.ms).sum();
            let keys: Vec<&str> = after.totals.iter().filter(|t| !t.overlay).map(|t| t.key.as_str()).collect();
            let mut painted: std::collections::BTreeMap<&str, i64> = Default::default();
            for s in after.ribbon.iter().filter(|s| !keys.contains(&s.category.as_str())) {
                *painted.entry(s.category.as_str()).or_default() += s.end - s.start;
            }
            let sum = exclusive + painted.values().sum::<i64>();
            days += 1;
            if !has_call {
                no_call += 1;
                if !diffs.is_empty() {
                    changed_no_call += 1;
                }
            }
            if sum != after.elapsed_ms {
                not_adding_up += 1;
            }
            println!("{date} | {:<4} | {:<44} | {} + {:?} = {} of {} {}", if has_call { "yes" } else { "no" }, if diffs.is_empty() { "none".to_string() } else { diffs.join(", ") }, m(exclusive), painted.iter().map(|(k, v)| format!("{k} {}", m(*v))).collect::<Vec<_>>(), m(sum), m(after.elapsed_ms), if sum == after.elapsed_ms { "OK" } else { "DIFF" });
            if date == end_date {
                break;
            }
            date = super::shift_date(&date, 1);
        }
        println!("{days} days, {no_call} with no call, of those {changed_no_call} changed; {not_adding_up} days where the painted seconds do not make the elapsed day");

        // The links: for each call, the longest stretch between two sightings of its window.
        let all = super::labeled(&conn, first, last + 1).unwrap();
        let who = |w: &super::Window| format!("{}\u{1f}{}", catalog.lookup(w).map(|e| e.id.clone()).unwrap_or_else(|| w.bundle_id.clone()), w.title.as_deref().map(myday_core::clean_title).unwrap_or_default().to_lowercase());
        let spans = calls::call_spans(&all, &catalog);
        let mut links: Vec<(i64, &calls::CallSpan)> = Vec::new();
        for s in &spans {
            let id = all.iter().find(|l| l.window.id == s.window_id).map(|l| who(&l.window)).unwrap();
            let mut seen: Vec<&super::Window> = all.iter().map(|l| &l.window).filter(|w| w.end > w.start && w.start >= s.start && w.end <= s.end && catalog.on_call(w) && who(w) == id).collect();
            seen.sort_by_key(|w| (w.start, w.end));
            let (mut covered, mut longest) = (s.start, 0);
            for w in seen {
                longest = longest.max(w.start - covered);
                covered = covered.max(w.end);
            }
            links.push((longest, s));
        }
        links.sort_by_key(|l| std::cmp::Reverse(l.0));
        println!("{} calls; longest link between sightings: over 20 min in {}, over 30 min in {}", links.len(), links.iter().filter(|l| l.0 > 20 * 60_000).count(), links.iter().filter(|l| l.0 > 30 * 60_000).count());
        for (gap, s) in links.iter().take(8) {
            println!("link {} | {} {} min call, {} sightings | {}", m(*gap), super::date_of(s.start), (s.end - s.start) / 60_000, s.sightings, s.label.chars().take(50).collect::<String>());
        }
    }

    /// What joining calls across quiet stretches does to the whole history, on a COPY of the real
    /// database: per day the calls and the idle time they took back, the longest stretches taken
    /// back (to judge false positives), and any call over three hours.
    /// `MYDAY_DB=<copy> cargo test real_calls -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_calls() {
        use myday_core::calls;
        let path = std::env::var("MYDAY_DB").expect("MYDAY_DB (a COPY of the database)");
        let conn = crate::store::open(std::path::Path::new(&path)).unwrap();
        let (first, last): (i64, i64) = conn.query_row("SELECT MIN(started_at), MAX(ended_at) FROM sessions", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        let mut windows = super::labeled(&conn, first, last + 1).unwrap();
        let mut away = super::away(&conn, first, last + 1).unwrap();
        let idle_before = away.iter().filter(|a| a.kind == "idle").count();
        let catalog = myday_core::catalog::Catalog::shipped();
        let spans = calls::call_spans(&windows, &catalog);
        let titles: std::collections::HashMap<i64, String> = windows.iter().map(|l| (l.window.id, format!("{} · {}", l.window.app_name, l.window.title.as_deref().unwrap_or("")).chars().take(70).collect())).collect();
        let bridged = calls::bridge(&mut windows, &mut away, &spans);
        let hm = |ms: i64| chrono::TimeZone::timestamp_millis_opt(&chrono::Local, ms).single().map(|t| t.format("%H:%M").to_string()).unwrap_or_default();
        let min = |ms: i64| (ms as f64 / 60_000.0).round() as i64;
        println!("{} windows, {} idle rows, {} calls, {} idle rows taken back ({} min)", windows.len(), idle_before, spans.len(), bridged.len(), min(bridged.iter().map(|b| b.gained_ms).sum()));
        let mut days: std::collections::BTreeMap<String, (usize, usize, i64, i64)> = Default::default();
        for s in &spans {
            let d = days.entry(super::date_of(s.start)).or_default();
            d.0 += 1;
            d.3 += s.end - s.start;
        }
        for b in &bridged {
            let d = days.entry(super::date_of(spans[b.span].start)).or_default();
            d.1 += 1;
            d.2 += b.gained_ms;
        }
        println!("date       | calls | call min | idle rows taken back | min taken back");
        for (date, (n, rows, gained, len)) in &days {
            println!("{date} | {n:>5} | {:>8} | {rows:>20} | {:>14}", min(*len), min(*gained));
        }
        let mut longest: Vec<&calls::Bridged> = bridged.iter().collect();
        longest.sort_by_key(|b| std::cmp::Reverse(b.end - b.start));
        println!("LONGEST idle rows taken back:");
        for b in longest.iter().take(15) {
            let s = &spans[b.span];
            println!("{} {}-{} {:>3} min | call {}-{} {} | to: {}", super::date_of(b.start), hm(b.start), hm(b.end), min(b.end - b.start), hm(s.start), hm(s.end), s.label.chars().take(50).collect::<String>(), titles.get(&b.window_id).cloned().unwrap_or_default());
        }
        println!("CALLS over 3 hours:");
        for s in spans.iter().filter(|s| s.end - s.start > 3 * super::HOUR) {
            println!("{} {}-{} {} min, in front {} min in {} sightings | {}", super::date_of(s.start), hm(s.start), hm(s.end), min(s.end - s.start), min(s.front_ms), s.sightings, s.label.chars().take(60).collect::<String>());
        }
    }

    /// One breakdown panel on a COPY of the real database, row by row, then every window of each
    /// row with the rungs that labeled it. `MYDAY_DB=<copy> MYDAY_DATE=2026-12-08 MYDAY_CATEGORY=work
    /// MYDAY_PROJECT=Personal cargo test real_panel -- --ignored --nocapture`. MYDAY_UNDER (minutes)
    /// lists the windows only of rows shorter than that.
    #[test]
    #[ignore]
    fn real_panel() {
        let path = std::env::var("MYDAY_DB").expect("MYDAY_DB (a COPY of the database)");
        let conn = crate::store::open(std::path::Path::new(&path)).unwrap();
        let date = std::env::var("MYDAY_DATE").unwrap_or_else(|_| super::today());
        let category = std::env::var("MYDAY_CATEGORY").ok();
        let project = std::env::var("MYDAY_PROJECT").ok();
        let under: i64 = std::env::var("MYDAY_UNDER").ok().and_then(|n| n.parse().ok()).unwrap_or(i64::MAX / 60_000);
        let (s, e) = super::day_bounds(&date).unwrap();
        let t = |ms: i64| {
            let x = (ms - s) / 1000;
            format!("{:02}:{:02}:{:02}", x / 3600, x % 3600 / 60, x % 60)
        };
        let rows = super::breakdown(&conn, s, e, category.as_deref(), project.as_deref(), None, None).unwrap();
        let labeled = super::labeled(&conn, s - 12 * super::HOUR, e + 12 * super::HOUR).unwrap();
        println!("PANEL {date} category {category:?} project {project:?}: {} rows, {} s", rows.len(), rows.iter().map(|r| r.ms).sum::<i64>() / 1000);
        for r in &rows {
            println!("ROW {:>5}s {}-{} | {} | {} | {:?} | {} {:?} | {:?}: {} | {} windows, {} times", r.ms / 1000, t(r.first), t(r.last), r.app, r.label.chars().take(70).collect::<String>(), r.domain, r.category, r.project, r.source, r.why, r.window_ids.len(), r.times);
            if r.ms >= under * 60_000 {
                continue;
            }
            for l in labeled.iter().filter(|l| r.window_ids.contains(&l.window.id)) {
                println!("    win {} {}-{} {:>4}s conf {:.2} {:?} | {}", l.window.id, t(l.window.start), t(l.window.end), l.window.ms() / 1000, l.label.confidence, l.label.split, l.label.why);
                for step in &l.label.trace {
                    println!("        {} -> {} ({})", step.rung, step.verdict, step.evidence.chars().take(110).collect::<String>());
                }
            }
        }
    }

    /// On a copy of the real database: `MYDAY_DB=... cargo test real_breakdown -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_breakdown() {
        let path = std::env::var("MYDAY_DB").expect("MYDAY_DB");
        let conn = crate::store::open(std::path::Path::new(&path)).unwrap();
        let (s, e) = super::day_bounds(&super::today()).unwrap();
        for x in super::breakdown(&conn, s, e, None, None, None, Some("www.messenger.com")).unwrap().iter().chain(super::breakdown(&conn, s, e, None, None, None, Some("messenger.com")).unwrap().iter()).take(6) {
            println!("MSG {} | {} min | {} {:?} | {:?} {}", x.label.chars().take(50).collect::<String>(), x.ms / 60_000, x.category, x.project, x.source, x.why);
        }
        let all = super::breakdown(&conn, s, e, None, None, None, None).unwrap();
        let work = super::breakdown(&conn, s, e, Some("work"), None, None, None).unwrap();
        let myday = super::breakdown(&conn, s, e, Some("work"), Some("MyDay"), None, None).unwrap();
        let none = super::breakdown(&conn, s, e, Some("work"), Some("No project"), None, None).unwrap();
        let v = super::build_day(&conn, &super::today(), crate::capture::now_ms()).unwrap();
        let mins = |x: &[super::Entry]| x.iter().map(|e| e.ms).sum::<i64>() / 60_000;
        let eng = super::engine(&conn).unwrap();
        for w in super::windows(&conn, s, e).unwrap().iter().filter(|w| w.domain.as_deref() == Some("amazon.fr")).take(2) {
            println!("AMZ cat={:?} label={:?}", eng.catalog.lookup(w).map(|x| (&x.default, x.ambiguous)), eng.label(w, None, None));
            println!("AMZ first_match={:?}", eng.rules.first_match(w).map(|r| &r.label));
        }
        println!("entries {} ({} min), work {} min, MyDay {} min, no project {} min", all.len(), mins(&all), mins(&work), mins(&myday), mins(&none));
        let day = super::day_entries(&conn, s, e).unwrap();
        println!("day_entries {} entries (phone keeps the first 400)", day.len());
        for t in &v.day.totals {
            let sum: i64 = day.iter().filter(|x| x.category == t.key).map(|x| x.ms).sum();
            let kept: i64 = day.iter().take(400).filter(|x| x.category == t.key).map(|x| x.ms).sum();
            println!("total {} tile {} ms ({} min) | day_entries {} ms ({} min) | first 400 {} min | {}", t.key, t.ms, t.ms / 60_000, sum, sum / 60_000, kept / 60_000, if sum == t.ms { "MATCH" } else { "DIFF" });
        }
        for p in &v.day.projects {
            println!("project {} {} min", p.name, p.ms / 60_000);
        }
        let personal = super::breakdown(&conn, s, e, Some("work"), Some("Personal"), None, None).unwrap();
        for x in personal.iter().take(14) {
            println!("  {} | {} min | {:?} {}", x.label, x.ms / 60_000, x.source, x.why);
        }
    }
}

#[derive(Debug, Clone)]
struct CardName {
    start: i64,
    end: i64,
    name: String,
    source: String,
}

fn card_names(conn: &Connection, start: i64, end: i64) -> Vec<CardName> {
    conn.prepare("SELECT started_at, ended_at, name, source FROM card_names WHERE ended_at > ?1 AND started_at < ?2 ORDER BY created_at")
        .and_then(|mut s| s.query_map(params![start, end], |r| Ok(CardName { start: r.get(0)?, end: r.get(1)?, name: r.get(2)?, source: r.get(3)? }))?.collect())
        .unwrap_or_default()
}

/// A name belongs to a card when their spans overlap for most of the shorter one, so a card that
/// grows or shrinks a little when the merge re-runs keeps its name.
fn covers(n: &CardName, s: i64, e: i64) -> bool {
    let overlap = n.end.min(e) - n.start.max(s);
    overlap > 0 && overlap * 2 >= (n.end - n.start).min(e - s)
}

/// Your names first, then the model's, over the built-in intent titles.
pub fn apply_names(conn: &Connection, cards: &mut [myday_core::merge::Card]) {
    let (Some(s), Some(e)) = (cards.first().map(|c| c.start), cards.last().map(|c| c.end)) else { return };
    let names = card_names(conn, s, e);
    for c in cards.iter_mut() {
        let pick = names.iter().rev().filter(|n| n.source == "user").find(|n| covers(n, c.start, c.end)).or_else(|| names.iter().rev().filter(|n| n.source == "ai").find(|n| covers(n, c.start, c.end)));
        if let Some(n) = pick {
            c.name = n.name.clone();
            c.name_source = Some(n.source.clone());
        }
    }
}

/// Renames a session. Replaces earlier names you gave the same span.
pub fn rename_card(conn: &Connection, start: i64, end: i64, name: &str) -> rusqlite::Result<()> {
    let old: Vec<String> = conn
        .prepare("SELECT id, started_at, ended_at FROM card_names WHERE source = 'user' AND ended_at > ?1 AND started_at < ?2")?
        .query_map(params![start, end], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?
        .filter_map(|r| r.ok())
        .filter(|(_, s, e)| covers(&CardName { start: *s, end: *e, name: String::new(), source: String::new() }, start, end))
        .map(|x| x.0)
        .collect();
    for id in old {
        conn.execute("DELETE FROM card_names WHERE id = ?1", [id])?;
    }
    if !name.trim().is_empty() {
        conn.execute(
            "INSERT INTO card_names (id, started_at, ended_at, name, source, model, created_at) VALUES (?1, ?2, ?3, ?4, 'user', NULL, ?5)",
            params![new_id(), start, end, name.trim(), crate::capture::now_ms()],
        )?;
    }
    Ok(())
}

pub fn store_ai_name(conn: &Connection, start: i64, end: i64, name: &str, model: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO card_names (id, started_at, ended_at, name, source, model, created_at) VALUES (?1, ?2, ?3, ?4, 'ai', ?5, ?6)",
        params![new_id(), start, end, name, model, crate::capture::now_ms()],
    )?;
    Ok(())
}

/// Sessions worth a model title: 20+ minutes, no name yet from you or the model.
pub fn cards_to_name(conn: &Connection, date: &str, now: i64) -> Vec<myday_core::merge::Card> {
    let Ok(v) = build_day(conn, date, now) else { return Vec::new() };
    v.day.cards.into_iter().filter(|c| c.name_source.as_deref() == Some("intent") && c.end - c.start >= 20 * 60_000 && c.end < now - 10 * 60_000 && !c.top.is_empty()).collect()
}

/// The anti-invention check from the benchmark: every content word of a proposed name must appear
/// in the session's window titles, app names or project names.
pub fn name_is_grounded(name: &str, sources: &str) -> bool {
    const FREE: &[&str] = &["a", "an", "the", "and", "or", "of", "on", "in", "for", "with", "to", "at", "about", "from", "by", "your", "my", "new", "building", "watching", "writing", "reading", "researching", "planning", "designing", "working", "coding", "reviewing", "shopping", "chatting", "browsing", "fixing", "testing", "debugging", "learning", "setting", "up", "messages", "email", "meeting", "call", "calls", "editing", "drafting", "comparing", "buying", "looking", "into"];
    let hay = sources.to_lowercase();
    let words: Vec<String> = name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
    if words.is_empty() || words.len() > 8 || name.chars().count() > 48 {
        return false;
    }
    words.iter().all(|w| FREE.contains(&w.as_str()) || hay.contains(w.as_str()) || (w.len() > 4 && hay.contains(&w[..w.len() - 1])))
}

#[cfg(test)]
mod names {
    use super::*;

    #[test]
    fn grounded_names_pass_and_invented_ones_fail() {
        let src = "ChatGPT Home Server Purchase Research amazon.fr Duracell Personal";
        assert!(name_is_grounded("Researching a home server purchase", src));
        assert!(!name_is_grounded("Planning a trip to Japan", src));
        assert!(!name_is_grounded("", src));
    }

    #[test]
    fn a_rename_sticks_when_the_card_shifts() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        rename_card(&conn, 1_000_000, 4_600_000, "Home server").unwrap();
        let n = card_names(&conn, 0, 10_000_000);
        assert!(covers(&n[0], 1_200_000, 4_400_000));
        assert!(!covers(&n[0], 4_500_000, 9_000_000));
        rename_card(&conn, 1_100_000, 4_600_000, "Home server research").unwrap();
        assert_eq!(card_names(&conn, 0, 10_000_000).len(), 1);
    }
}

#[cfg(test)]
mod site_icons_live {
    #[test]
    #[ignore]
    fn fetches_real_icons() {
        let dir = std::env::temp_dir().join("myday-icons-test/myday.sqlite");
        for d in ["messenger.com", "youtube.com", "github.com", "amazon.fr", "claude.ai", "instagram.com"] {
            let u = super::site_icon_data_url(&dir, d);
            println!("{d}: {}", u.map(|u| format!("{} bytes {}", u.len(), &u[..30])).unwrap_or("none".into()));
        }
    }
}

#[cfg(test)]
mod localhost_labels_live {
    /// Prints how localhost windows are labeled in a COPY of the database. Run with
    /// `MYDAY_DB=/path/to/copy.sqlite cargo test localhost_labels_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn prints_localhost_labels() {
        let Ok(path) = std::env::var("MYDAY_DB") else { return };
        let conn = crate::store::open(std::path::Path::new(&path)).unwrap();
        let engine = super::engine(&conn).unwrap();
        let (start, end) = (1_795_381_200_000, 1_795_554_000_000); // 23 Nov 00:00 to 25 Nov 00:00, UTC+1
        let windows = super::windows(&conn, start, end).unwrap();
        for l in super::label_windows(&conn, &engine, windows, start, end).unwrap() {
            let w = &l.window;
            if !matches!(w.domain.as_deref(), Some("localhost:4322" | "localhost:4390")) {
                continue;
            }
            println!(
                "{} {:<15} {:<52.52} {:<6} {:<14} {:.2} {}",
                w.start, w.domain.as_deref().unwrap_or(""), w.title.as_deref().unwrap_or(""), l.label.category, l.label.project.as_deref().unwrap_or("-"), l.label.confidence, l.label.why
            );
        }
    }
}

#[cfg(test)]
mod claude_card_live {
    /// Today's "Claude" windows, the Quick check card for them, and how many AI labels today a
    /// deterministic label now overrules. On a COPY: `MYDAY_DB=... cargo test claude_card_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn prints_claude_card() {
        let Ok(path) = std::env::var("MYDAY_DB") else { return };
        let conn = crate::store::open(std::path::Path::new(&path)).unwrap();
        let engine = super::engine(&conn).unwrap();
        let (s, e) = super::day_bounds(&super::today()).unwrap();
        let ai = super::ai_labels(&conn, s, e).unwrap();
        let ls = super::label_windows(&conn, &engine, super::windows(&conn, s, e).unwrap(), s, e).unwrap();
        for l in ls.iter().filter(|l| l.window.bundle_id == "com.anthropic.claudefordesktop" && l.window.title.as_deref() == Some("Claude")) {
            let w = &l.window;
            println!("{} {:>5.1} min | ai {:?} | {} {:?} {:.2} {:?} {}", w.id, w.ms() as f64 / 60_000.0, ai.get(&w.id).map(|a| (&a.category, &a.project)), l.label.category, l.label.project, l.label.confidence, l.label.source, l.label.why);
        }
        for q in myday_core::quick_check::questions(&ls, &engine, &[], 50, 0.0).iter().filter(|q| q.bundle_id == "com.anthropic.claudefordesktop" && q.title.as_deref() == Some("Claude")) {
            println!("CARD {:.0} min, now {} {:?} {:.2}, options {:?}", q.minutes, q.current.category, q.current.project, q.confidence, q.options.iter().map(|o| (o.category.as_str(), o.project.as_deref())).collect::<Vec<_>>());
        }
        let all = super::windows(&conn, s, e).unwrap();
        for w in all.iter().filter(|w| w.bundle_id == "com.anthropic.claudefordesktop" && w.id == 7420) {
            let l = engine.label_with(w, None, ai.get(&w.id), engine.neighbour_project(w, &all));
            println!("NO EDIT {} | {} {:?} {:.2} {:?} {} | options {:?}", w.id, l.category, l.project, l.confidence, l.source, l.why, engine.candidates(w, &l));
        }
        for l in ls.iter().filter(|l| l.window.account.as_deref() == Some("Tallgrass")) {
            let r = engine.rules.first_match(&l.window).or_else(|| engine.rules.project_rule(&l.window));
            println!("SLACK {} {:?} | {} {:?} {:.2} {:?} {} | rule {:?}", l.window.id, l.window.title, l.label.category, l.label.project, l.label.confidence, l.label.source, l.label.why, r.map(|r| (&r.id, &r.label, &r.when)));
        }
        let with_ai = ls.iter().filter(|l| ai.contains_key(&l.window.id)).count();
        let overruled = ls.iter().filter(|l| ai.contains_key(&l.window.id) && l.label.source != myday_core::model::Source::Ai).count();
        let raw = all.iter().filter(|w| ai.contains_key(&w.id) && engine.label_with(w, None, ai.get(&w.id), engine.neighbour_project(w, &all)).source != myday_core::model::Source::Ai).count();
        println!("ignoring edits: {raw} of {with_ai} AI-labelled windows now overruled");
        println!("today: {with_ai} windows have an AI label, {overruled} now labelled by something surer");
    }

}

#[cfg(test)]
mod place_names_tests {
    #[test]
    fn places_get_letters_in_the_order_first_visited_and_home_stays_home() {
        let home = (38.700, -9.140);
        let visits = [(38.710, -9.150, 30), (38.700, -9.140, 10), (38.720, -9.160, 20), (38.7105, -9.1505, 40)];
        let names = super::place_names(&visits, Some(home));
        assert_eq!(names, vec!["Place B", "Home", "Place A", "Place B"]);
        assert_eq!(super::place_names(&visits, None)[1], "Place A");
    }
}

#[cfg(test)]
mod bundled_site_icons_tests {
    #[test]
    fn a_lookup_walks_up_to_the_parent_and_stops_before_the_top_level_name() {
        // Whatever is in the pack, these must end (no loop) and never match a bare "com".
        assert!(super::bundled_site_icon("com").is_none());
        assert!(super::bundled_site_icon("").is_none());
        let _ = super::bundled_site_icon("a.b.c.d.example.com");
        // The pack is valid, and its well-known sites are found, subdomains through their parent.
        let v: serde_json::Value = serde_json::from_str(super::BUNDLED_SITE_ICONS).unwrap();
        assert!(v["icons"].as_array().is_some_and(|a| a.len() > 500));
        assert!(super::bundled_site_icon("github.com").is_some_and(|u| u.starts_with("data:image/png;base64,")));
        assert_eq!(super::bundled_site_icon("some.page.github.com"), super::bundled_site_icon("github.com"));
    }

    #[test]
    fn fetching_icons_is_off_until_switched_on() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        assert!(!super::icons_may_fetch(&conn));
        // The old switch, on by default before, no longer allows anything.
        super::set_setting(&conn, "site_icons", "on").unwrap();
        assert!(!super::icons_may_fetch(&conn));
        super::set_setting(&conn, "site_icons_live", "on").unwrap();
        assert!(super::icons_may_fetch(&conn));
    }
}


#[cfg(test)]
mod pause_tests {
    use super::*;

    #[test]
    fn paused_time_is_cut_out_of_anything_stored_later() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let h = 3_600_000i64;
        // Paused 10:00-11:00, resumed early at 10:30; paused again 14:00-15:00.
        set_paused_until(&conn, &(11 * h).to_string(), 10 * h).unwrap();
        assert!(paused_now(&conn, 10 * h + 1));
        set_paused_until(&conn, "0", 10 * h + h / 2).unwrap();
        set_paused_until(&conn, &(15 * h).to_string(), 14 * h).unwrap();
        assert_eq!(pauses(&conn), vec![(10 * h, 10 * h + h / 2), (14 * h, 15 * h)]);
        let p = pauses(&conn);
        assert_eq!(outside_pauses(&p, 14 * h + 1, 15 * h), None);
        assert_eq!(outside_pauses(&p, 9 * h, 10 * h + h / 4), Some((9 * h, 10 * h)));
        // Cut in the middle: the longer side stays.
        assert_eq!(outside_pauses(&p, 13 * h, 18 * h), Some((15 * h, 18 * h)));
        assert_eq!(outside_pauses(&p, 14 * h + 5, 14 * h + 5), None);
        // An event from Biome or Health about the paused span is not stored.
        let e = Event { id: "x".into(), device_id: "d".into(), kind: "iphone.app".into(), start: 14 * h + 60_000, end: 14 * h + 120_000, ..Default::default() };
        assert!(!insert_event(&conn, &e).unwrap());
        let e = Event { id: "y".into(), start: 13 * h + h / 2, end: 14 * h + h / 2, ..e };
        assert!(insert_event(&conn, &e).unwrap());
        let (s, en): (i64, i64) = conn.query_row("SELECT started_at, ended_at FROM events WHERE id = 'y'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((s, en), (13 * h + h / 2, 14 * h));
    }

    #[test]
    fn iphone_apps_follow_your_app_rules_and_class_defaults() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let catalog = Catalog::shipped();
        let ev = |id: &str, bundle: &str, label: &str| Event {
            id: id.into(),
            kind: "phone.app".into(),
            label: Some(label.into()),
            source: Some(bundle.into()),
            ..Default::default()
        };
        let fresh = || vec![ev("1", "com.zhiliaoapp.musically", "TikTok|play"), ev("2", "com.burbn.instagram", "Instagram|play"), ev("3", "com.example.notes", "Notes|other")];
        // Nothing set: nothing changes.
        let mut e = fresh();
        relabel_phone_apps(&conn, &mut e, &catalog);
        assert_eq!(e, fresh());
        // Social feeds are Work: TikTok and Instagram move, an unknown app does not.
        set_class_default(&conn, "scrolling", Some("work")).unwrap();
        let mut e = fresh();
        relabel_phone_apps(&conn, &mut e, &catalog);
        assert_eq!(e[0].label.as_deref(), Some("TikTok|work"));
        assert_eq!(e[1].label.as_deref(), Some("Instagram|work"));
        assert_eq!(e[2].label.as_deref(), Some("Notes|other"));
        // A rule on the app itself wins over the default.
        let when = myday_core::rules::Conditions { app: Some("com.burbn.instagram".into()), ..Default::default() };
        add_category_rule(&conn, &when, "play", None, "").unwrap();
        let mut e = fresh();
        relabel_phone_apps(&conn, &mut e, &catalog);
        assert_eq!(e[0].label.as_deref(), Some("TikTok|work"));
        assert_eq!(e[1].label.as_deref(), Some("Instagram|play"));
        // Clearing the default leaves the rule.
        set_class_default(&conn, "scrolling", None).unwrap();
        assert!(class_defaults(&conn).is_empty());
        let mut e = fresh();
        relabel_phone_apps(&conn, &mut e, &catalog);
        assert_eq!(e[0].label.as_deref(), Some("TikTok|play"));
        assert_eq!(e[1].label.as_deref(), Some("Instagram|play"));
    }

    #[test]
    fn class_defaults_reject_unknown_kinds_and_categories() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        assert!(set_class_default(&conn, "nonsense", Some("work")).is_err());
        assert!(set_class_default(&conn, "scrolling", Some("no-such-category")).is_err());
        // A stale stored value never labels anything.
        set_setting(&conn, "class_defaults", r#"{"scrolling":"gone","nonsense":"work"}"#).unwrap();
        assert!(class_defaults(&conn).is_empty());
        let list = class_default_list(&conn);
        let s = list.iter().find(|c| c.id == "scrolling").unwrap();
        assert!(s.yours.is_none() && !s.examples.is_empty(), "{s:?}");
    }
}

#[cfg(test)]
mod source_tests {
    use super::*;

    const MIN: i64 = 60_000;

    fn device(id: &str, kind: &str, name: &str, last_seen: Option<i64>) -> DeviceInfo {
        DeviceInfo { id: id.into(), kind: kind.into(), name: name.into(), last_seen }
    }

    fn kinds(s: &[DaySource]) -> Vec<&str> {
        s.iter().map(|s| s.kind).collect()
    }

    /// The chips' data: each device the person has, once, by kind, with its own time.
    #[test]
    fn a_day_lists_the_computer_the_phone_and_a_tv_in_use_with_their_times() {
        let now = 1_000 * HOUR;
        let devices = [device("mac-1", "mac", "Studio Mac", Some(now)), device("iphone-old", "iphone", "Old iPhone", Some(now - 20 * 24 * HOUR)), device("iphone-1", "iphone", "Pocket iPhone", Some(now - 9 * MIN))];
        let s = day_sources(&devices, "mac-1", Some(now - 2 * MIN), Some(now - 55 * MIN), &[("Den TV".into(), now - 12 * MIN)], now);
        assert_eq!(kinds(&s), ["computer", "phone", "phone_apps", "tv"]);
        assert_eq!(s[0], DaySource { kind: SOURCE_COMPUTER, name: "Studio Mac".into(), at: now - 2 * MIN });
        // The phone seen most recently, not the row a reinstall left behind.
        assert_eq!(s[1], DaySource { kind: SOURCE_PHONE, name: "Pocket iPhone".into(), at: now - 9 * MIN });
        assert_eq!(s[3], DaySource { kind: SOURCE_TV, name: "Den TV".into(), at: now - 12 * MIN });
    }

    #[test]
    fn a_device_the_person_does_not_have_is_not_listed() {
        let now = 1_000 * HOUR;
        let mac = [device("mac-1", "mac", "Studio Mac", Some(now))];
        // A Mac alone that has never sorted: nothing to say yet.
        assert!(day_sources(&mac, "mac-1", None, None, &[], now).is_empty());
        assert_eq!(kinds(&day_sources(&mac, "mac-1", Some(now), None, &[], now)), ["computer"]);
        // No iPhone app, but macOS hands over the iPhone's app time: that is still a phone.
        assert_eq!(kinds(&day_sources(&mac, "mac-1", Some(now), Some(now - HOUR), &[], now)), ["computer", "phone_apps"]);
        // A TV not read for days is not in use.
        assert_eq!(kinds(&day_sources(&mac, "mac-1", Some(now), None, &[("Den TV".into(), now - 4 * 24 * HOUR)], now)), ["computer"]);
        // A phone that went quiet long ago stays listed: a sync that broke must stay in sight.
        let quiet = [device("mac-1", "mac", "Studio Mac", Some(now)), device("iphone-1", "iphone", "Pocket iPhone", Some(now - 30 * 24 * HOUR))];
        assert_eq!(kinds(&day_sources(&quiet, "mac-1", Some(now), None, &[], now)), ["computer", "phone"]);
    }

    /// 8 Dec: "Sorted until 20:07" at 21:03, because iOS had last sent app time at 20:07.
    #[test]
    fn app_time_no_longer_holds_the_sorted_time_back() {
        let (start, now) = (1_000 * HOUR, 1_021 * HOUR);
        let end = start + 24 * HOUR;
        let phone = DaySource { kind: SOURCE_PHONE, name: "Pocket iPhone".into(), at: now - 10 * MIN };
        let apps = DaySource { kind: SOURCE_PHONE_APPS, name: "iPhone app time".into(), at: now - 56 * MIN };
        let tv = DaySource { kind: SOURCE_TV, name: "Den TV".into(), at: now - 25 * MIN };
        assert_eq!(sorted_until(&[phone.clone(), apps.clone()], start, end, now), now - 10 * MIN);
        assert_eq!(sorted_until(&[phone.clone(), apps.clone(), tv], start, end, now), now - 25 * MIN);
        assert_eq!(sorted_until(&[apps.clone()], start, end, now), now);
        // A phone silent for days does not hold the day either; never outside the day.
        let silent = DaySource { kind: SOURCE_PHONE, name: "Pocket iPhone".into(), at: now - 5 * 24 * HOUR };
        assert_eq!(sorted_until(&[silent], start, end, now), now);
        assert_eq!(sorted_until(&[DaySource { at: start - HOUR, ..phone.clone() }], start, end, now), start);
        // An app from before `sources` still gets the list by name, without the Mac in it.
        let computer = DaySource { kind: SOURCE_COMPUTER, name: "Studio Mac".into(), at: now };
        let names: Vec<String> = settle_names(&[computer, phone, apps], now).into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["Pocket iPhone", "iPhone app time"]);
    }

    #[test]
    fn a_sort_is_due_after_ten_minutes_or_when_there_was_none() {
        let now = 1_000 * HOUR;
        let ten = 10 * MIN;
        assert!(sort_due(None, now, ten));
        assert!(!sort_due(Some(now - 9 * MIN), now, ten));
        assert!(!sort_due(Some(now - ten), now, ten));
        assert!(sort_due(Some(now - ten - 1), now, ten));
        // A clock that was set back cannot hold the next sort off.
        assert!(sort_due(Some(now + HOUR), now, ten));
    }

    #[test]
    fn todays_view_carries_the_sort_time_and_the_sources() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let now = crate::capture::now_ms();
        conn.execute("INSERT INTO devices (id, kind, name, created_at, last_seen) VALUES ('iphone-1', 'iphone', 'Pocket iPhone', ?1, ?1)", [now - 7 * MIN]).unwrap();
        let v = build_day(&conn, &today(), now).unwrap();
        // Never sorted: no time, and the phone is listed all the same.
        assert_eq!(v.sorted_at, None);
        assert!(v.sources.iter().any(|s| s.kind == SOURCE_PHONE && s.at == now - 7 * MIN));
        set_setting(&conn, SORTED_AT, &(now - 3 * MIN).to_string()).unwrap();
        let v = build_day(&conn, &today(), now).unwrap();
        assert_eq!(v.sorted_at, Some(now - 3 * MIN));
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(json["sorted_at"], serde_json::json!(now - 3 * MIN));
        assert_eq!(json["sources"][0]["kind"], "computer");
    }

    #[test]
    #[ignore]
    fn zz_replay_day() {
        use super::*;
        use chrono::TimeZone;
        let path = std::env::var("MYDAY_REPLAY_DB").unwrap();
        let date = std::env::var("MYDAY_REPLAY_DATE").unwrap();
        let conn = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let now: i64 = std::env::var("MYDAY_REPLAY_NOW").unwrap().parse().unwrap();
        let d = build_day(&conn, &date, now).unwrap();
        // MYDAY_REPLAY_FROM / _TO (ms): also print each window in that range with its label.
        if let (Ok(from), Ok(to)) = (std::env::var("MYDAY_REPLAY_FROM"), std::env::var("MYDAY_REPLAY_TO")) {
            let (from, to): (i64, i64) = (from.parse().unwrap(), to.parse().unwrap());
            let (start, end) = day_bounds(&date).unwrap();
            let parts = day_parts(&conn, start, end).unwrap();
            let mut ws: Vec<&Labeled> = parts.windows.iter().filter(|l| l.window.end > from && l.window.start < to).collect();
            ws.sort_by_key(|l| l.window.start);
            for l in ws {
                let rung = l.label.trace.iter().find(|t| t.rung.starts_with("project: ")).map(|t| t.rung.clone()).unwrap_or_default();
                println!("WIN {} {:>4}s {} | {} | {:?} | {} | proj {:?} evid {:?} | {:?} {}", chrono::Local.timestamp_millis_opt(l.window.start).unwrap().format("%H:%M:%S"), l.window.ms() / 1000, l.window.id, l.window.app_name, l.window.title.as_deref().unwrap_or(""), l.label.category, l.label.project, l.label.evidenced_project(), l.label.source, rung);
            }
        }
        for c in &d.day.cards {
            let tops: Vec<String> = c.top.iter().map(|t| format!("{}[{}]{}", t.label, t.project.clone().unwrap_or_default(), t.ms / 60000)).collect();
            println!("REPLAY {} - {} {:?} {} | {:?} | {}", chrono::Local.timestamp_millis_opt(c.start).unwrap().format("%H:%M"), chrono::Local.timestamp_millis_opt(c.end).unwrap().format("%H:%M"), c.kind, c.name, c.project, tops.join(", "));
        }
    }
}
