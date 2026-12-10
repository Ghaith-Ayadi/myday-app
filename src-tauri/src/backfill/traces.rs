//! Work traces: hints about which project a stretch of Terminal, editor or Claude time belonged to,
//! and Calendar events. Nothing here is a window by itself except the Calendar.
//!
//! Privacy: from Claude Code's session files only the time and the folder of each line are
//! deserialized; message content is never kept, looked at or logged. Git is asked only for commit
//! times.

use std::collections::{BTreeSet, HashMap};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Command;

use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;

use super::browser::{ms_to_safari, safari_to_ms};

const MIN: i64 = 60_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Repo {
    pub path: String,
    pub remote: Option<String>,
}

/// Where work happened, by minute (Claude Code) and by commit.
#[derive(Debug, Default)]
pub struct Traces {
    pub repos: Vec<Repo>,
    claude: Vec<BTreeSet<i64>>,
    git: Vec<Vec<i64>>,
    /// Claude Code lines and commits seen in range, for the status counts.
    pub claude_count: i64,
    pub git_count: i64,
}

impl Traces {
    fn repo_index(&mut self, path: &str, remote: Option<String>) -> usize {
        if let Some(i) = self.repos.iter().position(|r| r.path == path) {
            return i;
        }
        self.repos.push(Repo { path: path.to_string(), remote });
        self.claude.push(BTreeSet::new());
        self.git.push(Vec::new());
        self.repos.len() - 1
    }

    pub fn add_claude(&mut self, path: &str, remote: Option<String>, at: i64) {
        let i = self.repo_index(path, remote);
        self.claude[i].insert(at.div_euclid(MIN));
        self.claude_count += 1;
    }

    pub fn add_commit(&mut self, path: &str, remote: Option<String>, at: i64) {
        let i = self.repo_index(path, remote);
        self.git[i].push(at);
        self.git_count += 1;
    }

    /// Commit times inside `[a, b)`: signs that you were at the keyboard.
    pub fn commits(&self, a: i64, b: i64) -> Vec<i64> {
        let mut v: Vec<i64> = self.git.iter().flatten().copied().filter(|t| *t >= a && *t < b).collect();
        v.sort();
        v
    }

    /// The repo for the stretch `[a, b)`: most Claude Code activity inside it, else within ten
    /// minutes of it, else a commit within fifteen minutes (the nearest).
    pub fn pick(&self, a: i64, b: i64) -> Option<&Repo> {
        let best = |pad: i64| {
            let (lo, hi) = ((a - pad).div_euclid(MIN), (b + pad - 1).div_euclid(MIN));
            self.claude.iter().enumerate().map(|(i, s)| (i, s.range(lo..=hi).count())).filter(|(_, n)| *n > 0).max_by_key(|(i, n)| (*n, std::cmp::Reverse(*i)))
        };
        if let Some((i, _)) = best(0).or_else(|| best(10 * MIN)) {
            return self.repos.get(i);
        }
        let dist = |t: i64| if t < a { a - t } else if t >= b { t - b + 1 } else { 0 };
        self.git
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.iter().map(|t| dist(*t)).min().map(|d| (i, d)))
            .filter(|(_, d)| *d <= 15 * MIN)
            .min_by_key(|(i, d)| (*d, *i))
            .and_then(|(i, _)| self.repos.get(i))
    }
}

#[derive(Deserialize)]
struct Line {
    timestamp: Option<String>,
    cwd: Option<String>,
}

/// The git root at or above `dir` (a `.git` folder, or the file a linked worktree has).
pub fn git_root(dir: &Path) -> Option<PathBuf> {
    let mut d = Some(dir);
    while let Some(p) = d {
        if p.join(".git").exists() {
            return Some(p.to_path_buf());
        }
        d = p.parent();
    }
    None
}

/// A remote URL without credentials: `https://user:token@host/x` becomes `https://host/x`.
pub fn strip_userinfo(url: &str) -> String {
    if let Some(i) = url.find("://") {
        let (scheme, rest) = url.split_at(i + 3);
        let host_end = rest.find('/').unwrap_or(rest.len());
        if let Some(at) = rest[..host_end].rfind('@') {
            return format!("{scheme}{}", &rest[at + 1..]);
        }
    }
    url.to_string()
}

