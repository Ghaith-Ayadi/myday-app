//! Chrome and Safari history, read from private copies (the browsers keep their own files locked
//! and in use). Visits are read only for the range asked for.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use super::dwell::Visit;

/// Microseconds since 1601-01-01 (Chrome's `visit_time`) to Unix ms.
pub fn chrome_to_ms(t: i64) -> i64 {
    t / 1000 - 11_644_473_600_000
}

pub fn ms_to_chrome(ms: i64) -> i64 {
    (ms + 11_644_473_600_000) * 1000
}

/// Seconds since 2001-01-01 (Safari's `visit_time`) to Unix ms.
pub fn safari_to_ms(t: f64) -> i64 {
    ((t + 978_307_200.0) * 1000.0).round() as i64
}

pub fn ms_to_safari(ms: i64) -> f64 {
    ms as f64 / 1000.0 - 978_307_200.0
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// Where the private copies live: a fixed folder, emptied at the start of each run so a crash never
/// leaves a copy of the browsing history behind for long.
fn temp_root() -> PathBuf {
    std::env::temp_dir().join("myday-backfill-history")
}

/// Removes any copies left from an earlier run.
pub fn clean_temp() {
    let _ = std::fs::remove_dir_all(temp_root());
}

/// A private copy of a SQLite file (plus its -wal and -journal), removed when dropped.
struct Copy {
    dir: PathBuf,
    db: PathBuf,
}

fn copy_side(src: &Path, suffix: &str, dir: &Path) {
    let mut side = src.as_os_str().to_owned();
    side.push(suffix);
    let side = PathBuf::from(side);
    if side.exists() {
        let _ = std::fs::copy(&side, dir.join(format!("copy.sqlite{suffix}")));
    }
}

impl Copy {
    fn once(src: &Path, tag: &str) -> Option<Copy> {
        let dir = temp_root().join(tag);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).ok()?;
        let db = dir.join("copy.sqlite");
        if std::fs::copy(src, &db).is_err() {
            let _ = std::fs::remove_dir_all(&dir);
            return None;
        }
        // Chrome keeps a rollback journal, Safari a WAL: a copy taken mid-write needs them.
        copy_side(src, "-wal", &dir);
        copy_side(src, "-journal", &dir);
        let copy = Copy { dir, db };
        copy.sound().then_some(copy)
    }

    /// A copy that passes `PRAGMA quick_check`; a torn one is copied again once.
    fn of(src: &Path, tag: &str) -> Option<Copy> {
        Copy::once(src, tag).or_else(|| Copy::once(src, tag))
    }

    fn sound(&self) -> bool {
        self.open().and_then(|c| c.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0)).ok()).is_some_and(|r| r == "ok")
    }

    /// The copy is ours alone, so it is opened read-write: a hot journal is rolled back, not refused.
    fn open(&self) -> Option<Connection> {
        Connection::open_with_flags(&self.db, OpenFlags::SQLITE_OPEN_READ_WRITE).ok()
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
        let _ = std::fs::remove_dir(temp_root());
    }
}

struct Profile {
    account: Option<String>,
    copy: Copy,
}

/// What live capture stores as the account of a Chrome window: the profile name as Chrome shows it,
/// "<given name> (<profile name>)" when the Google account has a given name (kept verbatim, a trailing
/// space included), else the profile name.
pub fn account_of(given_name: &str, name: &str) -> Option<String> {
    if !given_name.is_empty() {
        return Some(format!("{given_name} ({name})"));
    }
    (!name.is_empty()).then(|| name.to_string())
}

pub struct Chrome {
    profiles: Vec<Profile>,
    /// Profiles whose history could not be copied soundly (only the count is logged).
    pub skipped: usize,
}

impl Chrome {
    /// Copies every profile's history (`Default`, `Profile N`).
    pub fn open() -> Chrome {
        let root = home().join("Library/Application Support/Google/Chrome");
        let state: serde_json::Value = std::fs::read_to_string(root.join("Local State")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let mut dirs: Vec<String> = std::fs::read_dir(&root)
            .map(|l| l.flatten().filter(|e| e.path().join("History").is_file()).filter_map(|e| e.file_name().into_string().ok()).filter(|n| n == "Default" || n.starts_with("Profile ")).collect())
            .unwrap_or_default();
        dirs.sort();
        let mut skipped = 0;
        let profiles = dirs
            .iter()
            .enumerate()
            .filter_map(|(i, d)| {
                let info = &state["profile"]["info_cache"][d.as_str()];
                let account = account_of(info["gaia_given_name"].as_str().unwrap_or(""), info["name"].as_str().unwrap_or(""));
                let copy = Copy::of(&root.join(d).join("History"), &format!("chrome{i}"));
                if copy.is_none() {
                    skipped += 1;
                }
                Some(Profile { account, copy: copy? })
            })
            .collect::<Vec<_>>();
        if skipped > 0 {
            log::warn!("backfill: skipped {skipped} Chrome profile(s) whose history could not be copied");
        }
        Chrome { profiles, skipped }
    }

    /// Visits in `[from, to)` across profiles, sorted by time. Subframes (3 auto, 4 manual) and non-web pages are left out; a generated visit (5, a suggestion typed in the address bar) is a real page.
    pub fn visits(&self, from: i64, to: i64) -> Vec<Visit> {
        let mut out = Vec::new();
        for p in &self.profiles {
            let Some(c) = p.copy.open() else { continue };
            // Visits synced from other devices are not this Mac's time.
            let local = c.prepare("SELECT 1 FROM pragma_table_info('visits') WHERE name = 'originator_cache_guid'").and_then(|mut s| s.exists([])).unwrap_or(false);
            let sql = format!(
                "SELECT u.url, u.title, v.visit_time FROM visits v JOIN urls u ON u.id = v.url
                 WHERE v.visit_time >= ?1 AND v.visit_time < ?2 AND (v.transition & 255) NOT IN (3, 4) {}
                 ORDER BY v.visit_time",
                if local { "AND (v.originator_cache_guid IS NULL OR v.originator_cache_guid = '')" } else { "" }
            );
            let Ok(mut s) = c.prepare(&sql) else { continue };
            let rows = s.query_map([ms_to_chrome(from), ms_to_chrome(to)], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, i64>(2)?)));
            let Ok(rows) = rows else { continue };
            for (url, title, t) in rows.flatten() {
                if url.starts_with("http://") || url.starts_with("https://") {
                    out.push(Visit { at: chrome_to_ms(t), title: title.filter(|t| !t.is_empty()), url, account: p.account.clone() });
                }
            }
        }
        out.sort_by_key(|v| v.at);
        out
    }
}

