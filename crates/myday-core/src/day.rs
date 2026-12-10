//! The 24 h day (spec section 4): exclusive categories take turns and add up to the day's length;
//! Move and People ride on top. Precedence for the ribbon: sleep > computer active > phone >
//! place > untracked. Days run midnight to midnight where you were (Q27, Q28).

use serde::{Deserialize, Serialize};

use crate::merge::{merge, Card, Policy};
use crate::model::{cat, Away, CategoryDef, CategoryKind, Event, Label, Labeled, Override, Source, Window, HOUR, MINUTE};

pub struct DayInput<'a> {
    /// Local midnight to the next local midnight, as UTC ms.
    pub start: i64,
    pub end: i64,
    /// Now, so the future part of today is neither tracked nor untracked.
    pub now: i64,
    /// Labeled windows from `start - 12h` to `end + 12h` (the margins find sleep across midnight).
    pub windows: &'a [Labeled],
    pub away: &'a [Away],
    /// Phone, Health, places, calendar, over the same range.
    pub events: &'a [Event],
    /// Manual blocks you added (overrides of kind "add").
    pub added: &'a [Override],
    pub categories: &'a [CategoryDef],
    pub policy: &'a Policy,
    /// How far each device's data reaches (`Fresh`), so a night is not called over while a device
    /// that was quiet has simply not reported yet. Empty: every device counts as up to date.
    pub fresh: &'a [Fresh],
}

/// The sources a sleep estimate rests on: the Mac's own windows, the iPhone's app time (Screen
/// Time data the Mac reads from the iPhone's Biome stream) and the iPhone's own motion, steps and
/// Health, which the phone reads itself.
pub mod source {
    pub const MAC: &str = "mac";
    pub const IPHONE: &str = "iphone";
    pub const MOTION: &str = "motion";
}

/// Up to when one source's data has come in: the Mac's windows up to now (on the Mac), the
/// iPhone's app time up to its last Biome sync to the Mac, the phone's own motion up to its last
/// read (on the phone) or its last file to reach the Mac.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fresh {
    pub source: String,
    pub until: i64,
}

/// A source with no data from `since` up to an estimated wake: it may have seen you up earlier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Behind {
    pub device: String,
    pub since: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub start: i64,
    pub end: i64,
    pub category: String,
    pub label: String,
    /// Sleep estimated from inactivity, drawn hatched.
    #[serde(default)]
    pub estimated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// An estimated night: the sources whose quiet it rests on (`source`), in that order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub estimate_from: Vec<String>,
    /// An estimated night whose end may come too late: the sources that had not reported up to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub behind: Vec<Behind>,
    /// What is known about a night: 1 one device's last use before it and first use after it, 2
    /// several devices' (bed at the latest last use, up at the earliest first use), 3 every device
    /// reported past the wake (none behind), 4 Apple Health. 0 for anything but a night (and a
    /// night you added).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub level: u8,
    /// An estimated night: each device's last use before it and first use after it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<DeviceUse>,
    /// An estimate over 10 hours: likely a device's data is missing, not a long sleep.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub doubtful: bool,
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// One device around an estimated night: when it was last used before it and first used after
/// it (None: not in the night's window).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceUse {
    pub device: String,
    #[serde(default)]
    pub last: Option<i64>,
    #[serde(default)]
    pub first: Option<i64>,
}

/// An estimate this long is more likely a device that has not reported than a night's sleep.
pub const DOUBTFUL_NIGHT: i64 = 10 * HOUR;

/// A night's level (`Segment::level`) from what it rests on.
fn grade(seg: &mut Segment, complete: bool) {
    seg.level = if complete && seg.behind.is_empty() { 3 } else if seg.uses.len() >= 2 { 2 } else { 1 };
    seg.doubtful = seg.end - seg.start > DOUBTFUL_NIGHT;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lane {
    /// mac | iphone | places | body | people
    pub id: String,
    pub name: String,
    pub segments: Vec<Segment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Total {
    pub key: String,
    pub name: String,
    pub ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default)]
    pub overlay: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Day {
    pub start: i64,
    pub end: i64,
    /// Not 24 h on days the clocks change or you travel.
    pub length_ms: i64,
    /// The merged category ribbon (exclusive categories only).
    pub ribbon: Vec<Segment>,
    pub lanes: Vec<Lane>,
    /// Exclusive categories (adding up to the elapsed day), then overlays.
    pub totals: Vec<Total>,
    /// Work time per project.
    pub projects: Vec<Total>,
    pub cards: Vec<Card>,
    /// Data may still arrive (until the next morning).
    pub settling: bool,
    pub elapsed_ms: i64,
    /// Every lane but the Mac's, its pieces grouped into conversations: the When lists.
    #[serde(default)]
    pub when: Vec<Conversation>,
    /// Apple Health steps, one entry per hour that has any, inside the day.
    #[serde(default)]
    pub steps: Vec<HourSteps>,
    /// How far each source's data reached when the day was made (`DayInput::fresh`), so the iPhone
    /// knows how fresh the Mac's view of its app time was.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fresh: Vec<Fresh>,
}

/// Steps walked in one hour, from Apple Health.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HourSteps {
    pub start: i64,
    pub end: i64,
    pub count: i64,
}

/// Pieces of the same thing closer than this read as one conversation: chatting on and off for
/// half an hour is one row, not seventeen. A gap this long or longer starts a new one.
pub const CONVERSATION_GAP: i64 = 10 * MINUTE;

/// A run of pieces of one thing (same lane, category, label and source), each less than
/// [`CONVERSATION_GAP`] after the one before. Something else in between does not break it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Conversation {
    /// The lane it came from (iphone, body, people, ...).
    pub lane: String,
    /// The span: the first piece's start to the last piece's end.
    pub start: i64,
    pub end: i64,
    pub category: String,
    pub label: String,
    #[serde(default)]
    pub estimated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Time actually in it (the pieces, overlaps once), never the span: what the totals count.
    pub active_ms: i64,
    /// The pieces, in order, as `[start, end]`.
    pub bursts: Vec<[i64; 2]>,
}

/// Groups one lane's segments into conversations, ordered by start.
pub fn conversations(lane: &str, segments: &[Segment], gap: i64) -> Vec<Conversation> {
    let mut segs: Vec<&Segment> = segments.iter().filter(|s| s.end > s.start).collect();
    segs.sort_by_key(|s| (s.start, s.end));
    let mut out: Vec<Conversation> = Vec::new();
    // The open conversation per identity, as an index into `out`.
    let mut open: std::collections::HashMap<(&str, &str, Option<&str>, bool), usize> = std::collections::HashMap::new();
    for s in segs {
        let who = (s.category.as_str(), s.label.as_str(), s.detail.as_deref(), s.estimated);
        match open.get(&who).copied() {
            Some(k) if s.start - out[k].end < gap => {
                let c = &mut out[k];
                // Bursts come in start order, so only the part past the covered end is new time.
                c.active_ms += (s.end - s.start.max(c.end)).max(0);
                c.end = c.end.max(s.end);
                c.bursts.push([s.start, s.end]);
            }
            _ => {
                open.insert(who, out.len());
                out.push(Conversation {
                    lane: lane.to_string(),
                    start: s.start,
                    end: s.end,
                    category: s.category.clone(),
                    label: s.label.clone(),
                    estimated: s.estimated,
                    detail: s.detail.clone(),
                    active_ms: s.end - s.start,
                    bursts: vec![[s.start, s.end]],
                });
            }
        }
    }
    out
}

const FUTURE: u16 = u16::MAX;

/// What put a stretch of time into a total: a window, an event, a block you added, or sleep
/// (indexes into the input's windows, events and added, and into the day's sleep spans).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Owner {
    None,
    Window(usize),
    Event(usize),
    Added(usize),
    Sleep(usize),
}

/// The share of one category's total that one thing put there, so a breakdown adds up to its tile.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub owner: Owner,
    pub category: String,
    pub overlay: bool,
    pub ms: i64,
    pub first: i64,
    pub last: i64,
    /// What it was: the window's label, the event's, your note on a block you added, "Sleep".
    pub label: String,
    pub detail: Option<String>,
}

/// Each second of the day with its exclusive category and what put it there.
struct Painted<'a> {
    cats: Vec<&'a CategoryDef>,
    len_s: usize,
    secs: Vec<u16>,
    owners: Vec<Owner>,
    sleep: Vec<Segment>,
    elapsed_end: i64,
}

impl Painted<'_> {
    fn idx(&self, id: &str) -> u16 {
        let cats = &self.cats;
        cats.iter().position(|c| c.id == id).unwrap_or_else(|| cats.iter().position(|c| c.id == cat::OTHER).unwrap_or(0)) as u16
    }

    /// The exclusive category a window's seconds count in. An overlay rides on top of time, it
    /// never holds it: a window labeled People (your own block, a label from before chats were
    /// stored as Play) is Play underneath, and one labeled with any other overlay is Other, so
    /// the exclusive tiles always add up to the day.
    fn window_code(&self, category: &str) -> u16 {
        match self.cats.iter().find(|c| c.id == category).map(|c| c.kind) {
            Some(CategoryKind::Overlay) if category == cat::PEOPLE => self.idx(cat::PLAY),
            Some(CategoryKind::Overlay) => self.idx(cat::OTHER),
            _ => self.idx(category),
        }
    }
}

