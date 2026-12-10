//! Before and after: labels every window of a MyDay database with the old engine (v2) and the
//! master model (v3) and writes a JSON report. Titles, apps, sites and accounts only: no message
//! content and no screen text reach the output.
//!
//! Run on a COPY of the database:
//!   MYDAY_DB=<copy> MYDAY_REPORT=<report.json> cargo test --lib matcher_report -- --ignored --nocapture

use std::collections::{BTreeMap, HashMap};

use myday_core::classifier::{Fix, Learner};
use myday_core::matcher_v3::EngineV3;
use myday_core::{Label, Labeled, Override, Window};
use rusqlite::{params, Connection};
use serde_json::{json, Value};

use crate::myday;

const MIN: f64 = 60_000.0;

fn mins(w: &Window) -> f64 {
    (w.end - w.start).max(0) as f64 / MIN
}

fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn tier(l: &Label) -> &'static str {
    if l.confidence >= Label::SURE {
        "sure"
    } else if l.confidence >= 0.6 {
        "fairly_sure"
    } else {
        "unsure"
    }
}

fn proj(l: &Label) -> String {
    if l.category == "work" {
        l.project.clone().unwrap_or_else(|| "(no project)".into())
    } else {
        "-".into()
    }
}

fn add(m: &mut BTreeMap<String, f64>, k: &str, v: f64) {
    *m.entry(k.to_string()).or_default() += v;
}

fn rounded(m: &BTreeMap<String, f64>) -> Value {
    json!(m
        .iter()
        .map(|(k, v)| (k.clone(), r2(*v)))
        .collect::<BTreeMap<_, _>>())
}

/// v2 exactly as `label_windows` does it, over windows already filled with their Claude threads.
fn label_v2(
    e: &myday_core::label::Engine,
    windows: &[Window],
    ov: &[Override],
    ai: &HashMap<i64, Label>,
) -> Vec<Label> {
    let near: Vec<_> = windows
        .iter()
        .map(|w| e.neighbour_project(w, windows))
        .collect();
    windows
        .iter()
        .zip(near)
        .map(|(w, near)| {
            let mid = w.start + (w.end - w.start) / 2;
            let edit = ov
                .iter()
                .rev()
                .find(|o| o.kind == "relabel" && o.start <= mid && o.end > mid);
            e.label_with(w, edit, ai.get(&w.id), near)
        })
        .collect()
}

struct Answer {
    created: i64,
    spans: Vec<(i64, i64, String, Option<String>)>,
}

