//! The local MCP server (spec section 7, Q34, Q36, Q72): outside assistants (Claude, Grok, any MCP
//! client) read your day and change rules the way you do. It runs as `myday --mcp` over stdio and
//! reads the same database as the app. Deleting time is not offered: that
//! needs a tap on the Mac.
//!
//! An assistant reads by default and changes nothing: the tools that add or remove a rule or
//! relabel time work only after the person switches them on in Settings › Claude. Even then a
//! relabel covers at most a day per call, and each change is kept with what it takes to undo it
//! (Settings › Claude, Recent questions), because an assistant can be steered by text it reads.
//!
//! Nothing here runs until the person connects an assistant (Settings › Claude, or their own
//! config). From then on, what the assistant asks for goes to it, and through it to its maker:
//! totals, projects, rules, and each block's name and top apps or sites. A block's name is built
//! from what was on screen ("Claude: <thread title>", "Watching <video topic>"), so it can carry
//! part of a window title; the app list carries app and site names only. Everything is scrubbed on
//! this Mac first (see `scrub_value`): emails, phone numbers, card numbers, secrets, file paths,
//! web page paths, the person's own name and other people's names (see `scrubber`) never leave
//! through MCP. Screenshots and screen text are never offered.

use std::io::{BufRead, Write};

use myday_core::anonymize::Scrubber;
use myday_core::rules::Conditions;
use serde_json::{json, Value};

use crate::myday;

/// Read tools: answer questions, change nothing.
fn read_only(title: &str) -> Value {
    json!({"title": title, "readOnlyHint": true, "openWorldHint": false})
}

/// Write tools: change rules or labels (each change can be undone in MyDay › Settings › Claude).
fn writes(title: &str, destructive: bool) -> Value {
    json!({"title": title, "readOnlyHint": false, "destructiveHint": destructive, "idempotentHint": false, "openWorldHint": false})
}

fn tools() -> Value {
    let day = |d: &str| json!({"type": "string", "description": d});
    json!([
        {"name": "get_day", "title": "Get a day", "annotations": read_only("Get a day"),
         "description": "Where each minute of a day went: totals per category (Work, Play, Sleep, Other, Untracked add up to the day; Move and People ride on top), time per project, and the day's sessions, breaks and distractions.",
         "inputSchema": {"type": "object", "properties": {"date": day("YYYY-MM-DD, local. Default today.")}}},
        {"name": "get_week", "title": "Get a week", "annotations": read_only("Get a week"),
         "description": "Totals per category and project for each day of the week (Monday to Sunday) containing the date.",
         "inputSchema": {"type": "object", "properties": {"date": day("YYYY-MM-DD, local. Default today.")}}},
        {"name": "get_range", "title": "Get totals for a stretch of days", "annotations": read_only("Get totals for a stretch of days"),
         "description": "Totals per category and project over any stretch of days (a month, the last 30 days), with the average per day. At most 62 days per call. Set by_day for each day's totals too.",
         "inputSchema": {"type": "object", "required": ["start"], "properties": {
            "start": day("First day, YYYY-MM-DD, local."),
            "end": day("Last day, included, YYYY-MM-DD, local. Default today."),
            "by_day": {"type": "boolean", "description": "Also list each day's totals. Default false."}}}},
        {"name": "list_projects", "title": "List projects", "annotations": read_only("List projects"),
         "description": "Every project (personal or client) with its time over the last days, how many days it was worked on, and the last day it was.",
         "inputSchema": {"type": "object", "properties": {"days": {"type": "integer", "description": "How many days back, today included. Default 30, at most 62."}}}},
        {"name": "find_time", "title": "Find time spent in an app or site", "annotations": read_only("Find time spent in an app or site"),
         "description": "How much time went to apps or sites whose name, bundle id or domain contains the query (\"youtube\", \"figma\"), per day, with the first and last time seen. Matches app and site names only, never window titles. Overlapping time on several devices counts once. At most 92 days.",
         "inputSchema": {"type": "object", "required": ["query"], "properties": {
            "query": {"type": "string", "description": "Part of an app name, bundle id or domain"},
            "start": day("First day, YYYY-MM-DD, local. Default 29 days before end."),
            "end": day("Last day, included, YYYY-MM-DD, local. Default today.")}}},
        {"name": "list_unsure", "title": "List unsure time", "annotations": read_only("List unsure time"),
         "description": "Time MyDay is unsure how to label on a date, with the likeliest answers.",
         "inputSchema": {"type": "object", "properties": {"date": day("YYYY-MM-DD, local. Default today.")}}},
        {"name": "list_rules", "title": "List labeling rules", "annotations": read_only("List labeling rules"),
         "description": "Every labeling rule, in the order they are checked.",
         "inputSchema": {"type": "object", "properties": {}}},
        {"name": "get_categories", "title": "List categories", "annotations": read_only("List categories"),
         "description": "Categories and whether each is exclusive or an overlay.",
         "inputSchema": {"type": "object", "properties": {}}},
        {"name": "add_rule", "title": "Add a labeling rule", "annotations": writes("Add a labeling rule", false),
         "description": "Adds a rule: windows matching every given condition get the category (and project, for work). Checked before older rules. Needs \"Let Claude change rules and fix time\" on in MyDay › Settings › Claude.",
         "inputSchema": {"type": "object", "required": ["category"], "properties": {
            "category": {"type": "string", "description": "work, play, other, or a user category id"},
            "project": {"type": "string", "description": "For work: the project name"},
            "app": {"type": "string", "description": "Bundle id, exact"},
            "domain": {"type": "string", "description": "A site and its subdomains"},
            "title": {"type": "string", "description": "Case-insensitive part of the window title"},
            "folder": {"type": "string", "description": "A work folder path"},
            "account": {"type": "string", "description": "An account or profile name (Chrome profile, Slack workspace)"}}}},
        {"name": "remove_rule", "title": "Remove a labeling rule", "annotations": writes("Remove a labeling rule", true),
         "description": "Removes a rule made by add_rule or by a fix (ids starting with c:). Needs \"Let Claude change rules and fix time\" on in MyDay › Settings › Claude.",
         "inputSchema": {"type": "object", "required": ["id"], "properties": {"id": {"type": "string", "description": "The rule's id from list_rules"}}}},
        {"name": "relabel", "title": "Fix the label of a stretch of time", "annotations": writes("Fix the label of a stretch of time", true),
         "description": "Sets the category (and project) of a span of time, as if you fixed the block in the app. At most 24 hours per call. Needs \"Let Claude change rules and fix time\" on in MyDay › Settings › Claude.",
         "inputSchema": {"type": "object", "required": ["start", "end", "category"], "properties": {
            "start": {"type": "integer", "description": "Unix ms"}, "end": {"type": "integer", "description": "Unix ms"},
            "category": {"type": "string"}, "project": {"type": "string"}}}}
    ])
}