fn paint_day<'a>(input: &'a DayInput) -> Painted<'a> {
    let len_s = ((input.end - input.start) / 1000).max(0) as usize;
    let mut p = Painted { cats: input.categories.iter().collect(), len_s, secs: Vec::new(), owners: vec![Owner::None; len_s], sleep: Vec::new(), elapsed_end: input.now.clamp(input.start, input.end) };
    let untracked = p.idx(cat::UNTRACKED);
    p.secs = vec![untracked; len_s];
    let paint = |p: &mut Painted, s: i64, e: i64, code: u16, who: Owner| {
        let a = ((s.max(input.start) - input.start) / 1000).max(0) as usize;
        let b = (((e.min(input.end) - input.start) + 999) / 1000).max(0) as usize;
        for x in a..b.min(len_s) {
            p.secs[x] = code;
            p.owners[x] = who;
        }
    };
    let exclusive = |p: &Painted, c: &str| p.cats.iter().any(|d| d.id == c && d.kind == CategoryKind::Exclusive);

    // Lowest precedence first: places, phone, computer, your blocks, sleep.
    for e in place_visits(input.events) {
        if let Some(c) = e.label.as_deref().and_then(|l| l.split_once('|')).map(|(_, c)| c) {
            if exclusive(&p, c) {
                let i = input.events.iter().position(|x| std::ptr::eq(x, e)).unwrap_or(0);
                let code = p.idx(c);
                paint(&mut p, e.start, e.end, code, Owner::Event(i));
            }
        }
    }
    // Phone app time (iPhone Screen Time data the Mac reads), then TV app time (Android TV's
    // usage log), both under the computer's.
    for (i, e) in input.events.iter().enumerate().filter(|(_, e)| e.kind == "phone.app").chain(input.events.iter().enumerate().filter(|(_, e)| e.kind == "tv.app")) {
        if let Some(c) = e.label.as_deref().and_then(|l| l.split_once('|')).map(|(_, c)| c) {
            if exclusive(&p, c) {
                let code = p.idx(c);
                paint(&mut p, e.start, e.end, code, Owner::Event(i));
            }
        }
    }
    for (i, l) in input.windows.iter().enumerate() {
        let code = p.window_code(&l.label.category);
        paint(&mut p, l.window.start, l.window.end, code, Owner::Window(i));
    }
    for (i, o) in input.added.iter().enumerate() {
        if exclusive(&p, &o.category) {
            let code = p.idx(&o.category);
            paint(&mut p, o.start, o.end, code, Owner::Added(i));
        }
    }
    let sleep = sleep_spans(input);
    let sleep_code = p.idx(cat::SLEEP);
    for (k, s) in sleep.iter().enumerate() {
        paint(&mut p, s.start, s.end, sleep_code, Owner::Sleep(k));
    }
    let elapsed_end = p.elapsed_end;
    paint(&mut p, elapsed_end, input.end, FUTURE, Owner::None);
    p.sleep = sleep;
    p
}

/// Who holds each second of an overlay (Move, People): the earliest span covering it, never
/// during sleep, never in the future.
fn overlay_owners(p: &Painted, input: &DayInput, spans: &[(Owner, Segment)]) -> Vec<Owner> {
    let sleep_code = p.idx(cat::SLEEP);
    let mut on = vec![Owner::None; p.len_s];
    for (who, s) in spans {
        let a = ((s.start.max(input.start) - input.start) / 1000).max(0) as usize;
        let b = ((s.end.min(p.elapsed_end) - input.start) / 1000).max(0) as usize;
        for x in a..b.min(p.len_s) {
            if on[x] == Owner::None && p.secs[x] != sleep_code {
                on[x] = *who;
            }
        }
    }
    on
}

/// Builds one day.
pub fn build(input: &DayInput) -> Day {
    let p = paint_day(input);
    let len_s = p.len_s;
    let cats = &p.cats;
    let secs = &p.secs;
    let sleep = &p.sleep;
    let elapsed_end = p.elapsed_end;
    let idx = |id: &str| p.idx(id);

    // Ribbon: runs of the same code.
    let mut ribbon: Vec<Segment> = Vec::new();
    let mut i = 0;
    while i < len_s {
        let code = secs[i];
        let mut j = i;
        while j < len_s && secs[j] == code {
            j += 1;
        }
        if code != FUTURE {
            let c = cats[code as usize];
            let (s, e) = (input.start + i as i64 * 1000, input.start + j as i64 * 1000);
            let estimated = c.id == cat::SLEEP && sleep.iter().any(|x| x.estimated && x.start < e && x.end > s);
            ribbon.push(Segment { start: s, end: e, category: c.id.clone(), label: c.name.clone(), estimated, detail: None, ..Default::default() });
        }
        i = j;
    }

    // Totals: exclusive from the seconds, overlays from their spans minus sleep.
    let mut counts = vec![0i64; cats.len()];
    for &c in secs.iter() {
        if c != FUTURE {
            counts[c as usize] += 1000;
        }
    }
    let mut totals: Vec<Total> = cats
        .iter()
        .enumerate()
        .filter(|(_, c)| c.kind == CategoryKind::Exclusive)
        .map(|(k, c)| Total { key: c.id.clone(), name: c.name.clone(), ms: counts[k], color: Some(c.color.clone()), overlay: false })
        .collect();
    let move_spans = overlay_spans(input, cat::MOVE);
    let people_spans = overlay_spans(input, cat::PEOPLE);
    for (c, spans) in [(cat::MOVE, &move_spans), (cat::PEOPLE, &people_spans)] {
        let ms = overlay_owners(&p, input, spans).iter().filter(|o| **o != Owner::None).count() as i64 * 1000;
        let def = cats.iter().find(|d| d.id == c);
        totals.push(Total { key: c.into(), name: def.map(|d| d.name.clone()).unwrap_or_else(|| c.into()), ms, color: def.map(|d| d.color.clone()), overlay: true });
    }
    // User overlay categories from manual blocks.
    for d in cats.iter().filter(|d| d.kind == CategoryKind::Overlay && d.id != cat::MOVE && d.id != cat::PEOPLE) {
        let ms: i64 = input.added.iter().filter(|o| o.category == d.id).map(|o| o.end.min(elapsed_end) - o.start.max(input.start)).filter(|m| *m > 0).sum();
        totals.push(Total { key: d.id.clone(), name: d.name.clone(), ms, color: Some(d.color.clone()), overlay: true });
    }

    // Projects: work time per project, from the Work seconds a window holds (so overlapping
    // windows never count twice, and the projects add up like `attribute`'s pieces do).
    let mut projects: Vec<Total> = Vec::new();
    let work = idx(cat::WORK);
    let mut held = vec![0i64; input.windows.len()];
    for (x, c) in secs.iter().enumerate() {
        if *c == work {
            if let Owner::Window(i) = p.owners[x] {
                held[i] += 1000;
            }
        }
    }
    for (l, &ms) in input.windows.iter().zip(held.iter()) {
        if ms <= 0 || l.label.category != cat::WORK {
            continue;
        }
        let name = l.label.project.clone().unwrap_or_else(|| "No project".into());
        match projects.iter_mut().find(|p| p.key == name) {
            Some(p) => p.ms += ms,
            None => projects.push(Total { key: name.clone(), name, ms, color: None, overlay: false }),
        }
    }
    projects.sort_by(|a, b| b.ms.cmp(&a.ms));

    // Cards: only windows inside the day.
    let inside: Vec<Labeled> = input
        .windows
        .iter()
        .filter(|l| l.window.end > input.start && l.window.start < input.end)
        .map(|l| {
            let mut l = l.clone();
            l.window.start = l.window.start.max(input.start);
            l.window.end = l.window.end.min(input.end);
            l
        })
        .collect();
    // TV time where the Mac shows nothing: cards of their own ("YouTube on TV"), and not away.
    let tv = tv_windows(input, &inside);
    let away_in: Vec<Away> = input
        .away
        .iter()
        .filter(|a| a.end > input.start && a.start < input.end)
        .flat_map(|a| minus(a.start.max(input.start), a.end.min(input.end), &tv.iter().map(|l| (l.window.start, l.window.end)).collect::<Vec<_>>()).into_iter().map(|(s, e)| Away { kind: a.kind.clone(), start: s, end: e }))
        .collect();
    let mut all = inside.clone();
    all.extend(tv);
    all.sort_by_key(|l| l.window.start);
    let mut cards = merge(&all, &away_in, input.policy);
    // TV stand-ins have no window to fix.
    for c in &mut cards {
        c.window_ids.retain(|id| *id > 0);
    }

    let spans = |v: &[(Owner, Segment)]| v.iter().map(|(_, s)| s.clone()).collect::<Vec<_>>();
    let lanes = lanes(input, sleep, &spans(&move_spans), &spans(&people_spans));
    let mut when: Vec<Conversation> = lanes.iter().filter(|l| l.id != "mac").flat_map(|l| conversations(&l.id, &l.segments, CONVERSATION_GAP)).collect();
    when.sort_by_key(|c| c.start);
    Day {
        start: input.start,
        end: input.end,
        length_ms: input.end - input.start,
        ribbon,
        lanes,
        totals,
        projects,
        cards,
        settling: input.now < input.end + 9 * HOUR,
        elapsed_ms: elapsed_end - input.start,
        when,
        steps: hour_steps(input),
        fresh: input.fresh.to_vec(),
    }
}

/// The day's hourly step counts, one per hour (the same hour sent twice counts once, at its
/// latest value).
fn hour_steps(input: &DayInput) -> Vec<HourSteps> {
    let mut by: std::collections::BTreeMap<i64, HourSteps> = std::collections::BTreeMap::new();
    for e in input.events.iter().filter(|e| e.kind == "health.steps" && e.start >= input.start && e.start < input.end) {
        let count = e.value.unwrap_or(0.0).round() as i64;
        if count > 0 {
            by.insert(e.start, HourSteps { start: e.start, end: e.end.max(e.start + HOUR), count });
        }
    }
    by.into_values().collect()
}

