//! Classification: which client each piece of time belongs to. Rules are applied when time is
//! shown, never stored on sessions, so editing a rule re-sorts all history at once.
//!
//! A rule names a client and any of: app, website, account, project folder, title. Every field it
//! sets must match. Rules are checked in order and the first match wins.

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS clients (
    id          INTEGER PRIMARY KEY,
    name        TEXT    NOT NULL UNIQUE COLLATE NOCASE,
    created_at  INTEGER NOT NULL,
    logo        TEXT,
    icon        TEXT,
    color       TEXT,
    -- personal | client
    kind        TEXT    NOT NULL DEFAULT 'personal'
);

CREATE TABLE IF NOT EXISTS rules (
    id          INTEGER PRIMARY KEY,
    position    REAL    NOT NULL,
    client_id   INTEGER NOT NULL REFERENCES clients(id) ON DELETE CASCADE,
    app         TEXT,
    domain      TEXT,
    account     TEXT,
    project     TEXT,
    title       TEXT,
    -- How the rule reads in Settings, e.g. "Slack workspace Glade Software".
    label       TEXT    NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS rules_position ON rules(position);

-- Time matching any of these is play, not work. Same conditions as client rules.
CREATE TABLE IF NOT EXISTS play_rules (
    id          INTEGER PRIMARY KEY,
    app         TEXT,
    domain      TEXT,
    account     TEXT,
    project     TEXT,
    title       TEXT,
    label       TEXT    NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL
);

-- Small app settings, e.g. default_client: the client for time no rule matches.
CREATE TABLE IF NOT EXISTS settings (
    key    TEXT PRIMARY KEY,
    value  TEXT NOT NULL
);
"#;

pub use myday_core::rules::{Conditions, Facts};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Rule {
    pub id: i64,
    pub client_id: i64,
    pub client: String,
    pub label: String,
    #[serde(flatten)]
    pub when: Conditions,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Client {
    pub id: i64,
    pub name: String,
    /// An image as a data URL (from Slack or chosen in Settings).
    pub logo: Option<String>,
    /// One or two characters (an emoji or letters) shown on `color` when there is no logo.
    pub icon: Option<String>,
    /// A CSS color, such as `#0a84ff`.
    pub color: Option<String>,
    /// personal | client
    pub kind: String,
}

/// The client for one session, by the first matching rule.
pub fn classify<'r>(rules: &'r [Rule], facts: &Facts) -> Option<&'r Rule> {
    rules.iter().find(|r| r.when.matches(facts))
}

pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Rule>> {
    let mut stmt = conn.prepare(
        "SELECT r.id, r.client_id, c.name, r.label, r.app, r.domain, r.account, r.project, r.title
         FROM rules r JOIN clients c ON c.id = r.client_id ORDER BY r.position, r.id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Rule {
            id: r.get(0)?,
            client_id: r.get(1)?,
            client: r.get(2)?,
            label: r.get(3)?,
            when: Conditions { app: r.get(4)?, domain: r.get(5)?, account: r.get(6)?, project: r.get(7)?, title: r.get(8)? },
        })
    })?;
    rows.collect()
}

pub fn clients(conn: &Connection) -> rusqlite::Result<Vec<Client>> {
    let mut stmt = conn.prepare("SELECT id, name, logo, icon, color, kind FROM clients ORDER BY name COLLATE NOCASE")?;
    let rows = stmt.query_map([], |r| Ok(Client { id: r.get(0)?, name: r.get(1)?, logo: r.get(2)?, icon: r.get(3)?, color: r.get(4)?, kind: r.get(5)? }))?;
    rows.collect()
}

/// Sets how a client looks; empty values clear.
pub fn set_look(conn: &Connection, id: i64, logo: Option<&str>, icon: Option<&str>, color: Option<&str>) -> rusqlite::Result<()> {
    let clean = |v: Option<&str>| v.map(str::trim).filter(|v| !v.is_empty()).map(String::from);
    conn.execute(
        "UPDATE clients SET logo = ?2, icon = ?3, color = ?4 WHERE id = ?1",
        params![id, clean(logo), clean(icon).map(|i| i.chars().take(2).collect::<String>()), clean(color)],
    )?;
    Ok(())
}

