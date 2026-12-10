//! A session's title as what you were doing ("Building Myday", "Watching a movie", "Shopping on
//! Amazon"), never invented: built only from the session's apps, sites, window titles and project.

use crate::merge::{CardKind, Top};

const CODE: &[&str] = &[
    "com.todesktop.230313mzl4w4u92", "com.microsoft.VSCode", "com.apple.dt.Xcode", "com.apple.Terminal", "com.googlecode.iterm2", "com.mitchellh.ghostty", "dev.warp.Warp-Stable",
    "dev.zed.Zed", "com.exafunction.windsurf", "com.sublimetext.4", "com.jetbrains.intellij", "com.jetbrains.pycharm", "com.jetbrains.WebStorm", "com.github.GitHubClient",
];
/// The one list of AI assistants (desktop apps by bundle id, chat sites by domain). They are
/// helpers: the block's category, project and title follow the activity with the most time, and
/// an assistant names the block only when it is dominant or alone (see `merge::build_card`).
pub const AI: &[(&str, &str)] = &[
    ("com.anthropic.claudefordesktop", "Claude"), ("claude.ai", "Claude"),
    ("com.openai.chat", "ChatGPT"), ("com.openai.codex", "ChatGPT"), ("chatgpt.com", "ChatGPT"),
    ("gemini.google.com", "Gemini"), ("grok.com", "Grok"), ("perplexity.ai", "Perplexity"),
    ("copilot.microsoft.com", "Copilot"), ("chat.mistral.ai", "Le Chat"), ("chat.deepseek.com", "DeepSeek"),
];

/// The assistant's name when a window's app or site is an AI assistant.
pub fn ai_assistant(bundle_id: &str, domain: Option<&str>) -> Option<&'static str> {
    let d = domain.unwrap_or("").to_lowercase();
    AI.iter().find(|(k, _)| bundle_id == *k || (!d.is_empty() && domain_is(&d, k))).map(|x| x.1)
}

const VIDEO_APPS: &[&str] = &["org.videolan.vlc", "com.colliderli.iina", "tv.plex.desktop", "com.plexapp.plexmediaserver", "com.firecore.infuse", "com.apple.TV", "com.apple.QuickTimePlayerX"];
const VIDEO_SITES: &[(&str, &str)] = &[("youtube.com", "YouTube"), ("netflix.com", "Netflix"), ("twitch.tv", "Twitch"), ("primevideo.com", "Prime Video"), ("disneyplus.com", "Disney+"), ("max.com", "Max")];
const SHOP: &[(&str, &str)] = &[("amazon.", "Amazon"), ("temu.com", "Temu"), ("aliexpress.", "AliExpress"), ("ebay.", "eBay"), ("etsy.com", "Etsy"), ("zalando.", "Zalando"), ("ikea.com", "IKEA"), ("apple.com/shop", "Apple")];
const MESSAGES: &[&str] = &["com.tinyspeck.slackmacgap", "com.apple.mail", "com.apple.MobileSMS", "net.whatsapp.WhatsApp", "desktop.WhatsApp", "ru.keepcoder.Telegram", "com.hnc.Discord", "com.microsoft.Outlook"];
const MESSAGE_SITES: &[&str] = &["mail.google.com", "slack.com", "web.whatsapp.com", "outlook.live.com", "outlook.office.com"];
const MEETINGS: &[&str] = &["us.zoom.xos", "com.microsoft.teams2", "com.apple.FaceTime"];
const MEETING_SITES: &[&str] = &["meet.google.com", "zoom.us", "teams.microsoft.com"];
const WRITING: &[&str] = &["notion.id", "com.apple.iWork.Pages", "com.microsoft.Word", "md.obsidian", "com.apple.Notes", "com.ulyssesapp.mac", "com.iawriter.mac"];
const WRITING_SITES: &[&str] = &["docs.google.com", "notion.so"];
const DESIGN: &[&str] = &["com.figma.Desktop", "com.bohemiancoding.sketch3", "com.adobe.Photoshop"];
const TORRENT: &[&str] = &["org.m0k.transmission", "org.qbittorrent.qBittorrent", "com.bitTorrent.utweb"];

