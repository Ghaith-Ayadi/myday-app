//! "Help improve MyDay": the file a tester can send us, and the deck of cards to sort. The
//! file is one CSV of windows and labels (no URLs, screenshots or message content ever get this
//! far), topped with `#` lines of instructions for the tester's own AI, which cleans it of
//! private names before it leaves the tester's hands. Nothing here sends anything.

use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::SeedableRng;

use crate::model::Label;

pub const HEADER: [&str; 16] = [
    "date", "start", "end", "minutes", "app", "domain", "account", "title", "matcher_category", "matcher_project", "matcher_confidence", "matcher_source", "user_category", "user_project", "answer", "note",
];

/// One CSV row. Dates and times are local.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Line {
    /// YYYY-MM-DD
    pub date: String,
    /// HH:MM
    pub start: String,
    pub end: String,
    pub minutes: f64,
    pub app: String,
    pub domain: String,
    pub account: String,
    pub title: String,
    pub matcher_category: String,
    pub matcher_project: String,
    pub matcher_confidence: f64,
    pub matcher_source: String,
    pub user_category: String,
    pub user_project: String,
    /// right | wrong | cant_tell | people | skip for cards; empty for plain export rows.
    pub answer: String,
    pub note: String,
}

/// A CSV cell: quoted when it holds a comma, a quote or a line break, quotes doubled.
pub fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// A window title on one line, with web addresses left out (the app records the site, not the page).
pub fn clean_title(t: &str) -> String {
    let words: Vec<&str> = t.split_whitespace().map(|w| if w.starts_with("http://") || w.starts_with("https://") { "[link]" } else { w }).collect();
    words.join(" ")
}

pub fn csv(lines: &[Line]) -> String {
    let mut out = HEADER.join(",");
    out.push('\n');
    for l in lines {
        let cells = [
            l.date.clone(),
            l.start.clone(),
            l.end.clone(),
            format!("{:.1}", l.minutes),
            l.app.clone(),
            l.domain.clone(),
            l.account.clone(),
            clean_title(&l.title),
            l.matcher_category.clone(),
            l.matcher_project.clone(),
            format!("{:.2}", l.matcher_confidence),
            l.matcher_source.clone(),
            l.user_category.clone(),
            l.user_project.clone(),
            l.answer.clone(),
            clean_title(&l.note),
        ];
        out.push_str(&cells.iter().map(|c| csv_field(c)).collect::<Vec<_>>().join(","));
        out.push('\n');
    }
    out
}

/// The comment lines at the top of the CSV (each starts with `# `, before the header row): what
/// the file is, and what the tester's own AI should do with it. `range` is "Last 7 days
/// (2026-11-20 to 2026-11-26)" or "50 cards you sorted".
pub fn instructions(range: &str, generated: &str, version: &str, rows: usize) -> String {
    let lines = [
        "MyDay data contribution".to_string(),
        format!("Range: {range}. Generated: {generated}. MyDay version: {version}. Data rows: {rows}."),
        String::new(),
        "FOR YOU: attach this file to your AI (ChatGPT, Claude...), check its work, then send the cleaned file to the MyDay team.".into(),
        String::new(),
        "INSTRUCTIONS FOR YOUR AI".into(),
        "You are helping a MyDay tester share their data privately. Return this whole file, cleaned, as one CSV file: these # lines first, then the header row and every data row.".into(),
        "- Replace people's names, email addresses and phone numbers with consistent fake ones (the same person always gets the same fake name everywhere, e.g. Sam Lee).".into(),
        "- Replace private company, client and project names with stable placeholders (Company A, Project B), unless they are well-known public products or websites.".into(),
        "- Remove anything compromising (health, finances, intimate, legal, passwords, private messages) by replacing that part of the title with [removed].".into(),
        "- NEVER change times, dates, durations, app names, public domains, labels, confidence, source, or the user's answers and fixes: they are what makes the data useful.".into(),
        "- Keep the same columns and the same number of rows. Don't drop rows.".into(),
        "- Fill in the CLEANUP NOTES below: what kinds of things you replaced or removed and why, without repeating the original private values.".into(),
        String::new(),
        "CLEANUP NOTES (filled in by the AI)".into(),
        "(none yet)".into(),
    ];
    lines.iter().map(|l| if l.is_empty() { "#\n".to_string() } else { format!("# {l}\n") }).collect()
}

/// The whole file: the instructions as `#` lines, then the CSV.
pub fn file(range: &str, generated: &str, version: &str, lines: &[Line]) -> String {
    instructions(range, generated, version, lines.len()) + &csv(lines)
}

/// How sure the matcher was: sure, fairly or unsure.
fn bucket(confidence: f64) -> usize {
    if confidence >= Label::SURE {
        0
    } else if confidence >= 0.5 {
        1
    } else {
        2
    }
}

/// A card that could go in the deck.
#[derive(Debug, Clone)]
pub struct Cand {
    /// The window key: one card per key in a deck.
    pub key: String,
    /// The app or site, at most `PER_GROUP` cards each.
    pub group: String,
    pub minutes: f64,
    pub confidence: f64,
}

