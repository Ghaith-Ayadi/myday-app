//! A call seen before and after a quiet stretch went on through it.
//!
//! On a call nobody types. The Mac's idle rule (five minutes without input) cut calls into Away
//! pieces, and a call's own window is in front only now and then (notes in another app, a shared
//! screen), so most of a call was neither in its window nor at the keyboard: a one-hour meeting
//! read as five minutes of People and fifty of Away (Ayadi, 8 Dec). Live capture now hears the
//! microphone (`mic.in_use`) and stops going idle during a call, but days already recorded have
//! no such events, and the mic misses some calls (macOS before 14, a call taken on the phone
//! with its window open on the Mac).
//!
//! The windows still tell. The same call window seen again within [`CALL_LINK_GAP`] is one call,
//! from its first sighting to its last: that whole span counts as People, and an idle stretch
//! inside it goes to the window that was in front when the keyboard went quiet, exactly as live
//! capture does while the mic is in use.
//!
//! Pure: the app hands in the day's labeled windows and away rows and gets back what to show.
//! Nothing is rewritten in the database, so changing a rule here changes every day at once.

use std::collections::HashMap;

use crate::catalog::Catalog;
use crate::model::{clean_title, Away, Event, Labeled, Window, MINUTE};

/// Sightings of the same call window no further apart than this are one call. On a call you look
/// at other things for long stretches (the notes, a shared document) or only listen, and come
/// back to the call's window now and then. In three weeks of real days (33 calls, to 8 Dec) nine
/// calls had more than 20 minutes between two sightings and three more than 30, the longest
/// 44 min 43 s (`real_call_guards` prints them). Longer than this and it is more likely a second
/// call with the same person or in the same room than one call nobody looked at.
pub const CALL_LINK_GAP: i64 = 45 * MINUTE;

/// A call's window must have been in front at least this long in all, and
pub const CALL_MIN_FRONT: i64 = 30_000;
/// at least this long must lie between its first and last moment, so two seconds on Meet's
/// landing page or FaceTime's main window never become a call.
pub const CALL_MIN_SPAN: i64 = MINUTE;

/// How far a window's end may be from an idle stretch's start and still be "the window in front
/// when it began". Capture writes both from the same sample, so they normally match to the
/// millisecond; two idle rows in a row are a second apart.
const BRIDGE_SLACK: i64 = 3_000;

/// The id prefix of the People event made for a call span, followed by its first window's id.
pub const CALL_SPAN_ID: &str = "callspan:";

/// One call, from the first sighting of its window to the last.
#[derive(Debug, Clone, PartialEq)]
pub struct CallSpan {
    /// The first sighting's window.
    pub window_id: i64,
    pub device_id: String,
    pub start: i64,
    pub end: i64,
    /// Time the call's window was in front, all sightings together.
    pub front_ms: i64,
    pub sightings: usize,
    /// The first sighting's plain label and app name, so the span reads like its windows.
    pub label: String,
    pub source: String,
}

impl CallSpan {
    /// The span as a People event. Its label and source are the first window's, so the When list
    /// groups it with the window pieces instead of listing the call twice.
    pub fn event(&self) -> Event {
        Event {
            id: format!("{CALL_SPAN_ID}{}", self.window_id),
            device_id: self.device_id.clone(),
            kind: "call".into(),
            start: self.start,
            end: self.end,
            label: Some(self.label.clone()),
            source: Some(self.source.clone()),
            ..Default::default()
        }
    }
}

/// An idle stretch that turned out to be inside a call, and the window that got its time.
#[derive(Debug, Clone, PartialEq)]
pub struct Bridged {
    pub start: i64,
    pub end: i64,
    pub window_id: i64,
    /// Index into the spans handed to `bridge`.
    pub span: usize,
    /// What the window gained (less than the stretch when another window starts inside it).
    pub gained_ms: i64,
}

/// What `apply` found, for reports and tests.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Calls {
    pub spans: Vec<CallSpan>,
    pub bridged: Vec<Bridged>,
}

/// Same call: the same app or site showing the same title (Chrome's tab notes and unread counts
/// aside), in whichever browser.
fn identity(w: &Window, catalog: &Catalog) -> String {
    let place = catalog.lookup(w).map(|e| e.id.clone()).unwrap_or_else(|| w.bundle_id.clone());
    format!("{place}\u{1f}{}", w.title.as_deref().map(clean_title).unwrap_or_default().to_lowercase())
}