/// File names of videos: a movie in Finder or a torrent client is play.
pub fn looks_like_video(title: &str) -> bool {
    let t = title.to_lowercase();
    [".mp4", ".mkv", ".avi", ".mov", ".m4v", "1080p", "2160p", "720p", "bluray", "webrip", "web-dl", "x264", "x265", "hevc", "yts."].iter().any(|k| t.contains(k))
}

fn domain_is(d: &str, site: &str) -> bool {
    d == site || d.ends_with(&format!(".{site}")) || (site.ends_with('.') && (d.starts_with(site) || d.contains(&format!(".{site}"))))
}

/// The part of a title worth quoting: before " - ", " | ", " · " and app suffixes, short.
fn topic(title: &str) -> String {
    let mut t = title.trim();
    for p in ["Thread: ", "Code: ", "Project: "] {
        if let Some(rest) = t.strip_prefix(p) {
            t = rest;
        }
    }
    let cut = [" | ", " \u{2014} ", " - ", " · "].iter().filter_map(|s| t.find(s)).min().unwrap_or(t.len());
    let t = t[..cut].trim();
    let words: Vec<&str> = t.split_whitespace().collect();
    let mut s = words.iter().take(6).copied().collect::<Vec<_>>().join(" ");
    if words.len() > 6 {
        s.push('…');
    }
    s
}

/// The title of a title-bearing top window, from `label` ("App · title").
fn title_of(t: &Top) -> Option<&str> {
    t.label.split_once(" · ").map(|x| x.1).filter(|s| !s.trim().is_empty())
}

