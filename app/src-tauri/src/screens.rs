//! Lite screenshots (spec section 7, Q14): a screenshot of the window in front every ~10 s while
//! you are at the Mac (the whole primary screen on Windows), its
//! text read with Apple Vision (the `myday-ocr` helper), the text kept with the window it belongs
//! to. Screenshots stay on this Mac, are kept 3 days and capped at 1 GB; the text read from them is
//! kept 30 days unless the person chooses otherwise (`screen_text_days`). Neither ever syncs.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use rusqlite::params;

use crate::capture::SharedStatus;
use crate::myday;

const EVERY: Duration = Duration::from_secs(10);
const OCR_EVERY_MS: i64 = 60_000;
const KEEP_MS: i64 = 3 * 24 * 3600 * 1000;
const CAP_BYTES: u64 = 1024 * 1024 * 1024;
/// How long the text read from screenshots is kept when the person has not chosen (the
/// `screen_text_days` setting; "0" keeps it for good). The pictures go after 3 days; the text is
/// whatever was on screen (messages, mail, codes), so it does not stay for ever either.
pub const TEXT_DAYS: i64 = 30;

pub fn dir(db_path: &Path) -> PathBuf {
    db_path.with_file_name("screens")
}

/// The OCR helper: next to the app's binary when bundled, in `binaries/` when developing.
pub fn helper() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bundled = exe.parent()?.join("myday-ocr");
    if bundled.exists() {
        return Some(bundled);
    }
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("binaries/myday-ocr-aarch64-apple-darwin");
    dev.exists().then_some(dev)
}

#[cfg(windows)]
pub fn can_capture() -> bool {
    true
}

#[cfg(windows)]
pub fn request_capture() -> bool {
    true
}

#[cfg(not(windows))]
pub fn can_capture() -> bool {
    helper().is_some_and(|h| Command::new(h).arg("--can-capture").status().is_ok_and(|s| s.success()))
}

#[cfg(not(windows))]
pub fn request_capture() -> bool {
    helper().is_some_and(|h| Command::new(h).arg("--request-capture").status().is_ok_and(|s| s.success()))
}


pub fn start(db_path: PathBuf, status: SharedStatus) {
    std::thread::Builder::new()
        .name("myday-screens".into())
        .spawn(move || {
            let mut last_ocr: (i64, i64) = (0, 0); // (window id, at)
            let mut allowed = (false, 0i64);
            let mut last_clean = 0i64;
            loop {
                std::thread::sleep(EVERY);
                let now = crate::capture::now_ms();
                let Ok(conn) = crate::store::open(&db_path) else { continue };
                // Old screenshots and old text go whether or not screenshots are being taken now.
                if now - last_clean > 10 * 60_000 {
                    last_clean = now;
                    clean(&conn, &dir(&db_path), now);
                }
                let paused = myday::setting(&conn, "paused_until").and_then(|v| v.parse::<i64>().ok()).is_some_and(|t| t > now);
                if paused || myday::setting(&conn, "screenshots").as_deref() == Some("off") {
                    continue;
                }
                let (active, locked, idle, private, bundle) = status.lock().map(|s| (s.active, s.locked, s.idle_secs, s.private, s.bundle_id.clone())).unwrap_or((false, true, 999.0, true, None));
                // A private browser window: no screenshot, no OCR.
                if !active || locked || idle > 60.0 || private {
                    continue;
                }
                if now - allowed.1 > 60_000 {
                    allowed = (can_capture(), now);
                }
                if !allowed.0 {
                    continue;
                }
                let day = myday::date_of(now);
                let folder = dir(&db_path).join(&day);
                let _ = std::fs::create_dir_all(&folder);
                let path = folder.join(format!("{now}.jpg"));
                // The window in front only, and only while the app being recorded is still in front.
                let Some(grab) = grab(&path, bundle.as_deref()) else { continue };
                // Retina captures are ~1 MB; 1600 px wide at quality 60 reads as well and is ~8x smaller.
                // The window may have turned private while the capture ran: drop it unread.
                // Or moved to a page or app that is not recorded (an excluded site): same.
                if status.lock().map(|s| s.private || !s.active || s.bundle_id != bundle).unwrap_or(true) {
                    let _ = std::fs::remove_file(&path);
                    continue;
                }
                // Already 1600 px at quality 60: the Mac's helper saves it that way, and so does Windows.
                let window_id: Option<i64> = conn.query_row("SELECT id FROM sessions WHERE ended_at >= ?1 ORDER BY id DESC LIMIT 1", [now - 15_000], |r| r.get(0)).ok();
                let due = window_id.is_some_and(|w| w != last_ocr.0) || now - last_ocr.1 >= OCR_EVERY_MS;
                let text = if due {
                    last_ocr = (window_id.unwrap_or(0), now);
                    read_text(&path, &grab)
                } else {
                    String::new()
                };
                let _ = conn.execute("INSERT INTO screen_text (at, window_id, path, text) VALUES (?1, ?2, ?3, ?4)", params![now, window_id, path.to_string_lossy(), text]);
            }
        })
        .ok();
}