/// Every second behind the day's totals, handed back to what put it there: exclusive categories
/// from the painted seconds, Move and People from their spans (minus sleep), your own overlay
/// categories from the blocks you added. Only time in `[from, to)` counts, so a breakdown of part
/// of the day adds up too. Summed per category, the pieces equal `build(input).totals`.
pub fn attribute(input: &DayInput, from: i64, to: i64) -> Vec<Piece> {
    let p = paint_day(input);
    let mut out: Vec<Piece> = Vec::new();
    let mut at: std::collections::HashMap<(Owner, usize), usize> = std::collections::HashMap::new();
    let mut add = |who: Owner, c: usize, overlay: bool, s: i64, e: i64| match at.get(&(who, c)) {
        Some(&i) => {
            let x = &mut out[i];
            x.ms += e - s;
            x.first = x.first.min(s);
            x.last = x.last.max(e);
        }
        None => {
            let (label, detail) = describe(input, &p.sleep, who);
            at.insert((who, c), out.len());
            out.push(Piece { owner: who, category: p.cats[c].id.clone(), overlay, ms: e - s, first: s, last: e, label, detail });
        }
    };
    let t = |x: usize| input.start + x as i64 * 1000;
    let inside = |x: usize| t(x) >= from && t(x) < to;
    let untracked = p.idx(cat::UNTRACKED);
    for x in 0..p.len_s {
        let (code, who) = (p.secs[x], p.owners[x]);
        if code != FUTURE && (who != Owner::None || code == untracked) && inside(x) && p.cats[code as usize].kind == CategoryKind::Exclusive {
            add(who, code as usize, false, t(x), t(x) + 1000);
        }
    }
    for c in [cat::MOVE, cat::PEOPLE] {
        let Some(ci) = p.cats.iter().position(|d| d.id == c) else { continue };
        for (x, who) in overlay_owners(&p, input, &overlay_spans(input, c)).into_iter().enumerate() {
            if who != Owner::None && inside(x) {
                add(who, ci, true, t(x), t(x) + 1000);
            }
        }
    }
    for (ci, d) in p.cats.iter().enumerate().filter(|(_, d)| d.kind == CategoryKind::Overlay && d.id != cat::MOVE && d.id != cat::PEOPLE) {
        for (i, o) in input.added.iter().enumerate().filter(|(_, o)| o.category == d.id) {
            let (s, e) = (o.start.max(input.start).max(from), o.end.min(p.elapsed_end).min(to));
            if e > s {
                add(Owner::Added(i), ci, true, s, e);
            }
        }
    }
    out.sort_by(|a, b| b.ms.cmp(&a.ms));
    out
}

