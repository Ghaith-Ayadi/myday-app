//! iPhone app time on the Mac, without Screen Time (spec section 3, needs Full Disk Access): macOS syncs
//! the iPhone's Biome "App.InFocus" stream to `~/Library/Biome/streams/restricted/App.InFocus/
//! remote/<device>/` (readable with Full Disk Access, about four weeks kept, synced within the
//! hour or so when the phone is unlocked on Wi-Fi). Each record is an app coming into or leaving
//! focus. We pair them into spans and store them as `phone.app` events, labeled by the catalog.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use myday_core::catalog::Catalog;
use myday_core::Event;
use rusqlite::Connection;

use crate::myday;

/// Seconds from 1970 to 2001 (Apple's reference date).
const APPLE_EPOCH: f64 = 978_307_200.0;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn stream_dir() -> PathBuf {
    home().join("Library/Biome/streams/restricted/App.InFocus/remote")
}

/// The Mac's own App.InFocus stream (history backfill).
pub(crate) fn local_dir() -> PathBuf {
    home().join("Library/Biome/streams/restricted/App.InFocus/local")
}

/// What reading the Mac's own stream looks like from here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LocalAccess {
    /// The folder is there and readable.
    Readable,
    /// Access is allowed (other protected folders open) but this Mac wrote no such stream.
    NoStream,
    /// Full Disk Access is missing.
    NeedsAccess,
}

pub fn local_access() -> LocalAccess {
    match std::fs::read_dir(local_dir()) {
        Ok(_) => LocalAccess::Readable,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // A missing folder is not a missing permission: ask another protected folder.
            if std::fs::read_dir(home().join("Library/Safari")).is_ok() {
                LocalAccess::NoStream
            } else {
                LocalAccess::NeedsAccess
            }
        }
        Err(_) => LocalAccess::NeedsAccess,
    }
}

/// Whether the backfill can run: Full Disk Access is on (the Mac's own stream may still be absent).
pub fn local_readable() -> bool {
    local_access() != LocalAccess::NeedsAccess
}

/// iPhones that sync Biome to this Mac (platform 2 in sync.db), as (device id, name).
pub fn iphones() -> Vec<String> {
    let db = home().join("Library/Biome/sync/sync.db");
    let Ok(c) = Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) else { return Vec::new() };
    c.prepare("SELECT device_identifier FROM DevicePeer WHERE platform = 2")
        .and_then(|mut s| s.query_map([], |r| r.get::<_, String>(0))?.collect())
        .unwrap_or_default()
}

/// Whether this process can read the stream (Full Disk Access).
pub fn readable() -> bool {
    std::fs::read_dir(stream_dir()).is_ok()
}

fn varint(b: &[u8], i: &mut usize) -> Option<u64> {
    let (mut r, mut s) = (0u64, 0);
    loop {
        let c = *b.get(*i)?;
        *i += 1;
        r |= ((c & 0x7f) as u64) << s;
        s += 7;
        if c < 0x80 {
            return Some(r);
        }
        if s > 63 {
            return None;
        }
    }
}

/// One App.InFocus record: (in focus?, unix ms, bundle id).
pub(crate) fn record(b: &[u8]) -> Option<(bool, i64, String)> {
    let (mut i, mut starting, mut at, mut bundle) = (0usize, None, None, None);
    while i < b.len() {
        let key = varint(b, &mut i)?;
        match key & 7 {
            0 => {
                let v = varint(b, &mut i)?;
                if key >> 3 == 3 {
                    starting = Some(v == 1);
                }
            }
            1 => {
                let v = f64::from_le_bytes(b.get(i..i.checked_add(8)?)?.try_into().ok()?);
                i += 8;
                if key >> 3 == 4 {
                    at = Some(((v + APPLE_EPOCH) * 1000.0) as i64);
                }
            }
            2 => {
                // A length read from the file: a damaged record can claim any size.
                let n = usize::try_from(varint(b, &mut i)?).ok()?;
                let end = i.checked_add(n)?;
                let v = b.get(i..end)?;
                i = end;
                if key >> 3 == 6 {
                    bundle = Some(String::from_utf8_lossy(v).into_owned());
                }
            }
            5 => i = i.checked_add(4)?,
            _ => return None,
        }
    }
    Some((starting?, at?, bundle?))
}

