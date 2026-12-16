//! The shipped list of common apps and sites with their usual category (Q86). AI chat and coding
//! tools default to work for Myday's first users (engineers and AI users).
//!
//! It also carries a large built-in list of known work tools (IDEs, terminals, design, docs, PM,
//! office, cloud consoles, dev docs, CRM and ops, work chat and calls) so they are Work for every
//! user from day one. It is general, never tuned to one person's data, and your own rules and
//! fixes always win. Tools people also use for life (browsers, YouTube, mail, AI chat, notes and
//! to-do apps) stay `ambiguous` or carry an Open class, so the list never forces them to Work.
//! To add a tool, append one JSON line to `data/catalog.jsonl`.

use std::collections::HashMap;

use serde::Deserialize;

use crate::matcher_v3::Class;
use crate::model::Window;

#[derive(Debug, Clone, Deserialize)]
pub struct Entry {
    pub id: String,
    pub kind: String,
    #[serde(rename = "match")]
    pub matcher: Match,
    pub name: String,
    /// work | play | other
    pub default: String,
    #[serde(default)]
    pub ambiguous: bool,
    /// System processes that say nothing about intent (Finder, loginwindow).
    #[serde(default)]
    pub system: bool,
    /// Messaging and calls: time here also counts as People (an overlay).
    #[serde(default)]
    pub people: bool,
    /// What a call here is by default (Q: calls): "work" (Slack, Zoom, Meet, Teams: the project
    /// comes from the profile or workspace) or "personal" (Messenger, WhatsApp, FaceTime: no
    /// project). Every call also counts as People.
    #[serde(default)]
    pub calls: Option<String>,
    /// Every window of this app or site is a call (FaceTime, Google Meet), whatever its title.
    #[serde(default)]
    pub call_app: bool,
    /// Matcher v3 activity class (building, making, asking_ai, email, ...), see `matcher_v3`.
    #[serde(default)]
    pub class: Option<Class>,
}

impl Entry {
    /// The category of time in this app where there is no window to read, only that the app was
    /// in front (the iPhone's app time). A personal chat app is what its Mac windows are, the
    /// Messaging class's category (Play, with People on top); every other app keeps its `default`.
    pub fn app_category(&self) -> &str {
        match self.class {
            Some(Class::Messaging) => Class::Messaging.category().unwrap_or(&self.default),
            _ => &self.default,
        }
    }

    /// A personal chat app (WhatsApp, Messenger, Telegram, Signal, Discord): its time counts as
    /// People on top of its own category.
    pub fn is_chat_app(&self) -> bool {
        self.kind == "app" && self.class == Some(Class::Messaging)
    }
}

/// Whether a window title reads like a call: "Messenger call", "Huddle: #design", "Zoom Meeting".
/// Whole words only, so "Being Called", "callback" or "rappel" are not calls. A title alone is
/// weak: only `Catalog::people` and `Catalog::call` decide where it counts.
pub fn title_is_call(title: &str) -> bool {
    let t = title.to_lowercase();
    t.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "call" | "calls" | "calling" | "huddle" | "meeting" | "facetime" | "appel" | "appels"))
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Match {
    #[serde(default)]
    pub bundle_ids: Vec<String>,
    #[serde(default)]
    pub domains: Vec<String>,
}

pub struct Catalog {
    entries: Vec<Entry>,
    by_bundle: HashMap<String, usize>,
    by_domain: HashMap<String, usize>,
    /// Sites by their name, lowercased ("netflix", "youtube"), for titles that name a site when the
    /// browser gave no address. A name two sites share is left out.
    by_site_name: HashMap<String, Option<usize>>,
}

const SHIPPED: &str = include_str!("../data/catalog.jsonl");

impl Catalog {
    pub fn shipped() -> Catalog {
        Catalog::parse(SHIPPED)
    }

