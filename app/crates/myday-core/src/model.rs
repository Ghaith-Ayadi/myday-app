//! The shared vocabulary: categories, windows, events and labels.

use serde::{Deserialize, Serialize};

pub const MINUTE: i64 = 60_000;
pub const HOUR: i64 = 60 * MINUTE;

/// Built-in category ids. Users can add more (see [`CategoryDef`]).
pub mod cat {
    pub const WORK: &str = "work";
    pub const PLAY: &str = "play";
    pub const SLEEP: &str = "sleep";
    pub const MOVE: &str = "move";
    pub const PEOPLE: &str = "people";
    pub const OTHER: &str = "other";
    /// Time the matcher cannot sort into Work, Play or another category yet (under
    /// `Label::ASK`). It counts in no other tile; Quick check asks about it.
    pub const UNSORTED: &str = "unsorted";
    pub const UNTRACKED: &str = "untracked";
}

/// Exclusive categories take turns and add up to 24 h; overlays ride on top of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CategoryKind {
    Exclusive,
    Overlay,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CategoryDef {
    pub id: String,
    pub name: String,
    pub color: String,
    pub kind: CategoryKind,
    /// The five parts of a human day (plus Other and Untracked) cannot be removed.
    pub builtin: bool,
}

impl CategoryDef {
    fn builtin(id: &str, name: &str, color: &str, kind: CategoryKind) -> Self {
        CategoryDef {
            id: id.into(),
            name: name.into(),
            color: color.into(),
            kind,
            builtin: true,
        }
    }
}

/// The built-in categories, in display order.
pub fn builtin_categories() -> Vec<CategoryDef> {
    use CategoryKind::*;
    vec![
        CategoryDef::builtin(cat::WORK, "Work", "#4766d1", Exclusive),
        CategoryDef::builtin(cat::PLAY, "Play", "#e08a2c", Exclusive),
        CategoryDef::builtin(cat::SLEEP, "Sleep", "#7a62c2", Exclusive),
        CategoryDef::builtin(cat::MOVE, "Move", "#179c8f", Overlay),
        CategoryDef::builtin(cat::PEOPLE, "People", "#d1528a", Overlay),
        CategoryDef::builtin(cat::OTHER, "Other", "#9a9ca0", Exclusive),
        CategoryDef::builtin(cat::UNSORTED, "Unsorted", "#b7ab97", Exclusive),
        CategoryDef::builtin(cat::UNTRACKED, "Untracked", "#d6d6d3", Exclusive),
    ]
}

/// The categories a window can be labeled with (exclusive ones, minus sleep, untracked and
/// unsorted: Unsorted is what the matcher says when it cannot tell, never an answer you pick).
pub fn window_categories(all: &[CategoryDef]) -> Vec<String> {
    all.iter()
        .filter(|c| {
            c.kind == CategoryKind::Exclusive
                && c.id != cat::SLEEP
                && c.id != cat::UNTRACKED
                && c.id != cat::UNSORTED
        })
        .map(|c| c.id.clone())
        .collect()
}

/// One stretch with one app and window in front: a Mac session row.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Window {
    pub id: i64,
    #[serde(default)]
    pub device_id: String,
    pub bundle_id: String,
    pub app_name: String,
    pub title: Option<String>,
    pub domain: Option<String>,
    /// The work folder (Claude Code, Cursor), when the app tells us.
    pub project: Option<String>,
    pub account: Option<String>,
    /// Unix ms, UTC.
    pub start: i64,
    pub end: i64,
    /// Minutes east of UTC where the window was recorded.
    #[serde(default)]
    pub utc_offset_min: i32,
    /// OCR text read from Lite screenshots during this window, when there is any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_text: Option<String>,
    /// A private browser window: time only, no title, address or domain (see `capture::private`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
}

impl Window {
    pub fn ms(&self) -> i64 {
        (self.end - self.start).max(0)
    }

    /// What identifies "the same window" for learned fixes: app, title, site, folder, account.
    pub fn key(&self) -> String {
        format!(
            "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
            self.bundle_id,
            self.title.as_deref().unwrap_or(""),
            self.domain.as_deref().unwrap_or(""),
            self.project.as_deref().unwrap_or(""),
            self.account.as_deref().unwrap_or("")
        )
    }

