//! Commands both apps share: the day, the week, fixes, Quick check, categories, rules, sync.

use std::path::PathBuf;
use std::sync::Mutex;

use crate::{capture, myday, rules, store, sync};

/// The database and the sync loop, managed on the Mac and the iPhone.
pub struct Db {
    pub path: PathBuf,
    pub sync: Mutex<Option<sync::Sync>>,
}

pub fn conn(state: &tauri::State<'_, Db>) -> Result<rusqlite::Connection, String> {
    store::open(&state.path).map_err(|e| e.to_string())
}

/// Runs `work` with its own connection on a thread meant for slow work. An `async` command runs
/// on the handful of threads that serve every request: one that labels a day, walks a folder or
/// waits on another program there holds up all the others, so those commands do their work here.
pub async fn with_db<T: Send + 'static>(state: &tauri::State<'_, Db>, work: impl FnOnce(rusqlite::Connection) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    slow(state.path.clone(), move |path| work(store::open(&path).map_err(|e| e.to_string())?)).await
}

/// `with_db` without the connection: for work that only needs the data folder.
pub async fn slow<T: Send + 'static>(path: PathBuf, work: impl FnOnce(PathBuf) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || work(path)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn day(state: tauri::State<'_, Db>, date: Option<String>) -> Result<serde_json::Value, String> {
    with_db(&state, move |c| day_view(&c, date)).await
}

fn day_view(c: &rusqlite::Connection, date: Option<String>) -> Result<serde_json::Value, String> {
    let mut v = day_view_inner(c, date)?;
    if cfg!(mobile) {
        phone_notes(&mut v, myday::setting(c, "sync_unreachable"), myday::setting(c, sync::REACHED_MAC_AT).and_then(|t| t.parse::<i64>().ok()));
    }
    Ok(v)
}

/// What only the phone knows, added to the day it shows (its own, or the Mac's view of it): why
/// its last sync round reached no Mac, for the "Can't reach the Mac" pill, and when a round of
/// its own last did reach it, for the "Phone" chip (fresher than the time in the Mac's view,
/// which is as old as that view).
fn phone_notes(v: &mut serde_json::Value, unreachable: Option<String>, reached_at: Option<i64>) {
    let Some(o) = v.as_object_mut() else { return };
    if let Some(why) = unreachable {
        o.insert("mac_unreachable".into(), serde_json::json!(why));
    }
    if let Some(at) = reached_at {
        o.insert("phone_synced_at".into(), serde_json::json!(at));
    }
}