/// The days text read from screenshots is kept: the person's choice, else `TEXT_DAYS`. None: for good.
pub fn text_days(conn: &rusqlite::Connection) -> Option<i64> {
    match myday::setting(conn, "screen_text_days").and_then(|v| v.trim().parse::<i64>().ok()) {
        Some(0) => None,
        Some(d) if d > 0 => Some(d),
        _ => Some(TEXT_DAYS),
    }
}

/// Deletes the text read from screenshots once it is older than `text_days`, and the rows that
/// hold neither text nor a picture any more (most rows: text is read about once a minute, a
/// picture is taken every 10 s). Returns the rows removed.
pub fn clean_text(conn: &rusqlite::Connection, now: i64) -> usize {
    let mut removed = conn.execute("DELETE FROM screen_text WHERE path IS NULL AND text = ''", []).unwrap_or(0);
    if let Some(days) = text_days(conn) {
        let before = now - days * 24 * 3600 * 1000;
        // A row that still has its picture keeps it; only the text is dropped (the picture's own
        // 3 days are over long before, unless the limit is set below that).
        removed += conn.execute("DELETE FROM screen_text WHERE at < ?1 AND path IS NULL", [before]).unwrap_or(0);
        let _ = conn.execute("UPDATE screen_text SET text = '' WHERE at < ?1 AND path IS NOT NULL AND text != ''", [before]);
    }
    removed
}

/// Deletes screenshots older than 3 days, then the oldest until under the cap, then text past its
/// own limit (see `clean_text`).
pub fn clean(conn: &rusqlite::Connection, root: &Path, now: i64) {
    let mut files: Vec<(PathBuf, i64, u64)> = Vec::new();
    if let Ok(days) = std::fs::read_dir(root) {
        for d in days.flatten() {
            if let Ok(list) = std::fs::read_dir(d.path()) {
                for f in list.flatten() {
                    let at = f.path().file_stem().and_then(|s| s.to_str()).map(|s| s.trim_end_matches("-t")).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
                    files.push((f.path(), at, f.metadata().map(|m| m.len()).unwrap_or(0)));
                }
            }
        }
    }
    files.sort_by_key(|f| f.1);
    let mut total: u64 = files.iter().map(|f| f.2).sum();
    // Oldest first, so what goes is always the oldest files: their rows are cleared in one
    // statement by time (indexed), not one full scan of the table per file by path.
    let mut gone_upto: Option<i64> = None;
    for (p, at, size) in files {
        if at < now - KEEP_MS || total > CAP_BYTES {
            let _ = std::fs::remove_file(&p);
            total = total.saturating_sub(size);
            gone_upto = Some(gone_upto.map_or(at, |g| g.max(at)));
        }
    }
    if let Some(upto) = gone_upto {
        let _ = conn.execute("UPDATE screen_text SET path = NULL WHERE at <= ?1 AND path IS NOT NULL", [upto]);
    }
    if let Ok(days) = std::fs::read_dir(root) {
        for d in days.flatten() {
            let _ = std::fs::remove_dir(d.path());
        }
    }
    clean_text(conn, now);
}

/// One screenshot written to `path`. On Windows the pixels are kept for OCR.
#[cfg(not(windows))]
struct Grab;

#[cfg(windows)]
struct Grab(Vec<u8>, u32, u32);

/// The window in front, not the screen: what sits beside it (a private browser window, an app
/// that is never recorded, a password manager) stays out of the picture and out of the text.
/// `bundle` is the app capture is recording; the helper takes nothing if another app is in front
/// by now, if that app shows no ordinary window, or if the window's name marks it as private.
#[cfg(not(windows))]
fn grab(path: &Path, bundle: Option<&str>) -> Option<Grab> {
    let h = helper()?;
    let mut cmd = Command::new(&h);
    cmd.arg("--capture").arg(path);
    if let Some(b) = bundle {
        cmd.args(["--bundle", b]);
    }
    (cmd.status().is_ok_and(|s| s.success()) && path.exists()).then_some(Grab)
}