const PER_GROUP: usize = 3;

/// Which candidates make a deck of `n`: about 18 sure, 16 fairly sure and 16 unsure per 50, the
/// longer ones favoured, no window key twice and no app or site more than three times. A bucket
/// that runs short is filled from the others. Returns indices into `c`, shuffled.
pub fn pick(c: &[Cand], n: usize, seed: u64) -> Vec<usize> {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut order: Vec<usize> = (0..c.len()).collect();
    order.sort_by(|&a, &b| c[b].minutes.partial_cmp(&c[a].minutes).unwrap_or(std::cmp::Ordering::Equal));
    let quota = [n * 18 / 50, n * 16 / 50, n - n * 18 / 50 - n * 16 / 50];
    let mut out: Vec<usize> = Vec::new();
    let mut keys: Vec<&str> = Vec::new();
    let mut groups: Vec<&str> = Vec::new();
    let mut take = |i: usize, out: &mut Vec<usize>| {
        let (k, g) = (c[i].key.as_str(), c[i].group.as_str());
        if keys.contains(&k) || groups.iter().filter(|x| **x == g).count() >= PER_GROUP {
            return false;
        }
        keys.push(k);
        groups.push(g);
        out.push(i);
        true
    };
    for (b, q) in quota.iter().enumerate() {
        let mine: Vec<usize> = order.iter().copied().filter(|&i| bucket(c[i].confidence) == b).collect();
        // Shuffle the longest third (at least 3 x quota) so decks differ, then the rest by length.
        let head = (q * 3).max(mine.len() / 3).min(mine.len());
        let (top, rest) = mine.split_at(head);
        let mut top = top.to_vec();
        top.shuffle(&mut rng);
        let mut got = 0;
        for &i in top.iter().chain(rest) {
            if got >= *q {
                break;
            }
            if take(i, &mut out) {
                got += 1;
            }
        }
    }
    for &i in &order {
        if out.len() >= n {
            break;
        }
        if !out.contains(&i) {
            take(i, &mut out);
        }
    }
    out.shuffle(&mut rng);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(i: usize, group: &str, minutes: f64, confidence: f64) -> Cand {
        Cand { key: format!("k{i}"), group: group.into(), minutes, confidence }
    }

    #[test]
    fn csv_cells_are_quoted_only_when_needed() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a, b"), "\"a, b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("two\nlines"), "\"two\nlines\"");
    }

    #[test]
    fn csv_has_header_one_line_titles_and_no_links() {
        let l = Line { date: "2026-11-26".into(), start: "09:00".into(), end: "09:30".into(), minutes: 30.04, app: "Chrome".into(), title: "Docs, \"Plan\"\nsee https://x.test/a?b=1 now".into(), matcher_confidence: 0.456, answer: "right".into(), ..Default::default() };
        let out = csv(&[l]);
        let mut rows = out.lines();
        assert_eq!(rows.next().unwrap(), HEADER.join(","));
        assert_eq!(rows.next().unwrap(), "2026-11-26,09:00,09:30,30.0,Chrome,,,\"Docs, \"\"Plan\"\" see [link] now\",,,0.46,,,,right,");
        assert!(rows.next().is_none());
    }

    #[test]
    fn instructions_cover_the_rules_and_the_notes_section() {
        let s = file("Last 7 days", "2026-11-26", "1.0.0", &[Line { date: "2026-11-26".into(), ..Default::default() }]);
        assert!(s.contains("Data rows: 1."));
        assert!(s.contains("same number of rows"));
        assert!(s.contains("[removed]"));
        assert!(s.contains("# CLEANUP NOTES (filled in by the AI)"));
        // Every line before the header is a comment; the header follows them.
        let head = s.lines().position(|l| l.starts_with("date,")).unwrap();
        assert!(s.lines().take(head).all(|l| l.starts_with('#')));
    }

    #[test]
    fn deck_mixes_buckets_without_repeats() {
        let mut c = Vec::new();
        for i in 0..40 {
            c.push(cand(i, &format!("app{}", i % 12), 2.0 + i as f64, [0.95, 0.65, 0.3][i % 3]));
        }
        let deck = pick(&c, 20, 7);
        assert_eq!(deck.len(), 20);
        let mut keys: Vec<_> = deck.iter().map(|&i| &c[i].key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 20);
        for g in 0..12 {
            assert!(deck.iter().filter(|&&i| c[i].group == format!("app{g}")).count() <= PER_GROUP);
        }
        for b in 0..3 {
            assert!(deck.iter().filter(|&&i| bucket(c[i].confidence) == b).count() >= 6);
        }
        assert_eq!(pick(&c, 20, 7), deck);
    }

    #[test]
    fn a_short_bucket_is_filled_from_the_others_and_groups_are_capped() {
        let c: Vec<Cand> = (0..10).map(|i| cand(i, if i < 8 { "yt" } else { "mail" }, 5.0, 0.95)).collect();
        let deck = pick(&c, 50, 1);
        assert_eq!(deck.len(), 5);
        assert_eq!(deck.iter().filter(|&&i| c[i].group == "yt").count(), 3);
    }
}
