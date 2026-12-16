//! Calls heard from the microphone, whichever app is in front.
//!
//! The window in front says nothing once you move to another app during a call (a demo shared from
//! Google Keep, notes while talking). The microphone does: while a calling app (Zoom, Slack,
//! WhatsApp, FaceTime, a browser on Meet) records from it, you are on a call. Each call becomes a
//! `mic.in_use` event, which the day counts as People, and while one is live the sampler does not
//! treat a quiet keyboard as time away.
//!
//! Pure like `session`: the sampler feeds it which processes use the mic and when, and it answers
//! with the spans to store. The macOS side is `macos::mic_users`.

use std::collections::HashMap;

use myday_core::catalog::Catalog;
use myday_core::model::Event;

/// Silence on the mic up to this long (mute, a reconnect, a switch of headset) keeps the call going.
pub const GAP_MS: i64 = 60_000;
/// A call shorter than this is not stored (a voice note, a test of the mic).
pub const MIN_MS: i64 = 60_000;
/// How often a call still going is written again with its new end.
pub const REFRESH_MS: i64 = 30_000;

/// The app a process recording from the mic belongs to, when that counts as a call: a calling app
/// in the catalog, or a browser (Meet, Zoom, Whereby in a tab). Helper processes count as their
/// app: `com.google.Chrome.helper` is Chrome, found by trying shorter dot-prefixes until the
/// catalog knows one. Gives (app bundle id, app name).
pub fn call_app(bundle: &str, catalog: &Catalog, is_browser: &dyn Fn(&str) -> bool) -> Option<(String, String)> {
    let mut b = bundle.trim();
    // At least two parts ("us.zoom"), so "com" alone never matches anything.
    while b.contains('.') {
        // Exact ids only: this loop walks up to the parent itself, so a browser's helper reaches
        // the browser (and `is_browser` sees the browser's id, not the helper's).
        let entry = catalog.lookup_exact_bundle(b);
        if let Some(e) = entry {
            return (e.calls.is_some() || is_browser(b)).then(|| (b.to_string(), e.name.clone()));
        }
        if is_browser(b) {
            return Some((b.to_string(), b.rsplit('.').next().unwrap_or(b).to_string()));
        }
        b = match b.rsplit_once('.') {
            Some((head, _)) => head,
            None => break,
        };
    }
    None
}

/// The calling apps among the processes on the mic, once each, without the ones `skip` names
/// (MyDay itself, apps the person excluded).
pub fn calls_now(users: &[(i32, String)], catalog: &Catalog, is_browser: &dyn Fn(&str) -> bool, skip: &dyn Fn(&str) -> bool) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (_, bundle) in users {
        if bundle.is_empty() || skip(bundle) {
            continue;
        }
        if let Some((app, name)) = call_app(bundle, catalog, is_browser) {
            if !skip(&app) && !out.iter().any(|(a, _)| *a == app) {
                out.push((app, name));
            }
        }
    }
    out
}

/// A call to store (again, with a later end: the id stays the same while it grows).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallSpan {
    pub app: String,
    pub name: String,
    pub start: i64,
    pub end: i64,
}

impl CallSpan {
    pub fn id(&self) -> String {
        format!("mac:mic:{}:{}", self.app, self.start)
    }

    pub fn event(&self, device_id: &str, utc_offset_min: i32) -> Event {
        Event {
            id: self.id(),
            device_id: device_id.to_string(),
            kind: "mic.in_use".into(),
            start: self.start,
            end: self.end,
            utc_offset_min,
            zone: String::new(),
            value: None,
            label: Some(format!("{} call", self.name)),
            source: Some(self.name.clone()),
            estimated: false,
        }
    }
}

#[derive(Debug, Clone)]
struct Open {
    name: String,
    start: i64,
    /// When the mic was last heard in use by this app.
    last: i64,
    /// When this call was last handed out to be written; `None` before the first time.
    written: Option<i64>,
}

/// One open call per app, fed every sample.
#[derive(Debug, Default)]
pub struct CallTracker {
    open: HashMap<String, Open>,
}

