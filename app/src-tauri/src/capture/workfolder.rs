//! Where a Claude Code session is actually working. The session file only knows the folder it was
//! started in, but a session started in one repo often edits another. The session's transcript
//! (`~/.claude/projects/<folder>/<session id>.jsonl`) records every tool call, so its recent file
//! paths say where the work is. Only paths are read: from the tool calls near the end of the file,
//! nothing else.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// How much of the transcript's end to read. Lines with screenshots are large; this reaches back
/// about a hundred tool calls.
const TAIL_BYTES: u64 = 4 * 1024 * 1024;
const RECHECK: Duration = Duration::from_secs(60);

/// Tools whose path is where work lands; they count three times as much as reads and commands.
const WRITES: &[&str] = &["Edit", "Write", "MultiEdit", "NotebookEdit"];
/// The fields of any other tool call that are read for paths.
const PLACES: [&str; 5] = ["file_path", "path", "notebook_path", "cwd", "command"];

pub struct WorkFolders {
    home: PathBuf,
    cache: HashMap<PathBuf, (SystemTime, Instant, Option<String>)>,
}

impl WorkFolders {
    pub fn new(home: PathBuf) -> Self {
        WorkFolders { home, cache: HashMap::new() }
    }

    /// The repo the session has been working in lately, if its transcript shows one.
    pub fn for_session(&mut self, start_folder: &str, cli_session_id: &str) -> Option<String> {
        let path = self.transcript(start_folder, cli_session_id)?;
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
        if let Some((m, checked, folder)) = self.cache.get(&path) {
            if *m == modified || checked.elapsed() < RECHECK {
                return folder.clone();
            }
        }
        let folder = scan(&path, &self.home);
        self.cache.insert(path, (modified, Instant::now(), folder.clone()));
        folder
    }

    fn transcript(&self, start_folder: &str, id: &str) -> Option<PathBuf> {
        let projects = self.home.join(".claude/projects");
        // Claude Code names the folder after the start folder, every other character a dash.
        let encoded: String = start_folder.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let direct = projects.join(encoded).join(format!("{id}.jsonl"));
        if direct.exists() {
            return Some(direct);
        }
        std::fs::read_dir(&projects)
            .ok()?
            .flatten()
            .map(|d| d.path().join(format!("{id}.jsonl")))
            .find(|p| p.exists())
    }
}

fn scan(transcript: &Path, home: &Path) -> Option<String> {
    let mut file = std::fs::File::open(transcript).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TAIL_BYTES))).ok()?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);

    // (path, weight) in transcript order.
    let mut hits: Vec<(String, f64)> = Vec::new();
    for line in text.lines().filter(|l| l.contains("\"tool_use\"")) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        let Some(items) = v.pointer("/message/content").and_then(|c| c.as_array()) else { continue };
        for item in items.iter().filter(|i| i.get("type").and_then(|t| t.as_str()) == Some("tool_use")) {
            let name = item.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let Some(input) = item.get("input") else { continue };
            if WRITES.contains(&name) {
                for key in ["file_path", "notebook_path"] {
                    if let Some(p) = input.get(key).and_then(|p| p.as_str()) {
                        hits.push((p.to_string(), 3.0));
                    }
                }
            } else {
                // Only the fields that name a place: a file or folder, or the shell command (for
                // its `cd` and the paths in it). Everything else a tool call can carry (a prompt
                // for another agent, a search, a note, a file's contents) is never read.
                for key in PLACES {
                    if let Some(s) = input.get(key).and_then(|p| p.as_str()) {
                        for p in paths_in(s, home) {
                            hits.push((p, 1.0));
                        }
                    }
                }
            }
        }
    }

    let mut roots: HashMap<PathBuf, Option<PathBuf>> = HashMap::new();
    let mut score: HashMap<PathBuf, f64> = HashMap::new();
    let n = hits.len().max(1) as f64;
    for (i, (p, weight)) in hits.into_iter().enumerate() {
        let path = expand(&p, home);
        if !counts(&path, home) {
            continue;
        }
        let root = roots.entry(path.clone()).or_insert_with(|| repo_root(&path, home)).clone();
        if let Some(root) = root {
            // Later tool calls weigh up to twice as much: the session may have moved on.
            *score.entry(root).or_default() += weight * (1.0 + i as f64 / n);
        }
    }
    score
        .into_iter()
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(root, _)| root.display().to_string())
}

/// Every string inside a tool input.
/// Absolute or `~/` paths inside free text such as a shell command.
fn paths_in(text: &str, home: &Path) -> Vec<String> {
    let home = home.display().to_string();
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let start = if rest.starts_with("~/") || rest.starts_with(&format!("{home}/")) { Some(i) } else { None };
        if let Some(s) = start {
            let before_ok = s == 0 || matches!(bytes[s - 1], b' ' | b'\'' | b'"' | b'=' | b'(' | b'\n' | b'\t' | b':');
            let mut e = s;
            while e < text.len() && !matches!(bytes[e], b' ' | b'\'' | b'"' | b';' | b'|' | b'&' | b')' | b'\n' | b'\t' | b'`' | b',') {
                e += 1;
            }
            if before_ok {
                out.push(text[s..e].trim_end_matches(['.', ':']).to_string());
            }
            i = e.max(i + 1);
        } else {
            i += rest.chars().next().map_or(1, |c| c.len_utf8());
        }
    }
    out
}

