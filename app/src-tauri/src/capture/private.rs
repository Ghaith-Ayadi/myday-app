//! Private browsing detection, in one place. A private window is counted as time only: no title,
//! address, domain, screenshot or OCR is kept for it (see `Focus::private`).
//!
//! Signals, by browser:
//! - Chrome, Chrome Beta/Dev, Brave, Edge, Vivaldi, Chromium, Opera, Arc: AppleScript `mode of front
//!   window` is "incognito" (the scripts in `macos.rs` answer `SCRIPT_PRIVATE` instead of a tab).
//!   Opera and Arc answer through `try` blocks, since their dictionaries may not list `mode`; for
//!   those the window title is the fallback.
//! - Safari: the focused window's Accessibility identifier, description or subrole names "private"
//!   (Safari has no AppleScript flag). Not confirmed against a real Safari here; the title
//!   fallback ("Private Browsing") backs it up.
//! - Firefox: no scripting, so the title: Firefox appends "Private Browsing" ("Mozilla Firefox
//!   Private Browsing").
//! - Every browser, as a fallback: the title carries a marker such as "(Incognito)", "[InPrivate]",
//!   "(Private)", "New Incognito Tab", or starts or ends with "Private Browsing".
//! - A browser MyDay does not know by name (anything the system opens web links with, see
//!   `set_web_apps`): the title markers, the window's Accessibility markers, and, when its own
//!   scripting dictionary has Chrome's `mode` of a window, that (`macos::url_script`).
//! - Tor Browser and Mullvad Browser: always private.
//!
//! - Safari, checked again afterwards (`check_safari`): a private window never enters Safari's
//!   history, so a Safari page that is not in History.db 20 minutes later is treated as private
//!   after the fact: its title, address and site go, and so do its screenshots and screen text.
//!
//! What cannot be known: a browser MyDay does not know by name that marks a private window in
//! none of these places and keeps no history MyDay can read. Its private windows are recorded like
//! any other window; the person can exclude the app (Settings › Privacy › Never recorded).

/// What the first line of an AppleScript answer says when the front window is private.
pub const SCRIPT_PRIVATE: &str = "@@private@@";

/// The name private time goes by in the app, and the stand-in bundle id (so no rule or Quick check
/// answer made for it can reach the real browser).
pub const NAME: &str = "Private browsing";
pub const BUNDLE_ID: &str = "com.myday.private-browsing";

/// What the Accessibility tree and AppleScript said about the front window.
#[derive(Debug, Clone, Default)]
pub struct AxInfo {
    /// `mode of front window` from AppleScript, when it was asked ("incognito" or "normal").
    pub mode: Option<String>,
    /// The focused window's AXIdentifier, AXDescription and AXSubrole.
    pub markers: Vec<String>,
}

const BROWSERS: &[&str] = &[
    "com.apple.Safari",
    "com.apple.SafariTechnologyPreview",
    "com.google.Chrome",
    "com.google.Chrome.beta",
    "com.google.Chrome.dev",
    "com.google.Chrome.canary",
    "com.brave.Browser",
    "com.brave.Browser.beta",
    "com.brave.Browser.nightly",
    "com.microsoft.edgemac",
    "com.microsoft.edgemac.Beta",
    "com.microsoft.edgemac.Dev",
    "com.vivaldi.Vivaldi",
    "org.chromium.Chromium",
    "company.thebrowser.Browser",
    "com.operasoftware.Opera",
    "com.operasoftware.OperaGX",
    "org.mozilla.firefox",
    "org.mozilla.firefoxdeveloperedition",
    "org.mozilla.nightly",
    "app.zen-browser.zen",
    "com.kagi.kagimacOS",
];

/// Browsers whose every window is private by design (they keep no history and are used for that):
/// always time only, whatever the title says.
const ALWAYS_PRIVATE: &[&str] = &["org.torproject.torbrowser", "net.mullvad.mullvadbrowser"];