    pub fn parse(jsonl: &str) -> Catalog {
        let entries: Vec<Entry> = jsonl.lines().filter(|l| !l.trim().is_empty()).filter_map(|l| serde_json::from_str(l).ok()).collect();
        let mut by_bundle = HashMap::new();
        let mut by_domain = HashMap::new();
        for (i, e) in entries.iter().enumerate() {
            for b in &e.matcher.bundle_ids {
                by_bundle.insert(b.clone(), i);
            }
            for d in &e.matcher.domains {
                by_domain.insert(d.to_lowercase(), i);
            }
        }
        let mut by_site_name: HashMap<String, Option<usize>> = HashMap::new();
        for (i, e) in entries.iter().enumerate() {
            let n = e.name.trim().to_lowercase();
            if e.kind != "site" || e.class.is_none() || n.chars().count() < 4 {
                continue;
            }
            by_site_name.entry(n).and_modify(|v| *v = None).or_insert(Some(i));
        }
        Catalog { entries, by_bundle, by_domain, by_site_name }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn lookup_domain(&self, domain: &str) -> Option<&Entry> {
        let mut d = domain.to_lowercase();
        if let Some((host, _)) = d.split_once(':') {
            d = host.to_string();
        }
        let mut d = d.trim_start_matches("www.").to_string();
        loop {
            if let Some(&i) = self.by_domain.get(&d) {
                return Some(&self.entries[i]);
            }
            match d.split_once('.') {
                Some((_, rest)) if !rest.is_empty() => d = rest.to_string(),
                _ => return None,
            }
        }
    }

    /// The entry a window is a call on, if it is one: a calling app or site whose window is a call
    /// (or every window, for FaceTime and Meet).
    pub fn call(&self, w: &Window) -> Option<&Entry> {
        self.lookup(w).filter(|e| e.calls.is_some() && (e.call_app || w.title.as_deref().is_some_and(title_is_call)))
    }

    /// Whether a window counts as People: a call in a calling app or site, or time in a messaging app.
    ///
    /// A call-like title counts on its own only where nothing else says what the window is: no
    /// site, and an unknown app or a browser (a call popup). On any known site or app it takes
    /// that place's own say, so a YouTube video titled "...Being Called..." or "How to run a
    /// meeting" is that video, never a call.
    pub fn people(&self, w: &Window) -> bool {
        // A chat is People once it has a title (who it is with); a chat app with no title says nothing.
        let titled = w.title.as_deref().is_some_and(|t| !t.trim().is_empty());
        let entry = self.lookup(w);
        entry.is_some_and(|e| e.people && titled) || self.on_call(w)
    }

    /// Whether a window is a personal chat with a chat open: a messaging app or site (WhatsApp,
    /// Messenger, Discord) with a title, or the chat part of a site in the browser (Instagram
    /// Direct, Messenger on facebook.com). The matcher stores these as Play; the day counts them
    /// as People on top, whatever category you gave them.
    pub fn chat(&self, w: &Window) -> bool {
        let title = w.title.as_deref().map(str::trim).unwrap_or("");
        !title.is_empty()
            && (w.domain.as_deref().is_some_and(|d| crate::matcher_v3::web_chat(d, None, title).is_some()) || self.lookup(w).is_some_and(|e| e.class == Some(Class::Messaging)))
    }

    /// Whether a window is a call: a call in a calling app or site (`call`), or a call-like title
    /// where nothing else says what the window is (the popup case `people` describes). A chat is
    /// People but not a call.
    pub fn on_call(&self, w: &Window) -> bool {
        if self.call(w).is_some() {
            return true;
        }
        let nothing_else = w.domain.as_deref().is_none_or(|d| d.trim().is_empty()) && self.lookup(w).is_none_or(|e| e.class.is_none() || e.class == Some(Class::Open));
        nothing_else && w.title.as_deref().is_some_and(title_is_call)
    }

    /// The site a browser window's title names when the browser gave no address: the whole title,
    /// or its last part after " - ", " | ", " — ", " – " or " · " (browsers end titles with the site's
    /// name: "Home - Netflix", "(3) YouTube"). Only a whole, exact site name counts, never a word
    /// inside a sentence, so a page titled "Netflix earnings call" names nothing.
    pub fn site_in_title(&self, title: &str) -> Option<&Entry> {
        let t = title.trim();
        // A leading count of unread items: "(3) YouTube".
        let t = match t.strip_prefix('(').and_then(|r| r.split_once(") ")) {
            Some((n, rest)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit() || c == '+') => rest,
            _ => t,
        };
        let mut tail = t;
        for sep in [" - ", " | ", " — ", " – ", " · "] {
            if let Some((_, last)) = tail.rsplit_once(sep) {
                tail = last;
            }
        }
        let find = |s: &str| self.by_site_name.get(&s.trim().to_lowercase()).copied().flatten();
        find(t).or_else(|| find(tail)).map(|i| &self.entries[i])
    }

    /// A site beats the browser it is shown in; then the app.
    pub fn lookup(&self, w: &Window) -> Option<&Entry> {
        w.domain.as_deref().and_then(|d| self.lookup_domain(d)).or_else(|| self.lookup_bundle(&w.bundle_id))
    }

    /// The app with exactly this bundle id, never a parent (for callers that walk up themselves).
    pub fn lookup_exact_bundle(&self, bundle_id: &str) -> Option<&Entry> {
        self.by_bundle.get(bundle_id).map(|&i| &self.entries[i])
    }

    /// The app by its bundle id, or else by the app it is a helper of: a window that belongs to
    /// `com.stablyai.orca.computer-use` or `com.tinyspeck.slackmacgap.helper` is that app's.
    pub fn lookup_bundle(&self, bundle_id: &str) -> Option<&Entry> {
        bundle_and_parents(bundle_id).find_map(|b| self.by_bundle.get(b)).map(|&i| &self.entries[i])
    }
}

/// A bundle id, then the apps it may be a helper of, nearest first: `com.acme.app.helper.GPU`,
/// `com.acme.app.helper`, `com.acme.app`. Helpers (Electron's renderer and GPU processes, a menu
/// bar part, a "computer use" window) carry their app's id plus one or two parts. Never shorter
/// than three parts, so `com.acme` or `com.apple` never stands for every app of a maker. A web
/// app a browser installed (`com.google.Chrome.app.<id>`, `com.apple.Safari.WebApp.<id>`) is an
/// app of its own, never its browser.
pub fn bundle_and_parents(bundle_id: &str) -> impl Iterator<Item = &str> {
    let web_app = bundle_id.split('.').any(|p| p.eq_ignore_ascii_case("app") || p.eq_ignore_ascii_case("webapp"));
    let parts = bundle_id.split('.').count();
    let mut cut = bundle_id;
    (0..=2usize).map_while(move |n| {
        if n > 0 {
            if web_app || parts < n + 3 {
                return None;
            }
            cut = &cut[..cut.rfind('.')?];
        }
        Some(cut)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_beat_browsers_and_subdomains_fall_back() {
        let c = Catalog::parse(
            r#"{"id":"app:chrome","kind":"app","match":{"bundle_ids":["com.google.Chrome"]},"name":"Chrome","default":"work","ambiguous":true}
{"id":"site:youtube","kind":"site","match":{"domains":["youtube.com"]},"name":"YouTube","default":"play","ambiguous":true}
{"id":"site:gmail","kind":"site","match":{"domains":["mail.google.com"]},"name":"Gmail","default":"work"}"#,
        );
        let w = Window { bundle_id: "com.google.Chrome".into(), domain: Some("m.youtube.com".into()), ..Default::default() };
        assert_eq!(c.lookup(&w).unwrap().name, "YouTube");
        let g = Window { bundle_id: "com.google.Chrome".into(), domain: Some("mail.google.com".into()), ..Default::default() };
        assert_eq!(c.lookup(&g).unwrap().name, "Gmail");
        let x = Window { bundle_id: "com.google.Chrome".into(), domain: Some("example.org".into()), ..Default::default() };
        assert_eq!(c.lookup(&x).unwrap().name, "Chrome");
    }

    #[test]
    fn calls_are_found_by_title_or_app() {
        let c = Catalog::shipped();
        let call = |bundle: &str, domain: Option<&str>, title: &str| {
            let w = Window { bundle_id: bundle.into(), domain: domain.map(Into::into), title: Some(title.into()), ..Default::default() };
            c.call(&w).and_then(|e| e.calls.clone())
        };
        assert_eq!(call("com.google.Chrome", Some("messenger.com"), "Messenger call").as_deref(), Some("personal"));
        assert_eq!(call("com.google.Chrome", Some("messenger.com"), "Rasslen Ansi | Messenger"), None);
        assert_eq!(call("com.apple.FaceTime", None, "FaceTime").as_deref(), Some("personal"));
        assert_eq!(call("com.google.Chrome", Some("meet.google.com"), "Meet - abc-defg-hij").as_deref(), Some("work"));
        assert_eq!(call("com.tinyspeck.slackmacgap", None, "Huddle: #design - Altavia - Slack").as_deref(), Some("work"));
        assert_eq!(call("com.tinyspeck.slackmacgap", None, "#design - Altavia - Slack"), None);
        // WhatsApp on the Mac starts its titles with a left-to-right mark.
        assert_eq!(call("net.whatsapp.WhatsApp", None, "\u{200e}Lina Haddad - WhatsApp video call").as_deref(), Some("personal"));
        assert_eq!(call("net.whatsapp.WhatsApp", None, "\u{200e}WhatsApp"), None);
    }

    #[test]
    fn every_calling_app_says_what_its_calls_are() {
        let c = Catalog::shipped();
        let kind = |bundle: &str, domain: Option<&str>| c.lookup(&Window { bundle_id: bundle.into(), domain: domain.map(Into::into), ..Default::default() }).and_then(|e| e.calls.clone());
        for b in ["us.zoom.xos", "com.microsoft.teams2", "com.tinyspeck.slackmacgap", "Cisco-Systems.Spark"] {
            assert_eq!(kind(b, None).as_deref(), Some("work"), "{b}");
        }
        assert_eq!(kind("com.google.Chrome", Some("meet.google.com")).as_deref(), Some("work"));
        for b in ["net.whatsapp.WhatsApp", "com.apple.FaceTime", "com.apple.avconferenced", "com.facebook.archon", "com.hnc.Discord", "ru.keepcoder.Telegram", "org.whispersystems.signal-desktop", "com.skype.skype"] {
            assert_eq!(kind(b, None).as_deref(), Some("personal"), "{b}");
        }
    }

    #[test]
    fn a_call_word_in_a_video_or_article_title_is_not_people() {
        let c = Catalog::shipped();
        let people = |bundle: &str, domain: Option<&str>, title: &str| {
            let w = Window { bundle_id: bundle.into(), domain: domain.map(Into::into), title: Some(title.into()), ..Default::default() };
            c.people(&w)
        };
        // The YouTube video that landed in People.
        assert!(!people("com.google.Chrome", Some("www.youtube.com"), "This 6 GB AI Is Being Called Opus-Level. We Checked - YouTube"));
        assert!(!people("com.google.Chrome", Some("www.youtube.com"), "How to run a meeting people love - YouTube"));
        assert!(!people("com.google.Chrome", Some("example.org"), "Why every call matters"));
        assert!(!people("com.microsoft.VSCode", None, "call_graph.rs - myday"));
        assert!(!people("com.google.Chrome", None, "Rappel: facture"));
        // Real calls and chats still are.
        assert!(people("com.google.Chrome", Some("messenger.com"), "Messenger call"));
        assert!(people("com.google.Chrome", Some("web.whatsapp.com"), "WhatsApp"));
        assert!(people("com.tinyspeck.slackmacgap", None, "Huddle: #design - Altavia - Slack"));
        assert!(people("com.google.Chrome", None, "Messenger call"));
        assert!(people("com.example.unknown", None, "Video call with Lina"));
    }

    #[test]
    fn a_chat_is_people_but_not_a_call() {
        let c = Catalog::shipped();
        let w = |bundle: &str, domain: Option<&str>, title: &str| Window { bundle_id: bundle.into(), domain: domain.map(Into::into), title: Some(title.into()), ..Default::default() };
        let chat = w("com.google.Chrome", Some("web.whatsapp.com"), "WhatsApp");
        assert!(c.people(&chat) && !c.on_call(&chat));
        assert!(c.on_call(&w("com.google.Chrome", Some("meet.google.com"), "Meet - abc-defg-hij")));
        assert!(c.on_call(&w("com.google.Chrome", None, "Messenger call")));
        assert!(c.on_call(&w("com.example.unknown", None, "Video call with Lina")));
        assert!(!c.on_call(&w("com.google.Chrome", Some("www.youtube.com"), "How to run a meeting people love - YouTube")));
    }

    #[test]
    fn a_personal_chat_is_a_chat_app_or_the_chat_part_of_a_site() {
        let c = Catalog::shipped();
        let chat = |bundle: &str, domain: Option<&str>, title: &str| c.chat(&Window { bundle_id: bundle.into(), domain: domain.map(Into::into), title: Some(title.into()), ..Default::default() });
        assert!(chat("net.whatsapp.WhatsApp", None, "Lina Haddad"));
        assert!(chat("com.hnc.Discord", None, "#general | Discord"));
        assert!(chat("com.google.Chrome", Some("instagram.com"), "Inbox \u{2022} Direct"));
        assert!(chat("com.google.Chrome", Some("web.whatsapp.com"), "WhatsApp"));
        // No chat open, the rest of a site, and work chat are not.
        assert!(!chat("net.whatsapp.WhatsApp", None, " "));
        assert!(!chat("com.google.Chrome", Some("instagram.com"), "Reels"));
        assert!(!chat("com.tinyspeck.slackmacgap", None, "#design - Altavia - Slack"));
    }

    #[test]
    fn an_iphone_chat_app_is_play_like_its_mac_windows_and_the_rest_keep_their_default() {
        let c = Catalog::shipped();
        let app = |bundle: &str| c.lookup(&Window { bundle_id: bundle.into(), ..Default::default() }).map(|e| (e.app_category().to_string(), e.is_chat_app()));
        // The class decides, not the app: every personal chat app the iPhone reports.
        for bundle in ["net.whatsapp.WhatsApp", "net.whatsapp.WhatsAppSMB", "com.facebook.Messenger", "ph.telegra.Telegraph", "com.apple.MobileSMS", "org.whispersystems.signal", "com.hammerandchisel.discord", "jp.naver.line", "com.tencent.xin", "com.viber"] {
            assert_eq!(app(bundle), Some(("play".into(), true)), "{bundle}");
        }
        // Work chat, the Phone app and a browser are what they were.
        assert_eq!(app("com.tinyspeck.chatlyio"), Some(("work".into(), false)));
        assert_eq!(app("com.apple.mobilephone"), Some(("other".into(), false)));
        assert_eq!(app("com.google.chrome.ios"), Some(("other".into(), false)));
        // No personal chat app is left with a category its class does not stand for.
        for e in c.entries().iter().filter(|e| e.is_chat_app()) {
            assert_eq!(e.app_category(), "play", "{}", e.id);
        }
    }

    #[test]
    fn call_titles_are_whole_words() {
        for t in ["Messenger call", "Calling Lina", "Zoom Meeting", "Huddle: #design", "Appel vidéo", "FaceTime"] {
            assert!(title_is_call(t), "{t}");
        }
        for t in ["Being Called Opus-Level", "callback.rs", "Rappel", "Recall", "Meetings app", "Called it"] {
            assert!(!title_is_call(t), "{t}");
        }
    }

    #[test]
    fn the_shipped_catalog_parses() {
        let c = Catalog::shipped();
        assert!(c.len() > 100, "catalog has {} entries", c.len());
    }
    #[test]
    fn common_work_tools_are_work_and_mixed_ones_are_not_forced() {
        let c = Catalog::shipped();
        let get = |bundle: &str, domain: Option<&str>| {
            let w = Window { bundle_id: bundle.into(), domain: domain.map(Into::into), ..Default::default() };
            c.lookup(&w).map(|e| (e.default.clone(), e.ambiguous))
        };
        let work = Some(("work".to_string(), false));
        for b in ["org.eclipse.platform.ide", "com.usebruno.app", "org.jkiss.dbeaver.core.product", "com.adobe.AfterEffects", "com.mattermost.desktop", "com.figma.Desktop"] {
            assert_eq!(get(b, None), work, "{b}");
        }
        for d in ["app.hubspot.com", "acme.lightning.force.com", "dev.azure.com", "vuejs.org", "word.cloud.microsoft", "penpot.app", "linear.app"] {
            assert_eq!(get("com.google.Chrome", Some(d)), work, "{d}");
        }
        // A browser, a video site and personal mail stay open.
        assert!(get("com.google.Chrome", None).unwrap().1);
        assert_eq!(get("com.google.Chrome", Some("www.youtube.com")).unwrap().0, "play");
        assert!(get("com.google.Chrome", Some("hey.com")).unwrap().1);
        let firm_work = c.entries().iter().filter(|e| e.default == "work" && !e.ambiguous).count();
        assert!(firm_work >= 800, "only {firm_work} work entries");
    }
}
