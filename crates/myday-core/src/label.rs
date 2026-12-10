//! The label cascade for one window (spec section 7, Q31):
//! your edit > rule > AI label > learned fix > per-user classifier > catalog > default.

use std::sync::Arc;

use crate::catalog::Catalog;
use crate::classifier::Learner;
use crate::model::{cat, Label, Override, Source, Window};
use crate::rules::RuleSet;

/// Local time facts the features need.
#[derive(Debug, Clone, Copy, Default)]
pub struct When {
    pub local_hour: i64,
    pub weekend: bool,
}

impl When {
    /// From a UTC time and the offset it was recorded at.
    pub fn of(utc_ms: i64, offset_min: i32) -> When {
        let local = utc_ms + offset_min as i64 * 60_000;
        let days = local.div_euclid(86_400_000);
        let hour = local.rem_euclid(86_400_000) / 3_600_000;
        // 1970-01-01 was a Thursday (weekday 3 with Monday = 0).
        let weekday = (days + 3).rem_euclid(7);
        When { local_hour: hour, weekend: weekday >= 5 }
    }
}

pub struct Engine {
    pub rules: RuleSet,
    pub catalog: Arc<Catalog>,
    pub learner: Learner,
    /// Category ids a window may take.
    pub categories: Vec<String>,
    /// Every project name (the clients table), for finding one named in a localhost tab.
    pub project_names: Vec<String>,
}

/// How sure the classifier must be to overrule the catalog.
const CLASSIFIER_OVERRULES: f64 = 0.8;

impl Engine {
    pub fn new(rules: RuleSet, catalog: Arc<Catalog>, learner: Learner, categories: Vec<String>) -> Engine {
        let project_names = rules.projects();
        Engine { rules, catalog, learner, categories, project_names }
    }

    /// The one project a text names, as whole words (case and punctuation ignored): a project's
    /// name, its first word ("Glade" for Glade Software), or the folder name of a project rule
    /// ("Uptime" for MyDay). Nothing when it names none or several.
    fn named_project(&self, text: &str) -> Option<String> {
        let text = format!(" {} ", words(text));
        let mut needles: Vec<(String, String)> = Vec::new();
        for p in &self.project_names {
            needles.push((words(p), p.clone()));
            if let Some(first) = words(p).split(' ').next().filter(|f| f.len() >= 4) {
                needles.push((first.to_string(), p.clone()));
            }
        }
        for r in self.rules.rules.iter().filter(|r| r.category == cat::WORK) {
            if let (Some(folder), Some(p)) = (&r.when.project, &r.project) {
                needles.push((words(crate::model::folder_name(folder)), p.clone()));
            }
        }
        let mut found: Vec<String> = Vec::new();
        for (needle, p) in needles {
            if needle.len() >= 4 && text.contains(&format!(" {needle} ")) && !found.contains(&p) {
                found.push(p);
            }
        }
        (found.len() == 1).then(|| found.remove(0))
    }

    /// For a page from a dev server on this Mac: the project its folder or tab title names.
    fn local_project(&self, w: &Window) -> Option<(String, String)> {
        if let Some(folder) = w.project.as_deref().map(crate::model::folder_name) {
            if let Some(p) = self.named_project(folder) {
                return Some((p, format!("Served from folder {folder}")));
            }
        }
        let title = w.title.as_deref()?;
        self.named_project(title).map(|p| (p.clone(), format!("Tab title names {p}")))
    }

    /// For a localhost window with no project of its own: the project named by preview deploys
    /// (`glade-website-x.vercel.app`) open in the same browser within 30 minutes. Sure when they all
    /// agree; the nearest one, unsure, when they do not.
    pub fn neighbour_project(&self, w: &Window, all: &[Window]) -> Option<(String, f64, String)> {
        if is_unread_claude(w) {
            return self.claude_neighbour(w, all);
        }
        if !is_local(w) {
            return None;
        }
        const NEAR: i64 = 30 * 60_000;
        let mut found: Vec<(i64, String, String)> = all
            .iter()
            .filter(|o| o.bundle_id == w.bundle_id && o.start < w.end + NEAR && o.end > w.start - NEAR)
            .filter_map(|o| {
                let d = o.domain.as_deref()?;
                let sub = PREVIEW_HOSTS.iter().find_map(|h| d.strip_suffix(h))?;
                let p = self.named_project(sub)?;
                let gap = (o.start - w.end).max(w.start - o.end).max(0);
                Some((gap, p, d.to_string()))
            })
            .collect();
        found.sort();
        let (_, p, host) = found.first()?.clone();
        let agree = found.iter().all(|(_, q, _)| *q == p);
        Some((p, if agree { 0.85 } else { 0.6 }, format!("Preview {host} open nearby")))
    }

