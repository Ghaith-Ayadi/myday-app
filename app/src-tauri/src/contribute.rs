//! "Help improve MyDay": export your recent windows and labels, or sort a deck of cards, into one
//! CSV in Downloads (instructions for your AI on top) that you clean with your own AI and send
//! yourself. Built from windows, labels and your fixes only: no URLs, screenshots, screen text
//! or message content. Nothing leaves the Mac from here.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{Local, TimeZone};
use myday_core::contribute::{self as files, Cand, Line};
use myday_core::quick_check::Answer;
use myday_core::{CategoryDef, Label, Source, Window, MINUTE};
use rusqlite::{params, Connection};
use serde::Serialize;

use crate::commands::{with_db, Db};
use crate::{capture, myday};

/// Cards come from this many days back.
const LOOKBACK: i64 = 21;
/// A card needs this many minutes in total; export rows this many seconds.
const MIN_CARD_MIN: f64 = 2.0;
const MIN_ROW_MS: i64 = 30_000;
const CONTEXT: i64 = 30 * MINUTE;

/// Consecutive windows with the same key and the same labels, as one row.
struct Row {
    key: String,
    /// The first window: app, title, site and account are the same across the row.
    window: Window,
    start: i64,
    end: i64,
    /// Time with the app in front, without the gaps.
    ms: i64,
    matcher: Label,
    label: Label,
}

fn same(a: &Label, b: &Label) -> bool {
    a.category == b.category && a.project == b.project && a.source == b.source && (a.confidence * 100.0).round() == (b.confidence * 100.0).round()
}

fn rows(js: Vec<myday::Judged>) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    for j in js {
        let key = j.window.key();
        let matcher = j.matcher().clone();
        if let Some(r) = out.last_mut().filter(|r| r.key == key && same(&r.matcher, &matcher) && same(&r.label, &j.label)) {
            r.end = r.end.max(j.window.end);
            r.ms += j.window.ms();
            continue;
        }
        out.push(Row { key, start: j.window.start, end: j.window.end, ms: j.window.ms(), matcher, label: j.label, window: j.window });
    }
    out
}

/// The windows that start on `date`, labeled.
fn judged_day(conn: &Connection, engine: &myday_core::label::Engine, date: &str) -> Result<Vec<myday::Judged>, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let (start, end) = myday::day_bounds(date)?;
    let w: Vec<Window> = myday::windows(conn, start, end).map_err(e)?.into_iter().filter(|w| w.start >= start).collect();
    myday::judge_windows(conn, engine, w, start, end).map_err(e)
}

fn hm(ms: i64) -> String {
    Local.timestamp_millis_opt(ms).single().map(|t| t.format("%H:%M").to_string()).unwrap_or_default()
}

fn cat_name(cats: &[CategoryDef], id: &str) -> String {
    cats.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_else(|| id.to_string())
}

/// "Work · Project", or just the category.
fn label_text(cats: &[CategoryDef], l: &Label) -> String {
    match &l.project {
        Some(p) => format!("{} · {p}", cat_name(cats, &l.category)),
        None => cat_name(cats, &l.category),
    }
}

fn source_name(s: Source) -> String {
    format!("{s:?}").to_lowercase()
}

/// A CSV row for a merged row. `user_*` is your fix, when one applied.
fn line(r: &Row, cats: &[CategoryDef]) -> Line {
    let fixed = r.label.source == Source::Edit;
    Line {
        date: myday::date_of(r.start),
        start: hm(r.start),
        end: hm(r.end),
        minutes: r.ms as f64 / MINUTE as f64,
        app: r.window.app_name.clone(),
        domain: r.window.domain.clone().unwrap_or_default(),
        account: r.window.account.clone().unwrap_or_default(),
        title: r.window.title.clone().unwrap_or_default(),
        matcher_category: cat_name(cats, &r.matcher.category),
        matcher_project: r.matcher.project.clone().unwrap_or_default(),
        matcher_confidence: r.matcher.confidence,
        matcher_source: source_name(r.matcher.source),
        user_category: if fixed { cat_name(cats, &r.label.category) } else { String::new() },
        user_project: if fixed { r.label.project.clone().unwrap_or_default() } else { String::new() },
        ..Default::default()
    }
}