fn describe(input: &DayInput, sleep: &[Segment], who: Owner) -> (String, Option<String>) {
    match who {
        Owner::Window(i) => (input.windows[i].window.plain_label(), Some(input.windows[i].window.app_name.clone())),
        Owner::Event(i) => {
            let e = &input.events[i];
            (e.label.as_deref().map(|l| l.split('|').next().unwrap_or("").trim().to_string()).filter(|l| !l.is_empty()).unwrap_or_else(|| e.kind.clone()), e.source.clone())
        }
        Owner::Added(i) => (input.added[i].note.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Added by you".into()), Some("Added by you".into())),
        Owner::Sleep(k) => ("Sleep".into(), sleep.get(k).and_then(|s| s.detail.clone())),
        Owner::None => ("Nothing recorded".into(), None),
    }
}

/// `[s, e)` minus the given spans.
fn minus(s: i64, e: i64, cuts: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut out = vec![(s, e)];
    for &(a, b) in cuts {
        out = out.into_iter().flat_map(|(x, y)| if b <= x || a >= y { vec![(x, y)] } else { [(x, a.max(x)), (b.min(y), y)].into_iter().filter(|(p, q)| q > p).collect() }).collect();
    }
    out
}

/// TV app sessions as stand-in windows for the session cards, only where no Mac window is (the
/// Mac wins the overlap, as on the ribbon). Negative ids: nothing to fix on the Mac.
fn tv_windows(input: &DayInput, mac: &[Labeled]) -> Vec<Labeled> {
    let busy: Vec<(i64, i64)> = mac.iter().map(|l| (l.window.start, l.window.end)).collect();
    let mut out = Vec::new();
    for (k, e) in input.events.iter().filter(|e| e.kind == "tv.app").enumerate() {
        let (name, category) = e.label.as_deref().and_then(|l| l.split_once('|')).map(|(n, c)| (n.to_string(), c.to_string())).unwrap_or_else(|| ("TV".into(), cat::PLAY.into()));
        for (i, (s, t)) in minus(e.start.max(input.start), e.end.min(input.end), &busy).into_iter().enumerate() {
            out.push(Labeled {
                window: Window { id: -((k as i64) * 1000 + i as i64 + 1), device_id: e.device_id.clone(), bundle_id: e.source.clone().unwrap_or_default(), app_name: format!("{name} on TV"), title: None, domain: None, project: None, account: None, start: s, end: t, utc_offset_min: e.utc_offset_min, screen_text: None, private: false },
                label: Label { category: category.clone(), project: None, confidence: 1.0, source: Source::Catalog, why: "On the TV".into(), model: None, trace: Vec::new(), split: None },
            });
        }
    }
    out
}

/// Places is pulled from the app until it is reworked (Ayadi, 8 Dec: "places is all messed up.
/// retract it in the next release"; one day showed 188h of visits, overlapping visits each counting
/// in full). Off: no Places lane, and visits paint no time and appear in no breakdown. The iPhone
/// still records visits, so turning this back on shows them.
pub const PLACES_SHOWN: bool = false;

/// Visits worth showing: those with a place name. Older phone builds sent every visit as an
/// unnamed "Place", and a visit still going as a new copy every ten minutes (`<id>-open-<n>`);
/// the unnamed ones are left out and each visit counts once, at its latest end.
pub fn place_visits(events: &[Event]) -> Vec<&Event> {
    if PLACES_SHOWN { named_visits(events) } else { Vec::new() }
}

fn named_visits(events: &[Event]) -> Vec<&Event> {
    let mut out: Vec<&Event> = Vec::new();
    for e in events.iter().filter(|e| e.kind == "place.visit") {
        let named = e.label.as_deref().and_then(|l| l.split_once('|')).is_some_and(|(n, _)| !n.trim().is_empty() && n != "Place");
        if !named {
            continue;
        }
        let base = e.id.split("-open-").next().unwrap_or(&e.id);
        match out.iter_mut().find(|o| o.id.split("-open-").next().unwrap_or(&o.id) == base) {
            Some(o) if e.end > o.end => *o = e,
            Some(_) => {}
            None => out.push(e),
        }
    }
    out.sort_by_key(|e| e.start);
    out
}

fn clip(s: &Segment, input: &DayInput) -> Option<Segment> {
    let (a, b) = (s.start.max(input.start), s.end.min(input.end));
    (b > a).then(|| Segment { start: a, end: b, ..s.clone() })
}

fn lanes(input: &DayInput, sleep: &[Segment], moves: &[Segment], people: &[Segment]) -> Vec<Lane> {
    // Mac: windows merged by category, small gaps closed.
    let mut mac: Vec<Segment> = Vec::new();
    let mut ws: Vec<&Labeled> = input.windows.iter().collect();
    ws.sort_by_key(|l| l.window.start);
    for l in ws {
        let seg = Segment { start: l.window.start, end: l.window.end, category: l.label.category.clone(), label: l.window.plain_label(), estimated: false, detail: l.label.project.clone(), ..Default::default() };
        let Some(seg) = clip(&seg, input) else { continue };
        match mac.last_mut() {
            Some(m) if m.category == seg.category && seg.start - m.end < 2 * MINUTE => m.end = m.end.max(seg.end),
            _ => mac.push(seg),
        }
    }
    let ev = |kinds: &[&str], category: &dyn Fn(&Event) -> String| -> Vec<Segment> {
        input
            .events
            .iter()
            .filter(|e| kinds.contains(&e.kind.as_str()))
            .filter_map(|e| {
                let label = e.label.clone().map(|l| l.split('|').next().unwrap_or("").to_string()).unwrap_or_else(|| e.kind.clone());
                let detail = match (e.kind.as_str(), e.value) {
                    ("health.steps", Some(v)) => Some(format!("{} steps", v as i64)),
                    ("phone.usage", Some(v)) => Some(format!("≥{} min", v as i64)),
                    // The source is the Android package: no use to a reader.
                    ("tv.app", _) => None,
                    _ => e.source.clone(),
                };
                let end = if e.end > e.start { e.end } else { e.start + MINUTE };
                clip(&Segment { start: e.start, end, category: category(e), label, estimated: e.estimated, detail, ..Default::default() }, input)
            })
            .collect()
    };
    let mut iphone = ev(&["phone.app"], &|e| e.label.as_deref().and_then(|l| l.split_once('|')).map(|(_, c)| c.to_string()).unwrap_or_else(|| cat::OTHER.into()));
    iphone.extend(ev(&["phone.usage"], &|e| match e.label.as_deref().unwrap_or("").to_lowercase().as_str() {
        l if l.contains("product") || l.contains("work") || l.contains("developer") => cat::WORK.into(),
        l if l.contains("social") || l.contains("game") || l.contains("entertain") => cat::PLAY.into(),
        _ => cat::OTHER.into(),
    }));
    iphone.sort_by_key(|s| s.start);
    let mut tv = ev(&["tv.app"], &|e| e.label.as_deref().and_then(|l| l.split_once('|')).map(|(_, c)| c.to_string()).unwrap_or_else(|| cat::PLAY.into()));
    tv.sort_by_key(|s| s.start);
    let visits = place_visits(input.events);
    let places: Vec<Segment> = visits
        .iter()
        .filter_map(|e| {
            let (name, category) = e.label.as_deref()?.split_once('|')?;
            clip(&Segment { start: e.start, end: e.end, category: category.to_string(), label: name.to_string(), estimated: false, detail: None, ..Default::default() }, input)
        })
        .collect();
    let mut body: Vec<Segment> = sleep.iter().filter_map(|s| clip(s, input)).collect();
    body.extend(moves.iter().filter_map(|s| clip(s, input)));
    body.sort_by_key(|s| s.start);
    let people: Vec<Segment> = people.iter().filter_map(|s| clip(s, input)).collect();
    let mut out = vec![
        Lane { id: "mac".into(), name: "Mac".into(), segments: mac },
        Lane { id: "iphone".into(), name: "iPhone".into(), segments: iphone },
        Lane { id: "body".into(), name: "Body".into(), segments: body },
        Lane { id: "people".into(), name: "People".into(), segments: people },
    ];
    if PLACES_SHOWN {
        out.insert(2, Lane { id: "places".into(), name: "Places".into(), segments: places });
    }
    // Only for someone with a TV: the lane would be empty otherwise.
    if !tv.is_empty() {
        out.insert(2, Lane { id: "tv".into(), name: "TV".into(), segments: tv });
    }
    out
}

/// Spans of an overlay, with what made each: calls, the mic, meetings and workouts, windows you
/// labeled with the overlay itself, and blocks you added.
fn overlay_spans(input: &DayInput, which: &str) -> Vec<(Owner, Segment)> {
    let mut out: Vec<(Owner, Segment)> = Vec::new();
    for (i, e) in input.events.iter().enumerate() {
        let hit = match which {
            cat::MOVE => e.kind == "health.workout",
            // "phone.chat": a personal chat app in front on the iPhone (made when the day is read).
            _ => matches!(e.kind.as_str(), "call" | "mic.in_use" | "phone.chat") || (e.kind == "calendar.event" && e.value.unwrap_or(0.0) >= 2.0),
        };
        if hit && e.end > e.start {
            out.push((Owner::Event(i), Segment { start: e.start, end: e.end, category: which.into(), label: e.label.clone().unwrap_or_else(|| e.kind.clone()), estimated: false, detail: e.source.clone(), ..Default::default() }));
        }
    }
    for (i, l) in input.windows.iter().enumerate().filter(|(_, l)| l.label.category == which && l.window.end > l.window.start) {
        out.push((Owner::Window(i), Segment { start: l.window.start, end: l.window.end, category: which.into(), label: l.window.plain_label(), estimated: false, detail: Some(l.window.app_name.clone()), ..Default::default() }));
    }
    for (i, o) in input.added.iter().enumerate().filter(|(_, o)| o.category == which) {
        out.push((Owner::Added(i), Segment { start: o.start, end: o.end, category: which.into(), label: o.note.clone().unwrap_or_else(|| "Added by you".into()), estimated: false, detail: None, ..Default::default() }));
    }
    out.sort_by_key(|(_, s)| s.start);
    out
}

/// Awake stretches inside a night up to this long keep it one night.
const NIGHT_GAP: i64 = 90 * MINUTE;

/// Health's sleep samples joined into nights. A Watch writes a night as dozens of stage samples
/// (core, deep, REM) with Awake between them, which MyDay drops; read one by one, a night became
/// thirty fragments and a tap on it showed the first 20 minutes (a tester, Dec 7). A night runs from
/// its first sample to its last, across awakenings up to `NIGHT_GAP`, whichever app or device
/// wrote them; its detail says who wrote it and how long Health counts as asleep.
fn health_nights(events: &[Event]) -> Vec<Segment> {
    let mut samples: Vec<&Event> = events.iter().filter(|e| e.kind == "health.sleep" && e.end > e.start).collect();
    samples.sort_by_key(|e| e.start);
    let mut nights: Vec<(i64, i64, bool, Vec<String>, Vec<(i64, i64)>)> = Vec::new();
    for e in samples {
        match nights.last_mut() {
            Some(n) if e.start <= n.1 + NIGHT_GAP => {
                n.1 = n.1.max(e.end);
                n.2 &= e.estimated;
                n.4.push((e.start, e.end));
                if let Some(src) = e.source.as_ref().filter(|s| !n.3.contains(s)) {
                    n.3.push(src.clone());
                }
            }
            _ => nights.push((e.start, e.end, e.estimated, e.source.iter().cloned().collect(), vec![(e.start, e.end)])),
        }
    }
    nights
        .into_iter()
        .map(|(start, end, estimated, sources, parts)| {
            // Asleep: the samples' union (an iPhone's In Bed and a Watch's stages can overlap).
            let mut asleep = 0;
            let mut cur = (0i64, 0i64);
            for (a, b) in parts {
                if a > cur.1 {
                    asleep += cur.1 - cur.0;
                    cur = (a, b);
                } else {
                    cur.1 = cur.1.max(b);
                }
            }
            asleep += cur.1 - cur.0;
            let mins = asleep / MINUTE;
            let mut detail = format!("{}h {:02}m asleep", mins / 60, mins % 60);
            if !sources.is_empty() {
                detail = format!("{} · {detail}", sources.join(", "));
            }
            Segment { start, end, category: cat::SLEEP.into(), label: "Sleep".into(), estimated, detail: Some(detail), level: 4, ..Default::default() }
        })
        .collect()
}

/// Sleep from Health, or estimated from the longest stretch with no activity on any device
/// overnight (Q33) when Health has none for that night.
fn sleep_spans(input: &DayInput) -> Vec<Segment> {
    let mut out = health_nights(input.events);
    out.extend(input.added.iter().filter(|o| o.category == cat::SLEEP).map(|o| Segment { start: o.start, end: o.end, category: cat::SLEEP.into(), label: "Sleep".into(), estimated: false, detail: Some("Added by you".into()), ..Default::default() }));
    // Activity that says you were up, and which source saw it.
    let mut busy: Vec<(i64, i64, &str)> = input.windows.iter().map(|l| (l.window.start, l.window.end, source::MAC)).collect();
    busy.extend(input.events.iter().filter_map(|e| awake_source(e).map(|s| (e.start, e.end.max(e.start + MINUTE), s))));
    // With no activity from any device there is nothing to estimate from.
    if busy.is_empty() {
        return out;
    }
    busy.sort_by_key(|b| (b.0, b.1));
    // Two nights touch a day: the one ending this morning and the one starting tonight.
    for (ns, ne) in [(input.start - 4 * HOUR, input.start + 16 * HOUR), (input.start + 20 * HOUR, input.end + 16 * HOUR)] {
        if out.iter().any(|s| s.start < ne && s.end > ns) {
            continue;
        }
        let horizon = ne.min(input.now);
        if horizon <= ns {
            continue;
        }
        let near: Vec<(i64, i64, &str)> = busy.iter().copied().filter(|(s, e, _)| *e > ns && *s < horizon).collect();
        let mut best = (0i64, 0i64);
        let mut cur = ns;
        for (s, e) in near.iter().map(|(s, e, _)| (*s, *e)).chain(std::iter::once((horizon, horizon))) {
            if s > cur && s - cur > best.1 - best.0 {
                best = (cur, s);
            }
            cur = cur.max(e);
        }
        // Only a gap that is over (activity came back, or the night window ended) and long
        // enough counts; a gap still running now is not sleep yet.
        let ongoing = best.1 == horizon && horizon == input.now;
        // A gap from the start of the night window has no known bedtime: not sleep.
        let bedtime_known = best.0 > ns;
        if best.1 - best.0 >= 3 * HOUR && !ongoing && bedtime_known {
            // A source whose data stops before the wake may have seen you up earlier: the night
            // stands, but its end is provisional and the app says which device is behind.
            let behind: Vec<Behind> = input.fresh.iter().filter(|f| f.until < best.1 - BEHIND_GRACE).map(|f| Behind { device: f.source.clone(), since: f.until }).collect();
            let from: Vec<String> = [source::MAC, source::IPHONE, source::MOTION]
                .into_iter()
                .filter(|s| near.iter().any(|b| b.2 == *s) || input.fresh.iter().any(|f| f.source == *s))
                .filter(|s| !behind.iter().any(|b| b.device == *s))
                .map(String::from)
                .collect();
            // Each device's last use before bed and first use after: the night runs from the latest
            // last use to the earliest first use across them.
            let uses: Vec<DeviceUse> = [source::MAC, source::IPHONE, source::MOTION]
                .into_iter()
                .filter_map(|s| {
                    let last = near.iter().filter(|b| b.2 == s && b.1 <= best.0).map(|b| b.1).max();
                    let first = near.iter().filter(|b| b.2 == s && b.0 >= best.1).map(|b| b.0).min();
                    (last.is_some() || first.is_some()).then(|| DeviceUse { device: s.into(), last, first })
                })
                .collect();
            let mut seg = Segment {
                start: best.0,
                end: best.1,
                category: cat::SLEEP.into(),
                label: "Sleep".into(),
                estimated: true,
                detail: Some("Estimated from your first and last activity".into()),
                estimate_from: from,
                behind,
                uses,
                ..Default::default()
            };
            grade(&mut seg, !input.fresh.is_empty());
            out.push(seg);
        }
    }
    out.sort_by_key(|s| s.start);
    out
}

/// A step hour with fewer steps than this says nothing about being up: getting up in the night is
/// 20 to 50 steps (Dec 9: 49 and 26 steps in hours Health has as asleep), a morning hour is more.
const STEPS_AWAKE: f64 = 100.0;

/// Data that stops this little before an estimated wake does not make a source behind: the
/// iPhone's app time reaches the Mac in batches every few minutes.
const BEHIND_GRACE: i64 = 10 * MINUTE;

/// Which source an event says you were up on, for the sleep estimate; None for what says nothing
/// about being awake: sleep itself, places, an hour of a few steps.
fn awake_source(e: &Event) -> Option<&'static str> {
    match e.kind.as_str() {
        k if k.starts_with("health.sleep") => None,
        "place.visit" => None,
        "health.steps" => (e.value.unwrap_or(0.0) >= STEPS_AWAKE).then_some(source::MOTION),
        // The phone's own: moving (walking, a drive), MyDay on screen, Health's workouts and the like.
        "motion.active" | "phone.open" => Some(source::MOTION),
        k if k.starts_with("health.") => Some(source::MOTION),
        // App time on the iPhone, as the Mac reads it.
        k if k.starts_with("phone.") => Some(source::IPHONE),
        // Calls, the TV, the calendar: awake, but not one of the sources a night is named by.
        _ => Some("other"),
    }
}

