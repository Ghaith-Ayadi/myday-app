use super::*;

const M: i64 = 60_000;
const H: i64 = 3_600_000;

struct Fake {
    spans: Vec<Span>,
    chrome: Vec<Visit>,
    safari: Vec<Visit>,
    cal: Vec<CalEvent>,
    traces: Traces,
}

fn clip(s: &Span, from: i64, to: i64) -> Option<Span> {
    let (a, b) = (s.start.max(from), s.end.min(to));
    (b > a).then(|| Span { start: a, end: b, bundle: s.bundle.clone(), evidence: s.evidence.clone(), clipped_start: s.clipped_start || a > s.start })
}

impl Sources for Fake {
    fn mac_spans(&mut self, from: i64, to: i64) -> Vec<Span> {
        self.spans.iter().filter_map(|s| clip(s, from, to)).collect()
    }
    fn chrome_visits(&mut self, from: i64, to: i64) -> Vec<Visit> {
        self.chrome.iter().filter(|v| v.at >= from && v.at < to).cloned().collect()
    }
    fn safari_visits(&mut self, from: i64, to: i64) -> Vec<Visit> {
        self.safari.iter().filter(|v| v.at >= from && v.at < to).cloned().collect()
    }
    fn calendar(&mut self, from: i64, to: i64) -> Vec<CalEvent> {
        self.cal.iter().filter(|e| e.end > from && e.start < to).cloned().collect()
    }
    fn traces(&self) -> &Traces {
        &self.traces
    }
}

fn span(start: i64, end: i64, bundle: &str) -> Span {
    Span { start, end, bundle: bundle.into(), evidence: vec![], clipped_start: false }
}

fn visit(at: i64, url: &str, account: Option<&str>) -> Visit {
    Visit { at, title: Some(format!("Page {url}")), url: format!("https://{url}/x"), account: account.map(String::from) }
}

type Table = Vec<(String, i64, i64, Option<String>, Option<String>, Option<String>, Option<String>, String)>;

