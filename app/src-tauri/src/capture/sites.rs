//! Websites the person chose never to record. They live in the same `excluded` table as apps, under
//! a stand-in id `site:<domain>`, so the phone's exclude op and the Mac's list carry them as is.
//!
//! A site is skipped entirely, like an excluded app: while it is the page in front, the sample has
//! no focus, so no time, title, address, screenshot or screen text is kept. A domain covers its
//! subdomains (`youtube.com` covers `m.youtube.com`), never the other way round.
//!
//! What cannot be known: a browser whose address MyDay cannot read (Firefox, or any browser without
//! Accessibility). Its pages are recorded as before; the person can exclude the browser itself.

/// The start of a site's id in the `excluded` table.
pub const PREFIX: &str = "site:";

/// The id a site is stored under.
pub fn key(domain: &str) -> String {
    format!("{PREFIX}{domain}")
}

/// The domain a stored id names, if it names a site.
pub fn domain_of_key(key: &str) -> Option<&str> {
    key.strip_prefix(PREFIX)
}

/// What the person typed, as a domain: "https://www.YouTube.com/watch?v=1", "youtube.com/",
/// "*.youtube.com" and "youtube.com" all give "youtube.com". None for anything that is not a host
/// (no dot, spaces, an empty string). Local servers keep their port ("localhost:5173").
pub fn normalize(input: &str) -> Option<String> {
    let t = input.trim().trim_start_matches("*.").trim_start_matches('.');
    if t.is_empty() || t.chars().any(char::is_whitespace) {
        return None;
    }
    let with_scheme = if t.contains("://") { t.to_string() } else { format!("https://{t}") };
    let d = super::domain_of(&with_scheme)?;
    let d = d.trim_end_matches('.').to_string();
    let host = d.split(':').next().unwrap_or("");
    if host.is_empty() || (!host.contains('.') && !super::is_local_host(host)) {
        return None;
    }
    if host.split('.').any(|label| label.is_empty()) {
        return None;
    }
    Some(d)
}

/// Whether `domain` (as `capture::domain_of` gives it) is an excluded site or under one. `is_excluded`
/// answers for a stored id, so the same set serves apps and sites.
pub fn excluded(domain: &str, is_excluded: &dyn Fn(&str) -> bool) -> bool {
    let d = domain.trim().to_lowercase();
    if d.is_empty() {
        return false;
    }
    if is_excluded(&key(&d)) {
        return true;
    }
    // Walk up the parents: a.b.example.com, b.example.com, example.com. A bare top-level domain
    // ("com") is never a site anyone added, and normalize refuses it.
    let host = d.split(':').next().unwrap_or(&d);
    let mut rest = host;
    while let Some((_, parent)) = rest.split_once('.') {
        if !parent.contains('.') {
            break;
        }
        if is_excluded(&key(parent)) {
            return true;
        }
        rest = parent;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn typed_addresses_become_domains() {
        for t in ["youtube.com", "YouTube.com", "www.youtube.com", "https://www.youtube.com/watch?v=1", "http://youtube.com/", "*.youtube.com", " youtube.com "] {
            assert_eq!(normalize(t).as_deref(), Some("youtube.com"), "{t}");
        }
        assert_eq!(normalize("m.youtube.com").as_deref(), Some("m.youtube.com"));
        assert_eq!(normalize("localhost:5173").as_deref(), Some("localhost:5173"));
        for t in ["", "  ", "youtube", "you tube.com", "com", "https://", ".", "a..com"] {
            assert_eq!(normalize(t), None, "{t}");
        }
    }

    #[test]
    fn a_site_covers_its_subdomains_only() {
        let set: HashSet<String> = [key("youtube.com"), "com.spotify.client".to_string()].into_iter().collect();
        let f = |k: &str| set.contains(k);
        assert!(excluded("youtube.com", &f));
        assert!(excluded("m.youtube.com", &f));
        assert!(excluded("a.b.youtube.com", &f));
        assert!(!excluded("notyoutube.com", &f));
        assert!(!excluded("youtube.com.evil.net", &f));
        assert!(!excluded("google.com", &f));
        assert!(!excluded("", &f));
        // An app id in the same set is never read as a site.
        assert!(!excluded("client.spotify.com", &f));
        assert_eq!(domain_of_key("site:youtube.com"), Some("youtube.com"));
        assert_eq!(domain_of_key("com.google.Chrome"), None);
    }
}