    /// For a Claude window whose project could not be read (an artifact open full width, or a
    /// thread whose project neither the screen nor its history names): the project of the
    /// nearest Claude windows before and after it that have one, walking through the others
    /// while each gap is under 30 minutes. Sure when both sides agree, unsure when
    /// only one side has one, nothing when they disagree.
    fn claude_neighbour(&self, w: &Window, all: &[Window]) -> Option<(String, f64, String)> {
        const NEAR: i64 = 30 * 60_000;
        let mut same: Vec<&Window> = all.iter().filter(|o| o.bundle_id == w.bundle_id && o.device_id == w.device_id && is_claude(o)).collect();
        same.sort_by_key(|o| o.start);
        let i = same.iter().position(|o| o.id == w.id)?;
        let project_of = |o: &Window| {
            let r = self.rules.first_match(o).filter(|r| r.category == cat::WORK).and_then(|r| r.project.clone());
            r.or_else(|| self.rules.project_rule(o).and_then(|r| r.project.clone())).or_else(|| o.project.as_deref().and_then(|p| self.named_project(p)))
        };
        let walk = |order: &mut dyn Iterator<Item = &&Window>| {
            let mut edge = w;
            for o in order {
                if (o.start - edge.end).max(edge.start - o.end) >= NEAR {
                    return None;
                }
                if !is_unread_claude(o) {
                    if let Some(p) = project_of(o) {
                        return Some(p);
                    }
                }
                edge = o;
            }
            None
        };
        let before = walk(&mut same[..i].iter().rev());
        let after = walk(&mut same[i + 1..].iter());
        match (before, after) {
            (Some(b), Some(a)) if a == b => Some((a, 0.85, "The Claude windows around it are this project".into())),
            (Some(p), None) | (None, Some(p)) => Some((p, 0.7, "The Claude window next to it is this project".into())),
            _ => None,
        }
    }

    fn work_project(&self, w: &Window, text: &str) -> (Option<String>, f64) {
        if let Some(r) = self.rules.rules.iter().find(|r| r.category == cat::WORK && r.project.is_some() && r.when.matches(&crate::rules::Facts::of(w))) {
            return (r.project.clone(), 0.95);
        }
        if let Some((c, p)) = self.learner.memory.get(&w.key()) {
            if c == cat::WORK {
                return (p.clone(), 0.97);
            }
        }
        if let Some((p, conf)) = self.learner.project.predict(text) {
            if p != "none" {
                return (Some(p), conf);
            }
        }
        (self.rules.default_project.clone(), 0.5)
    }

    /// Labels one window. `edit` is an override covering it; `ai` a stored AI label for it.
    pub fn label(&self, w: &Window, edit: Option<&Override>, ai: Option<&Label>) -> Label {
        self.label_with(w, edit, ai, None)
    }

    /// `label`, with the project preview deploys open nearby suggest (`neighbour_project`).
    pub fn label_with(&self, w: &Window, edit: Option<&Override>, ai: Option<&Label>, neighbour: Option<(String, f64, String)>) -> Label {
        if let Some(o) = edit {
            return Label { category: o.category.clone(), project: o.project.clone(), confidence: 1.0, source: Source::Edit, why: "You set this block".into(), model: None, trace: Vec::new(), split: None };
        }
        if let Some(r) = self.rules.first_match(w) {
            let project = if r.category == cat::WORK { r.project.clone().or_else(|| self.rules.project_for(w)) } else { None };
            let why = if r.label.is_empty() { format!("Rule: {}", r.when.describe()) } else { format!("Rule: {}", r.label) };
            return Label { category: r.category.clone(), project, confidence: 0.95, source: Source::Rule, why, model: None, trace: Vec::new(), split: None };
        }
        // Calls: Messenger, WhatsApp and FaceTime are personal (no project); Slack, Zoom, Meet and
        // Teams are work, for the project the profile or workspace says. This beats the AI, which
        // read "Messenger call" in a work profile as work; only your own fixes and rules beat it.
        if let Some(c) = self.call_label(w, ai) {
            return c;
        }
        let (label, resolved) = self.deterministic(w, neighbour);
        // A stored AI label fills in only where nothing surer knows the window. It never beats a
        // project resolved for the window (a Claude thread's project, its neighbours', a dev
        // server's folder), your fixes or rules, or a sure label that disagrees with it: the AI
        // ran when the window was unsure, and evidence since (a fix, a rule, a thread's project
        // found later) must not stay frozen under it.
        let Some(a) = ai else { return label };
        if a.category == label.category && a.project == label.project {
            return a.clone();
        }
        if resolved {
            let confidence = if a.category == label.category { label.confidence.max(a.confidence.min(Label::SURE)) } else { label.confidence };
            return Label { confidence, ..label };
        }
        if label.source == Source::Learned {
            return label;
        }
        // A project rule (Chrome profile, Slack workspace) names the project, not the category:
        // the AI may still say the page was play or other.
        if label.source == Source::Rule {
            return if a.category == cat::WORK { Label { project: label.project, ..a.clone() } } else { a.clone() };
        }
        if label.confidence >= Label::SURE && a.category != label.category {
            return label;
        }
        a.clone()
    }