fn table(c: &Connection) -> Table {
    c.prepare("SELECT bundle_id, started_at, ended_at, title, domain, project, account, backfill_key FROM sessions WHERE estimated = 1 ORDER BY started_at, bundle_id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn setup() -> (Connection, i64, Fake) {
    let conn = Connection::open_in_memory().unwrap();
    crate::store::open_conn(&conn).unwrap();
    // Tracked time starts at T: 2026-11-20 12:00 local.
    let t = myday::day_bounds("2026-11-20").unwrap().0 + 12 * H;
    for (a, b) in [(t, t + H), (t + 2 * H, t + 3 * H)] {
        conn.execute("INSERT INTO sessions (bundle_id, app_name, started_at, ended_at, device_id) VALUES ('com.apple.Terminal', 'Terminal', ?1, ?2, '')", params![a, b]).unwrap();
    }
    let day = |d: i64| myday::day_bounds(&myday::shift_date("2026-11-20", d)).unwrap().0;
    let mut spans = Vec::new();
    for d in -5..=0 {
        let s = day(d);
        spans.push(span(s + 9 * H, s + 10 * H + 30 * M, "com.google.Chrome"));
        spans.push(span(s + 10 * H + 30 * M, s + 11 * H + 30 * M, "com.apple.Terminal"));
        spans.push(span(s + 13 * H, s + 13 * H + 20 * M, "com.apple.Safari"));
        spans.push(span(s + 14 * H, s + 14 * H + 10 * M, "com.apple.loginwindow"));
    }
    // A span running across T, and one entirely after it: neither may leave a row at or after T.
    let mut crossing = span(t - 30 * M, t + 30 * M, "com.tinyspeck.slackmacgap");
    crossing.evidence = vec![t - 5 * M, t + 10 * M];
    spans.push(crossing);
    spans.push(span(t + 3 * H, t + 4 * H, "com.tinyspeck.slackmacgap"));
    let mut chrome = Vec::new();
    for d in -5..=0 {
        let s = day(d);
        for i in 0..6 {
            chrome.push(visit(s + 9 * H + i * 12 * M + 7 * 1000, &format!("site{i}.com"), Some("PNCR")));
        }
    }
    let safari = (-5..=0).map(|d| visit(day(d) + 13 * H + 2 * M, "news.com", None)).collect();
    let cal = vec![
        CalEvent { title: "Standup".into(), start: day(-1) + 12 * H + 30 * M, end: day(-1) + 13 * H + 30 * M },
        CalEvent { title: "Covered".into(), start: day(-2) + 9 * H + M, end: day(-2) + 9 * H + 6 * M },
    ];
    let mut traces = Traces::default();
    for d in -5..=0 {
        for m in 0..30 {
            traces.add_claude("/work/repo", Some("git@x:repo.git".into()), day(d) + 10 * H + 31 * M + m * M);
        }
    }
    (conn, t, Fake { spans, chrome, safari, cal, traces })
}

#[test]
fn a_run_twice_gives_the_same_rows_and_never_touches_tracked_time() {
    let (conn, t, mut src) = setup();
    let tracked_before: i64 = conn.query_row("SELECT COUNT(*) FROM sessions WHERE estimated = 0", [], |r| r.get(0)).unwrap();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(i64, i64)>::new()));
    let log = seen.clone();
    let opts = Opts { on_day: Some(Box::new(move |s| log.lock().unwrap().push((s.days_done, s.days_total)))), ..Default::default() };
    let first = run_with(&conn, &opts, &mut src).unwrap();
    assert_eq!(first.state, "done");
    assert_eq!(first.range_end, Some(t));
    assert_eq!(first.days_total, first.done_dates.len() as i64);
    assert_eq!(first.done_dates[0], "2026-11-20", "newest day first");
    assert!(first.counts.windows_written > 20, "{:?}", first.counts);
    assert_eq!(first.counts.claude, 30 * 6);
    // Progress was reported after each day, rising.
    let progress = seen.lock().unwrap().clone();
    assert!(progress.windows(2).all(|w| w[0].0 <= w[1].0));
    assert_eq!(progress.last().unwrap().0, first.days_total);

    let one = table(&conn);
    let second = run_with(&conn, &opts, &mut src).unwrap();
    assert_eq!(second.counts.windows_written, first.counts.windows_written);
    let two = table(&conn);
    assert_eq!(one, two, "identical row set after a second run");
    assert!(one.len() as i64 == first.counts.windows_written);
    let mut keys: Vec<&String> = one.iter().map(|r| &r.7).collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), one.len(), "no duplicate keys");

    // Nothing at or after T, tracked rows untouched, and no overlaps anywhere.
    assert!(one.iter().all(|r| r.2 <= t), "estimated rows end before the first tracked moment");
    let tracked_after: i64 = conn.query_row("SELECT COUNT(*) FROM sessions WHERE estimated = 0", [], |r| r.get(0)).unwrap();
    assert_eq!(tracked_before, tracked_after);
    let mut all: Vec<(i64, i64)> = conn.prepare("SELECT started_at, ended_at FROM sessions ORDER BY started_at").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect();
    all.sort();
    assert!(all.windows(2).all(|w| w[0].1 <= w[1].0), "no overlaps: {:?}", all.windows(2).find(|w| w[0].1 > w[1].0));
    // Slack's crossing span stopped at T; its post-T twin is absent.
    assert!(one.iter().any(|r| r.0 == "com.tinyspeck.slackmacgap" && r.2 == t));
    // The lock screen is not an app.
    assert!(one.iter().all(|r| r.0 != "com.apple.loginwindow"));
}