impl CallTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes the calling apps on the mic at `now` and returns what to write: calls that ended
    /// (after a silence longer than `GAP_MS`) and, every `REFRESH_MS`, the ones still going.
    /// Nothing under `MIN_MS` is ever returned.
    pub fn observe(&mut self, now: i64, calls: &[(String, String)]) -> Vec<CallSpan> {
        let mut out = Vec::new();
        // Silent too long (or the clock went back, or the Mac slept): the call ended when last heard.
        let ended: Vec<String> = self.open.iter().filter(|(_, o)| now - o.last > GAP_MS || now < o.last).map(|(a, _)| a.clone()).collect();
        for app in ended {
            if let Some(o) = self.open.remove(&app) {
                if o.last - o.start >= MIN_MS {
                    out.push(CallSpan { app, name: o.name, start: o.start, end: o.last });
                }
            }
        }
        for (app, name) in calls {
            let o = self.open.entry(app.clone()).or_insert_with(|| Open { name: name.clone(), start: now, last: now, written: None });
            o.last = now;
        }
        for (app, o) in self.open.iter_mut() {
            if o.last - o.start >= MIN_MS && o.written.is_none_or(|w| now - w >= REFRESH_MS) {
                o.written = Some(now);
                out.push(CallSpan { app: app.clone(), name: o.name.clone(), start: o.start, end: o.last });
            }
        }
        out.sort_by(|a, b| (a.app.as_str(), a.start).cmp(&(b.app.as_str(), b.start)));
        out
    }

    /// True while a call is going: some calling app was on the mic within the last `GAP_MS`.
    pub fn live(&self) -> bool {
        !self.open.is_empty()
    }

    /// Ends every call (capture stopping): the ones long enough to keep, with their last end.
    pub fn stop(&mut self) -> Vec<CallSpan> {
        let mut out: Vec<CallSpan> = self
            .open
            .drain()
            .map(|(app, o)| CallSpan { app, name: o.name, start: o.start, end: o.last })
            .filter(|s| s.end - s.start >= MIN_MS)
            .collect();
        out.sort_by(|a, b| a.app.cmp(&b.app));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 1_000;

    fn browser(b: &str) -> bool {
        matches!(b, "com.google.Chrome" | "com.apple.Safari")
    }

    fn calls(users: &[&str]) -> Vec<(String, String)> {
        let catalog = Catalog::shipped();
        let users: Vec<(i32, String)> = users.iter().enumerate().map(|(i, b)| (i as i32 + 100, b.to_string())).collect();
        calls_now(&users, &catalog, &browser, &|b| b == "com.pedanticdesign.myday" || b == "com.excluded.app")
    }

    #[test]
    fn helpers_count_as_their_app_and_other_mic_users_do_not() {
        let c = Catalog::shipped();
        assert_eq!(call_app("com.google.Chrome.helper", &c, &browser).map(|a| a.0).as_deref(), Some("com.google.Chrome"));
        assert_eq!(call_app("com.google.Chrome.helper.renderer", &c, &browser).map(|a| a.0).as_deref(), Some("com.google.Chrome"));
        assert_eq!(call_app("us.zoom.xos", &c, &browser).map(|a| a.1).as_deref(), Some("Zoom"));
        assert_eq!(call_app("net.whatsapp.WhatsApp", &c, &browser).map(|a| a.1).as_deref(), Some("WhatsApp"));
        assert_eq!(call_app("com.tinyspeck.slackmacgap.helper", &c, &browser).map(|a| a.0).as_deref(), Some("com.tinyspeck.slackmacgap"));
        assert!(call_app("com.apple.FaceTime", &c, &browser).is_some());
        // Recording without a call: Voice Memos, dictation, a music app, an unknown tool.
        for b in ["com.apple.VoiceMemos", "com.apple.SpeechRecognitionCore.speechrecognitiond", "com.spotify.client", "com.example.recorder", "com", ""] {
            assert_eq!(call_app(b, &c, &browser), None, "{b}");
        }
    }

    #[test]
    fn myday_excluded_apps_and_duplicates_are_left_out() {
        let got = calls(&["com.pedanticdesign.myday", "com.excluded.app", "com.google.Chrome.helper", "com.google.Chrome.helper.renderer", "com.apple.VoiceMemos", "us.zoom.xos"]);
        let apps: Vec<&str> = got.iter().map(|(a, _)| a.as_str()).collect();
        assert_eq!(apps, ["com.google.Chrome", "us.zoom.xos"]);
    }

    #[test]
    fn a_call_under_a_minute_is_never_written() {
        let mut t = CallTracker::new();
        let wa = calls(&["net.whatsapp.WhatsApp"]);
        for i in 0..25 {
            assert!(t.observe(i * 2 * S, &wa).is_empty());
        }
        assert!(t.live());
        // 48 s on the mic, then silence past the gap: dropped.
        assert!(t.observe(48 * S + GAP_MS + S, &[]).is_empty());
        assert!(!t.live());
        assert!(t.stop().is_empty());
    }

    #[test]
    fn a_call_grows_under_one_id_and_survives_a_mute() {
        let mut t = CallTracker::new();
        let wa = calls(&["net.whatsapp.WhatsApp"]);
        let mut written: Vec<CallSpan> = Vec::new();
        let mut now = 0;
        // Ten minutes on the mic, then 50 s muted, then five more minutes.
        while now <= 600 * S {
            written.extend(t.observe(now, &wa));
            now += 2 * S;
        }
        while now < 650 * S {
            written.extend(t.observe(now, &[]));
            assert!(t.live(), "a short mute is still the call");
            now += 2 * S;
        }
        while now <= 950 * S {
            written.extend(t.observe(now, &wa));
            now += 2 * S;
        }
        // First written once a minute long, then about every 30 s, always the same id.
        assert_eq!(written.first().map(|s| (s.start, s.end)), Some((0, 60 * S)));
        assert!(written.iter().all(|s| s.id() == "mac:mic:net.whatsapp.WhatsApp:0"));
        assert!(written.len() >= 25 && written.len() <= 32, "{} writes", written.len());
        // Hung up: the silence ends it at the last moment it was heard.
        let mut last = Vec::new();
        while t.live() {
            now += 2 * S;
            last = t.observe(now, &[]);
        }
        assert!(now > 950 * S + GAP_MS && now < 950 * S + GAP_MS + 3 * S, "ended {now}");
        assert_eq!(last, vec![CallSpan { app: "net.whatsapp.WhatsApp".into(), name: "WhatsApp".into(), start: 0, end: 950 * S }]);
        // A new call later is a new event.
        t.observe(now + 10 * S, &wa);
        let next = t.observe(now + 10 * S + MIN_MS, &wa);
        assert_eq!(next[0].id(), format!("mac:mic:net.whatsapp.WhatsApp:{}", now + 10 * S));
    }

    #[test]
    fn two_apps_on_the_mic_are_two_calls_and_stop_keeps_the_long_one() {
        let mut t = CallTracker::new();
        let both = calls(&["us.zoom.xos", "com.google.Chrome.helper"]);
        let zoom = calls(&["us.zoom.xos"]);
        t.observe(0, &zoom);
        t.observe(50 * S, &zoom);
        t.observe(100 * S, &both);
        t.observe(120 * S, &both);
        let out = t.stop();
        assert_eq!(out.len(), 1, "Chrome's 20 s is too short");
        assert_eq!((out[0].app.as_str(), out[0].start, out[0].end), ("us.zoom.xos", 0, 120 * S));
        let e = out[0].event("mac-abc", 60);
        assert_eq!((e.kind.as_str(), e.label.as_deref(), e.source.as_deref(), e.device_id.as_str()), ("mic.in_use", Some("Zoom call"), Some("Zoom"), "mac-abc"));
    }

    #[test]
    fn a_clock_going_back_ends_the_call() {
        let mut t = CallTracker::new();
        let wa = calls(&["net.whatsapp.WhatsApp"]);
        t.observe(1_000 * S, &wa);
        t.observe(1_050 * S, &wa);
        t.observe(1_100 * S, &wa);
        let out = t.observe(500 * S, &[]);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].start, out[0].end), (1_000 * S, 1_100 * S));
    }

    #[test]
    fn a_sleep_between_two_calls_keeps_them_apart() {
        let mut t = CallTracker::new();
        let wa = calls(&["net.whatsapp.WhatsApp"]);
        t.observe(0, &wa);
        t.observe(30 * S, &wa);
        t.observe(90 * S, &wa);
        // The Mac slept an hour; the app is on the mic again when it wakes.
        let out = t.observe(3_690 * S, &wa);
        assert_eq!(out.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>(), vec![(0, 90 * S)]);
        assert!(t.live());
        let next = t.observe(3_750 * S, &wa);
        assert_eq!(next.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>(), vec![(3_690 * S, 3_750 * S)]);
    }

    /// What is on the mic on this Mac right now.
    /// `cargo test -p myday mic_users_live -- --ignored --nocapture`
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn mic_users_live() {
        let users = super::super::macos::mic_users();
        println!("mic_users() = {users:?}");
        if let Some(u) = &users {
            let c = Catalog::shipped();
            println!("as calls: {:?}", calls_now(u, &c, &super::super::private::is_browser, &|_| false));
        }
    }
}
