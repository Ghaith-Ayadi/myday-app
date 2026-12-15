//! How long each page of a browser was in front, estimated from visit times alone.
//!
//! Inside one foreground span of the browser, a visit lasts until the next visit in that browser,
//! at most [`CAP_MS`], and never beyond the span. The stretch of a span before its first visit
//! belongs to the latest visit before the span when that one is less than [`CARRY_MS`] old, else it
//! is a plain browser window with no page. A gap after a capped visit is a plain window too. The
//! pieces tile the span exactly: no gaps, no overlaps.

pub const CAP_MS: i64 = 10 * 60_000;
pub const CARRY_MS: i64 = 30 * 60_000;
/// A page shown for less than this is folded into its neighbour.
pub const MIN_PIECE_MS: i64 = 5_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Visit {
    pub at: i64,
    pub title: Option<String>,
    pub url: String,
    /// The Chrome profile ("Ghaith (Personal)"); none for Safari.
    pub account: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Piece<'a> {
    pub start: i64,
    pub end: i64,
    pub visit: Option<&'a Visit>,
}

/// Splits the span `[start, end)` into pages. `visits` are sorted by time (equal times removed
/// here) and may reach before and after the span.
pub fn pieces<'a>(start: i64, end: i64, visits: &'a [Visit]) -> Vec<Piece<'a>> {
    let mut out: Vec<Piece<'a>> = Vec::new();
    if end <= start {
        return out;
    }
    let first = visits.partition_point(|v| v.at < start);
    let in_span = |i: usize| visits.get(i).filter(|v| v.at < end);
    let mut cursor = start;
    if first > 0 {
        let prev = &visits[first - 1];
        if start - prev.at <= CARRY_MS {
            let until = in_span(first).map(|v| v.at).unwrap_or(end).min(start + CAP_MS).min(end);
            if until > cursor {
                out.push(Piece { start: cursor, end: until, visit: Some(prev) });
                cursor = until;
            }
        }
    }
    let mut i = first;
    while let Some(v) = in_span(i) {
        // Several visits at the same instant (a redirect chain): the last one is where you ended.
        if visits.get(i + 1).is_some_and(|n| n.at == v.at) {
            i += 1;
            continue;
        }
        if v.at > cursor {
            out.push(Piece { start: cursor, end: v.at, visit: None });
            cursor = v.at;
        }
        let next = visits.get(i + 1).map(|n| n.at).unwrap_or(end);
        let stop = next.min(v.at + CAP_MS).min(end);
        if stop > cursor {
            out.push(Piece { start: cursor, end: stop, visit: Some(v) });
            cursor = stop;
        }
        i += 1;
    }
    if cursor < end {
        out.push(Piece { start: cursor, end, visit: None });
    }
    out
}