    /// The plain block name (Q85): "App · window title", or the site for browsers.
    pub fn plain_label(&self) -> String {
        let title = self.title.as_deref().map(clean_title).unwrap_or_default();
        let title = title.as_str();
        let app = self.app_name.trim();
        if title.is_empty() || title == app {
            match &self.domain {
                Some(d) => format!("{app} · {d}"),
                None => app.to_string(),
            }
        } else {
            format!("{app} · {title}")
        }
    }

    /// The text the classifier and the batch model see.
    pub fn features_text(&self, local_hour: i64, weekend: bool) -> String {
        format!(
            "app={} dom={} acct={} fold={} h={} wd={} | {}",
            self.bundle_id,
            self.domain.as_deref().unwrap_or(""),
            self.account.as_deref().unwrap_or(""),
            self.project.as_deref().map(folder_name).unwrap_or(""),
            local_hour / 3,
            if weekend { "we" } else { "wd" },
            self.title.as_deref().unwrap_or("")
        )
    }
}

/// A window title without what the app or the browser adds around it, so one chat, page or
/// person reads the same whatever its state: an unread count in front ("(1) Sam | Messenger",
/// "(15) Unibox · Warmbly"), Gmail's "Inbox (3)", and Chrome's tab notes at the end ("- Audio
/// playing", "- High memory usage - 1.0 GB", "- Part of group Work"), plus invisible direction
/// marks. Titles are stored as captured; this runs when they are shown, so old days read clean too.
pub fn clean_title(title: &str) -> String {
    const MARKS: &[char] = &['\u{200e}', '\u{200f}', '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}', '\u{feff}'];
    // Chrome's notes, last first; "Part of group" names the group, so it runs to the end.
    const TAILS: &[&str] = &[
        " - High memory usage",
        " - Memory usage",
        " - Audio playing",
        " - Audio muted",
        " - Camera or microphone recording",
        " - Camera and microphone recording",
        " - Camera recording",
        " - Microphone recording",
        " - Sharing your screen",
        " - Bluetooth device connected",
        " - Network error",
        " - Part of group ",
    ];
    let mut t: String = title.chars().filter(|c| !MARKS.contains(c)).collect::<String>().trim().to_string();
    loop {
        let cut = TAILS.iter().filter_map(|tail| t.rfind(tail)).filter(|&i| i > 0).min();
        match cut {
            Some(i) => t.truncate(i),
            None => break,
        }
        t = t.trim_end().to_string();
    }
    // "(1) ", "(99+) " in front.
    if let Some(rest) = t.strip_prefix('(') {
        if let Some(close) = rest.find(") ") {
            let plus = rest[..close].ends_with('+');
            let inside = rest[..close].trim_end_matches('+');
            // Up to 999, or "99+": a year like "(2024) report" is part of the title.
            if !inside.is_empty() && (inside.len() <= 3 || plus) && inside.bytes().all(|b| b.is_ascii_digit()) {
                t = rest[close + 2..].trim_start().to_string();
            }
        }
    }
    // Gmail and its kin: "Inbox (3) - you@x - Gmail".
    while let Some(i) = t.find("Inbox (") {
        let after = &t[i + 7..];
        let Some(close) = after.find(')') else { break };
        let inside = after[..close].trim_end_matches('+');
        if inside.is_empty() || !inside.bytes().all(|b| b.is_ascii_digit()) {
            break;
        }
        t.replace_range(i + 5..i + 7 + close + 1, "");
    }
    if t.is_empty() {
        title.trim().to_string()
    } else {
        t
    }
}

/// The last path component of a folder, its project name.
pub fn folder_name(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
}

/// A span with nobody at the Mac.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Away {
    /// idle | locked | sleep (the Mac's sleep, not yours).
    pub kind: String,
    pub start: i64,
    pub end: i64,
}

