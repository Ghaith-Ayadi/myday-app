//! Quick check (spec section 16): ask about the blocks the engines are unsure of, the most
//! time at stake first, with the four likeliest answers. Asked only at the start and end of the
//! day (Q91); the app decides when.

use serde::{Deserialize, Serialize};

use crate::label::Engine;
use crate::model::{Labeled, MINUTE};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub category: String,
    pub project: Option<String>,
}

/// One moment around a question, for "show more": what was open in the 30 minutes either side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Around {
    /// Local clock time, "14:05".
    pub start: String,
    pub minutes: f64,
    pub app: String,
    pub title: Option<String>,
    /// What MyDay called it, "Work" or "Work · Project".
    pub label: String,
    /// The question's own window.
    pub here: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
    /// The window key the answer applies to (every window with that key that day).
    pub key: String,
    pub window_ids: Vec<i64>,
    pub start: i64,
    pub end: i64,
    pub label: String,
    pub app: String,
    pub bundle_id: String,
    pub domain: Option<String>,
    pub title: Option<String>,
    pub minutes: f64,
    pub current: Answer,
    pub confidence: f64,
    pub why: String,
    /// Up to four answers, likeliest first, for the arrow keys ← ↑ → ↓.
    pub options: Vec<Answer>,
    pub score: f64,
    /// Set when the question is about a git repo no project names yet: "repo X is project ...".
    /// One question per repo, whatever the windows or sub-folders.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// The 30 minutes either side, filled in by the app for a block question.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context: Vec<Around>,
}

/// How long a block must be over before Quick check may ask about it: never about what you are
/// doing right now, or just did, which you may still be in the middle of.
pub const SETTLE_MS: i64 = 60 * MINUTE;

/// Quick check never asks about anything shorter than this, a block or an account (Ayadi, 1 Dec):
/// a few seconds of a page is not worth a question, whatever it is.
pub const MIN_ASK_MINUTES: f64 = 3.0;

/// Quick check only asks about windows whose category, or (for Work) whose project, is below
/// this confidence: the one 60% line (`Label::ASK`). The label's own sure/unsure threshold,
/// `Label::SURE`, is unchanged. Unsorted windows are always under it.
pub const ASK_BELOW: f64 = crate::model::Label::ASK;

/// The weaker of the two confidences: what is at stake in a question.
fn weakest(l: &crate::model::Label) -> f64 {
    l.category_confidence().min(l.project_confidence().unwrap_or(1.0))
}

/// The questions worth asking, best first, at most `cap`. Windows under `min_minutes` in total
/// are not worth a question.
pub fn questions(
    windows: &[Labeled],
    engine: &Engine,
    skipped: &[String],
    cap: usize,
    min_minutes: f64,
) -> Vec<Question> {
    let mut out: Vec<Question> = Vec::new();
    for l in windows
        .iter()
        .filter(|l| weakest(&l.label) < ASK_BELOW || l.label.unknown_repo().is_some())
    {
        let repo = l.label.unknown_repo().map(str::to_string);
        let key = match &repo {
            Some(r) => format!("repo:{r}"),
            None => l.window.key(),
        };
        if skipped.contains(&key) {
            continue;
        }
        let ms = l.window.ms();
        if let Some(q) = out.iter_mut().find(|q| q.key == key) {
            q.window_ids.push(l.window.id);
            q.start = q.start.min(l.window.start);
            q.end = q.end.max(l.window.end);
            q.minutes += ms as f64 / MINUTE as f64;
            continue;
        }
        let options = engine
            .candidates(&l.window, &l.label)
            .into_iter()
            .map(|(category, project)| Answer { category, project })
            .collect();
        out.push(Question {
            key,
            window_ids: vec![l.window.id],
            start: l.window.start,
            end: l.window.end,
            label: match &repo {
                Some(r) => format!("Repo {}", crate::model::folder_name(r)),
                None => l.window.plain_label(),
            },
            app: l.window.app_name.clone(),
            bundle_id: l.window.bundle_id.clone(),
            domain: l.window.domain.clone(),
            title: l.window.title.clone(),
            minutes: ms as f64 / MINUTE as f64,
            // Unsorted is never an answer: the guess is the category the evidence leans to.
            current: match l.label.lean() {
                Some(lean) if l.label.category == crate::model::cat::UNSORTED => Answer { category: lean.to_string(), project: None },
                _ => Answer {
                    category: l.label.category.clone(),
                    project: l.label.evidenced_project().map(str::to_string),
                },
            },
            confidence: weakest(&l.label),
            why: l.label.why.clone(),
            options,
            score: 0.0,
            repo,
            context: Vec::new(),
        });
    }
    for q in &mut out {
        q.score = (1.0 - q.confidence) * q.minutes;
    }
    out.retain(|q| q.minutes >= min_minutes);
    out.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out.truncate(cap);
    out
}

