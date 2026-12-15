//! "Your projects" at setup: suggests projects from what was already on this Mac before MyDay,
//! over the last 28 days. Only names, domains, folders and timestamps are read, never content:
//!
//! - Chrome-family browsers: profile names and the domain of the signed-in account (never the
//!   address), and when each profile was used (History `visits.visit_time`, from a copy).
//! - Slack workspace names; Notion workspace names (see `capture::notion`).
//! - Claude: each account's sessions (start, last activity, the timestamps of its transcript
//!   lines) and the folder each ran in.
//! - Git repos under the usual code folders: commit times, folder name, remote owner.
//! - Figma user ids, as unnamed accounts.
//!
//! A work email domain makes a client; Slack and Notion workspaces of the same name join it.
//! Repos and folders that do not belong to a client become your own projects. Unnamed accounts
//! (Claude, Figma) get the client or project whose activity they line up with, when one clearly
//! does; otherwise they are asked about.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

const DAYS: i64 = 28;
/// Minutes either side of an account's activity that count as "at the same time".
const NEAR_MIN: i64 = 10;
/// Email domains that say nothing about who you work for.
const FREE_MAIL: &[&str] = &[
    "gmail.com", "googlemail.com", "icloud.com", "me.com", "mac.com", "outlook.com", "hotmail.com", "live.com", "msn.com", "yahoo.com",
    "proton.me", "protonmail.com", "pm.me", "aol.com", "gmx.com", "gmx.de", "web.de", "hey.com", "fastmail.com", "yandex.com", "mail.com", "zoho.com",
];
/// Words that do not tell two names apart.
const FILLER: &[&str] = &["the", "inc", "llc", "ltd", "gmbh", "co", "hq", "team", "workspace", "www", "com", "io", "app", "org", "net", "dev"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Evidence {
    /// chrome | slack | notion | claude | git | figma
    pub source: String,
    pub label: String,
}

/// An account that, once confirmed, sends its time to one project: `app` is the bundle id and
/// `account` the name capture records for it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct AccountLink {
    pub app: String,
    pub account: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Candidate {
    pub id: String,
    pub name: String,
    /// personal | client
    pub kind: String,
    pub evidence: Vec<Evidence>,
    /// Active hours over the last 28 days, roughly (10-minute slices with any activity).
    pub hours: f64,
    pub accounts: Vec<AccountLink>,
    /// Repo folders (and their worktrees) whose time goes to this project.
    pub folders: Vec<String>,
    /// A logo as a data URL: the Slack workspace icon, else the work domain's site icon.
    #[serde(default)]
    pub logo: Option<String>,
    /// The work email domain that made it a client, if one did.
    #[serde(default)]
    pub domain: Option<String>,
}

/// An account with no name: "Claude account 2 looks like Altavia. Right?"
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Question {
    pub id: String,
    /// "Claude account 2"
    pub label: String,
    pub source: String,
    /// What capture records; None where capture does not see the account (Figma).
    pub link: Option<AccountLink>,
    /// The candidate id it most likely belongs to (or "personal"); None: ask.
    pub guess: Option<String>,
    pub lift: Option<f64>,
    pub hours: f64,
    /// The strongest clues in a few words: "works in ~/code/Altavia with the altavia.io profile open".
    #[serde(default)]
    pub summary: Option<String>,
    /// What to judge by: the folders its sessions ran in, and what was open or busy alongside it.
    #[serde(default)]
    pub clues: Vec<Evidence>,
    /// The (up to) two clues that lead the collapsed line: the folder with most sessions, then a
    /// work or guessed project's browser profile, then the guessed project's repos. Never a
    /// clue that points at another project.
    #[serde(default)]
    pub headline: Vec<Evidence>,
    /// First and last use in the 28 days (ms).
    #[serde(default)]
    pub first_at: Option<i64>,
    #[serde(default)]
    pub last_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Discovery {
    pub candidates: Vec<Candidate>,
    pub questions: Vec<Question>,
}

/* ---------- Signals: one per source, with the minutes it was active ---------- */

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Browser,
    Slack,
    Notion,
    Claude,
    Figma,
    Repo,
}

#[derive(Debug, Clone)]
struct Signal {
    kind: Kind,
    /// Display name: profile name, workspace, repo folder name, account label.
    name: String,
    /// Browser profiles: the signed-in account's email domain.
    domain: Option<String>,
    /// Browser name for evidence ("Chrome").
    app_label: String,
    links: Vec<AccountLink>,
    /// Repos: the main folder and its worktrees.
    folders: Vec<String>,
    /// Repos: parent folder name and remote owner, for matching clients.
    aliases: Vec<String>,
    /// Unix minutes with activity.
    minutes: HashSet<i64>,
    /// Notion: cached blocks; Repo: commits; Claude: sessions.
    count: usize,
    /// Claude: the folders its sessions ran in (with ~ for home), most sessions first.
    sessions: Vec<(String, usize)>,
}

impl Signal {
    fn new(kind: Kind, name: &str) -> Self {
        Signal { kind, name: name.to_string(), domain: None, app_label: String::new(), links: Vec::new(), folders: Vec::new(), aliases: Vec::new(), minutes: HashSet::new(), count: 0, sessions: Vec::new() }
    }
}

/// Where to look; the home folder in the app, a fixture in tests.
pub struct Roots {
    pub home: PathBuf,
    pub now_s: i64,
    /// Notion workspaces (name, cached blocks); read from Notion's cache in the app.
    pub notion: Vec<(String, usize)>,
    /// Fetch client logos (network); off in tests.
    pub logos: bool,
}

impl Roots {
    pub fn live() -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        Roots { home, now_s: crate::capture::now_ms() / 1000, notion: crate::capture::notion::workspaces(), logos: true }
    }
    fn since_s(&self) -> i64 {
        self.now_s - DAYS * 86_400
    }
}

pub fn discover_projects() -> Discovery {
    discover(&Roots::live())
}

pub fn discover(roots: &Roots) -> Discovery {
    let mut signals = Vec::new();
    signals.extend(browsers(roots));
    signals.extend(slack(roots));
    signals.extend(roots.notion.iter().map(|(name, n)| {
        let mut s = Signal::new(Kind::Notion, name);
        s.count = *n;
        s.links.push(AccountLink { app: crate::capture::notion::BUNDLE_ID.into(), account: name.clone() });
        s
    }));
    let (claude, cwd_minutes) = claude(roots);
    signals.extend(claude);
    signals.extend(figma(roots));
    signals.extend(repos(roots, &cwd_minutes));
    let mut d = group(signals);
    if roots.logos {
        fill_logos(&mut d, roots);
    }
    d
}

/* ---------- Readers ---------- */