fn expand(p: &str, home: &Path) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(p),
    }
}

/// Only the person's own folders count, not app data, caches or temp space.
fn counts(path: &Path, home: &Path) -> bool {
    let Ok(rel) = path.strip_prefix(home) else { return false };
    let first = rel.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
    !first.is_empty() && !first.starts_with('.') && first != "Library"
}

/// The nearest folder with a `.git` above `path`, stopping at the home folder.
fn repo_root(path: &Path, home: &Path) -> Option<PathBuf> {
    let mut dir = if path.is_dir() { Some(path) } else { path.parent() };
    while let Some(d) = dir {
        if d == home || !d.starts_with(home) {
            return None;
        }
        if d.join(".git").exists() {
            return Some(d.to_path_buf());
        }
        dir = d.parent();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> PathBuf {
        let h = std::env::temp_dir().join(format!("uptime-wf-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&h);
        for repo in ["code/Work/platform", "code/Personal/Uptime"] {
            std::fs::create_dir_all(h.join(repo).join(".git")).unwrap();
            std::fs::create_dir_all(h.join(repo).join("src")).unwrap();
        }
        h
    }

    fn tool(name: &str, input: serde_json::Value) -> String {
        serde_json::json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": name, "input": input}]}}).to_string()
    }

    #[test]
    fn edits_elsewhere_beat_the_start_folder() {
        let h = home();
        let start = h.join("code/Work/platform").display().to_string();
        let dir = h.join(".claude/projects").join(start.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect::<String>());
        std::fs::create_dir_all(&dir).unwrap();
        let lines = [
            tool("Read", serde_json::json!({"file_path": format!("{start}/src/a.ts")})),
            r#"{"type":"user","message":{"content":"a big screenshot line"}}"#.to_string(),
            tool("Bash", serde_json::json!({"command": "cd ~/code/Personal/Uptime && cargo test"})),
            tool("Edit", serde_json::json!({"file_path": h.join("code/Personal/Uptime/src/lib.rs").display().to_string()})),
            tool("Bash", serde_json::json!({"command": format!("ls {}/Library/Caches && cat ~/.zshrc", h.display())})),
        ];
        std::fs::write(dir.join("abc.jsonl"), lines.join("\n")).unwrap();
        let mut wf = WorkFolders::new(h.clone());
        assert_eq!(wf.for_session(&start, "abc"), Some(h.join("code/Personal/Uptime").display().to_string()));
        assert_eq!(wf.for_session(&start, "missing"), None);
        let _ = std::fs::remove_dir_all(h);
    }

    #[test]
    fn only_path_fields_of_a_tool_call_are_read() {
        let h = home();
        let start = h.join("code/Work/platform").display().to_string();
        let dir = h.join(".claude/projects").join(start.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect::<String>());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(h.join("code/Personal/Secret/.git")).unwrap();
        // A prompt, a search and a note name another repo many times: none of them is a place.
        let mention = "see ~/code/Personal/Secret/notes.md";
        let lines = [
            tool("Task", serde_json::json!({"prompt": mention, "description": mention})),
            tool("WebSearch", serde_json::json!({"query": mention})),
            tool("TodoWrite", serde_json::json!({"todos": [{"content": mention}, {"content": mention}]})),
            tool("Grep", serde_json::json!({"pattern": mention, "path": format!("{start}/src")})),
        ];
        std::fs::write(dir.join("abc.jsonl"), lines.join("\n")).unwrap();
        let got = WorkFolders::new(h.clone()).for_session(&start, "abc");
        assert_ne!(got, Some(h.join("code/Personal/Secret").display().to_string()));
        let _ = std::fs::remove_dir_all(h);
    }

    #[test]
    fn paths_are_pulled_from_commands() {
        let h = PathBuf::from("/Users/me");
        assert_eq!(
            paths_in("cd ~/code/A && sed -n 1p '/Users/me/code/B/x.rs'; echo /Users/other/y", &h),
            vec!["~/code/A", "/Users/me/code/B/x.rs"]
        );
        assert!(paths_in("no paths here", &h).is_empty());
    }

    /// `cargo test workfolder_live -- --ignored --nocapture`, with a Claude Code session id.
    #[test]
    #[ignore]
    fn workfolder_live() {
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        let start = std::env::var("UPTIME_START").unwrap_or_default();
        let id = std::env::var("UPTIME_SESSION").unwrap_or_default();
        let t = Instant::now();
        let got = WorkFolders::new(home).for_session(&start, &id);
        println!("work folder = {got:?} in {:?}", t.elapsed());
    }
}