/// Every record in one SEGB file (version 2: 32-byte header, records, a trailer of 16-byte
/// entries read from the end: end offset, state, timestamp).
pub fn read_segb(path: &Path) -> Vec<(bool, i64, String)> {
    let Ok(d) = std::fs::read(path) else { return Vec::new() };
    if d.len() < 32 || &d[..4] != b"SEGB" {
        return Vec::new();
    }
    let n = u32::from_le_bytes(d[4..8].try_into().unwrap()) as usize;
    if n * 16 + 32 > d.len() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut start = 32usize;
    for k in 0..n {
        let e = &d[d.len() - 16 * (k + 1)..d.len() - 16 * k];
        let end = u32::from_le_bytes(e[0..4].try_into().unwrap()) as usize;
        let state = u32::from_le_bytes(e[4..8].try_into().unwrap());
        let stop = 32 + end;
        if stop > d.len() || start + 8 > stop {
            break;
        }
        if state == 1 {
            if let Some(r) = record(&d[start + 8..stop]) {
                out.push(r);
            }
        }
        start = 32 + end.div_ceil(4) * 4;
    }
    out
}

/// System surfaces that are not "using an app".
pub(crate) fn ignored(bundle: &str) -> bool {
    bundle.starts_with("com.apple.springboard") || matches!(bundle, "com.apple.SleepLockScreen" | "com.apple.control-center" | "com.apple.CarPlaySplashScreen" | "com.apple.webapp" | "com.apple.Spotlight" | "com.apple.InCallService")
}