/// Folds pieces shorter than [`MIN_PIECE_MS`] into the piece before them (the first into the one
/// after), so redirect hops do not become windows. The pieces still tile the span.
pub fn absorb_short<'a>(p: Vec<Piece<'a>>) -> Vec<Piece<'a>> {
    let mut out: Vec<Piece<'a>> = Vec::with_capacity(p.len());
    let mut carry_start: Option<i64> = None;
    // Kept so a span made only of short pieces still comes out as one piece, never as nothing.
    let whole = p.first().cloned().zip(p.last().map(|l| l.end));
    for piece in p {
        let len = piece.end - piece.start;
        if len < MIN_PIECE_MS {
            match out.last_mut() {
                Some(prev) => prev.end = piece.end,
                None => carry_start = carry_start.or(Some(piece.start)),
            }
            continue;
        }
        let mut piece = piece;
        if let Some(s) = carry_start.take() {
            piece.start = s;
        }
        out.push(piece);
    }
    if out.is_empty() {
        if let Some((mut first, end)) = whole {
            first.end = end;
            out.push(first);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: i64 = 60_000;

    fn v(at: i64, url: &str) -> Visit {
        Visit { at, title: None, url: url.into(), account: None }
    }

    fn check_tiles(p: &[Piece], start: i64, end: i64) {
        assert_eq!(p.first().unwrap().start, start);
        assert_eq!(p.last().unwrap().end, end);
        for w in p.windows(2) {
            assert_eq!(w[0].end, w[1].start, "pieces touch exactly");
        }
    }

    #[test]
    fn a_visit_lasts_until_the_next_visit() {
        let vs = [v(0, "a"), v(3 * M, "b")];
        let p = pieces(0, 8 * M, &vs);
        assert_eq!(p.iter().map(|x| (x.start, x.end, x.visit.map(|v| v.url.as_str()))).collect::<Vec<_>>(), vec![(0, 3 * M, Some("a")), (3 * M, 8 * M, Some("b"))]);
        check_tiles(&p, 0, 8 * M);
    }

    #[test]
    fn a_visit_is_capped_at_ten_minutes_then_the_browser_is_plain() {
        let vs = [v(0, "a")];
        let p = pieces(0, 25 * M, &vs);
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].end, p[0].visit.is_some()), (10 * M, true));
        assert_eq!((p[1].start, p[1].end, p[1].visit.is_none()), (10 * M, 25 * M, true));
        check_tiles(&p, 0, 25 * M);
    }

    #[test]
    fn pages_are_clipped_to_the_span() {
        let vs = [v(2 * M, "a"), v(9 * M, "b")];
        let p = pieces(0, 5 * M, &vs);
        // Plain first (no earlier visit), then a clipped to the span end; b is outside.
        assert_eq!(p.len(), 2);
        assert!(p[0].visit.is_none());
        assert_eq!((p[1].start, p[1].end), (2 * M, 5 * M));
        check_tiles(&p, 0, 5 * M);
    }

    #[test]
    fn the_stretch_before_the_first_visit_belongs_to_the_latest_earlier_visit() {
        // Visit 20 min before the span: carries over until the first visit in the span.
        let vs = [v(-20 * M, "old"), v(4 * M, "new")];
        let p = pieces(0, 9 * M, &vs);
        assert_eq!((p[0].start, p[0].end, p[0].visit.unwrap().url.as_str()), (0, 4 * M, "old"));
        assert_eq!(p[1].visit.unwrap().url, "new");
        check_tiles(&p, 0, 9 * M);
        // Too old (over 30 min): the stretch is plain.
        let vs = [v(-40 * M, "old"), v(4 * M, "new")];
        let p = pieces(0, 9 * M, &vs);
        assert!(p[0].visit.is_none());
        check_tiles(&p, 0, 9 * M);
        // The carry-over is capped like any visit.
        let vs = [v(-1 * M, "old")];
        let p = pieces(0, 30 * M, &vs);
        assert_eq!((p[0].end, p[0].visit.is_some()), (10 * M, true));
        assert!(p[1].visit.is_none());
        check_tiles(&p, 0, 30 * M);
    }

    #[test]
    fn no_visits_is_one_plain_window() {
        let p = pieces(5, 100 * M, &[]);
        assert_eq!(p.len(), 1);
        assert!(p[0].visit.is_none());
        check_tiles(&p, 5, 100 * M);
    }

    #[test]
    fn same_instant_visits_keep_the_last_and_short_pieces_fold_in() {
        let vs = [v(0, "hop"), v(0, "page"), v(2_000, "x"), v(10 * M, "y")];
        let p = pieces(0, 12 * M, &vs);
        assert!(p.iter().all(|x| x.visit.map(|v| v.url.as_str()) != Some("hop")));
        let p = absorb_short(p);
        check_tiles(&p, 0, 12 * M);
        // "page" lasted 2 s: folded away, so "x" starts the span and ends up covering it.
        assert_eq!(p[0].visit.unwrap().url, "x");
        assert_eq!(p[0].start, 0);
    }

    #[test]
    fn a_span_of_only_short_pieces_is_not_dropped() {
        let vs = [v(0, "a"), v(1_000, "b"), v(2_000, "c")];
        let p = absorb_short(pieces(0, 3_000, &vs));
        assert_eq!(p.len(), 1);
        check_tiles(&p, 0, 3_000);
    }

    #[test]
    fn pieces_never_overlap_with_many_visits() {
        let vs: Vec<Visit> = (0..50).map(|i| v(i * 37_000, "p")).collect();
        let p = pieces(100_000, 1_500_000, &vs);
        check_tiles(&p, 100_000, 1_500_000);
    }
}