/// An event from another source: the iPhone, Apple Health, places, calendar.
///
/// Kinds: `health.sleep`, `health.workout`, `health.steps`, `health.mindful`, `place.visit`,
/// `phone.usage` (a Screen Time threshold by category), `calendar.event`, `call`, `mic.in_use`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Event {
    /// A unique id (device id + local id), so the same event arriving twice is ignored.
    pub id: String,
    pub device_id: String,
    pub kind: String,
    pub start: i64,
    pub end: i64,
    #[serde(default)]
    pub utc_offset_min: i32,
    #[serde(default)]
    pub zone: String,
    /// A number for the kind: steps, minutes, a Screen Time threshold.
    #[serde(default)]
    pub value: Option<f64>,
    /// A short label: workout type, place name, phone category. Never message content.
    #[serde(default)]
    pub label: Option<String>,
    /// The source app or device, e.g. "Apple Watch".
    #[serde(default)]
    pub source: Option<String>,
    /// Estimated by Myday (sleep from inactivity), not measured.
    #[serde(default)]
    pub estimated: bool,
}

/// Where a label came from, strongest first (Q31: your edit > rule > AI).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// You fixed this block.
    Edit,
    /// One of your rules.
    Rule,
    /// The batch model (Qwen), stored with its model version.
    Ai,
    /// A fix you made on the same window before.
    Learned,
    /// The per-user classifier.
    Classifier,
    /// The shipped catalog.
    Catalog,
    /// Nothing knew; the default.
    Default,
}

/// What a window (or block) is, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Label {
    pub category: String,
    /// A project name, for work.
    pub project: Option<String>,
    /// 0..1, how sure the engine is. Matcher v3: how sure it is of the category alone (see
    /// `split`); the old engine: of the whole label.
    pub confidence: f64,
    pub source: Source,
    /// One line on why: "Rule: Slack workspace Altavia", "Catalog: YouTube is usually play".
    pub why: String,
    /// For AI labels, the model and version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Matcher v3: the rungs that spoke, in order (empty for labels from the old engine).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trace: Vec<TraceStep>,
    /// Matcher v3: how sure it is of the category and, apart from it, of the project, plus the
    /// category it leans to when it says Unsorted. None for the old engine and old stored labels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<Sureness>,
}

/// Two confidences, never mixed: the category (Work, Play, ...) and the project inside Work. An
/// unsure project never makes the category unsure, and the other way round.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sureness {
    pub category: f64,
    /// Only for Work: how sure the project is (the catch-all project is fairly sure at most).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<f64>,
    /// When the category is Unsorted: the category the evidence leans to, if any. Quick check
    /// pre-selects it; it never counts anywhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lean: Option<String>,
}

/// One rung of the v3 ladder that had something to say about a window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceStep {
    /// Which rung: "edit", "narrow rule", "firm class", "account", ...
    pub rung: String,
    /// What it said: "work", "Glade Software", "unsure", "no opinion"...
    pub verdict: String,
    /// Titles, apps, sites and accounts only; never message content.
    pub evidence: String,
}

impl Label {
    /// Labels below this go to the batch engine, then to Quick check.
    pub const SURE: f64 = 0.8;

    /// The one "can't tell" line (Ayadi, Dec 6): a category under it is Unsorted, and Quick check
    /// asks about a category or a project under it.
    pub const ASK: f64 = 0.6;

    pub fn unsure(&self) -> bool {
        self.confidence < Self::SURE
    }

    /// Under the one 60% line, for the category or (Work) the project: what Quick check asks about,
    /// and so what the day calls "unsure". One line for both, so "unsure about 14m" never sits
    /// beside "Nothing to check" (a tester, Dec 7).
    pub fn to_ask(&self) -> bool {
        self.category_confidence() < Self::ASK || self.project_confidence().is_some_and(|p| p < Self::ASK)
    }

    /// How sure the category is.
    pub fn category_confidence(&self) -> f64 {
        self.split.as_ref().map_or(self.confidence, |s| s.category)
    }

    /// How sure the project is, for Work (the old engine has one number for both).
    pub fn project_confidence(&self) -> Option<f64> {
        if self.category != cat::WORK {
            return None;
        }
        match &self.split {
            Some(s) => s.project,
            None => Some(self.confidence),
        }
    }

