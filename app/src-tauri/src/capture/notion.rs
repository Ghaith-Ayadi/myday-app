//! The Notion workspace a window belongs to, from Notion's own saved state, never from page content.
//!
//! `state.json` (in `~/Library/Application Support/Notion`) lists every window with its tabs; each
//! tab carries a `currentSpaceId` and the tab title. The space name comes from the `space` table of
//! `notion.db`, queried read-only for `id, name` only and cached by id. A window is matched to a tab by
//! its title; when none matches, the last focused window's active tab stands in.
//!
//! Before that, the title is looked up among the page and database titles Notion caches in
//! `notion.db` (`block.properties` title, `collection.name`): when every live page with that title
//! is in one workspace, that is the answer, whichever window shows it. Only titles and space
//! names are read, never page content. `workspaces()` lists each workspace with its cached block
//! count, for suggesting projects at setup.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde::Deserialize;

pub const BUNDLE_ID: &str = "notion.id";

#[derive(Deserialize)]
struct Root {
    history: Option<History>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct History {
    app_restoration_state: Option<Restoration>,
}
#[derive(Deserialize)]
struct Restoration {
    #[serde(default)]
    windows: Vec<Win>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Win {
    #[serde(default)]
    focus_order: i64,
    #[serde(default)]
    active_tab_id_map: HashMap<String, String>,
    active_tab_section_id: Option<String>,
    #[serde(default)]
    tabs: Vec<Tab>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tab {
    tab_id: Option<String>,
    title: Option<String>,
    app_store_state: Option<Store>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Store {
    current_space_id: Option<String>,
}

/// What state.json says: the space of each active tab by title, and the last focused window's space.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Spaces {
    pub by_title: Vec<(String, String)>,
    pub last_focused: Option<String>,
}

pub fn parse_state(bytes: &[u8]) -> Spaces {
    let Ok(root) = serde_json::from_slice::<Root>(bytes) else { return Spaces::default() };
    let mut windows = root.history.and_then(|h| h.app_restoration_state).map(|r| r.windows).unwrap_or_default();
    windows.sort_by_key(|w| std::cmp::Reverse(w.focus_order));
    let mut out = Spaces::default();
    for w in &windows {
        let active = w.active_tab_section_id.as_ref().and_then(|s| w.active_tab_id_map.get(s));
        let space = |t: &Tab| t.app_store_state.as_ref().and_then(|s| s.current_space_id.clone());
        if let Some(t) = w.tabs.iter().find(|t| t.tab_id.as_ref() == active) {
            if out.last_focused.is_none() {
                out.last_focused = space(t);
            }
        }
        for t in &w.tabs {
            if let (Some(title), Some(id)) = (t.title.as_ref(), space(t)) {
                out.by_title.push((title.trim().to_string(), id));
            }
        }
    }
    out
}

impl Spaces {
    /// The space id for a window title (the title may carry the app suffix).
    pub fn for_title(&self, title: Option<&str>) -> Option<String> {
        if let Some(t) = title.map(|t| t.trim()).filter(|t| !t.is_empty()) {
            let t = t.strip_suffix(" | Notion").unwrap_or(t);
            if let Some((_, id)) = self.by_title.iter().find(|(name, _)| name == t) {
                return Some(id.clone());
            }
        }
        self.last_focused.clone()
    }
}

pub struct NotionState {
    state_path: PathBuf,
    db_path: PathBuf,
    modified: Option<SystemTime>,
    last_check: Option<Instant>,
    spaces: Spaces,
    names: HashMap<String, String>,
    /// notion.db's modification time when `titles` was filled, checked at most once a minute.
    db_modified: Option<SystemTime>,
    db_check: Option<Instant>,
    /// Normalized title to the space id its pages share (None: no page, or several spaces).
    titles: HashMap<String, Option<String>>,
}

impl NotionState {
    pub fn new(state_path: PathBuf, db_path: PathBuf) -> Self {
        NotionState { state_path, db_path, modified: None, last_check: None, spaces: Spaces::default(), names: HashMap::new(), db_modified: None, db_check: None, titles: HashMap::new() }
    }

    pub fn default_paths() -> (PathBuf, PathBuf) {
        let dir = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join("Library/Application Support/Notion");
        (dir.join("state.json"), dir.join("notion.db"))
    }

    /// Workspace name for the window in front, re-reading state.json only when it changes (checked at
    /// most every 2s) and the space table only when an unseen id appears.
    pub fn workspace(&mut self, title: Option<&str>) -> Option<String> {
        if self.last_check.map_or(true, |t| t.elapsed() >= Duration::from_secs(2)) {
            self.last_check = Some(Instant::now());
            let modified = std::fs::metadata(&self.state_path).and_then(|m| m.modified()).ok();
            if modified != self.modified {
                self.modified = modified;
                self.spaces = std::fs::read(&self.state_path).map(|b| parse_state(&b)).unwrap_or_default();
            }
        }
        let id = self.space_by_page_title(title).or_else(|| self.spaces.for_title(title))?;
        if !self.names.contains_key(&id) {
            self.names = read_space_names(&self.db_path);
        }
        self.names.get(&id).cloned()
    }
}

impl NotionState {
    /// The one space whose live pages or databases carry this exact title, if only one does.
    fn space_by_page_title(&mut self, title: Option<&str>) -> Option<String> {
        let title = normalize(title?);
        if title.is_empty() {
            return None;
        }
        if self.db_check.map_or(true, |t| t.elapsed() >= REFRESH) {
            self.db_check = Some(Instant::now());
            let modified = std::fs::metadata(&self.db_path).and_then(|m| m.modified()).ok();
            if modified != self.db_modified {
                self.db_modified = modified;
                self.titles.clear();
            }
        }
        if !self.titles.contains_key(&title) {
            let found = open(&self.db_path).and_then(|c| spaces_titled(&c, &title).ok()).and_then(|ids| (ids.len() == 1).then(|| ids.into_iter().next().unwrap()));
            if self.titles.len() >= TITLE_CACHE_CAP {
                self.titles.clear();
            }
            self.titles.insert(title.clone(), found);
        }
        self.titles.get(&title).cloned().flatten()
    }
}

/// How often notion.db's modification time is looked at.
const REFRESH: Duration = Duration::from_secs(60);
/// Titles remembered between refreshes.
const TITLE_CACHE_CAP: usize = 256;
/// Block types that are a page or a database, whose title a window can show.
const PAGE_TYPES: &str = "'page','collection_view_page','collection_view'";

/// Each workspace's name and how many live blocks Notion has cached for it, largest first.
pub fn workspaces() -> Vec<(String, usize)> {
    workspaces_in(&NotionState::default_paths().1)
}

fn workspaces_in(db: &Path) -> Vec<(String, usize)> {
    let Some(conn) = open(db) else { return Vec::new() };
    let spaces = read_space_names(db);
    let mut counts: HashMap<String, usize> = HashMap::new();
    for name in spaces.values() {
        counts.entry(name.clone()).or_default();
    }
    let rows = conn
        .prepare("SELECT space_id, count(*) FROM block WHERE alive = 1 GROUP BY space_id")
        .and_then(|mut s| s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?.collect::<Result<Vec<_>, _>>());
    for (id, n) in rows.unwrap_or_default() {
        if let Some(name) = spaces.get(&id) {
            *counts.entry(name.clone()).or_default() += n.max(0) as usize;
        }
    }
    let mut out: Vec<_> = counts.into_iter().collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    out
}

/// Read-only: Notion keeps the file open and writing, so never write and give up quickly if busy.
fn open(db: &Path) -> Option<rusqlite::Connection> {
    if !db.exists() {
        return None;
    }
    let uri = format!("file:{}?mode=ro", db.to_string_lossy().replace('?', "%3f").replace('#', "%23"));
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = rusqlite::Connection::open_with_flags(uri, flags).ok()?;
    conn.busy_timeout(Duration::from_millis(250)).ok()?;
    Some(conn)
}

/// Space ids of the live pages and databases whose title is exactly `title`.
fn spaces_titled(conn: &rusqlite::Connection, title: &str) -> rusqlite::Result<HashSet<String>> {
    let mut out = HashSet::new();
    let sql = format!("SELECT space_id, json_extract(properties, '$.title') FROM block WHERE alive = 1 AND type IN ({PAGE_TYPES}) AND properties IS NOT NULL");
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let (space, rich): (String, Option<String>) = (r.get(0)?, r.get(1)?);
        if rich.as_deref().and_then(rich_text).is_some_and(|t| normalize(&t) == title) {
            out.insert(space);
        }
    }
    let mut stmt = conn.prepare("SELECT space_id, name FROM collection WHERE alive = 1 AND name IS NOT NULL AND space_id IS NOT NULL")?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let (space, rich): (String, String) = (r.get(0)?, r.get(1)?);
        if rich_text(&rich).is_some_and(|t| normalize(&t) == title) {
            out.insert(space);
        }
    }
    Ok(out)
}

/// Notion rich text (`[["Hello ",[["b"]]],["world"]]`) as plain text.
fn rich_text(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    Some(v.as_array()?.iter().filter_map(|seg| seg.get(0)?.as_str()).collect())
}

/// The window title without Notion's suffix, trimmed.
fn normalize(title: &str) -> String {
    let t = title.trim();
    let t = [" - Notion", " | Notion", " \u{2013} Notion", " \u{2014} Notion"].iter().find_map(|s| t.strip_suffix(s)).unwrap_or(t);
    t.trim().to_string()
}

/// `id -> name` from the `space` table; nothing else in the database is read.
fn read_space_names(db: &std::path::Path) -> HashMap<String, String> {
    let uri = format!("file:{}?mode=ro", db.display());
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI;
    let Ok(conn) = rusqlite::Connection::open_with_flags(uri, flags) else { return HashMap::new() };
    let _ = conn.busy_timeout(Duration::from_millis(200));
    let Ok(mut stmt) = conn.prepare("SELECT id, name FROM space WHERE name IS NOT NULL AND name != ''") else { return HashMap::new() };
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)));
    rows.map(|rows| rows.flatten().collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATE: &str = r#"{"history":{"appRestorationState":{"windows":[
      {"focusOrder":1,"activeTabSectionId":"ungrouped","activeTabIdMap":{"ungrouped":"a2"},
       "tabs":[{"tabId":"a1","title":"Roadmap","appStoreState":{"currentSpaceId":"S-acme"}},
               {"tabId":"a2","title":"Website notes","appStoreState":{"currentSpaceId":"S-acme"}}]},
      {"focusOrder":3,"activeTabSectionId":"ungrouped","activeTabIdMap":{"ungrouped":"b1"},
       "tabs":[{"tabId":"b1","title":"Trip plan","appStoreState":{"currentSpaceId":"S-home"}}]}]}}}"#;

    #[test]
    fn window_title_picks_its_workspace_else_last_focused() {
        let s = parse_state(STATE.as_bytes());
        assert_eq!(s.for_title(Some("Website notes")).as_deref(), Some("S-acme"));
        assert_eq!(s.for_title(Some("Trip plan | Notion")).as_deref(), Some("S-home"));
        assert_eq!(s.for_title(Some("Something new")).as_deref(), Some("S-home"));
        assert_eq!(s.for_title(None).as_deref(), Some("S-home"));
    }

    #[test]
    fn junk_gives_nothing() {
        assert_eq!(parse_state(b"nope"), Spaces::default());
        assert_eq!(parse_state(b"{}").for_title(Some("x")), None);
    }

    #[test]
    fn space_names_come_from_the_space_table() {
        let dir = std::env::temp_dir().join(format!("myday-notion-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (st, db) = (dir.join("state.json"), dir.join("notion.db"));
        std::fs::write(&st, STATE).unwrap();
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch("CREATE TABLE space (id TEXT, name TEXT); INSERT INTO space VALUES ('S-acme','Acme Corp'),('S-home','Home Base');").unwrap();
        drop(c);
        let mut n = NotionState::new(st, db);
        assert_eq!(n.workspace(Some("Roadmap")).as_deref(), Some("Acme Corp"));
        assert_eq!(n.workspace(Some("Trip plan")).as_deref(), Some("Home Base"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_page_title_in_notion_db_decides_before_the_open_tabs() {
        let dir = std::env::temp_dir().join(format!("myday-notion-pages-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (st, db) = (dir.join("state.json"), dir.join("notion.db"));
        std::fs::write(&st, STATE).unwrap();
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch(
            r#"CREATE TABLE space (id TEXT, name TEXT);
            INSERT INTO space VALUES ('S-acme','Acme Corp'),('S-home','Home Base');
            CREATE TABLE block (id TEXT, space_id TEXT, type TEXT, properties TEXT, alive INTEGER);
            INSERT INTO block VALUES ('b1','S-acme','page','{"title":[["Q3 ",[["b"]]],["plan"]]}',1),
                ('b2','S-home','page','{"title":[["This week"]]}',1),('b3','S-acme','page','{"title":[["This week"]]}',1),
                ('b4','S-acme','page','{"title":[["Gone"]]}',0);
            CREATE TABLE collection (id TEXT, name TEXT, space_id TEXT, alive INTEGER);
            INSERT INTO collection VALUES ('c1','[["Roadmap DB"]]','S-acme',1);"#,
        )
        .unwrap();
        drop(c);
        let mut n = NotionState::new(st, db.clone());
        // Not open in any tab, but its page is in one workspace.
        assert_eq!(n.workspace(Some("Q3 plan | Notion")).as_deref(), Some("Acme Corp"));
        assert_eq!(n.workspace(Some("Roadmap DB")).as_deref(), Some("Acme Corp"));
        // In two workspaces, or only trashed: the open tabs decide (last focused here).
        assert_eq!(n.workspace(Some("This week")).as_deref(), Some("Home Base"));
        assert_eq!(n.workspace(Some("Gone")).as_deref(), Some("Home Base"));
        assert_eq!(workspaces_in(&db), vec![("Acme Corp".to_string(), 2), ("Home Base".to_string(), 1)]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore]
    fn notion_live() {
        let (s, d) = NotionState::default_paths();
        let mut n = NotionState::new(s, d);
        for t in ["Product Marketing Tasks", "AXSV - marketing model", "Website notes", "This week"] {
            println!("{t:?} -> {:?}", n.workspace(Some(t)));
        }
        println!("workspaces={:?}", workspaces());
    }
}