/// Apps that open web links on this computer, as the system lists them (`set_web_apps`). The fixed
/// list above cannot keep up with new browsers; anything the system would open a link with is
/// treated as one, so its private windows are looked for too.
static WEB_APPS: std::sync::RwLock<Option<std::collections::HashSet<String>>> = std::sync::RwLock::new(None);

/// Tells this module which apps open web links here (the capture thread asks the system).
pub fn set_web_apps(bundle_ids: impl IntoIterator<Item = String>) {
    if let Ok(mut w) = WEB_APPS.write() {
        *w = Some(bundle_ids.into_iter().map(|b| b.to_lowercase()).collect());
    }
}

/// A browser MyDay knows by name.
fn listed(bundle_id: &str) -> bool {
    BROWSERS.contains(&bundle_id) || ALWAYS_PRIVATE.contains(&bundle_id)
}

pub fn is_browser(bundle_id: &str) -> bool {
    listed(bundle_id) || WEB_APPS.read().ok().is_some_and(|w| w.as_ref().is_some_and(|w| w.contains(&bundle_id.to_lowercase())))
}

/// Whether the window's Accessibility markers are worth reading for this browser: Safari, which
/// marks private windows there, and any browser MyDay does not know by name, which may.
pub fn reads_markers(bundle_id: &str) -> bool {
    is_safari(bundle_id) || (is_browser(bundle_id) && !listed(bundle_id))
}

fn is_safari(bundle_id: &str) -> bool {
    bundle_id.starts_with("com.apple.Safari")
}

/// Whether a window title marks a private window. Only forms a page title would not normally have:
/// a bracketed marker, a "New ... tab" title, or "Private Browsing" at the start or end.
pub fn title_is_private(title: &str) -> bool {
    let t = title.trim().to_lowercase();
    if t.is_empty() {
        return false;
    }
    const BRACKETED: [&str; 8] = ["(incognito)", "[incognito]", "(inprivate)", "[inprivate]", "(private)", "[private]", "(private browsing)", "[private browsing]"];
    if BRACKETED.iter().any(|m| t.contains(m)) {
        return true;
    }
    if t.starts_with("new incognito tab") || t.starts_with("new inprivate tab") || t.starts_with("inprivate - ") || t.ends_with(" - incognito") || t.ends_with(" - inprivate") {
        return true;
    }
    t == "private browsing" || t.starts_with("private browsing ") || t.ends_with(" private browsing")
}

/// Whether the front window of `bundle_id` is a private window. Pure: the callers gather the title
/// and `ax` (AppleScript mode, Accessibility markers); anything that is not a browser is never private.
pub fn is_private(bundle_id: &str, title: Option<&str>, ax: &AxInfo) -> bool {
    if !is_browser(bundle_id) {
        return false;
    }
    if ALWAYS_PRIVATE.contains(&bundle_id) {
        return true;
    }
    if ax.mode.as_deref().is_some_and(|m| m.trim().eq_ignore_ascii_case("incognito")) {
        return true;
    }
    if is_safari(bundle_id) && ax.markers.iter().any(|m| m.to_lowercase().contains("private")) {
        return true;
    }
    // A browser not known by name: the same place Safari uses, and either word.
    if !listed(bundle_id) && ax.markers.iter().any(|m| ["private", "incognito"].iter().any(|w| m.to_lowercase().contains(w))) {
        return true;
    }
    title.is_some_and(title_is_private)
}

/// A web address as Safari's history and MyDay both can hold it: host without "www.", path
/// without a trailing slash, no query or fragment (MyDay stores addresses without them).
fn page_key(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let host = u.host_str()?.trim_start_matches("www.").to_lowercase();
    Some(format!("{host}{}", u.path().trim_end_matches('/')))
}

/// Of the Safari windows given as (window id, address), the ones whose page is in none of the
/// history `visits`: pages a private window showed (Safari keeps no history for those).
pub fn missing_from_history(windows: &[(i64, String)], visits: &[String]) -> Vec<i64> {
    let seen: std::collections::HashSet<String> = visits.iter().filter_map(|v| page_key(v)).collect();
    windows.iter().filter(|(_, url)| page_key(url).is_some_and(|k| !seen.contains(&k))).map(|(id, _)| *id).collect()
}