/// Gives each client without a logo the icon of the Slack workspace with the same name. Each
/// workspace icon is fetched once; a failed fetch is tried again next time. Nothing is fetched
/// while site icons are switched off (Settings › Privacy).
pub fn fill_slack_logos(conn: &Connection) -> rusqlite::Result<()> {
    if !crate::myday::icons_may_fetch(conn) {
        return Ok(());
    }
    let wanted: Vec<(i64, String)> = conn
        .prepare("SELECT id, name FROM clients WHERE logo IS NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    if wanted.is_empty() {
        return Ok(());
    }
    let icons = crate::capture::slack::workspace_icons(&crate::capture::slack::SlackState::default_path());
    for (id, name) in wanted {
        let Some((_, url)) = icons.iter().find(|(w, _)| w.eq_ignore_ascii_case(&name)) else { continue };
        if let Some(data) = fetch_image(url) {
            conn.execute("UPDATE clients SET logo = ?2 WHERE id = ?1 AND logo IS NULL", params![id, data])?;
        }
    }
    Ok(())
}

/// An image from Slack's avatar host as a data URL.
pub(crate) fn fetch_image(url: &str) -> Option<String> {
    use base64::Engine;
    if !url.starts_with("https://avatars.slack-edge.com/") {
        return None;
    }
    let out = std::process::Command::new("/usr/bin/curl").args(["-fsSL", "--proto", "=https", "--max-time", "8", "-A", crate::myday::ICON_USER_AGENT, "--", url]).output().ok()?;
    if !out.status.success() || out.stdout.is_empty() || out.stdout.len() > 512 * 1024 {
        return None;
    }
    let mime = if out.stdout.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if out.stdout.starts_with(&[0xFF, 0xD8]) {
        "image/jpeg"
    } else if out.stdout.starts_with(b"GIF") {
        "image/gif"
    } else {
        return None;
    };
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&out.stdout)))
}

