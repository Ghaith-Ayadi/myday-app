//! Foreground apps on this Mac from Biome's own `App.InFocus` stream (the same format the iPhone's
//! synced stream uses). One app is in front at a time, so a span ends at its out record or at the
//! next app's in record, whichever comes first.

use std::path::PathBuf;

use crate::biome;

/// A stretch of one app being in front.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub start: i64,
    pub end: i64,
    pub bundle: String,
    /// Moments inside the span where the stream itself shows the app was in use: a repeated in
    /// record for the same app, or a stale out record of another one.
    pub evidence: Vec<i64>,
    /// The span really began before the range it was clipped to: its start is not a sign of activity.
    pub clipped_start: bool,
}

/// Biome has no idle signal. Inside a span, a stretch longer than this with no evidence of activity
/// is cut: the span keeps only this much after its last evidence point.
pub const IDLE_GAP_MS: i64 = 8 * 60_000;
/// No single span is longer than this, whatever the records say.
pub const MAX_SPAN_MS: i64 = 3 * 3_600_000;
pub const MIN_SPAN_MS: i64 = 5_000;
/// How far before a day to start reading, so a span that began the evening before is paired.
const LOOKBACK_MS: i64 = MAX_SPAN_MS + 600_000;

/// Records `(in focus?, unix ms, bundle)` to spans, clipped to `[from, to)`. System surfaces
/// (the lock screen shows as `loginwindow`) and apps in `skip` are not "using an app": they end the
/// span before them and leave a gap. Spans under five seconds are dropped.
pub fn pair(mut recs: Vec<(bool, i64, String)>, from: i64, to: i64, skip: &dyn Fn(&str) -> bool) -> Vec<Span> {
    // Out before in at the same instant: one app leaves as the next arrives.
    recs.sort_by_key(|r| (r.1, r.0));
    let mut out = Vec::new();
    let mut cur: Option<(String, i64)> = None;
    let mut ev: Vec<i64> = Vec::new();
    let push = |bundle: String, start: i64, end: i64, ev: Vec<i64>, out: &mut Vec<Span>| {
        let end = end.min(start + MAX_SPAN_MS);
        let (s, e) = (start.max(from), end.min(to));
        if e - s >= MIN_SPAN_MS && !skip(&bundle) {
            let evidence = ev.into_iter().filter(|t| *t > s && *t < e).collect();
            out.push(Span { start: s, end: e, bundle, evidence, clipped_start: start < from });
        }
    };
    for (starting, at, bundle) in recs {
        if starting {
            match cur.take() {
                Some((b, s)) if b == bundle => {
                    ev.push(at);
                    cur = Some((b, s));
                }
                Some((b, s)) => {
                    // The next app's in record ends this one (no out record seen).
                    push(b, s, at, std::mem::take(&mut ev), &mut out);
                    cur = Some((bundle, at));
                }
                None => cur = Some((bundle, at)),
            }
        } else if let Some((b, s)) = cur.take() {
            if b == bundle {
                push(b, s, at, std::mem::take(&mut ev), &mut out);
            } else {
                // An out record of some other app: stale, but it shows something happened.
                ev.push(at);
                cur = Some((b, s));
            }
        }
    }
    if let Some((b, s)) = cur {
        push(b, s, to, ev, &mut out);
    }
    out
}

/// Cuts the idle stretches out of a span. `extra` is evidence from elsewhere (browser visits,
/// Claude Code lines, commits), already limited to what belongs to this span. The span start counts
/// as evidence unless the span was clipped there (it began before the range). Each evidence point keeps `gap` of time after it; what no point reaches is dropped.
pub fn trim_idle(span: &Span, extra: &[i64], gap: i64) -> Vec<Span> {
    let first = (!span.clipped_start).then_some(span.start);
    let mut pts: Vec<i64> = first.into_iter().chain(span.evidence.iter().chain(extra).copied().filter(|t| *t > span.start && *t < span.end)).collect();
    pts.sort();
    let mut out: Vec<Span> = Vec::new();
    for p in pts {
        let e = (p + gap).min(span.end);
        match out.last_mut() {
            Some(last) if p <= last.end => last.end = last.end.max(e),
            _ => out.push(Span { start: p, end: e, bundle: span.bundle.clone(), evidence: Vec::new(), clipped_start: false }),
        }
    }
    out.retain(|s| s.end - s.start >= MIN_SPAN_MS);
    out
}

/// The Mac's stream files with the time range of their records, found once.
pub struct MacStream {
    files: Vec<(PathBuf, i64, i64)>,
}

impl MacStream {
    pub fn open() -> MacStream {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(biome::local_dir()).map(|l| l.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect()).unwrap_or_default();
        paths.sort();
        let files = paths
            .into_iter()
            .filter_map(|p| {
                let recs = biome::read_segb(&p);
                let lo = recs.iter().map(|r| r.1).min()?;
                let hi = recs.iter().map(|r| r.1).max()?;
                Some((p, lo, hi))
            })
            .collect();
        MacStream { files }
    }