fn day_view_inner(c: &rusqlite::Connection, date: Option<String>) -> Result<serde_json::Value, String> {
    let date = date.unwrap_or_else(myday::today);
    let own = myday::build_day(c, &date, capture::now_ms())?;
    // On the phone, the Mac's labeled day wins; the phone's own lanes (sleep, walks, places) are
    // added where the Mac had not seen them yet.
    if cfg!(mobile) {
        if let Some((mut mac, at)) = sync::snapshot(c, &date) {
            if let Some(o) = mac.as_object_mut() {
                o.insert("from_mac_at".into(), serde_json::json!(at));
                o.insert("devices".into(), serde_json::to_value(&own.devices).unwrap_or_default());
                o.insert("is_today".into(), serde_json::json!(own.is_today));
                // Sleep: the phone's own nights first. It reads Health and its motion before the
                // Mac hears of them, and the Mac's day may be from before they reached it.
                let own_sleep: Vec<myday_core::day::Segment> = own.day.lanes.iter().filter(|l| l.id == "body").flat_map(|l| l.segments.iter().filter(|s| s.category == myday_core::cat::SLEEP).cloned()).collect();
                if !own_sleep.is_empty() {
                    if let Some(Ok(mut d)) = o.get("day").map(|d| serde_json::from_value::<myday_core::day::Day>(d.clone())) {
                        if myday_core::day::merge_own_sleep(&mut d, &own_sleep) {
                            if let Ok(v) = serde_json::to_value(&d) {
                                o.insert("day".into(), v);
                            }
                        }
                    }
                }
                let own_lanes = serde_json::to_value(&own.day.lanes).unwrap_or_default();
                if let (Some(lanes), Some(own_lanes)) = (o.get_mut("day").and_then(|d| d.get_mut("lanes")).and_then(|l| l.as_array_mut()), own_lanes.as_array()) {
                    for ol in own_lanes {
                        let id = ol.get("id").cloned();
                        if let Some(l) = lanes.iter_mut().find(|l| l.get("id") == id.as_ref()) {
                            let empty = l.get("segments").and_then(|s| s.as_array()).is_none_or(|s| s.is_empty());
                            if empty {
                                *l = ol.clone();
                            }
                        }
                    }
                }
            }
            return Ok(mac);
        }
    }
    serde_json::to_value(&own).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn week(state: tauri::State<'_, Db>, date: Option<String>) -> Result<Vec<myday::WeekDay>, String> {
    with_db(&state, move |c| week_view(&c, date)).await
}

fn week_view(c: &rusqlite::Connection, date: Option<String>) -> Result<Vec<myday::WeekDay>, String> {
    let mut days = myday::build_week(c, &date.unwrap_or_else(myday::today), capture::now_ms())?;
    // On the phone, the Mac's days give the totals and projects.
    if cfg!(mobile) {
        for d in days.iter_mut() {
            if let Some((mac, _)) = sync::snapshot(c, &d.date) {
                let day = &mac["day"];
                if let (Ok(totals), Ok(projects)) = (serde_json::from_value(day["totals"].clone()), serde_json::from_value(day["projects"].clone())) {
                    d.totals = totals;
                    d.projects = projects;
                    d.length_ms = day["length_ms"].as_i64().unwrap_or(d.length_ms);
                    d.elapsed_ms = day["elapsed_ms"].as_i64().unwrap_or(d.elapsed_ms);
                }
            }
        }
    }
    Ok(days)
}

#[tauri::command]
pub async fn block_detail(state: tauri::State<'_, Db>, start: i64, end: i64) -> Result<myday::BlockDetail, String> {
    let screens = state.path.with_file_name("screens");
    with_db(&state, move |c| myday::block_detail(&c, start, end, &screens)).await
}

/// A whole-day panel's events (iPhone, TV, calls), without `block_detail`'s heavy parts.
#[tauri::command]
pub async fn panel_events(state: tauri::State<'_, Db>, start: i64, end: i64) -> Result<Vec<myday_core::Event>, String> {
    with_db(&state, move |c| myday::panel_events(&c, start, end)).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn fix_block(state: tauri::State<'_, Db>, start: i64, end: i64, window_ids: Vec<i64>, category: String, project: Option<String>, always: bool, span: bool) -> Result<Option<String>, String> {
    let rule = with_db(&state, move |c| {
        crate::telemetry::note_fix(&c, start, end, &window_ids, &category, project.as_deref(), always, "fix");
        if cfg!(mobile) {
            // The phone has no windows of its own: the Mac applies the fix to its windows (by the ids
            // in its cards) and sends the relabeled day back.
            if let Some(p) = project.as_deref().filter(|p| !p.trim().is_empty()) {
                let _ = myday::ensure_project(&c, p);
            }
            sync::record(&c, "fix", None, &serde_json::json!({"start": start, "end": end, "window_ids": window_ids, "category": category, "project": project, "always": always, "span": span}));
            mark_fixed(&c, start, end, &category, project.as_deref());
            return Ok(None);
        }
        myday::fix_block(&c, start, end, &window_ids, &category, project.as_deref(), always, span)
    })
    .await?;
    if cfg!(mobile) {
        nudge(&state);
    }
    Ok(rule)
}

/// On the phone: shows a fix at once in the Mac's day it has, until the Mac's relabeled day arrives.
fn mark_fixed(c: &rusqlite::Connection, start: i64, end: i64, category: &str, project: Option<&str>) {
    let date = myday::date_of(start);
    let Some((mut v, at)) = sync::snapshot(c, &date) else { return };
    if let Some(cards) = v.get_mut("day").and_then(|d| d.get_mut("cards")).and_then(|c| c.as_array_mut()) {
        for card in cards.iter_mut() {
            let (s, e) = (card["start"].as_i64().unwrap_or(0), card["end"].as_i64().unwrap_or(0));
            if s < end && e > start {
                card["category"] = serde_json::json!(category);
                card["project"] = serde_json::json!(project);
                card["pending"] = serde_json::json!(true);
            }
        }
    }
    let _ = c.execute("UPDATE day_snapshots SET json = ?2 WHERE date = ?1 AND at = ?3", rusqlite::params![date, v.to_string(), at]);
}

fn nudge(state: &tauri::State<'_, Db>) {
    // An edit: share every published day in this round, not when its wait runs out.
    sync::share_all_now();
    if let Some(s) = state.sync.lock().ok().as_ref().and_then(|s| s.as_ref()) {
        s.nudge.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Projects: on the Mac from its table; on the phone, the Mac's list plus any added here.
#[tauri::command]
pub async fn list_projects(state: tauri::State<'_, Db>) -> Result<Vec<myday::ProjectInfo>, String> {
    let c = conn(&state)?;
    let mut list = myday::project_infos(&c);
    if cfg!(mobile) {
        for d in [myday::today(), myday::shift_date(&myday::today(), -1)] {
            if let Some((v, _)) = sync::snapshot(&c, &d) {
                let theirs: Vec<myday::ProjectInfo> = serde_json::from_value(v["projects"].clone()).unwrap_or_default();
                for p in theirs {
                    match list.iter_mut().find(|x| x.name.eq_ignore_ascii_case(&p.name)) {
                        Some(x) => {
                            x.logo = x.logo.take().or(p.logo);
                            x.color = x.color.take().or(p.color);
                        }
                        None => list.push(p),
                    }
                }
                break;
            }
        }
    }
    Ok(list)
}

/// Adds, renames, recolors or archives a project; on the phone it is sent to the Mac too.
#[tauri::command]
pub async fn project_op(state: tauri::State<'_, Db>, op: String, name: String, new_name: Option<String>, color: Option<String>, archived: Option<bool>, kind: Option<String>) -> Result<(), String> {
    let c = conn(&state)?;
    myday::project_op(&c, &op, &name, new_name.as_deref(), color.as_deref(), archived, kind.as_deref())?;
    sync::record(&c, "project", Some(&format!("{op}:{name}")), &serde_json::json!({"op": op, "name": name, "new_name": new_name, "color": color, "archived": archived, "kind": kind}));
    nudge(&state);
    Ok(())
}

/// App icons as PNG data URLs, by bundle id (the phone gets them from the Mac's days).
#[tauri::command]
pub async fn app_icons(state: tauri::State<'_, Db>, bundle_ids: Vec<String>) -> Result<std::collections::HashMap<String, String>, String> {
    let mut out = std::collections::HashMap::new();
    if cfg!(mobile) {
        let c = conn(&state)?;
        for d in [myday::today(), myday::shift_date(&myday::today(), -1)] {
            if let Some((v, _)) = sync::snapshot(&c, &d) {
                if let Some(icons) = v["icons"].as_object() {
                    for b in &bundle_ids {
                        if let Some(u) = icons.get(b).and_then(|u| u.as_str()) {
                            out.entry(b.clone()).or_insert_with(|| u.to_string());
                        }
                    }
                }
            }
        }
    } else {
        // An icon not cached yet is cut from the app's bundle by another program: slow work.
        let ids: Vec<String> = bundle_ids.into_iter().take(200).collect();
        let found = slow(state.path.clone(), move |path| Ok(ids.into_iter().filter_map(|b| myday::icon_data_url(&path, &b).map(|u| (b, u))).collect::<Vec<_>>())).await?;
        out.extend(found);
    }
    Ok(out)
}

#[tauri::command]
pub async fn add_block(state: tauri::State<'_, Db>, start: i64, end: i64, category: String, project: Option<String>, note: Option<String>) -> Result<(), String> {
    let c = conn(&state)?;
    myday::add_block(&c, start, end, &category, project.as_deref(), note.as_deref()).map_err(|e| e.to_string())?;
    sync::record(&c, "add_block", None, &serde_json::json!({"start": start, "end": end, "category": category, "project": project, "note": note}));
    Ok(())
}

#[tauri::command]
pub async fn remove_override(state: tauri::State<'_, Db>, id: String) -> Result<(), String> {
    let c = conn(&state)?;
    myday::remove_override(&c, &id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn quick_check(state: tauri::State<'_, Db>, force: Option<bool>) -> Result<myday::QuickCheckView, String> {
    with_db(&state, move |c| {
        // The phone has no windows of its own: it asks what the Mac would ask, from today's Mac view,
        // so the sheet shows the blocks the "N to check" pill counts.
        if cfg!(mobile) {
            if let Some(v) = mac_quick_check(&c) {
                return Ok(v);
            }
        }
        myday::quick_check(&c, capture::now_ms(), force.unwrap_or(false))
    })
    .await
}

/// Today's Quick check from the Mac's view of the day, on the phone.
fn mac_quick_check(c: &rusqlite::Connection) -> Option<myday::QuickCheckView> {
    let (v, _) = sync::snapshot(c, &myday::today())?;
    serde_json::from_value(v.get("quick_check")?.clone()).ok()
}

/// On the phone: drops the questions an answer or skip settled from the Mac's view of today, and
/// the pill's count with them, until the Mac's next view arrives.
fn drop_questions(c: &rusqlite::Connection, settled: impl Fn(&serde_json::Value) -> bool) {
    let date = myday::today();
    let Some((mut v, at)) = sync::snapshot(c, &date) else { return };
    let Some(qs) = v.get_mut("quick_check").and_then(|q| q.get_mut("questions")).and_then(|q| q.as_array_mut()) else { return };
    qs.retain(|q| !settled(q));
    let left = qs.len();
    v["unsure_blocks"] = serde_json::json!(left);
    let _ = c.execute("UPDATE day_snapshots SET json = ?2 WHERE date = ?1 AND at = ?3", rusqlite::params![date, v.to_string(), at]);
}

fn key_is(k: String) -> impl Fn(&serde_json::Value) -> bool {
    move |q| q["key"].as_str() == Some(k.as_str())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn quick_check_answer(state: tauri::State<'_, Db>, window_ids: Vec<i64>, start: i64, end: i64, category: String, project: Option<String>, always: bool) -> Result<Option<String>, String> {
    let rule = with_db(&state, move |c| {
        crate::telemetry::bump(&c, "quick_check.answered", 1);
        crate::telemetry::note_fix(&c, start, end, &window_ids, &category, project.as_deref(), always, "quick_check");
        if cfg!(mobile) {
            // The Mac applies it to its windows (the ids are the Mac's, from its questions).
            if let Some(p) = project.as_deref().filter(|p| !p.trim().is_empty()) {
                let _ = myday::ensure_project(&c, p);
            }
            sync::record(&c, "fix", None, &serde_json::json!({"start": start, "end": end, "window_ids": window_ids, "category": category, "project": project, "always": always, "span": false}));
            mark_fixed(&c, start, end, &category, project.as_deref());
            drop_questions(&c, |q| q["start"].as_i64() == Some(start) && q["window_ids"].as_array().is_some_and(|ids| ids.iter().any(|i| i.as_i64().is_some_and(|i| window_ids.contains(&i)))));
            return Ok(None);
        }
        myday::fix_block(&c, start, end, &window_ids, &category, project.as_deref(), always, false)
    })
    .await?;
    if cfg!(mobile) {
        nudge(&state);
    }
    Ok(rule)
}

/// The answer to a link question: Claude project `claude_project` is the repo at `repo`; an empty `repo` is "no" for the whole Claude project (old); `not_repo` is "no" for one pair.
#[tauri::command]
pub async fn quick_check_link(state: tauri::State<'_, Db>, claude_project: String, repo: String, not_repo: Option<String>) -> Result<(), String> {
    let c = conn(&state)?;
    crate::telemetry::bump(&c, "quick_check.answered", 1);
    if cfg!(mobile) {
        sync::record(&c, "op", None, &serde_json::json!({"op": "qc_link", "claude_project": claude_project, "repo": repo, "not_repo": not_repo}));
        let prefix = format!("link2:{claude_project}|");
        drop_questions(&c, |q| q["key"].as_str().is_some_and(|k| k.starts_with(&prefix)));
        nudge(&state);
        return Ok(());
    }
    // "No" to one question names its repo: only that pair is blocked.
    if let Some(r) = not_repo.as_deref().filter(|r| !r.trim().is_empty()) {
        return myday::link_claude_project_no(&c, &claude_project, r).map_err(|e| e.to_string());
    }
    myday::link_claude_project(&c, &claude_project, &repo).map_err(|e| e.to_string())
}

/// The answer to an unknown repo question: the repo folder is `project`.
#[tauri::command]
pub async fn quick_check_repo(state: tauri::State<'_, Db>, repo: String, project: String) -> Result<(), String> {
    let c = conn(&state)?;
    crate::telemetry::bump(&c, "quick_check.answered", 1);
    if cfg!(mobile) {
        sync::record(&c, "op", None, &serde_json::json!({"op": "qc_repo", "repo": repo, "project": project}));
        drop_questions(&c, key_is(format!("repo:{repo}")));
        nudge(&state);
        return Ok(());
    }
    myday::answer_repo_project(&c, &repo, &project).map(|_| ())
}

/// The answer to an account question: the account is dedicated to `project`; no project means mixed.
#[tauri::command]
pub async fn quick_check_account(state: tauri::State<'_, Db>, bundle_id: String, name: String, project: Option<String>) -> Result<(), String> {
    let c = conn(&state)?;
    crate::telemetry::bump(&c, "quick_check.answered", 1);
    if cfg!(mobile) {
        sync::record(&c, "op", None, &serde_json::json!({"op": "qc_account", "bundle_id": bundle_id, "name": name, "project": project}));
        drop_questions(&c, key_is(format!("account:{bundle_id}|{name}")));
        nudge(&state);
        return Ok(());
    }
    myday::answer_account(&c, &bundle_id, &name, project.as_deref())
}

#[tauri::command]
pub async fn quick_check_skip(state: tauri::State<'_, Db>, key: String, start: i64) -> Result<(), String> {
    let c = conn(&state)?;
    crate::telemetry::bump(&c, "quick_check.skipped", 1);
    if cfg!(mobile) {
        // Sent to the Mac, so its next view of today does not ask again.
        sync::record(&c, "qc_skip", None, &serde_json::json!({"key": key, "start": start}));
        drop_questions(&c, key_is(key.clone()));
        nudge(&state);
    }
    myday::quick_check_skip(&c, &key, start).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_setting(state: tauri::State<'_, Db>, key: String, value: String) -> Result<(), String> {
    // Only settings the UI owns.
    const ALLOWED: &[&str] = &["onboarded", "phone_onboarding", "ai", "batch_engine", "screenshots", "sync_icloud", "paused_until", "support_asked", "automation_asked", "merge_policy", "quick_check_last", "onboarding_step", "onboarding_perms", "projects_step", "claude_banner_dismissed", "month_coach_seen", "rules_walk", "trial_started", "support_remind_at", "menubar_style", "matcher", "telemetry", "mcp_write", "settings_section", "screen_text_days", "site_icons", "site_icons_live", "auto_update", "update_check", "late_sleep_notice", "share_asked", "share_remind_at"];
    if !ALLOWED.contains(&key.as_str()) {
        return Err(format!("{key} is not a setting"));
    }
    if (key == "telemetry" || key == "mcp_write" || key == "site_icons" || key == "site_icons_live" || key == "auto_update" || key == "update_check" || key == "late_sleep_notice") && !matches!(value.as_str(), "on" | "off") {
        return Err(format!("{key} is on or off"));
    }
    if key == "screen_text_days" && !value.parse::<u32>().is_ok_and(|d| d <= 3650) {
        return Err(format!("screen_text_days is a number of days, 0 to keep the text for good, not {value}"));
    }
    if key == "matcher" && !matches!(value.as_str(), "v2" | "v3") {
        return Err(format!("matcher is v2 or v3, not {value}"));
    }
    let c = conn(&state)?;
    if key == "paused_until" {
        myday::set_paused_until(&c, &value, crate::capture::now_ms()).map_err(|e| e.to_string())?;
    } else {
        myday::set_setting(&c, &key, &value).map_err(|e| e.to_string())?;
    }
    if key == "paused_until" {
        sync::record(&c, "setting", Some("paused_until"), &serde_json::json!({"value": value}));
    }
    if key == crate::telemetry::SWITCH && value == "off" {
        crate::telemetry::switched_off(&c, &state.path);
    }
    #[cfg(desktop)]
    if key == "menubar_style" {
        crate::desktop::MENUBAR_NUDGE.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    if key == "sync_icloud" {
        if let Some(s) = state.sync.lock().ok().as_ref().and_then(|s| s.as_ref()) {
            s.nudge.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn get_setting(state: tauri::State<'_, Db>, key: String) -> Result<Option<String>, String> {
    let c = conn(&state)?;
    Ok(myday::setting(&c, &key))
}

#[tauri::command]
pub async fn list_categories(state: tauri::State<'_, Db>) -> Result<Vec<myday_core::CategoryDef>, String> {
    Ok(myday::categories(&conn(&state)?))
}

#[tauri::command]
pub async fn add_category(state: tauri::State<'_, Db>, name: String, color: String, overlay: bool) -> Result<String, String> {
    myday::add_category(&conn(&state)?, &name, &color, overlay).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn remove_category(state: tauri::State<'_, Db>, id: String) -> Result<(), String> {
    myday::remove_category(&conn(&state)?, &id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_category_rules(state: tauri::State<'_, Db>) -> Result<Vec<myday::CategoryRuleView>, String> {
    myday::category_rules(&conn(&state)?).map_err(|e| e.to_string())
}

/// Setup's "Your projects": projects suggested from what was already on this Mac (names,
/// domains, folders and timestamps only).
#[cfg(desktop)]
#[tauri::command]
pub async fn discover_projects() -> Result<crate::discover::Discovery, String> {
    tauri::async_runtime::spawn_blocking(crate::discover::discover_projects).await.map_err(|e| e.to_string())
}

/// Creates the projects kept in "Your projects" and the rules that send their accounts and
/// folders to them; the other devices get the same changes.
#[cfg(desktop)]
#[tauri::command]
pub async fn apply_projects(state: tauri::State<'_, Db>, confirmed: crate::discover::Confirmed) -> Result<usize, String> {
    let c = conn(&state)?;
    let ids = crate::discover::apply(&c, &confirmed)?;
    for p in &confirmed.projects {
        sync::record(&c, "project", Some(&format!("add:{}", p.name)), &serde_json::json!({"op": "add", "name": p.name}));
        sync::record(&c, "project", Some(&format!("kind:{}", p.name)), &serde_json::json!({"op": "kind", "name": p.name, "kind": p.kind}));
    }
    for r in myday::category_rules(&c).map_err(|e| e.to_string())?.into_iter().filter(|r| ids.contains(&r.id)) {
        sync::record(&c, "rule", Some(&r.id), &serde_json::json!({"when": r.when, "category": r.category, "project": r.project}));
    }
    nudge(&state);
    Ok(ids.len())
}

#[tauri::command]
pub async fn add_category_rule(state: tauri::State<'_, Db>, when: rules::Conditions, category: String, project: Option<String>) -> Result<String, String> {
    let c = conn(&state)?;
    let id = myday::add_category_rule(&c, &when, &category, project.as_deref(), "").map_err(|e| e.to_string())?;
    sync::record(&c, "rule", Some(&id), &serde_json::json!({"when": when, "category": category, "project": project}));
    Ok(id)
}

/// A QR code (SVG) for a web link, such as where to get MyDay for iPhone. Only https links.
#[tauri::command]
pub fn link_qr(url: String) -> Result<String, String> {
    if !url.starts_with("https://") || url.len() > 300 {
        return Err("Only https links".into());
    }
    qrcode::QrCode::new(url.as_bytes())
        .map(|c| c.render::<qrcode::render::svg::Color>().min_dimensions(200, 200).quiet_zone(true).build())
        .map_err(|e| e.to_string())
}

/// The groups of apps and sites with their built-in default and yours (Settings > Rules).
#[tauri::command]
pub async fn list_class_defaults(state: tauri::State<'_, Db>) -> Result<Vec<myday::ClassDefault>, String> {
    Ok(myday::class_default_list(&conn(&state)?))
}

/// Your default for one group ("social feeds count as Work"); None puts the built-in one back.
#[tauri::command]
pub async fn set_class_default(state: tauri::State<'_, Db>, class: String, category: Option<String>) -> Result<(), String> {
    let c = conn(&state)?;
    myday::set_class_default(&c, &class, category.as_deref())?;
    nudge(&state);
    Ok(())
}

#[tauri::command]
pub async fn remove_category_rule(state: tauri::State<'_, Db>, id: String) -> Result<(), String> {
    myday::remove_category_rule(&conn(&state)?, &id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sync_status(state: tauri::State<'_, Db>) -> Result<sync::SyncStatus, String> {
    Ok(state.sync.lock().ok().and_then(|s| s.as_ref().and_then(|s| s.status.lock().ok().map(|x| x.clone()))).unwrap_or_default())
}

#[tauri::command]
pub async fn sync_now(state: tauri::State<'_, Db>) -> Result<(), String> {
    if let Some(s) = state.sync.lock().ok().as_ref().and_then(|s| s.as_ref()) {
        s.nudge.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    Ok(())
}

/// One kind of data the iPhone sends (sleep, workouts, steps, places): the newest sample this
/// device has, and how many arrived in the last 7 days.
#[derive(serde::Serialize)]
pub struct PhoneFeed {
    pub(crate) kind: String,
    pub(crate) latest: Option<i64>,
    week: i64,
}

/// Settings › Devices and sync: each paired phone with when it was last heard from, and how fresh
/// each kind of its data is on this device.
#[derive(serde::Serialize)]
pub struct PhoneFreshness {
    pub(crate) phones: Vec<myday::DeviceInfo>,
    pub(crate) feeds: Vec<PhoneFeed>,
}

/// The phones worth listing: a reinstall or re-pair gives the iPhone a new id and leaves the old
/// one behind (on Ayadi's Mac a ten-minute pairing from 21 Nov still showed as "last heard from
/// 21 Nov" beside the real phone). One silent for a week is left out while another has been heard
/// from this week; a lone phone always shows, however old, so a broken sync stays visible.
fn current_phones(mut phones: Vec<myday::DeviceInfo>, now: i64) -> Vec<myday::DeviceInfo> {
    let stale = now - 7 * 24 * 3600 * 1000;
    let newest = phones.iter().filter_map(|d| d.last_seen).max();
    if newest.is_some_and(|t| t > stale) {
        phones.retain(|d| d.last_seen.is_some_and(|t| t > stale));
    }
    phones.sort_by_key(|d| std::cmp::Reverse(d.last_seen));
    phones
}

pub fn phone_freshness_of(c: &rusqlite::Connection, now: i64) -> PhoneFreshness {
    let me = myday::device_id(c);
    let phones = current_phones(myday::devices(c).into_iter().filter(|d| d.id != me && d.kind != "mac").collect(), now);
    let week_ago = now - 7 * 24 * 3600 * 1000;
    let feeds = ["health.sleep", "health.workout", "health.steps", "place.visit"]
        .iter()
        .map(|k| {
            let (latest, week) = c
                .query_row(
                    "SELECT MAX(ended_at), SUM(CASE WHEN ended_at >= ?3 THEN 1 ELSE 0 END) FROM events WHERE kind = ?1 AND device_id != ?2",
                    rusqlite::params![k, me, week_ago],
                    |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or(0))),
                )
                .unwrap_or((None, 0));
            PhoneFeed { kind: k.to_string(), latest, week }
        })
        .collect();
    PhoneFreshness { phones, feeds }
}

#[tauri::command]
pub async fn phone_freshness(state: tauri::State<'_, Db>) -> Result<PhoneFreshness, String> {
    Ok(phone_freshness_of(&conn(&state)?, crate::capture::now_ms()))
}

/// Asks the paired iPhone to read Apple Health again for the past week and send it all. The ask
/// travels as a sync change; the phone acts on it the next time it syncs.
#[tauri::command]
pub async fn ask_phone_resend(state: tauri::State<'_, Db>) -> Result<(), String> {
    let c = conn(&state)?;
    sync::record(&c, "resend", None, &serde_json::json!({"what": "health", "days": 7}));
    if let Some(s) = state.sync.lock().ok().as_ref().and_then(|s| s.as_ref()) {
        s.nudge.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    Ok(())
}

#[tauri::command]
pub async fn pairing(state: tauri::State<'_, Db>) -> Result<sync::Pairing, String> {
    // A phone pairs over the local network, so this Mac starts listening now (not before).
    sync::open_lan();
    // The code also carries this Mac's Wi-Fi addresses, so the phone finds it even when Bonjour
    // is blocked.
    let port = state.sync.lock().ok().and_then(|s| s.as_ref().and_then(|s| s.status.lock().ok().and_then(|x| x.lan_port)));
    let addrs = port.map(|p| sync::lan_addrs().into_iter().map(|a| format!("{a}:{p}")).collect::<Vec<_>>().join(",")).unwrap_or_default();
    let name = format!("{}|{addrs}", myday::device_name());
    Ok(sync::pairing(&state.path, &name))
}

#[tauri::command]
pub async fn restore_phrase(state: tauri::State<'_, Db>, phrase: String) -> Result<String, String> {
    sync::restore(&state.path, &phrase)
}

/// Errors and warnings from the web view, into the app's log (visible in Console.app, the
/// simulator's console, and `devicectl ... --console`).
#[tauri::command]
pub fn client_log(level: String, message: String) {
    let message: String = message.chars().take(2000).collect();
    eprintln!("[myday-ui {level}] {message}");
}

/// Everything that went into a category, project, app or site, for a day or a range of days.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn breakdown(state: tauri::State<'_, Db>, start: i64, end: i64, category: Option<String>, project: Option<String>, app: Option<String>, domain: Option<String>) -> Result<Vec<myday::Entry>, String> {
    with_db(&state, move |c| {
        if cfg!(mobile) {
            // The phone has the Mac's entries for the 14 days it shares.
            let mut out: Vec<myday::Entry> = Vec::new();
            for d in (0..14).map(|i| myday::shift_date(&myday::today(), -i)) {
                let Ok((s, e)) = myday::day_bounds(&d) else { continue };
                if e <= start || s >= end {
                    continue;
                }
                if let Some((v, _)) = sync::snapshot(&c, &d) {
                    let entries: Vec<myday::Entry> = serde_json::from_value(v["entries"].clone()).unwrap_or_default();
                    out.extend(entries.into_iter().filter(|x| {
                        category.as_deref().is_none_or(|c| c == x.category)
                            && project.as_deref().is_none_or(|p| x.category == "work" && x.project.as_deref().unwrap_or("No project") == p)
                            && app.as_deref().is_none_or(|a| a == x.bundle_id)
                            && domain.as_deref().is_none_or(|d| x.domain.as_deref() == Some(d))
                    }));
                }
            }
            out.sort_by(|a, b| b.ms.cmp(&a.ms));
            return Ok(out);
        }
        myday::breakdown(&c, start, end, category.as_deref(), project.as_deref(), app.as_deref(), domain.as_deref()).map_err(|e| e.to_string())
    })
    .await
}

/// The rules, exclusions and projects: the Mac's own on the Mac, the Mac's last shared copy on
/// the phone.
#[tauri::command]
pub async fn rules_view(state: tauri::State<'_, Db>) -> Result<serde_json::Value, String> {
    let c = conn(&state)?;
    if cfg!(mobile) {
        return Ok(myday::setting(&c, "mac_config").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(serde_json::json!({})));
    }
    sync::config(&c).map_err(|e| e.to_string())
}

/// An edit for the Mac to apply: rules, exclusions, deleting time. On the phone it is sent; on
/// the Mac it is applied at once through the same path.
#[tauri::command]
pub async fn remote_op(state: tauri::State<'_, Db>, op: String, data: serde_json::Value) -> Result<(), String> {
    const OPS: &[&str] = &["category_rule_remove", "play_add", "play_remove", "project_rule_add", "project_rule_remove", "default_project", "exclude", "delete_time", "delete_windows"];
    if !OPS.contains(&op.as_str()) {
        return Err(format!("unknown change {op}"));
    }
    let c = conn(&state)?;
    let mut data = data;
    if let Some(o) = data.as_object_mut() {
        o.insert("op".into(), serde_json::json!(op));
    }
    sync::record(&c, "op", None, &data);
    nudge(&state);
    Ok(())
}

/// Renames a session; the name sticks through re-merges. On the phone it is sent to the Mac.
#[tauri::command]
pub async fn rename_card(state: tauri::State<'_, Db>, start: i64, end: i64, name: String) -> Result<(), String> {
    let c = conn(&state)?;
    myday::rename_card(&c, start, end, &name).map_err(|e| e.to_string())?;
    if cfg!(mobile) {
        sync::record(&c, "card_name", None, &serde_json::json!({"start": start, "end": end, "name": name}));
        let date = myday::date_of(start);
        if let Some((mut v, at)) = sync::snapshot(&c, &date) {
            if let Some(cards) = v.get_mut("day").and_then(|d| d.get_mut("cards")).and_then(|c| c.as_array_mut()) {
                for card in cards.iter_mut().filter(|k| k["start"].as_i64() == Some(start)) {
                    card["name"] = serde_json::json!(name);
                    card["name_source"] = serde_json::json!("user");
                }
            }
            let _ = c.execute("UPDATE day_snapshots SET json = ?2 WHERE date = ?1 AND at = ?3", rusqlite::params![date, v.to_string(), at]);
        }
        nudge(&state);
    }
    Ok(())
}

/// A number that changes whenever data from another device was applied; views poll it cheaply
/// and re-render when it moves.
#[tauri::command]
pub fn sync_version() -> u64 {
    sync::APPLIED.load(std::sync::atomic::Ordering::SeqCst)
}

/// Sites' real icons as data URLs, by domain (fetched once from each site, cached; the phone gets
/// them with the Mac's days).
#[tauri::command]
pub async fn site_icons(state: tauri::State<'_, Db>, domains: Vec<String>) -> Result<std::collections::HashMap<String, String>, String> {
    let mut out = std::collections::HashMap::new();
    if cfg!(mobile) {
        let c = conn(&state)?;
        for d in [myday::today(), myday::shift_date(&myday::today(), -1)] {
            if let Some((v, _)) = sync::snapshot(&c, &d) {
                if let Some(icons) = v["site_icons"].as_object() {
                    for dom in &domains {
                        if let Some(u) = icons.get(dom).and_then(|u| u.as_str()) {
                            out.entry(dom.clone()).or_insert_with(|| u.to_string());
                        }
                    }
                }
            }
        }
        return Ok(out);
    }
    let path = state.path.clone();
    let list: Vec<String> = domains.into_iter().take(80).collect();
    // "Fetch site icons" off (Settings, Privacy): only what is already on this computer.
    let fetch = myday::icons_may_fetch(&conn(&state)?);
    let found = tauri::async_runtime::spawn_blocking(move || myday::site_icons(&path, &list, fetch)).await.map_err(|e| e.to_string())?;
    out.extend(found);
    Ok(out)
}

#[cfg(test)]
mod phone_note_tests {
    use super::phone_notes;

    /// A phone showing a view from a Mac of before the chips: the view has no `sources`, and the
    /// phone's own notes still go on it without touching what the Mac sent.
    #[test]
    fn the_phone_adds_its_own_last_sync_to_any_macs_view() {
        let mut old = serde_json::json!({"date": "2026-12-08", "sorted_until": 5, "settle": [{"name": "Pocket iPhone", "at": 5}]});
        phone_notes(&mut old, None, Some(42));
        assert_eq!(old["phone_synced_at"], 42);
        assert_eq!(old["sorted_until"], 5);
        assert!(old.get("mac_unreachable").is_none() && old.get("sources").is_none());
        let mut new = serde_json::json!({"sorted_at": 7, "sources": [{"kind": "phone", "name": "Pocket iPhone", "at": 6}]});
        phone_notes(&mut new, Some("Can't reach your Mac".into()), None);
        assert_eq!(new["mac_unreachable"], "Can't reach your Mac");
        assert!(new.get("phone_synced_at").is_none());
        assert_eq!(new["sources"][0]["at"], 6);
    }
}

#[cfg(test)]
mod phone_list_tests {
    use super::current_phones;
    use crate::myday::DeviceInfo;

    fn phone(id: &str, last_seen: Option<i64>) -> DeviceInfo {
        DeviceInfo { id: id.into(), kind: "iphone".into(), name: "iPhone".into(), last_seen }
    }

    #[test]
    fn an_old_pairing_hides_behind_the_live_phone_but_a_lone_one_shows() {
        let day = 24 * 3600 * 1000;
        let now = 100 * day;
        let ids = |v: Vec<DeviceInfo>| v.into_iter().map(|d| d.id).collect::<Vec<_>>();
        assert_eq!(ids(current_phones(vec![phone("old", Some(84 * day)), phone("live", Some(now - 60_000))], now)), ["live"]);
        assert_eq!(ids(current_phones(vec![phone("old", Some(10 * day))], now)), ["old"]);
        assert_eq!(ids(current_phones(vec![phone("a", Some(now - day)), phone("b", Some(now - 6 * day))], now)), ["a", "b"]);
    }
}