/// The name an app the catalog does not know goes by: the last part of its bundle id.
fn bare_name(bundle: &str) -> String {
    let last = bundle.rsplit('.').next().unwrap_or(bundle);
    let mut c = last.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// An iPhone app's name and category, from its bundle id alone: the catalog's (a personal chat
/// app is Play, like its Mac windows, see `Entry::app_category`), else Unsorted.
pub(crate) fn name_of(bundle: &str, catalog: &Catalog) -> (String, String) {
    let w = myday_core::Window { bundle_id: bundle.to_string(), ..Default::default() };
    match catalog.lookup(&w) {
        Some(e) => (e.name.clone(), e.app_category().to_string()),
        // An iPhone app nothing knows is Unsorted, like a Mac window nothing explains.
        None => (bare_name(bundle), myday_core::model::cat::UNSORTED.into()),
    }
}

/// Brings the stored time of personal chat apps up to today's catalog: a row an import labeled
/// with the app's old default (Other), or, before the catalog knew the app, with its bare name,
/// becomes what `name_of` writes now. Returns how many rows changed.
///
/// Only a label an import itself wrote is replaced: a row that says anything else was changed by
/// someone and stays. An app one of your rules names is skipped whole, its rows are yours to
/// sort (`myday::phone_rule` reads them by that rule). Cheap and safe to run again: a second run
/// finds nothing.
pub fn relabel_chats(conn: &Connection, catalog: &Catalog, rules: &myday_core::rules::RuleSet) -> rusqlite::Result<usize> {
    let mut changed = 0;
    for e in catalog.entries().iter().filter(|e| e.is_chat_app()) {
        for bundle in &e.matcher.bundle_ids {
            let (name, category) = name_of(bundle, catalog);
            if name != e.name || myday::phone_rule(rules, bundle).is_some() {
                continue;
            }
            let bare = bare_name(bundle);
            changed += conn.execute(
                "UPDATE events SET label = ?1 WHERE kind = 'phone.app' AND source = ?2 AND label IS NOT ?1 AND label IN (?3, ?4, ?5)",
                rusqlite::params![format!("{name}|{category}"), bundle, format!("{}|{}", e.name, e.default), format!("{bare}|other"), format!("{bare}|unsorted")],
            )?;
        }
    }
    Ok(changed)
}

/// How far before the last import a file must have been written to be read again: the longest
/// span kept (6 h) and the hour of overlap `biome_since` already holds.
const SPAN_MARGIN_MS: i64 = 7 * 3_600_000;

/// Reads new iPhone app time since the last import into `phone.app` events. Returns how many
/// were added. The first run takes everything the stream still has (about four weeks).
pub fn import(conn: &Connection) -> rusqlite::Result<usize> {
    // Paused: nothing is read. What Biome holds about the paused span is cut out later anyway
    // (`myday::insert_event` skips paused time).
    if myday::paused_now(conn, crate::capture::now_ms()) {
        return Ok(0);
    }
    let since: i64 = myday::setting(conn, "biome_since").and_then(|s| s.parse().ok()).unwrap_or(0);
    let catalog = Catalog::shipped();
    // What earlier imports stored for chat apps follows the catalog of today.
    relabel_chats(conn, &catalog, &myday::rule_set(conn)?)?;
    let mut added = 0;
    let mut newest = since;
    for device in iphones() {
        let dir = stream_dir().join(&device);
        let Ok(list) = std::fs::read_dir(&dir) else { continue };
        // Only files written since a while before the last import: the stream keeps about four
        // weeks of files, and parsing all of them every two minutes kept the Mac busy for nothing
        // (a file is only appended to, then left alone). The margin covers an app opened in an
        // older file and closed in a newer one (spans over 6 h are dropped below anyway).
        let written_after = (since > 0).then(|| std::time::UNIX_EPOCH + std::time::Duration::from_millis((since - SPAN_MARGIN_MS).max(0) as u64));
        let mut files: Vec<PathBuf> = list
            .flatten()
            .filter(|e| e.metadata().is_ok_and(|m| m.is_file() && written_after.is_none_or(|after| m.modified().is_ok_and(|t| t >= after))))
            .map(|e| e.path())
            .collect();
        files.sort();
        let mut recs: Vec<(bool, i64, String)> = files.iter().flat_map(|f| read_segb(f)).collect();
        recs.sort_by_key(|r| r.1);
        let mut open: HashMap<String, i64> = HashMap::new();
        for (starting, at, bundle) in recs {
            if ignored(&bundle) {
                continue;
            }
            if starting {
                open.insert(bundle, at);
                continue;
            }
            let Some(start) = open.remove(&bundle) else { continue };
            // Overlapping "in focus" from another app ends this one too (a missing end record).
            if at <= start || at - start > 6 * 3_600_000 || at <= since {
                continue;
            }
            let (name, category) = name_of(&bundle, &catalog);
            let e = Event {
                id: format!("biome:{device}:{bundle}:{start}"),
                device_id: format!("iphone-biome-{}", &device[..8.min(device.len())]),
                kind: "phone.app".into(),
                start,
                end: at,
                utc_offset_min: myday::local_offset_min(start),
                zone: String::new(),
                value: None,
                label: Some(format!("{name}|{category}")),
                source: Some(bundle.clone()),
                estimated: false,
            };
            if myday::insert_event(conn, &e)? {
                added += 1;
            }
            newest = newest.max(at);
        }
    }
    if newest > since {
        // Keep an hour of overlap: records can arrive late and out of order.
        myday::set_setting(conn, "biome_since", &(newest - 3_600_000).to_string())?;
    }
    // Up to when the iPhone's app time is in, for the sleep estimate: the phone's last Biome sync
    // to this Mac. Use from before it may still be on its way (Dec 9: the Mac slept 01:17 to 11:27,
    // and the phone's morning only came at 11:27:53, when it woke).
    if let Some(at) = last_sync() {
        if myday::setting(conn, "biome_synced_at").and_then(|s| s.parse::<i64>().ok()) != Some(at) {
            myday::set_setting(conn, "biome_synced_at", &at.to_string())?;
        }
    }
    Ok(added)
}

/// When the iPhone last synced Biome to this Mac (sync.db DevicePeer), Unix ms.
pub fn last_sync() -> Option<i64> {
    let db = home().join("Library/Biome/sync/sync.db");
    let c = Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    c.query_row("SELECT MAX(last_sync_date) FROM DevicePeer WHERE platform = 2", [], |r| r.get::<_, Option<f64>>(0)).ok().flatten().map(|s| (s * 1000.0) as i64)
}

/// When the newest iPhone record on this Mac is from, for Sources. Records are only appended, so
/// the newest is in each device's most recently written file: only that one is read.
pub fn latest() -> Option<i64> {
    iphones()
        .iter()
        .filter_map(|d| std::fs::read_dir(stream_dir().join(d)).ok())
        .filter_map(|l| {
            l.flatten()
                .filter_map(|e| {
                    let m = e.metadata().ok().filter(|m| m.is_file())?;
                    Some((m.modified().ok()?, e.path()))
                })
                .max_by_key(|(t, _)| *t)
                .map(|(_, p)| p)
        })
        .flat_map(|f| read_segb(&f))
        .map(|r| r.1)
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_record_is_skipped_not_trusted() {
        // A text field that claims to be as long as the address space, then one that runs past the end.
        let mut huge = vec![0x32];
        huge.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]);
        huge.extend_from_slice(b"abc");
        assert_eq!(record(&huge), None);
        assert_eq!(record(&[0x18, 0x01, 0x32, 40, b'a', b'b']), None);
        // A number field cut off before its 8 bytes.
        assert_eq!(record(&[0x21, 1, 2, 3]), None);
    }

    #[test]
    fn a_chat_app_is_imported_as_play_and_the_rest_as_the_catalog_says() {
        let c = Catalog::shipped();
        let of = |b: &str| name_of(b, &c);
        // Every personal chat app, by its class: not WhatsApp alone.
        for (bundle, name) in [("net.whatsapp.WhatsApp", "WhatsApp"), ("net.whatsapp.WhatsAppSMB", "WhatsApp"), ("com.facebook.Messenger", "Messenger"), ("ph.telegra.Telegraph", "Telegram"), ("com.apple.MobileSMS", "Messages"), ("org.whispersystems.signal", "Signal"), ("com.tencent.xin", "WeChat")] {
            assert_eq!(of(bundle), (name.to_string(), "play".to_string()), "{bundle}");
        }
        assert_eq!(of("com.tinyspeck.chatlyio"), ("Slack".into(), "work".into()));
        assert_eq!(of("com.apple.mobilephone"), ("Phone".into(), "other".into()));
        assert_eq!(of("com.example.parcels"), ("Parcels".into(), "unsorted".into()));
    }

    #[test]
    fn stored_chat_rows_follow_the_catalog_and_yours_are_left_alone() {
        let conn = Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let c = Catalog::shipped();
        let mut n = 0;
        let mut row = |kind: &str, bundle: &str, label: &str| {
            n += 1;
            let e = Event { id: format!("biome:test:{bundle}:{n}"), device_id: "iphone-biome-test".into(), kind: kind.into(), start: n * 60_000, end: n * 60_000 + 30_000, label: Some(label.into()), source: Some(bundle.into()), ..Default::default() };
            assert!(myday::insert_event(&conn, &e).unwrap());
            e.id
        };
        // What earlier imports wrote: the catalog's old default, or the bare name of an app the
        // catalog did not know yet (as Other, later as Unsorted).
        let whatsapp = row("phone.app", "net.whatsapp.WhatsApp", "WhatsApp|other");
        let messenger = row("phone.app", "com.facebook.Messenger", "Messenger|other");
        let signal = row("phone.app", "org.whispersystems.signal", "Signal|unsorted");
        let wechat = row("phone.app", "com.tencent.xin", "Xin|other");
        // A label no import wrote was changed by someone: not ours to touch.
        let changed = row("phone.app", "ph.telegra.Telegraph", "Telegram|work");
        // Not chat apps, and not the iPhone's app time.
        let chrome = row("phone.app", "com.google.chrome.ios", "Chrome|other");
        let unknown = row("phone.app", "com.example.parcels", "Parcels|other");
        let tv = row("tv.app", "net.whatsapp.WhatsApp", "WhatsApp|other");
        let label = |id: &str| conn.query_row("SELECT label FROM events WHERE id = ?1", [id], |r| r.get::<_, String>(0)).unwrap();

        // Your rule names Messenger: its rows are skipped whole.
        let rule = myday::add_category_rule(&conn, &crate::rules::Conditions { app: Some("com.facebook.Messenger".into()), ..Default::default() }, "work", None, "Messenger is work").unwrap();
        assert_eq!(relabel_chats(&conn, &c, &myday::rule_set(&conn).unwrap()).unwrap(), 3);
        assert_eq!(label(&whatsapp), "WhatsApp|play");
        assert_eq!(label(&signal), "Signal|play");
        assert_eq!(label(&wechat), "WeChat|play");
        assert_eq!(label(&messenger), "Messenger|other");
        assert_eq!(label(&changed), "Telegram|work");
        assert_eq!(label(&chrome), "Chrome|other");
        assert_eq!(label(&unknown), "Parcels|other");
        assert_eq!(label(&tv), "WhatsApp|other");
        // Again: nothing left to do.
        assert_eq!(relabel_chats(&conn, &c, &myday::rule_set(&conn).unwrap()).unwrap(), 0);
        // The rule gone, Messenger follows the catalog like the others.
        myday::remove_category_rule(&conn, &rule).unwrap();
        assert_eq!(relabel_chats(&conn, &c, &myday::rule_set(&conn).unwrap()).unwrap(), 1);
        assert_eq!(label(&messenger), "Messenger|play");
    }

    #[test]
    fn decodes_a_record() {
        // field 3 = 1, field 4 = 816997870.5, field 6 = "com.burbn.instagram"
        let mut b = vec![0x18, 0x01, 0x21];
        b.extend_from_slice(&816_997_870.5f64.to_le_bytes());
        b.push(0x32);
        b.push(19);
        b.extend_from_slice(b"com.burbn.instagram");
        let (start, at, bundle) = record(&b).unwrap();
        assert!(start);
        assert_eq!(bundle, "com.burbn.instagram");
        assert_eq!(at, ((816_997_870.5 + APPLE_EPOCH) * 1000.0) as i64);
    }
}