fn mins(ms: i64) -> String {
    let m = ms / 60_000;
    format!("{}h {:02}m", m / 60, m % 60)
}

/// A day for an assistant. Private browser time arrives as time only (the windows are already
/// stripped of title, address and domain by `myday::windows`).
fn get_day(conn: &rusqlite::Connection, date: &str, now: i64) -> Result<Value, String> {
    let v = myday::build_day(conn, date, now)?;
    Ok(json!({
        "date": v.date,
        "totals": v.day.totals.iter().map(|t| json!({"category": t.key, "time": mins(t.ms), "minutes": t.ms / 60_000, "overlay": t.overlay})).collect::<Vec<_>>(),
        "projects": v.day.projects.iter().map(|p| json!({"project": p.name, "time": mins(p.ms)})).collect::<Vec<_>>(),
        "cards": v.day.cards.iter().map(|c| json!({
            "kind": c.kind, "name": c.name, "category": c.category, "project": c.project, "part": c.part,
            "start": c.start, "end": c.end, "minutes": (c.end - c.start) / 60_000,
            "top": c.top.iter().take(3).map(|t| json!({"app": top_name(t), "minutes": t.ms / 60_000})).collect::<Vec<_>>(),
            "distractions": c.detours.iter().map(|d| json!({"label": first_part(&d.label), "category": d.category, "minutes": (d.end - d.start) / 60_000})).collect::<Vec<_>>()
        })).collect::<Vec<_>>(),
        "unsure_blocks": v.unsure_blocks,
        "settling": v.day.settling
    }))
}

/// The most days `get_range` and `list_projects` build in one call (each day is built like the app's
/// own day view).
const RANGE_MAX_DAYS: i64 = 62;

/// The most days `find_time` reads in one call (raw windows only, so it can reach further).
const FIND_MAX_DAYS: i64 = 92;

/// Each date from `start` to `end`, both included, refusing a stretch longer than `max` days.
fn dates_between(start: &str, end: &str, max: i64) -> Result<Vec<String>, String> {
    let p = |d: &str| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| format!("{d} is not a YYYY-MM-DD date"));
    let (a, b) = (p(start)?, p(end)?);
    if b < a {
        return Err("end is before start".into());
    }
    let n = (b - a).num_days() + 1;
    if n > max {
        return Err(format!("that is {n} days; ask for at most {max} days per call"));
    }
    Ok((0..n).map(|i| (a + chrono::Duration::days(i)).format("%Y-%m-%d").to_string()).collect())
}

/// One day's totals and project times in minutes, or None for a day that has not started.
struct DayTotals {
    date: String,
    totals: Vec<(String, i64, bool)>,
    projects: Vec<(String, i64)>,
}

fn day_totals(conn: &rusqlite::Connection, dates: &[String], now: i64) -> Result<Vec<DayTotals>, String> {
    let mut out = Vec::new();
    for d in dates {
        if myday::day_bounds(d)?.0 > now {
            continue;
        }
        let v = myday::build_day(conn, d, now)?;
        out.push(DayTotals {
            date: d.clone(),
            totals: v.day.totals.iter().map(|t| (t.key.clone(), t.ms, t.overlay)).collect(),
            projects: v.day.projects.iter().map(|p| (p.name.clone(), p.ms)).collect(),
        });
    }
    Ok(out)
}

/// Totals for a stretch of days: per category and project, with the average per day.
fn get_range(conn: &rusqlite::Connection, start: &str, end: &str, by_day: bool, now: i64) -> Result<Value, String> {
    let days = day_totals(conn, &dates_between(start, end, RANGE_MAX_DAYS)?, now)?;
    let n = days.len().max(1) as i64;
    let mut cats: Vec<(String, i64, bool)> = Vec::new();
    let mut projects: Vec<(String, i64)> = Vec::new();
    for d in &days {
        for (k, ms, overlay) in &d.totals {
            match cats.iter_mut().find(|c| &c.0 == k) {
                Some(c) => c.1 += ms,
                None => cats.push((k.clone(), *ms, *overlay)),
            }
        }
        for (name, ms) in &d.projects {
            match projects.iter_mut().find(|p| &p.0 == name) {
                Some(p) => p.1 += ms,
                None => projects.push((name.clone(), *ms)),
            }
        }
    }
    projects.sort_by(|a, b| b.1.cmp(&a.1));
    let mut v = json!({
        "start": start, "end": end, "days": days.len(),
        "totals": cats.iter().map(|(k, ms, overlay)| json!({"category": k, "time": mins(*ms), "minutes": ms / 60_000, "per_day": mins(ms / n), "overlay": overlay})).collect::<Vec<_>>(),
        "projects": projects.iter().map(|(name, ms)| json!({"project": name, "time": mins(*ms), "minutes": ms / 60_000, "per_day": mins(ms / n)})).collect::<Vec<_>>()
    });
    if by_day {
        v["by_day"] = json!(days.iter().map(|d| json!({
            "date": d.date,
            "totals": d.totals.iter().map(|(k, ms, _)| json!({"category": k, "minutes": ms / 60_000})).collect::<Vec<_>>(),
            "projects": d.projects.iter().map(|(name, ms)| json!({"project": name, "minutes": ms / 60_000})).collect::<Vec<_>>()
        })).collect::<Vec<_>>());
    }
    Ok(v)
}