    /// The category an Unsorted label leans to.
    pub fn lean(&self) -> Option<&str> {
        self.split.as_ref().and_then(|s| s.lean.as_deref())
    }

    /// Trace rung and verdict the v3 engine writes when a window sits in a git repo that no
    /// project, alias or folder rule names yet.
    pub const UNKNOWN_REPO_RUNG: &'static str = "project: repo";
    pub const UNKNOWN_REPO_VERDICT: &'static str = "unknown repo";

    /// The project this label names when it stands on real evidence (your edit, fix or rule, a
    /// repo, an account, title words, a Claude project, the windows around it), else none. The
    /// classifier, the local AI, a mixed-account hint, screen text and the catch-all are weak hints
    /// and never name a project in a guess or an option. A label with no trace (the old engine)
    /// is judged by its source: a default or AI project is a guess.
    pub fn evidenced_project(&self) -> Option<&str> {
        let project = self.project.as_deref()?;
        let decider = self.trace.iter().find_map(|t| t.rung.strip_prefix("project: ").filter(|r| *r != "unsure"));
        let weak = match decider {
            Some(rung) => matches!(rung, "classifier" | "local AI" | "mixed account hint" | "screen words" | "catch-all"),
            None => self.trace.is_empty() && matches!(self.source, Source::Default | Source::Ai),
        };
        (!weak).then_some(project)
    }

    /// The repo folder this label could not map to a project (Quick check asks once per repo).
    pub fn unknown_repo(&self) -> Option<&str> {
        self.trace
            .iter()
            .find(|t| t.rung == Self::UNKNOWN_REPO_RUNG && t.verdict == Self::UNKNOWN_REPO_VERDICT)
            .map(|t| t.evidence.as_str())
    }
}

/// A window with its label, the input of the merge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Labeled {
    pub window: Window,
    pub label: Label,
}

/// Your edit of a span of time: it beats every engine for windows inside it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Override {
    pub id: String,
    pub start: i64,
    pub end: i64,
    pub category: String,
    pub project: Option<String>,
    /// relabel | add (a manual block for time nothing recorded).
    pub kind: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[cfg(test)]
mod title_tests {
    use super::*;

    #[test]
    fn a_title_reads_the_same_whatever_the_unread_count_or_tab_state() {
        for (raw, clean) in [
            ("(1) Sam Rivera | Messenger", "Sam Rivera | Messenger"),
            ("Sam Rivera | Messenger", "Sam Rivera | Messenger"),
            ("\u{200e}(12) Sam Rivera | Messenger", "Sam Rivera | Messenger"),
            ("(99+) WhatsApp", "WhatsApp"),
            ("(1) Nora Bell | Messenger - High memory usage - 1.0 GB", "Nora Bell | Messenger"),
            ("(1) Instagram • Messages - High memory usage - 826 MB", "Instagram • Messages"),
            ("Song - YouTube - Audio playing - High memory usage - 853 MB", "Song - YouTube"),
            ("Setup - Notion - Part of group ✅Platform setup - work", "Setup - Notion"),
            ("(564) Inbox | me@x.com | Proton Mail", "Inbox | me@x.com | Proton Mail"),
            ("Inbox (1) - me@gmail.com - Gmail", "Inbox - me@gmail.com - Gmail"),
            // Real titles keep their brackets.
            ("Home Server Purchase Research (1)", "Home Server Purchase Research (1)"),
            ("(Draft) plan", "(Draft) plan"),
            ("(2024) report", "(2024) report"),
            ("(1)", "(1)"),
            ("High memory usage", "High memory usage"),
        ] {
            assert_eq!(clean_title(raw), clean, "{raw}");
        }
    }

    #[test]
    fn the_same_chat_with_and_without_a_badge_has_one_label() {
        let w = |title: &str| Window { app_name: "Google Chrome".into(), title: Some(title.into()), ..Default::default() };
        assert_eq!(w("(1) Sam Rivera | Messenger").plain_label(), w("Sam Rivera | Messenger").plain_label());
    }
}