/// A Claude desktop project (a plain name) and a repo (a folder) whose windows sit within 30
/// minutes of each other: the likeliest pair, offered as one question "Claude project X is repo Y?".
#[derive(Debug, Clone, PartialEq)]
pub struct LinkQuestion {
    pub claude_project: String,
    /// The repo folder (deepest git repo, from `repo_of`).
    pub repo: String,
    pub minutes: f64,
    /// How many times more co-used than the repo's overall share of repo time would predict.
    pub lift: f64,
}

/// Least minutes a repo must be co-used with a Claude project (summed over window pairs that
/// overlap or sit within 30 minutes of each other) before it is offered.
pub const LINK_MIN_MINUTES: f64 = 20.0;
/// Least lift the best repo needs: co-used minutes over what spreading the Claude project's time
/// over repos in proportion to each repo's share of all repo time would give. 1.0 is "no more
/// than its base rate", so a busy repo co-used with everything sits near 1.
pub const LINK_MIN_LIFT: f64 = 3.0;
/// How many times higher the best repo's lift must be than the runner-up's to be offered.
pub const LINK_LIFT_MARGIN: f64 = 2.0;

/// Lift of a (Claude project, repo) pair: `co` minutes over `total_co * share` expected minutes.
pub fn link_lift(co: f64, total_co: f64, share: f64) -> f64 {
    let expected = total_co * share;
    if expected <= 0.0 { 0.0 } else { co / expected }
}

/// The repo to offer for one Claude project, or none. `cands` are (repo, co-used minutes,
/// share of all repo time); needs the best lift to reach `LINK_MIN_LIFT`, its minutes
/// `LINK_MIN_MINUTES`, and `LINK_LIFT_MARGIN` times the runner-up's lift. Returns (index, lift).
pub fn pick_link(cands: &[(String, f64, f64)]) -> Option<(usize, f64)> {
    let total: f64 = cands.iter().map(|c| c.1).sum();
    let mut lifts: Vec<(usize, f64)> = cands.iter().enumerate().map(|(i, c)| (i, link_lift(c.1, total, c.2))).collect();
    lifts.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let &(top, lift) = lifts.first()?;
    let runner_up = lifts.get(1).map_or(0.0, |l| l.1);
    if lift < LINK_MIN_LIFT || cands[top].1 < LINK_MIN_MINUTES || lift < LINK_LIFT_MARGIN * runner_up {
        return None;
    }
    Some((top, lift))
}