/// Every project with its time over the last `days` days, days worked on, and the last such day.
fn list_projects(conn: &rusqlite::Connection, days: i64, now: i64) -> Result<Value, String> {
    let days = days.clamp(1, RANGE_MAX_DAYS);
    let today = myday::date_of(now);
    let built = day_totals(conn, &dates_between(&myday::shift_date(&today, 1 - days), &today, RANGE_MAX_DAYS)?, now)?;
    let infos = myday::project_infos(conn);
    let mut rows: Vec<(String, String, bool, i64, usize, Option<String>)> = infos.iter().map(|p| (p.name.clone(), p.kind.clone(), p.archived, 0, 0, None)).collect();
    for d in &built {
        for (name, ms) in d.projects.iter().filter(|p| p.1 > 0) {
            let i = match rows.iter().position(|r| r.0.eq_ignore_ascii_case(name)) {
                Some(i) => i,
                None => {
                    rows.push((name.clone(), "personal".into(), false, 0, 0, None));
                    rows.len() - 1
                }
            };
            rows[i].3 += ms;
            rows[i].4 += 1;
            rows[i].5 = Some(d.date.clone());
        }
    }
    rows.sort_by(|a, b| b.3.cmp(&a.3).then(a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    Ok(json!({
        "days": days,
        "projects": rows.iter().map(|(name, kind, archived, ms, worked, last)| json!({"project": name, "kind": kind, "archived": archived, "time": mins(*ms), "minutes": ms / 60_000, "days_worked": worked, "last_worked": last})).collect::<Vec<_>>()
    }))
}

/// Time in apps or sites matching `query` (name, bundle id or domain; never the window title),
/// per day, with the overlap between devices counted once.
fn find_time(conn: &rusqlite::Connection, query: &str, start: &str, end: &str) -> Result<Value, String> {
    let q = query.trim().to_lowercase();
    if q.chars().count() < 2 {
        return Err("query needs at least 2 characters".into());
    }
    let dates = dates_between(start, end, FIND_MAX_DAYS)?;
    let (from, _) = myday::day_bounds(&dates[0])?;
    let (_, to) = myday::day_bounds(dates.last().unwrap())?;
    let windows = myday::windows(conn, from, to).map_err(|e| e.to_string())?;
    let hit = |w: &myday_core::model::Window| {
        !w.private && (w.app_name.to_lowercase().contains(&q) || w.bundle_id.to_lowercase().contains(&q) || w.domain.as_deref().is_some_and(|d| d.to_lowercase().contains(&q)))
    };
    let mut spans: Vec<(i64, i64)> = Vec::new();
    let mut names: Vec<(String, i64)> = Vec::new();
    for w in windows.iter().filter(|w| hit(w)) {
        let (a, b) = (w.start.max(from), w.end.min(to));
        if b <= a {
            continue;
        }
        spans.push((a, b));
        let name = w.domain.clone().filter(|d| !d.is_empty() && d.to_lowercase().contains(&q)).unwrap_or_else(|| w.app_name.clone());
        match names.iter_mut().find(|n| n.0 == name) {
            Some(n) => n.1 += b - a,
            None => names.push((name, b - a)),
        }
    }
    // One timeline: overlapping spans (the same video on the phone and the Mac) count once.
    spans.sort();
    let mut merged: Vec<(i64, i64)> = Vec::new();
    for (a, b) in spans {
        match merged.last_mut() {
            Some(m) if a <= m.1 => m.1 = m.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    let mut per_day: Vec<Value> = Vec::new();
    for d in &dates {
        let (ds, de) = myday::day_bounds(d)?;
        let ms: i64 = merged.iter().map(|(a, b)| (b.min(&de) - a.max(&ds)).max(0)).sum();
        if ms >= 60_000 {
            per_day.push(json!({"date": d, "time": mins(ms), "minutes": ms / 60_000}));
        }
    }
    names.sort_by(|a, b| b.1.cmp(&a.1));
    let total: i64 = merged.iter().map(|(a, b)| b - a).sum();
    Ok(json!({
        "query": query, "start": start, "end": end,
        "time": mins(total), "minutes": total / 60_000,
        "matches": names.iter().take(10).map(|(n, ms)| json!({"name": n, "time": mins(*ms), "minutes": ms / 60_000})).collect::<Vec<_>>(),
        "first_seen": merged.first().map(|m| m.0), "last_seen": merged.last().map(|m| m.1),
        "per_day": per_day
    }))
}

/// The site for web time, else the app: never the window title a top entry may be labeled with.
fn top_name(t: &myday_core::merge::Top) -> String {
    t.domain.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| t.app.clone())
}

/// "Google Chrome · Some tab title" becomes "Google Chrome": the app or site, never the title.
fn first_part(label: &str) -> String {
    label.split(" · ").next().unwrap_or(label).trim().to_string()
}

/// The scrubber for MCP answers: the generic rules, the Mac user's own name ("[you]", which shows
/// up in profile names and titles), and other people: whoever the person chatted with in the last
/// 90 days (the names chat windows carry), and anything that reads as a first name with its
/// surname (`Scrubber::people`). All become "[person]", in block names, rules and every other
/// string an assistant is sent.
fn scrubber() -> Scrubber {
    let mut s = Scrubber { people: true, ..Default::default() };
    if let Ok(conn) = crate::store::open(&crate::store::default_path()) {
        for name in chat_names(&conn, crate::capture::now_ms()) {
            s.map.insert(name, "[person]".into());
        }
    }
    let full = std::process::Command::new("id").arg("-F").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    if !full.is_empty() {
        s.map.insert(full.clone(), "[you]".into());
        for w in full.split_whitespace().filter(|w| w.chars().count() >= 3) {
            s.map.insert(w.to_string(), "[you]".into());
        }
    }
    s
}

/// Who the person chatted with lately: the name part of each chat window's title in a messaging
/// app (WhatsApp, Messenger, Slack DMs and the like) over the last 90 days, without the app's own
/// words around it. "(2) Sam Lee | Messenger" gives "Sam Lee".
fn chat_names(conn: &rusqlite::Connection, now: i64) -> Vec<String> {
    let catalog = myday_core::catalog::Catalog::shipped();
    let Ok(windows) = myday::windows(conn, now - 90 * 24 * 3_600_000, now) else { return Vec::new() };
    // A project's own name (a Slack workspace named like the client) is the person's own label,
    // not someone's name: it stays readable.
    let projects: std::collections::HashSet<String> = myday::project_infos(conn).into_iter().map(|p| p.name.to_lowercase()).collect();
    let mut out: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for w in windows.iter().filter(|w| catalog.people(w) && catalog.call(w).is_none()) {
        let Some(title) = w.title.as_deref() else { continue };
        let app = w.app_name.to_lowercase();
        let mut t = myday_core::model::clean_title(title).replace('\u{a0}', " ");
        for sep in [" - ", " · ", " — ", " – "] {
            t = t.replace(sep, " | ");
        }
        for part in t.split(" | ") {
            let p = part.trim();
            let lower = p.to_lowercase();
            const APP_WORDS: &[&str] = &["messenger", "whatsapp", "slack", "discord", "telegram", "signal", "messages", "facebook", "instagram", "linkedin", "teams", "microsoft teams", "google chat", "chat", "direct", "inbox", "skype", "wechat", "line", "viber", "imessage", "threads"];
            if p.chars().count() < 2 || p.chars().count() > 40 || p.split_whitespace().count() > 4 || lower == app || APP_WORDS.iter().any(|a| lower == *a || lower.starts_with(&format!("{a} ")) && lower.len() < a.len() + 3) || !p.chars().any(char::is_uppercase) {
                continue;
            }
            if projects.contains(&lower) {
                continue;
            }
            out.insert(p.to_string());
        }
    }
    out.into_iter().collect()
}

/// Scrubs every string in a tool's answer before it goes to the assistant.
fn scrub_value(s: &Scrubber, v: Value) -> Value {
    match v {
        Value::String(t) => Value::String(s.scrub(&t)),
        Value::Array(a) => Value::Array(a.into_iter().map(|x| scrub_value(s, x)).collect()),
        // Ids are MyDay's own handles (rules, windows, blocks), never personal text: scrubbing one
        // breaks the id the assistant hands back to remove_rule or relabel (GH #24).
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, x)| if k == "id" || k.ends_with("_id") || k == "ids" { (k, x) } else { (k, scrub_value(s, x)) }).collect()),
        x => x,
    }
}

