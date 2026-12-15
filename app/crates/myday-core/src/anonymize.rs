//! Scrubbing before anything leaves the device (Pro gateway only, Q39). Card numbers, API tokens
//! and passwords are always removed; emails, phone numbers, paths and URL paths and queries
//! become placeholders; names and project names are replaced from a map that stays on the device.

use std::collections::HashMap;

#[derive(Debug, Default)]
pub struct Scrubber {
    /// Also replace what looks like a person's name: a known first name (`data/first-names.txt`),
    /// with the surname after it, becomes "[person]". Used for what goes to an assistant (MCP).
    pub people: bool,
    /// Real value to placeholder, e.g. "Altavia" to "Project 1". Kept on the device.
    pub map: HashMap<String, String>,
}

fn looks_like_card(digits: &str) -> bool {
    // Only a run of digits (spaces or dashes between groups) can be a card: digits picked out of
    // a hex id, a hash or a UUID are not one (GH #24: rule ids came back as "[card]").
    if !digits.chars().all(|c| c.is_ascii_digit() || c == ' ' || c == '-') {
        return false;
    }
    let d: Vec<u32> = digits.chars().filter_map(|c| c.to_digit(10)).collect();
    if d.len() < 13 || d.len() > 19 {
        return false;
    }
    // Luhn.
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &x)| if i % 2 == 1 { let y = x * 2; if y > 9 { y - 9 } else { y } } else { x })
        .sum();
    sum % 10 == 0
}

fn looks_like_token(w: &str) -> bool {
    let w = w.trim_matches(|c: char| !c.is_alphanumeric());
    let prefixes = ["sk-", "sk_", "pk_", "ghp_", "gho_", "github_pat_", "xox", "AKIA", "eyJ", "glpat-", "AIza"];
    if prefixes.iter().any(|p| w.starts_with(p)) && w.len() >= 16 {
        return true;
    }
    let alnum = w.chars().filter(|c| c.is_ascii_alphanumeric()).count();
    let digits = w.chars().filter(|c| c.is_ascii_digit()).count();
    let upper = w.chars().filter(|c| c.is_ascii_uppercase()).count();
    w.len() >= 24 && alnum * 10 >= w.len() * 9 && digits >= 3 && upper >= 3
}