/// On the iPhone: its own nights put into the Mac's day. The Mac's day is made from what had
/// reached the Mac by then, and the phone often knows more: a night Health wrote, or that it was
/// moving or open while the Mac slept (Dec 9: the Mac's day said 01:17 to 11:27 while the phone
/// held Garmin's night, 01:31 to 08:44, since 09:16). Health or a night you added on the phone
/// replaces an estimate of the Mac's; an estimate of the phone's (from its own motion, cut by the
/// Mac's and the iPhone's lanes) narrows the Mac's estimate to the time both were quiet, or stands
/// alone when the Mac had none. The Mac's Health nights are never touched. The body lane, the
/// ribbon and the Sleep and Untracked totals follow. Returns whether anything changed.
pub fn merge_own_sleep(day: &mut Day, own: &[Segment]) -> bool {
    let is_sleep = |s: &Segment| s.category == cat::SLEEP;
    let overlaps = |a: &Segment, b: &Segment| a.start < b.end && a.end > b.start;
    let body = day.lanes.iter().find(|l| l.id == "body").map(|l| l.segments.clone()).unwrap_or_default();
    let mac: Vec<Segment> = body.iter().filter(|s| is_sleep(s)).cloned().collect();
    // What the Mac saw in use: its windows and the iPhone's app time.
    let used: Vec<(i64, i64)> = day.lanes.iter().filter(|l| l.id == "mac" || l.id == "iphone").flat_map(|l| l.segments.iter().map(|s| (s.start, s.end))).collect();
    let mut nights = mac.clone();
    for o in own.iter().filter(|s| is_sleep(s)) {
        if nights.iter().any(|n| overlaps(n, o) && !n.estimated) {
            continue;
        }
        if !o.estimated {
            nights.retain(|n| !overlaps(n, o));
            nights.push(o.clone());
            continue;
        }
        let Some(piece) = minus(o.start, o.end, &used).into_iter().max_by_key(|(a, b)| b - a) else { continue };
        let m = nights.iter().position(|n| n.start < piece.1 && n.end > piece.0);
        let (a, b) = match m {
            Some(k) => (piece.0.max(nights[k].start), piece.1.min(nights[k].end)),
            None => piece,
        };
        if b - a < 3 * HOUR {
            continue;
        }
        let mut seg = Segment { start: a, end: b, ..o.clone() };
        let mut complete = o.level == 3;
        if let Some(k) = m {
            let n = nights.remove(k);
            complete |= n.level == 3;
            seg.uses = n.uses.iter().filter(|u| u.device != source::MOTION).chain(o.uses.iter().filter(|u| u.device == source::MOTION)).cloned().collect();
            seg.uses.sort_by_key(|u| [source::MAC, source::IPHONE, source::MOTION].iter().position(|s| *s == u.device));
            // The Mac knows its own and the iPhone's app time; the phone knows its own motion.
            seg.behind = n.behind.into_iter().filter(|x| x.device != source::MOTION).chain(o.behind.iter().filter(|x| x.device == source::MOTION).cloned()).collect();
            let from: Vec<&String> = n.estimate_from.iter().chain(o.estimate_from.iter()).collect();
            seg.estimate_from = [source::MAC, source::IPHONE, source::MOTION].into_iter().filter(|s| from.iter().any(|f| f.as_str() == *s)).map(String::from).collect();
        }
        seg.behind.retain(|x| x.since < b - BEHIND_GRACE);
        seg.estimate_from.retain(|s| !seg.behind.iter().any(|x| &x.device == s));
        grade(&mut seg, complete);
        nights.push(seg);
    }
    nights.sort_by_key(|s| s.start);
    if nights == mac {
        return false;
    }
    let shown: Vec<Segment> = nights.iter().filter_map(|s| {
        let (a, b) = (s.start.max(day.start), s.end.min(day.end));
        (b > a).then(|| Segment { start: a, end: b, ..s.clone() })
    }).collect();
    if let Some(lane) = day.lanes.iter_mut().find(|l| l.id == "body") {
        lane.segments.retain(|s| !is_sleep(s));
        lane.segments.extend(shown.iter().cloned());
        lane.segments.sort_by_key(|s| s.start);
    }
    repaint_sleep(day, &mac, &shown);
    true
}