const BROWSERS: &[(&str, &str, &str)] = &[
    ("Chrome", "Library/Application Support/Google/Chrome", "com.google.Chrome"),
    ("Edge", "Library/Application Support/Microsoft Edge", "com.microsoft.edgemac"),
    ("Brave", "Library/Application Support/BraveSoftware/Brave-Browser", "com.brave.Browser"),
    ("Arc", "Library/Application Support/Arc/User Data", "company.thebrowser.Browser"),
];

#[derive(Deserialize)]
struct LocalState {
    profile: Option<ProfileSection>,
}
#[derive(Deserialize)]
struct ProfileSection {
    #[serde(default)]
    info_cache: BTreeMap<String, ProfileInfo>,
}
#[derive(Deserialize, Default)]
struct ProfileInfo {
    name: Option<String>,
    hosted_domain: Option<String>,
    user_name: Option<String>,
    gaia_given_name: Option<String>,
}

fn browsers(roots: &Roots) -> Vec<Signal> {
    let mut out = Vec::new();
    let tmp = std::env::temp_dir().join(format!("myday-discover-{}", std::process::id()));
    for (label, dir, bundle) in BROWSERS {
        let dir = roots.home.join(dir);
        let Ok(bytes) = std::fs::read(dir.join("Local State")) else { continue };
        let Ok(state) = serde_json::from_slice::<LocalState>(&bytes) else { continue };
        for (folder, info) in state.profile.map(|p| p.info_cache).unwrap_or_default() {
            let name = info.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| folder.clone());
            let mut s = Signal::new(Kind::Browser, &name);
            s.app_label = label.to_string();
            s.domain = profile_domain(&info);
            // Window titles show the profile as "Name" or "Given (Name)"; rules match either.
            s.links.push(AccountLink { app: bundle.to_string(), account: name.clone() });
            if let Some(g) = info.gaia_given_name.as_deref().filter(|g| !g.trim().is_empty()) {
                s.links.push(AccountLink { app: bundle.to_string(), account: format!("{g} ({name})") });
            }
            s.minutes = history_minutes(&dir.join(&folder).join("History"), &tmp, roots.since_s());
            out.push(s);
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    out
}

fn profile_domain(info: &ProfileInfo) -> Option<String> {
    let hosted = info.hosted_domain.as_deref().map(str::trim).filter(|d| !d.is_empty() && *d != "NO_HOSTED_DOMAIN");
    let mail = info.user_name.as_deref().and_then(|u| u.rsplit_once('@')).map(|(_, d)| d.trim());
    hosted.or(mail).map(str::to_lowercase).filter(|d| d.contains('.'))
}

/// Minutes with a visit, from a copy of the History database (the browser keeps it locked).
fn history_minutes(src: &Path, tmp: &Path, since_s: i64) -> HashSet<i64> {
    if !src.exists() || std::fs::create_dir_all(tmp).is_err() {
        return HashSet::new();
    }
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let copy = tmp.join(format!("history-{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    if std::fs::copy(src, &copy).is_err() {
        return HashSet::new();
    }
    let mut out = HashSet::new();
    if let Ok(conn) = Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_ONLY) {
        // WebKit time: microseconds since 1601-01-01.
        let lo = (since_s + 11_644_473_600) * 1_000_000;
        if let Ok(mut stmt) = conn.prepare("SELECT visit_time FROM visits WHERE visit_time >= ?1") {
            if let Ok(rows) = stmt.query_map([lo], |r| r.get::<_, i64>(0)) {
                out.extend(rows.flatten().map(|t| (t / 1_000_000 - 11_644_473_600).div_euclid(60)));
            }
        }
    }
    let _ = std::fs::remove_file(&copy);
    out
}

fn slack(roots: &Roots) -> Vec<Signal> {
    #[derive(Deserialize)]
    struct Root {
        workspaces: Option<HashMap<String, Ws>>,
    }
    #[derive(Deserialize)]
    struct Ws {
        name: Option<String>,
    }
    let path = roots.home.join("Library/Application Support/Slack/storage/root-state.json");
    let Some(root) = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<Root>(&b).ok()) else { return Vec::new() };
    let mut names: Vec<String> = root.workspaces.unwrap_or_default().into_values().filter_map(|w| w.name).filter(|n| !n.trim().is_empty()).collect();
    names.sort();
    names.dedup();
    names
        .into_iter()
        .map(|n| {
            let mut s = Signal::new(Kind::Slack, &n);
            s.links.push(AccountLink { app: crate::capture::slack::BUNDLE_ID.into(), account: n.clone() });
            s
        })
        .collect()
}

/// Claude accounts with their active minutes, and the minutes spent in each working folder.
fn claude(roots: &Roots) -> (Vec<Signal>, HashMap<String, HashSet<i64>>) {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct SessionFile {
        cwd: Option<String>,
        cli_session_id: Option<String>,
        created_at: Option<i64>,
        last_activity_at: Option<i64>,
        latest_user_frame_at: Option<i64>,
    }
    let since = roots.since_s();
    let mut transcripts: HashMap<String, PathBuf> = HashMap::new();
    for dir in std::fs::read_dir(roots.home.join(".claude/projects")).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(dir.path()).into_iter().flatten().flatten() {
            let p = f.path();
            if p.extension().is_some_and(|e| e == "jsonl") {
                if let Some(stem) = p.file_stem() {
                    transcripts.insert(stem.to_string_lossy().into_owned(), p);
                }
            }
        }
    }
    let mut accounts: Vec<(String, HashSet<i64>, usize, HashMap<String, usize>)> = Vec::new();
    let home = roots.home.to_string_lossy().into_owned();
    let mut by_folder: HashMap<String, HashSet<i64>> = HashMap::new();
    let root = roots.home.join("Library/Application Support/Claude/claude-code-sessions");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    for adir in dirs {
        let account = adir.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut minutes = HashSet::new();
        let mut sessions = 0;
        let mut where_: HashMap<String, usize> = HashMap::new();
        for org in std::fs::read_dir(&adir).into_iter().flatten().flatten() {
            for f in std::fs::read_dir(org.path()).into_iter().flatten().flatten() {
                let p = f.path();
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                if !(name.starts_with("local_") && name.ends_with(".json")) {
                    continue;
                }
                let Some(s) = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice::<SessionFile>(&b).ok()) else { continue };
                let mut mine: HashSet<i64> = [s.created_at, s.last_activity_at, s.latest_user_frame_at].into_iter().flatten().map(|ms| ms / 1000).filter(|t| *t >= since).map(|t| t.div_euclid(60)).collect();
                if let Some(t) = s.cli_session_id.as_ref().and_then(|id| transcripts.get(id)) {
                    mine.extend(transcript_minutes(t, since));
                }
                if mine.is_empty() {
                    continue;
                }
                sessions += 1;
                if let Some(cwd) = s.cwd.filter(|c| !c.is_empty()) {
                    let short = if !home.is_empty() && cwd.starts_with(&home) { format!("~{}", &cwd[home.len()..]) } else { cwd.clone() };
                    *where_.entry(short).or_default() += 1;
                    by_folder.entry(cwd).or_default().extend(mine.iter().copied());
                }
                minutes.extend(mine);
            }
        }
        accounts.push((account, minutes, sessions, where_));
    }
    let signals = accounts
        .into_iter()
        .filter(|(_, m, _, _)| !m.is_empty())
        .enumerate()
        .map(|(i, (id, minutes, sessions, where_))| {
            let mut s = Signal::new(Kind::Claude, &format!("Claude account {}", i + 1));
            s.links.push(AccountLink { app: crate::capture::claude::BUNDLE_ID.into(), account: id });
            s.minutes = minutes;
            s.count = sessions;
            s.sessions = where_.into_iter().collect();
            s.sessions.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            s
        })
        .collect();
    (signals, by_folder)
}