/// What the session was, from its longest windows.
pub fn title(kind: CardKind, category: &str, project: Option<&str>, top: &[Top]) -> String {
    if kind == CardKind::Off {
        return "Off".into();
    }
    let total: i64 = top.iter().map(|t| t.ms).sum::<i64>().max(1);
    let share = |f: &dyn Fn(&Top) -> bool| top.iter().filter(|t| f(t)).map(|t| t.ms).sum::<i64>() as f64 / total as f64;
    let dom = |t: &Top| t.domain.clone().unwrap_or_default().to_lowercase();
    let first = |f: &dyn Fn(&Top) -> bool| top.iter().filter(|t| f(t)).max_by_key(|t| t.ms);
    let with_project = |verb: &str| match project {
        Some(p) => format!("{verb} {p}"),
        None => verb.to_string(),
    };

    if top.is_empty() {
        return if kind == CardKind::Break { "Away".into() } else { "Untitled".into() };
    }
    let is_video = |t: &Top| VIDEO_APPS.contains(&t.bundle_id.as_str()) || VIDEO_SITES.iter().any(|(s, _)| domain_is(&dom(t), s)) || title_of(t).is_some_and(looks_like_video);
    if share(&is_video) >= 0.4 {
        let t = first(&is_video).unwrap();
        if let Some((_, name)) = VIDEO_SITES.iter().find(|(s, _)| domain_is(&dom(t), s)) {
            return match title_of(t).map(topic).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(name)) {
                Some(x) => format!("Watching {x}"),
                None => format!("Watching {name}"),
            };
        }
        return "Watching a movie".into();
    }
    let ai = |t: &Top| ai_assistant(&t.bundle_id, t.domain.as_deref()).is_some();
    let code = |t: &Top| CODE.contains(&t.bundle_id.as_str()) || matches!(dom(t).as_str(), "github.com" | "gitlab.com") || dom(t).starts_with("localhost");
    if share(&|t: &Top| code(t) || ai(t)) >= 0.5 && share(&code) >= 0.25 {
        return with_project("Building");
    }
    if share(&ai) >= 0.4 {
        let t = first(&ai).unwrap();
        let name = ai_assistant(&t.bundle_id, t.domain.as_deref()).unwrap_or("AI");
        return match (project, title_of(t).map(topic).filter(|s| !s.is_empty() && *s != name && s != "Project chat")) {
            (_, Some(x)) => format!("{name}: {x}"),
            (Some(p), None) => format!("Working with {name} on {p}"),
            (None, None) => format!("Working with {name}"),
        };
    }
    if share(&code) >= 0.4 {
        return with_project("Building");
    }
    let meeting = |t: &Top| MEETINGS.contains(&t.bundle_id.as_str()) || MEETING_SITES.iter().any(|s| domain_is(&dom(t), s)) || ((dom(t).is_empty() || MESSAGE_SITES.iter().any(|s| domain_is(&dom(t), s)) || domain_is(&dom(t), "messenger.com")) && title_of(t).is_some_and(crate::catalog::title_is_call));
    if share(&meeting) >= 0.4 {
        return if category == "work" { "In a meeting".into() } else { "On a call".into() };
    }
    let shop = |t: &Top| SHOP.iter().any(|(s, _)| domain_is(&dom(t), s));
    if share(&shop) >= 0.4 {
        let t = first(&shop).unwrap();
        let name = SHOP.iter().find(|(s, _)| domain_is(&dom(t), s)).map(|x| x.1).unwrap_or("the web");
        return format!("Shopping on {name}");
    }
    let messages = |t: &Top| MESSAGES.contains(&t.bundle_id.as_str()) || MESSAGE_SITES.iter().any(|s| domain_is(&dom(t), s));
    if share(&messages) >= 0.4 {
        return "Messages and email".into();
    }
    let writing = |t: &Top| WRITING.contains(&t.bundle_id.as_str()) || WRITING_SITES.iter().any(|s| domain_is(&dom(t), s));
    if share(&writing) >= 0.4 {
        let t = first(&writing).unwrap();
        return match title_of(t).map(topic).filter(|s| !s.is_empty()) {
            Some(x) => format!("Writing {x}"),
            None => with_project("Writing"),
        };
    }
    let design = |t: &Top| DESIGN.contains(&t.bundle_id.as_str()) || domain_is(&dom(t), "figma.com");
    if share(&design) >= 0.4 {
        return with_project("Designing");
    }
    let torrent = |t: &Top| TORRENT.contains(&t.bundle_id.as_str());
    if share(&torrent) >= 0.4 {
        return "Downloading".into();
    }
    // Browsing: name the main site.
    let t = &top[0];
    if let Some(d) = t.domain.as_deref().filter(|d| !d.is_empty()) {
        let site = d.trim_start_matches("www.");
        return match (category, project) {
            ("work", Some(p)) => format!("{p} on {site}"),
            _ => format!("Browsing {site}"),
        };
    }
    match (category, project) {
        ("work", Some(p)) => format!("{p} in {}", t.app),
        _ => t.app.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top(app: &str, bundle: &str, domain: Option<&str>, title: &str, ms: i64) -> Top {
        Top { label: format!("{app} · {title}"), app: app.into(), bundle_id: bundle.into(), domain: domain.map(Into::into), category: "work".into(), project: None, ms }
    }

    #[test]
    fn titles_say_what_was_done() {
        let code = vec![top("Cursor", "com.todesktop.230313mzl4w4u92", None, "auth.rs", 50), top("Claude", "com.anthropic.claudefordesktop", None, "Thread: Spec", 30)];
        assert_eq!(title(CardKind::Session, "work", Some("Myday"), &code), "Building Myday");
        let chat = vec![top("ChatGPT", "com.openai.codex", None, "Home Server Purchase Research", 50)];
        assert_eq!(title(CardKind::Session, "work", Some("Personal"), &chat), "ChatGPT: Home Server Purchase Research");
        let movie = vec![top("Finder", "com.apple.finder", None, "The Odyssey (2026) [2160p] [4K] [BluRay]", 50), top("VLC", "org.videolan.vlc", None, "x", 30)];
        assert_eq!(title(CardKind::Break, "play", None, &movie), "Watching a movie");
        let shop = vec![top("Google Chrome", "com.google.Chrome", Some("amazon.fr"), "Piles", 50)];
        assert_eq!(title(CardKind::Brief, "other", None, &shop), "Shopping on Amazon");
        assert_eq!(title(CardKind::Break, "away", None, &[]), "Away");
        let yt = vec![top("Google Chrome", "com.google.Chrome", Some("www.youtube.com"), "Claude Code hooks, explained - YouTube", 50)];
        assert_eq!(title(CardKind::Session, "play", None, &yt), "Watching Claude Code hooks, explained");
        assert!(looks_like_video("Deception.2021.1080p.WEBRip.x264.mp4"));
        let call = vec![top("Google Chrome", "com.google.Chrome", Some("www.messenger.com"), "Messenger call", 50)];
        assert_eq!(title(CardKind::Session, "other", None, &call), "On a call");
    }
}