/// The day's calls, by start: call windows of the same call no further apart than
/// [`CALL_LINK_GAP`], kept only when long enough to be a call at all.
pub fn call_spans(windows: &[Labeled], catalog: &Catalog) -> Vec<CallSpan> {
    let mut seen: Vec<(String, &Window)> = windows.iter().map(|l| &l.window).filter(|w| w.end > w.start && catalog.on_call(w)).map(|w| (identity(w, catalog), w)).collect();
    seen.sort_by_key(|(_, w)| (w.start, w.end));
    let mut out: Vec<CallSpan> = Vec::new();
    // The open span per call, as an index into `out`.
    let mut open: HashMap<String, usize> = HashMap::new();
    for (who, w) in seen {
        match open.get(&who).copied() {
            Some(k) if w.start - out[k].end <= CALL_LINK_GAP => {
                let s = &mut out[k];
                // Sightings come in start order, so only the part past the covered end is new.
                s.front_ms += (w.end - w.start.max(s.end)).max(0);
                s.end = s.end.max(w.end);
                s.sightings += 1;
            }
            _ => {
                open.insert(who, out.len());
                out.push(CallSpan { window_id: w.id, device_id: w.device_id.clone(), start: w.start, end: w.end, front_ms: w.end - w.start, sightings: 1, label: w.plain_label(), source: w.app_name.clone() });
            }
        }
    }
    out.retain(|s| s.front_ms >= CALL_MIN_FRONT && s.end - s.start >= CALL_MIN_SPAN);
    out.sort_by_key(|s| s.start);
    out
}

/// Takes the idle stretches inside a call out of `away` and gives their time to the window that
/// was in front when each began: that window now runs to the stretch's end, or to the next
/// window's start if that comes first.
///
/// Only rows of kind "idle" that lie wholly inside one span. A locked screen or a sleeping Mac
/// is never a call going on, and an idle stretch that starts where no window ends (capture was
/// off, or paused) is left as it is: there is nothing to say what was on screen.
pub fn bridge(windows: &mut [Labeled], away: &mut Vec<Away>, spans: &[CallSpan]) -> Vec<Bridged> {
    let mut done: Vec<Bridged> = Vec::new();
    // In start order, so a second idle row right after the first finds the window already
    // stretched to where it begins.
    let mut order: Vec<usize> = (0..away.len()).collect();
    order.sort_by_key(|&i| (away[i].start, away[i].end));
    let mut gone = vec![false; away.len()];
    for i in order {
        let (start, end) = (away[i].start, away[i].end);
        if away[i].kind != "idle" || end <= start {
            continue;
        }
        let Some(span) = spans.iter().position(|s| s.start <= start && end <= s.end) else { continue };
        // Capture often leaves a window of no length right where an idle row begins (the app
        // that came to the front as the keyboard went quiet, and between two idle rows in a
        // row): it is the one in front, so it is the latest starter that wins, and such a window
        // never counts as "the next window" that would stop the stretch (8 Dec, both calls).
        let front = windows.iter().enumerate().filter(|(_, l)| l.window.start <= start && (l.window.end - start).abs() <= BRIDGE_SLACK).max_by_key(|(_, l)| (l.window.end, l.window.start, l.window.id)).map(|(k, _)| k);
        let Some(k) = front else { continue };
        let was = windows[k].window.end;
        let next = windows.iter().enumerate().filter(|(j, l)| *j != k && (l.window.start > was || (l.window.start == was && l.window.end > was))).map(|(_, l)| l.window.start).min().unwrap_or(i64::MAX);
        let to = end.min(next);
        if to <= was {
            continue;
        }
        windows[k].window.end = to;
        gone[i] = true;
        done.push(Bridged { start, end, window_id: windows[k].window.id, span, gained_ms: to - was });
    }
    let mut i = 0;
    away.retain(|_| {
        i += 1;
        !gone[i - 1]
    });
    done
}