/// Adds a rule at the top (so a new, more specific rule beats older general ones), creating the
/// client if it is new. Returns the rule id. Adding the same conditions for the same client again
/// keeps the existing rule and only moves it to the top (and takes a non-empty new label), so
/// double clicks, a phone replay or a repeated answer never leave twins.
pub fn add(conn: &Connection, client: &str, when: &Conditions, label: &str, now: i64) -> rusqlite::Result<i64> {
    let client = client.trim();
    if client.is_empty() || when.is_empty() {
        return Err(rusqlite::Error::InvalidParameterName("a rule needs a client and a condition".into()));
    }
    conn.execute("INSERT INTO clients (name, created_at) VALUES (?1, ?2) ON CONFLICT(name) DO NOTHING", params![client, now])?;
    let client_id: i64 = conn.query_row("SELECT id FROM clients WHERE name = ?1", params![client], |r| r.get(0))?;
    let top: f64 = conn.query_row("SELECT COALESCE(MIN(position), 1.0) FROM rules", [], |r| r.get(0))?;
    use rusqlite::OptionalExtension;
    let same: Option<(i64, f64)> = conn
        .query_row(
            "SELECT id, position FROM rules WHERE client_id = ?1 AND app IS ?2 AND domain IS ?3 AND account IS ?4 AND project IS ?5 AND title IS ?6 ORDER BY id LIMIT 1",
            params![client_id, when.app, when.domain, when.account, when.project, when.title],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((id, position)) = same {
        let others_above: i64 = conn.query_row("SELECT COUNT(*) FROM rules WHERE position < ?1 AND id <> ?2", params![position, id], |r| r.get(0))?;
        if others_above > 0 {
            conn.execute("UPDATE rules SET position = ?2 WHERE id = ?1", params![id, top - 1.0])?;
        }
        if !label.is_empty() {
            conn.execute("UPDATE rules SET label = ?2 WHERE id = ?1", params![id, label])?;
        }
        return Ok(id);
    }
    conn.execute(
        "INSERT INTO rules (position, client_id, app, domain, account, project, title, label, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![top - 1.0, client_id, when.app, when.domain, when.account, when.project, when.title, label, now],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Merges rules that are exact twins (same client and conditions) into the oldest one, which keeps
/// the best position of the group so nothing is classified differently, and does the same for play
/// rules. Sync entries that still name a dropped id are pointed at the survivor. Returns how many
/// rules were dropped.
pub fn merge_duplicates(conn: &Connection) -> rusqlite::Result<usize> {
    let mut dropped = 0;
    for (table, group, op) in [
        ("rules", "client_id, app, domain, account, project, title", "project_rule_remove"),
        ("play_rules", "app, domain, account, project, title", "play_remove"),
    ] {
        let pos = if table == "rules" { "MIN(position)" } else { "0" };
        let groups: Vec<(i64, f64, String)> = conn
            .prepare(&format!("SELECT MIN(id), {pos}, group_concat(id) FROM {table} GROUP BY {group} HAVING COUNT(*) > 1"))?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (keep, position, ids) in groups {
            for old in ids.split(',').filter_map(|i| i.parse::<i64>().ok()).filter(|i| *i != keep) {
                let has_changes: bool = conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'changes'", [], |r| r.get::<_, i64>(0))? > 0;
                if has_changes {
                    for path in ["$.id", "$.data.id"] {
                        conn.execute(
                            &format!("UPDATE changes SET data = json_set(data, '{path}', ?1) WHERE kind = 'op' AND json_valid(data) AND (json_extract(data, '$.op') = ?2) AND CAST(json_extract(data, '{path}') AS INTEGER) = ?3"),
                            params![keep, op, old],
                        )?;
                    }
                }
                conn.execute(&format!("DELETE FROM {table} WHERE id = ?1"), params![old])?;
                dropped += 1;
            }
            if table == "rules" {
                conn.execute("UPDATE rules SET position = ?2 WHERE id = ?1", params![keep, position])?;
            }
        }
    }
    Ok(dropped)
}

/// Removes a rule, and its client too once no rule names it (unless it is the default client).
/// Removes one rule. The project stays, even with no rules left: a project can be added without
/// any, and only Delete in Settings › Projects removes one.
pub fn remove(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM rules WHERE id = ?1", params![id])?;
    Ok(())
}

/// A condition that marks time as play.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PlayRule {
    pub id: i64,
    pub label: String,
    #[serde(flatten)]
    pub when: Conditions,
}

pub fn play_rules(conn: &Connection) -> rusqlite::Result<Vec<PlayRule>> {
    let mut stmt = conn.prepare("SELECT id, label, app, domain, account, project, title FROM play_rules ORDER BY label COLLATE NOCASE")?;
    let rows = stmt.query_map([], |r| {
        Ok(PlayRule {
            id: r.get(0)?,
            label: r.get(1)?,
            when: Conditions { app: r.get(2)?, domain: r.get(3)?, account: r.get(4)?, project: r.get(5)?, title: r.get(6)? },
        })
    })?;
    rows.collect()
}

pub fn add_play(conn: &Connection, when: &Conditions, label: &str, now: i64) -> rusqlite::Result<i64> {
    if when.is_empty() {
        return Err(rusqlite::Error::InvalidParameterName("a play rule needs a condition".into()));
    }
    use rusqlite::OptionalExtension;
    let same: Option<i64> = conn
        .query_row(
            "SELECT id FROM play_rules WHERE app IS ?1 AND domain IS ?2 AND account IS ?3 AND project IS ?4 AND title IS ?5 ORDER BY id LIMIT 1",
            params![when.app, when.domain, when.account, when.project, when.title],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = same {
        return Ok(id);
    }
    conn.execute(
        "INSERT INTO play_rules (app, domain, account, project, title, label, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![when.app, when.domain, when.account, when.project, when.title, label, now],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn remove_play(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM play_rules WHERE id = ?1", params![id])?;
    Ok(())
}

/// The play rules a new database starts with. Added once; removing them later sticks.
pub fn seed_play(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    use rusqlite::OptionalExtension;
    let seeded: Option<String> = conn.query_row("SELECT value FROM settings WHERE key = 'play_seeded'", [], |r| r.get(0)).optional()?;
    if seeded.is_some() {
        return Ok(());
    }
    for domain in ["youtube.com", "instagram.com"] {
        add_play(conn, &Conditions { domain: Some(domain.into()), ..Default::default() }, domain, now)?;
    }
    conn.execute("INSERT INTO settings (key, value) VALUES ('play_seeded', '1')", [])?;
    Ok(())
}

/// The client that takes time no rule matches, if one is set and still exists.
pub fn default_client(conn: &Connection) -> rusqlite::Result<Option<Client>> {
    use rusqlite::OptionalExtension;
    conn.query_row(
        "SELECT c.id, c.name FROM settings s JOIN clients c ON c.id = CAST(s.value AS INTEGER) WHERE s.key = 'default_client'",
        [],
        |r| Ok(Client { id: r.get(0)?, name: r.get(1)?, logo: None, icon: None, color: None, kind: "personal".into() }),
    )
    .optional()
}

/// Sets (or with `None` clears) the client for time no rule matches.
pub fn set_default_client(conn: &Connection, id: Option<i64>) -> rusqlite::Result<()> {
    match id {
        Some(id) => conn.execute(
            "INSERT INTO settings (key, value) VALUES ('default_client', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![id.to_string()],
        )?,
        None => conn.execute("DELETE FROM settings WHERE key = 'default_client'", [])?,
    };
    Ok(())
}

/// Moves a rule one place up (earlier, so it wins more) or down.
pub fn shift(conn: &mut Connection, id: i64, up: bool) -> rusqlite::Result<()> {
    let ids: Vec<i64> = conn.prepare("SELECT id FROM rules ORDER BY position, id")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let Some(i) = ids.iter().position(|&x| x == id) else { return Ok(()) };
    let j = if up { i.checked_sub(1) } else { (i + 1 < ids.len()).then_some(i + 1) };
    let Some(j) = j else { return Ok(()) };
    let mut order = ids;
    order.swap(i, j);
    let tx = conn.transaction()?;
    for (pos, rid) in order.iter().enumerate() {
        tx.execute("UPDATE rules SET position = ?1 WHERE id = ?2", params![pos as f64, rid])?;
    }
    tx.commit()
}

/// Moves one rule to `to` in the checked order (0 is checked first), as a drag in Settings drops it.
pub fn place(conn: &mut Connection, id: i64, to: usize) -> rusqlite::Result<()> {
    let mut order: Vec<i64> = conn.prepare("SELECT id FROM rules ORDER BY position, id")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let Some(i) = order.iter().position(|&x| x == id) else { return Ok(()) };
    let rid = order.remove(i);
    order.insert(to.min(order.len()), rid);
    let tx = conn.transaction()?;
    for (pos, rid) in order.iter().enumerate() {
        tx.execute("UPDATE rules SET position = ?1 WHERE id = ?2", params![pos as f64, rid])?;
    }
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.pragma_update(None, "foreign_keys", "ON").unwrap();
        c.execute_batch(SCHEMA).unwrap();
        c
    }

    fn when(f: impl FnOnce(&mut Conditions)) -> Conditions {
        let mut c = Conditions::default();
        f(&mut c);
        c
    }

    fn facts<'a>(app: &'a str, domain: Option<&'a str>, account: Option<&'a str>, project: Option<&'a str>, title: Option<&'a str>) -> Facts<'a> {
        Facts { app, domain, account, project, title }
    }

    #[test]
    fn conditions_match_as_documented() {
        let d = when(|c| c.domain = Some("google.com".into()));
        assert!(d.matches(&facts("x", Some("docs.google.com"), None, None, None)));
        assert!(d.matches(&facts("x", Some("google.com"), None, None, None)));
        assert!(!d.matches(&facts("x", Some("notgoogle.com"), None, None, None)));
        let p = when(|c| c.project = Some("/Users/me/code/Altavia/".into()));
        assert!(p.matches(&facts("x", None, None, Some("/Users/me/code/Altavia/platform"), None)));
        assert!(!p.matches(&facts("x", None, None, Some("/Users/me/code/AltaviaOther"), None)));
        let t = when(|c| {
            c.app = Some("slack".into());
            c.title = Some("BUILD".into());
        });
        assert!(t.matches(&facts("slack", None, None, None, Some("#build-pipeline"))));
        assert!(!t.matches(&facts("chrome", None, None, None, Some("#build-pipeline"))));
        assert!(!Conditions::default().matches(&facts("x", None, None, None, None)));
    }

    #[test]
    fn newest_rule_is_checked_first_and_wins() {
        let c = db();
        add(&c, "Personal", &when(|w| w.project = Some("/code/Personal".into())), "Folder Personal", 1).unwrap();
        add(&c, "Pinecrest", &when(|w| w.project = Some("/code/Personal/Pinecrest".into())), "Folder Pinecrest", 2).unwrap();
        let rules = list(&c).unwrap();
        let hit = |p: &str| classify(&rules, &facts("x", None, None, Some(p), None)).map(|r| r.client.clone());
        assert_eq!(hit("/code/Personal/Pinecrest/app"), Some("Pinecrest".into()));
        assert_eq!(hit("/code/Personal/Uptime"), Some("Personal".into()));
        assert_eq!(hit("/elsewhere"), None);
    }

    #[test]
    fn the_default_client_survives_losing_its_rules() {
        let c = db();
        let r = add(&c, "Personal", &when(|w| w.domain = Some("x.com".into())), "", 1).unwrap();
        let id = clients(&c).unwrap()[0].id;
        set_default_client(&c, Some(id)).unwrap();
        remove(&c, r).unwrap();
        assert_eq!(default_client(&c).unwrap().map(|d| d.name), Some("Personal".into()));
        set_default_client(&c, None).unwrap();
        assert_eq!(default_client(&c).unwrap(), None);
    }

    #[test]
    fn play_starts_with_youtube_and_instagram_once() {
        let c = db();
        seed_play(&c, 1).unwrap();
        let rules = play_rules(&c).unwrap();
        assert_eq!(rules.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(), vec!["instagram.com", "youtube.com"]);
        assert!(rules[1].when.matches(&facts("chrome", Some("m.youtube.com"), None, None, None)));
        remove_play(&c, rules[0].id).unwrap();
        seed_play(&c, 2).unwrap();
        assert_eq!(play_rules(&c).unwrap().len(), 1, "a removed seed stays removed");
    }

    #[test]
    fn clients_are_shared_and_kept_without_rules() {
        let mut c = db();
        let a = add(&c, "Altavia", &when(|w| w.account = Some("acct-work".into())), "Claude Altavia", 1).unwrap();
        let b = add(&c, "altavia", &when(|w| w.domain = Some("altavia.io".into())), "altavia.io", 2).unwrap();
        assert_eq!(clients(&c).unwrap().len(), 1, "names are case-insensitive");
        shift(&mut c, a, true).unwrap();
        assert_eq!(list(&c).unwrap()[0].id, a);
        remove(&c, a).unwrap();
        assert_eq!(clients(&c).unwrap().len(), 1);
        remove(&c, b).unwrap();
        assert_eq!(clients(&c).unwrap().len(), 1, "a project outlives its last rule");
        assert!(list(&c).unwrap().is_empty());
        assert!(add(&c, "X", &Conditions::default(), "", 3).is_err());
    }

    #[test]
    fn place_moves_a_rule_to_any_spot() {
        let mut c = db();
        let ids: Vec<i64> = ["a.com", "b.com", "c.com", "d.com"]
            .iter()
            .enumerate()
            .map(|(i, d)| add(&c, "P", &when(|w| w.domain = Some(d.to_string())), d, i as i64).unwrap())
            .collect();
        let order = |c: &Connection| list(c).unwrap().iter().map(|r| r.id).collect::<Vec<_>>();
        let start = order(&c);
        place(&mut c, start[0], 3).unwrap();
        assert_eq!(order(&c), vec![start[1], start[2], start[3], start[0]]);
        place(&mut c, start[0], 0).unwrap();
        assert_eq!(order(&c), start);
        place(&mut c, start[2], 99).unwrap();
        assert_eq!(order(&c)[3], start[2]);
        assert_eq!(ids.len(), 4);
    }

    #[test]
    fn adding_the_same_rule_again_keeps_one_and_moves_it_to_the_top() {
        let c = db();
        let w = when(|w| {
            w.app = Some("com.google.Chrome".into());
            w.domain = Some("glade.vercel.app".into());
        });
        let a = add(&c, "Glade", &w, "glade.vercel.app in Chrome", 1).unwrap();
        let other = add(&c, "Other", &when(|w| w.domain = Some("o.com".into())), "", 2).unwrap();
        let b = add(&c, "glade", &w, "glade.vercel.app in Chrome", 3).unwrap();
        assert_eq!(a, b, "same client (case-insensitive) and conditions: same rule");
        assert_eq!(list(&c).unwrap().len(), 2);
        assert_eq!(list(&c).unwrap()[0].id, a, "moved to the top");
        assert_ne!(a, other);
        // A different client with the same conditions is a real change of mind and is its own rule.
        let d = add(&c, "Else", &w, "", 4).unwrap();
        assert_ne!(d, a);
    }

    #[test]
    fn adding_the_same_play_rule_again_keeps_one() {
        let c = db();
        let w = when(|w| w.domain = Some("netflix.com".into()));
        let a = add_play(&c, &w, "netflix.com", 1).unwrap();
        assert_eq!(add_play(&c, &w, "netflix.com", 2).unwrap(), a);
        assert_eq!(play_rules(&c).unwrap().len(), 1);
    }

    #[test]
    fn merging_twins_keeps_the_oldest_id_and_the_best_position() {
        let c = db();
        c.execute_batch("CREATE TABLE changes (seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE, at INTEGER NOT NULL, kind TEXT NOT NULL, target TEXT, data TEXT NOT NULL, file_seq INTEGER);").unwrap();
        c.execute("INSERT INTO clients (id, name, created_at) VALUES (3, 'Glade', 0)", []).unwrap();
        for (id, pos) in [(36, -24.0), (37, -25.0), (38, -26.0)] {
            let d = if id == 37 { "other.com" } else { "glade.vercel.app" };
            c.execute("INSERT INTO rules (id, position, client_id, app, domain, label, created_at) VALUES (?1, ?2, 3, 'com.google.Chrome', ?3, '', ?1)", params![id, pos, d]).unwrap();
        }
        c.execute("INSERT INTO changes (id, at, kind, data) VALUES ('x', 1, 'op', '{\"op\":\"project_rule_remove\",\"id\":38}')", []).unwrap();
        c.execute("INSERT INTO changes (id, at, kind, data) VALUES ('y', 1, 'op', '{\"op\":\"project_rule_remove\",\"id\":37}')", []).unwrap();
        assert_eq!(merge_duplicates(&c).unwrap(), 1);
        let ids: Vec<(i64, f64)> = c.prepare("SELECT id, position FROM rules ORDER BY id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
        assert_eq!(ids, vec![(36, -26.0), (37, -25.0)]);
        let d: Vec<String> = c.prepare("SELECT data FROM changes ORDER BY seq").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert!(d[0].contains("36") && !d[0].contains("38"), "{}", d[0]);
        assert!(d[1].contains("37"));
        assert_eq!(merge_duplicates(&c).unwrap(), 0, "idempotent");
    }
}