fn fixes_without(conn: &Connection, skip_created: Option<i64>) -> Vec<Fix> {
    let rows: Vec<(Fix, i64)> = conn
        .prepare(
            "SELECT key, text, category, project, secs, created_at FROM fixes f
             WHERE (SELECT COUNT(*) FROM fixes g WHERE g.created_at = f.created_at AND IFNULL(g.project, '') = IFNULL(f.project, '')) <= 5
             ORDER BY created_at",
        )
        .unwrap()
        .query_map([], |r| Ok((Fix { key: r.get(0)?, text: r.get(1)?, category: r.get(2)?, project: r.get(3)?, secs: r.get(4)? }, r.get(5)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    rows.into_iter()
        .filter(|(_, c)| Some(*c) != skip_created)
        .map(|(f, _)| f)
        .collect()
}

#[test]
#[ignore]
fn matcher_report() {
    let path = std::env::var("MYDAY_DB").expect("MYDAY_DB (a COPY of the database)");
    let out = std::env::var("MYDAY_REPORT").unwrap_or_else(|_| "report.json".into());
    let conn = crate::store::open(std::path::Path::new(&path)).unwrap();
    let (lo, hi) = (i64::MIN / 2, i64::MAX / 2);

    let mut windows = myday::windows(&conn, lo, hi).unwrap();
    windows.sort_by_key(|w| w.start);
    myday::fill_claude_threads_with(&conn, &mut windows, true);
    let ov = myday::overrides(&conn, lo, hi).unwrap();
    let ai = myday::ai_labels(&conn, lo, hi).unwrap();
    let e2 = myday::engine(&conn).unwrap();
    let e3 = myday::engine_v3(&conn).unwrap();
    println!(
        "{} windows, {} overrides, {} ai labels",
        windows.len(),
        ov.len(),
        ai.len()
    );

    let t = std::time::Instant::now();
    let l2 = label_v2(&e2, &windows, &ov, &ai);
    println!("v2 labeled in {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let labeled3 = myday::label_windows_v3(&conn, &e3, windows.clone(), &ov, &ai).unwrap();
    let l3: Vec<Label> = labeled3.iter().map(|l: &Labeled| l.label.clone()).collect();
    println!("v3 labeled in {:?}", t.elapsed());

    // (a) minutes by category and project, per day and overall.
    let mut cat2: BTreeMap<String, f64> = BTreeMap::new();
    let mut cat3 = cat2.clone();
    let mut pro2 = cat2.clone();
    let mut pro3 = cat2.clone();
    let mut days: BTreeMap<String, [BTreeMap<String, f64>; 4]> = BTreeMap::new();
    // (c) certainty.
    let mut cert: BTreeMap<String, BTreeMap<&str, (u64, f64)>> = BTreeMap::new();
    let mut unsure3_work_no_project = 0.0;
    let mut unsure3_other = 0.0;
    // (b) changed groups.
    struct Group {
        app: String,
        bundle: String,
        title: String,
        site: Option<String>,
        account: Option<String>,
        minutes: f64,
        windows: u64,
        first: String,
        last: String,
        old: Label,
        new: Label,
    }
    let mut groups: HashMap<String, Group> = HashMap::new();
    let mut changed_min = 0.0;
    let mut changed_cat_min = 0.0;
    let mut total_min = 0.0;
    for (i, w) in windows.iter().enumerate() {
        let m = mins(w);
        total_min += m;
        let (a, b) = (&l2[i], &l3[i]);
        add(&mut cat2, &a.category, m);
        add(&mut cat3, &b.category, m);
        add(&mut pro2, &proj(a), m);
        add(&mut pro3, &proj(b), m);
        let d = days.entry(myday::date_of(w.start)).or_default();
        add(&mut d[0], &a.category, m);
        add(&mut d[1], &b.category, m);
        add(&mut d[2], &proj(a), m);
        add(&mut d[3], &proj(b), m);
        for (name, l) in [("v2", a), ("v3", b)] {
            let c = cert
                .entry(name.into())
                .or_default()
                .entry(tier(l))
                .or_default();
            c.0 += 1;
            c.1 += m;
        }
        if b.confidence < 0.6 {
            if b.category == "work" && b.project.is_none() {
                unsure3_work_no_project += m;
            } else {
                unsure3_other += m;
            }
        }
        if a.category != b.category || proj(a) != proj(b) {
            changed_min += m;
            if a.category != b.category {
                changed_cat_min += m;
            }
            let key = format!(
                "{}\u{1f}{}\u{1f}{:?}\u{1f}{:?}\u{1f}{}>{}\u{1f}{}>{}",
                w.bundle_id,
                w.title.as_deref().unwrap_or(""),
                w.domain,
                w.account,
                a.category,
                proj(a),
                b.category,
                proj(b)
            );
            let day = myday::date_of(w.start);
            let g = groups.entry(key).or_insert_with(|| Group {
                app: w.app_name.clone(),
                bundle: w.bundle_id.clone(),
                title: w.title.clone().unwrap_or_default(),
                site: w.domain.clone(),
                account: w.account.clone(),
                minutes: 0.0,
                windows: 0,
                first: day.clone(),
                last: day.clone(),
                old: a.clone(),
                new: b.clone(),
            });
            g.minutes += m;
            g.windows += 1;
            g.first = g.first.clone().min(day.clone());
            g.last = g.last.clone().max(day);
        }
    }
    let mut gl: Vec<Group> = groups.into_values().collect();
    gl.sort_by(|a, b| {
        b.minutes
            .partial_cmp(&a.minutes)
            .unwrap()
            .then(a.title.cmp(&b.title))
    });
    let label_json = |l: &Label, trace: bool| {
        let mut v = json!({"category": l.category, "project": l.project, "confidence": r2(l.confidence), "source": l.source, "why": l.why});
        if trace {
            v["trace"] = json!(l.trace);
        }
        v
    };
    let group_json: Vec<Value> = gl
        .iter()
        .enumerate()
        .map(|(i, g)| {
            json!({
                "id": format!("g{}", i + 1), "minutes": r2(g.minutes), "windows": g.windows, "app": g.app, "bundle_id": g.bundle, "title": g.title, "site": g.site, "account": g.account,
                "first_day": g.first, "last_day": g.last, "old": label_json(&g.old, false), "new": label_json(&g.new, true),
            })
        })
        .collect();

    // (d) Quick check answers: every fix_block call (Quick check and block fixes alike) leaves
    // window-level overrides sharing one created_at, next to fixes with the same moment.
    let mut by_created: BTreeMap<i64, Answer> = BTreeMap::new();
    for row in conn
        .prepare("SELECT created_at, started_at, ended_at, category, project FROM overrides WHERE kind = 'relabel' ORDER BY created_at")
        .unwrap()
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?, r.get::<_, Option<String>>(4)?)))
        .unwrap()
        .map(Result::unwrap)
    {
        by_created.entry(row.0).or_insert(Answer { created: row.0, spans: Vec::new() }).spans.push((row.1, row.2, row.3, row.4));
    }
    let mut ans_rows: Vec<Value> = Vec::new();
    let (mut tot, mut ok2c, mut ok3c, mut ok2f, mut ok3f) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut sure2, mut sure2ok, mut sure3, mut sure3ok) = (0.0, 0.0, 0.0, 0.0);
    let t = std::time::Instant::now();
    for a in by_created.values() {
        let covered: Vec<usize> = windows
            .iter()
            .enumerate()
            .filter(|(_, w)| {
                let mid = w.start + (w.end - w.start) / 2;
                mins(w) > 0.0 && a.spans.iter().any(|s| s.0 <= mid && s.1 > mid)
            })
            .map(|(i, _)| i)
            .collect();
        if covered.is_empty() {
            continue;
        }
        let (from, to) = (
            windows[covered[0]].start - 2 * 3_600_000,
            windows[*covered.last().unwrap()].end + 2 * 3_600_000,
        );
        let slice_ix: Vec<usize> = (0..windows.len())
            .filter(|&i| windows[i].end > from && windows[i].start < to)
            .collect();
        let mut slice: Vec<Window> = slice_ix.iter().map(|&i| windows[i].clone()).collect();
        myday::fill_claude_threads_with(&conn, &mut slice, false);
        let others: Vec<Override> = ov
            .iter()
            .filter(|o| {
                !a.spans.iter().any(|s| {
                    s.0 == o.start && s.1 == o.end && s.2 == o.category && s.3 == o.project
                })
            })
            .cloned()
            .collect();
        let learner = Learner::train(&fixes_without(&conn, Some(a.created)));
        let mut x2 = myday::engine(&conn).unwrap();
        x2.learner = learner.clone();
        let mut x3: EngineV3 = myday::build_engine_v3(&conn).unwrap();
        x3.engine.learner = learner;
        let s2 = label_v2(&x2, &slice, &others, &ai);
        let mut with_text = slice.clone();
        let s3 = myday::label_windows_v3(&conn, &x3, std::mem::take(&mut with_text), &others, &ai)
            .unwrap();
        let (mut m_tot, mut m2c, mut m3c, mut m2f, mut m3f) = (0.0, 0.0, 0.0, 0.0, 0.0);
        let mut sample: Option<Value> = None;
        for &ci in &covered {
            let w = &windows[ci];
            let pos = slice_ix.iter().position(|&x| x == ci).unwrap();
            let mid = w.start + (w.end - w.start) / 2;
            let truth = a.spans.iter().find(|s| s.0 <= mid && s.1 > mid).unwrap();
            let truth_p = if truth.2 == "work" {
                truth.3.clone()
            } else {
                None
            };
            let (p2, p3) = (&s2[pos], &s3[pos].label);
            let m = mins(w);
            m_tot += m;
            let c = |l: &Label| {
                (
                    l.category == truth.2,
                    l.category == truth.2 && (truth.2 != "work" || l.project == truth_p),
                )
            };
            let (c2, f2, c3, f3) = (c(p2).0, c(p2).1, c(p3).0, c(p3).1);
            m2c += m * c2 as u8 as f64;
            m3c += m * c3 as u8 as f64;
            m2f += m * f2 as u8 as f64;
            m3f += m * f3 as u8 as f64;
            if !p2.unsure() {
                sure2 += m;
                sure2ok += m * f2 as u8 as f64;
            }
            if !p3.unsure() {
                sure3 += m;
                sure3ok += m * f3 as u8 as f64;
            }
            if sample.is_none()
                || (f2 != f3
                    && sample
                        .as_ref()
                        .is_some_and(|s| s["v2_full_ok"] == s["v3_full_ok"]))
            {
                sample = Some(
                    json!({"app": w.app_name, "title": w.title, "site": w.domain, "account": w.account, "v2_full_ok": f2, "v3_full_ok": f3,
                    "v2": label_json(p2, false), "v3": label_json(p3, true)}),
                );
            }
        }
        tot += m_tot;
        ok2c += m2c;
        ok3c += m3c;
        ok2f += m2f;
        ok3f += m3f;
        ans_rows.push(json!({
            "answered_at": myday::date_of(a.created), "minutes": r2(m_tot), "windows": covered.len(),
            "truth": {"category": a.spans[0].2, "project": a.spans[0].3},
            "v2_category_ok_min": r2(m2c), "v3_category_ok_min": r2(m3c), "v2_full_ok_min": r2(m2f), "v3_full_ok_min": r2(m3f), "example": sample,
        }));
    }
    println!("answers scored in {:?}", t.elapsed());
    let pct = |a: f64, b: f64| if b > 0.0 { r2(100.0 * a / b) } else { 0.0 };
    let answers = json!({
        "found": !ans_rows.is_empty(),
        "source": "No separate Quick check log exists. Every Quick check answer goes through fix_block, which stores window overrides and fixes sharing one created_at; each such group is one answer (Quick check cards and block fixes are indistinguishable, so all are scored). Each answer is scored with its own override and its own fixes left out (the classifier is retrained without them and Claude threads do not take their project from the fixes); other edits, rules and fixes stay.",
        "answers": ans_rows.len(), "minutes": r2(tot),
        "accuracy_pct": {
            "category": {"v2": pct(ok2c, tot), "v3": pct(ok3c, tot)},
            "category_and_project": {"v2": pct(ok2f, tot), "v3": pct(ok3f, tot)},
            "only_when_sure": {"v2": {"sure_minutes": r2(sure2), "accuracy": pct(sure2ok, sure2)}, "v3": {"sure_minutes": r2(sure3), "accuracy": pct(sure3ok, sure3)}},
        },
        "per_answer": ans_rows,
    });

    let certj = Value::Object(
        cert.iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    Value::Object(
                        v.iter()
                            .map(|(t, (n, m))| {
                                (t.to_string(), json!({"windows": n, "minutes": r2(*m)}))
                            })
                            .collect(),
                    ),
                )
            })
            .collect(),
    );
    let day_json: Vec<Value> = days
        .iter()
        .map(|(d, x)| json!({"date": d, "category": {"v2": rounded(&x[0]), "v3": rounded(&x[1])}, "project": {"v2": rounded(&x[2]), "v3": rounded(&x[3])}}))
        .collect();
    let report = json!({
        "generated_for": "MyDay matcher v2 vs v3 (titles, apps, sites and accounts only)",
        "summary": {
            "windows": windows.len(), "minutes": r2(total_min), "changed_minutes": r2(changed_min), "changed_category_minutes": r2(changed_cat_min),
            "changed_groups": group_json.len(), "v3_unsure_minutes_work_without_project": r2(unsure3_work_no_project), "v3_unsure_minutes_other": r2(unsure3_other),
        },
        "minutes_by_category": {"v2": rounded(&cat2), "v3": rounded(&cat3)},
        "minutes_by_project": {"v2": rounded(&pro2), "v3": rounded(&pro3)},
        "per_day": day_json,
        "certainty": certj,
        "changed_groups": group_json,
        "quick_check_answers": answers,
        "notes": ["Learning is stored as play and Admin as other (no built-in Learning category).", "v3 never uses the default project, so work with no project evidence is unsure."],
    });
    std::fs::write(&out, serde_json::to_string_pretty(&report).unwrap()).unwrap();

    // review-input.json: the groups covering ~90% of changed minutes, at most 150.
    let mut acc = 0.0;
    let mut review: Vec<Value> = Vec::new();
    for (i, g) in gl.iter().enumerate() {
        if review.len() >= 150 || acc >= 0.9 * changed_min {
            break;
        }
        acc += g.minutes;
        let trace: Vec<String> = g
            .new
            .trace
            .iter()
            .filter(|t| t.rung != "class")
            .take(8)
            .map(|t| format!("{}: {}", t.rung, t.verdict))
            .collect();
        review.push(json!({
            "id": format!("g{}", i + 1), "minutes": r2(g.minutes), "app": g.app, "site": g.site, "title": g.title, "account": g.account,
            "old": {"cat": g.old.category, "project": g.old.project, "conf": r2(g.old.confidence), "why": g.old.why},
            "new": {"cat": g.new.category, "project": g.new.project, "conf": r2(g.new.confidence), "trace": trace.join(" | ")},
        }));
    }
    let review_path = std::path::Path::new(&out).with_file_name("review-input.json");
    std::fs::write(&review_path, serde_json::to_string_pretty(&review).unwrap()).unwrap();
    println!(
        "changed {:.0} of {:.0} min in {} groups; review-input has {} groups",
        changed_min,
        total_min,
        gl.len(),
        review.len()
    );
    let _ = params![];
}