/// Everything at once, on the parts a day is built from: finds the calls, bridges the idle
/// stretches inside them and adds one People event per call.
pub fn apply(windows: &mut [Labeled], away: &mut Vec<Away>, events: &mut Vec<Event>, catalog: &Catalog) -> Calls {
    let spans = call_spans(windows, catalog);
    let bridged = bridge(windows, away, &spans);
    events.extend(spans.iter().map(CallSpan::event));
    Calls { spans, bridged }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::day::{build, Day, DayInput};
    use crate::merge::Policy;
    use crate::model::{builtin_categories, cat, Label, Source, HOUR};

    // 2026-11-21 00:00 UTC, a day in UTC for simplicity.
    const D: i64 = 1_795_219_200_000;

    fn at(hms: &str) -> i64 {
        let mut p = hms.split(':').map(|x| x.parse::<i64>().unwrap());
        D + p.next().unwrap() * HOUR + p.next().unwrap() * MINUTE + p.next().unwrap_or(0) * 1000
    }

    #[allow(clippy::too_many_arguments)]
    fn win(id: i64, s: &str, e: &str, bundle: &str, app: &str, domain: Option<&str>, title: &str, category: &str) -> Labeled {
        Labeled {
            window: Window { id, device_id: "mac".into(), bundle_id: bundle.into(), app_name: app.into(), title: Some(title.into()), domain: domain.map(Into::into), start: at(s), end: at(e), ..Default::default() },
            label: Label { category: category.into(), project: None, confidence: 0.9, source: Source::Catalog, why: String::new(), model: None, trace: Vec::new(), split: None },
        }
    }

    fn meet(id: i64, s: &str, e: &str) -> Labeled {
        win(id, s, e, "com.google.Chrome", "Google Chrome", Some("meet.google.com"), "Meet - Lina // Omar", cat::WORK)
    }

    fn code(id: i64, s: &str, e: &str) -> Labeled {
        win(id, s, e, "com.microsoft.VSCode", "Code", None, "main.rs", cat::WORK)
    }

    fn idle(s: &str, e: &str) -> Away {
        Away { kind: "idle".into(), start: at(s), end: at(e) }
    }

    fn day(windows: &[Labeled], away: &[Away], events: &[Event], now: i64) -> Day {
        let cats = builtin_categories();
        let policy = Policy::default();
        build(&DayInput { start: D, end: D + 24 * HOUR, now, windows, away, events, added: &[], categories: &cats, policy: &policy, fresh: &[] })
    }

    fn total(d: &Day, k: &str) -> i64 {
        d.totals.iter().find(|t| t.key == k).unwrap().ms
    }

    #[test]
    fn idle_inside_a_call_is_bridged_and_people_covers_the_call() {
        // A meeting from 16:00 to 17:15: the Meet tab in front at the start, in the middle and at
        // the end, the keyboard quiet in between (two idle rows in a row, as capture writes them).
        let mut ws = vec![meet(1, "16:00", "16:02"), meet(2, "16:12:36", "16:40"), meet(3, "17:13", "17:15")];
        let mut away = vec![idle("16:02", "16:07:26"), idle("16:07:27", "16:12:36"), idle("16:40", "17:13")];
        let mut events = Vec::new();
        let c = apply(&mut ws, &mut away, &mut events, &Catalog::shipped());
        assert_eq!(c.spans.iter().map(|s| (s.window_id, s.start, s.end, s.sightings)).collect::<Vec<_>>(), vec![(1, at("16:00"), at("17:15"), 3)]);
        assert!(away.is_empty(), "{away:?}");
        assert_eq!(c.bridged.len(), 3);
        // The window in front when the keyboard went quiet runs through to the next window.
        assert_eq!((ws[0].window.start, ws[0].window.end), (at("16:00"), at("16:12:36")));
        assert_eq!(ws[1].window.end, at("17:13"));
        assert_eq!(c.bridged.iter().map(|b| b.gained_ms).sum::<i64>(), at("16:12:36") - at("16:02") + 33 * MINUTE);
        // One People event for the whole call, named like its window.
        assert_eq!(events.len(), 1);
        assert_eq!((events[0].id.as_str(), events[0].kind.as_str(), events[0].start, events[0].end), ("callspan:1", "call", at("16:00"), at("17:15")));
        assert_eq!((events[0].label.clone(), events[0].source.clone()), (Some(ws[0].window.plain_label()), Some("Google Chrome".to_string())));
        let d = day(&ws, &away, &events, D + 20 * HOUR);
        assert_eq!(total(&d, cat::PEOPLE), 75 * MINUTE);
        assert_eq!(total(&d, cat::WORK), 75 * MINUTE);
    }

    #[test]
    fn a_window_of_no_length_where_the_idle_begins_does_not_stop_the_bridge() {
        // As capture really writes it (8 Dec): the keyboard goes quiet, a window of no length is
        // stored at that very instant, and a second idle row follows the first with another such
        // window between them.
        let mut ws = vec![
            meet(1, "16:01:35", "16:02:01"),
            code(2, "16:07:26", "16:07:26"),
            code(3, "16:12:36", "16:15:49"),
            meet(4, "16:40:00", "16:45:00"),
            code(5, "16:45:00", "16:45:10"),
            code(6, "16:45:10", "16:45:10"),
            meet(7, "17:00:00", "17:02:00"),
        ];
        let mut away = vec![idle("16:02:01", "16:07:26"), idle("16:07:26", "16:12:36"), idle("16:15:49", "16:40:00"), idle("16:45:10", "17:00:00")];
        let mut events = Vec::new();
        let c = apply(&mut ws, &mut away, &mut events, &Catalog::shipped());
        assert!(away.is_empty(), "{away:?}");
        assert_eq!(c.bridged.iter().map(|b| b.window_id).collect::<Vec<_>>(), vec![1, 2, 3, 6]);
        // The call window runs to the first idle row's end, the window of no length through the
        // second, and nothing overlaps.
        assert_eq!(ws[0].window.end, at("16:07:26"));
        assert_eq!((ws[1].window.start, ws[1].window.end), (at("16:07:26"), at("16:12:36")));
        assert_eq!(ws[2].window.end, at("16:40:00"));
        assert_eq!((ws[4].window.end, ws[5].window.end), (at("16:45:10"), at("17:00:00")));
        let d = day(&ws, &away, &events, D + 20 * HOUR);
        assert!(!d.ribbon.iter().any(|s| s.category == cat::UNTRACKED && s.end > at("16:01:35") && s.start < at("17:02:00")), "{:?}", d.ribbon);
        assert_eq!(total(&d, cat::PEOPLE), at("17:02:00") - at("16:01:35"));
    }

    #[test]
    fn a_work_call_leaves_nothing_untracked_and_the_day_still_adds_up() {
        // Notes in another app during the call: that window is in front when the keyboard goes
        // quiet, so it gets the quiet stretch.
        let mut ws = vec![code(1, "09:00", "10:00"), meet(2, "10:00", "10:05"), code(3, "10:05", "10:10"), meet(4, "10:35", "10:40"), code(5, "10:40", "11:00")];
        let mut away = vec![idle("10:10", "10:35")];
        let mut events = Vec::new();
        let now = D + 12 * HOUR;
        let before = day(&ws, &away, &events, now);
        assert_eq!(total(&before, cat::UNTRACKED), 10 * HOUR + 25 * MINUTE);
        apply(&mut ws, &mut away, &mut events, &Catalog::shipped());
        assert_eq!(ws[2].window.end, at("10:35"), "the notes window holds the quiet stretch");
        let d = day(&ws, &away, &events, now);
        assert_eq!(d.totals.iter().filter(|t| !t.overlay).map(|t| t.ms).sum::<i64>(), d.elapsed_ms);
        assert_eq!(d.elapsed_ms, 12 * HOUR);
        assert_eq!(total(&d, cat::WORK), 2 * HOUR);
        assert_eq!(total(&d, cat::PEOPLE), 40 * MINUTE);
        assert!(!d.ribbon.iter().any(|s| s.category == cat::UNTRACKED && s.end > at("10:00") && s.start < at("10:40")), "{:?}", d.ribbon);
        // The session card runs through the call instead of breaking for an Away card.
        assert!(!d.cards.iter().any(|c| c.category == "away" && c.end > at("10:00") && c.start < at("10:40")), "{:#?}", d.cards);
    }

    #[test]
    fn idle_outside_a_call_stays() {
        let mut ws = vec![meet(1, "10:00", "10:20"), code(2, "10:20", "10:30"), code(3, "11:00", "11:30")];
        let mut away = vec![idle("10:30", "11:00")];
        let mut events = Vec::new();
        let c = apply(&mut ws, &mut away, &mut events, &Catalog::shipped());
        assert_eq!(c.spans.len(), 1);
        assert!(c.bridged.is_empty());
        assert_eq!(away, vec![idle("10:30", "11:00")]);
        assert_eq!(ws[1].window.end, at("10:30"));
        // Half inside the call is not inside it.
        let mut ws = vec![meet(1, "10:00", "10:20"), code(2, "10:25", "10:30")];
        let mut away = vec![idle("10:15", "10:25")];
        assert!(apply(&mut ws, &mut away, &mut Vec::new(), &Catalog::shipped()).bridged.is_empty());
        assert_eq!(away.len(), 1);
    }

    #[test]
    fn a_locked_or_sleeping_mac_inside_a_call_stays_away() {
        let mut ws = vec![meet(1, "10:00", "10:05"), meet(2, "10:30", "10:35"), meet(3, "10:50", "10:55")];
        let mut away = vec![Away { kind: "locked".into(), start: at("10:05"), end: at("10:30") }, Away { kind: "sleep".into(), start: at("10:35"), end: at("10:50") }];
        let kept = away.clone();
        let mut events = Vec::new();
        let c = apply(&mut ws, &mut away, &mut events, &Catalog::shipped());
        assert_eq!(c.spans.len(), 1);
        assert!(c.bridged.is_empty());
        assert_eq!(away, kept);
        assert_eq!(ws[0].window.end, at("10:05"));
    }

    #[test]
    fn sightings_further_apart_than_the_gap_are_two_calls_and_the_idle_between_stays() {
        // The same room at 10:00 and again 50 minutes after it was last seen.
        let mut ws = vec![meet(1, "10:00", "10:10"), meet(2, "11:00", "11:10")];
        let mut away = vec![idle("10:10", "11:00")];
        let mut events = Vec::new();
        let c = apply(&mut ws, &mut away, &mut events, &Catalog::shipped());
        assert_eq!(c.spans.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>(), vec![(at("10:00"), at("10:10")), (at("11:00"), at("11:10"))]);
        assert!(c.bridged.is_empty());
        assert_eq!(away.len(), 1);
        assert_eq!(events.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), vec!["callspan:1", "callspan:2"]);
        // Exactly the gap apart is still one call; another call's window in between changes nothing.
        let ws = vec![meet(1, "10:00", "10:10"), win(9, "10:20", "10:25", "us.zoom.xos", "Zoom", None, "Zoom Meeting", cat::WORK), meet(2, "10:55", "11:00")];
        let spans = call_spans(&ws, &Catalog::shipped());
        assert_eq!(spans.iter().map(|s| (s.window_id, s.end - s.start)).collect::<Vec<_>>(), vec![(1, HOUR), (9, 5 * MINUTE)]);
    }

    #[test]
    fn a_glance_at_a_call_window_is_not_a_call() {
        let c = Catalog::shipped();
        // Two seconds on Meet's landing page, twice within the gap: 4 s in front.
        let glances = vec![win(1, "10:00:00", "10:00:02", "com.google.Chrome", "Google Chrome", Some("meet.google.com"), "Google Meet", cat::WORK), win(2, "10:20:00", "10:20:02", "com.google.Chrome", "Google Chrome", Some("meet.google.com"), "Google Meet", cat::WORK)];
        assert!(call_spans(&glances, &c).is_empty());
        // FaceTime's main window for 40 s, once: long enough in front, but under a minute end to end.
        let once = vec![win(1, "10:00:00", "10:00:40", "com.apple.FaceTime", "FaceTime", None, "FaceTime", cat::OTHER)];
        assert!(call_spans(&once, &c).is_empty());
        // 30 s in front over more than a minute is the floor.
        let floor = vec![win(1, "10:00:00", "10:00:15", "com.apple.FaceTime", "FaceTime", None, "FaceTime", cat::OTHER), win(2, "10:01:00", "10:01:15", "com.apple.FaceTime", "FaceTime", None, "FaceTime", cat::OTHER)];
        assert_eq!(call_spans(&floor, &c).len(), 1);
        // A chat is People, but never a call: no span, however long.
        let chat = vec![win(1, "10:00", "10:30", "net.whatsapp.WhatsApp", "WhatsApp", None, "\u{200e}WhatsApp", cat::PLAY)];
        assert!(call_spans(&chat, &c).is_empty());
    }

    #[test]
    fn the_same_call_is_the_same_title_whatever_chrome_adds_to_it() {
        let c = Catalog::shipped();
        let mut b = meet(2, "10:20", "10:25");
        b.window.title = Some("Meet - Lina // Omar - Camera and microphone recording".into());
        let mut other = meet(3, "10:30", "10:40");
        other.window.title = Some("Meet - Standup".into());
        let spans = call_spans(&[meet(1, "10:00", "10:05"), b, other], &c);
        assert_eq!(spans.iter().map(|s| (s.window_id, s.sightings)).collect::<Vec<_>>(), vec![(1, 2), (3, 1)]);
    }

    #[test]
    fn idle_with_no_window_before_it_is_left_alone() {
        // Capture came back mid-call: the idle row starts where nothing ends.
        let mut ws = vec![meet(1, "10:00", "10:05"), meet(2, "10:40", "10:45")];
        let mut away = vec![idle("10:10", "10:40")];
        let c = apply(&mut ws, &mut away, &mut Vec::new(), &Catalog::shipped());
        assert!(c.bridged.is_empty());
        assert_eq!(away.len(), 1);
    }
}