/// Minutes of a transcript's lines, from their `"timestamp"` field only.
fn transcript_minutes(path: &Path, since_s: i64) -> HashSet<i64> {
    use std::io::BufRead;
    let mut out = HashSet::new();
    let Ok(f) = std::fs::File::open(path) else { return out };
    for line in std::io::BufReader::new(f).lines().map_while(Result::ok) {
        let Some(i) = line.find("\"timestamp\":\"") else { continue };
        let rest = &line[i + 13..];
        let Some(end) = rest.find('"') else { continue };
        if let Ok(t) = chrono::DateTime::parse_from_rfc3339(&rest[..end]) {
            let s = t.timestamp();
            if s >= since_s {
                out.insert(s.div_euclid(60));
            }
        }
    }
    out
}

fn figma(roots: &Roots) -> Vec<Signal> {
    let path = roots.home.join("Library/Application Support/Figma/settings.json");
    let Some(v) = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else { return Vec::new() };
    let mut users: BTreeMap<String, HashSet<i64>> = BTreeMap::new();
    let mut add = |u: Option<&serde_json::Value>, t: Option<&serde_json::Value>| {
        let Some(u) = u.and_then(|u| u.as_str().map(String::from).or_else(|| u.as_i64().map(|n| n.to_string()))) else { return };
        let entry = users.entry(u).or_default();
        if let Some(s) = t.and_then(js_time).filter(|s| *s >= roots.since_s()) {
            entry.insert(s.div_euclid(60));
        }
    };
    for it in v.get("sharedRecentlyClosedHistory").and_then(|x| x.as_array()).into_iter().flatten() {
        add(it.get("userId"), it.get("dateClosed"));
    }
    for w in v.get("windows").and_then(|x| x.as_array()).into_iter().flatten() {
        add(w.get("userId"), w.get("createdAt"));
    }
    users
        .into_iter()
        .enumerate()
        .map(|(i, (_, minutes))| {
            let mut s = Signal::new(Kind::Figma, &format!("Figma account {}", i + 1));
            s.minutes = minutes;
            s
        })
        .collect()
}

/// Figma writes times as milliseconds, as a string of them, or as a JavaScript date string.
fn js_time(v: &serde_json::Value) -> Option<i64> {
    if let Some(n) = v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())) {
        return Some(if n > 100_000_000_000 { n / 1000 } else { n });
    }
    let s = v.as_str()?;
    let s = s.split(" (").next()?;
    chrono::DateTime::parse_from_str(s, "%a %b %d %Y %H:%M:%S GMT%z").ok().map(|d| d.timestamp())
}

const CODE_DIRS: &[&str] = &["code", "Code", "src", "dev", "Developer", "Projects", "projects", "repos", "git", "work"];