/// Card numbers written in groups ("4111 1111 1111 1111").
fn scrub_spaced_cards(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let mut j = i;
            while j < chars.len() && (chars[j].is_ascii_digit() || ((chars[j] == ' ' || chars[j] == '-') && j + 1 < chars.len() && chars[j + 1].is_ascii_digit())) {
                j += 1;
            }
            let run: String = chars[i..j].iter().collect();
            if looks_like_card(&run) {
                out.push_str("[card]");
            } else {
                out.push_str(&run);
            }
            i = j;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Phone numbers written in groups ("+351 912 345 678", "(212) 555-0199"): nine digits or more.
fn scrub_spaced_phones(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let starts = chars[i] == '+' || chars[i] == '(' || chars[i].is_ascii_digit();
        let fresh = i == 0 || !chars[i - 1].is_alphanumeric();
        if starts && fresh {
            let mut j = i;
            while j < chars.len() && (chars[j].is_ascii_digit() || "+()- ".contains(chars[j])) {
                j += 1;
            }
            // Give back trailing spaces and dashes.
            while j > i && " -".contains(chars[j - 1]) {
                j -= 1;
            }
            let run: String = chars[i..j].iter().collect();
            let digits = run.chars().filter(|c| c.is_ascii_digit()).count();
            if digits >= 9 && run.contains(' ') && (j == chars.len() || !chars[j].is_alphanumeric()) {
                out.push_str("[phone]");
                i = j;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Direction marks and zero-width characters some apps put in names ("\u{200e}WhatsApp").
fn strip_invisible(text: &str) -> String {
    text.chars().filter(|c| !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')).collect()
}

/// Call windows name the other person: "Sam Lee - WhatsApp video call", "Meet - Intro call
/// between Ayadi and Sam Lee", "FaceTime · Sam". The person goes, the kind of call stays.
fn scrub_calls(text: &str) -> String {
    for marker in [" - WhatsApp video call", " - WhatsApp voice call", " - WhatsApp call"] {
        if let Some(i) = text.find(marker) {
            let head = &text[..i];
            let start = head.rfind(['·', '"', '(']).map(|j| j + head[j..].chars().next().unwrap().len_utf8()).unwrap_or(0);
            let lead = if start > 0 && head[start..].starts_with(' ') { " " } else { "" };
            return format!("{}{lead}[person]{}", &text[..start], &text[i..]);
        }
    }
    for marker in ["Meet - ", "Zoom Meeting - ", "FaceTime - ", "FaceTime · "] {
        if let Some(i) = text.find(marker) {
            let end = text[i..].find(['"', ')']).map(|j| i + j).unwrap_or(text.len());
            return format!("{}{}[meeting]{}", &text[..i], marker, &text[end..]);
        }
    }
    text.to_string()
}

static FIRST_NAMES: &str = include_str!("../data/first-names.txt");

/// First names that are also everyday words, places or product names: counted as a person only
/// with a capitalized surname right after ("Grace Kim", not "Amazing Grace" or "Jordan").
const AMBIGUOUS: &[&str] = &[
    "alexa", "angel", "april", "aria", "art", "austin", "ava", "bill", "chase", "cora", "dawn", "dean", "faith", "florence", "gemma", "georgia", "grace", "guy", "harper", "hope", "hugo", "iris", "ivy", "jack", "jade", "jan", "jordan", "joy", "julia", "june", "lily", "mark", "max", "maya", "may", "milan", "morgan", "nada", "pascal", "ray", "rick", "rob", "rosa", "rose", "ruby", "said", "sofia", "summer", "vera", "victoria", "wendy", "will",
];

fn first_names() -> &'static std::collections::HashSet<&'static str> {
    static SET: std::sync::OnceLock<std::collections::HashSet<&'static str>> = std::sync::OnceLock::new();
    SET.get_or_init(|| FIRST_NAMES.lines().filter(|l| !l.starts_with('#')).flat_map(str::split_whitespace).chain(AMBIGUOUS.iter().copied()).collect())
}

/// "Sam", "Ana-Maria", "O'Neil": a capital, then letters (a hyphen or apostrophe inside).
fn capitalized(word: &str) -> bool {
    let mut c = word.chars();
    c.next().is_some_and(char::is_uppercase) && word.chars().count() >= 2 && word.chars().all(|ch| ch.is_alphabetic() || ch == '-' || ch == '\'') && word.chars().skip(1).any(char::is_lowercase)
}

/// The letters of a word without accents, lowercase ("Hélène" -> "helene"), to look it up.
fn plain(word: &str) -> String {
    word.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            x => x,
        })
        .collect()
}

/// People named in free text: a known first name, and the capitalized word after it (the
/// surname), become "[person]". "Lunch with Sam Lee" -> "Lunch with [person]".
fn scrub_people(text: &str) -> String {
    let names = first_names();
    let words: Vec<&str> = text.split(' ').collect();
    let core = |w: &str| -> (usize, usize) {
        let t = w.trim_start_matches(|c: char| ",.;:()[]<>\"'“”‘’!?|·".contains(c));
        let start = w.len() - t.len();
        let t = t.trim_end_matches(|c: char| ",.;:()[]<>\"'“”‘’!?|·".contains(c));
        (start, start + t.len())
    };
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        let (a, b) = core(w);
        let c = &w[a..b];
        // "Sam's" is Sam.
        let base = c.strip_suffix("'s").or_else(|| c.strip_suffix("’s")).unwrap_or(c);
        if capitalized(base) && names.contains(plain(base).as_str()) {
            let next = words.get(i + 1).map(|n| {
                let (na, nb) = core(n);
                (n, na, nb)
            });
            let surname = next.filter(|(n, na, nb)| *na == 0 && capitalized(&n[*na..*nb]) && b == w.len());
            if let Some((n, _, nb)) = surname {
                out.push(format!("{}[person]{}", &w[..a], &n[nb..]));
                i += 2;
                continue;
            }
            if !AMBIGUOUS.contains(&plain(base).as_str()) {
                out.push(format!("{}[person]{}{}", &w[..a], &c[base.len()..], &w[b..]));
                i += 1;
                continue;
            }
        }
        out.push(w.to_string());
        i += 1;
    }
    out.join(" ")
}

fn looks_like_path(core: &str) -> bool {
    if core.starts_with("~/") {
        return true;
    }
    // "/Users/x/y", not a lone "/" or "a/b" in a title.
    core.starts_with('/') && core.chars().nth(1).is_some_and(|c| c.is_alphanumeric() || c == '.') && core.matches('/').count() >= 2
}

impl Scrubber {
    pub fn new() -> Scrubber {
        Scrubber::default()
    }

    /// Adds a name (a project, a person) to always replace, with its placeholder kind.
    pub fn protect(&mut self, real: &str, kind: &str) {
        if real.trim().is_empty() || self.map.contains_key(real) {
            return;
        }
        let n = self.map.values().filter(|v| v.starts_with(kind)).count() + 1;
        self.map.insert(real.to_string(), format!("{kind} {n}"));
    }

    pub fn scrub(&self, text: &str) -> String {
        let text = scrub_calls(&scrub_spaced_phones(&scrub_spaced_cards(&strip_invisible(text))));
        let mut out: Vec<String> = Vec::new();
        for word in text.split(' ') {
            let core = word.trim_matches(|c: char| ",.;:()[]<>\"'".contains(c));
            let replaced = if core.contains('@') && core.contains('.') && !core.starts_with('@') {
                Some("[email]".to_string())
            } else if looks_like_card(core) {
                Some("[card]".to_string())
            } else if looks_like_token(core) {
                Some("[secret]".to_string())
            } else if core.starts_with("http://") || core.starts_with("https://") {
                let host = core.split("://").nth(1).unwrap_or("").split(['/', '?', '#']).next().unwrap_or("");
                Some(format!("https://{host}/[path]"))
            } else if looks_like_path(core) {
                Some("[path]".to_string())
            } else if core.chars().filter(|c| c.is_ascii_digit()).count() >= 9 && core.chars().all(|c| c.is_ascii_digit() || "+-() ".contains(c)) {
                Some("[phone]".to_string())
            } else {
                None
            };
            out.push(match replaced {
                Some(r) => word.replace(core, &r),
                None => word.to_string(),
            });
        }
        let mut s = out.join(" ");
        // Longest names first so "Altavia Cloud" goes before "Altavia".
        let mut names: Vec<(&String, &String)> = self.map.iter().collect();
        names.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        for (real, ph) in names {
            s = s.replace(real.as_str(), ph);
        }
        if self.people {
            s = scrub_people(&s);
        }
        s
    }

    /// Puts the real names back into an answer.
    pub fn restore(&self, text: &str) -> String {
        let mut s = text.to_string();
        let mut names: Vec<(&String, &String)> = self.map.iter().collect();
        names.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
        for (real, ph) in names {
            s = s.replace(ph.as_str(), real);
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_named_in_titles_and_rules_become_person() {
        let s = Scrubber { people: true, ..Default::default() };
        assert_eq!(s.scrub("Lunch with Sam Lee"), "Lunch with [person]");
        assert_eq!(s.scrub("Re: Hélène's contract (draft)"), "Re: [person]'s contract (draft)");
        assert_eq!(s.scrub("Claude: Contract review for Mohamed Ben Ali"), "Claude: Contract review for [person] [person]");
        assert_eq!(s.scrub("Fatima | Messenger"), "[person] | Messenger");
        // Everyday words that are also names stay, unless a surname follows.
        assert_eq!(s.scrub("Amazing Grace on YouTube"), "Amazing Grace on YouTube");
        assert_eq!(s.scrub("Call with Grace Kim"), "Call with [person]");
        assert_eq!(s.scrub("Jordan travel plans"), "Jordan travel plans");
        // Off unless asked for.
        assert_eq!(Scrubber::default().scrub("Lunch with Sam Lee"), "Lunch with Sam Lee");
    }

    #[test]
    fn scrubs_secrets_contacts_and_names() {
        let mut s = Scrubber::new();
        s.protect("Altavia", "Project");
        let t = s.scrub("Re: invoice for ayadi@example.com card 4111 1111 1111 1111 key sk-abcdefghijklmnop1234 at https://console.altavia.io/org/42?x=1 in /Users/ayadi/code/Altavia for the Altavia standup");
        assert!(t.contains("[card]") && t.contains("[email]") && t.contains("[secret]") && t.contains("https://console.altavia.io/[path]") && t.contains("[path]"), "{t}");
        assert!(!t.contains("ayadi@"));
        assert!(t.contains("Project 1"));
        assert_eq!(s.restore("Project 1 work"), "Altavia work");
        assert!(looks_like_card("4111111111111111"));
        let p = s.scrub("call +351 912 345 678 or (212) 555-0199 at 14:02, 2026-11-27, 3h 10m, 1 234 567 steps");
        assert!(!p.contains("912") && !p.contains("555"), "{p}");
        assert!(p.contains("14:02") && p.contains("2026-11-27") && p.contains("3h 10m"), "{p}");
        let c = s.scrub("\u{200e}Selim - WhatsApp video call");
        assert_eq!(c, "[person] - WhatsApp video call");
        let m = s.scrub("Google Chrome · Meet - Intro call between Ayadi and Fiona Dalton - Camera on");
        assert!(!m.contains("Fiona") && m.contains("Meet - [meeting]"), "{m}");
        let t = s.scrub("Michael Fassbender / Stelios / 300 and /Users/x/notes");
        assert!(t.contains("Fassbender / Stelios / 300") && t.ends_with("[path]"), "{t}");
        assert!(!looks_like_card("4111111111111112"));
        // Digits inside a hex id are not a card (GH #24).
        assert!(!looks_like_card("772691a2dd3aaa2f59b930c5fba1789f"));
        assert_eq!(Scrubber::new().scrub("c:772691a2dd3aaa2f59b930c5fba1789f"), "c:772691a2dd3aaa2f59b930c5fba1789f");
    }
}