/// The primary screen, saved at most 1600 px wide at JPEG quality 60 (what the helper saves on the Mac).
#[cfg(windows)]
fn grab(path: &Path, _bundle: Option<&str>) -> Option<Grab> {
    let (bgra, w, h) = crate::capture::windows::capture_screen()?;
    let rgb: Vec<u8> = bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
    let img = image::RgbImage::from_raw(w, h, rgb)?;
    save_jpeg(&image::DynamicImage::ImageRgb8(img), path, 1600, 60)?;
    Some(Grab(bgra, w, h))
}

#[cfg(windows)]
fn save_jpeg(img: &image::DynamicImage, path: &Path, max_w: u32, quality: u8) -> Option<()> {
    let img = if img.width() > max_w { img.resize(max_w, u32::MAX, image::imageops::FilterType::Triangle) } else { img.clone() };
    let file = std::io::BufWriter::new(std::fs::File::create(path).ok()?);
    image::codecs::jpeg::JpegEncoder::new_with_quality(file, quality).encode_image(&img.to_rgb8()).ok()
}

#[cfg(not(windows))]
fn read_text(path: &Path, _grab: &Grab) -> String {
    helper().and_then(|h| Command::new(&h).arg(path).output().ok()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

/// Windows OCR on the full-size pixels (sharper than the saved JPEG).
#[cfg(windows)]
fn read_text(_path: &Path, grab: &Grab) -> String {
    crate::capture::windows::ocr(&grab.0, grab.1, grab.2).unwrap_or_default()
}

fn sips(args: &[&str]) -> bool {
    Command::new("/usr/bin/sips").args(args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
}

/// A small thumbnail next to the screenshot (`<at>-t.jpg`), made once.
#[cfg(windows)]
pub fn thumb(path: &Path) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_str()?;
    let t = path.with_file_name(format!("{stem}-t.jpg"));
    if !t.exists() {
        save_jpeg(&image::open(path).ok()?, &t, 360, 55)?;
    }
    Some(t)
}

#[cfg(not(windows))]
pub fn thumb(path: &Path) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_str()?;
    let t = path.with_file_name(format!("{stem}-t.jpg"));
    if !t.exists() && !sips(&["-Z", "360", "-s", "format", "jpeg", "-s", "formatOptions", "55", &path.to_string_lossy(), "--out", &t.to_string_lossy()]) {
        return None;
    }
    Some(t)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Shot {
    pub at: i64,
    pub path: String,
    pub window_id: Option<i64>,
    pub text: String,
}

/// Screenshots kept for `[start, end)`, oldest first, with the text read from each.
pub fn list(conn: &rusqlite::Connection, start: i64, end: i64) -> rusqlite::Result<Vec<Shot>> {
    conn.prepare("SELECT at, path, window_id, text FROM screen_text WHERE at >= ?1 AND at < ?2 AND path IS NOT NULL ORDER BY at")?
        .query_map(params![start, end], |r| Ok(Shot { at: r.get(0)?, path: r.get(1)?, window_id: r.get(2)?, text: r.get(3)? }))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map(|v| v.into_iter().filter(|s| Path::new(&s.path).exists()).collect())
}

/// Deletes one screenshot (and its thumbnail); the text read from it stays.
pub fn delete(conn: &rusqlite::Connection, path: &Path) {
    let _ = std::fs::remove_file(path);
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
        let _ = std::fs::remove_file(path.with_file_name(format!("{stem}-t.jpg")));
    }
    let _ = conn.execute("UPDATE screen_text SET path = NULL WHERE path = ?1", [path.to_string_lossy()]);
}

/// Deletes every screenshot now ("flush anytime", Q14).
pub fn flush(conn: &rusqlite::Connection, db_path: &Path) -> usize {
    let root = dir(db_path);
    let n = std::fs::read_dir(&root).map(|d| d.flatten().map(|x| std::fs::read_dir(x.path()).map(|f| f.count()).unwrap_or(0)).sum()).unwrap_or(0);
    let _ = std::fs::remove_dir_all(&root);
    let _ = conn.execute("UPDATE screen_text SET path = NULL", []);
    n
}

/// Opt-in, one-time cleanup of screenshots taken before private windows were left alone: deletes
/// the screenshot files and the text rows whose OCR text shows a private browser window (Incognito,
/// InPrivate, Private Browsing and the like, see `capture::private::screen_text_is_private`).
/// Returns (rows deleted, files deleted). Only matching rows and their files are touched. Run by the
/// Settings > Privacy button after a confirm; never automatically.
pub fn purge_private(conn: &rusqlite::Connection) -> rusqlite::Result<(usize, usize)> {
    let rows: Vec<(i64, Option<String>, String)> = conn
        .prepare("SELECT id, path, text FROM screen_text WHERE text != ''")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let (mut deleted, mut files) = (0, 0);
    for (id, path, text) in rows {
        if !crate::capture::private::screen_text_is_private(&text) {
            continue;
        }
        if let Some(p) = path.as_deref().map(Path::new) {
            if p.exists() {
                files += 1;
            }
            let _ = std::fs::remove_file(p);
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                let _ = std::fs::remove_file(p.with_file_name(format!("{stem}-t.jpg")));
            }
        }
        deleted += conn.execute("DELETE FROM screen_text WHERE id = ?1", [id])?;
    }
    Ok((deleted, files))
}