#[cfg(test)]
mod real {
    /// `MYDAY_DB=<copy> cargo test real_relabel_chats -- --ignored --nocapture`: what bringing a
    /// real database's stored chat rows up to today's catalog changes. Writes to the copy.
    #[test]
    #[ignore]
    fn real_relabel_chats() {
        let conn = crate::store::open(std::path::Path::new(&std::env::var("MYDAY_DB").unwrap())).unwrap();
        let count = |conn: &rusqlite::Connection| -> Vec<(String, i64, f64)> {
            conn.prepare("SELECT label, COUNT(*), SUM(ended_at - started_at) / 3600000.0 FROM events WHERE kind = 'phone.app' AND source IN ('net.whatsapp.WhatsApp', 'net.whatsapp.WhatsAppSMB', 'com.facebook.Messenger', 'ph.telegra.Telegraph', 'com.apple.MobileSMS') GROUP BY label ORDER BY label")
                .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect())
                .unwrap()
        };
        println!("before {:?}", count(&conn));
        let n = super::relabel_chats(&conn, &myday_core::catalog::Catalog::shipped(), &crate::myday::rule_set(&conn).unwrap()).unwrap();
        println!("relabelled {n} rows");
        println!("after {:?}", count(&conn));
        println!("a second run changes {}", super::relabel_chats(&conn, &myday_core::catalog::Catalog::shipped(), &crate::myday::rule_set(&conn).unwrap()).unwrap());
    }

    /// `MYDAY_DB=<copy> cargo test real_biome -- --ignored --nocapture` (needs Full Disk Access).
    #[test]
    #[ignore]
    fn real_biome() {
        let conn = crate::store::open(std::path::Path::new(&std::env::var("MYDAY_DB").unwrap())).unwrap();
        println!("iphones {:?} readable {}", super::iphones(), super::readable());
        let n = super::import(&conn).unwrap();
        let latest = super::latest().unwrap_or(0);
        println!("added {n}, latest record {}", chrono::DateTime::from_timestamp_millis(latest).unwrap());
        let (s, e) = crate::myday::day_bounds("2026-11-21").unwrap();
        for ev in crate::myday::events(&conn, s, e).unwrap().iter().filter(|e| e.kind == "phone.app").take(6) {
            println!("{} {} min {:?}", chrono::DateTime::from_timestamp_millis(ev.start).unwrap(), (ev.end - ev.start) / 60_000, ev.label);
        }
        let v = crate::myday::build_day(&conn, "2026-11-21", crate::capture::now_ms()).unwrap();
        println!("totals {:?}", v.day.totals.iter().map(|t| (t.key.clone(), t.ms / 60_000)).collect::<Vec<_>>());
        println!("iphone lane {}", v.day.lanes.iter().find(|l| l.id == "iphone").map(|l| l.segments.len()).unwrap_or(0));
    }
}