/// One question per Claude project that has no project of its own and one clearly dominant repo,
/// never by fuzzy name matching. `linked` holds lowercase project names already linked or answered
/// "no" for good; `mapped` says a Claude project already maps to a project (a rule, a project of
/// that name); `blocked` says a (Claude project, repo) pair was answered "no" or skipped;
/// `repo_of` maps a folder to its repo. The repo is the one co-used the most (window pairs within
/// `NEAR_MS` of each other), scored by lift against the repo's overall share of repo time (see
/// `pick_link`), so a busy repo co-used with everything is not offered. Otherwise no question.
pub fn link_questions(
    windows: &[Labeled],
    linked: &[String],
    mapped: &dyn Fn(&str) -> bool,
    blocked: &dyn Fn(&str, &str) -> bool,
    repo_of: &dyn Fn(&str) -> Option<String>,
) -> Vec<LinkQuestion> {
    const NEAR_MS: i64 = 30 * 60_000;
    const CLAUDE: &str = "com.anthropic.claudefordesktop";
    // (lowercase Claude project, display name, repo, minutes)
    let mut pairs: Vec<(String, String, String, f64)> = Vec::new();
    let repos: Vec<(&Labeled, String)> = windows
        .iter()
        .filter_map(|l| {
            l.window
                .project
                .as_deref()
                .filter(|p| p.contains('/'))
                .and_then(repo_of)
                .map(|r| (l, r))
        })
        .collect();
    let mut repo_ms: Vec<(String, f64)> = Vec::new();
    for (r, root) in &repos {
        let ms = r.window.ms() as f64;
        match repo_ms.iter_mut().find(|e| &e.0 == root) {
            Some(e) => e.1 += ms,
            None => repo_ms.push((root.clone(), ms)),
        }
    }
    let all_ms: f64 = repo_ms.iter().map(|e| e.1).sum();
    let share = |root: &str| repo_ms.iter().find(|e| e.0 == root).map_or(0.0, |e| e.1) / all_ms.max(1.0);
    for c in windows.iter().filter(|l| l.window.bundle_id == CLAUDE) {
        let Some(name) = c
            .window
            .project
            .as_deref()
            .filter(|p| !p.contains('/') && !p.is_empty())
        else {
            continue;
        };
        if linked.iter().any(|k| k.eq_ignore_ascii_case(name)) || mapped(name) {
            continue;
        }
        for (r, root) in &repos {
            let gap = (r.window.start - c.window.end).max(c.window.start - r.window.end);
            if gap >= NEAR_MS {
                continue;
            }
            let ms = (r.window.ms() + c.window.ms()) as f64 / MINUTE as f64;
            match pairs
                .iter_mut()
                .find(|q| q.0.eq_ignore_ascii_case(name) && &q.2 == root)
            {
                Some(q) => q.3 += ms,
                None => pairs.push((name.to_lowercase(), name.to_string(), root.clone(), ms)),
            }
        }
    }
    let mut out: Vec<LinkQuestion> = Vec::new();
    let mut done: Vec<String> = Vec::new();
    for (key, name, _, _) in &pairs {
        if done.contains(key) {
            continue;
        }
        done.push(key.clone());
        let mine: Vec<&(String, String, String, f64)> = pairs.iter().filter(|q| &q.0 == key).collect();
        let cands: Vec<(String, f64, f64)> = mine.iter().map(|q| (q.2.clone(), q.3, share(&q.2))).collect();
        let Some((i, lift)) = pick_link(&cands) else { continue };
        let top = mine[i];
        if blocked(name, &top.2) {
            continue;
        }
        out.push(LinkQuestion {
            claude_project: name.clone(),
            repo: top.2.clone(),
            minutes: top.3,
            lift,
        });
    }
    out.sort_by(|a, b| {
        b.minutes
            .partial_cmp(&a.minutes)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

/// What an account is called in a question: "Notion workspace", "Slack workspace", "Chrome profile",
/// "Claude account"; any other app uses its own name.
pub fn account_kind_label(bundle_id: &str, app_name: &str) -> String {
    match bundle_id {
        "notion.id" => "Notion workspace".into(),
        "com.tinyspeck.slackmacgap" => "Slack workspace".into(),
        "com.google.Chrome" => "Chrome profile".into(),
        "com.anthropic.claudefordesktop" => "Claude account".into(),
        _ => app_name.to_string(),
    }
}

/// The "Mixed" answer of an account question (the account serves several projects).
pub const MIXED: &str = "mixed";

/// One question per account seen but never asked about (`unknown`: (bundle id, lowercase name)):
/// "<kind> <name>: which project, or mixed?". Offered only when the given windows include the
/// account for at least `MIN_ASK_MINUTES`, with the minutes seen and up to two example titles. Options are `projects` (work) then
/// Mixed. Key `account:<bundle>|<name>`; a key in `skipped` is not asked again.
pub fn account_questions(windows: &[Labeled], unknown: &[(String, String)], projects: &[String], skipped: &[String]) -> Vec<Question> {
    let mut out = Vec::new();
    for (bundle, name) in unknown {
        let key = format!("account:{bundle}|{name}");
        if skipped.contains(&key) {
            continue;
        }
        let mine: Vec<&Labeled> = windows
            .iter()
            .filter(|l| l.window.bundle_id == *bundle && l.window.account.as_deref().map(str::to_lowercase).as_deref() == Some(name.as_str()))
            .collect();
        let Some(first) = mine.first() else { continue };
        let minutes: f64 = mine.iter().map(|l| l.window.ms() as f64 / MINUTE as f64).sum();
        if minutes < MIN_ASK_MINUTES {
            continue;
        }
        let mut titles: Vec<&str> = Vec::new();
        for t in mine.iter().filter_map(|l| l.window.title.as_deref()).filter(|t| !t.is_empty()) {
            if !titles.contains(&t) {
                titles.push(t);
            }
            if titles.len() == 2 {
                break;
            }
        }
        let kind = account_kind_label(bundle, &first.window.app_name);
        let mut options: Vec<Answer> = projects.iter().map(|p| Answer { category: "work".into(), project: Some(p.clone()) }).collect();
        options.push(Answer { category: MIXED.into(), project: None });
        out.push(Question {
            key,
            window_ids: mine.iter().map(|l| l.window.id).collect(),
            start: mine.iter().map(|l| l.window.start).min().unwrap_or(0),
            end: mine.iter().map(|l| l.window.end).max().unwrap_or(0),
            label: format!("{kind} {name}: which project, or mixed?"),
            app: first.window.app_name.clone(),
            bundle_id: bundle.clone(),
            domain: None,
            title: Some(name.clone()),
            minutes,
            current: Answer { category: MIXED.into(), project: None },
            confidence: 0.0,
            why: if titles.is_empty() { format!("{minutes:.0} min seen") } else { format!("{minutes:.0} min seen, for example: {}", titles.iter().map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(", ")) },
            options,
            // Above any block question: one answer relabels many windows.
            score: f64::MAX,
            repo: None,
            context: Vec::new(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::classifier::Learner;
    use crate::model::{Label, Source, Window};
    use crate::rules::RuleSet;

    fn lw(id: i64, title: &str, mins: i64, conf: f64) -> Labeled {
        Labeled {
            window: Window {
                id,
                bundle_id: "chrome".into(),
                app_name: "Chrome".into(),
                title: Some(title.into()),
                domain: Some("youtube.com".into()),
                start: id * 10 * MINUTE,
                end: id * 10 * MINUTE + mins * MINUTE,
                ..Default::default()
            },
            label: Label {
                category: "play".into(),
                project: None,
                confidence: conf,
                source: Source::Catalog,
                why: String::new(),
                model: None,
                trace: Vec::new(),
                split: None,
            },
        }
    }

    #[test]
    fn an_unknown_account_gets_one_question_with_titles_and_an_end_option() {
        let acct = |id: i64, title: &str| {
            let mut l = lw(id, title, 4, 0.9);
            l.window.bundle_id = "notion.id".into();
            l.window.app_name = "Notion".into();
            l.window.account = Some("Altavia".into());
            l
        };
        let ls = vec![acct(1, "Roadmap"), acct(2, "Roadmap"), acct(3, "Notes"), acct(4, "Third")];
        let unknown = vec![("notion.id".to_string(), "altavia".to_string())];
        let projects = vec!["Altavia".to_string(), "Glade".to_string()];
        let qs = account_questions(&ls, &unknown, &projects, &[]);
        assert_eq!(qs.len(), 1);
        let q = &qs[0];
        assert_eq!(q.label, "Notion workspace altavia: which project, or mixed?");
        assert_eq!(q.minutes, 16.0);
        assert!(q.why.contains("\"Roadmap\", \"Notes\"") && !q.why.contains("Third"), "{}", q.why);
        assert_eq!(q.options.len(), 3);
        assert_eq!(q.options[2].category, MIXED);
        assert_eq!(q.window_ids.len(), 4);
        // A skip stops it; an account not in these windows is not asked.
        assert!(account_questions(&ls, &unknown, &projects, &[q.key.clone()]).is_empty());
        assert!(account_questions(&[], &unknown, &projects, &[]).is_empty());
        assert_eq!(account_kind_label("x.y", "Zed"), "Zed");
        // Under three minutes in all, an account is never asked about.
        let mut brief = acct(5, "Stripe");
        brief.window.end = brief.window.start + 4 * 1000;
        assert!(account_questions(&[brief], &unknown, &projects, &[]).is_empty());
    }

    #[test]
    fn only_windows_under_point_six_are_asked_about() {
        let e = Engine::new(
            RuleSet { rules: vec![], default_project: Some("Myday".into()) },
            std::sync::Arc::new(Catalog::parse("")),
            Learner::default(),
            vec!["work".into(), "play".into(), "other".into()],
        );
        let w = vec![lw(1, "low", 10, 0.55), lw(2, "edge", 10, 0.6), lw(3, "mid", 10, 0.7)];
        let q = questions(&w, &e, &[], 10, 1.0);
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].title.as_deref(), Some("low"));
    }

    #[test]
    fn most_time_at_stake_first_and_same_windows_grouped() {
        let e = Engine::new(
            RuleSet {
                rules: vec![],
                default_project: Some("Myday".into()),
            },
            std::sync::Arc::new(Catalog::parse("")),
            Learner::default(),
            vec!["work".into(), "play".into(), "other".into()],
        );
        let w = vec![
            lw(1, "a", 5, 0.5),
            lw(2, "b", 30, 0.5),
            lw(3, "a", 10, 0.5),
            lw(4, "sure", 60, 0.95),
        ];
        let q = questions(&w, &e, &[], 10, 1.0);
        assert_eq!(q.len(), 2);
        assert_eq!(q[0].title.as_deref(), Some("b"));
        assert_eq!(q[1].window_ids, vec![1, 3]);
        assert!(q[0].options.len() >= 3);
        assert!(questions(&w, &e, &[q[0].key.clone()], 10, 1.0).len() == 1);
    }

    fn link_w(id: i64, bundle: &str, project: &str, at: i64, mins: i64) -> Labeled {
        Labeled {
            window: Window {
                id,
                bundle_id: bundle.into(),
                app_name: "x".into(),
                project: Some(project.into()),
                start: at * MINUTE,
                end: (at + mins) * MINUTE,
                ..Default::default()
            },
            label: Label {
                category: "work".into(),
                project: None,
                confidence: 0.9,
                source: Source::Catalog,
                why: String::new(),
                model: None,
                trace: Vec::new(),
                split: None,
            },
        }
    }

    fn link_repo(p: &str) -> Option<String> {
        p.strip_prefix("/h/code/")
            .map(|r| format!("/h/code/{}", r.split('/').next().unwrap_or(r)))
    }

    const C: &str = "com.anthropic.claudefordesktop";

    fn ask(ws: &[Labeled], linked: &[String], mapped: &[&str], blocked: &[(&str, &str)]) -> Vec<LinkQuestion> {
        // Background repo time far from every window, so no repo starts with a share near 1.
        let mut ws = ws.to_vec();
        ws.push(link_w(900, "code", "/h/code/zz_bg", 5000, 200));
        link_questions(
            &ws,
            linked,
            &|n| mapped.iter().any(|m| m.eq_ignore_ascii_case(n)),
            &|n, r| blocked.iter().any(|(bn, br)| bn.eq_ignore_ascii_case(n) && *br == r),
            &link_repo,
        )
    }

    #[test]
    fn a_dominant_repo_gets_one_link_question_for_the_claude_project() {
        let ws = vec![
            link_w(1, C, "My wesbite", 0, 5),
            link_w(2, "code", "/h/code/ayadighaith.com/src", 10, 10),
            link_w(3, C, "My wesbite", 12, 5),
            link_w(4, "code", "/h/code/far", 300, 10),
        ];
        let q = ask(&ws, &[], &[], &[]);
        assert_eq!(q.len(), 1, "the project is asked once, not once per window");
        assert_eq!((q[0].claude_project.as_str(), q[0].repo.as_str()), ("My wesbite", "/h/code/ayadighaith.com"));
        // Already linked, or no repo window within 30 minutes: no question.
        assert!(ask(&ws, &["my wesbite".into()], &[], &[]).is_empty());
        assert!(ask(&[ws[0].clone(), ws[3].clone()], &[], &[], &[]).is_empty());
    }

    #[test]
    fn a_claude_project_that_already_maps_to_a_project_is_not_asked() {
        let ws = vec![link_w(1, C, "MyDay", 0, 10), link_w(2, "code", "/h/code/ayadighaith.com", 10, 20)];
        assert_eq!(ask(&ws, &[], &[], &[]).len(), 1);
        assert!(ask(&ws, &[], &["myday"], &[]).is_empty());
    }

    #[test]
    fn no_question_without_a_clearly_dominant_repo() {
        // Two repos co-used about equally: no question.
        let ws = vec![
            link_w(1, C, "Glade", 0, 10),
            link_w(2, "code", "/h/code/a", 10, 20),
            link_w(3, "code", "/h/code/b", 12, 18),
        ];
        assert!(ask(&ws, &[], &[], &[]).is_empty());
        // One repo but barely used together: below the minimum.
        let ws = vec![link_w(1, C, "Glade", 0, 3), link_w(2, "code", "/h/code/a", 4, 3)];
        assert!(ask(&ws, &[], &[], &[]).is_empty());
        // Dominant: about three times the runner-up.
        let ws = vec![
            link_w(1, C, "Glade", 0, 10),
            link_w(2, "code", "/h/code/a", 10, 30),
            link_w(3, "code", "/h/code/b", 12, 5),
            link_w(4, "code", "/h/code/b", 400, 20),
        ];
        let q = ask(&ws, &[], &[], &[]);
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].repo, "/h/code/a");
    }

    #[test]
    fn a_busy_repo_co_used_with_everything_is_not_offered_but_a_specific_one_is() {
        // "busy" is used for half of all repo time and sits near every Claude project.
        let mut ws = vec![
            link_w(1, "code", "/h/code/busy", 0, 100),
            link_w(2, "code", "/h/code/busy", 1000, 100),
            link_w(3, "code", "/h/code/mine", 2000, 10),
            link_w(4, "code", "/h/code/other", 3000, 90),
        ];
        // Shelf and My Mac use busy only at its base rate (and a bit of other).
        ws.push(link_w(10, C, "Shelf", 20, 20));
        ws.push(link_w(11, C, "Shelf", 1020, 20));
        ws.push(link_w(12, C, "My Mac", 40, 20));
        ws.push(link_w(13, C, "My Mac", 3020, 20));
        // Site is co-used with the small repo "mine", plus busy like everyone else.
        ws.push(link_w(14, C, "Site", 2005, 30));
        ws.push(link_w(15, C, "Site", 30, 5));
        let q = ask(&ws, &[], &[], &[]);
        assert_eq!(q.len(), 1, "{q:?}");
        assert_eq!((q[0].claude_project.as_str(), q[0].repo.as_str()), ("Site", "/h/code/mine"));
        assert!(q[0].lift >= LINK_MIN_LIFT);
    }

    #[test]
    fn pick_link_needs_a_high_lift_and_a_clear_margin() {
        let c = |r: &str, m: f64, share: f64| (r.to_string(), m, share);
        // At base rate: lift 1.
        assert_eq!(pick_link(&[c("a", 60.0, 0.6), c("b", 40.0, 0.4)]), None);
        // Strongly specific to a small repo.
        assert_eq!(pick_link(&[c("a", 10.0, 0.6), c("b", 50.0, 0.1)]).map(|p| p.0), Some(1));
        // Two repos with similar high lift: unclear.
        assert_eq!(pick_link(&[c("a", 30.0, 0.1), c("b", 28.0, 0.1)]), None);
        // High lift but too few minutes.
        assert_eq!(pick_link(&[c("a", 5.0, 0.01)]), None);
        assert_eq!(pick_link(&[]), None);
        assert!((link_lift(50.0, 100.0, 0.1) - 5.0).abs() < 1e-9);
    }

    #[test]
    fn a_blocked_pair_is_not_asked_and_the_runner_up_is_not_promoted() {
        let ws = vec![
            link_w(1, C, "Glade", 0, 10),
            link_w(2, "code", "/h/code/a", 10, 30),
            link_w(3, "code", "/h/code/b", 12, 5),
            link_w(4, "code", "/h/code/b", 400, 20),
        ];
        assert!(ask(&ws, &[], &[], &[("Glade", "/h/code/a")]).is_empty());
        // A block on another repo changes nothing.
        assert_eq!(ask(&ws, &[], &[], &[("Glade", "/h/code/b")]).len(), 1);
    }

}