#[cfg(test)]
mod wiring {
    use super::*;

    fn open_temp(name: &str) -> (Connection, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("myday-v3-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("myday.sqlite");
        let _ = std::fs::remove_file(&db);
        (crate::store::open(&db).unwrap(), dir)
    }

    #[test]
    fn v2_stays_selectable_and_the_setting_switches_to_v3_with_a_trace() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let t = 1_795_270_000_000;
        conn.execute(
            "INSERT INTO sessions (bundle_id, app_name, title, domain, account, started_at, ended_at) VALUES ('com.google.Chrome', 'Chrome', 'Cart', 'amazon.com', 'Ghaith (altavia.io)', ?1, ?2)",
            params![t, t + 20 * 60_000],
        )
        .unwrap();
        myday::set_setting(&conn, "matcher", "v2").unwrap();
        assert!(!myday::matcher_is_v3(&conn));
        let v2 = myday::labeled(&conn, t - 1, t + 3_600_000).unwrap();
        assert!(v2[0].label.trace.is_empty());
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "the app ships no accounts");
        myday::set_setting(&conn, "matcher", "v3").unwrap();
        let v3 = myday::labeled(&conn, t - 1, t + 3_600_000).unwrap();
        assert_eq!(v3[0].label.category, "play");
        assert!(!v3[0].label.trace.is_empty());
        assert!(v3[0].window.screen_text.is_none());
        assert!(serde_json::to_string(&v3[0].label)
            .unwrap()
            .contains("\"trace\""));
    }

    #[test]
    fn claude_account_rules_that_hold_the_uuid_read_by_name_and_stored_rows_stay() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        // The id Claude's files give the account, and the name the person gave it (the labels table).
        let uuid = "0000aaaa-1111-2222-3333-444455556666";
        crate::store::set_label(&conn, uuid, "Altavia").unwrap();
        conn.execute(
            "INSERT INTO clients (name, created_at) VALUES ('Altavia', 0)",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO rules (position, client_id, app, account, label, created_at) VALUES (1, (SELECT id FROM clients WHERE name='Altavia'), 'com.anthropic.claudefordesktop', ?1, 'Claude account Altavia', 0)", [uuid]).unwrap();
        let e = myday::engine_v3(&conn).unwrap();
        assert!(e
            .engine
            .rules
            .rules
            .iter()
            .any(|r| r.when.account.as_deref() == Some("Altavia")));
        let stored: String = conn
            .query_row("SELECT account FROM rules", [], |r| r.get(0))
            .unwrap();
        assert_eq!(stored, uuid);
        assert!(myday::engine(&conn).unwrap().rules.rules.iter().any(|r| r
            .when
            .account
            .as_deref()
            == Some(uuid)));
    }

    #[test]
    fn the_v3_engine_is_cached_until_rules_or_fixes_change() {
        let (conn, dir) = open_temp("cache");
        let a = myday::engine_v3(&conn).unwrap();
        let b = myday::engine_v3(&conn).unwrap();
        assert!(std::sync::Arc::ptr_eq(&a, &b));
        conn.execute(
            "INSERT INTO clients (name, created_at) VALUES ('Fresh', 1)",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO rules (position, client_id, domain, label, created_at) VALUES (9, (SELECT id FROM clients WHERE name='Fresh'), 'fresh.example', 'fresh', 1)", []).unwrap();
        let c = myday::engine_v3(&conn).unwrap();
        assert!(!std::sync::Arc::ptr_eq(&a, &c));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn two_databases_keep_their_own_cached_engine() {
        // A second database (another test, the dev API's sandbox copy) never evicts the first one's
        // engine: the cache holds one engine per file.
        let (one, d1) = open_temp("cache-one");
        let (two, d2) = open_temp("cache-two");
        let a = myday::engine_v3(&one).unwrap();
        let _ = myday::engine_v3(&two).unwrap();
        let b = myday::engine_v3(&one).unwrap();
        assert!(std::sync::Arc::ptr_eq(&a, &b));
        let _ = std::fs::remove_dir_all(d1);
        let _ = std::fs::remove_dir_all(d2);
    }

    #[test]
    fn a_claude_thread_takes_its_project_from_the_thread_list_without_a_prefilled_project() {
        let (conn, dir) = open_temp("threads");
        std::fs::write(
            dir.join("claude-threads.json"),
            r#"{"Design the master classification model": "MyDay"}"#,
        )
        .unwrap();
        conn.execute(
            "INSERT INTO clients (name, created_at) VALUES ('MyDay', 0)",
            [],
        )
        .unwrap();
        let t = 1_795_270_000_000;
        conn.execute(
            "INSERT INTO sessions (bundle_id, app_name, title, account, started_at, ended_at) VALUES ('com.anthropic.claudefordesktop', 'Claude', 'Thread: Design the master classification model', 'Personal', ?1, ?2)",
            params![t, t + 10 * 60_000],
        )
        .unwrap();
        myday::set_setting(&conn, "matcher", "v3").unwrap();
        let l = myday::labeled(&conn, t - 1, t + 3_600_000).unwrap();
        assert_eq!(
            (l[0].label.category.as_str(), l[0].label.project.as_deref()),
            ("work", Some("MyDay"))
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unknown_accounts_are_recorded_as_unknown_and_not_asked() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let t = 1_795_270_000_000;
        conn.execute("INSERT INTO sessions (bundle_id, app_name, title, domain, account, started_at, ended_at) VALUES ('com.google.Chrome', 'Chrome', 'x', 'example.org', 'Somebody New', ?1, ?2)", params![t, t + 60_000]).unwrap();
        myday::set_setting(&conn, "matcher", "v3").unwrap();
        myday::labeled(&conn, t - 1, t + 3_600_000).unwrap();
        let (kind, asked): (String, i64) = conn
            .query_row(
                "SELECT kind, asked FROM accounts WHERE pattern = 'somebody new'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((kind.as_str(), asked), ("unknown", 0));
    }
}

/// Dumps for checking labels by hand, run on a COPY of the database (`MYDAY_DB=<copy>`). Each one
/// writes real window titles, so it only writes where `MYDAY_DUMP` says, outside the repo.
#[cfg(test)]
mod dumps {
    use super::*;

    /// Where a dump goes: MYDAY_DUMP, which must be set and must be outside the repo. A dump holds
    /// real window titles, sites and accounts, so it never defaults to a path git could pick up.
    fn dump_path() -> std::path::PathBuf {
        let out = std::path::PathBuf::from(std::env::var("MYDAY_DUMP").expect("MYDAY_DUMP (a file OUTSIDE the repo: the dump holds real window titles)"));
        let abs = if out.is_absolute() { out.clone() } else { std::env::current_dir().unwrap().join(&out) };
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        assert!(!abs.starts_with(&repo), "MYDAY_DUMP must be outside the repo ({})", repo.display());
        out
    }

    /// Dumps every window with its v2 and v3 label (full-history context) to MYDAY_DUMP, for
    /// scoring hand-checked cards. Titles, apps, sites and accounts only.
    #[test]
    #[ignore]
    fn matcher_dump_windows() {
        let path = std::env::var("MYDAY_DB").expect("MYDAY_DB (a COPY of the database)");
        let out = dump_path();
        let conn = crate::store::open(std::path::Path::new(&path)).unwrap();
        let (lo, hi) = (i64::MIN / 2, i64::MAX / 2);
        let mut windows = myday::windows(&conn, lo, hi).unwrap();
        windows.sort_by_key(|w| w.start);
        myday::fill_claude_threads_with(&conn, &mut windows, true);
        let ov = myday::overrides(&conn, lo, hi).unwrap();
        let ai = myday::ai_labels(&conn, lo, hi).unwrap();
        let e2 = myday::engine(&conn).unwrap();
        let e3 = myday::engine_v3(&conn).unwrap();
        let l2 = label_v2(&e2, &windows, &ov, &ai);
        let l3 = myday::label_windows_v3(&conn, &e3, windows.clone(), &ov, &ai).unwrap();
        let lj = |l: &Label| json!({"category": l.category, "project": l.project, "confidence": r2(l.confidence), "tier": tier(l), "why": l.why});
        let rows: Vec<Value> = windows
            .iter()
            .enumerate()
            .map(|(i, w)| {
                json!({"id": w.id, "start": w.start, "end": w.end, "minutes": r2(mins(w)), "app": w.app_name, "title": w.title, "domain": w.domain, "folder": w.project, "account": w.account, "v2": lj(&l2[i]), "v3": lj(&l3[i].label)})
            })
            .collect();
        std::fs::write(out, serde_json::to_string(&rows).unwrap()).unwrap();
    }

    /// Like `matcher_dump_windows`, plus the v3 trace, class, people flag and account kind, for
    /// building model-check decks. Titles, apps, sites, folders and accounts only.
    #[test]
    #[ignore]
    fn matcher_dump_deck() {
        let path = std::env::var("MYDAY_DB").expect("MYDAY_DB (a COPY of the database)");
        let out = dump_path();
        let conn = crate::store::open(std::path::Path::new(&path)).unwrap();
        let (lo, hi) = (i64::MIN / 2, i64::MAX / 2);
        let mut windows = myday::windows(&conn, lo, hi).unwrap();
        windows.sort_by_key(|w| w.start);
        myday::fill_claude_threads_with(&conn, &mut windows, true);
        let ov = myday::overrides(&conn, lo, hi).unwrap();
        let ai = myday::ai_labels(&conn, lo, hi).unwrap();
        let e3 = myday::engine_v3(&conn).unwrap();
        let l3 = myday::label_windows_v3(&conn, &e3, windows.clone(), &ov, &ai).unwrap();
        let catalog = myday_core::catalog::Catalog::shipped();
        let rows: Vec<Value> = windows
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let l = &l3[i].label;
                let dedicated = e3.accounts.find(w).and_then(|a| a.dedicated.clone());
                json!({"id": w.id, "start": w.start, "end": w.end, "minutes": r2(mins(w)), "app": w.app_name, "bundle": w.bundle_id, "title": w.title, "domain": w.domain, "folder": w.project, "account": w.account, "dedicated": dedicated, "people": catalog.people(w),
                    "v3": {"category": l.category, "project": l.project, "confidence": r2(l.confidence), "tier": tier(l), "why": l.why, "trace": l.trace.iter().map(|t| json!({"rung": t.rung, "verdict": t.verdict, "evidence": t.evidence})).collect::<Vec<_>>()}})
            })
            .collect();
        std::fs::write(out, serde_json::to_string(&rows).unwrap()).unwrap();
    }

    /// Prints the Claude panel project rows (after the merge) for a day to stdout, on a COPY of the
    /// database. MYDAY_DB, MYDAY_FROM and MYDAY_TO are epoch milliseconds. MYDAY_LINK optionally
    /// links "claude project=repo folder" first (use only on a scratch copy).
    #[test]
    #[ignore]
    fn panel_rows_dump() {
        let path = std::env::var("MYDAY_DB").expect("MYDAY_DB (a COPY of the database)");
        let from: i64 = std::env::var("MYDAY_FROM").unwrap().parse().unwrap();
        let to: i64 = std::env::var("MYDAY_TO").unwrap().parse().unwrap();
        let conn = crate::store::open(std::path::Path::new(&path)).unwrap();
        if let Ok(l) = std::env::var("MYDAY_LINK") {
            let (name, repo) = l.split_once('=').unwrap();
            myday::link_claude_project(&conn, name, repo).unwrap();
        }
        let s = crate::store::summary(&conn, from, to, 1, None, None, None).unwrap();
        for t in &s.projects {
            println!("PANEL {} | {} | {} min", t.name, t.key, (t.ms as f64 / 60000.0 * 10.0).round() / 10.0);
        }
    }
}