/// Tools that change what MyDay knows. Off until Settings › Claude turns them on ("mcp_write" = "on").
const WRITE_TOOLS: &[&str] = &["add_rule", "remove_rule", "relabel"];

/// The longest span one `relabel` call may cover.
const RELABEL_MAX_MS: i64 = 24 * 3_600_000;

/// How many calls Settings › Claude lists as recent questions.
const LOG_LEN: usize = 20;

/// A one-line, scrubbed note of a call for Settings › Claude: the tool and its date or target,
/// never the answer.
fn log_line(name: &str, args: &Value, ok: bool) -> Value {
    let s = |k: &str| args.get(k).and_then(|v| v.as_str()).filter(|v| !v.is_empty()).map(String::from);
    let what = match name {
        "add_rule" => {
            let cond = s("domain").or_else(|| s("app")).or_else(|| s("title")).or_else(|| s("folder")).or_else(|| s("account")).unwrap_or_default();
            let to = s("project").or_else(|| s("category")).unwrap_or_default();
            format!("{cond} → {to}")
        }
        "remove_rule" => s("id").unwrap_or_default(),
        "relabel" => s("project").or_else(|| s("category")).unwrap_or_default(),
        "find_time" => s("query").unwrap_or_default(),
        "get_range" => format!("{} – {}", s("start").unwrap_or_default(), s("end").unwrap_or_default()),
        "list_projects" => args.get("days").and_then(|d| d.as_i64()).map(|d| format!("{d} days")).unwrap_or_default(),
        _ => s("date").unwrap_or_default(),
    };
    json!({"at": crate::capture::now_ms(), "tool": name, "what": scrubber().scrub(&what), "ok": ok})
}

/// Keeps the last few calls in the "mcp_log" setting (newest first).
fn remember_call(conn: &rusqlite::Connection, line: Value) {
    let mut log: Vec<Value> = myday::setting(conn, "mcp_log").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    log.insert(0, line);
    log.truncate(LOG_LEN);
    let _ = myday::set_setting(conn, "mcp_log", &Value::Array(log).to_string());
}

fn call(name: &str, args: &Value) -> Result<Value, String> {
    let conn = crate::store::open(&crate::store::default_path()).map_err(|e| e.to_string())?;
    call_on(&conn, name, args)
}

/// One tool call on a database: the read-only gate, the call, and its line in the log (with what
/// undoes it, for a change).
fn call_on(conn: &rusqlite::Connection, name: &str, args: &Value) -> Result<Value, String> {
    let writes = WRITE_TOOLS.contains(&name);
    if writes && myday::setting(conn, "mcp_write").as_deref() != Some("on") {
        remember_call(conn, log_line(name, args, false));
        return Err("MyDay lets Claude read only. To allow this, turn on \"Let Claude change rules and fix time\" in MyDay › Settings › Claude.".to_string());
    }
    // What a removed rule was, read before it goes.
    let before = if name == "remove_rule" { args.get("id").and_then(|v| v.as_str()).and_then(|id| id.strip_prefix("c:")).and_then(|raw| rule_row(conn, raw)) } else { None };
    let r = call_inner(conn, name, args);
    let mut line = log_line(name, args, r.is_ok());
    if let (true, Ok(result)) = (writes, &r) {
        if let Some(undo) = undo_for(conn, name, args, before, result) {
            line["undo"] = undo;
        }
    }
    remember_call(conn, line);
    r
}

/// A category rule exactly as stored, so a removed one can be put back where it was.
fn rule_row(conn: &rusqlite::Connection, id: &str) -> Option<Value> {
    conn.query_row(
        "SELECT id, position, category, project, app, domain, account, folder, title, label, created_at FROM category_rules WHERE id = ?1",
        [id],
        |r| {
            let t = |i: usize| r.get::<_, Option<String>>(i);
            Ok(json!({"id": r.get::<_, String>(0)?, "position": r.get::<_, f64>(1)?, "category": r.get::<_, String>(2)?, "project": t(3)?, "app": t(4)?, "domain": t(5)?, "account": t(6)?, "folder": t(7)?, "title": t(8)?, "label": r.get::<_, String>(9)?, "created_at": r.get::<_, i64>(10)?}))
        },
    )
    .ok()
}