pub struct Safari {
    copy: Option<Copy>,
}

impl Safari {
    pub fn open() -> Safari {
        let copy = Copy::of(&home().join("Library/Safari/History.db"), "safari");
        if copy.is_none() && home().join("Library/Safari/History.db").exists() {
            log::warn!("backfill: skipped 1 Safari history that could not be copied");
        }
        Safari { copy }
    }

    pub fn visits(&self, from: i64, to: i64) -> Vec<Visit> {
        let Some(c) = self.copy.as_ref().and_then(|c| c.open()) else { return Vec::new() };
        // The schema varies by macOS version: filter on the columns this copy has. Only this Mac's own
        // visits (origin 0, not synced from the iPhone), loaded pages, not synthesized ones.
        let has = |col: &str| c.prepare("SELECT 1 FROM pragma_table_info('history_visits') WHERE name = ?1").and_then(|mut s| s.exists([col])).unwrap_or(false);
        let mut cond = String::new();
        for (col, want) in [("origin", 0), ("load_successful", 1), ("synthesized", 0)] {
            if has(col) {
                cond.push_str(&format!(" AND v.{col} = {want}"));
            }
        }
        let Ok(mut s) = c.prepare(&format!(
            "SELECT i.url, v.title, v.visit_time FROM history_visits v JOIN history_items i ON i.id = v.history_item
             WHERE v.visit_time >= ?1 AND v.visit_time < ?2{cond} ORDER BY v.visit_time"
        )) else {
            return Vec::new();
        };
        let Ok(rows) = s.query_map([ms_to_safari(from), ms_to_safari(to)], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, f64>(2)?))) else { return Vec::new() };
        rows.flatten()
            .filter(|(url, _, _)| url.starts_with("http://") || url.starts_with("https://"))
            .map(|(url, title, t)| Visit { at: safari_to_ms(t), title: title.filter(|t| !t.is_empty()), url, account: None })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_copy_passes_and_a_torn_one_does_not() {
        let dir = std::env::temp_dir().join(format!("myday-browser-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.db");
        Connection::open(&good).unwrap().execute_batch("CREATE TABLE t (a); INSERT INTO t VALUES (1);").unwrap();
        let c = Copy::once(&good, "test-good").expect("sound copy");
        assert!(c.open().is_some());
        drop(c);
        let bad = dir.join("bad.db");
        std::fs::write(&bad, vec![7u8; 8192]).unwrap();
        assert!(Copy::of(&bad, "test-bad").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn chrome_time_converts_both_ways() {
        assert_eq!(chrome_to_ms(11_644_473_600_000_000), 0);
        // One second after the Unix epoch.
        assert_eq!(chrome_to_ms(11_644_473_601_000_000), 1000);
        let ms = 1_795_262_400_123;
        assert_eq!(chrome_to_ms(ms_to_chrome(ms)), ms);
    }

    #[test]
    fn safari_time_converts_both_ways() {
        assert_eq!(safari_to_ms(0.0), 978_307_200_000);
        assert_eq!(safari_to_ms(816_000_000.5), (816_000_000 + 978_307_200) * 1000 + 500);
        let ms = 1_795_262_400_250;
        assert_eq!(safari_to_ms(ms_to_safari(ms)), ms);
    }

    #[test]
    fn the_account_matches_what_capture_stores() {
        assert_eq!(account_of("Ghaith", "\u{1F7E1} Personal").as_deref(), Some("Ghaith (\u{1F7E1} Personal)"));
        assert_eq!(account_of("Ghaith ", "tallgrass.com").as_deref(), Some("Ghaith  (tallgrass.com)"));
        assert_eq!(account_of("", "PNCR").as_deref(), Some("PNCR"));
        assert_eq!(account_of("", ""), None);
    }
}