    /// The label from the fast engine and what it can resolve (no edit, rule, call or AI), and
    /// whether its project was resolved for this window rather than guessed.
    fn deterministic(&self, w: &Window, neighbour: Option<(String, f64, String)>) -> (Label, bool) {
        let label = self.fast(w);
        let workish = label.category == cat::WORK || matches!(label.source, Source::Default);
        // A page from a dev server on this Mac: its folder, tab title or nearby preview deploys
        // name the project before a Chrome profile or a broad folder rule (~/code/Personal) does.
        // A rule for exactly its folder, and a fix of this same window, still win.
        if workish && is_local(w) && label.source != Source::Learned {
            let rule = self.rules.project_rule(w);
            let exact = rule.and_then(|r| r.when.project.as_deref()).is_some_and(|f| Some(f.trim_end_matches('/')) == w.project.as_deref().map(|p| p.trim_end_matches('/')));
            if !exact {
                if let Some((p, why)) = self.local_project(w) {
                    return (Label { category: cat::WORK.into(), project: Some(p), confidence: label.confidence.max(0.9), source: Source::Catalog, why, model: None, trace: Vec::new(), split: None }, true);
                }
                if let Some((p, conf, why)) = neighbour {
                    return (Label { category: cat::WORK.into(), project: Some(p), confidence: conf, source: Source::Classifier, why, model: None, trace: Vec::new(), split: None }, true);
                }
            }
        }
        // A Claude window whose project could not be read never falls to the default project: it
        // takes its neighbours' project, else stays work with no project and unsure, so Quick
        // check asks.
        if label.category == cat::WORK && is_unread_claude(w) && label.source != Source::Learned {
            if let Some((p, conf, why)) = neighbour {
                return (Label { category: cat::WORK.into(), project: Some(p), confidence: conf, source: Source::Classifier, why, model: None, trace: Vec::new(), split: None }, true);
            }
            if self.rules.project_rule(w).is_none() {
                let why = format!("{}; its Claude project could not be read", label.why);
                return (Label { project: None, confidence: label.confidence.min(0.6), why, ..label }, false);
            }
        }
        // A Claude thread whose project was read from the screen or found for it (thread list,
        // the thread's other windows, a fix, the picker).
        let resolved = is_claude(w) && w.project.is_some() && label.project.is_some();
        // A project rule (Chrome profile, Slack workspace) makes time work for that project only
        // when nothing surer says otherwise: shopping in the Personal profile stays other.
        if let Some(r) = self.rules.project_rule(w) {
            // Only when the window looks like work, or nothing knew it: a site that is play or
            // other (by the catalog, your fixes or the classifier) keeps its category.
            if workish {
                return (Label { category: cat::WORK.into(), project: r.project.clone(), confidence: label.confidence.max(0.9), source: Source::Rule, why: format!("Rule: {}", if r.label.is_empty() { r.when.describe() } else { r.label.clone() }), model: None, trace: Vec::new(), split: None }, false);
            }
        }
        (label, resolved)
    }

    /// The default for a call window, unless you fixed this same window before.
    fn call_label(&self, w: &Window, ai: Option<&Label>) -> Option<Label> {
        let e = self.catalog.call(w)?;
        if self.learner.memory.contains_key(&w.key()) {
            return None;
        }
        let kind = e.calls.as_deref()?;
        let why = format!("Calls on {} are {kind}", e.name);
        if kind == "work" {
            if !self.categories.iter().any(|c| c == cat::WORK) {
                return None;
            }
            let project = match self.rules.project_rule(w).and_then(|r| r.project.clone()) {
                Some(p) => Some(p),
                None => match ai.filter(|a| a.category == cat::WORK).and_then(|a| a.project.clone()) {
                    Some(p) => Some(p),
                    None => {
                        let when = When::of(w.start, w.utc_offset_min);
                        self.work_project(w, &w.features_text(when.local_hour, when.weekend)).0
                    }
                },
            };
            return Some(Label { category: cat::WORK.into(), project, confidence: 0.9, source: Source::Catalog, why, model: None, trace: Vec::new(), split: None });
        }
        let category = if self.categories.iter().any(|c| c == cat::OTHER) { cat::OTHER } else { return None };
        Some(Label { category: category.into(), project: None, confidence: 0.95, source: Source::Catalog, why, model: None, trace: Vec::new(), split: None })
    }

    /// Whether you ever fixed a window on this site (or this app, for windows with no site). Only
    /// then may the classifier overrule the catalog: trained on a few dozen mostly-work fixes it
    /// calls everything work, shopping included.
    fn fixed_this_place(&self, w: &Window) -> bool {
        self.learner.memory.keys().any(|k| {
            let mut parts = k.split('\u{1f}');
            let (bundle, _title, domain) = (parts.next().unwrap_or(""), parts.next(), parts.next().unwrap_or(""));
            match w.domain.as_deref() {
                Some(d) => !domain.is_empty() && (domain == d || d.ends_with(&format!(".{domain}")) || domain.ends_with(&format!(".{d}"))),
                None => domain.is_empty() && bundle == w.bundle_id,
            }
        })
    }