/// What takes a change back: the rule that was added, the rule that was removed, or the relabel
/// that was written (found by its span and the moment it was made).
fn undo_for(conn: &rusqlite::Connection, name: &str, args: &Value, before: Option<Value>, result: &Value) -> Option<Value> {
    match name {
        "add_rule" => result.get("id").and_then(|v| v.as_str()).and_then(|id| id.strip_prefix("c:")).map(|raw| json!({"kind": "rule_added", "id": raw})),
        "remove_rule" => before.map(|row| json!({"kind": "rule_removed", "row": row})),
        "relabel" => {
            let (start, end) = (args["start"].as_i64()?, args["end"].as_i64()?);
            let at: i64 = conn.query_row("SELECT created_at FROM overrides WHERE started_at = ?1 AND ended_at = ?2 AND kind = 'relabel' ORDER BY created_at DESC LIMIT 1", [start, end], |r| r.get(0)).ok()?;
            Some(json!({"kind": "relabel", "start": start, "end": end, "at": at}))
        }
        _ => None,
    }
}

/// Takes back one change an assistant made: the log line made at `at` (Settings › Claude, Recent
/// questions). A removed rule goes back where it was, an added rule is removed, a relabel and what
/// the classifier learned from it are deleted. Returns what was undone, in words.
pub fn undo(conn: &rusqlite::Connection, at: i64) -> Result<String, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let mut log: Vec<Value> = myday::setting(conn, "mcp_log").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let line = log.iter_mut().find(|l| l["at"].as_i64() == Some(at) && l.get("undo").is_some()).ok_or("That change is no longer in the list")?;
    if line["undone"].as_bool() == Some(true) {
        return Err("That change was already undone".into());
    }
    let u = line["undo"].clone();
    let done = match u["kind"].as_str().unwrap_or("") {
        "rule_added" => {
            myday::remove_category_rule(conn, u["id"].as_str().unwrap_or("")).map_err(e)?;
            "The rule Claude added is removed."
        }
        "rule_removed" => {
            let r = &u["row"];
            let t = |k: &str| r[k].as_str().map(String::from);
            conn.execute(
                "INSERT OR IGNORE INTO category_rules (id, position, category, project, app, domain, account, folder, title, label, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                rusqlite::params![t("id"), r["position"].as_f64(), t("category"), t("project"), t("app"), t("domain"), t("account"), t("folder"), t("title"), t("label").unwrap_or_default(), r["created_at"].as_i64()],
            )
            .map_err(e)?;
            "The rule Claude removed is back."
        }
        "relabel" => {
            let (start, end, made) = (u["start"].as_i64().unwrap_or(0), u["end"].as_i64().unwrap_or(0), u["at"].as_i64().unwrap_or(0));
            conn.execute("DELETE FROM overrides WHERE started_at = ?1 AND ended_at = ?2 AND kind = 'relabel' AND created_at = ?3", [start, end, made]).map_err(e)?;
            // What the classifier learned from that relabel was written in the same moment.
            conn.execute("DELETE FROM fixes WHERE created_at = ?1", [made]).map_err(e)?;
            "The relabel is undone."
        }
        _ => return Err("That change cannot be undone here".into()),
    };
    line["undone"] = json!(true);
    myday::set_setting(conn, "mcp_log", &Value::Array(log).to_string()).map_err(e)?;
    Ok(done.to_string())
}

fn call_inner(conn: &rusqlite::Connection, name: &str, args: &Value) -> Result<Value, String> {
    let conn = conn;
    let now = crate::capture::now_ms();
    let date = args.get("date").and_then(|d| d.as_str()).map(String::from).unwrap_or_else(myday::today);
    let s = |k: &str| args.get(k).and_then(|v| v.as_str()).filter(|v| !v.is_empty()).map(String::from);
    match name {
        "get_day" => get_day(&conn, &date, now),
        "get_range" => {
            let start = s("start").ok_or("start is required")?;
            get_range(conn, &start, &s("end").unwrap_or_else(myday::today), args.get("by_day").and_then(|b| b.as_bool()).unwrap_or(false), now)
        }
        "list_projects" => list_projects(conn, args.get("days").and_then(|d| d.as_i64()).unwrap_or(30), now),
        "find_time" => {
            let query = s("query").ok_or("query is required")?;
            let end = s("end").unwrap_or_else(myday::today);
            find_time(conn, &query, &s("start").unwrap_or_else(|| myday::shift_date(&end, -29)), &end)
        }
        "get_week" => {
            let w = myday::build_week(&conn, &date, now)?;
            Ok(json!(w.iter().map(|d| json!({
                "date": d.date,
                "totals": d.totals.iter().map(|t| json!({"category": t.key, "minutes": t.ms / 60_000})).collect::<Vec<_>>(),
                "projects": d.projects.iter().map(|p| json!({"project": p.name, "minutes": p.ms / 60_000})).collect::<Vec<_>>()
            })).collect::<Vec<_>>()))
        }
        "list_unsure" => {
            let (start, end) = myday::day_bounds(&date)?;
            let e = myday::engine(&conn).map_err(|e| e.to_string())?;
            let w = myday::windows(&conn, start, end).map_err(|e| e.to_string())?;
            let ls = myday::label_windows(&conn, &e, w, start, end).map_err(|e| e.to_string())?;
            let q = myday_core::quick_check::questions(&ls, &e, &[], 30, 1.0);
            Ok(json!(q.iter().map(|q| json!({"label": q.domain.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| q.app.clone()), "minutes": q.minutes.round(), "start": q.start, "end": q.end, "current": q.current, "options": q.options, "why": q.why})).collect::<Vec<_>>()))
        }
        "list_rules" => {
            let r = myday::rule_set(&conn).map_err(|e| e.to_string())?;
            Ok(json!({"rules": r.rules, "default_project": r.default_project}))
        }
        "add_rule" => {
            let category = s("category").ok_or("category is required")?;
            let when = Conditions { app: s("app"), domain: s("domain"), account: s("account"), project: s("folder"), title: s("title") };
            let id = myday::add_category_rule(&conn, &when, &category, s("project").as_deref(), "").map_err(|e| e.to_string())?;
            crate::sync::record(&conn, "rule", Some(&id), &json!({"when": when, "category": category, "project": s("project")}));
            Ok(json!({"id": format!("c:{id}")}))
        }
        "remove_rule" => {
            let id = s("id").ok_or("id is required")?;
            let raw = id.strip_prefix("c:").ok_or("only rules with ids starting with c: can be removed here")?;
            myday::remove_category_rule(&conn, raw).map_err(|e| e.to_string())?;
            Ok(json!({"removed": id}))
        }
        "relabel" => {
            let (start, end) = (args["start"].as_i64().ok_or("start")?, args["end"].as_i64().ok_or("end")?);
            if end <= start {
                return Err("end must be after start".into());
            }
            if end - start > RELABEL_MAX_MS {
                return Err("relabel covers at most 24 hours per call: relabel one day at a time".into());
            }
            let category = s("category").ok_or("category is required")?;
            myday::fix_block(&conn, start, end, &[], &category, s("project").as_deref(), false, true)?;
            Ok(json!({"ok": true}))
        }
        "get_categories" => Ok(json!(myday::categories(&conn))),
        _ => Err(format!("unknown tool {name}")),
    }
}

