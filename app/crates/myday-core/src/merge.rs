//! The merge policy (docs/myday/merge-policy.md, draft 1, Q90): labeled windows into the day's
//! story. Sessions hold one intent; short detours inside them are distractions; play and away
//! between sessions are breaks; long play is a play session. Thresholds are settings.
//! Totals never come from cards: a card's minutes are its windows' minutes.

use serde::{Deserialize, Serialize};

use crate::model::{cat, Away, Labeled, MINUTE};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Policy {
    /// Switches shorter than this inside a stretch do not break it.
    pub smooth_ms: i64,
    /// A session starts when one intent holds `hold` of the next `window_ms`.
    pub window_ms: i64,
    pub hold: f64,
    /// A session ends at an away this long, or another intent holding the clock this long.
    pub end_ms: i64,
    /// A distraction is shorter than this, and the session's intent is back within `resume_ms`.
    pub distraction_ms: i64,
    pub resume_ms: i64,
    /// Away longer than this is "off".
    pub off_ms: i64,
    /// Play this long is a play session, not a break.
    pub play_session_ms: i64,
}

impl Default for Policy {
    fn default() -> Self {
        Policy {
            smooth_ms: MINUTE,
            window_ms: 30 * MINUTE,
            hold: 0.6,
            end_ms: 20 * MINUTE,
            distraction_ms: 20 * MINUTE,
            resume_ms: 10 * MINUTE,
            off_ms: 120 * MINUTE,
            play_session_ms: 45 * MINUTE,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardKind {
    /// One intent held: work, other (admin), or a user category.
    Session,
    /// Play that is what you chose to do (an evening of games).
    PlaySession,
    /// Play and/or away between sessions.
    Break,
    /// Away for more than two hours.
    Off,
    /// A short stretch that is neither: a few minutes of mixed things.
    Brief,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Detour {
    pub start: i64,
    pub end: i64,
    pub category: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Top {
    pub label: String,
    pub app: String,
    pub bundle_id: String,
    #[serde(default)]
    pub domain: Option<String>,
    pub category: String,
    pub project: Option<String>,
    pub ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Card {
    /// "intent" (built from the windows), "ai" (the local model's, checked) or "user" (yours).
    #[serde(default)]
    pub name_source: Option<String>,
    pub kind: CardKind,
    /// The intent: work, play, other, or "away" for breaks with no play.
    pub category: String,
    /// The project with the most work time in the card.
    pub project: Option<String>,
    /// Work time per project that real evidence names, longest first (time with no project left
    /// out). The band shows these as chips when a block holds more than one project.
    #[serde(default)]
    pub projects: Vec<(String, i64)>,
    pub start: i64,
    pub end: i64,
    /// morning | afternoon | evening | night
    pub part: String,
    /// The plain name: the project, or "App · title" of the longest window.
    pub name: String,
    /// Milliseconds per category, from the card's windows.
    pub by_category: Vec<(String, i64)>,
    pub top: Vec<Top>,
    pub detours: Vec<Detour>,
    /// Window ids inside the card, for fixing the whole card at once.
    pub window_ids: Vec<i64>,
    /// Milliseconds of windows the engines were unsure about.
    pub unsure_ms: i64,
    /// The weakest confidence among the card's long windows.
    pub confidence: f64,
}

/// A stretch of one intent (`None` = away) after smoothing.
#[derive(Debug, Clone, PartialEq)]
struct Run {
    start: i64,
    end: i64,
    intent: Option<String>,
}

impl Run {
    fn ms(&self) -> i64 {
        self.end - self.start
    }
}

fn runs(windows: &[Labeled], away: &[Away], p: &Policy) -> Vec<Run> {
    let mut pieces: Vec<Run> = windows.iter().filter(|w| w.window.ms() > 0).map(|w| Run { start: w.window.start, end: w.window.end, intent: Some(w.label.category.clone()) }).collect();
    pieces.extend(away.iter().filter(|a| a.end > a.start).map(|a| Run { start: a.start, end: a.end, intent: None }));
    pieces.sort_by_key(|r| (r.start, r.end));
    // Gaps with nothing recorded count as away, short ones as more of the same.
    let mut filled: Vec<Run> = Vec::new();
    for r in pieces {
        if let Some(last) = filled.last_mut() {
            if r.start < last.end {
                // Overlap (an away recorded across a window edge): later piece starts where the last ends.
                if r.end <= last.end {
                    continue;
                }
                let r = Run { start: last.end, ..r };
                filled.push(r);
                continue;
            }
            let gap = r.start - last.end;
            if gap > 0 && gap < p.smooth_ms {
                last.end = r.start;
            } else if gap > 0 {
                let a = Run { start: last.end, end: r.start, intent: None };
                filled.push(a);
            }
        }
        filled.push(r);
    }
    let merge = |v: Vec<Run>| {
        let mut out: Vec<Run> = Vec::new();
        for r in v {
            match out.last_mut() {
                Some(l) if l.intent == r.intent && r.start <= l.end => l.end = l.end.max(r.end),
                _ => out.push(r),
            }
        }
        out
    };
    let mut merged = merge(filled);
    // Smooth: a switch shorter than `smooth_ms` takes the intent around it.
    for i in 1..merged.len() {
        if merged[i].intent.is_some() && merged[i].ms() < p.smooth_ms && merged[i - 1].intent.is_some() {
            merged[i].intent = merged[i - 1].intent.clone();
        }
    }
    merge(merged)
}

fn part_of(local_hour: i64) -> &'static str {
    match local_hour {
        5..=11 => "morning",
        12..=16 => "afternoon",
        17..=21 => "evening",
        _ => "night",
    }
}

/// Merges one day's labeled windows (sorted or not) and away spans into cards.
/// An AI assistant window is a helper (see `build_card`). A stretch of helper windows with no
/// evidence of their own that is shorter than the activity beside it takes that activity's
/// category, so it neither splits the block nor votes for a category of its own. The cards are
/// still built from the original windows.
fn settle_assistants(windows: &[Labeled]) -> Vec<Labeled> {
    let helper = |l: &Labeled| crate::intent::ai_assistant(&l.window.bundle_id, l.window.domain.as_deref()).is_some() && l.label.evidenced_project().is_none();
    let mut order: Vec<usize> = (0..windows.len()).filter(|&i| windows[i].window.id > 0 || !helper(&windows[i])).collect();
    order.sort_by_key(|&i| (windows[i].window.start, windows[i].window.end));
    let mut out = windows.to_vec();
    let mut k = 0;
    while k < order.len() {
        if !helper(&windows[order[k]]) {
            k += 1;
            continue;
        }
        let mut j = k;
        while j < order.len() && helper(&windows[order[j]]) {
            j += 1;
        }
        let group: i64 = order[k..j].iter().map(|&i| windows[i].window.ms()).sum();
        let prev = k.checked_sub(1).map(|x| &windows[order[x]]);
        let next = order.get(j).map(|&x| &windows[x]);
        let best = [prev, next].into_iter().flatten().max_by_key(|l| l.window.ms());
        if let Some(b) = best.filter(|b| b.window.ms() > group) {
            for &i in &order[k..j] {
                out[i].label.category = b.label.category.clone();
            }
        }
        k = j;
    }
    out
}

pub fn merge(windows: &[Labeled], away: &[Away], p: &Policy) -> Vec<Card> {
    let settled = settle_assistants(windows);
    let runs = runs(&settled, away, p);
    let mut spans: Vec<(CardKind, Option<String>, i64, i64, Vec<(i64, i64, String)>)> = Vec::new();
    let mut i = 0;
    while i < runs.len() {
        let r = &runs[i];
        let Some(intent) = r.intent.clone() else {
            let kind = if r.ms() >= p.off_ms { CardKind::Off } else { CardKind::Break };
            spans.push((kind, None, r.start, r.end, Vec::new()));
            i += 1;
            continue;
        };
        // Does the intent hold the clock long enough to be a session?
        let horizon = r.start + p.window_ms;
        let data_end = runs.last().map(|x| x.end).unwrap_or(r.end).min(horizon);
        let held: i64 = runs[i..].iter().take_while(|x| x.start < horizon).filter(|x| x.intent.as_deref() == Some(intent.as_str())).map(|x| x.end.min(horizon) - x.start).sum();
        let span = (data_end - r.start).max(1);
        if (held as f64) / (span as f64) < p.hold || (span < p.window_ms && r.ms() < 5 * MINUTE) {
            let kind = if intent == cat::PLAY { CardKind::Break } else { CardKind::Brief };
            spans.push((kind, Some(intent), r.start, r.end, Vec::new()));
            i += 1;
            continue;
        }
        let (start, mut end) = (r.start, r.end);
        let mut detours = Vec::new();
        let mut j = i + 1;
        while j < runs.len() {
            let q = &runs[j];
            if q.intent.as_deref() == Some(intent.as_str()) {
                end = q.end;
                j += 1;
                continue;
            }
            // Something else: a distraction if short and the intent comes back soon after.
            let back = runs[j..].iter().position(|x| x.intent.as_deref() == Some(intent.as_str())).map(|k| j + k);
            match back {
                Some(k) if runs[k].start - q.start < p.distraction_ms && runs[k].start - runs[k - 1].start <= p.resume_ms + p.distraction_ms => {
                    for x in &runs[j..k] {
                        if let Some(c) = &x.intent {
                            detours.push((x.start, x.end, c.clone()));
                        }
                    }
                    end = runs[k].end;
                    j = k + 1;
                }
                _ => break,
            }
        }
        let kind = if intent == cat::PLAY {
            if end - start >= p.play_session_ms { CardKind::PlaySession } else { CardKind::Break }
        } else {
            CardKind::Session
        };
        spans.push((kind, Some(intent), start, end, detours));
        i = j;
    }

    // Breaks that touch merge into one break; so do briefs.
    let mut merged: Vec<(CardKind, Option<String>, i64, i64, Vec<(i64, i64, String)>)> = Vec::new();
    for s in spans {
        if let Some(l) = merged.last_mut() {
            let same = matches!((l.0, s.0), (CardKind::Break, CardKind::Break) | (CardKind::Brief, CardKind::Brief));
            if same && s.2 <= l.3 + p.smooth_ms {
                l.3 = l.3.max(s.3);
                if l.1 != s.1 {
                    l.1 = match (&l.1, &s.1) {
                        (Some(a), _) if a == cat::PLAY => l.1.clone(),
                        (_, Some(b)) if b == cat::PLAY => s.1.clone(),
                        _ => l.1.clone().or(s.1),
                    };
                }
                continue;
            }
        }
        merged.push(s);
    }
    // An away that sits inside nothing and is longer than two hours is off; a break that grew past
    // that with no play is off too.
    merged
        .into_iter()
        .flat_map(|(kind, intent, start, end, detours)| {
            let kind = if kind == CardKind::Break && intent.is_none() && end - start >= p.off_ms { CardKind::Off } else { kind };
            // A work session that moves from one project to another for good is two blocks, cut
            // where the new project starts: one block per thing you did in sequence.
            let cuts = if kind == CardKind::Session && intent.as_deref() == Some(cat::WORK) { project_cuts(start, end, windows, p) } else { Vec::new() };
            let edges: Vec<i64> = std::iter::once(start).chain(cuts).chain(std::iter::once(end)).collect();
            edges
                .windows(2)
                .map(|e| {
                    let (s, t) = (e[0], e[1]);
                    let own: Vec<(i64, i64, String)> = detours.iter().filter(|d| d.1 > s && d.0 < t).map(|d| (d.0.max(s), d.1.min(t), d.2.clone())).collect();
                    build_card(kind, intent.clone(), s, t, own, windows)
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Where a work session changes project for good: the times to cut it at. Only a project that
/// real evidence names votes (`Label::evidenced_project`), and an AI helper with none of its own
/// never does. Consecutive windows of one project form a stretch; a stretch that holds less than
/// `end_ms` of its project (the same bar at which another intent ends a session) folds into the
/// longer stretch beside it, so a quick look at another client's Slack, or a back and forth
/// between projects, stays one block. What remains are stretches that each held their project
/// that long, and each one after the first starts a new block.
fn project_cuts(start: i64, end: i64, windows: &[Labeled], p: &Policy) -> Vec<i64> {
    let helper = |l: &Labeled| crate::intent::ai_assistant(&l.window.bundle_id, l.window.domain.as_deref()).is_some() && l.label.evidenced_project().is_none();
    let mut votes: Vec<(i64, i64, String)> = windows
        .iter()
        .filter(|l| l.window.id > 0 && l.label.category == cat::WORK && !helper(l))
        .filter_map(|l| {
            let (s, e) = (l.window.start.max(start), l.window.end.min(end));
            let project = l.label.evidenced_project()?;
            (e > s).then(|| (s, e, project.to_string()))
        })
        .collect();
    votes.sort_by_key(|v| (v.0, v.1));
    // (first start, time held, project)
    let mut stretches: Vec<(i64, i64, String)> = Vec::new();
    for (s, e, project) in votes {
        match stretches.last_mut() {
            Some(l) if l.2 == project => l.1 += e - s,
            _ => stretches.push((s, e - s, project)),
        }
    }
    while stretches.len() > 1 {
        let Some(i) = (0..stretches.len()).filter(|&i| stretches[i].1 < p.end_ms).min_by_key(|&i| stretches[i].1) else { break };
        let into_prev = match (i.checked_sub(1), stretches.get(i + 1)) {
            (Some(a), Some(b)) => stretches[a].1 >= b.1,
            (Some(_), None) => true,
            _ => false,
        };
        let gone = stretches.remove(i);
        if into_prev {
            stretches[i - 1].1 += gone.1;
        } else {
            stretches[i].1 += gone.1;
            stretches[i].0 = gone.0;
        }
        let mut k = 1;
        while k < stretches.len() {
            if stretches[k].2 == stretches[k - 1].2 {
                let x = stretches.remove(k);
                stretches[k - 1].1 += x.1;
            } else {
                k += 1;
            }
        }
    }
    stretches.iter().skip(1).map(|x| x.0).filter(|&t| t > start && t < end).collect()
}

fn build_card(kind: CardKind, intent: Option<String>, start: i64, end: i64, detours: Vec<(i64, i64, String)>, windows: &[Labeled]) -> Card {
    let mut by_category: Vec<(String, i64)> = Vec::new();
    let mut projects: Vec<(String, i64)> = Vec::new();
    let mut top: Vec<Top> = Vec::new();
    let mut ids = Vec::new();
    let mut unsure_ms = 0;
    let mut confidence: f64 = 1.0;
    let mut offset = 0;
    // TV stand-ins (negative ids) are not Mac activity. When the card holds Mac windows, those own
    // its title, apps, category and confidence; TV time stays in the TV lane. A card of TV time
    // alone is titled from the TV.
    let overlap = |l: &&Labeled| l.window.end.min(end) > l.window.start.max(start);
    // A Mac window with under a minute inside the card (a notification, Find My, a passkey sheet
    // while the TV plays) is not Mac activity: it neither takes the card from the TV nor
    // re-categorises it.
    let ms_of = |l: &Labeled| l.window.end.min(end) - l.window.start.max(start);
    let mac_ms: i64 = windows.iter().filter(overlap).filter(|l| l.window.id > 0 && ms_of(l) >= MINUTE).map(|l| ms_of(l)).sum();
    let has_mac = mac_ms > 0;
    let mut category_override: Option<String> = None;
    let in_card = |l: &&Labeled| overlap(l) && (!has_mac || l.window.id > 0);
    let ms_in = |l: &Labeled| l.window.end.min(end) - l.window.start.max(start);
    // AI assistants are helpers. One with no evidence of its own (no repo or project it was read
    // to be in) takes the category and project of the activity with the most time in the block,
    // when that activity has more time than all such assistant windows together; otherwise the
    // assistant is dominant (or alone) and stays itself.
    let is_helper = |l: &Labeled| crate::intent::ai_assistant(&l.window.bundle_id, l.window.domain.as_deref()).is_some() && l.label.evidenced_project().is_none();
    let inherit: Option<(String, Option<String>)> = {
        let ai_ms: i64 = windows.iter().filter(in_card).filter(|l| is_helper(l)).map(|l| ms_in(l)).sum();
        let mut other: Vec<(String, i64)> = Vec::new();
        for l in windows.iter().filter(in_card).filter(|l| !is_helper(l)) {
            add(&mut other, &l.label.category, ms_in(l));
        }
        other.sort_by(|a, b| b.1.cmp(&a.1));
        match other.first() {
            Some((c, ms)) if ai_ms > 0 && *ms > ai_ms => {
                let mut ps: Vec<(String, i64)> = Vec::new();
                if c == cat::WORK {
                    for l in windows.iter().filter(in_card).filter(|l| !is_helper(l) && l.label.category == *c) {
                        if let Some(p) = l.label.evidenced_project() {
                            add(&mut ps, p, ms_in(l));
                        }
                    }
                    ps.sort_by(|a, b| b.1.cmp(&a.1));
                }
                Some((c.clone(), ps.first().map(|p| p.0.clone())))
            }
            _ => None,
        }
    };
    let effective = |l: &Labeled| -> (String, Option<String>) {
        match (&inherit, is_helper(l)) {
            (Some((c, p)), true) => (c.clone(), p.clone()),
            _ => (l.label.category.clone(), l.label.evidenced_project().map(str::to_string)),
        }
    };
    if has_mac {
        let mut mac_by: Vec<(String, i64)> = Vec::new();
        for l in windows.iter().filter(overlap).filter(|l| l.window.id > 0 && ms_in(l) >= MINUTE) {
            add(&mut mac_by, &effective(l).0, ms_in(l));
        }
        mac_by.sort_by(|a, b| b.1.cmp(&a.1));
        let in_intent = intent.as_ref().and_then(|i| mac_by.iter().find(|x| &x.0 == i)).map(|x| x.1).unwrap_or(0);
        let all: i64 = mac_by.iter().map(|x| x.1).sum();
        if intent.is_some() && in_intent * 2 < all {
            category_override = mac_by.first().map(|x| x.0.clone());
        }
    }
    for l in windows {
        if has_mac && l.window.id <= 0 {
            continue;
        }
        let (s, e) = (l.window.start.max(start), l.window.end.min(end));
        if e <= s {
            continue;
        }
        let ms = e - s;
        offset = l.window.utc_offset_min;
        ids.push(l.window.id);
        let (eff_cat, eff_project) = effective(l);
        add(&mut by_category, &eff_cat, ms);
        if eff_cat == cat::WORK {
            // Only a project real evidence names (Label::evidenced_project): a weak hint (the catch-all, the
            // classifier, the local AI) never names the card or its title.
            add(&mut projects, eff_project.as_deref().unwrap_or(""), ms);
        }
        if l.label.to_ask() {
            unsure_ms += ms;
        }
        if ms >= 2 * MINUTE {
            confidence = confidence.min(l.label.confidence);
        }
        let label = l.window.plain_label();
        match top.iter_mut().find(|t| t.label == label) {
            Some(t) => t.ms += ms,
            None => top.push(Top { label, app: l.window.app_name.clone(), bundle_id: l.window.bundle_id.clone(), domain: l.window.domain.clone(), category: eff_cat.clone(), project: eff_project.clone(), ms }),
        }
    }
    by_category.sort_by(|a, b| b.1.cmp(&a.1));
    projects.sort_by(|a, b| b.1.cmp(&a.1));
    top.sort_by(|a, b| b.ms.cmp(&a.ms));
    // The title reads every window of the block (not just the six longest, which would split one
    // site over many titles), and a helper assistant that took the block's activity does not name it.
    let titling: Vec<Top> = top.iter().filter(|t| !(inherit.is_some() && crate::intent::ai_assistant(&t.bundle_id, t.domain.as_deref()).is_some() && t.project.is_none() && Some(&t.category) == inherit.as_ref().map(|i| &i.0))).cloned().collect();
    let mut top = group_top(top);
    // An app with under a minute in the card is noise ("Find My 0"): left out unless nothing longer exists.
    if top.iter().any(|t| t.ms >= MINUTE) {
        top.retain(|t| t.ms >= MINUTE);
    }
    let local_hour = (start + offset as i64 * MINUTE).rem_euclid(86_400_000) / 3_600_000;
    let category = category_override.clone().or_else(|| intent.clone()).unwrap_or_else(|| "away".into());
    let kind = if category_override.is_some() && matches!(kind, CardKind::PlaySession | CardKind::Break) { CardKind::Brief } else { kind };
    // Only a work card has a project: a personal call with a minute of work in it is not
    // "Other · MyDay".
    let project = projects.first().map(|p| p.0.clone()).filter(|p| !p.is_empty() && category == cat::WORK);
    let name = crate::intent::title(kind, &category, project.as_deref(), &titling);
    let detours = detours
        .into_iter()
        .map(|(s, e, c)| {
            let label = windows
                .iter()
                .filter(|l| l.window.start < e && l.window.end > s)
                .max_by_key(|l| l.window.end.min(e) - l.window.start.max(s))
                .map(|l| l.window.plain_label())
                .unwrap_or_else(|| c.clone());
            Detour { start: s, end: e, category: c, label }
        })
        .collect();
    let projects: Vec<(String, i64)> = if category == cat::WORK { projects.into_iter().filter(|p| !p.0.is_empty()).collect() } else { Vec::new() };
    Card { name_source: Some("intent".into()), kind, category, project, projects, start, end, part: part_of(local_hour).into(), name, by_category, top, detours, window_ids: ids, unsure_ms, confidence }
}

/// The rules a card must always satisfy so its title, category, project and "Why" can never
/// disagree: the card category holds at least half of its time, only work has a project, and an
/// AI assistant names the card only when the assistants hold at least as much time as everything else.
pub fn card_invariants(c: &Card) -> Result<(), String> {
    if c.name.trim().is_empty() {
        return Err("empty name".into());
    }
    if c.project.is_some() && c.category != cat::WORK {
        return Err(format!("project {:?} on a {} card", c.project, c.category));
    }
    let total: i64 = c.by_category.iter().map(|x| x.1).sum();
    let own: i64 = c.by_category.iter().filter(|x| x.0 == c.category).map(|x| x.1).sum();
    if !matches!(c.kind, CardKind::Break | CardKind::Off) && c.category != "away" && total > 0 && own * 2 < total {
        return Err(format!("category {} holds under half of the card: {:?}", c.category, c.by_category));
    }
    let ai_ms: i64 = c.top.iter().filter(|t| crate::intent::ai_assistant(&t.bundle_id, t.domain.as_deref()).is_some()).map(|t| t.ms).sum();
    let other_ms: i64 = c.top.iter().map(|t| t.ms).sum::<i64>() - ai_ms;
    let names_ai = crate::intent::AI.iter().any(|(_, n)| c.name.starts_with(&format!("{n}:")) || c.name.starts_with(&format!("Working with {n}")));
    if names_ai && other_ms > ai_ms {
        return Err(format!("title {:?} names an assistant that is not dominant ({ai_ms} vs {other_ms})", c.name));
    }
    Ok(())
}

/// The block's app list: one entry per site (browser windows with a domain, www. stripped, all page
/// titles summed) or per app (all window titles summed), longest first, six at most. An entry that
/// merged several titles is labelled by the site or app alone; a single title keeps its label.
fn group_top(per_label: Vec<Top>) -> Vec<Top> {
    let site = |t: &Top| t.domain.as_deref().map(|d| d.trim().trim_start_matches("www.").to_lowercase()).filter(|d| !d.is_empty());
    let mut groups: Vec<(String, Vec<Top>)> = Vec::new();
    for t in per_label {
        let key = match site(&t) {
            Some(d) => format!("site:{d}"),
            None => format!("app:{}:{}", t.bundle_id, t.app),
        };
        match groups.iter_mut().find(|g| g.0 == key) {
            Some(g) => g.1.push(t),
            None => groups.push((key, vec![t])),
        }
    }
    let mut out: Vec<Top> = groups
        .into_iter()
        .map(|(_, mut v)| {
            v.sort_by(|a, b| b.ms.cmp(&a.ms));
            let total: i64 = v.iter().map(|t| t.ms).sum();
            let mut rep = v.remove(0);
            if !v.is_empty() {
                rep.label = match site(&rep) {
                    Some(d) => format!("{} · {d}", rep.app.trim()),
                    None => rep.app.trim().to_string(),
                };
            }
            if let Some(d) = site(&rep) {
                rep.domain = Some(d);
            }
            rep.ms = total;
            rep
        })
        .collect();
    out.sort_by(|a, b| b.ms.cmp(&a.ms));
    out.truncate(6);
    out
}

fn add(list: &mut Vec<(String, i64)>, key: &str, ms: i64) {
    match list.iter_mut().find(|x| x.0 == key) {
        Some(x) => x.1 += ms,
        None => list.push((key.to_string(), ms)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Label, Source, Window};

    const T0: i64 = 1_795_244_400_000; // 2026-11-21 08:00 UTC

    fn lw(id: i64, app: &str, start_min: i64, end_min: i64, cat: &str, proj: Option<&str>) -> Labeled {
        Labeled {
            window: Window { id, bundle_id: app.into(), app_name: app.into(), title: Some(format!("{app} title")), start: T0 + start_min * MINUTE, end: T0 + end_min * MINUTE, ..Default::default() },
            label: Label { category: cat.into(), project: proj.map(Into::into), confidence: 0.9, source: Source::Catalog, why: String::new(), model: None, trace: Vec::new(), split: None },
        }
    }

    fn away(start_min: i64, end_min: i64) -> Away {
        Away { kind: "idle".into(), start: T0 + start_min * MINUTE, end: T0 + end_min * MINUTE }
    }

    #[test]
    fn ayadis_example_day() {
        // 43 min email, 14 min shopping, 3 h work, 31 min YouTube + 27 min away, 4 h calls with
        // two short off-task bits.
        let w = vec![
            lw(1, "Mail", 0, 43, "work", Some("Admin")),
            lw(2, "Temu", 43, 57, "other", None),
            lw(3, "Slack", 57, 120, "work", Some("Altavia")),
            lw(4, "Figma", 120, 237, "work", Some("Altavia")),
            lw(5, "YouTube", 237, 268, "play", None),
            lw(6, "Zoom", 295, 400, "work", Some("Altavia")),
            lw(7, "Reddit", 400, 410, "play", None),
            lw(8, "Zoom", 410, 500, "work", Some("Altavia")),
            lw(9, "Amazon", 500, 509, "other", None),
            lw(10, "Slack", 509, 535, "work", Some("Altavia")),
        ];
        let cards = merge(&w, &[away(268, 295)], &Policy::default());
        let kinds: Vec<CardKind> = cards.iter().map(|c| c.kind).collect();
        // The email (Admin) and the three hours of Altavia work are two blocks: the session moved
        // from one project to another for good.
        assert_eq!(kinds, vec![CardKind::Session, CardKind::Session, CardKind::Break, CardKind::Session], "{cards:#?}");
        assert_eq!(cards[0].project.as_deref(), Some("Admin"));
        assert_eq!(cards[0].detours.len(), 1);
        assert_eq!(cards[0].detours[0].category, "other");
        assert_eq!(cards[1].project.as_deref(), Some("Altavia"));
        assert_eq!(cards[1].start, T0 + 57 * MINUTE);
        assert_eq!(cards[2].end - cards[2].start, 58 * MINUTE);
        assert_eq!(cards[3].detours.len(), 2);
        // Totals stay honest: the shopping detour is other time inside a work card.
        let other: i64 = cards[0].by_category.iter().filter(|c| c.0 == "other").map(|c| c.1).sum();
        assert_eq!(other, 14 * MINUTE);
    }

    #[test]
    fn long_play_is_a_play_session_and_long_away_is_off() {
        let w = vec![lw(1, "Code", 0, 60, "work", Some("X")), lw(2, "Steam", 300, 400, "play", None)];
        let cards = merge(&w, &[], &Policy::default());
        let kinds: Vec<CardKind> = cards.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, vec![CardKind::Session, CardKind::Off, CardKind::PlaySession]);
    }

    #[test]
    fn short_switches_are_smoothed_away() {
        let w = vec![lw(1, "Figma", 0, 30, "work", Some("X")), lw(2, "Slack", 30, 30 + 1 / 2, "other", None), lw(3, "Figma", 30, 70, "work", Some("X"))];
        let mut w = w;
        w[1].window.end = w[1].window.start + 20_000; // a 20 s glance
        w[2].window.start = w[1].window.end;
        let cards = merge(&w, &[], &Policy::default());
        assert_eq!(cards.len(), 1);
        assert!(cards[0].detours.is_empty());
    }

    #[test]
    fn another_intent_for_20_min_ends_the_session() {
        let w = vec![lw(1, "Code", 0, 60, "work", Some("X")), lw(2, "Bank", 60, 90, "other", None), lw(3, "Code", 90, 150, "work", Some("X"))];
        let cards = merge(&w, &[], &Policy::default());
        assert_eq!(cards.len(), 3, "{cards:#?}");
        assert_eq!(cards[1].category, "other");
    }

    #[test]
    fn empty_day_has_no_cards() {
        assert!(merge(&[], &[], &Policy::default()).is_empty());
    }

    fn tv(id: i64, start_min: i64, end_min: i64) -> Labeled {
        let mut l = lw(id, "YouTube on TV", start_min, end_min, "play", None);
        l.window.title = None;
        l.label.confidence = 1.0;
        l
    }

    #[test]
    fn top_groups_one_site_over_many_page_titles() {
        let mut w = vec![];
        for i in 0..10 {
            let mut l = lw(100 + i, "Google Chrome", i * 3, i * 3 + 3, "other", None);
            l.window.bundle_id = "com.google.Chrome".into();
            l.window.title = Some(format!("Amazon item {i}"));
            l.window.domain = Some(if i % 2 == 0 { "www.amazon.com".into() } else { "amazon.com".into() });
            w.push(l);
        }
        let mut claude = lw(1, "Claude", 30, 41, "other", None);
        claude.window.bundle_id = "com.anthropic.claudefordesktop".into();
        w.push(claude);
        let cards = merge(&w, &[], &Policy::default());
        let c = cards.iter().find(|c| c.window_ids.contains(&100)).unwrap();
        assert_eq!(c.top[0].ms, 30 * MINUTE, "{:#?}", c.top);
        assert_eq!(c.top[0].domain.as_deref(), Some("amazon.com"));
        assert_eq!(c.top.iter().filter(|t| t.domain.is_some()).count(), 1);
        assert!(c.top.iter().any(|t| t.bundle_id == "com.anthropic.claudefordesktop" && t.ms == 11 * MINUTE));
    }

    #[test]
    fn tv_time_around_mac_windows_does_not_title_or_categorize_the_mac_card() {
        // TV from the start, the Mac working through the middle, TV before and after.
        let mut claude = lw(1, "Claude", 20, 70, "work", Some("MyDay"));
        claude.window.bundle_id = "com.anthropic.claudefordesktop".into();
        claude.window.title = Some("Thread: Prep the Mi Casa trip".into());
        let w = vec![tv(-1, 0, 20), claude, lw(2, "Chrome", 70, 80, "work", Some("MyDay")), tv(-1001, 80, 120)];
        let cards = merge(&w, &[], &Policy::default());
        let c = cards.iter().find(|c| c.window_ids.contains(&1)).unwrap();
        assert!(c.top.iter().all(|t| !t.app.ends_with(" on TV")), "{c:#?}");
        assert!(!c.name.contains("TV") && !c.name.contains("YouTube"), "{}", c.name);
        assert_eq!(c.category, "work");
        assert_eq!(c.confidence, 0.9);
    }

    #[test]
    fn mac_work_inside_a_tv_stretch_keeps_the_mac_category() {
        // Mostly TV (play), the Mac a work window in between: the card's windows are Mac, so the
        // card is not titled "YouTube on TV" and is not a play break.
        let w = vec![tv(-1, 0, 40), lw(1, "Code", 40, 46, "work", Some("MyDay")), tv(-1001, 46, 90)];
        let cards = merge(&w, &[], &Policy::default());
        for c in cards.iter().filter(|c| c.window_ids.contains(&1)) {
            assert_ne!(c.category, "play", "{c:#?}");
            assert!(!c.name.contains("TV"), "{}", c.name);
        }
    }

    #[test]
    fn tv_only_block_is_titled_from_the_tv() {
        let w = vec![tv(-1, 0, 60)];
        let cards = merge(&w, &[], &Policy::default());
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].category, "play");
        assert!(cards[0].top.iter().any(|t| t.app == "YouTube on TV"));
        assert!(cards[0].confidence >= crate::model::Label::SURE);
        assert!(cards[0].window_ids.iter().all(|id| *id < 0));
    }

    #[test]
    fn seconds_of_mac_time_never_turn_a_tv_card_into_a_work_brief() {
        // Find My, a passkey sheet and Claude for under a minute each while the TV plays for 2 h.
        let mut w = vec![tv(-1, 0, 117)];
        w.push(lw(1, "Find My", 10, 10, "work", None));
        w[1].window.end = w[1].window.start + 46_000;
        w.push(lw(2, "Chrome", 30, 30, "work", None));
        w[2].window.end = w[2].window.start + 11_000;
        w.push(lw(3, "Claude", 50, 50, "work", None));
        w[3].window.end = w[3].window.start + 3_500;
        let cards = merge(&w, &[], &Policy::default());
        let c = cards.iter().find(|c| c.top.iter().any(|t| t.app.ends_with(" on TV"))).unwrap();
        assert_eq!((c.kind, c.category.as_str()), (CardKind::PlaySession, "play"), "{c:#?}");
        assert!(c.name.contains("TV"), "{}", c.name);
        assert!(c.top.iter().all(|t| t.ms >= MINUTE), "no 0-minute apps in top: {:#?}", c.top);
    }

    #[test]
    fn a_window_with_under_a_minute_of_overlap_is_not_mac_time() {
        // A work Mac window that overlaps the card by 20 s: the card is still the TV's.
        let w = vec![tv(-1, 0, 60), lw(1, "Mail", 60, 61, "work", None)];
        let mut w = w;
        w[1].window.start = T0 + 60 * MINUTE - 20_000;
        let cards = merge(&w, &[], &Policy::default());
        for c in cards.iter().filter(|c| c.top.iter().any(|t| t.app.ends_with(" on TV"))) {
            assert_eq!(c.category, "play", "{c:#?}");
        }
    }

    const CLAUDE_B: &str = "com.anthropic.claudefordesktop";

    fn site(id: i64, domain: &str, title: &str, start_min: i64, end_min: i64, cat: &str, proj: Option<&str>) -> Labeled {
        let mut l = lw(id, "Google Chrome", start_min, end_min, cat, proj);
        l.window.bundle_id = "com.google.Chrome".into();
        l.window.domain = Some(domain.into());
        l.window.title = Some(title.into());
        l
    }

    fn ai(id: i64, title: &str, start_min: i64, end_min: i64, cat: &str, proj: Option<&str>) -> Labeled {
        let mut l = lw(id, "Claude", start_min, end_min, cat, proj);
        l.window.bundle_id = CLAUDE_B.into();
        l.window.title = Some(title.into());
        l
    }

    fn one_card(w: &[Labeled]) -> Card {
        let cards = merge(w, &[], &Policy::default());
        assert_eq!(cards.len(), 1, "{cards:#?}");
        let c = cards.into_iter().next().unwrap();
        card_invariants(&c).unwrap_or_else(|e| panic!("{e}: {c:#?}"));
        c
    }

    #[test]
    fn shopping_with_an_ai_helper_is_titled_from_the_shopping() {
        // Amazon is spread over many page titles (more than six labels), Claude has one.
        let mut w: Vec<Labeled> = (0..8).map(|i| site(i + 10, "amazon.fr", &format!("Seche-cheveux {i}"), i * 4, i * 4 + 4, "play", None)).collect();
        w.push(ai(1, "Claude", 32, 44, "work", None));
        w.push(site(2, "chatgpt.com", "Comparatif", 44, 47, "work", None));
        w.push(site(3, "amazon.com", "Hair dryer", 47, 50, "play", None));
        let c = one_card(&w);
        assert_eq!(c.category, "play", "{c:#?}");
        assert_eq!(c.project, None);
        assert_eq!(c.name, "Shopping on Amazon");
        assert!(c.top.iter().filter(|t| t.bundle_id == CLAUDE_B).all(|t| t.category == "play"));
    }

    #[test]
    fn writing_with_an_ai_helper_is_titled_from_the_writing() {
        let w = vec![site(1, "mail.google.com", "Inbox", 0, 30, "work", Some("Admin")), ai(2, "Claude", 30, 40, "play", None)];
        let c = one_card(&w);
        assert_eq!(c.name, "Messages and email");
        assert_eq!((c.category.as_str(), c.project.as_deref()), ("work", Some("Admin")));
    }

    #[test]
    fn coding_with_an_ai_helper_stays_repo_work() {
        let mut code = lw(1, "Cursor", 0, 30, "work", Some("MyDay"));
        code.window.bundle_id = "com.todesktop.230313mzl4w4u92".into();
        let w = vec![code, ai(2, "Claude", 30, 40, "play", None)];
        let c = one_card(&w);
        assert_eq!(c.name, "Building MyDay");
        assert_eq!((c.category.as_str(), c.project.as_deref()), ("work", Some("MyDay")));
        // An assistant with its own repo evidence is repo work even when it has the most time.
        let w = vec![site(1, "amazon.fr", "Piles", 0, 5, "play", None), ai(2, "Thread: Fix merge", 5, 40, "work", Some("MyDay"))];
        let c = merge(&w, &[], &Policy::default()).pop().unwrap();
        card_invariants(&c).unwrap();
        assert_eq!((c.category.as_str(), c.project.as_deref()), ("work", Some("MyDay")));
    }

    #[test]
    fn an_ai_alone_or_dominant_names_the_block_from_its_conversation() {
        let c = one_card(&[ai(1, "Hair dryer comparison - Claude", 0, 30, "work", None)]);
        assert_eq!(c.name, "Claude: Hair dryer comparison");
        let w = vec![ai(1, "Hair dryer comparison - Claude", 0, 30, "play", None), site(2, "amazon.fr", "Piles", 30, 36, "play", None)];
        let c = one_card(&w);
        assert_eq!(c.name, "Claude: Hair dryer comparison");
    }

    #[test]
    fn a_work_session_that_moves_to_another_project_is_two_blocks() {
        // Dec 10: 70 min on MyDay (dev server + its Claude project) with a short Kestrel Slack look,
        // then two hours of Kestrel (a meeting with 15 min of MyDay Claude inside, then Kestrel
        // work). One block titled by whichever won by a few minutes was wrong.
        let w = vec![
            site(1, "localhost:5181", "MyDay home, option A", 0, 35, "work", Some("MyDay")),
            lw(2, "Slack", 35, 38, "work", Some("Kestrel")),
            ai(3, "Project chat · MyDay", 38, 70, "work", Some("MyDay")),
            site(4, "meet.google.com", "Marketing Sync", 72, 100, "work", Some("Kestrel")),
            ai(5, "Thread: App UI updates", 100, 115, "work", Some("MyDay")),
            site(6, "meet.google.com", "Marketing Sync", 115, 130, "work", Some("Kestrel")),
            ai(7, "Code: Kestrel address audit", 130, 200, "work", Some("Kestrel")),
        ];
        let cards = merge(&w, &[], &Policy::default());
        let got: Vec<(Option<&str>, i64, i64)> = cards.iter().map(|c| (c.project.as_deref(), (c.start - T0) / MINUTE, (c.end - T0) / MINUTE)).collect();
        assert_eq!(got, vec![(Some("MyDay"), 0, 72), (Some("Kestrel"), 72, 200)], "{cards:#?}");
        for c in &cards {
            card_invariants(c).unwrap_or_else(|e| panic!("{e}: {c:#?}"));
        }
    }

    #[test]
    fn back_and_forth_between_projects_stays_one_block() {
        // Ten-minute turns between two clients never let either hold the clock: one block.
        let w: Vec<Labeled> = (0..12).map(|i| lw(i + 1, "Figma", i * 10, i * 10 + 10, "work", Some(if i % 2 == 0 { "A" } else { "B" }))).collect();
        let c = one_card(&w);
        assert_eq!(c.category, "work");
        // The band shows both projects as chips, with their time.
        assert_eq!(c.projects, vec![("A".to_string(), 60 * MINUTE), ("B".to_string(), 60 * MINUTE)]);
    }
}