    /// The learned fix, classifier and catalog, for a window no rule decided.
    fn fast(&self, w: &Window) -> Label {
        let when = When::of(w.start, w.utc_offset_min);
        let text = w.features_text(when.local_hour, when.weekend);
        let with_project = |category: String, confidence: f64, source: Source, why: String| {
            if category == cat::WORK {
                // An unknown project lowers confidence, but never below "sure" when the category
                // itself is sure (Q94: AI and coding tools are work; ask about them only if their
                // category is in doubt). The project falls back to the default.
                let (project, pc) = self.work_project(w, &text);
                let floor = if confidence >= Label::SURE { Label::SURE } else { 0.6 };
                Label { category, project, confidence: confidence.min(pc.max(floor)), source, why, model: None, trace: Vec::new(), split: None }
            } else {
                Label { category, project: None, confidence, source, why, model: None, trace: Vec::new(), split: None }
            }
        };
        if let Some((c, _)) = self.learner.memory.get(&w.key()) {
            return with_project(c.clone(), 0.97, Source::Learned, "You fixed this same window before".into());
        }
        // A movie file in Finder, a torrent client or a player is play.
        if w.title.as_deref().is_some_and(crate::intent::looks_like_video) && self.categories.iter().any(|c| c == cat::PLAY) {
            return with_project(cat::PLAY.into(), 0.9, Source::Catalog, "Looks like a video file".into());
        }
        let entry = self.catalog.lookup(w).filter(|e| !e.system);
        let guess = self.learner.category.predict(&text).filter(|(c, _)| self.categories.contains(c));
        match (entry, guess) {
            (Some(e), g) if !e.ambiguous && !(self.fixed_this_place(w) && matches!(&g, Some((c, p)) if *c != e.default && *p >= CLASSIFIER_OVERRULES)) => {
                let conf = if g.as_ref().is_none_or(|(c, _)| *c == e.default) { 0.92 } else { 0.75 };
                with_project(e.default.clone(), conf, Source::Catalog, format!("Catalog: {} is usually {}", e.name, e.default))
            }
            (e, Some((c, p))) if p >= 0.5 || e.is_none() || e.is_some_and(|e| e.ambiguous) => {
                let conf = p * if self.learner.category.trained() { 0.95 } else { 0.6 };
                with_project(c.clone(), conf, Source::Classifier, format!("Learned from {} of your fixes ({:.0}% sure)", self.learner.fixes, p * 100.0))
            }
            (Some(e), _) => with_project(e.default.clone(), 0.5, Source::Catalog, format!("Catalog: {} is often {}, sometimes not", e.name, e.default)),
            (None, _) => with_project(cat::WORK.into(), 0.3, Source::Default, "Nothing knew this window; guessed work".into()),
        }
    }

    /// The four likeliest answers for Quick check: (category, project), best first, no repeats. A
    /// project appears only when real evidence names it.
    pub fn candidates(&self, w: &Window, current: &Label) -> Vec<(String, Option<String>)> {
        let when = When::of(w.start, w.utc_offset_min);
        let text = w.features_text(when.local_hour, when.weekend);
        let mut out: Vec<(String, Option<String>)> = Vec::new();
        let mut push = |c: String, p: Option<String>| {
            let item = (c, p);
            if !out.contains(&item) && out.len() < 4 {
                out.push(item);
            }
        };
        // Unsorted is never offered: its lean (if any) goes first instead.
        match current.lean().filter(|_| current.category == cat::UNSORTED) {
            Some(lean) => push(lean.to_string(), None),
            None if current.category == cat::UNSORTED => {}
            None => push(current.category.clone(), if current.category == cat::WORK { current.evidenced_project().map(str::to_string) } else { current.project.clone() }),
        }
        // Only a project real evidence names is ever offered (see `Label::evidenced_project`): not
        // the project classifier's ranking, not the list of every project, not the default. The
        // projects you can pick by hand are the app's own list, shown when you say it is Work.
        let projects: Vec<String> = current.evidenced_project().filter(|_| current.category == cat::WORK).map(str::to_string).into_iter().collect();
        let mut cats: Vec<String> = self.learner.category.ranked(&text).into_iter().map(|(c, _)| c).collect();
        for c in [cat::WORK, cat::PLAY, cat::OTHER] {
            if !cats.iter().any(|x| x == c) {
                cats.push(c.into());
            }
        }
        if let Some(p) = projects.first() {
            push(cat::WORK.into(), Some(p.clone()));
        }
        for c in cats.iter().filter(|c| *c != cat::WORK) {
            push(c.clone(), None);
        }
        for p in projects.iter().skip(1) {
            push(cat::WORK.into(), Some(p.clone()));
        }
        push(cat::WORK.into(), None);
        out
    }
}