fn repos(roots: &Roots, cwd_minutes: &HashMap<String, HashSet<i64>>) -> Vec<Signal> {
    // Every git checkout up to three levels below the code folders.
    let mut checkouts = Vec::new();
    for d in CODE_DIRS {
        walk(&roots.home.join(d), 0, &mut checkouts);
    }
    // Worktrees join their main repo.
    let mut by_main: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for c in checkouts {
        let main = git(&c, &["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .map(PathBuf::from)
            .and_then(|common| common.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| c.clone());
        by_main.entry(main).or_default().push(c);
    }
    let since = format!("--since={}", roots.since_s());
    by_main
        .into_iter()
        .map(|(main, checkouts)| {
            // The remote's name wins over the folder's (a repo renamed on GitHub keeps its old folder).
            let folder = main.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let remote = git(&main, &["config", "--get", "remote.origin.url"]);
            let name = remote.as_deref().and_then(remote_repo).unwrap_or_else(|| folder.clone());
            let mut s = Signal::new(Kind::Repo, &name);
            if let Some(parent) = main.parent().and_then(|p| p.file_name()) {
                s.aliases.push(parent.to_string_lossy().into_owned());
            }
            if let Some(owner) = remote.as_deref().and_then(remote_owner) {
                s.aliases.push(owner);
            }
            let times = git(&main, &["log", "--all", &since, "--format=%ct"]).unwrap_or_default();
            for t in times.split_whitespace().filter_map(|t| t.parse::<i64>().ok()) {
                s.minutes.insert(t.div_euclid(60));
                s.count += 1;
            }
            let mut folders: Vec<String> = checkouts.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            if !folders.contains(&main.to_string_lossy().into_owned()) && main.exists() {
                folders.insert(0, main.to_string_lossy().into_owned());
            }
            folders.sort();
            folders.dedup();
            for (cwd, m) in cwd_minutes {
                if folders.iter().any(|f| inside(cwd, f)) {
                    s.minutes.extend(m.iter().copied());
                }
            }
            s.folders = folders;
            s
        })
        .filter(|s| !s.minutes.is_empty())
        .collect()
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 3 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    if dir.join(".git").exists() {
        out.push(dir.to_path_buf());
        return;
    }
    for e in entries.flatten() {
        let p = e.path();
        let n = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() && !n.starts_with('.') && n != "node_modules" && n != "target" {
            walk(&p, depth + 1, out);
        }
    }
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
}

/// "git@github.com:Owner/repo.git" or "https://github.com/Owner/repo" gives "Owner".
fn remote_owner(url: &str) -> Option<String> {
    let path = url.trim().trim_end_matches(".git");
    let path = path.rsplit_once(':').filter(|(h, _)| !h.contains("//")).map(|(_, p)| p).unwrap_or(path);
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    (parts.len() >= 2).then(|| parts[parts.len() - 2].to_string())
}

/// "git@github.com:Owner/repo.git" gives "repo".
fn remote_repo(url: &str) -> Option<String> {
    let last = url.trim().trim_end_matches('/').trim_end_matches(".git").rsplit(['/', ':']).next()?;
    (!last.is_empty()).then(|| last.to_string())
}

fn inside(path: &str, folder: &str) -> bool {
    path == folder || path.starts_with(&format!("{}/", folder.trim_end_matches('/')))
}

/* ---------- Names ---------- */

/// Lowercase words, without punctuation, emoji and filler.
fn words(name: &str) -> Vec<String> {
    name.split(|c: char| !c.is_alphanumeric())
        .map(|w| w.to_lowercase())
        .filter(|w| !w.is_empty() && !FILLER.contains(&w.as_str()))
        .collect()
}

/// "Glade Software", "Glade k12 🟢" and "glade-website" are the same; "Altavia" and "AltaVia" too.
fn same_name(a: &str, b: &str) -> bool {
    let (wa, wb) = (words(a), words(b));
    let (Some(fa), Some(fb)) = (wa.first(), wb.first()) else { return false };
    let (ja, jb) = (wa.concat(), wb.concat());
    ja == jb || (fa == fb && fa.len() >= 3) || (fb.len() >= 5 && ja.contains(fb.as_str())) || (fa.len() >= 5 && jb.contains(fa.as_str()))
}

/// "altavia.io" gives "Altavia"; "hellopinecrest.com" gives "Hellopinecrest".
fn domain_name(domain: &str) -> String {
    let stem = domain.split('.').next().unwrap_or(domain);
    let mut c = stem.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// A display name that reads as a name, not a domain or a sticker.
fn clean_name(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric() || " -'&.".contains(*c)).collect::<String>().trim().to_string()
}

fn personal_name(name: &str) -> bool {
    // Notion names a new account's own workspace "<name>'s Notion", "<name>'s Space" or
    // "<name>'s Workspace" (a tester's onboarding offered "sam rivera's Notion" as a project).
    let n = name.to_lowercase().replace('\u{2019}', "'");
    n.contains("personal") || ["'s workspace", "'s notion", "'s space", "'s notion workspace"].iter().any(|t| n.ends_with(t)) || n == "private" || n == "home" || n == "me"
}

fn slug(name: &str) -> String {
    words(name).join("-")
}

/* ---------- Grouping ---------- */

fn hours(minutes: &HashSet<i64>) -> f64 {
    let slices: HashSet<i64> = minutes.iter().map(|m| m.div_euclid(10)).collect();
    (slices.len() as f64 * 10.0 / 60.0 * 10.0).round() / 10.0
}

fn near(minutes: &HashSet<i64>) -> HashSet<i64> {
    minutes.iter().flat_map(|m| (m - NEAR_MIN)..=(m + NEAR_MIN)).collect()
}

fn evidence(s: &Signal) -> Evidence {
    let (source, label) = match s.kind {
        Kind::Browser => ("chrome", match &s.domain {
            Some(d) if !words(&s.name).concat().contains(&words(d).first().cloned().unwrap_or_default()) => format!("{} profile {} · {d}", s.app_label, clean_name(&s.name)),
            _ => format!("{} profile {}", s.app_label, clean_name(&s.name)),
        }),
        Kind::Slack => ("slack", format!("Slack workspace {}", s.name)),
        Kind::Notion => ("notion", format!("Notion workspace {}", s.name)),
        Kind::Repo => ("git", if s.count > 0 { format!("{} · {} commit{}", s.name, s.count, if s.count == 1 { "" } else { "s" }) } else { format!("{} · Claude sessions", s.name) }),
        Kind::Claude => ("claude", s.name.clone()),
        Kind::Figma => ("figma", s.name.clone()),
    };
    Evidence { source: source.into(), label }
}

struct Draft {
    name: String,
    kind: &'static str,
    /// Names this candidate answers to, for joining workspaces and repos.
    aliases: Vec<String>,
    signals: Vec<usize>,
}

fn group(signals: Vec<Signal>) -> Discovery {
    let mut drafts: Vec<Draft> = Vec::new();
    // A repo's folder names join a client but do not become its names ("Personal/glade-website"
    // must not pull every other repo under Personal in after it).
    let join = |drafts: &mut Vec<Draft>, i: usize, names: &[String], keep: bool| -> bool {
        let names: Vec<&String> = names.iter().filter(|n| !personal_name(n)).collect();
        if let Some(d) = drafts.iter_mut().find(|d| d.kind == "client" && d.aliases.iter().any(|a| names.iter().any(|n| same_name(a, n)))) {
            d.signals.push(i);
            if keep {
                d.aliases.extend(names.into_iter().cloned());
            }
            return true;
        }
        false
    };
    // 1. Clients: browser profiles signed in with a work domain.
    for (i, s) in signals.iter().enumerate().filter(|(_, s)| s.kind == Kind::Browser) {
        let Some(domain) = s.domain.as_deref().filter(|d| !FREE_MAIL.contains(d)) else { continue };
        let names = vec![domain.to_string(), s.name.clone()];
        if !join(&mut drafts, i, &names, true) {
            let profile = clean_name(&s.name);
            let name = if profile.contains('.') || profile.is_empty() || personal_name(&profile) { domain_name(domain) } else { profile };
            drafts.push(Draft { name, kind: "client", aliases: names, signals: vec![i] });
        }
    }
    // 2. Slack and Notion workspaces join a client of the same name, or make one (Slack and
    //    Notion names win over a domain).
    for (i, s) in signals.iter().enumerate().filter(|(_, s)| matches!(s.kind, Kind::Slack | Kind::Notion)) {
        if personal_name(&s.name) {
            continue;
        }
        let names = vec![s.name.clone()];
        if let Some(d) = drafts.iter_mut().find(|d| d.kind == "client" && d.aliases.iter().any(|a| same_name(a, &s.name))) {
            if signals[d.signals[0]].kind == Kind::Browser && signals.iter().enumerate().all(|(j, x)| !d.signals.contains(&j) || x.kind == Kind::Browser) {
                d.name = s.name.clone();
            }
            d.signals.push(i);
            d.aliases.extend(names);
        } else {
            drafts.push(Draft { name: s.name.clone(), kind: "client", aliases: names, signals: vec![i] });
        }
    }
    // 3. Repos: a client's when the folder, its parent or the remote owner says so; else your own.
    let mut own: Vec<usize> = Vec::new();
    for (i, s) in signals.iter().enumerate().filter(|(_, s)| s.kind == Kind::Repo) {
        let mut names = vec![s.name.clone()];
        names.extend(s.aliases.iter().cloned());
        if !join(&mut drafts, i, &names, false) {
            own.push(i);
        }
    }
    // Your own projects: repos grouped by folder name, most active first, at least an hour.
    own.sort_by(|a, b| signals[*b].minutes.len().cmp(&signals[*a].minutes.len()));
    for i in own {
        let s = &signals[i];
        if hours(&s.minutes) < 1.0 {
            continue;
        }
        match drafts.iter_mut().find(|d| d.kind == "personal" && same_name(&d.name, &s.name)) {
            Some(d) => d.signals.push(i),
            None => drafts.push(Draft { name: s.name.clone(), kind: "personal", aliases: vec![s.name.clone()], signals: vec![i] }),
        }
    }

    let candidates: Vec<(Candidate, Vec<usize>)> = drafts
        .into_iter()
        .map(|d| {
            let mut minutes = HashSet::new();
            let domain = d.signals.iter().find_map(|&i| signals[i].domain.clone().filter(|x| !FREE_MAIL.contains(&x.as_str())));
            let mut c = Candidate { id: String::new(), name: d.name.clone(), kind: d.kind.into(), evidence: Vec::new(), hours: 0.0, accounts: Vec::new(), folders: Vec::new(), logo: None, domain };
            for &i in &d.signals {
                let s = &signals[i];
                minutes.extend(s.minutes.iter().copied());
                c.evidence.push(evidence(s));
                for l in &s.links {
                    if !c.accounts.contains(l) {
                        c.accounts.push(l.clone());
                    }
                }
                c.folders.extend(s.folders.iter().cloned());
            }
            c.hours = hours(&minutes);
            (c, d.signals)
        })
        .collect();
    let mut candidates: Vec<(Candidate, Vec<usize>)> = candidates;
    // Clients first, then by hours.
    candidates.sort_by(|a, b| (a.0.kind != "client").cmp(&(b.0.kind != "client")).then(b.0.hours.partial_cmp(&a.0.hours).unwrap_or(std::cmp::Ordering::Equal)));
    let mut used = HashSet::new();
    for (c, _) in candidates.iter_mut() {
        let mut id = slug(&c.name);
        if id.is_empty() {
            id = "project".into();
        }
        let base = id.clone();
        let mut n = 2;
        while !used.insert(id.clone()) {
            id = format!("{base}-{n}");
            n += 1;
        }
        c.id = id;
    }
    let drafts_signals: Vec<Vec<usize>> = candidates.iter().map(|(_, s)| s.clone()).collect();

    // Unnamed accounts: the candidate they clearly line up with, or your own time.
    let universe: HashSet<i64> = signals.iter().flat_map(|s| s.minutes.iter().copied()).collect();
    // Each client's sources, and your own: personal browser profiles and your own repos.
    let mut targets: Vec<(String, Vec<&HashSet<i64>>)> =
        candidates.iter().filter(|(c, _)| c.kind == "client").map(|(c, _)| (c.id.clone(), Vec::new())).collect();
    let mut personal: Vec<&HashSet<i64>> = Vec::new();
    for (draft, (c, _)) in drafts_signals.iter().zip(candidates.iter()) {
        let sets = draft.iter().map(|&i| &signals[i].minutes);
        match targets.iter_mut().find(|(id, _)| *id == c.id) {
            Some((_, v)) => v.extend(sets),
            None => personal.extend(sets),
        }
    }
    personal.extend(signals.iter().filter(|s| s.kind == Kind::Browser && s.domain.as_deref().map_or(true, |d| FREE_MAIL.contains(&d))).map(|s| &s.minutes));
    targets.push(("personal".into(), personal));
    let questions = signals
        .iter()
        .filter(|s| matches!(s.kind, Kind::Claude | Kind::Figma))
        .map(|s| {
            let (guess, lift) = best_match(&s.minutes, &targets, &universe).map_or((None, None), |(g, l)| (Some(g), Some(l)));
            let backs: HashSet<usize> = match guess.as_deref() {
                Some("personal") => candidates
                    .iter()
                    .filter(|(c, _)| c.kind == "personal")
                    .flat_map(|(_, sigs)| sigs.iter().copied())
                    .chain(signals.iter().enumerate().filter(|(_, x)| x.kind == Kind::Browser && x.domain.as_deref().map_or(true, |d| FREE_MAIL.contains(&d))).map(|(i, _)| i))
                    .collect(),
                Some(id) => candidates.iter().filter(|(c, _)| c.id == id).flat_map(|(_, sigs)| sigs.iter().copied()).collect(),
                None => HashSet::new(),
            };
            let (summary, clues, headline) = clues(s, &signals, &universe, guess.is_some().then_some(&backs));
            Question {
                id: slug(&s.name),
                label: s.name.clone(),
                source: evidence(s).source,
                link: s.links.first().cloned(),
                guess,
                lift: lift.map(|l| (l * 10.0).round() / 10.0),
                hours: hours(&s.minutes),
                summary,
                clues,
                headline,
                first_at: s.minutes.iter().min().map(|m| m * 60_000),
                last_at: s.minutes.iter().max().map(|m| m * 60_000),
            }
        })
        .collect();
    Discovery { candidates: candidates.into_iter().map(|(c, _)| c).collect(), questions }
}

/// What to judge an unnamed account by, names and numbers only: the folders its sessions ran in,
/// then the browser profiles and repos most often active near it (share of its minutes, best
/// first by share × lift). Also a one-line summary of the strongest ones.
fn clues(account: &Signal, signals: &[Signal], universe: &HashSet<i64>, guess: Option<&HashSet<usize>>) -> (Option<String>, Vec<Evidence>, Vec<Evidence>) {
    let folder_clue = |(f, n): &(String, usize)| Evidence { source: "folder".into(), label: format!("{f} · {n} session{}", if *n == 1 { "" } else { "s" }) };
    let mut out: Vec<Evidence> = account.sessions.iter().take(3).map(folder_clue).collect();
    let mut headline: Vec<Evidence> = account.sessions.first().map(folder_clue).into_iter().collect();
    if account.minutes.is_empty() {
        return (None, out, headline);
    }
    // (score, share, index): share × lift, for sources at least 1.2 times busier near the account.
    let mut near_ones: Vec<(f64, f64, usize)> = signals
        .iter()
        .enumerate()
        .filter(|(_, x)| matches!(x.kind, Kind::Browser | Kind::Repo) && !x.minutes.is_empty())
        .filter_map(|(i, x)| {
            let cover = near(&x.minutes);
            let share = account.minutes.iter().filter(|m| cover.contains(m)).count() as f64 / account.minutes.len() as f64;
            let base = universe.iter().filter(|m| cover.contains(m)).count() as f64 / universe.len().max(1) as f64;
            // A source that is just as busy at any other time says nothing: keep it out.
            (share >= 0.15 && base > 0.0 && share / base >= 1.2).then_some((share * share / base, share, i))
        })
        .collect();
    near_ones.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let clue = |share: f64, x: &Signal| {
        let pct = (share * 100.0).round();
        let label = match x.kind {
            Kind::Browser => format!("{} profile {} · open alongside {pct}%", x.app_label, clean_name(&x.name)),
            _ => format!("{} repo · active alongside {pct}%", x.name),
        };
        Evidence { source: evidence(x).source, label }
    };
    for &(_, share, i) in near_ones.iter().take(4) {
        out.push(clue(share, &signals[i]));
    }
    // Headline, after the folder: the guessed project's (or a work) profile, then the guessed
    // project's repos. A source of another project never leads.
    let backs_guess = |i: usize| guess.map_or(true, |g| g.contains(&i));
    let work = |x: &Signal| x.domain.as_deref().is_some_and(|d| !FREE_MAIL.contains(&d));
    let profile = near_ones.iter().find(|&&(_, _, i)| signals[i].kind == Kind::Browser && backs_guess(i) && (guess.is_some() || work(&signals[i])));
    if let Some(&(_, share, i)) = profile {
        headline.push(clue(share, &signals[i]));
    }
    for &(_, share, i) in near_ones.iter().filter(|&&(_, _, i)| signals[i].kind == Kind::Repo && guess.is_some_and(|g| g.contains(&i))) {
        if headline.len() >= 2 {
            break;
        }
        headline.push(clue(share, &signals[i]));
    }
    headline.truncate(2);
    let folder = account.sessions.first().map(|(f, _)| f.clone());
    let profile = profile.map(|&(_, _, i)| clean_name(&signals[i].name));
    let summary = match (folder, profile) {
        (Some(f), Some(p)) => Some(format!("works in {f} with the {p} profile open")),
        (Some(f), None) => Some(format!("works in {f}")),
        (None, Some(p)) => Some(format!("used with the {p} profile open")),
        (None, None) => None,
    };
    (summary, out, headline)
}

/// Logos for clients, when they come easily: the Slack workspace's icon, else the site icon of
/// the work domain (fetched once from the site and cached by MyDay). Letters otherwise. With site
/// icons switched off (Settings › Privacy) nothing is requested: only icons already on this
/// computer are used.
fn fill_logos(d: &mut Discovery, roots: &Roots) {
    let icons = crate::capture::slack::workspace_icons(&roots.home.join("Library/Application Support/Slack/storage/root-state.json"));
    let db = crate::store::default_path();
    let fetch = crate::myday::icons_may_fetch_at(&db);
    for c in d.candidates.iter_mut().filter(|c| c.kind == "client") {
        if fetch {
            let slack = c.accounts.iter().filter(|a| a.app == crate::capture::slack::BUNDLE_ID).find_map(|a| icons.iter().find(|(n, _)| n.eq_ignore_ascii_case(&a.account)));
            c.logo = slack.and_then(|(_, url)| crate::rules::fetch_image(url));
        }
        if c.logo.is_none() {
            c.logo = c.domain.as_deref().and_then(|dom| if fetch { crate::myday::site_icon_data_url(&db, dom) } else { crate::myday::cached_site_icon_data_url(&db, dom) });
        }
    }
}

/// The target an account's minutes line up with. For each of a target's sources: the share of the
/// account's minutes it was active near, and its lift (that share over how often it is active
/// near any minute). A source counts with a lift of 2 or more and a share of 10% or more, scored
/// share × lift; the best target must score 1.5 times the next. None: ask.
fn best_match(account: &HashSet<i64>, targets: &[(String, Vec<&HashSet<i64>>)], universe: &HashSet<i64>) -> Option<(String, f64)> {
    if account.len() < 30 || universe.is_empty() {
        return None;
    }
    let mut best: Vec<(f64, f64, &String)> = targets
        .iter()
        .filter_map(|(id, sets)| {
            sets.iter()
                .filter(|m| !m.is_empty())
                .filter_map(|m| {
                    let cover = near(m);
                    let share = account.iter().filter(|x| cover.contains(x)).count() as f64 / account.len() as f64;
                    let base = universe.iter().filter(|x| cover.contains(x)).count() as f64 / universe.len() as f64;
                    let lift = if base > 0.0 { share / base } else { 0.0 };
                    (lift >= 2.0 && share >= 0.1).then_some((share * lift, lift))
                })
                .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(score, lift)| (score, lift, id))
        })
        .collect();
    best.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let (score, lift, id) = best.first()?;
    let runner = best.get(1).map_or(0.0, |s| s.0);
    (*score >= 1.5 * runner).then(|| (id.to_string(), *lift))
}

/* ---------- Confirming ---------- */

/// What the person kept: projects with their kind, accounts and folders; and the answers about
/// unnamed accounts (`project` None: not one project).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Confirmed {
    pub projects: Vec<ConfirmedProject>,
    #[serde(default)]
    pub answers: Vec<Answer>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ConfirmedProject {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub accounts: Vec<AccountLink>,
    #[serde(default)]
    pub folders: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Answer {
    pub link: Option<AccountLink>,
    pub project: Option<String>,
}

/// Creates the projects and the rules that send their accounts and folders to them, so the next
/// day view already uses them. Returns the ids of the rules written.
pub fn apply(conn: &Connection, c: &Confirmed) -> Result<Vec<String>, String> {
    use crate::myday;
    use myday_core::model::cat;
    let e = |e: rusqlite::Error| e.to_string();
    let mut ids = Vec::new();
    let v3 = conn.prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'accounts'").and_then(|mut s| s.exists([])).unwrap_or(false);
    let link = |ids: &mut Vec<String>, l: &AccountLink, project: &str| -> Result<(), String> {
        let when = crate::rules::Conditions { app: Some(l.app.clone()), account: Some(l.account.clone()), ..Default::default() };
        ids.push(myday::add_category_rule(conn, &when, cat::WORK, Some(project), "").map_err(e)?);
        if v3 {
            conn.execute(
                "INSERT INTO accounts (bundle_id, pattern, dedicated, kind, exact, asked) VALUES (?1, ?2, ?3, 'dedicated', 1, 1)
                 ON CONFLICT(bundle_id, pattern) DO UPDATE SET dedicated = ?3, kind = 'dedicated', exact = 1, asked = 1",
                rusqlite::params![l.app, l.account, project],
            )
            .map_err(e)?;
        }
        Ok(())
    };
    for p in &c.projects {
        let name = p.name.trim();
        if name.is_empty() {
            continue;
        }
        myday::project_op(conn, "add", name, None, None, None, None)?;
        myday::project_op(conn, "kind", name, None, None, None, Some(&p.kind))?;
        for l in &p.accounts {
            link(&mut ids, l, name)?;
        }
        for f in &p.folders {
            let when = crate::rules::Conditions { project: Some(f.clone()), ..Default::default() };
            ids.push(myday::add_category_rule(conn, &when, cat::WORK, Some(name), "").map_err(e)?);
        }
    }
    for a in &c.answers {
        if let (Some(l), Some(p)) = (&a.link, a.project.as_deref().map(str::trim).filter(|p| !p.is_empty())) {
            myday::project_op(conn, "add", p, None, None, None, None)?;
            link(&mut ids, l, p)?;
        }
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sig(kind: Kind, name: &str, minutes: impl IntoIterator<Item = i64>) -> Signal {
        let mut s = Signal::new(kind, name);
        s.minutes = minutes.into_iter().collect();
        s
    }

    fn profile(name: &str, domain: &str, minutes: impl IntoIterator<Item = i64>) -> Signal {
        let mut s = sig(Kind::Browser, name, minutes);
        s.domain = Some(domain.into());
        s.app_label = "Chrome".into();
        s.links.push(AccountLink { app: "com.google.Chrome".into(), account: name.into() });
        s
    }

    fn repo(name: &str, parent: &str, minutes: impl IntoIterator<Item = i64>) -> Signal {
        let mut s = sig(Kind::Repo, name, minutes);
        s.aliases.push(parent.into());
        s.folders.push(format!("/Users/me/code/{parent}/{name}"));
        s.count = s.minutes.len();
        s
    }

    #[test]
    fn names_match_across_sources() {
        assert!(same_name("Glade Software", "Glade k12 \u{1F7E2}"));
        assert!(same_name("altavia.io", "Altavia"));
        assert!(same_name("hellopinecrest.com", "Pinecrest"));
        assert!(same_name("AltaVia", "Altavia"));
        assert!(same_name("glade-website", "Glade Software"));
        assert!(!same_name("Tallgrass", "Kestrel"));
        assert!(!same_name("Bedrock", "Pinecrest"));
        assert_eq!(domain_name("altavia.io"), "Altavia");
        assert_eq!(remote_owner("git@github.com:AltaVia/alta-server.git").as_deref(), Some("AltaVia"));
        assert_eq!(remote_owner("https://github.com/Ghaith-Ayadi/Myday").as_deref(), Some("Ghaith-Ayadi"));
    }

    #[test]
    fn a_work_domain_makes_a_client_and_workspaces_join_it() {
        let mut slack_ws = sig(Kind::Slack, "Glade Software", []);
        slack_ws.links.push(AccountLink { app: "com.tinyspeck.slackmacgap".into(), account: "Glade Software".into() });
        let d = group(vec![
            profile("\u{1F7E1} Personal", "gmail.com", 0..500),
            profile("altavia.io", "altavia.io", 1000..1200),
            profile("Glade k12 \u{1F7E2}", "gladek12.com", 2000..2100),
            slack_ws,
            sig(Kind::Slack, "Altavia", []),
            sig(Kind::Slack, "Kestrel", []),
            sig(Kind::Notion, "Ghaith's Workspace", []),
            sig(Kind::Notion, "sam rivera\u{2019}s Notion", []),
            repo("Brand", "Altavia", 1100..1150),
            repo("glade-website", "Personal", 2050..2120),
            repo("Bedrock", "Personal", 3000..3200),
            repo("tiny", "Personal", 4000..4005),
        ]);
        let names: Vec<(&str, &str)> = d.candidates.iter().map(|c| (c.name.as_str(), c.kind.as_str())).collect();
        assert_eq!(names, vec![("Altavia", "client"), ("Glade Software", "client"), ("Kestrel", "client"), ("Bedrock", "personal")]);
        let glade = &d.candidates[1];
        assert_eq!(glade.evidence.iter().map(|e| e.source.as_str()).collect::<Vec<_>>(), vec!["chrome", "slack", "git"]);
        assert!(glade.accounts.iter().any(|a| a.account == "Glade Software"));
        assert_eq!(glade.folders, vec!["/Users/me/code/Personal/glade-website".to_string()]);
        assert_eq!(d.candidates[0].folders, vec!["/Users/me/code/Altavia/Brand".to_string()]);
        // The personal profile and "Ghaith's Workspace" are not projects; a repo under an hour is not either.
        assert!(!d.candidates.iter().any(|c| c.name.contains("Personal") || c.name.contains("Workspace") || c.name == "tiny"));
    }

    #[test]
    fn an_unnamed_account_gets_the_client_it_lines_up_with_or_is_asked_about() {
        // Work happens in the altavia.io profile at 1000-1400; a second Claude account is used then.
        let mut claude2 = sig(Kind::Claude, "Claude account 2", (1000..1400).step_by(3));
        claude2.links.push(AccountLink { app: "com.anthropic.claudefordesktop".into(), account: "cf60".into() });
        // A first account used all over the place: no clear lead.
        let claude1 = sig(Kind::Claude, "Claude account 1", (0..5000).step_by(40));
        let figma = sig(Kind::Figma, "Figma account 1", [5]);
        let d = group(vec![
            profile("\u{1F7E1} Personal", "gmail.com", (0..5000).step_by(7)),
            profile("altavia.io", "altavia.io", (1000..1400).step_by(5)),
            profile("tallgrass.com", "tallgrass.com", (3000..3100).step_by(5)),
            claude2,
            claude1,
            figma,
        ]);
        let q = |label: &str| d.questions.iter().find(|q| q.label == label).unwrap();
        assert_eq!(q("Claude account 2").guess.as_deref(), Some("altavia"));
        assert!(q("Claude account 2").lift.unwrap() >= 2.0);
        assert_eq!(q("Claude account 2").link.as_ref().unwrap().account, "cf60");
        assert_eq!(q("Claude account 1").guess, None);
        // One minute of Figma is not enough to guess from.
        assert_eq!(q("Figma account 1").guess, None);
    }

    #[test]
    fn the_headline_clues_are_the_folder_then_the_guessed_projects_profile_and_repos() {
        // Altavia work: the altavia.io profile and the altavia-clarity repo at 1000-1400. A Glade repo
        // is busy then too, but must not lead a question that guesses Altavia.
        let mut claude = sig(Kind::Claude, "Claude account 2", (1000..1400).step_by(3));
        claude.sessions = vec![("~/code/Altavia".into(), 17), ("~/code".into(), 16)];
        let mut glade = profile("Glade k12", "gladek12.com", 5000..5100);
        glade.name = "Glade k12".into();
        let d = group(vec![
            profile("\u{1F7E1} Personal", "gmail.com", (0..6000).step_by(7)),
            profile("altavia.io", "altavia.io", (1000..1400).step_by(5)),
            glade,
            repo("glade-platform", "glade", (1150..1300).step_by(2)),
            repo("altavia-clarity", "Altavia", (1100..1300).step_by(4)),
            claude,
        ]);
        let q = &d.questions[0];
        assert_eq!(q.guess.as_deref(), Some("altavia"));
        let lead: Vec<&str> = q.headline.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(lead, vec!["~/code/Altavia · 17 sessions", "Chrome profile altavia.io · open alongside 100%"]);
        // The Glade repo is still a clue, just not a headline one.
        assert!(q.clues.iter().any(|c| c.label.starts_with("glade-platform repo")));
        assert_eq!(q.summary.as_deref(), Some("works in ~/code/Altavia with the altavia.io profile open"));
    }

    #[test]
    fn readers_take_names_and_times_from_a_fixture_home() {
        let home = std::env::temp_dir().join(format!("myday-discover-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let chrome = home.join("Library/Application Support/Google/Chrome");
        std::fs::create_dir_all(chrome.join("Profile 1")).unwrap();
        std::fs::write(
            chrome.join("Local State"),
            r#"{"profile":{"info_cache":{"Default":{"name":"Me","user_name":"me@gmail.com","hosted_domain":"NO_HOSTED_DOMAIN"},"Profile 1":{"name":"Work","user_name":"me@acme.dev","gaia_given_name":"Sam"}}}}"#,
        )
        .unwrap();
        let now_s: i64 = 1_800_000_000;
        // The personal profile, used at other times.
        std::fs::create_dir_all(chrome.join("Default")).unwrap();
        let conn = Connection::open(chrome.join("Default/History")).unwrap();
        conn.execute_batch("CREATE TABLE visits (id INTEGER PRIMARY KEY, url INTEGER, visit_time INTEGER)").unwrap();
        for k in 0..200 {
            conn.execute("INSERT INTO visits (url, visit_time) VALUES (1, ?1)", [(now_s - 86_400 + k * 60 + 11_644_473_600) * 1_000_000]).unwrap();
        }
        drop(conn);
        let conn = Connection::open(chrome.join("Profile 1/History")).unwrap();
        conn.execute_batch("CREATE TABLE visits (id INTEGER PRIMARY KEY, url INTEGER, visit_time INTEGER)").unwrap();
        for k in 0..90 {
            let t = (now_s - 3600 + k * 60 + 11_644_473_600) * 1_000_000;
            conn.execute("INSERT INTO visits (url, visit_time) VALUES (1, ?1)", [t]).unwrap();
        }
        // A visit older than 28 days does not count.
        conn.execute("INSERT INTO visits (url, visit_time) VALUES (1, ?1)", [(now_s - 40 * 86_400 + 11_644_473_600) * 1_000_000]).unwrap();
        drop(conn);
        let slack = home.join("Library/Application Support/Slack/storage");
        std::fs::create_dir_all(&slack).unwrap();
        std::fs::write(slack.join("root-state.json"), r#"{"workspaces":{"T1":{"name":"Acme"},"T2":{"name":"Side Gig"}}}"#).unwrap();
        let claude = home.join("Library/Application Support/Claude/claude-code-sessions/acct-1/org-1");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::write(claude.join("local_a.json"), format!(r#"{{"cwd":"/x/acme-api","cliSessionId":"s1","createdAt":{}}}"#, (now_s - 3000) * 1000)).unwrap();
        let tr = home.join(".claude/projects/-x-acme-api");
        std::fs::create_dir_all(&tr).unwrap();
        let line = |s: i64| format!("{{\"type\":\"user\",\"timestamp\":\"{}\"}}\n", chrono::DateTime::from_timestamp(s, 0).unwrap().to_rfc3339());
        std::fs::write(tr.join("s1.jsonl"), (0..40).map(|k| line(now_s - 3000 + k * 60)).collect::<String>()).unwrap();

        let roots = Roots { home: home.clone(), now_s, notion: vec![("Acme".into(), 120)], logos: false };
        let d = discover(&roots);
        let acme = d.candidates.iter().find(|c| c.kind == "client").unwrap();
        assert_eq!(acme.name, "Acme");
        assert_eq!(acme.evidence.iter().map(|e| e.source.as_str()).collect::<Vec<_>>(), vec!["chrome", "slack", "notion"]);
        assert!(acme.accounts.contains(&AccountLink { app: "com.google.Chrome".into(), account: "Sam (Work)".into() }));
        assert!((acme.hours - 1.5).abs() < 0.01, "{}", acme.hours);
        assert!(d.candidates.iter().any(|c| c.name == "Side Gig"));
        let q = &d.questions[0];
        assert_eq!(q.label, "Claude account 1");
        assert_eq!(q.guess.as_deref(), Some("acme"));
        // The clues: where its sessions ran, and the profile open alongside.
        assert_eq!(q.clues[0], Evidence { source: "folder".into(), label: "/x/acme-api · 1 session".into() });
        assert!(q.clues.iter().any(|c| c.source == "chrome" && c.label == "Chrome profile Work · open alongside 100%"), "{:?}", q.clues);
        assert_eq!(q.summary.as_deref(), Some("works in /x/acme-api with the Work profile open"));
        assert!(q.first_at.is_some() && q.last_at >= q.first_at);
        // The copies of History are gone.
        assert!(!std::env::temp_dir().join(format!("myday-discover-{}", std::process::id())).exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn confirming_writes_projects_and_rules() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let c = Confirmed {
            projects: vec![ConfirmedProject {
                name: "Altavia".into(),
                kind: "client".into(),
                accounts: vec![AccountLink { app: "com.google.Chrome".into(), account: "altavia.io".into() }],
                folders: vec!["/Users/me/code/Altavia".into()],
            }],
            answers: vec![Answer { link: Some(AccountLink { app: "com.anthropic.claudefordesktop".into(), account: "cf60".into() }), project: Some("Altavia".into()) }],
        };
        let ids = apply(&conn, &c).unwrap();
        assert_eq!(ids.len(), 3);
        let info = crate::myday::project_infos(&conn);
        assert_eq!(info.iter().find(|p| p.name == "Altavia").map(|p| p.kind.as_str()), Some("client"));
        let rules = crate::myday::category_rules(&conn).unwrap();
        assert!(rules.iter().all(|r| r.project.as_deref() == Some("Altavia") && r.category == "work"));
        assert!(rules.iter().any(|r| r.when.project.as_deref() == Some("/Users/me/code/Altavia")));
        assert!(rules.iter().any(|r| r.when.account.as_deref() == Some("cf60")));
    }

    /// This Mac, for real. `cargo test discover_live -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn discover_live() {
        let d = discover_projects();
        for c in &d.candidates {
            println!("{:8} {:24} {:6.1} h logo:{:5} {}", c.kind, c.name, c.hours, c.logo.is_some(), c.evidence.iter().map(|e| e.label.as_str()).collect::<Vec<_>>().join(" | "));
        }
        for q in &d.questions {
            println!("question {:18} guess {:?} lift {:?} ({:.1} h) {:?}", q.label, q.guess, q.lift, q.hours, q.summary);
            for c in &q.clues {
                println!("    {:7} {}", c.source, c.label);
            }
        }
        if let Ok(path) = std::env::var("MYDAY_DISCOVER_OUT") {
            std::fs::write(path, serde_json::to_vec_pretty(&d).unwrap()).unwrap();
        }
    }
}

