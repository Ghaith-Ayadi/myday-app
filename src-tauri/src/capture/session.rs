//! Turns a stream of once-every-few-seconds samples into sessions and breaks.
//!
//! This module is pure: no clocks, no OS calls, no database. The sampler feeds it what it saw and
//! when, and it answers with the writes to make. That keeps every rule here unit-testable.

/// What had focus at the moment of a sample.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Focus {
    pub bundle_id: String,
    pub app_name: String,
    pub title: Option<String>,
    pub url: Option<String>,
    pub domain: Option<String>,
    /// The folder the work happens in, when the app tells us (Claude Code sessions today).
    pub project: Option<String>,
    /// Who the work is for, as the app knows it: Chrome profile, Slack workspace, Claude account.
    pub account: Option<String>,
    /// A private browser window: counted as time only, with no title, address or domain.
    pub private: bool,
}

/// One observation of the machine.
#[derive(Debug, Clone)]
pub struct Sample {
    /// Unix time in milliseconds.
    pub at: i64,
    /// The frontmost app, or `None` when nothing trackable is in front (login window, screen saver).
    pub focus: Option<Focus>,
    /// Seconds since the last keyboard or mouse input.
    pub idle_secs: f64,
    pub screen_locked: bool,
}

/// Why the person was away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakKind {
    /// No input for longer than the idle threshold.
    Idle,
    Locked,
    /// No samples arrived at all: the Mac was asleep or the app was not running.
    Sleep,
}

impl BreakKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BreakKind::Idle => "idle",
            BreakKind::Locked => "locked",
            BreakKind::Sleep => "sleep",
        }
    }
}

/// A write the store must apply, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Write {
    /// Start a session. The store assigns its id; later writes refer to the most recent one.
    OpenSession { focus: Focus, start: i64 },
    /// Move the open session's end forward. Sent on every sample so a crash loses one interval at most.
    ExtendSession { end: i64 },
    /// Final end for the open session.
    CloseSession { end: i64 },
    Break { kind: BreakKind, start: i64, end: i64 },
}

#[derive(Debug, Clone)]
struct Open {
    focus: Focus,
    start: i64,
    last_seen: i64,
}

#[derive(Debug, Clone)]
struct Away {
    kind: BreakKind,
    start: i64,
}

/// The session state machine.
pub struct Tracker {
    idle_threshold_secs: f64,
    /// A gap between samples longer than this means the Mac slept (or the app was not running).
    max_gap_ms: i64,
    /// Breaks shorter than this are not recorded; they are noise, not time away.
    min_break_ms: i64,
    open: Option<Open>,
    away: Option<Away>,
    last_at: Option<i64>,
}

impl Tracker {
    pub fn new(idle_threshold_secs: f64, max_gap_ms: i64) -> Self {
        Tracker {
            idle_threshold_secs,
            max_gap_ms,
            min_break_ms: 60_000,
            open: None,
            away: None,
            last_at: None,
        }
    }

    /// True while a session is being recorded.
    pub fn is_active(&self) -> bool {
        self.open.is_some()
    }

    pub fn current_focus(&self) -> Option<&Focus> {
        self.open.as_ref().map(|o| &o.focus)
    }

    /// Feeds one sample and returns the writes it causes.
    pub fn observe(&mut self, s: &Sample) -> Vec<Write> {
        let mut out = Vec::new();

        // A sample older than the previous one means the wall clock jumped back. Treat it like a gap.
        let gap = match self.last_at {
            Some(prev) => s.at - prev > self.max_gap_ms || s.at < prev,
            None => false,
        };
        if gap {
            let prev = self.last_at.unwrap();
            self.close_open(prev, &mut out);
            self.end_away(prev, &mut out);
            if s.at > prev {
                self.push_break(BreakKind::Sleep, prev, s.at, &mut out);
            }
        }
        self.last_at = Some(s.at);

        let away_kind = if s.screen_locked {
            Some(BreakKind::Locked)
        } else if s.idle_secs >= self.idle_threshold_secs {
            Some(BreakKind::Idle)
        } else {
            None
        };

        match (away_kind, &s.focus) {
            (Some(kind), _) => {
                // Idle time is backdated to the last input, so the session does not keep the minutes
                // nobody touched the machine.
                let since = if kind == BreakKind::Idle {
                    (s.at - (s.idle_secs * 1000.0) as i64).max(self.open.as_ref().map_or(i64::MIN, |o| o.start))
                } else {
                    s.at
                };
                self.close_open(since, &mut out);
                match &self.away {
                    Some(a) if a.kind == kind => {}
                    Some(_) => {
                        self.end_away(since, &mut out);
                        self.away = Some(Away { kind, start: since });
                    }
                    None => self.away = Some(Away { kind, start: since }),
                }
            }
            (None, None) => {
                // Active input but nothing trackable in front: close the session, record no break.
                self.close_open(s.at, &mut out);
                self.end_away(s.at, &mut out);
            }
            (None, Some(focus)) => {
                self.end_away(s.at, &mut out);
                match &mut self.open {
                    Some(o) if o.focus == *focus => {
                        o.last_seen = s.at;
                        out.push(Write::ExtendSession { end: s.at });
                    }
                    _ => {
                        self.close_open(s.at, &mut out);
                        self.open = Some(Open { focus: focus.clone(), start: s.at, last_seen: s.at });
                        out.push(Write::OpenSession { focus: focus.clone(), start: s.at });
                    }
                }
            }
        }
        out
    }