fn handle(msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": msg["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "myday", "version": env!("CARGO_PKG_VERSION")},
            "instructions": "MyDay knows where each minute of the user's day went on their Mac and phone, and keeps it on their Mac. Read one day with get_day, a week with get_week, any stretch of days with get_range, projects with list_projects, and time in one app or site with find_time. Fix labels with add_rule or relabel (only when the user allowed it in MyDay). Answers name apps, sites, projects and categories, never screen contents. Times are Unix ms; dates are local YYYY-MM-DD."
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools()})),
        "tools/call" => {
            let name = msg["params"]["name"].as_str().unwrap_or("");
            let args = msg["params"].get("arguments").cloned().unwrap_or(json!({}));
            Ok(match call(name, &args).map(|v| scrub_value(&scrubber(), v)) {
                Ok(v) => json!({"content": [{"type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default()}]}),
                Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
            })
        }
        _ if id.is_none() => return None,
        _ => Err(json!({"code": -32601, "message": format!("no method {method}")})),
    };
    let id = id?;
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": e}),
    })
}

/// Serves MCP over stdin/stdout until stdin closes.
pub fn serve_stdio() {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => handle(&msg),
            Err(_) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "parse error"}})),
        };
        if let Some(r) = reply {
            let _ = writeln!(out, "{r}");
            let _ = out.flush();
        }
    }
}

/// Whether Claude is on this Mac (the desktop app or Claude Code) and whether MyDay is already one of
/// its MCP servers. Reads only the `mcpServers` keys of Claude's own config files.
pub fn claude_status(home: &std::path::Path) -> (bool, bool) {
    let installed = std::path::Path::new("/Applications/Claude.app").exists() || home.join("Applications/Claude.app").exists() || home.join(".claude").is_dir();
    let has_myday = |p: std::path::PathBuf| {
        std::fs::read(p)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .is_some_and(|v| v.get("mcpServers").and_then(|m| m.as_object()).is_some_and(|m| m.keys().any(|k| k.eq_ignore_ascii_case("myday"))))
    };
    let connected = has_myday(home.join("Library/Application Support/Claude/claude_desktop_config.json")) || has_myday(home.join(".claude.json"));
    (installed, connected)
}

fn desktop_config(home: &std::path::Path) -> std::path::PathBuf {
    home.join("Library/Application Support/Claude/claude_desktop_config.json")
}

/// Settings › Claude: which Claude apps are on this Mac and which of them have MyDay.
#[derive(serde::Serialize, Debug, PartialEq)]
pub struct ClaudeApps {
    pub desktop_installed: bool,
    pub desktop_connected: bool,
    pub code_installed: bool,
    pub code_connected: bool,
}

pub fn claude_apps(home: &std::path::Path) -> ClaudeApps {
    let has_myday = |p: std::path::PathBuf| {
        std::fs::read(p)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .is_some_and(|v| v.get("mcpServers").and_then(|m| m.as_object()).is_some_and(|m| m.keys().any(|k| k.eq_ignore_ascii_case("myday"))))
    };
    ClaudeApps {
        desktop_installed: std::path::Path::new("/Applications/Claude.app").exists() || home.join("Applications/Claude.app").exists() || home.join("Library/Application Support/Claude").is_dir(),
        desktop_connected: has_myday(desktop_config(home)),
        code_installed: home.join(".claude").is_dir() || home.join(".claude.json").exists(),
        code_connected: has_myday(home.join(".claude.json")),
    }
}