fn git(repo: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("nice").args(["-n", "10", "git", "-C"]).arg(repo).args(args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Reads Claude Code's session files and git for `[start, end)`.
pub fn build(home: &Path, start: i64, end: i64) -> Traces {
    let mut t = Traces::default();
    let mut roots: HashMap<String, Option<PathBuf>> = HashMap::new();
    let since = std::time::UNIX_EPOCH + std::time::Duration::from_millis(start.max(0) as u64);
    let projects = home.join(".claude/projects");
    let mut files: Vec<PathBuf> = Vec::new();
    if let Ok(dirs) = std::fs::read_dir(&projects) {
        for d in dirs.flatten() {
            if let Ok(list) = std::fs::read_dir(d.path()) {
                files.extend(list.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jsonl")));
            }
        }
    }
    files.sort();
    let mut remotes: HashMap<PathBuf, Option<String>> = HashMap::new();
    for f in files {
        if std::fs::metadata(&f).and_then(|m| m.modified()).is_ok_and(|m| m < since) {
            continue;
        }
        let Ok(file) = std::fs::File::open(&f) else { continue };
        let mut reader = BufReader::with_capacity(1 << 20, file);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let Ok(line) = serde_json::from_slice::<Line>(&buf) else { continue };
            let (Some(ts), Some(cwd)) = (line.timestamp, line.cwd) else { continue };
            let Ok(at) = chrono::DateTime::parse_from_rfc3339(&ts).map(|d| d.timestamp_millis()) else { continue };
            if at < start || at >= end {
                continue;
            }
            let root = roots.entry(cwd.clone()).or_insert_with(|| git_root(Path::new(&cwd)).filter(|r| r.as_path() != home)).clone();
            let Some(root) = root else { continue };
            let remote = remotes.entry(root.clone()).or_insert_with(|| git(&root, &["remote", "get-url", "origin"]).filter(|s| !s.is_empty()).map(|s| strip_userinfo(&s))).clone();
            t.add_claude(&root.to_string_lossy(), remote, at);
        }
    }
    // Commits by you in those repos.
    let paths: Vec<(String, Option<String>)> = t.repos.iter().map(|r| (r.path.clone(), r.remote.clone())).collect();
    for (path, remote) in paths {
        let repo = Path::new(&path);
        let Some(email) = git(repo, &["config", "user.email"]).filter(|e| !e.is_empty()) else { continue };
        let since_s = (start / 1000).to_string();
        let until_s = (end / 1000).to_string();
        let author = format!("--author={email}");
        let Some(out) = git(repo, &["log", "--all", &format!("--since={since_s}"), &format!("--until={until_s}"), &author, "--format=%at"]) else { continue };
        for secs in out.lines().filter_map(|l| l.trim().parse::<i64>().ok()) {
            t.add_commit(&path, remote.clone(), secs * 1000);
        }
    }
    t
}

#[derive(Debug, Clone, PartialEq)]
pub struct CalEvent {
    pub title: String,
    pub start: i64,
    pub end: i64,
}

/// Calendar events (title, start, end only) that touch `[from, to)`: not all-day, not cancelled or
/// hidden, not declined by you. Recurring events are listed once, at their first occurrence (the cache of later ones is
/// not kept up to date on this Mac, so they are skipped).
pub fn calendar(home: &Path, from: i64, to: i64) -> Vec<CalEvent> {
    let db = home.join("Library/Group Containers/group.com.apple.calendar/Calendar.sqlitedb");
    let Ok(c) = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY) else { return Vec::new() };
    calendar_from(&c, from, to)
}

pub fn calendar_from(c: &Connection, from: i64, to: i64) -> Vec<CalEvent> {
    let Ok(mut s) = c.prepare(
        // Participant.status 3 is declined; self_attendee_id points at your own row (none for your own
        // events and for rows whose participant is gone: those stay).
        "SELECT c.summary, c.start_date, c.end_date FROM CalendarItem c LEFT JOIN Participant p ON p.ROWID = c.self_attendee_id
         WHERE c.entity_type = 2 AND c.all_day = 0 AND COALESCE(c.hidden, 0) = 0 AND COALESCE(c.status, 0) != 3
           AND COALESCE(p.status, 0) != 3
           AND c.summary IS NOT NULL AND c.summary != '' AND c.start_date < ?2 AND c.end_date > ?1 ORDER BY c.start_date",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = s.query_map([ms_to_safari(from), ms_to_safari(to)], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?, r.get::<_, f64>(2)?))) else { return Vec::new() };
    rows.flatten().map(|(title, a, b)| CalEvent { title, start: safari_to_ms(a), end: safari_to_ms(b) }).filter(|e| e.end > e.start).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn traces() -> Traces {
        let mut t = Traces::default();
        let (a, b) = ("/r/a", "/r/b");
        // a: two Claude minutes in 0..10; b: five minutes around 30.
        t.add_claude(a, Some("git@x:a.git".into()), 2 * MIN);
        t.add_claude(a, Some("git@x:a.git".into()), 5 * MIN);
        for m in 28..33 {
            t.add_claude(b, None, m * MIN);
        }
        t
    }

    #[test]
    fn the_repo_with_most_activity_inside_the_piece_wins() {
        let t = traces();
        assert_eq!(t.pick(0, 10 * MIN).unwrap().path, "/r/a");
        assert_eq!(t.pick(25 * MIN, 35 * MIN).unwrap().path, "/r/b");
        assert_eq!(t.pick(0, 10 * MIN).unwrap().remote.as_deref(), Some("git@x:a.git"));
    }

    #[test]
    fn nearby_activity_counts_within_ten_minutes_but_not_farther() {
        let t = traces();
        assert_eq!(t.pick(14 * MIN, 16 * MIN).unwrap().path, "/r/a", "minute 5 is within 10 min of the piece");
        assert!(t.pick(60 * MIN, 70 * MIN).is_none());
    }

    #[test]
    fn a_commit_within_fifteen_minutes_is_the_last_resort() {
        let mut t = Traces::default();
        t.add_commit("/r/c", None, 100 * MIN);
        assert_eq!(t.pick(110 * MIN, 118 * MIN).unwrap().path, "/r/c");
        assert!(t.pick(130 * MIN, 140 * MIN).is_none());
        // Claude activity beats a commit.
        t.add_claude("/r/d", None, 112 * MIN);
        assert_eq!(t.pick(110 * MIN, 118 * MIN).unwrap().path, "/r/d");
    }

    #[test]
    fn a_line_is_read_for_its_time_and_folder_only() {
        let l: Line = serde_json::from_str(r#"{"type":"user","timestamp":"2026-11-20T10:00:00.000Z","cwd":"/x/y","message":{"content":"secret"}}"#).unwrap();
        assert_eq!((l.timestamp.as_deref(), l.cwd.as_deref()), (Some("2026-11-20T10:00:00.000Z"), Some("/x/y")));
    }

    #[test]
    fn calendar_events_skip_all_day_and_cancelled() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE CalendarItem (summary TEXT, start_date REAL, end_date REAL, all_day INTEGER, hidden INTEGER, status INTEGER, entity_type INTEGER, self_attendee_id INTEGER);
             CREATE TABLE Participant (ROWID INTEGER PRIMARY KEY, status INTEGER);
             INSERT INTO Participant VALUES (1, 2), (2, 3);
             INSERT INTO CalendarItem VALUES ('Standup', 800000000, 800001800, 0, 0, 1, 2, 1);
             INSERT INTO CalendarItem VALUES ('Mine', 800000000, 800001800, 0, 0, 1, 2, NULL);
             INSERT INTO CalendarItem VALUES ('Declined', 800000000, 800001800, 0, 0, 1, 2, 2);
             INSERT INTO CalendarItem VALUES ('Holiday', 800000000, 800086400, 1, 0, 1, 2, NULL);
             INSERT INTO CalendarItem VALUES ('Cancelled', 800000000, 800001800, 0, 0, 3, 2, NULL);
             INSERT INTO CalendarItem VALUES ('Task', 800000000, 800001800, 0, 0, 1, 3, NULL);",
        )
        .unwrap();
        let ev = calendar_from(&c, safari_to_ms(799_999_000.0), safari_to_ms(800_100_000.0));
        let mut titles: Vec<&str> = ev.iter().map(|e| e.title.as_str()).collect();
        titles.sort();
        assert_eq!(titles, vec!["Mine", "Standup"]);
        assert_eq!(ev[0].end - ev[0].start, 1_800_000);
    }

    #[test]
    fn credentials_are_stripped_from_remote_urls() {
        assert_eq!(strip_userinfo("https://user:ghp_x@github.com/a/b.git"), "https://github.com/a/b.git");
        assert_eq!(strip_userinfo("https://github.com/a/b.git"), "https://github.com/a/b.git");
        assert_eq!(strip_userinfo("ssh://git@host:22/a/b.git"), "ssh://host:22/a/b.git");
        assert_eq!(strip_userinfo("git@github.com:a/b.git"), "git@github.com:a/b.git");
        assert_eq!(strip_userinfo("https://github.com/a@b/c.git"), "https://github.com/a@b/c.git");
    }
}