    /// Closes everything, for app shutdown or system sleep.
    pub fn stop(&mut self, at: i64) -> Vec<Write> {
        let mut out = Vec::new();
        let end = self.open.as_ref().map_or(at, |o| at.max(o.last_seen));
        self.close_open(end, &mut out);
        self.end_away(at, &mut out);
        self.last_at = None;
        out
    }

    fn close_open(&mut self, end: i64, out: &mut Vec<Write>) {
        if let Some(o) = self.open.take() {
            out.push(Write::CloseSession { end: end.max(o.start) });
        }
    }

    fn end_away(&mut self, end: i64, out: &mut Vec<Write>) {
        if let Some(a) = self.away.take() {
            self.push_break(a.kind, a.start, end, out);
        }
    }

    fn push_break(&self, kind: BreakKind, start: i64, end: i64, out: &mut Vec<Write>) {
        if end - start >= self.min_break_ms {
            out.push(Write::Break { kind, start, end });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 1000;

    fn app(name: &str) -> Option<Focus> {
        Some(Focus {
            bundle_id: format!("com.test.{name}"),
            app_name: name.into(),
            title: None,
            url: None,
            domain: None,
            project: None,
            account: None,
            private: false,
        })
    }

    fn titled(name: &str, title: &str) -> Option<Focus> {
        let mut f = app(name).unwrap();
        f.title = Some(title.into());
        Some(f)
    }

    fn sample(at: i64, focus: Option<Focus>) -> Sample {
        Sample { at, focus, idle_secs: 0.0, screen_locked: false }
    }

    fn tracker() -> Tracker {
        Tracker::new(300.0, 30 * S)
    }

    #[test]
    fn first_sample_opens_a_session() {
        let mut t = tracker();
        let w = t.observe(&sample(0, app("Xcode")));
        assert_eq!(w, vec![Write::OpenSession { focus: app("Xcode").unwrap(), start: 0 }]);
        assert!(t.is_active());
    }

    #[test]
    fn same_focus_extends_the_session() {
        let mut t = tracker();
        t.observe(&sample(0, app("Xcode")));
        assert_eq!(t.observe(&sample(2 * S, app("Xcode"))), vec![Write::ExtendSession { end: 2 * S }]);
    }

    #[test]
    fn switching_app_closes_then_opens() {
        let mut t = tracker();
        t.observe(&sample(0, app("Xcode")));
        let w = t.observe(&sample(2 * S, app("Safari")));
        assert_eq!(
            w,
            vec![
                Write::CloseSession { end: 2 * S },
                Write::OpenSession { focus: app("Safari").unwrap(), start: 2 * S }
            ]
        );
    }

    #[test]
    fn a_title_change_is_a_new_session() {
        let mut t = tracker();
        t.observe(&sample(0, titled("Code", "a.rs")));
        let w = t.observe(&sample(2 * S, titled("Code", "b.rs")));
        assert!(matches!(w[0], Write::CloseSession { end } if end == 2 * S));
        assert!(matches!(&w[1], Write::OpenSession { focus, .. } if focus.title.as_deref() == Some("b.rs")));
    }

    /// Feeds a sample every 2s from `from` to `to` (exclusive), as the real sampler does, with the
    /// last input at `last_input`. Returns every write.
    fn ticks(t: &mut Tracker, from: i64, to: i64, last_input: i64) -> Vec<Write> {
        let mut out = Vec::new();
        let mut at = from;
        while at < to {
            let idle_secs = ((at - last_input).max(0)) as f64 / 1000.0;
            out.extend(t.observe(&Sample { at, focus: app("Xcode"), idle_secs, screen_locked: false }));
            at += 2 * S;
        }
        out
    }

    #[test]
    fn idle_closes_the_session_backdated_to_last_input() {
        let mut t = tracker();
        // Typing until 100s, then hands off the keyboard.
        ticks(&mut t, 0, 102 * S, 100 * S);
        let w = ticks(&mut t, 102 * S, 402 * S, 100 * S);
        // The idle threshold is crossed at 400s; the session ends at the last input.
        assert_eq!(w.last(), Some(&Write::CloseSession { end: 100 * S }));
        assert!(!t.is_active());
    }

    #[test]
    fn coming_back_from_idle_records_the_break_and_reopens() {
        let mut t = tracker();
        ticks(&mut t, 0, 500 * S, 0);
        // Input again at 500s.
        let w = ticks(&mut t, 500 * S, 502 * S, 500 * S);
        assert_eq!(
            w,
            vec![
                Write::Break { kind: BreakKind::Idle, start: 0, end: 500 * S },
                Write::OpenSession { focus: app("Xcode").unwrap(), start: 500 * S }
            ]
        );
    }

    #[test]
    fn a_locked_screen_is_a_locked_break() {
        let mut t = tracker();
        t.observe(&sample(0, app("Xcode")));
        let mut at = 2 * S;
        while at < 120 * S {
            t.observe(&Sample { at, focus: None, idle_secs: 0.0, screen_locked: true });
            at += 2 * S;
        }
        let w = t.observe(&sample(120 * S, app("Xcode")));
        assert_eq!(w[0], Write::Break { kind: BreakKind::Locked, start: 2 * S, end: 120 * S });
    }

    #[test]
    fn lock_closes_at_the_lock_and_records_a_locked_break() {
        let mut t = tracker();
        t.observe(&sample(0, app("Xcode")));
        let w = t.observe(&Sample { at: 10 * S, focus: None, idle_secs: 0.0, screen_locked: true });
        assert_eq!(w, vec![Write::CloseSession { end: 10 * S }]);
        t.observe(&Sample { at: 12 * S, focus: None, idle_secs: 2.0, screen_locked: true });
        let w = t.observe(&sample(200 * S, app("Xcode")));
        // 200s since the last sample at 12s is a gap: sleep, not locked time.
        assert!(!w.contains(&Write::Break { kind: BreakKind::Locked, start: 10 * S, end: 12 * S }));
        assert!(w.contains(&Write::Break { kind: BreakKind::Sleep, start: 12 * S, end: 200 * S }));
    }

    #[test]
    fn a_long_gap_between_samples_is_sleep() {
        let mut t = tracker();
        t.observe(&sample(0, app("Xcode")));
        t.observe(&sample(2 * S, app("Xcode")));
        let w = t.observe(&sample(3600 * S, app("Xcode")));
        assert_eq!(
            w,
            vec![
                Write::CloseSession { end: 2 * S },
                Write::Break { kind: BreakKind::Sleep, start: 2 * S, end: 3600 * S },
                Write::OpenSession { focus: app("Xcode").unwrap(), start: 3600 * S }
            ]
        );
    }

    #[test]
    fn short_breaks_are_not_recorded() {
        let mut t = tracker();
        t.observe(&sample(0, app("Xcode")));
        t.observe(&Sample { at: 2 * S, focus: None, idle_secs: 0.0, screen_locked: true });
        let w = t.observe(&sample(4 * S, app("Xcode")));
        assert_eq!(w, vec![Write::OpenSession { focus: app("Xcode").unwrap(), start: 4 * S }]);
    }

    #[test]
    fn nothing_in_front_closes_without_a_break() {
        let mut t = tracker();
        t.observe(&sample(0, app("Xcode")));
        assert_eq!(t.observe(&sample(2 * S, None)), vec![Write::CloseSession { end: 2 * S }]);
        assert_eq!(t.observe(&sample(4 * S, None)), vec![]);
    }

    #[test]
    fn clock_going_backwards_closes_cleanly() {
        let mut t = tracker();
        t.observe(&sample(100 * S, app("Xcode")));
        let w = t.observe(&sample(50 * S, app("Xcode")));
        assert_eq!(w[0], Write::CloseSession { end: 100 * S });
        assert!(matches!(w[1], Write::OpenSession { start, .. } if start == 50 * S));
    }

    #[test]
    fn stop_closes_the_open_session() {
        let mut t = tracker();
        t.observe(&sample(0, app("Xcode")));
        t.observe(&sample(2 * S, app("Xcode")));
        assert_eq!(t.stop(3 * S), vec![Write::CloseSession { end: 3 * S }]);
        assert!(!t.is_active());
    }

    #[test]
    fn idle_backdating_never_ends_before_the_session_started() {
        let mut t = tracker();
        // Opens at 500s, but the last input was long before (someone switched apps with no input? Still clamp).
        t.observe(&sample(500 * S, app("Xcode")));
        let w = t.observe(&Sample { at: 502 * S, focus: app("Xcode"), idle_secs: 400.0, screen_locked: false });
        assert_eq!(w, vec![Write::CloseSession { end: 500 * S }]);
    }
}