pub fn usage_bytes(db_path: &Path) -> u64 {
    let mut total = 0;
    if let Ok(days) = std::fs::read_dir(dir(db_path)) {
        for d in days.flatten() {
            if let Ok(list) = std::fs::read_dir(d.path()) {
                total += list.flatten().map(|f| f.metadata().map(|m| m.len()).unwrap_or(0)).sum::<u64>();
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_goes_after_its_limit_and_empty_rows_at_once() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let day = 24 * 3600 * 1000i64;
        let now = 100 * day;
        let add = |at: i64, path: Option<&str>, text: &str| conn.execute("INSERT INTO screen_text (at, window_id, path, text) VALUES (?1, NULL, ?2, ?3)", params![at, path, text]).unwrap();
        add(now - 40 * day, None, "old text");
        add(now - 40 * day, Some("/x/old.jpg"), "old text, picture still there");
        add(now - 10 * day, None, "recent text");
        add(now - 10 * day, None, "");
        add(now - 1000, Some("/x/new.jpg"), "");
        let left = |c: &rusqlite::Connection| -> Vec<(i64, String)> { c.prepare("SELECT (?1 - at) / ?2, text FROM screen_text ORDER BY at, id").unwrap().query_map(params![now, day], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<Result<_, _>>().unwrap() };
        assert_eq!(text_days(&conn), Some(TEXT_DAYS));
        // The empty row without a picture, and the old text; an old row with a picture keeps the row.
        assert_eq!(clean_text(&conn, now), 2);
        assert_eq!(left(&conn), vec![(40, String::new()), (10, "recent text".to_string()), (0, String::new())]);
        // The person's own limit.
        myday::set_setting(&conn, "screen_text_days", "7").unwrap();
        assert_eq!(clean_text(&conn, now), 1);
        assert_eq!(left(&conn).len(), 2);
        // "0" keeps text for good: only empty rows go.
        myday::set_setting(&conn, "screen_text_days", "0").unwrap();
        assert_eq!(text_days(&conn), None);
        add(now - 400 * day, None, "ancient");
        assert_eq!(clean_text(&conn, now), 0);
        assert_eq!(left(&conn).len(), 3);
    }

    #[test]
    fn purge_removes_only_rows_and_files_that_show_a_private_window() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::store::open_conn(&conn).unwrap();
        let dir = std::env::temp_dir().join(format!("myday-purge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let add = |at: i64, text: &str| {
            let p = dir.join(format!("{at}.jpg"));
            std::fs::write(&p, b"x").unwrap();
            std::fs::write(dir.join(format!("{at}-t.jpg")), b"x").unwrap();
            conn.execute("INSERT INTO screen_text (at, window_id, path, text) VALUES (?1, NULL, ?2, ?3)", params![at, p.to_string_lossy(), text]).unwrap();
            p
        };
        let private = add(1, "You\u{2019}ve gone Incognito\nPages you view in incognito tabs");
        let inprivate = add(2, "New InPrivate tab");
        let normal = add(3, "fn main() {}");
        let empty = add(4, "");
        let code = add(5, "if mode of front window is \"incognito\" then return \"\"");
        assert_eq!(purge_private(&conn).unwrap(), (2, 2));
        assert!(!private.exists() && !inprivate.exists());
        assert!(!dir.join("1-t.jpg").exists(), "the thumbnail goes with it");
        assert!(normal.exists() && empty.exists() && code.exists());
        let left: Vec<i64> = conn.prepare("SELECT at FROM screen_text ORDER BY at").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap();
        assert_eq!(left, vec![3, 4, 5]);
        assert_eq!(purge_private(&conn).unwrap(), (0, 0), "a second run finds nothing");
        let _ = std::fs::remove_dir_all(dir);
    }
}