    /// Spans inside `[from, to)`. Reads only the files that overlap the window.
    pub fn spans(&self, from: i64, to: i64, skip: &dyn Fn(&str) -> bool) -> Vec<Span> {
        let (lo, hi) = (from - LOOKBACK_MS, to + 60_000);
        let recs: Vec<(bool, i64, String)> = self
            .files
            .iter()
            .filter(|(_, a, b)| *b >= lo && *a <= hi)
            .flat_map(|(p, _, _)| biome::read_segb(p))
            .filter(|r| r.1 >= lo && r.1 <= hi)
            .collect();
        pair(recs, from, to, skip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 1000;
    const M: i64 = 60_000;
    fn r(starting: bool, at: i64, b: &str) -> (bool, i64, String) {
        (starting, at, b.to_string())
    }
    fn none(_: &str) -> bool {
        false
    }

    #[test]
    fn in_then_out_is_one_span() {
        let s = pair(vec![r(true, 0, "a"), r(false, 10 * M, "a")], 0, 100 * M, &none);
        assert_eq!(s, vec![Span { start: 0, end: 10 * M, bundle: "a".into(), evidence: vec![], clipped_start: false }]);
    }

    #[test]
    fn the_next_apps_in_record_ends_the_span_and_out_before_in_at_the_same_instant() {
        let s = pair(vec![r(true, 0, "a"), r(true, 5 * M, "b"), r(false, 5 * M, "a"), r(false, 9 * M, "b")], 0, 100 * M, &none);
        assert_eq!(s.iter().map(|x| (x.bundle.as_str(), x.start, x.end)).collect::<Vec<_>>(), vec![("a", 0, 5 * M), ("b", 5 * M, 9 * M)]);
    }

    #[test]
    fn system_surfaces_leave_a_gap_and_short_spans_go() {
        let skip = |b: &str| b == "com.apple.loginwindow";
        let s = pair(
            vec![r(true, 0, "a"), r(false, 10 * M, "a"), r(true, 10 * M, "com.apple.loginwindow"), r(false, 60 * M, "com.apple.loginwindow"), r(true, 60 * M, "b"), r(false, 60 * M + 3 * S, "b")],
            0,
            100 * M,
            &skip,
        );
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].start, s[0].end), (0, 10 * M));
    }

    #[test]
    fn a_span_is_never_longer_than_the_hard_cap() {
        let s = pair(vec![r(true, 0, "a"), r(false, 5 * 3_600_000, "a")], 0, 10 * 3_600_000, &none);
        assert_eq!(s[0].end, MAX_SPAN_MS);
    }

    #[test]
    fn spans_are_clipped_to_the_window() {
        let s = pair(vec![r(true, 0, "a"), r(false, 20 * M, "a")], 5 * M, 12 * M, &none);
        assert_eq!((s[0].start, s[0].end), (5 * M, 12 * M));
    }

    #[test]
    fn a_stale_out_record_is_ignored() {
        let s = pair(vec![r(true, 0, "a"), r(false, 3 * M, "zzz"), r(false, 8 * M, "a")], 0, 100 * M, &none);
        assert_eq!(s[0].end, 8 * M);
    }

    fn sp(start: i64, end: i64, ev: Vec<i64>) -> Span {
        Span { start, end, bundle: "a".into(), evidence: ev, clipped_start: false }
    }
    fn se(v: &[Span]) -> Vec<(i64, i64)> {
        v.iter().map(|x| (x.start, x.end)).collect()
    }

    #[test]
    fn a_span_with_no_evidence_keeps_only_the_gap() {
        let g = 12 * M;
        assert_eq!(se(&trim_idle(&sp(0, 60 * M, vec![]), &[], g)), vec![(0, g)]);
    }

    #[test]
    fn a_short_span_is_untouched() {
        assert_eq!(se(&trim_idle(&sp(0, 5 * M, vec![]), &[], IDLE_GAP_MS)), vec![(0, 5 * M)]);
    }

    #[test]
    fn evidence_closer_than_the_gap_keeps_the_stretch_whole() {
        let g = 12 * M;
        let s = trim_idle(&sp(0, 60 * M, vec![10 * M]), &[20 * M, 30 * M], g);
        assert_eq!(se(&s), vec![(0, 30 * M + g)]);
    }

    #[test]
    fn a_long_quiet_stretch_in_the_middle_becomes_a_gap() {
        let g = 12 * M;
        let s = trim_idle(&sp(0, 120 * M, vec![5 * M]), &[60 * M], g);
        assert_eq!(se(&s), vec![(0, 5 * M + g), (60 * M, 60 * M + g)]);
    }

    #[test]
    fn evidence_outside_the_span_is_ignored_and_the_end_is_respected() {
        let g = 12 * M;
        let s = trim_idle(&sp(10 * M, 30 * M, vec![]), &[5 * M, 25 * M, 99 * M], g);
        assert_eq!(se(&s), vec![(10 * M, 22 * M), (25 * M, 30 * M)]);
    }

    #[test]
    fn a_clipped_start_is_not_evidence() {
        // Chrome in front from 22:00 the evening before, no activity: day N+1 gets nothing.
        let day2 = pair(vec![r(true, -120 * M, "a")], 0, 8 * M, &none);
        assert!(day2[0].clipped_start);
        assert!(trim_idle(&day2[0], &[], IDLE_GAP_MS).is_empty());
        // Real evidence inside the clipped span still counts, and only from that point.
        assert_eq!(se(&trim_idle(&day2[0], &[3 * M], IDLE_GAP_MS)), vec![(3 * M, 8 * M)]);
        // The day the span really began on keeps its start.
        let day1 = pair(vec![r(true, -120 * M, "a")], -200 * M, 0, &none);
        assert!(!day1[0].clipped_start);
        assert_eq!(se(&trim_idle(&day1[0], &[], IDLE_GAP_MS)), vec![(-120 * M, -120 * M + IDLE_GAP_MS)]);
    }

    #[test]
    fn repeated_in_records_become_evidence() {
        let s = pair(vec![r(true, 0, "a"), r(true, 8 * M, "a"), r(true, 40 * M, "b")], 0, 100 * M, &none);
        assert_eq!(s[0].evidence, vec![8 * M]);
        assert_eq!(se(&trim_idle(&s[0], &[], IDLE_GAP_MS)), vec![(0, 8 * M + IDLE_GAP_MS)]);
    }
}