/// The ribbon after the sleep moved from `old` to `new`: what was Sleep under an old night becomes
/// Untracked (the Mac had painted the night over it), then the new nights are painted over the rest,
/// up to the end of the elapsed day; the Sleep and Untracked totals are counted again from it.
fn repaint_sleep(day: &mut Day, old: &[Segment], new: &[Segment]) {
    let untracked_label = day.ribbon.iter().find(|r| r.category == cat::UNTRACKED).map(|r| r.label.clone()).unwrap_or_else(|| "Untracked".into());
    let sleep_label = day.ribbon.iter().find(|r| r.category == cat::SLEEP).map(|r| r.label.clone()).unwrap_or_else(|| "Sleep".into());
    let mut ribbon: Vec<Segment> = Vec::new();
    for r in std::mem::take(&mut day.ribbon) {
        if r.category != cat::SLEEP {
            ribbon.push(r);
            continue;
        }
        // Cut the old nights out of a Sleep run; those parts go untracked.
        let cuts: Vec<(i64, i64)> = old.iter().map(|o| (o.start, o.end)).collect();
        let kept = minus(r.start, r.end, &cuts);
        let mut at = r.start;
        for (a, b) in kept.into_iter().chain(std::iter::once((r.end, r.end))) {
            if a > at {
                ribbon.push(Segment { start: at, end: a, category: cat::UNTRACKED.into(), label: untracked_label.clone(), ..Default::default() });
            }
            if b > a {
                ribbon.push(Segment { start: a, end: b, ..r.clone() });
            }
            at = at.max(b);
        }
    }
    let elapsed_end = day.start + day.elapsed_ms;
    for n in new {
        let (a, b) = (n.start.max(day.start), n.end.min(elapsed_end));
        if b <= a {
            continue;
        }
        let mut next: Vec<Segment> = Vec::new();
        for r in ribbon {
            for (x, y) in minus(r.start, r.end, &[(a, b)]) {
                next.push(Segment { start: x, end: y, ..r.clone() });
            }
        }
        next.push(Segment { start: a, end: b, category: cat::SLEEP.into(), label: sleep_label.clone(), estimated: n.estimated, ..Default::default() });
        ribbon = next;
    }
    ribbon.sort_by_key(|r| r.start);
    // Neighbours of one kind join again.
    let mut joined: Vec<Segment> = Vec::new();
    for r in ribbon {
        match joined.last_mut() {
            Some(l) if l.category == r.category && l.estimated == r.estimated && l.end == r.start => l.end = r.end,
            _ => joined.push(r),
        }
    }
    day.ribbon = joined;
    for key in [cat::SLEEP, cat::UNTRACKED] {
        let ms: i64 = day.ribbon.iter().filter(|r| r.category == key).map(|r| r.end - r.start).sum();
        if let Some(t) = day.totals.iter_mut().find(|t| t.key == key && !t.overlay) {
            t.ms = ms;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{builtin_categories, Label, Source, Window};

    // 2026-11-21 00:00 UTC, a day in UTC for simplicity.
    const D: i64 = 1_795_219_200_000;

    fn lw(start_h: f64, end_h: f64, c: &str, p: Option<&str>) -> Labeled {
        Labeled {
            window: Window { id: 1, bundle_id: "a".into(), app_name: "A".into(), start: D + (start_h * HOUR as f64) as i64, end: D + (end_h * HOUR as f64) as i64, ..Default::default() },
            label: Label { category: c.into(), project: p.map(Into::into), confidence: 0.9, source: Source::Rule, why: String::new(), model: None, trace: Vec::new(), split: None },
        }
    }

    fn day(windows: &[Labeled], events: &[Event], now: i64) -> Day {
        let cats = builtin_categories();
        let policy = Policy::default();
        build(&DayInput { start: D, end: D + 24 * HOUR, now, windows, away: &[], events, added: &[], categories: &cats, policy: &policy, fresh: &[] })
    }

    fn total(d: &Day, k: &str) -> i64 {
        d.totals.iter().find(|t| t.key == k).unwrap().ms
    }

    fn visit(id: &str, s: f64, e: f64, label: &str) -> Event {
        Event { id: id.into(), device_id: "p".into(), kind: "place.visit".into(), start: D + (s * HOUR as f64) as i64, end: D + (e * HOUR as f64) as i64, utc_offset_min: 0, zone: String::new(), value: None, label: Some(label.into()), source: None, estimated: false }
    }

    /// Today's WhatsApp on the Mac, as the People panel listed it: one row per piece.
    const WHATSAPP: [(&str, &str); 8] = [("12:28", "12:29"), ("12:30", "12:31"), ("12:33", "12:46"), ("12:55", "12:56"), ("12:57", "13:01"), ("13:01", "13:02"), ("13:24", "13:25"), ("13:29", "13:31")];

    fn at(hm: &str) -> i64 {
        let (h, m) = hm.split_once(':').unwrap();
        D + h.parse::<i64>().unwrap() * HOUR + m.parse::<i64>().unwrap() * MINUTE
    }

    fn seg(s: &str, e: &str, label: &str) -> Segment {
        Segment { start: at(s), end: at(e), category: cat::PEOPLE.into(), label: label.into(), estimated: false, detail: Some(label.into()), ..Default::default() }
    }

    fn chat(id: i64, s: &str, e: &str, app: &str, c: &str) -> Labeled {
        Labeled {
            window: Window { id, bundle_id: app.to_lowercase(), app_name: app.into(), title: Some(app.into()), start: at(s), end: at(e), ..Default::default() },
            label: Label { category: c.into(), project: None, confidence: 0.9, source: Source::Rule, why: String::new(), model: None, trace: Vec::new(), split: None },
        }
    }

    #[test]
    fn steps_come_per_hour_inside_the_day() {
        let st = |id: &str, h: i64, v: f64| Event { id: id.into(), kind: "health.steps".into(), start: D + h * HOUR, end: D + (h + 1) * HOUR, value: Some(v), ..Default::default() };
        let d = day(&[], &[st("a", -1, 300.0), st("b", 12, 1873.0), st("c", 13, 0.0), st("d", 9, 471.0)], D + 20 * HOUR);
        assert_eq!(d.steps.iter().map(|s| (s.start, s.count)).collect::<Vec<_>>(), vec![(D + 9 * HOUR, 471), (D + 12 * HOUR, 1873)]);
    }

    #[test]
    fn on_and_off_chatting_is_two_conversations() {
        let segs: Vec<Segment> = WHATSAPP.iter().map(|(s, e)| seg(s, e, "WhatsApp")).collect();
        let c = conversations("people", &segs, CONVERSATION_GAP);
        assert_eq!(c.iter().map(|c| (c.start, c.end)).collect::<Vec<_>>(), vec![(at("12:28"), at("13:02")), (at("13:24"), at("13:31"))]);
        assert_eq!((c[0].bursts.len(), c[1].bursts.len()), (6, 2));
        // Active time is the pieces, not the span: 1+1+13+1+4+1 and 1+2 minutes.
        assert_eq!((c[0].active_ms, c[1].active_ms), (21 * MINUTE, 3 * MINUTE));
        assert_eq!(c.iter().map(|c| c.active_ms).sum::<i64>(), segs.iter().map(|s| s.end - s.start).sum::<i64>());
        // Exactly the gap apart starts a new one; just under joins.
        let c = conversations("people", &[seg("10:00", "10:05", "WhatsApp"), seg("10:15", "10:16", "WhatsApp")], CONVERSATION_GAP);
        assert_eq!(c.len(), 2);
        let c = conversations("people", &[seg("10:00", "10:05", "WhatsApp"), seg("10:14", "10:16", "WhatsApp")], CONVERSATION_GAP);
        assert_eq!(c.len(), 1);
        // Overlapping pieces count once.
        let c = conversations("people", &[seg("10:00", "10:10", "WhatsApp"), seg("10:05", "10:12", "WhatsApp")], CONVERSATION_GAP);
        assert_eq!(c[0].active_ms, 12 * MINUTE);
    }

    #[test]
    fn something_else_between_breaks_a_conversation_only_when_it_is_long() {
        // Five minutes of Slack between two WhatsApp pieces: still one WhatsApp conversation.
        let c = conversations("people", &[seg("10:00", "10:02", "WhatsApp"), seg("10:03", "10:08", "Slack"), seg("10:09", "10:10", "WhatsApp")], CONVERSATION_GAP);
        let wa: Vec<_> = c.iter().filter(|c| c.label == "WhatsApp").collect();
        assert_eq!((wa.len(), wa[0].start, wa[0].end, wa[0].active_ms), (1, at("10:00"), at("10:10"), 3 * MINUTE));
        assert_eq!(c.iter().filter(|c| c.label == "Slack").count(), 1);
        // Twelve minutes of Slack in between: two.
        let c = conversations("people", &[seg("10:00", "10:02", "WhatsApp"), seg("10:02", "10:14", "Slack"), seg("10:14", "10:15", "WhatsApp")], CONVERSATION_GAP);
        assert_eq!(c.iter().filter(|c| c.label == "WhatsApp").count(), 2);
    }

    #[test]
    fn the_day_groups_its_when_rows_and_keeps_its_totals() {
        let mut ws: Vec<Labeled> = WHATSAPP.iter().enumerate().map(|(i, (s, e))| chat(i as i64 + 1, s, e, "WhatsApp", cat::PEOPLE)).collect();
        // Other work in the gaps does not split the chat.
        ws.push(chat(100, "12:46", "12:55", "Code", cat::WORK));
        ws.sort_by_key(|l| l.window.start);
        let d = day(&ws, &[], D + 30 * HOUR);
        let rows: Vec<_> = d.when.iter().filter(|c| c.category == cat::PEOPLE).collect();
        assert_eq!(rows.iter().map(|c| (c.start, c.end)).collect::<Vec<_>>(), vec![(at("12:28"), at("13:02")), (at("13:24"), at("13:31"))]);
        // The tile is still active time, and the rows add up to it.
        assert_eq!(total(&d, cat::PEOPLE), 24 * MINUTE);
        assert_eq!(rows.iter().map(|c| c.active_ms).sum::<i64>(), total(&d, cat::PEOPLE));
        // The Mac lane is not listed.
        assert!(d.when.iter().all(|c| c.lane != "mac"));
    }

    #[test]
    fn tv_time_is_play_and_has_its_own_lane() {
        let mut e = visit("tv:t:com.plexapp.android:1", 20.0, 22.0, "Plex|play");
        e.kind = "tv.app".into();
        e.source = Some("com.plexapp.android".into());
        let d = day(&[], &[e], D + 30 * HOUR);
        assert_eq!(total(&d, "play"), 2 * HOUR);
        let tv = d.lanes.iter().find(|l| l.id == "tv").unwrap();
        assert_eq!((tv.segments[0].label.as_str(), tv.segments[0].detail.clone()), ("Plex", None));
        // No TV, no lane.
        assert!(day(&[], &[], D + 30 * HOUR).lanes.iter().all(|l| l.id != "tv"));
    }

    #[test]
    fn tv_time_is_a_card_and_not_away() {
        let mut e = visit("tv:t:com.google.android.youtube.tv:1", 20.0, 21.0, "YouTube|play");
        e.kind = "tv.app".into();
        e.source = Some("com.google.android.youtube.tv".into());
        let cats = builtin_categories();
        let policy = Policy::default();
        let away = [Away { kind: "idle".into(), start: D + 19 * HOUR, end: D + 22 * HOUR }];
        let d = build(&DayInput { start: D, end: D + 24 * HOUR, now: D + 30 * HOUR, windows: &[], away: &away, events: &[e], added: &[], categories: &cats, policy: &policy, fresh: &[] });
        let tv: Vec<_> = d.cards.iter().filter(|c| c.top.iter().any(|t| t.app == "YouTube on TV")).collect();
        assert_eq!(tv.len(), 1);
        assert_eq!((tv[0].start, tv[0].end, tv[0].category.as_str()), (D + 20 * HOUR, D + 21 * HOUR, "play"));
        assert!(tv[0].window_ids.is_empty());
        // The away hour before and after stays away; nothing away overlaps the TV hour.
        assert!(d.cards.iter().filter(|c| c.top.is_empty()).all(|c| c.end <= D + 20 * HOUR || c.start >= D + 21 * HOUR));
    }

    #[test]
    fn mac_activity_owns_its_card_while_the_tv_runs() {
        // YouTube on the TV 14:00 to 16:00, the Mac working 14:30 to 15:30 (Claude, then Chrome).
        let mut e = visit("tv:t:com.google.android.youtube.tv:1", 14.0, 16.0, "YouTube|play");
        e.kind = "tv.app".into();
        e.source = Some("com.google.android.youtube.tv".into());
        let mut claude = lw(14.5, 15.0, "work", Some("MyDay"));
        claude.window.id = 7;
        claude.window.app_name = "Claude".into();
        claude.window.bundle_id = "com.anthropic.claudefordesktop".into();
        claude.window.title = Some("Thread: Prep the Mi Casa trip".into());
        let mut chrome = lw(15.0, 15.5, "work", Some("MyDay"));
        chrome.window.id = 8;
        chrome.window.app_name = "Chrome".into();
        chrome.window.bundle_id = "com.google.Chrome".into();
        let d = day(&[claude, chrome], &[e], D + 30 * HOUR);
        let mac = d.cards.iter().find(|c| c.window_ids.contains(&7)).unwrap();
        assert!(mac.top.iter().all(|t| !t.app.ends_with(" on TV")), "{mac:#?}");
        assert!(!mac.name.contains("TV") && !mac.name.contains("YouTube"), "{}", mac.name);
        assert_ne!(mac.category, "play");
        // The TV keeps its lane and its Play time on the ribbon outside the Mac's hour.
        assert!(d.lanes.iter().any(|l| l.id == "tv"));
        assert_eq!(total(&d, "play"), HOUR);
    }

    #[test]
    fn youtube_on_tv_is_sure_play() {
        let mut e = visit("tv:t:com.google.android.youtube.tv:1", 20.0, 21.0, "YouTube|play");
        e.kind = "tv.app".into();
        e.source = Some("com.google.android.youtube.tv".into());
        let d = day(&[], &[e], D + 30 * HOUR);
        let c = d.cards.iter().find(|c| c.top.iter().any(|t| t.app == "YouTube on TV")).unwrap();
        assert_eq!(c.category, "play");
        assert!(c.confidence >= crate::model::Label::SURE && c.unsure_ms == 0, "{c:#?}");
    }

    #[test]
    fn places_show_named_visits_once() {
        let ev = vec![
            visit("p:visit-1", 1.0, 12.0, "Place|other"),
            visit("p:visit-2-open-1", 13.0, 13.5, "Café Lomi|other"),
            visit("p:visit-2-open-2", 13.0, 15.0, "Café Lomi|other"),
            visit("p:visit-3", 16.0, 18.0, "Home|other"),
        ];
        let got: Vec<(&str, i64)> = named_visits(&ev).iter().map(|e| (e.label.as_deref().unwrap().split('|').next().unwrap(), e.end - e.start)).collect();
        assert_eq!(got, vec![("Café Lomi", 2 * HOUR), ("Home", 2 * HOUR)]);
        let d = day(&[], &ev, D + 30 * HOUR);
        let lane = d.lanes.iter().find(|l| l.id == "places");
        if PLACES_SHOWN {
            assert_eq!(lane.unwrap().segments.len(), 2);
        } else {
            assert!(lane.is_none(), "Places is pulled: no lane");
            assert!(!d.totals.iter().any(|t| t.key == "other" && t.ms > 0), "visits paint no time: {:?}", d.totals);
        }
    }

    #[test]
    fn exclusive_totals_add_up_to_the_day() {
        let w = vec![lw(9.0, 12.0, "work", Some("Myday")), lw(13.0, 14.0, "play", None), lw(-2.0, 0.5, "work", Some("Myday"))];
        let d = day(&w, &[], D + 30 * HOUR);
        let sum: i64 = d.totals.iter().filter(|t| !t.overlay).map(|t| t.ms).sum();
        assert_eq!(sum, 24 * HOUR);
        assert_eq!(total(&d, "work"), (3.5 * HOUR as f64) as i64);
        assert_eq!(d.projects[0].name, "Myday");
        assert_eq!(d.projects[0].ms, (3.5 * HOUR as f64) as i64);
    }

    #[test]
    fn a_window_labeled_with_an_overlay_still_adds_up() {
        // People is an overlay: a window labeled People is Play underneath, and People on top.
        let mut walk = lw(15.0, 15.5, "move", None);
        walk.window.id = 9;
        let w = vec![lw(9.0, 12.0, "work", Some("Myday")), lw(13.0, 14.0, "people", None), walk];
        let d = day(&w, &[], D + 20 * HOUR);
        let sum: i64 = d.totals.iter().filter(|t| !t.overlay).map(|t| t.ms).sum();
        assert_eq!(sum, d.elapsed_ms);
        assert_eq!((total(&d, "play"), total(&d, "people"), total(&d, "work")), (HOUR, HOUR, 3 * HOUR));
        // Any other overlay on a window is Other underneath.
        assert_eq!(total(&d, "other"), 30 * MINUTE);
        assert!(d.ribbon.iter().all(|s| s.category != "people" && s.category != "move"), "{:?}", d.ribbon);
    }

    #[test]
    fn sleep_across_midnight_is_split_and_beats_the_computer() {
        let sleep = Event { id: "s".into(), kind: "health.sleep".into(), start: D - 2 * HOUR, end: D + 7 * HOUR, ..Default::default() };
        let w = vec![lw(6.5, 8.0, "work", None)];
        let d = day(&w, &[sleep], D + 30 * HOUR);
        assert_eq!(total(&d, "sleep"), 7 * HOUR);
        assert_eq!(total(&d, "work"), HOUR);
        assert!(!d.ribbon[0].estimated);
    }

    #[test]
    fn a_watch_night_in_stages_is_one_night() {
        // Core, deep and REM samples with short awakenings between them, as a Watch writes them.
        let st = |id: &str, a: f64, b: f64| Event { id: id.into(), kind: "health.sleep".into(), start: D + (a * HOUR as f64) as i64, end: D + (b * HOUR as f64) as i64, source: Some("Mohamed's Apple Watch".into()), ..Default::default() };
        let ev = vec![st("1", 2.35, 2.72), st("2", 2.75, 4.0), st("3", 4.1, 7.0), st("4", 7.5, 11.0), st("5", 11.05, 11.23)];
        let d = day(&[], &ev, D + 30 * HOUR);
        let body: Vec<_> = d.lanes.iter().find(|l| l.id == "body").unwrap().segments.iter().filter(|s| s.category == "sleep").collect();
        assert_eq!(body.len(), 1, "{body:?}");
        assert_eq!((body[0].start, body[0].end), (ev[0].start, ev[4].end));
        assert!(body[0].detail.as_deref().unwrap().starts_with("Mohamed's Apple Watch · 8h"), "{:?}", body[0].detail);
        // A nap hours later is its own night.
        let mut ev2 = ev.clone();
        ev2.push(st("nap", 15.0, 15.5));
        let d = day(&[], &ev2, D + 30 * HOUR);
        assert_eq!(d.lanes.iter().find(|l| l.id == "body").unwrap().segments.iter().filter(|s| s.category == "sleep").count(), 2);
    }

    #[test]
    fn sleep_is_estimated_without_health() {
        let w = vec![lw(-3.0, -1.0, "play", None), lw(7.5, 12.0, "work", None), lw(22.0, 23.5, "play", None)];
        let d = day(&w, &[], D + 40 * HOUR);
        assert_eq!(total(&d, "sleep"), (7.5 * HOUR as f64) as i64);
        assert!(d.ribbon.iter().any(|s| s.category == "sleep" && s.estimated));
    }

    #[test]
    fn a_late_night_and_a_noon_wake_up_is_still_sleep() {
        let w = vec![lw(-3.0, -1.0, "play", None), lw(2.0, 2.5, "work", None), lw(12.25, 14.0, "work", None)];
        let d = day(&w, &[], D + 15 * HOUR);
        assert_eq!(total(&d, "sleep"), (9.75 * HOUR as f64) as i64);
        // Still asleep now: not counted yet.
        let d = day(&[lw(2.0, 2.5, "work", None)], &[], D + 8 * HOUR);
        assert_eq!(total(&d, "sleep"), 0);
    }

    fn h(x: f64) -> i64 {
        D + (x * HOUR as f64) as i64
    }

    fn ev(id: &str, kind: &str, a: f64, b: f64, value: Option<f64>) -> Event {
        Event { id: id.into(), kind: kind.into(), start: h(a), end: h(b), value, ..Default::default() }
    }

    fn day_fresh(windows: &[Labeled], events: &[Event], now: i64, fresh: &[Fresh]) -> Day {
        let cats = builtin_categories();
        let policy = Policy::default();
        build(&DayInput { start: D, end: D + 24 * HOUR, now, windows, away: &[], events, added: &[], categories: &cats, policy: &policy, fresh })
    }

    fn night(d: &Day) -> Segment {
        let s: Vec<_> = d.lanes.iter().find(|l| l.id == "body").unwrap().segments.iter().filter(|s| s.category == "sleep").cloned().collect();
        assert_eq!(s.len(), 1, "{s:#?}");
        s[0].clone()
    }

    /// Dec 9: the Mac in use to 01:17 and again from 11:27, asleep between.
    fn dec9_mac() -> Vec<Labeled> {
        vec![lw(-3.0, 1.2833, "play", None), lw(11.45, 12.0, "work", None)]
    }

    #[test]
    fn the_phone_moving_at_eight_ends_the_night_though_the_mac_slept_to_eleven() {
        let d = day(&dec9_mac(), &[ev("m", "motion.active", 8.0, 8.1, None)], D + 13 * HOUR);
        let n = night(&d);
        assert_eq!((n.start, n.end), (h(1.2833), h(8.0)));
        assert!(n.estimated);
        // Bed at the Mac's last use, up at the iPhone's first: two devices, level 2.
        let mac = n.uses.iter().find(|u| u.device == "mac").unwrap();
        let motion = n.uses.iter().find(|u| u.device == "motion").unwrap();
        assert_eq!((mac.last, motion.first), (Some(h(1.2833)), Some(h(8.0))));
        assert_eq!(n.level, 2);
        assert!(!n.doubtful);
        // MyDay opened on the phone counts the same.
        let d = day(&dec9_mac(), &[ev("o", "phone.open", 7.5, 7.6, None)], D + 13 * HOUR);
        assert_eq!(night(&d).end, h(7.5));
    }

    #[test]
    fn a_few_steps_in_the_night_do_not_wake_you_and_a_morning_hour_does() {
        // Dec 9's step hours: 49 and 26 while Health had you asleep, 649 at nine.
        let steps = [ev("a", "health.steps", 1.0, 2.0, Some(49.0)), ev("b", "health.steps", 2.0, 3.0, Some(26.0)), ev("c", "health.steps", 9.0, 10.0, Some(649.0))];
        let d = day(&dec9_mac(), &steps, D + 13 * HOUR);
        assert_eq!((night(&d).start, night(&d).end), (h(1.2833), h(9.0)));
    }

    #[test]
    fn the_phone_alone_estimates_a_night() {
        // No Mac at all: the phone moving in the evening and again in the morning.
        let ev = [ev("e", "motion.active", -1.5, -1.0, None), ev("m", "motion.active", 7.0, 7.2, None)];
        let n = night(&day(&[], &ev, D + 13 * HOUR));
        // From 23:00 the evening before, shown from midnight in this day.
        assert_eq!((n.start, n.end), (D, h(7.0)));
        assert_eq!(n.level, 1);
        assert_eq!(n.estimate_from, vec!["motion".to_string()]);
    }

    #[test]
    fn a_device_behind_makes_the_end_provisional_and_a_long_night_doubtful() {
        // The Mac knows itself up to now; the iPhone's app time only reached it up to 01:10.
        let fresh = [Fresh { source: "mac".into(), until: h(13.0) }, Fresh { source: "iphone".into(), until: h(1.1667) }];
        let n = night(&day_fresh(&dec9_mac(), &[], D + 13 * HOUR, &fresh));
        assert_eq!((n.start, n.end), (h(1.2833), h(11.45)));
        assert_eq!(n.behind, vec![Behind { device: "iphone".into(), since: h(1.1667) }]);
        assert_eq!(n.estimate_from, vec!["mac".to_string()]);
        assert_ne!(n.level, 3);
        // 10h 10m: more likely missing data than sleep.
        assert!(n.doubtful);
    }

    #[test]
    fn every_device_in_past_the_wake_is_a_complete_estimate() {
        let fresh = [Fresh { source: "mac".into(), until: h(13.0) }, Fresh { source: "motion".into(), until: h(12.0) }];
        let n = night(&day_fresh(&dec9_mac(), &[ev("m", "motion.active", 8.0, 8.1, None)], D + 13 * HOUR, &fresh));
        assert!(n.behind.is_empty());
        assert_eq!(n.level, 3);
        assert_eq!(n.estimate_from, vec!["mac".to_string(), "motion".to_string()]);
    }

    #[test]
    fn health_nights_are_level_four() {
        let n = night(&day(&[], &[ev("s", "health.sleep", 1.5, 8.7, None)], D + 13 * HOUR));
        assert_eq!((n.level, n.estimated), (4, false));
    }

    #[test]
    fn the_phones_health_night_replaces_the_macs_estimate() {
        // The Mac's day from before the phone's files came: 01:17 to 11:27, estimated.
        let mut mac = day(&dec9_mac(), &[], D + 13 * HOUR);
        // The ribbon counts whole seconds.
        let near = |a: i64, b: i64| (a - b).abs() <= 2000;
        assert!(near(total(&mac, "sleep"), h(11.45) - h(1.2833)));
        // The phone's own: Garmin's night, 01:31 to 08:44.
        let own = night(&day(&[], &[ev("s", "health.sleep", 1.5167, 8.7333, None)], D + 13 * HOUR));
        assert!(merge_own_sleep(&mut mac, &[own.clone()]));
        let n = night(&mac);
        assert_eq!((n.start, n.end, n.level), (own.start, own.end, 4));
        assert!(near(total(&mac, "sleep"), own.end - own.start), "{}", total(&mac, "sleep"));
        // The hours the estimate had over it are untracked again, and the day still adds up.
        let sum: i64 = mac.totals.iter().filter(|t| !t.overlay).map(|t| t.ms).sum();
        assert_eq!(sum, mac.elapsed_ms);
        assert!(mac.ribbon.iter().any(|r| r.category == "sleep" && !r.estimated && r.start == own.start));
        // A second merge changes nothing.
        assert!(!merge_own_sleep(&mut mac, &[own]));
    }

    #[test]
    fn the_phones_estimate_narrows_the_macs_to_when_both_were_quiet() {
        let mut mac = day(&dec9_mac(), &[], D + 13 * HOUR);
        // The phone moved in the evening and at 08:00; it cannot see the Mac's 01:17.
        let own = night(&day(&[], &[ev("e", "motion.active", -1.5, -1.0, None), ev("m", "motion.active", 8.0, 8.1, None)], D + 13 * HOUR));
        assert!(merge_own_sleep(&mut mac, &[own]));
        let n = night(&mac);
        assert_eq!((n.start, n.end), (h(1.2833), h(8.0)));
        assert!(n.estimated && !n.doubtful);
        assert!(n.uses.iter().any(|u| u.device == "mac") && n.uses.iter().any(|u| u.device == "motion"));
        let sum: i64 = mac.totals.iter().filter(|t| !t.overlay).map(|t| t.ms).sum();
        assert_eq!(sum, mac.elapsed_ms);
    }

    #[test]
    fn the_macs_health_night_is_never_replaced() {
        let mut mac = day(&[], &[ev("s", "health.sleep", 1.5, 8.7, None)], D + 13 * HOUR);
        let own = night(&day(&[], &[ev("e", "motion.active", -1.5, -1.0, None), ev("m", "motion.active", 8.0, 8.1, None)], D + 13 * HOUR));
        assert!(!merge_own_sleep(&mut mac, &[own]));
    }

    #[test]
    fn the_future_is_not_untracked() {
        let d = day(&[lw(9.0, 10.0, "work", None)], &[], D + 12 * HOUR);
        let sum: i64 = d.totals.iter().filter(|t| !t.overlay).map(|t| t.ms).sum();
        assert_eq!(sum, 12 * HOUR);
        assert_eq!(d.elapsed_ms, 12 * HOUR);
        assert!(d.settling);
    }

    #[test]
    fn overlays_ride_on_top_but_not_on_sleep() {
        let walk = Event { id: "w".into(), kind: "health.workout".into(), start: D + 9 * HOUR, end: D + 10 * HOUR, label: Some("Walking".into()), ..Default::default() };
        let call = Event { id: "c".into(), kind: "call".into(), start: D + 3 * HOUR, end: D + 4 * HOUR, ..Default::default() };
        let sleep = Event { id: "s".into(), kind: "health.sleep".into(), start: D, end: D + 7 * HOUR, ..Default::default() };
        let d = day(&[lw(9.0, 11.0, "work", None)], &[walk, call, sleep], D + 30 * HOUR);
        assert_eq!(total(&d, "move"), HOUR);
        assert_eq!(total(&d, "people"), 0);
        assert_eq!(total(&d, "work"), 2 * HOUR);
    }

    #[test]
    fn a_call_heard_on_the_mic_is_people_whatever_app_is_in_front() {
        // A 54-minute call shared from a notes app: the notes are the window, the mic is the call.
        let mut keep = lw(13.0, 14.0, "work", None);
        keep.window.app_name = "Google Keep".into();
        (keep.window.start, keep.window.end) = (at("13:19"), at("14:13"));
        let mic = Event { id: "mac:mic:net.whatsapp.WhatsApp:1".into(), kind: "mic.in_use".into(), start: keep.window.start, end: keep.window.end, label: Some("WhatsApp call".into()), source: Some("WhatsApp".into()), ..Default::default() };
        let d = day(&[keep], &[mic], D + 20 * HOUR);
        assert_eq!(total(&d, "people"), 54 * MINUTE);
        assert_eq!(total(&d, "work"), 54 * MINUTE, "the window keeps its own category under the overlay");
    }

    #[test]
    fn pieces_add_up_to_every_total() {
        let mut chat = lw(15.0, 15.5, "other", None);
        chat.window.id = 2;
        let mut fixed = lw(16.0, 16.25, "people", None);
        fixed.window.id = 3;
        let w = vec![lw(9.0, 12.0, "work", Some("Myday")), lw(13.0, 14.0, "play", None), chat, fixed];
        let ev = vec![
            Event { id: "s".into(), kind: "health.sleep".into(), start: D - 2 * HOUR, end: D + 7 * HOUR, ..Default::default() },
            Event { id: "c".into(), kind: "call".into(), start: D + 11 * HOUR, end: D + 12 * HOUR + 30 * MINUTE, label: Some("FaceTime".into()), ..Default::default() },
            Event { id: "m".into(), kind: "call".into(), start: D + 6 * HOUR, end: D + 8 * HOUR, ..Default::default() },
            Event { id: "w".into(), kind: "health.workout".into(), start: D + 18 * HOUR, end: D + 19 * HOUR, label: Some("Walking".into()), ..Default::default() },
            Event { id: "p".into(), kind: "phone.app".into(), start: D + 13 * HOUR + 30 * MINUTE, end: D + 14 * HOUR + 30 * MINUTE, label: Some("Instagram|play".into()), ..Default::default() },
            visit("v", 18.0, 20.0, "Gym|other"),
        ];
        let cats = builtin_categories();
        let policy = Policy::default();
        let input = DayInput { start: D, end: D + 24 * HOUR, now: D + 21 * HOUR, windows: &w, away: &[], events: &ev, added: &[], categories: &cats, policy: &policy, fresh: &[] };
        let d = build(&input);
        let pieces = attribute(&input, D, D + 24 * HOUR);
        for t in &d.totals {
            let sum: i64 = pieces.iter().filter(|p| p.category == t.key).map(|p| p.ms).sum();
            assert_eq!(sum, t.ms, "{}", t.key);
        }
        // People: the call (minus nothing), the window you labeled People; not the call during sleep.
        assert_eq!(total(&d, "people"), HOUR + 30 * MINUTE + 15 * MINUTE + HOUR);
        let ppl: Vec<&Piece> = pieces.iter().filter(|p| p.category == "people").collect();
        assert!(ppl.iter().any(|p| p.owner == Owner::Window(3)));
        assert!(ppl.iter().any(|p| p.label == "FaceTime"));
        // Half an hour of the morning call is after waking up.
        assert_eq!(ppl.iter().find(|p| p.owner == Owner::Event(2)).map(|p| p.ms), Some(HOUR));
        // The phone shows only where the computer was not in use.
        assert_eq!(pieces.iter().find(|p| p.owner == Owner::Event(4)).map(|p| p.ms), Some(30 * MINUTE));
        // Part of the day.
        let am: i64 = attribute(&input, D + 9 * HOUR, D + 10 * HOUR).iter().filter(|p| p.category == "work").map(|p| p.ms).sum();
        assert_eq!(am, HOUR);
    }
}
