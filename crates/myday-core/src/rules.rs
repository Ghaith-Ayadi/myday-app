//! Rules: conditions on a window's fields and what they make it. Rules are applied when time is
//! shown, never stored on windows, so editing a rule re-sorts all history at once.

use serde::{Deserialize, Serialize};

use crate::model::{cat, Window};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Conditions {
    /// Bundle id, exact.
    pub app: Option<String>,
    /// The domain or any of its subdomains.
    pub domain: Option<String>,
    /// Account as stored (Chrome profile, Slack workspace, Claude account id), exact.
    pub account: Option<String>,
    /// A folder; the project must be it or inside it.
    pub project: Option<String>,
    /// Case-insensitive substring of the window title.
    pub title: Option<String>,
}

/// What a rule is matched against: one window's fields.
pub struct Facts<'a> {
    pub app: &'a str,
    pub domain: Option<&'a str>,
    pub account: Option<&'a str>,
    pub project: Option<&'a str>,
    pub title: Option<&'a str>,
}

impl<'a> Facts<'a> {
    pub fn of(w: &'a Window) -> Self {
        Facts { app: &w.bundle_id, domain: w.domain.as_deref(), account: w.account.as_deref(), project: w.project.as_deref(), title: w.title.as_deref() }
    }
}

impl Conditions {
    pub fn is_empty(&self) -> bool {
        self.app.is_none() && self.domain.is_none() && self.account.is_none() && self.project.is_none() && self.title.is_none()
    }

    pub fn matches(&self, f: &Facts) -> bool {
        if self.is_empty() {
            return false;
        }
        if let Some(a) = &self.app {
            if a != f.app {
                return false;
            }
        }
        if let Some(d) = &self.domain {
            let d = d.trim_start_matches("www.").to_lowercase();
            match f.domain {
                // "localhost" also matches each port, "localhost:3000".
                Some(fd) if fd == d || fd.ends_with(&format!(".{d}")) || fd.starts_with(&format!("{d}:")) => {}
                _ => return false,
            }
        }
        if let Some(a) = &self.account {
            if f.account != Some(a.as_str()) {
                return false;
            }
        }
        if let Some(p) = &self.project {
            let p = p.trim_end_matches('/');
            match f.project {
                Some(fp) if fp == p || fp.starts_with(&format!("{p}/")) => {}
                _ => return false,
            }
        }
        if let Some(t) = &self.title {
            match f.title {
                Some(ft) if ft.to_lowercase().contains(&t.to_lowercase()) => {}
                _ => return false,
            }
        }
        true
    }

    /// How the conditions read: "youtube.com, title has \"Claude Code\"".
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if let Some(a) = &self.app {
            parts.push(format!("app {a}"));
        }
        if let Some(d) = &self.domain {
            parts.push(d.clone());
        }
        if let Some(a) = &self.account {
            parts.push(format!("account {a}"));
        }
        if let Some(p) = &self.project {
            parts.push(format!("folder {}", crate::model::folder_name(p)));
        }
        if let Some(t) = &self.title {
            parts.push(format!("title has \"{t}\""));
        }
        parts.join(", ")
    }
}

/// One rule: when the conditions hold, the window is `category` (and `project`, for work).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    pub when: Conditions,
    pub category: String,
    pub project: Option<String>,
    /// How the rule reads in Settings.
    pub label: String,
    /// False for project rules (a Slack workspace, a Chrome profile): they say which project work
    /// belongs to, not that the time is work. A site's own category (play, other) still wins.
    #[serde(default = "yes")]
    pub sets_category: bool,
}

fn yes() -> bool {
    true
}

/// Every rule in the order they are checked: the first match wins. The app builds it from its
/// tables: category rules (newest first, made by fixes and Quick check's "always"), then play rules,
/// then project rules (which mean work).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RuleSet {
    pub rules: Vec<Rule>,
    /// The project for work no rule claims.
    pub default_project: Option<String>,
}

impl RuleSet {
    /// The first rule that decides the category.
    pub fn first_match(&self, w: &Window) -> Option<&Rule> {
        let f = Facts::of(w);
        self.rules.iter().find(|r| r.sets_category && r.when.matches(&f))
    }

    /// The first project rule (one that only names the project) matching the window.
    pub fn project_rule(&self, w: &Window) -> Option<&Rule> {
        let f = Facts::of(w);
        self.rules.iter().find(|r| !r.sets_category && r.when.matches(&f))
    }

    /// The project for work time in this window: a project rule's, else the default.
    pub fn project_for(&self, w: &Window) -> Option<String> {
        let f = Facts::of(w);
        self.rules
            .iter()
            .find(|r| r.category == cat::WORK && r.project.is_some() && r.when.matches(&f))
            .and_then(|r| r.project.clone())
            .or_else(|| self.default_project.clone())
    }

    /// Every project name the rules know.
    pub fn projects(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for p in self.rules.iter().filter_map(|r| r.project.clone()).chain(self.default_project.clone()) {
            if !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(app: &str, domain: Option<&str>, title: Option<&str>) -> Window {
        Window { bundle_id: app.into(), app_name: app.into(), domain: domain.map(Into::into), title: title.map(Into::into), ..Default::default() }
    }

    #[test]
    fn first_match_wins_and_work_takes_a_project() {
        let set = RuleSet {
            rules: vec![
                Rule { id: "1".into(), when: Conditions { domain: Some("youtube.com".into()), title: Some("claude code".into()), ..Default::default() }, category: "work".into(), project: Some("Myday".into()), label: String::new(), sets_category: true },
                Rule { id: "2".into(), when: Conditions { domain: Some("youtube.com".into()), ..Default::default() }, category: "play".into(), project: None, label: String::new(), sets_category: true },
            ],
            default_project: Some("Altavia".into()),
        };
        let a = win("chrome", Some("www.youtube.com"), Some("Claude Code hooks, explained"));
        assert_eq!(set.first_match(&a).unwrap().id, "1");
        assert_eq!(set.project_for(&a).as_deref(), Some("Myday"));
        let b = win("chrome", Some("m.youtube.com"), Some("NBA highlights"));
        assert_eq!(set.first_match(&b).unwrap().category, "play");
        assert_eq!(set.project_for(&win("x", None, None)).as_deref(), Some("Altavia"));
    }

    #[test]
    fn domains_match_ports_and_subdomains() {
        let c = Conditions { domain: Some("localhost".into()), ..Default::default() };
        let w = win("chrome", Some("localhost:3000"), None);
        assert!(c.matches(&Facts::of(&w)));
        assert!(!Conditions::default().matches(&Facts::of(&w)));
    }
}