#[test]
fn a_rerun_also_replaces_unkeyed_estimated_rows_of_a_day() {
    let (conn, _t, mut src) = setup();
    run_with(&conn, &Opts::default(), &mut src).unwrap();
    let d = myday::day_bounds("2026-11-18").unwrap().0 + 20 * H;
    // What a split in delete_time leaves behind: estimated, no key.
    conn.execute("INSERT INTO sessions (bundle_id, app_name, started_at, ended_at, device_id, estimated) VALUES ('x.y', 'X', ?1, ?2, ?3, 1)", params![d, d + M, myday::device_id(&conn)]).unwrap();
    let count = || -> i64 { conn.query_row("SELECT COUNT(*) FROM sessions WHERE estimated = 1", [], |r| r.get(0)).unwrap() };
    let before = count();
    run_with(&conn, &Opts::default(), &mut src).unwrap();
    assert_eq!(count(), before - 1, "the unkeyed estimated row was replaced");
}

#[test]
fn rows_carry_the_estimate_flag_device_pages_projects_and_calendar_gaps() {
    let (conn, _t, mut src) = setup();
    run_with(&conn, &Opts::default(), &mut src).unwrap();
    let me = myday::device_id(&conn);
    let wrong: i64 = conn.query_row("SELECT COUNT(*) FROM sessions WHERE estimated = 1 AND (device_id != ?1 OR backfill_key IS NULL)", [&me], |r| r.get(0)).unwrap();
    assert_eq!(wrong, 0);
    // Chrome pages, with the profile as account and the domain.
    let (n, acct): (i64, Option<String>) = conn.query_row("SELECT COUNT(*), MAX(account) FROM sessions WHERE estimated = 1 AND bundle_id = 'com.google.Chrome' AND domain = 'site0.com'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert!(n >= 5);
    assert_eq!(acct.as_deref(), Some("PNCR"));
    // Terminal time next to Claude activity is placed in that repo, with its remote.
    let (project, remote): (Option<String>, Option<String>) =
        conn.query_row("SELECT project, git_remote FROM sessions WHERE estimated = 1 AND bundle_id = 'com.apple.Terminal' AND project IS NOT NULL LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((project.as_deref(), remote.as_deref()), (Some("/work/repo"), Some("git@x:repo.git")));
    // The calendar event nothing covered is a window; the covered one is not.
    let standup: i64 = conn.query_row("SELECT COUNT(*) FROM sessions WHERE estimated = 1 AND bundle_id = 'com.apple.iCal' AND title = 'Standup'", [], |r| r.get(0)).unwrap();
    assert!(standup >= 1);
    let covered: i64 = conn.query_row("SELECT COUNT(*) FROM sessions WHERE estimated = 1 AND title = 'Covered'", [], |r| r.get(0)).unwrap();
    assert_eq!(covered, 0);
}

#[test]
fn the_install_moment_is_kept_and_an_explicit_range_skips_the_tracked_check() {
    let (conn, t, mut src) = setup();
    run_with(&conn, &Opts::default(), &mut src).unwrap();
    assert_eq!(myday::setting(&conn, "installed_at"), Some(t.to_string()));
    // A range past the tracked rows is honored as given (the comparison tool deletes tracked time first).
    let (s, e) = (myday::day_bounds("2026-11-19").unwrap().0, myday::day_bounds("2026-11-21").unwrap().0);
    let status = run_with(&conn, &Opts { range: Some((s, e)), ..Default::default() }, &mut src).unwrap();
    assert_eq!(status.range_end, Some(e));
    assert_eq!(status.days_total, 2);
}

#[test]
fn a_day_reports_its_estimated_time_and_marks_mostly_estimated_segments() {
    let conn = Connection::open_in_memory().unwrap();
    crate::store::open_conn(&conn).unwrap();
    let day = myday::day_bounds("2026-11-10").unwrap().0;
    let add = |bundle: &str, start: i64, end: i64, estimated: i64| {
        conn.execute("INSERT INTO sessions (bundle_id, app_name, started_at, ended_at, estimated) VALUES (?1, 'App', ?2, ?3, ?4)", params![bundle, start, end, estimated]).unwrap();
    };
    add("com.apple.Terminal", day + 9 * H, day + 10 * H, 1);
    add("com.apple.Terminal", day + 15 * H, day + 16 * H, 0);
    let now = day + 3 * 24 * H;
    let v = myday::build_day(&conn, "2026-11-10", now).unwrap();
    assert_eq!(v.estimated_ms, H);
    let est: Vec<(i64, bool)> = v.day.ribbon.iter().filter(|s| s.category != "sleep" && s.start >= day + 9 * H && s.end <= day + 16 * H).map(|s| (s.start, s.estimated)).collect();
    assert!(est.iter().any(|(_, e)| *e), "{est:?}");
    assert!(est.iter().any(|(_, e)| !*e), "{est:?}");
    let week = myday::build_week(&conn, "2026-11-10", now).unwrap();
    assert_eq!(week.iter().find(|d| d.date == "2026-11-10").unwrap().estimated_ms, H);
    let d = myday::block_detail(&conn, day + 9 * H, day + 10 * H, std::path::Path::new("/nonexistent")).unwrap();
    assert!(d.windows.iter().all(|w| w.estimated));
}

// Real runs, by hand, against a COPY of the database:
//   MYDAY_DB=<copy> MYDAY_INSTALL_AT=<ms> cargo test real_backfill -- --ignored --nocapture
// They need Full Disk Access (Biome, browser history, Calendar). Never point them at the live file.

fn real_db() -> std::path::PathBuf {
    let path = std::path::PathBuf::from(std::env::var("MYDAY_DB").expect("MYDAY_DB (a copy of the database)"));
    let live = crate::store::default_path().with_file_name("myday.sqlite");
    assert_ne!(std::fs::canonicalize(&path).unwrap_or(path.clone()), std::fs::canonicalize(&live).unwrap_or(live), "refusing to run on the live database; use a copy");
    path
}

#[test]
#[ignore]
fn real_backfill() {
    let conn = crate::store::open(&real_db()).unwrap();
    let installed_at: i64 = std::env::var("MYDAY_INSTALL_AT").expect("MYDAY_INSTALL_AT in ms").parse().unwrap();
    let t0 = std::time::Instant::now();
    let opts = Opts { installed_at: Some(installed_at), import_iphone: false, on_day: Some(Box::new(|s| println!("day {}/{} {:?}", s.days_done, s.days_total, s.done_dates.last()))), ..Default::default() };
    let s = run_once(&conn, &opts).unwrap();
    println!("state {} range {} .. {}", s.state, myday::date_of(s.range_start.unwrap()), s.range_end.map(myday::date_of).unwrap());
    println!("days {}/{}", s.days_done, s.days_total);
    println!("counts {:?}", s.counts);
    println!("runtime {:.1}s", t0.elapsed().as_secs_f64());
    let (n, ms): (i64, i64) = conn.query_row("SELECT COUNT(*), COALESCE(SUM(ended_at - started_at), 0) FROM sessions WHERE estimated = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    println!("estimated rows {n}, {} h", ms / 3_600_000);
    for (bundle, mins) in conn
        .prepare("SELECT bundle_id, SUM(ended_at - started_at) / 60000 FROM sessions WHERE estimated = 1 GROUP BY 1 ORDER BY 2 DESC LIMIT 8")
        .unwrap()
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .unwrap()
        .flatten()
    {
        println!("  {bundle}: {mins} min");
    }
    let with_project: i64 = conn.query_row("SELECT COUNT(*) FROM sessions WHERE estimated = 1 AND project IS NOT NULL", [], |r| r.get(0)).unwrap();
    println!("estimated rows with a project {with_project}");
}

/// Per-day comparison of what the backfill makes against what was tracked, for days that have both.
/// `MYDAY_DB=<copy> MYDAY_COMPARE_FROM=2026-11-19 MYDAY_COMPARE_TO=2026-11-24 cargo test real_backfill_compare -- --ignored --nocapture`
#[test]
#[ignore]
fn real_backfill_compare() {
    use std::collections::BTreeMap;
    let conn = crate::store::open(&real_db()).unwrap();
    let from = std::env::var("MYDAY_COMPARE_FROM").unwrap();
    let to = std::env::var("MYDAY_COMPARE_TO").unwrap();
    let now = crate::capture::now_ms();
    let dates: Vec<String> = {
        let mut d = from.clone();
        let mut v = Vec::new();
        while d <= to {
            v.push(d.clone());
            d = myday::shift_date(&d, 1);
        }
        v
    };
    // Minutes per category and per project for each day, from the built day view.
    let measure = |conn: &Connection| -> BTreeMap<String, BTreeMap<String, i64>> {
        let mut out = BTreeMap::new();
        for d in &dates {
            let v = myday::build_day(conn, d, now).unwrap();
            let mut m = BTreeMap::new();
            for t in &v.day.totals {
                m.insert(format!("category {}", t.key), t.ms / 60_000);
            }
            for p in &v.day.projects {
                m.insert(format!("project {}", p.key), p.ms / 60_000);
            }
            out.insert(d.clone(), m);
        }
        out
    };
    let tracked = measure(&conn);
    let (range_start, range_end) = (myday::day_bounds(&from).unwrap().0, myday::day_bounds(&myday::shift_date(&to, 1)).unwrap().0);
    let removed: i64 = conn.query_row("SELECT COUNT(*) FROM sessions WHERE estimated = 0 AND ended_at > ?1 AND started_at < ?2", params![range_start, range_end], |r| r.get(0)).unwrap();
    conn.execute("DELETE FROM sessions WHERE estimated = 0 AND ended_at > ?1 AND started_at < ?2", params![range_start, range_end]).unwrap();
    conn.execute("DELETE FROM breaks WHERE ended_at > ?1 AND started_at < ?2", params![range_start, range_end]).unwrap();
    println!("removed {removed} tracked rows in {from}..{to} from the copy");
    let installed_at = range_start;
    let status = run_once(&conn, &Opts { installed_at: Some(installed_at), range: Some((range_start, range_end.min(now))), ..Default::default() }).unwrap();
    println!("backfill {:?}", status.counts);
    let estimated = measure(&conn);
    let (mut total_t, mut total_e): (BTreeMap<String, i64>, BTreeMap<String, i64>) = Default::default();
    for d in &dates {
        println!("\n{d}\n{:<40} {:>8} {:>8} {:>8}", "category / project", "tracked", "estimated", "diff");
        let (t, e) = (&tracked[d], &estimated[d]);
        let keys: std::collections::BTreeSet<&String> = t.keys().chain(e.keys()).collect();
        for k in keys {
            let (a, b) = (*t.get(k).unwrap_or(&0), *e.get(k).unwrap_or(&0));
            *total_t.entry(k.clone()).or_default() += a;
            *total_e.entry(k.clone()).or_default() += b;
            if a != 0 || b != 0 {
                println!("{k:<40} {a:>8} {b:>8} {:>+8}", b - a);
            }
        }
    }
    println!("\ntotal\n{:<40} {:>8} {:>8} {:>8}", "category / project", "tracked", "estimated", "diff");
    for (k, a) in &total_t {
        let b = total_e.get(k).copied().unwrap_or(0);
        if *a != 0 || b != 0 {
            println!("{k:<40} {a:>8} {b:>8} {:>+8}", b - a);
        }
    }
}


#[test]
fn set_up_before_the_import_means_it_is_offered_not_run() {
    let c = rusqlite::Connection::open_in_memory().unwrap();
    crate::store::open_conn(&c).unwrap();
    // A new install: not onboarded yet at the first launch with the import.
    assert_eq!(super::mode(&c), "auto");
    let c = rusqlite::Connection::open_in_memory().unwrap();
    crate::store::open_conn(&c).unwrap();
    crate::myday::set_setting(&c, "onboarded", "1").unwrap();
    assert_eq!(super::mode(&c), "offer");
    // Decided once: finishing onboarding later does not change it.
    assert_eq!(super::mode(&c), "offer");
    crate::myday::set_setting(&c, super::MODE, "auto").unwrap();
    assert_eq!(super::mode(&c), "auto");
}