/// Hosts that serve preview deploys under a project-named subdomain.
pub(crate) const PREVIEW_HOSTS: [&str; 3] = [".vercel.app", ".netlify.app", ".pages.dev"];

/// Lowercase words separated by single spaces: "Menus · Glade" gives "menus glade".
pub(crate) fn words(s: &str) -> String {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// The Claude desktop app, or claude.ai in a browser.
pub(crate) fn is_claude(w: &Window) -> bool {
    w.bundle_id == "com.anthropic.claudefordesktop" || w.domain.as_deref() == Some("claude.ai")
}

/// A Claude window with no project: capture could not read one (the window titled just "Claude",
/// or a thread whose project neither the screen nor anything known about the thread names).
pub(crate) fn is_unread_claude(w: &Window) -> bool {
    is_claude(w) && w.project.is_none()
}

/// A page from this Mac: localhost, 127.0.0.1, ::1, 0.0.0.0 or *.localhost, any port.
pub(crate) fn is_local(w: &Window) -> bool {
    let Some(d) = w.domain.as_deref() else { return false };
    let host = if d.starts_with('[') {
        d.split(']').next().unwrap_or(d).trim_start_matches('[')
    } else if d.matches(':').count() > 1 {
        d // a bare IPv6 address, no port
    } else {
        d.rsplit_once(':').map_or(d, |(h, _)| h)
    };
    matches!(host, "localhost" | "127.0.0.1" | "::1" | "0.0.0.0") || host.ends_with(".localhost")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classifier::Fix;
    use crate::rules::{Conditions, Rule};

    fn engine(fixes: &[Fix]) -> Engine {
        let catalog = Catalog::parse(
            r#"{"id":"site:youtube","kind":"site","match":{"domains":["youtube.com"]},"name":"YouTube","default":"play","ambiguous":true}
{"id":"app:cursor","kind":"app","match":{"bundle_ids":["cursor"]},"name":"Cursor","default":"work"}"#,
        );
        let rules = RuleSet {
            rules: vec![Rule { id: "r".into(), when: Conditions { project: Some("/code/Myday".into()), ..Default::default() }, category: "work".into(), project: Some("Myday".into()), label: "Folder Myday".into(), sets_category: true }],
            default_project: Some("Altavia".into()),
        };
        Engine::new(rules, Arc::new(catalog), Learner::train(fixes), vec!["work".into(), "play".into(), "other".into()])
    }

    fn w(app: &str, domain: Option<&str>, title: &str, project: Option<&str>) -> Window {
        Window { bundle_id: app.into(), app_name: app.into(), domain: domain.map(Into::into), title: Some(title.into()), project: project.map(Into::into), start: 1_700_000_000_000, end: 1_700_000_600_000, ..Default::default() }
    }

    #[test]
    fn edit_beats_rule_beats_ai_beats_catalog() {
        let e = engine(&[]);
        let x = w("cursor", None, "spec.md", Some("/code/Myday"));
        assert_eq!(e.label(&x, None, None).source, Source::Rule);
        assert_eq!(e.label(&x, None, None).project.as_deref(), Some("Myday"));
        let o = Override { id: "o".into(), start: 0, end: 1, category: "play".into(), project: None, kind: "relabel".into(), note: None };
        assert_eq!(e.label(&x, Some(&o), None).category, "play");
        let y = w("cursor", None, "notes", None);
        let l = e.label(&y, None, None);
        assert_eq!((l.source, l.category.as_str(), l.project.as_deref()), (Source::Catalog, "work", Some("Altavia")));
        let ai = Label { category: "other".into(), project: None, confidence: 0.7, source: Source::Ai, why: "Qwen".into(), model: Some("q".into()), trace: Vec::new(), split: None };
        // A sure catalog label that disagrees is not overruled by an AI label made while unsure.
        assert_eq!(e.label(&y, None, Some(&ai)).source, Source::Catalog);
        // Where the fast engine is unsure, the AI label fills in.
        let z = w("unknown.app", None, "notes", None);
        assert_eq!(e.label(&z, None, Some(&ai)).source, Source::Ai);
    }

    fn claude(id: i64, title: &str, project: Option<&str>, min: i64) -> Window {
        Window { id, bundle_id: "com.anthropic.claudefordesktop".into(), app_name: "Claude".into(), title: Some(title.into()), project: project.map(Into::into), start: min * 60_000, end: (min + 5) * 60_000, ..Default::default() }
    }

    #[test]
    fn stored_ai_label_never_beats_a_resolved_claude_project() {
        let mut e = engine(&[]);
        e.project_names = vec!["Myday".into(), "Altavia".into()];
        let all = vec![claude(1, "Claude", None, 0), claude(2, "Thread: Design the master classification model", Some("Myday"), 5), claude(3, "Project chat", Some("Myday"), 10)];
        let ai = Label { category: "other".into(), project: None, confidence: 0.7, source: Source::Ai, why: "Qwen".into(), model: Some("q".into()), trace: Vec::new(), split: None };
        let near = e.neighbour_project(&all[0], &all);
        let l = e.label_with(&all[0], None, Some(&ai), near.clone());
        assert_eq!((l.category.as_str(), l.project.as_deref()), ("work", Some("Myday")));
        // An AI label agreeing on work lends its confidence; the resolved project stays.
        let ai_work = Label { category: "work".into(), project: Some("Altavia".into()), confidence: 0.9, ..ai.clone() };
        let l = e.label_with(&all[0], None, Some(&ai_work), near);
        assert_eq!(l.project.as_deref(), Some("Myday"));
        assert!(!l.unsure());
        // A fix still beats everything.
        let o = Override { id: "o".into(), start: 0, end: 10 * 60_000, category: "work".into(), project: Some("Altavia".into()), kind: "relabel".into(), note: None };
        assert_eq!(e.label_with(&all[0], Some(&o), Some(&ai), None).project.as_deref(), Some("Altavia"));
    }

    #[test]
    fn quick_check_offers_the_resolved_project_and_not_the_default() {
        let e = engine(&[]);
        let x = claude(1, "Claude", None, 0);
        let current = Label { category: "work".into(), project: Some("MyDay".into()), confidence: 0.7, source: Source::Classifier, why: String::new(), model: None, trace: Vec::new(), split: None };
        let c = e.candidates(&x, &current);
        assert_eq!(c[0], ("work".into(), Some("MyDay".into())));
        assert!(!c.iter().any(|(_, p)| p.as_deref() == Some("Altavia")), "{c:?}");
    }

    #[test]
    fn ambiguous_sites_are_unsure_until_fixed() {
        let yt = w("chrome", Some("youtube.com"), "Claude Code hooks, explained", None);
        let e = engine(&[]);
        assert!(e.label(&yt, None, None).unsure());
        let fix = Fix { key: yt.key(), text: "x".into(), category: "work".into(), project: Some("Myday".into()), secs: 900.0 };
        let e = engine(&[fix]);
        let l = e.label(&yt, None, None);
        assert_eq!((l.source, l.category.as_str(), l.project.as_deref()), (Source::Learned, "work", Some("Myday")));
        assert!(!l.unsure());
        let c = e.candidates(&yt, &l);
        assert!(c.len() >= 3 && c[0] == ("work".into(), Some("Myday".into())));
    }

    #[test]
    fn a_project_rule_does_not_make_shopping_work() {
        let catalog = Catalog::parse(
            r#"{"id":"site:amazon","kind":"site","match":{"domains":["amazon.fr"]},"name":"Amazon","default":"other"}
{"id":"app:chrome","kind":"app","match":{"bundle_ids":["chrome"]},"name":"Chrome","default":"work","ambiguous":true}"#,
        );
        let profile = Rule { id: "p".into(), when: Conditions { app: Some("chrome".into()), account: Some("Personal".into()), ..Default::default() }, category: "work".into(), project: Some("Personal".into()), label: "Chrome profile Personal".into(), sets_category: false };
        let e = Engine::new(RuleSet { rules: vec![profile], default_project: None }, Arc::new(catalog), Learner::default(), vec!["work".into(), "play".into(), "other".into()]);
        let mut shop = w("chrome", Some("amazon.fr"), "Piles AAA", None);
        shop.account = Some("Personal".into());
        assert_eq!(e.label(&shop, None, None).category, "other");
        let mut docs = w("chrome", Some("example.org"), "Some doc", None);
        docs.account = Some("Personal".into());
        let l = e.label(&docs, None, None);
        assert_eq!((l.category.as_str(), l.project.as_deref(), l.source), ("work", Some("Personal"), Source::Rule));
    }

    #[test]
    fn calls_are_personal_or_work_whatever_the_ai_says() {
        let catalog = Catalog::parse(
            r#"{"id":"site:messenger","kind":"site","match":{"domains":["messenger.com"]},"name":"Messenger","default":"other","people":true,"calls":"personal"}
{"id":"site:google-meet","kind":"site","match":{"domains":["meet.google.com"]},"name":"Google Meet","default":"work","calls":"work","call_app":true}"#,
        );
        let profile = |name: &str, project: &str| Rule { id: name.into(), when: Conditions { app: Some("chrome".into()), account: Some(name.into()), ..Default::default() }, category: "work".into(), project: Some(project.into()), label: String::new(), sets_category: false };
        let rules = RuleSet { rules: vec![profile("Personal", "Personal"), profile("Work", "Altavia")], default_project: None };
        let e = Engine::new(rules, Arc::new(catalog), Learner::default(), vec!["work".into(), "play".into(), "other".into()]);
        let qwen = Label { category: "work".into(), project: Some("MyDay".into()), confidence: 0.7, source: Source::Ai, why: "Qwen".into(), model: Some("q".into()), trace: Vec::new(), split: None };
        let mut call = w("chrome", Some("messenger.com"), "Messenger call", None);
        call.account = Some("Personal".into());
        let l = e.label(&call, None, Some(&qwen));
        assert_eq!((l.category.as_str(), l.project.as_deref()), ("other", None));
        assert!(!l.unsure());
        let mut meet = w("chrome", Some("meet.google.com"), "Meet - abc-defg-hij", None);
        meet.account = Some("Work".into());
        let l = e.label(&meet, None, Some(&qwen));
        assert_eq!((l.category.as_str(), l.project.as_deref()), ("work", Some("Altavia")));
        meet.account = None;
        assert_eq!(e.label(&meet, None, Some(&qwen)).project.as_deref(), Some("MyDay"));
        // Your edit still wins.
        let o = Override { id: "o".into(), start: 0, end: 1, category: "work".into(), project: Some("Acme".into()), kind: "relabel".into(), note: None };
        assert_eq!(e.label(&call, Some(&o), None).project.as_deref(), Some("Acme"));
    }

    #[test]
    fn weekday_and_hour_from_offset() {
        // 2026-11-21 is a Saturday; 23:30 UTC is 00:30 Sunday in Paris (+60).
        let t = 1_795_303_800_000; // 2026-11-21T23:30:00Z
        let w = When::of(t, 60);
        assert_eq!(w.local_hour, 0);
        assert!(w.weekend);
    }

    fn glade_engine() -> Engine {
        let rule = |id: &str, when: Conditions, project: &str| Rule { id: id.into(), when, category: "work".into(), project: Some(project.into()), label: id.into(), sets_category: false };
        let rules = RuleSet {
            rules: vec![
                rule("Folder ~/code/Personal/Uptime", Conditions { project: Some("/u/code/Personal/Uptime".into()), ..Default::default() }, "MyDay"),
                rule("Folder ~/code/Personal", Conditions { project: Some("/u/code/Personal".into()), ..Default::default() }, "Personal"),
                rule("Chrome profile Personal", Conditions { app: Some("chrome".into()), account: Some("Personal".into()), ..Default::default() }, "Personal"),
            ],
            default_project: None,
        };
        let mut e = Engine::new(rules, Arc::new(Catalog::parse("")), Learner::default(), vec!["work".into(), "play".into(), "other".into()]);
        e.project_names = vec!["Altavia".into(), "Personal".into(), "Glade Software".into(), "MyDay".into()];
        e
    }

    fn tab(domain: &str, title: &str, folder: Option<&str>, start_min: i64) -> Window {
        let mut x = w("chrome", Some(domain), title, folder);
        x.account = Some("Personal".into());
        x.start = 1_700_000_000_000 + start_min * 60_000;
        x.end = x.start + 60_000;
        x
    }

    #[test]
    fn localhost_takes_the_project_its_folder_or_title_names() {
        let e = glade_engine();
        // The folder sits under ~/code/Personal, but its name says Glade.
        let l = e.label(&tab("localhost:4322", "Components · Glade", Some("/u/code/Personal/ayadi-eng/glade-website"), 0), None, None);
        assert_eq!((l.category.as_str(), l.project.as_deref(), l.why.as_str()), ("work", Some("Glade Software"), "Served from folder glade-website"));
        // No folder (the server ran outside home): the title names it, over the Chrome profile.
        let l = e.label(&tab("localhost:4390", "Menus · Glade", None, 0), None, None);
        assert_eq!((l.project.as_deref(), l.unsure()), (Some("Glade Software"), false));
        // A rule for exactly this folder wins over the title.
        let l = e.label(&tab("localhost:1420", "Glade notes", Some("/u/code/Personal/Uptime"), 0), None, None);
        assert_eq!(l.project.as_deref(), Some("MyDay"));
        // A rule's folder name counts as a project name.
        assert_eq!(e.label(&tab("localhost:1", "Uptime dev", None, 0), None, None).project.as_deref(), Some("MyDay"));
        // Whole words only, and two names mean neither: the profile decides.
        assert_eq!(e.label(&tab("localhost:2", "Gladeville", None, 0), None, None).project.as_deref(), Some("Personal"));
        assert_eq!(e.label(&tab("localhost:3", "Glade vs MyDay", None, 0), None, None).project.as_deref(), Some("Personal"));
        // Only localhost: a site titled Glade in the profile stays with the profile.
        assert_eq!(e.label(&tab("example.org", "Glade", None, 0), None, None).project.as_deref(), Some("Personal"));
    }

    #[test]
    fn unread_claude_windows_take_their_neighbours_project_not_the_default() {
        let catalog = Catalog::parse(r#"{"id":"app:claude","kind":"app","match":{"bundle_ids":["com.anthropic.claudefordesktop"]},"name":"Claude","default":"work"}"#);
        let rule = |id: &str, project: &str, folder: &str| Rule { id: id.into(), when: Conditions { app: Some("com.anthropic.claudefordesktop".into()), project: Some(folder.into()), ..Default::default() }, category: "work".into(), project: Some(project.into()), label: id.into(), sets_category: true };
        let rules = RuleSet { rules: vec![rule("Claude project MyDay", "MyDay", "MyDay"), rule("Claude project Glade", "Glade Software", "Glade")], default_project: Some("Altavia".into()) };
        let e = Engine::new(rules, Arc::new(catalog), Learner::default(), vec!["work".into(), "play".into(), "other".into()]);
        let claude = |id: i64, title: &str, project: Option<&str>, start_min: i64, mins: i64| {
            let mut x = w("com.anthropic.claudefordesktop", None, title, project);
            x.id = id;
            x.start = 1_700_000_000_000 + start_min * 60_000;
            x.end = x.start + mins * 60_000;
            x
        };
        let label = |all: &[Window], i: usize| e.label_with(&all[i], None, None, e.neighbour_project(&all[i], all));
        // Two unread windows, then a MyDay thread: both take MyDay (one side only: unsure).
        let all = vec![claude(1, "Claude", None, 0, 20), claude(2, "Claude", None, 28, 18), claude(3, "Thread: Glance", Some("MyDay"), 46, 2)];
        for i in 0..2 {
            let l = label(&all, i);
            assert_eq!((l.category.as_str(), l.project.as_deref(), l.unsure()), ("work", Some("MyDay"), true));
        }
        // MyDay on both sides: sure.
        let all = vec![claude(1, "Project chat", Some("MyDay"), 0, 5), claude(2, "Claude", None, 10, 20), claude(3, "Thread: x", Some("MyDay"), 40, 2)];
        assert_eq!(label(&all, 1).project.as_deref(), Some("MyDay"));
        assert!(!label(&all, 1).unsure());
        // Neighbours disagree, or are too far away: work, no project, unsure; never the default.
        let all = vec![claude(1, "Project chat", Some("Glade"), 0, 5), claude(2, "Claude", None, 10, 20), claude(3, "Thread: x", Some("MyDay"), 40, 2)];
        let l = label(&all, 1);
        assert_eq!((l.category.as_str(), l.project.as_deref(), l.unsure()), ("work", None, true));
        let all = vec![claude(2, "Claude", None, 0, 20), claude(3, "Thread: x", Some("MyDay"), 90, 2)];
        assert_eq!(label(&all, 0).project, None);
        // A readable Claude window is untouched.
        assert_eq!(label(&all, 1).project.as_deref(), Some("MyDay"));
        // A thread whose project was not read never takes the default either: it walks past
        // other project-less windows to the MyDay chat, and alone it is work, no project, unsure.
        let all = vec![claude(1, "Project chat", Some("MyDay"), 0, 5), claude(2, "Thread: Plan", None, 6, 20), claude(3, "Thread: Design", None, 27, 18)];
        for i in 1..3 {
            let l = label(&all, i);
            assert_eq!((l.category.as_str(), l.project.as_deref(), l.unsure()), ("work", Some("MyDay"), true));
        }
        let all = vec![claude(1, "Thread: Design", None, 0, 18)];
        let l = label(&all, 0);
        assert_eq!((l.category.as_str(), l.project.as_deref(), l.unsure()), ("work", None, true));
    }

    #[test]
    fn localhost_borrows_the_project_of_preview_deploys_nearby() {
        let e = glade_engine();
        let local = tab("localhost:4390", "Home", None, 0);
        let preview = tab("glade-website-glade-software.vercel.app", "Home", None, 20);
        let far = tab("glade-website-x.vercel.app", "Home", None, 120);
        let all = vec![local.clone(), preview.clone(), far.clone()];
        let n = e.neighbour_project(&local, &all);
        assert_eq!(n.as_ref().map(|(p, c, _)| (p.as_str(), *c)), Some(("Glade Software", 0.85)));
        let l = e.label_with(&local, None, None, n);
        assert_eq!((l.project.as_deref(), l.why.as_str()), (Some("Glade Software"), "Preview glade-website-glade-software.vercel.app open nearby"));
        // Too far away, another browser, or not a preview host: nothing.
        assert!(e.neighbour_project(&local, &[local.clone(), far]).is_none());
        let mut safari = preview.clone();
        safari.bundle_id = "safari".into();
        assert!(e.neighbour_project(&local, &[safari]).is_none());
        assert!(e.neighbour_project(&local, &[tab("glade.example.com", "x", None, 5)]).is_none());
        // Disagreeing previews: the nearest, unsure.
        let other = tab("myday-site.netlify.app", "x", None, 10);
        let (p, c, _) = e.neighbour_project(&local, &[preview, other]).unwrap();
        assert_eq!(p, "MyDay");
        assert!(c < Label::SURE);
    }
}