/// How long a Safari page waits before its history is checked (Safari writes visits at once; the
/// margin covers a copy taken mid-write).
const SAFARI_SETTLE_MS: i64 = 20 * 60_000;

/// Safari has no flag for a private window that MyDay can read for sure, so its windows are checked
/// against Safari's own history once they have settled: a page Safari did not keep was shown in a
/// private window, and is made time only, with its screenshots and screen text deleted. Runs every
/// few minutes; does nothing without Full Disk Access (no history to compare with). Returns how
/// many windows were made private. The Mac only (it reads Safari's history through backfill).
#[cfg(desktop)]
pub fn check_safari(conn: &rusqlite::Connection, now: i64) -> usize {
    let upto = now - SAFARI_SETTLE_MS;
    let from: i64 = crate::myday::setting(conn, "safari_checked_until").and_then(|v| v.parse().ok()).unwrap_or(upto - 6 * 3_600_000);
    if upto <= from {
        return 0;
    }
    let windows: Vec<(i64, String)> = conn
        .prepare("SELECT id, url FROM sessions WHERE bundle_id LIKE 'com.apple.Safari%' AND private = 0 AND estimated = 0 AND url IS NOT NULL AND url != '' AND started_at > ?1 AND started_at <= ?2")
        .and_then(|mut s| s.query_map([from, upto], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .unwrap_or_default();
    if windows.is_empty() {
        let _ = crate::myday::set_setting(conn, "safari_checked_until", &upto.to_string());
        return 0;
    }
    let history = crate::backfill::browser::Safari::open();
    // A page open in a tab may have been loaded long before the window was counted.
    let visits: Vec<String> = history.visits(from - 24 * 3_600_000, now).into_iter().map(|v| v.url).collect();
    if visits.is_empty() {
        // No history to compare with (no Full Disk Access, or history switched off): try later.
        return 0;
    }
    let private = missing_from_history(&windows, &visits);
    for id in &private {
        make_private(conn, *id);
    }
    let _ = crate::myday::set_setting(conn, "safari_checked_until", &upto.to_string());
    private.len()
}

/// A window found to be private after the fact: time only, like one caught at once. Its
/// screenshots and the text read from them go too.
#[cfg(desktop)]
fn make_private(conn: &rusqlite::Connection, id: i64) {
    let _ = conn.execute("UPDATE sessions SET title = NULL, url = NULL, domain = NULL, account = NULL, project = NULL, private = 1 WHERE id = ?1", [id]);
    let shots: Vec<Option<String>> = conn
        .prepare("SELECT path FROM screen_text WHERE window_id = ?1")
        .and_then(|mut s| s.query_map([id], |r| r.get(0))?.collect())
        .unwrap_or_default();
    for p in shots.into_iter().flatten() {
        let p = std::path::Path::new(&p);
        let _ = std::fs::remove_file(p);
        if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
            let _ = std::fs::remove_file(p.with_file_name(format!("{stem}-t.jpg")));
        }
    }
    let _ = conn.execute("DELETE FROM screen_text WHERE window_id = ?1", [id]);
}

/// Phrases only a browser's own private-window UI shows (new-tab pages, banners). Used by the
/// opt-in cleanup only. The bare word "incognito" in code or chat never matches.
const SCREEN_PHRASES: [&str; 9] = [
    "new incognito tab",
    "new inprivate tab",
    "you've gone incognito",
    "you\u{2019}ve gone incognito",
    "now you can browse privately",
    "inprivate browsing",
    "private browsing enabled",
    "you\u{2019}re in a private window",
    "you're in a private window",
];

/// Lines that are a browser's own chip or headline on their own: Chrome's "Incognito" profile chip,
/// Edge's "InPrivate" chip, Safari's "Private Browsing" banner.
const SCREEN_LINES: [&str; 3] = ["incognito", "inprivate", "private browsing"];

/// Whether OCR text shows a private browser window: a phrase from the browser's own private UI, a
/// line that is exactly its chip or banner, or a window title ending in Firefox's private suffix.
pub fn screen_text_is_private(text: &str) -> bool {
    let t = text.to_lowercase();
    if SCREEN_PHRASES.iter().any(|p| t.contains(p)) {
        return true;
    }
    let lines: Vec<&str> = t.lines().map(|l| l.trim()).collect();
    if lines.iter().any(|l| SCREEN_LINES.contains(l)) {
        return true;
    }
    lines.iter().any(|l| {
        ["\u{2014} private browsing", "- private browsing", "\u{2013} private browsing"].iter().any(|suf| l.ends_with(suf)) && l.contains("firefox") || l.ends_with("mozilla firefox private browsing")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_safari_page_missing_from_history_was_private() {
        let windows = vec![(1, "https://www.example.com/a/".to_string()), (2, "https://secret.example.org/x".to_string()), (3, "https://news.site/p".to_string())];
        let visits = vec!["https://example.com/a?utm=1".to_string(), "https://news.site/p#top".to_string()];
        assert_eq!(missing_from_history(&windows, &visits), vec![2]);
    }

    fn ax(mode: Option<&str>, markers: &[&str]) -> AxInfo {
        AxInfo { mode: mode.map(Into::into), markers: markers.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn chrome_family_incognito_by_applescript_mode() {
        for b in ["com.google.Chrome", "com.google.Chrome.beta", "com.brave.Browser", "com.microsoft.edgemac", "com.vivaldi.Vivaldi", "org.chromium.Chromium"] {
            assert!(is_private(b, Some("Inbox"), &ax(Some("incognito"), &[])), "{b}");
            assert!(!is_private(b, Some("Inbox"), &ax(Some("normal"), &[])), "{b}");
        }
    }

    #[test]
    fn arc_and_opera_by_mode_or_title() {
        assert!(is_private("company.thebrowser.Browser", Some("Docs"), &ax(Some("incognito"), &[])));
        assert!(is_private("com.operasoftware.Opera", Some("Docs"), &ax(Some("incognito"), &[])));
        assert!(is_private("com.operasoftware.Opera", Some("Docs - Opera (Private)"), &ax(None, &[])));
        assert!(is_private("company.thebrowser.Browser", Some("New Incognito Tab"), &ax(None, &[])));
        assert!(!is_private("company.thebrowser.Browser", Some("Docs"), &ax(None, &[])));
    }

    #[test]
    fn safari_private_by_accessibility_signal() {
        assert!(is_private("com.apple.Safari", Some("Apple"), &ax(None, &["", "Private Window", ""])));
        assert!(is_private("com.apple.Safari", Some("Apple"), &ax(None, &["PrivateBrowsingWindow"])));
        assert!(is_private("com.apple.SafariTechnologyPreview", Some("Apple"), &ax(None, &["private"])));
        assert!(!is_private("com.apple.Safari", Some("Apple"), &ax(None, &["standard window", "AXStandardWindow"])));
        assert!(is_private("com.apple.Safari", Some("Private Browsing"), &ax(None, &[])));
        // The marker only counts for Safari.
        assert!(!is_private("com.google.Chrome", Some("Apple"), &ax(None, &["private"])));
    }

    #[test]
    fn a_browser_not_on_the_list_is_still_checked_and_some_are_always_private() {
        // Not a browser as far as MyDay knows: nothing about it is private.
        assert!(!is_private("com.example.newbrowser", Some("Docs (Incognito)"), &ax(Some("incognito"), &["private"])));
        // The system says it opens web links: now every signal counts.
        set_web_apps(["com.example.NewBrowser".to_string(), "com.google.Chrome".to_string()]);
        assert!(is_browser("com.example.newbrowser") && reads_markers("com.example.newbrowser"));
        assert!(is_private("com.example.newbrowser", Some("Docs (Incognito)"), &ax(None, &[])));
        assert!(is_private("com.example.newbrowser", Some("Docs"), &ax(Some("incognito"), &[])));
        assert!(is_private("com.example.newbrowser", Some("Docs"), &ax(None, &["", "IncognitoWindow", ""])));
        assert!(is_private("com.example.newbrowser", Some("Docs \u{2014} Private Browsing"), &ax(None, &[])));
        assert!(!is_private("com.example.newbrowser", Some("Docs"), &ax(Some("normal"), &["AXStandardWindow"])));
        // A browser known by name keeps its own rules: the marker is not read for Chrome.
        assert!(!reads_markers("com.google.Chrome"));
        assert!(!is_private("com.google.Chrome", Some("Apple"), &ax(None, &["private"])));
        // Tor and Mullvad: every window, whatever it is called.
        assert!(is_private("org.torproject.torbrowser", Some("Example Domain"), &ax(None, &[])));
        assert!(is_private("net.mullvad.mullvadbrowser", None, &ax(None, &[])));
        if let Ok(mut w) = WEB_APPS.write() {
            *w = None;
        }
    }

    #[test]
    fn firefox_by_title_suffix() {
        assert!(is_private("org.mozilla.firefox", Some("Example Domain \u{2014} Mozilla Firefox Private Browsing"), &ax(None, &[])));
        assert!(is_private("org.mozilla.firefox", Some("Mozilla Firefox Private Browsing"), &ax(None, &[])));
        assert!(is_private("org.mozilla.firefox", Some("Example Domain - Private Browsing"), &ax(None, &[])));
        assert!(!is_private("org.mozilla.firefox", Some("Example Domain \u{2014} Mozilla Firefox"), &ax(None, &[])));
    }

    #[test]
    fn edge_inprivate_by_title() {
        assert!(is_private("com.microsoft.edgemac", Some("Bing and 1 more page - [InPrivate] - Microsoft Edge"), &ax(None, &[])));
        assert!(is_private("com.microsoft.edgemac", Some("New InPrivate tab"), &ax(None, &[])));
        assert!(is_private("com.google.Chrome", Some("New Tab - Google Chrome (Incognito)"), &ax(None, &[])));
        assert!(is_private("com.brave.Browser", Some("Docs - Brave (Private)"), &ax(None, &[])));
    }

    #[test]
    fn normal_windows_and_other_apps_are_not_private() {
        assert!(!is_private("com.google.Chrome", Some("Inbox - Google Chrome"), &ax(Some("normal"), &[])));
        assert!(!is_private("com.google.Chrome", Some("What is incognito mode and how it works"), &ax(None, &[])));
        assert!(!is_private("com.google.Chrome", None, &ax(None, &[])));
        // Not a browser: a document that mentions incognito, or a mode that lied.
        assert!(!is_private("com.apple.TextEdit", Some("Notes (Incognito)"), &ax(Some("incognito"), &["private"])));
    }

    #[test]
    fn ocr_markers() {
        assert!(screen_text_is_private("You\u{2019}ve gone Incognito\nPages you view won't appear"));
        assert!(screen_text_is_private("InPrivate browsing"));
        assert!(screen_text_is_private("Private Browsing\nSafari doesn't remember"));
        assert!(!screen_text_is_private("fn main() { println!(\"hi\") }"));
    }

    #[test]
    fn screen_text_needs_the_browsers_own_marker() {
        // The browser's own UI.
        assert!(screen_text_is_private("google.com\nIncognito\nNew Tab"));
        assert!(screen_text_is_private("Bing\nInPrivate\nSearch"));
        assert!(screen_text_is_private("Docs \u{2014} Mozilla Firefox Private Browsing"));
        assert!(screen_text_is_private("You're in a private window"));
        // Code, chat and articles that only mention the words.
        assert!(!screen_text_is_private("if mode of front window is \"incognito\" then return \"\""));
        assert!(!screen_text_is_private("Detect Chrome Incognito, Safari Private and Edge InPrivate windows"));
        assert!(!screen_text_is_private("const SCREEN_MARKERS = [\"incognito\", \"inprivate\", \"private browsing\"];"));
        assert!(!screen_text_is_private("How to turn on private browsing in Safari"));
        assert!(!screen_text_is_private("What are we doing about private browsing?"));
    }
}