/// `name.csv` (or `name (2).csv`...) in Downloads, shown in Finder.
fn save(name: &str, range: &str, lines: &[Line]) -> Result<String, String> {
    let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("No home folder")?;
    let downloads = home.join("Downloads");
    std::fs::create_dir_all(&downloads).map_err(|e| e.to_string())?;
    let path = free_file(&downloads, name);
    std::fs::write(&path, files::file(range, &myday::today(), env!("CARGO_PKG_VERSION"), lines)).map_err(|e| e.to_string())?;
    let _ = std::process::Command::new("/usr/bin/open").arg("-R").arg(&path).spawn();
    Ok(path.to_string_lossy().into_owned())
}

fn free_file(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(format!("{name}.csv"));
    if !p.exists() {
        return p;
    }
    (2..1000).map(|i| dir.join(format!("{name} ({i}).csv"))).find(|p| !p.exists()).unwrap_or(p)
}

/// The rows of the last `days` days (1 to 28), and the range's name.
fn export_lines(conn: &Connection, days: i64) -> Result<(Vec<Line>, String, String), String> {
    let days = days.clamp(1, 28);
    let (engine, cats, today) = (myday::engine(conn).map_err(|e| e.to_string())?, myday::categories(conn), myday::today());
    let first = myday::shift_date(&today, 1 - days);
    let mut lines = Vec::new();
    for i in (0..days).rev() {
        let date = myday::shift_date(&today, -i);
        lines.extend(rows(judged_day(conn, &engine, &date)?).iter().filter(|r| r.ms >= MIN_ROW_MS).map(|r| line(r, &cats)));
    }
    Ok((lines, format!("Last {days} days ({first} to {today})"), today))
}

/// The last `days` days (1 to 28) of windows and labels, saved for you to clean and send.
pub fn export_days(conn: &Connection, days: i64) -> Result<String, String> {
    let (lines, range, today) = export_lines(conn, days)?;
    save(&format!("MyDay data {today}"), &range, &lines)
}

#[derive(Serialize)]
pub struct Ctx {
    pub start: String,
    pub minutes: f64,
    pub app: String,
    pub title: Option<String>,
    pub label: String,
    pub here: bool,
}

#[derive(Serialize)]
pub struct Card {
    pub card_key: String,
    pub date: String,
    pub start: i64,
    pub end: i64,
    pub minutes: f64,
    pub app: String,
    pub bundle_id: String,
    pub domain: Option<String>,
    pub account: Option<String>,
    pub title: Option<String>,
    pub window_ids: Vec<i64>,
    /// What the engine says without your edits.
    pub matcher: Label,
    /// Your fix, when you already made one.
    pub current: Option<Label>,
    pub options: Vec<Answer>,
    pub context: Vec<Ctx>,
}

#[derive(Serialize)]
pub struct Deck {
    pub round: i64,
    pub cards: Vec<Card>,
    /// Cards left to sort beyond this deck.
    pub remaining: usize,
}

/// All the windows of one key on one day.
struct Group {
    date: String,
    key: String,
    window: Window,
    window_ids: Vec<i64>,
    start: i64,
    end: i64,
    ms: i64,
    matcher: Label,
    label: Label,
}

fn groups(date: &str, js: &[myday::Judged]) -> Vec<Group> {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<Group> = Vec::new();
    for j in js {
        let w = &j.window;
        match at.get(&w.key()) {
            Some(&i) => {
                let g = &mut out[i];
                g.window_ids.push(w.id);
                g.start = g.start.min(w.start);
                g.end = g.end.max(w.end);
                g.ms += w.ms();
            }
            None => {
                at.insert(w.key(), out.len());
                out.push(Group { date: date.into(), key: w.key(), window: w.clone(), window_ids: vec![w.id], start: w.start, end: w.end, ms: w.ms(), matcher: j.matcher().clone(), label: j.label.clone() });
            }
        }
    }
    out
}