/// Adds MyDay to Claude Desktop's MCP servers, or takes it out. Everything else in Claude's
/// config is kept as it was; the file before the change is kept next to it as a backup.
pub fn set_desktop_connected(home: &std::path::Path, on: bool) -> Result<(), String> {
    let path = desktop_config(home);
    let before = std::fs::read(&path).ok();
    let mut cfg: Value = match &before {
        Some(b) if !b.iter().all(|c| c.is_ascii_whitespace()) => serde_json::from_slice(b).map_err(|e| format!("Claude's settings file could not be read ({e}). Nothing was changed."))?,
        _ => json!({}),
    };
    let obj = cfg.as_object_mut().ok_or("Claude's settings file is not what MyDay expects. Nothing was changed.")?;
    let servers = obj.entry("mcpServers").or_insert_with(|| json!({}));
    let servers = servers.as_object_mut().ok_or("Claude's MCP servers are not what MyDay expects. Nothing was changed.")?;
    servers.retain(|k, _| !k.eq_ignore_ascii_case("myday"));
    if on {
        servers.insert("myday".into(), config_snippet()["mcpServers"]["myday"].clone());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    if let Some(b) = &before {
        let _ = std::fs::write(path.with_extension("json.myday-backup"), b);
    }
    let tmp = path.with_extension("json.myday-tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&cfg).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

/// The one line that adds MyDay to Claude Code.
pub fn claude_code_command() -> String {
    let exe = config_snippet()["mcpServers"]["myday"]["command"].as_str().unwrap_or_default().to_string();
    let quoted = if exe.contains(' ') { format!("\"{exe}\"") } else { exe };
    format!("claude mcp add --scope user myday -- {quoted} --mcp")
}

/// What to paste into an assistant's MCP settings.
pub fn config_snippet() -> Value {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "/Applications/MyDay.app/Contents/MacOS/myday".into());
    json!({"mcpServers": {"myday": {"command": exe, "args": ["--mcp"]}}})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_status_reads_only_the_mcp_server_names() {
        let home = std::env::temp_dir().join(format!("myday-claude-status-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        assert!(claude_status(&home).0, "~/.claude means Claude Code is here");
        assert!(!claude_status(&home).1);
        std::fs::write(home.join(".claude.json"), r#"{"mcpServers":{"other":{}}}"#).unwrap();
        assert!(!claude_status(&home).1);
        let dir = home.join("Library/Application Support/Claude");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("claude_desktop_config.json"), r#"{"mcpServers":{"myday":{"command":"x"}}}"#).unwrap();
        assert!(claude_status(&home).1);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn connecting_claude_desktop_keeps_its_other_settings() {
        let home = std::env::temp_dir().join(format!("myday-claude-connect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        assert!(!claude_apps(&home).desktop_connected);
        // No file yet: one is made.
        set_desktop_connected(&home, true).unwrap();
        assert!(claude_apps(&home).desktop_connected);
        // An existing file keeps its other servers and keys.
        let path = desktop_config(&home);
        std::fs::write(&path, r#"{"globalShortcut":"Cmd+K","mcpServers":{"other":{"command":"o"}}}"#).unwrap();
        set_desktop_connected(&home, true).unwrap();
        let v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(v["globalShortcut"], "Cmd+K");
        assert_eq!(v["mcpServers"]["other"]["command"], "o");
        assert_eq!(v["mcpServers"]["myday"]["args"][0], "--mcp");
        assert!(path.with_extension("json.myday-backup").exists());
        set_desktop_connected(&home, false).unwrap();
        let v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(v["mcpServers"].get("myday").is_none());
        assert_eq!(v["mcpServers"]["other"]["command"], "o");
        // A file MyDay can't read is left alone.
        std::fs::write(&path, "{not json").unwrap();
        assert!(set_desktop_connected(&home, true).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{not json");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn write_tools_are_logged_without_their_answers() {
        let l = log_line("add_rule", &json!({"domain": "kestrel.com", "project": "Kestrel"}), true);
        assert_eq!(l["tool"], "add_rule");
        assert_eq!(l["what"], "kestrel.com → Kestrel");
        let l = log_line("get_day", &json!({"date": "2026-11-29"}), true);
        assert_eq!(l["what"], "2026-11-29");
    }

    #[test]
    fn an_assistant_reads_by_default_and_every_change_can_be_undone() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let rules = |c: &rusqlite::Connection| c.query_row("SELECT COUNT(*) FROM category_rules", [], |r| r.get::<_, i64>(0)).unwrap();
        let add = json!({"category": "work", "domain": "northwind.example", "project": "Northwind"});
        // Nothing switched on: reading works, changing does not.
        assert!(call_on(&conn, "get_categories", &json!({})).is_ok());
        assert!(call_on(&conn, "add_rule", &add).unwrap_err().contains("read only"));
        assert_eq!(rules(&conn), 0);
        myday::set_setting(&conn, "mcp_write", "on").unwrap();
        // A rule added, then taken back.
        let id = call_on(&conn, "add_rule", &add).unwrap()["id"].as_str().unwrap().to_string();
        assert_eq!(rules(&conn), 1);
        let log = |c: &rusqlite::Connection| -> Vec<Value> { serde_json::from_str(&myday::setting(c, "mcp_log").unwrap()).unwrap() };
        let at = log(&conn)[0]["at"].as_i64().unwrap();
        assert_eq!(log(&conn)[0]["undo"]["kind"], "rule_added");
        assert!(undo(&conn, at).unwrap().contains("removed"));
        assert_eq!(rules(&conn), 0);
        assert!(undo(&conn, at).is_err(), "only once");
        // A rule removed, then put back exactly as it was.
        let id2 = call_on(&conn, "add_rule", &add).unwrap()["id"].as_str().unwrap().to_string();
        assert_ne!(id, id2);
        let row = |c: &rusqlite::Connection| c.query_row("SELECT id, position, domain, project FROM category_rules", [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?))).unwrap();
        let was = row(&conn);
        std::thread::sleep(std::time::Duration::from_millis(3));
        call_on(&conn, "remove_rule", &json!({"id": id2})).unwrap();
        assert_eq!(rules(&conn), 0);
        let at = log(&conn)[0]["at"].as_i64().unwrap();
        undo(&conn, at).unwrap();
        assert_eq!(row(&conn), was);
        // A relabel: a day at most, and undoing it removes the override and what was learned from it.
        let t = 1_795_270_000_000i64;
        conn.execute("INSERT INTO sessions (bundle_id, app_name, title, domain, started_at, ended_at) VALUES ('com.google.Chrome', 'Chrome', 'x', 'example.com', ?1, ?2)", [t, t + 600_000]).unwrap();
        assert!(call_on(&conn, "relabel", &json!({"start": 0, "end": t, "category": "play"})).unwrap_err().contains("24 hours"));
        assert!(call_on(&conn, "relabel", &json!({"start": t, "end": t, "category": "play"})).is_err());
        std::thread::sleep(std::time::Duration::from_millis(3));
        call_on(&conn, "relabel", &json!({"start": t, "end": t + 600_000, "category": "play"})).unwrap();
        let n = |c: &rusqlite::Connection, table: &str| c.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!((n(&conn, "overrides"), n(&conn, "fixes")), (1, 1));
        let at = log(&conn)[0]["at"].as_i64().unwrap();
        assert!(undo(&conn, at).unwrap().contains("relabel"));
        assert_eq!((n(&conn, "overrides"), n(&conn, "fixes")), (0, 0));
        // Reads carry nothing to undo.
        call_on(&conn, "get_categories", &json!({})).unwrap();
        assert!(log(&conn)[0].get("undo").is_none());
    }

    #[test]
    fn every_tool_has_a_title_and_read_or_write_hints() {
        for t in tools().as_array().unwrap() {
            let a = &t["annotations"];
            assert!(t["title"].is_string() && a["title"] == t["title"], "{t}");
            let name = t["name"].as_str().unwrap();
            let ro = a["readOnlyHint"].as_bool().unwrap();
            assert_eq!(ro, !WRITE_TOOLS.contains(&name), "{name}");
            if !ro {
                assert!(a["destructiveHint"].is_boolean(), "{name}");
            }
            assert!(!t["description"].as_str().unwrap().contains("Myday"), "{name}");
        }
    }

    #[test]
    fn range_projects_and_find_time() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let t = 1_795_270_000_000i64;
        let day = myday::date_of(t);
        // YouTube on the Mac and, overlapping by 10 minutes, on the phone; Figma apart; a private window.
        for (bundle, app, title, domain, a, b, private) in [
            ("com.google.Chrome", "Chrome", "SECRET video", "www.youtube.com", t, t + 30 * 60_000, 0),
            ("com.google.ios.youtube", "YouTube", "SECRET too", "", t + 20 * 60_000, t + 40 * 60_000, 0),
            ("com.figma.Desktop", "Figma", "youtube thumbnail", "", t + 50 * 60_000, t + 70 * 60_000, 0),
            ("com.google.Chrome", "Chrome", "x", "youtube.com", t + 80 * 60_000, t + 90 * 60_000, 1),
        ] {
            conn.execute(
                "INSERT INTO sessions (bundle_id, app_name, title, domain, started_at, ended_at, private) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![bundle, app, title, domain, a, b, private],
            )
            .unwrap();
        }
        let f = find_time(&conn, "youtube", &myday::shift_date(&day, -1), &day).unwrap();
        // 0-40 min once (overlap counted once); Figma's title and the private window don't count.
        assert_eq!(f["minutes"], 40, "{f}");
        assert!(!f.to_string().contains("SECRET") && !f.to_string().contains("Figma"), "{f}");
        assert!(find_time(&conn, "y", &day, &day).is_err());
        assert!(find_time(&conn, "youtube", &myday::shift_date(&day, -100), &day).unwrap_err().contains("at most"));
        let now = t + 3 * 3_600_000;
        let r = get_range(&conn, &day, &day, true, now).unwrap();
        assert_eq!(r["days"], 1, "{r}");
        assert!(r["by_day"].as_array().unwrap().len() == 1, "{r}");
        assert!(get_range(&conn, &day, &myday::shift_date(&day, -1), false, now).is_err());
        let p = list_projects(&conn, 7, now).unwrap();
        assert_eq!(p["days"], 7, "{p}");
        // Every listed tool answers through call_on.
        for (name, args) in [("get_range", json!({"start": day, "end": day})), ("list_projects", json!({"days": 3})), ("find_time", json!({"query": "figma", "start": day, "end": day}))] {
            call_on(&conn, name, &args).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }

    #[test]
    fn lists_tools_and_answers_initialize() {
        let r = handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).unwrap();
        assert!(r["result"]["tools"].as_array().unwrap().len() >= 7);
        let r = handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}})).unwrap();
        assert_eq!(r["result"]["serverInfo"]["name"], "myday");
        assert!(handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
    }

    #[test]
    fn answers_are_scrubbed_before_they_leave() {
        let v = json!({"cards": [{"name": "Invoice for sam@example.com", "why": "~/Documents/Taxes/2026.pdf open, https://bank.example/acct/123?x=1, call +351 912 345 678"}], "minutes": 42});
        let out = scrub_value(&Scrubber::new(), v).to_string();
        for leak in ["sam@example.com", "Taxes", "acct/123", "912 345 678"] {
            assert!(!out.contains(leak), "{leak} leaked: {out}");
        }
        assert!(out.contains("https://bank.example/[path]") && out.contains("[email]") && out.contains("\"minutes\":42"), "{out}");
        assert_eq!(first_part("Google Chrome · Clients · Sam Lee"), "Google Chrome");
    }

    #[test]
    fn get_day_shows_private_browsing_as_time_only() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let t = 1_795_270_000_000;
        // A row as an older or synced build might have written it, with everything still attached.
        conn.execute(
            "INSERT INTO sessions (bundle_id, app_name, title, url, domain, project, account, started_at, ended_at, private)
             VALUES ('com.google.Chrome', 'Chrome', 'SECRET-TITLE', 'https://secret.example/x', 'secret.example', 'SECRET-PROJECT', 'SECRET-ACCOUNT', ?1, ?2, 1)",
            rusqlite::params![t, t + 40 * 60_000],
        )
        .unwrap();
        let day = get_day(&conn, &myday::date_of(t), t + 3_600_000).unwrap().to_string();
        assert!(day.contains("Private browsing"), "{day}");
        for secret in ["SECRET", "secret.example", "Chrome"] {
            assert!(!day.contains(secret), "{secret} leaked: {day}");
        }
    }
}

#[cfg(test)]
mod chat_name_tests {
    #[test]
    fn whoever_the_person_chats_with_is_known_by_name_and_scrubbed() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let now = crate::capture::now_ms();
        for (title, at) in [("(2) Karim Haddad", now - 3_600_000), ("Book club - WhatsApp", now - 7_200_000)] {
            conn.execute(
                "INSERT INTO sessions (bundle_id, app_name, title, started_at, ended_at, device_id) VALUES ('net.whatsapp.WhatsApp', 'WhatsApp', ?1, ?2, ?3, '')",
                rusqlite::params![title, at, at + 600_000],
            )
            .unwrap();
        }
        let names = super::chat_names(&conn, now);
        assert!(names.contains(&"Karim Haddad".to_string()), "{names:?}");
        assert!(names.contains(&"Book club".to_string()), "{names:?}");
        assert!(!names.iter().any(|n| n == "WhatsApp"));
        let mut s = myday_core::anonymize::Scrubber { people: true, ..Default::default() };
        for n in names {
            s.map.insert(n, "[person]".into());
        }
        assert_eq!(s.scrub("Claude: Invoice for Karim Haddad"), "Claude: Invoice for [person]");
    }
}