/// A deck of up to `n` cards from the last 21 days, none you answered before.
pub fn deck(conn: &Connection, n: usize, now: i64) -> Result<Deck, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let engine = myday::engine(conn).map_err(e)?;
    let cats = myday::categories(conn);
    let answered: HashSet<String> = conn.prepare("SELECT card_key FROM contrib_answers").and_then(|mut s| s.query_map([], |r| r.get(0))?.collect()).map_err(e)?;
    let round: i64 = conn.query_row("SELECT COALESCE(MAX(round), 0) + 1 FROM contrib_answers", [], |r| r.get(0)).map_err(e)?;
    let today = myday::date_of(now);
    let mut cands: Vec<Group> = Vec::new();
    let mut days: HashMap<String, Vec<Row>> = HashMap::new();
    for i in 0..LOOKBACK {
        let date = myday::shift_date(&today, -i);
        let js = judged_day(conn, &engine, &date)?;
        cands.extend(groups(&date, &js).into_iter().filter(|g| g.ms as f64 / MINUTE as f64 >= MIN_CARD_MIN && !answered.contains(&format!("{}:{}", g.key, g.date))));
        days.insert(date, rows(js));
    }
    let scored: Vec<Cand> = cands
        .iter()
        .map(|g| Cand { key: g.key.clone(), group: g.window.domain.clone().unwrap_or_else(|| g.window.bundle_id.clone()), minutes: g.ms as f64 / MINUTE as f64, confidence: g.matcher.confidence })
        .collect();
    let picked = files::pick(&scored, n, now as u64);
    let cards: Vec<Card> = picked
        .iter()
        .map(|&i| {
            let g = &cands[i];
            let context = days[&g.date]
                .iter()
                .filter(|r| r.ms >= MIN_ROW_MS && r.end > g.start - CONTEXT && r.start < g.end + CONTEXT)
                .map(|r| Ctx { start: hm(r.start), minutes: r.ms as f64 / MINUTE as f64, app: r.window.app_name.clone(), title: r.window.title.clone(), label: label_text(&cats, &r.label), here: r.key == g.key })
                .collect();
            let w = &g.window;
            Card {
                card_key: format!("{}:{}", g.key, g.date),
                date: g.date.clone(),
                start: g.start,
                end: g.end,
                minutes: g.ms as f64 / MINUTE as f64,
                app: w.app_name.clone(),
                bundle_id: w.bundle_id.clone(),
                domain: w.domain.clone(),
                account: w.account.clone(),
                title: w.title.clone(),
                window_ids: g.window_ids.clone(),
                matcher: g.matcher.clone(),
                current: (g.label.source == Source::Edit).then(|| g.label.clone()),
                options: engine.candidates(w, &g.matcher).into_iter().map(|(category, project)| Answer { category, project }).collect(),
                context,
            }
        })
        .collect();
    Ok(Deck { round, remaining: cands.len() - cards.len(), cards })
}

const VERDICTS: [&str; 5] = ["right", "wrong", "cant_tell", "people", "skip"];

/// Keeps your answer, and uses it as your own fix so MyDay gets it right next time.
#[allow(clippy::too_many_arguments)]
pub fn answer(
    conn: &Connection,
    card_key: &str,
    round: i64,
    start: i64,
    end: i64,
    window_ids: &[i64],
    verdict: &str,
    category: Option<&str>,
    project: Option<&str>,
    note: Option<&str>,
    matcher: &Label,
) -> Result<(), String> {
    if !VERDICTS.contains(&verdict) {
        return Err(format!("unknown answer: {verdict}"));
    }
    let category = category.filter(|c| !c.is_empty());
    let project = project.map(str::trim).filter(|p| !p.is_empty() && category == Some("work"));
    let note = note.map(str::trim).filter(|n| !n.is_empty());
    conn.execute(
        "INSERT INTO contrib_answers (card_key, round, started_at, ended_at, verdict, category, project, note, matcher_category, matcher_project, matcher_confidence, matcher_source, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(card_key) DO UPDATE SET verdict = ?5, category = ?6, project = ?7, note = ?8, created_at = ?13",
        params![card_key, round, start, end, verdict, category, project, note, matcher.category, matcher.project, matcher.confidence, source_name(matcher.source), capture::now_ms()],
    )
    .map_err(|e| e.to_string())?;
    match (verdict, category) {
        ("right" | "wrong", Some(c)) => {
            myday::fix_block(conn, start, end, window_ids, c, project, false, false)?;
        }
        ("people", _) => myday::add_block(conn, start, end, "people", None, Some("From contribute")).map_err(|e| e.to_string())?,
        _ => {}
    }
    Ok(())
}

/// The cards you answered in `card_keys`, as a CSV with your answers beside what MyDay said.
pub fn export_round(conn: &Connection, card_keys: &[String]) -> Result<String, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let cats = myday::categories(conn);
    let mut lines = Vec::new();
    for k in card_keys {
        let Some((wkey, date)) = k.rsplit_once(':') else { continue };
        let found = conn
            .query_row(
                "SELECT started_at, ended_at, verdict, category, project, note, matcher_category, matcher_project, matcher_confidence, matcher_source FROM contrib_answers WHERE card_key = ?1",
                [k],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Option<String>>(4)?, r.get::<_, Option<String>>(5)?, r.get::<_, Option<String>>(6)?, r.get::<_, Option<String>>(7)?, r.get::<_, Option<f64>>(8)?, r.get::<_, Option<String>>(9)?)),
            )
            .ok();
        let Some((start, end, verdict, category, project, note, mcat, mproj, mconf, msrc)) = found else { continue };
        let ws: Vec<Window> = myday::windows(conn, start, end).map_err(e)?.into_iter().filter(|w| w.key() == wkey).collect();
        let Some(w) = ws.first() else { continue };
        let user = match (verdict.as_str(), &category) {
            ("right" | "wrong", Some(c)) => Some(c.as_str()),
            ("people", _) => Some("people"),
            _ => None,
        };
        lines.push(Line {
            date: date.into(),
            start: hm(start),
            end: hm(end),
            minutes: ws.iter().map(Window::ms).sum::<i64>() as f64 / MINUTE as f64,
            app: w.app_name.clone(),
            domain: w.domain.clone().unwrap_or_default(),
            account: w.account.clone().unwrap_or_default(),
            title: w.title.clone().unwrap_or_default(),
            matcher_category: mcat.map(|c| cat_name(&cats, &c)).unwrap_or_default(),
            matcher_project: mproj.unwrap_or_default(),
            matcher_confidence: mconf.unwrap_or(0.0),
            matcher_source: msrc.unwrap_or_default(),
            user_category: user.map(|c| cat_name(&cats, c)).unwrap_or_default(),
            user_project: if user.is_some() { project.unwrap_or_default() } else { String::new() },
            answer: verdict,
            note: note.unwrap_or_default(),
        });
    }
    lines.sort_by(|a, b| (&a.date, &a.start).cmp(&(&b.date, &b.start)));
    save(&format!("MyDay cards {}", myday::today()), &format!("{} cards you sorted", lines.len()), &lines)
}

#[tauri::command]
pub async fn contribute_deck(state: tauri::State<'_, Db>, n: Option<usize>) -> Result<Deck, String> {
    with_db(&state, move |c| deck(&c, n.unwrap_or(50), capture::now_ms())).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn contribute_answer(
    state: tauri::State<'_, Db>,
    card_key: String,
    round: i64,
    start: i64,
    end: i64,
    window_ids: Vec<i64>,
    verdict: String,
    category: Option<String>,
    project: Option<String>,
    note: Option<String>,
    matcher: Label,
) -> Result<(), String> {
    with_db(&state, move |c| answer(&c, &card_key, round, start, end, &window_ids, &verdict, category.as_deref(), project.as_deref(), note.as_deref(), &matcher)).await
}

#[tauri::command]
pub async fn export_data(state: tauri::State<'_, Db>, days: i64) -> Result<String, String> {
    with_db(&state, move |c| export_days(&c, days)).await
}

#[tauri::command]
pub async fn contribute_export(state: tauri::State<'_, Db>, card_keys: Vec<String>) -> Result<String, String> {
    with_db(&state, move |c| export_round(&c, &card_keys)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_export_has_no_title_or_site_for_private_browsing() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let now = capture::now_ms();
        conn.execute(
            "INSERT INTO sessions (bundle_id, app_name, title, url, domain, project, account, started_at, ended_at, private)
             VALUES ('com.google.Chrome', 'Chrome', 'SECRET-TITLE', 'https://secret.example/x', 'secret.example', 'SECRET-PROJECT', 'SECRET-ACCOUNT', ?1, ?2, 1)",
            params![now - 3_600_000, now - 3_600_000 + 20 * 60_000],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO sessions (bundle_id, app_name, title, domain, started_at, ended_at) VALUES ('com.google.Chrome', 'Chrome', 'Open page', 'example.com', ?1, ?2)",
            params![now - 2 * 3_600_000, now - 2 * 3_600_000 + 20 * 60_000],
        )
        .unwrap();
        let (lines, _, _) = export_lines(&conn, 2).unwrap();
        let private: Vec<&Line> = lines.iter().filter(|l| l.app == "Private browsing").collect();
        assert_eq!(private.len(), 1, "{lines:#?}");
        let l = private[0];
        assert!(l.title.is_empty() && l.domain.is_empty() && l.account.is_empty(), "{l:#?}");
        assert!(lines.iter().any(|l| l.title == "Open page" && l.domain == "example.com"), "normal rows keep their title");
        let all = format!("{lines:?}");
        assert!(!all.contains("SECRET") && !all.contains("secret.example"), "{all}");
    }
}
