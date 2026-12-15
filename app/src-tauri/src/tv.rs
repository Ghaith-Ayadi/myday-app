//! Android TV time on the Mac. Google TV and Android TV sets keep Android's own app-usage log
//! (which app came to the front, and when) for several days, and network ADB can read it. The Mac
//! finds TVs on the local network (Cast and ADB Bonjour), pulls the log over network ADB a few
//! times a day (MyDay speaks the protocol itself, so nobody installs Android's adb tool), turns it into app sessions and stores them as `tv.app` events. A closed laptop misses
//! nothing: the next pull catches up on everything the TV still has.
//!
//! Only `dumpsys usagestats` is read: no installs, no settings, no key presses. Nothing leaves
//! this Mac. Setup on the TV, once: Developer options, network (USB) debugging on, then Allow
//! this computer when the TV asks.
//!
//! MyDay only ever talks to TVs the person added (`add`, from Settings › Devices). It looks for
//! TVs on the network in two cases, never on a timer: when the person asks to add one (`scan`),
//! and to find an added TV again after its address changed (`tick`, matching it by its hardware:
//! serial number, Cast id, or name and model). A TV that was never added is never connected to,
//! on any network. Until there is a TV, MyDay asks once whether the person has one, on their
//! second day, then a week later, then every month with a "never ask again" (`prompt`).

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use myday_core::catalog::Catalog;
use myday_core::Event;
use rusqlite::Connection;
use serde::Serialize;

use crate::{myday, store};

const ADB_PORT: u16 = 5555;
/// How often a TV is pulled once a pull worked.
pub const EVERY_MS: i64 = 3 * 3_600_000;
/// How often while the TV says an app is on screen.
const ON_EVERY_MS: i64 = 15 * 60_000;
/// A session longer than this is a missing "off" record, not watching.
const MAX_SESSION_MS: i64 = 10 * 3_600_000;

/// One TV on the network, as Sources shows it.
#[derive(Debug, Clone, Serialize, serde::Deserialize, Default)]
#[serde(default)]
pub struct Tv {
    /// Stable id: the ADB serial when known, else the Cast id.
    pub id: String,
    pub name: String,
    pub model: Option<String>,
    pub ip: String,
    /// Network ADB answers on port 5555.
    pub adb_port: bool,
    /// The app on screen now, from the Cast announcement (live, no ADB needed).
    pub current_app: Option<String>,
}

/// What the last pull of one TV did.
#[derive(Debug, Clone, Serialize, Default)]
pub struct TvStatus {
    #[serde(flatten)]
    pub tv: Tv,
    /// "ok", "unauthorized" (Allow on the TV), "no_adb_port" (debugging off), "offline", "error".
    pub state: String,
    pub last_pull: Option<i64>,
    pub last_try: Option<i64>,
    pub added: Option<usize>,
    pub error: Option<String>,
    /// The oldest app record the TV still had at the last pull: how far back a catch-up reaches.
    pub history_from: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct TvReport {
    /// "built-in": MyDay speaks adb itself (kept for older Settings screens, which asked to install it when empty).
    pub adb: Option<String>,
    pub tvs: Vec<TvStatus>,
    pub at: i64,
}

// ---------------------------------------------------------------------------------------------
// adb

/// What Settings shows as the adb link. MyDay has adb built in, so this is always set.
pub const BUILT_IN: &str = "built-in";

/// The key this Mac signs in to TVs with. Android's own `~/.android/adbkey` when there is one (a
/// TV that already allowed this Mac's adb keeps allowing it), else MyDay's own, made once and kept
/// next to the database: a new key each time would make the TV ask for Allow on every read.
fn adb_key(db: &Path) -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let android = home.join(".android/adbkey");
    if android.is_file() {
        return Ok(android);
    }
    let own = db.parent().unwrap_or(Path::new(".")).join("adbkey");
    if !own.is_file() {
        use rsa::pkcs8::{EncodePrivateKey, LineEnding};
        let key = rsa::PrivateKey::new(&mut rand::rngs::SysRng, 2048).map_err(|e| e.to_string())?;
        let pem = key.to_pkcs8_pem(LineEnding::LF).map_err(|e| e.to_string())?;
        std::fs::write(&own, pem.as_bytes()).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&own, std::fs::Permissions::from_mode(0o600));
        }
    }
    Ok(own)
}

/// One signed-in connection to a TV, through MyDay's own adb client.
struct Link(adb_client::tcp::ADBTcpDevice);

impl Link {
    /// Connects and signs in, giving up after `secs`. A TV that has not allowed this Mac yet shows
    /// its Allow prompt and the sign-in waits about 10 s: then this says "unauthorized".
    fn open(ip: &str, key: &Path, secs: u64) -> Result<Link, (String, String)> {
        let addr: SocketAddr = format!("{ip}:{ADB_PORT}").parse().map_err(|_| ("error".to_string(), format!("bad address {ip}")))?;
        let key = key.to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(adb_client::tcp::ADBTcpDevice::new_with_custom_private_key(addr, &key));
        });
        match rx.recv_timeout(Duration::from_secs(secs)) {
            Ok(Ok(d)) => Ok(Link(d)),
            Ok(Err(adb_client::RustADBError::IOError(e))) if matches!(e.kind(), std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::HostUnreachable | std::io::ErrorKind::NetworkUnreachable) => {
                Err(("offline".into(), e.to_string()))
            }
            // Refused sign-in, or no answer while the TV shows its Allow prompt.
            Ok(Err(_)) | Err(_) => Err(("unauthorized".into(), "Choose Allow on the TV for this Mac".into())),
        }
    }

    /// Runs a shell command on the TV and returns what it printed. A TV that stops answering ends
    /// it through the client's own read timeouts.
    fn shell(&self, cmd: &str) -> Result<String, String> {
        use adb_client::ADBDeviceExt;
        let mut out = Vec::new();
        self.0.shell_command(cmd, Some(&mut out), None).map_err(|e| format!("{cmd}: {e}"))?;
        Ok(String::from_utf8_lossy(&out).into_owned())
    }
}

/// Android's adb tool, if this Mac has one (Homebrew, the Android SDK, PATH). Only a fallback now:
/// MyDay reads TVs itself and uses this only when its own client fails for another reason.
pub fn adb_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let fixed = [PathBuf::from("/opt/homebrew/bin/adb"), PathBuf::from("/usr/local/bin/adb"), home.join("Library/Android/sdk/platform-tools/adb")];
    if let Some(p) = fixed.into_iter().find(|p| p.is_file()) {
        return Some(p);
    }
    std::env::var_os("PATH").and_then(|path| std::env::split_paths(&path).map(|d| d.join("adb")).find(|p| p.is_file()))
}

/// Runs a command, killing it after `secs`. Returns stdout (and whether it finished in time).
fn run(cmd: &Path, args: &[&str], secs: u64) -> Result<String, String> {
    let mut child = Command::new(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{}: {e}", cmd.display()))?;
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut s = Vec::new();
        let _ = out.read_to_end(&mut s);
        s
    });
    let ereader = std::thread::spawn(move || {
        let mut s = Vec::new();
        let _ = err.read_to_end(&mut s);
        s
    });
    let deadline = Instant::now() + Duration::from_secs(secs);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let stdout = String::from_utf8_lossy(&reader.join().unwrap_or_default()).into_owned();
    let stderr = String::from_utf8_lossy(&ereader.join().unwrap_or_default()).into_owned();
    match status {
        Some(s) if s.success() => Ok(stdout),
        Some(_) => Err(format!("{}{}", stdout.trim(), stderr.trim())),
        None => Err(format!("{} timed out", args.join(" "))),
    }
}

fn port_open(ip: &str, port: u16) -> bool {
    ip.parse::<std::net::IpAddr>().ok().map(|a| TcpStream::connect_timeout(&SocketAddr::new(a, port), Duration::from_millis(1500)).is_ok()).unwrap_or(false)
}

// ---------------------------------------------------------------------------------------------
// Discovery

/// Android TVs on the local network: Cast receivers that also answer network ADB, and anything
/// announcing ADB itself. Takes about `secs` seconds.
pub fn discover(secs: u64) -> Vec<Tv> {
    let Ok(daemon) = mdns_sd::ServiceDaemon::new() else { return Vec::new() };
    let types = ["_googlecast._tcp.local.", "_adb._tcp.local.", "_adb-tls-connect._tcp.local."];
    let rxs: Vec<_> = types.iter().filter_map(|t| daemon.browse(t).ok().map(|rx| (*t, rx))).collect();
    let deadline = Instant::now() + Duration::from_secs(secs);
    let mut by_ip: HashMap<String, Tv> = HashMap::new();
    while Instant::now() < deadline {
        for (ty, rx) in &rxs {
            while let Ok(ev) = rx.try_recv() {
                let mdns_sd::ServiceEvent::ServiceResolved(info) = ev else { continue };
                let Some(ip) = info.get_addresses().iter().find(|a| a.is_ipv4()).map(|a| a.to_string()) else { continue };
                let tv = by_ip.entry(ip.clone()).or_insert_with(|| Tv { ip: ip.clone(), ..Default::default() });
                if ty.starts_with("_googlecast") {
                    let prop = |k: &str| info.get_property_val_str(k).map(|s| s.to_string()).filter(|s| !s.is_empty());
                    if let Some(n) = prop("fn") {
                        tv.name = n;
                    }
                    tv.model = prop("md").or(tv.model.take());
                    tv.current_app = prop("rs").map(|r| app_name(&r));
                    if tv.id.is_empty() {
                        tv.id = prop("id").map(|i| format!("cast-{}", &i[..12.min(i.len())])).unwrap_or_default();
                    }
                } else if tv.name.is_empty() {
                    tv.name = info.get_fullname().split('.').next().unwrap_or("Android TV").replace("\\032", " ");
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = daemon.shutdown();
    let mut tvs: Vec<Tv> = by_ip.into_values().collect();
    for tv in &mut tvs {
        tv.adb_port = port_open(&tv.ip, ADB_PORT);
        if tv.name.is_empty() {
            tv.name = "Android TV".into();
        }
        if tv.id.is_empty() {
            tv.id = format!("ip-{}", tv.ip);
        }
    }
    // Cast speakers and Chromecasts without ADB are not TVs we can read; keep them only when
    // they look like a TV, so Sources can say how to turn debugging on.
    tvs.retain(|t| t.adb_port || t.model.as_deref().map(|m| m.to_lowercase().contains("tv")).unwrap_or(false) || t.name.to_lowercase().contains("tv"));
    tvs.sort_by(|a, b| a.name.cmp(&b.name));
    tvs
}

/// Video and music apps on the TV: always Play, with their proper names.
const TV_VIDEO: &[(&str, &str)] = &[("plex", "Plex"), ("netflix", "Netflix"), ("youtube", "YouTube"), ("amazonvideo", "Prime Video"), ("primevideo", "Prime Video"), ("disney", "Disney+"), ("spotify", "Spotify"), ("hbo", "Max"), ("twitch", "Twitch")];

/// A readable name for a Cast "rs" (running app) value or an Android package.
pub fn app_name(s: &str) -> String {
    let catalog = Catalog::shipped();
    if let Some((n, _)) = known(s, &catalog) {
        return n;
    }
    let l = s.to_lowercase();
    for (k, n) in [("plex", "Plex"), ("netflix", "Netflix"), ("youtube", "YouTube"), ("amazon", "Prime Video"), ("primevideo", "Prime Video"), ("disney", "Disney+"), ("spotify", "Spotify"), ("hbo", "Max")] {
        if l.contains(k) {
            return n.into();
        }
    }
    s.to_string()
}

// ---------------------------------------------------------------------------------------------
// Parsing

/// One usage record: (unix ms, type, package).
pub type Rec = (i64, String, String);

/// Records from `dumpsys usagestats file 0` (`time=<unix ms>`, every stored day) and from plain
/// `dumpsys usagestats` (`time="YYYY-MM-DD HH:MM:SS"` in the TV's own zone, the last 24 h,
/// including what is not written to a file yet). `tv_offset_min` is the TV clock's UTC offset,
/// so a TV set to the wrong zone still lands at the right moment.
pub fn parse(text: &str, tv_offset_min: i32) -> Vec<Rec> {
    let mut out = Vec::new();
    for line in text.lines() {
        let l = line.trim_start();
        let Some(rest) = l.strip_prefix("time=") else { continue };
        let (at, rest) = if let Some(r) = rest.strip_prefix('"') {
            let Some((stamp, r)) = r.split_once('"') else { continue };
            let Ok(t) = chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d %H:%M:%S") else { continue };
            (t.and_utc().timestamp_millis() - tv_offset_min as i64 * 60_000, r)
        } else {
            let Some((n, r)) = rest.split_once(' ') else { continue };
            let Ok(ms) = n.parse::<i64>() else { continue };
            (ms, r)
        };
        let field = |k: &str| rest.split_whitespace().find_map(|w| w.strip_prefix(k)).map(|s| s.to_string());
        let (Some(ty), Some(pkg)) = (field("type="), field("package=")) else { continue };
        // Seconds: the two forms differ in precision, and a session's id is its start.
        out.push((at / 1000 * 1000, ty, pkg));
    }
    out.sort();
    out.dedup();
    out
}

/// Screens that are not watching anything.
fn ignored(pkg: &str) -> bool {
    matches!(pkg, "android" | "com.android.tv.settings" | "com.android.systemui" | "com.google.android.apps.tv.launcherx" | "com.google.android.tvlauncher" | "com.google.android.apps.tv.dreamx" | "com.android.vending" | "com.google.android.katniss" | "com.google.android.apps.tv.launcherx.profile")
        || pkg.contains("launcher")
        || pkg.contains("dream")
        || pkg.contains("screensaver")
}

/// App sessions: an app is on screen from the moment it is resumed until another app is, or the
/// screen goes off. An app still on screen at the end runs to `now`.
pub fn sessions(recs: &[Rec], now: i64) -> Vec<(i64, i64, String)> {
    let mut out = Vec::new();
    let (mut cur, mut start): (Option<String>, i64) = (None, 0);
    let mut last: Option<String> = None;
    let mut on = true;
    let close = |cur: &mut Option<String>, start: i64, t: i64, out: &mut Vec<(i64, i64, String)>| {
        if let Some(p) = cur.take() {
            out.push((start, t, p));
        }
    };
    for (t, ty, pkg) in recs {
        match ty.as_str() {
            "SCREEN_INTERACTIVE" => {
                on = true;
                // The app often comes back a moment before the screen does.
                if cur.is_none() {
                    if let Some(p) = &last {
                        cur = Some(p.clone());
                        start = *t;
                    }
                }
            }
            "SCREEN_NON_INTERACTIVE" | "DEVICE_SHUTDOWN" => {
                close(&mut cur, start, *t, &mut out);
                on = false;
            }
            "ACTIVITY_RESUMED" | "MOVE_TO_FOREGROUND" => {
                last = Some(pkg.clone());
                if on && cur.as_deref() != Some(pkg) {
                    close(&mut cur, start, *t, &mut out);
                    cur = Some(pkg.clone());
                    start = *t;
                }
            }
            _ => {}
        }
    }
    if on {
        close(&mut cur, start, now.max(start), &mut out);
    }
    out.retain(|(s, e, p)| !ignored(p) && e - s >= 60_000 && e - s <= MAX_SESSION_MS);
    out
}

fn known(pkg: &str, catalog: &Catalog) -> Option<(String, String)> {
    let w = myday_core::Window { bundle_id: pkg.to_string(), ..Default::default() };
    catalog.lookup(&w).map(|e| (e.name.clone(), e.default.clone()))
}

/// Name and category for a TV app: the catalog, else the package's last word. TV time defaults
/// to Play.
fn label_of(pkg: &str, catalog: &Catalog) -> (String, String) {
    // Video and music apps on a TV are Play, whatever the catalog says about their website
    // (youtube.com is "ambiguous" on the Mac; on the TV it is the couch).
    let l = pkg.to_lowercase();
    if let Some((_, n)) = TV_VIDEO.iter().find(|(k, _)| l.contains(k)) {
        return ((*n).to_string(), myday_core::model::cat::PLAY.into());
    }
    known(pkg, catalog).unwrap_or_else(|| {
        let last = pkg.rsplit('.').find(|w| !matches!(*w, "android" | "tv" | "app" | "gtv" | "atv" | "livingroom")).unwrap_or(pkg);
        let mut c = last.chars();
        let name = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
        (name, myday_core::model::cat::PLAY.into())
    })
}

// ---------------------------------------------------------------------------------------------
// Pull

fn adb(adb: &Path, serial: &str, args: &[&str], secs: u64) -> Result<String, String> {
    let mut a = vec!["-s", serial];
    a.extend_from_slice(args);
    run(adb, &a, secs)
}

fn setting_key(id: &str, what: &str) -> String {
    format!("tv_{what}:{id}")
}

/// Pulls one TV's usage log into `tv.app` events with MyDay's own adb client, or Android's adb
/// tool when that fails for a reason other than the TV not allowing this Mac yet. Returns (added or
/// changed, oldest record).
pub fn pull(conn: &Connection, db: &Path, tv: &mut Tv, now: i64) -> Result<(usize, Option<i64>), (String, String)> {
    if !tv.adb_port {
        return Err(("no_adb_port".into(), "Network debugging is off on the TV".into()));
    }
    let built_in = adb_key(db).map_err(|e| ("error".to_string(), e)).and_then(|key| pull_built_in(conn, &key, tv, now));
    match (built_in, adb_path()) {
        (Err((state, e)), Some(bin)) if state == "error" => pull_with_tool(conn, &bin, tv, now).map_err(|(s, e2)| (s, format!("{e}; adb: {e2}"))),
        (r, _) => r,
    }
}

fn pull_built_in(conn: &Connection, key: &Path, tv: &mut Tv, now: i64) -> Result<(usize, Option<i64>), (String, String)> {
    let link = Link::open(&tv.ip, key, 15)?;
    if let Ok(sn) = link.shell("getprop ro.serialno") {
        let sn = sn.trim();
        if !sn.is_empty() {
            tv.id = format!("tv-{sn}");
        }
    }
    let offset = link.shell("date +%z").ok().and_then(|z| parse_offset(z.trim())).unwrap_or(0);
    // `file 0` prints every stored day as it is. Never `--checkin`: that marks each day as read
    // and leaves it out of every later checkin.
    let stored = link.shell("dumpsys usagestats file 0").map_err(|e| ("error".to_string(), e))?;
    let recent = link.shell("dumpsys usagestats").map_err(|e| ("error".to_string(), e))?;
    keep(conn, tv, &stored, &recent, offset, now)
}

fn pull_with_tool(conn: &Connection, adb_bin: &Path, tv: &mut Tv, now: i64) -> Result<(usize, Option<i64>), (String, String)> {
    let serial = format!("{}:{ADB_PORT}", tv.ip);
    let connected = run(adb_bin, &["connect", &serial], 15).unwrap_or_default();
    let state = run(adb_bin, &["-s", &serial, "get-state"], 8);
    if connected.contains("authenticate") || matches!(&state, Err(e) if e.contains("unauthorized")) {
        return Err(("unauthorized".into(), "Choose Allow on the TV for this Mac".into()));
    }
    if let Err(e) = state {
        return Err(("offline".into(), e));
    }
    // A stable id across IP changes: the TV's serial number.
    if let Ok(sn) = adb(adb_bin, &serial, &["shell", "getprop", "ro.serialno"], 8) {
        let sn = sn.trim();
        if !sn.is_empty() {
            tv.id = format!("tv-{sn}");
        }
    }
    let offset = adb(adb_bin, &serial, &["shell", "date", "+%z"], 8).ok().and_then(|z| parse_offset(z.trim())).unwrap_or(0);
    // `file 0` prints every stored day as it is. Never `--checkin`: that marks each day as read
    // and leaves it out of every later checkin.
    let stored = adb(adb_bin, &serial, &["shell", "dumpsys", "usagestats", "file", "0"], 60).map_err(|e| ("error".to_string(), e))?;
    let recent = adb(adb_bin, &serial, &["shell", "dumpsys", "usagestats"], 60).map_err(|e| ("error".to_string(), e))?;
    keep(conn, tv, &stored, &recent, offset, now)
}

/// Turns both usage dumps into sessions and stores the new ones.
fn keep(conn: &Connection, tv: &Tv, stored: &str, recent: &str, offset: i32, now: i64) -> Result<(usize, Option<i64>), (String, String)> {
    let mut recs = parse(stored, offset);
    recs.extend(parse(recent, offset));
    recs.sort();
    recs.dedup();
    let oldest = recs.first().map(|r| r.0);
    let since: i64 = myday::setting(conn, &setting_key(&tv.id, "since")).and_then(|s| s.parse().ok()).unwrap_or(0);
    let added = store(conn, &tv.id, &sessions(&recs, now), since).map_err(|e| ("error".to_string(), e.to_string()))?;
    // Keep a day of overlap: the session still on screen at the last pull grows.
    myday::set_setting(conn, &setting_key(&tv.id, "since"), &(now - 86_400_000).to_string()).map_err(|e| ("error".to_string(), e.to_string()))?;
    Ok((added, oldest))
}

fn parse_offset(z: &str) -> Option<i32> {
    let (sign, d) = match z.as_bytes().first()? {
        b'+' => (1, &z[1..]),
        b'-' => (-1, &z[1..]),
        _ => return None,
    };
    if d.len() < 4 {
        return None;
    }
    Some(sign * (d[..2].parse::<i32>().ok()? * 60 + d[2..4].parse::<i32>().ok()?))
}

/// Writes sessions ending after `since` as events (the same session again updates in place).
pub fn store(conn: &Connection, tv_id: &str, sessions: &[(i64, i64, String)], since: i64) -> rusqlite::Result<usize> {
    let catalog = Catalog::shipped();
    let mut added = 0;
    let mut seen = HashSet::new();
    for (start, end, pkg) in sessions.iter().filter(|s| s.1 > since) {
        if !seen.insert((start, pkg)) {
            continue;
        }
        let (name, category) = label_of(pkg, &catalog);
        let e = Event {
            id: format!("tv:{tv_id}:{pkg}:{start}"),
            device_id: tv_id.to_string(),
            kind: "tv.app".into(),
            start: *start,
            end: *end,
            utc_offset_min: myday::local_offset_min(*start),
            zone: String::new(),
            value: None,
            label: Some(format!("{name}|{category}")),
            source: Some(pkg.clone()),
            estimated: false,
        };
        if myday::insert_event(conn, &e)? {
            added += 1;
        }
    }
    Ok(added)
}

// ---------------------------------------------------------------------------------------------
// Added TVs (the `tvs` setting) and their status (tv-status.json next to the database)

/// A TV the person added, remembered by its hardware so it is found again when its address changes.
#[derive(Debug, Clone, Serialize, serde::Deserialize, Default, PartialEq)]
pub struct Known {
    /// `tv-<serial>` once the TV has been read; before that the Cast id or the address it was added at.
    pub id: String,
    /// The Cast id the TV announces (`cast-...`), when it has one.
    #[serde(default)]
    pub cast: Option<String>,
    pub name: String,
    #[serde(default)]
    pub model: Option<String>,
    /// Where it was last reached.
    pub ip: String,
    #[serde(default)]
    pub added_at: i64,
    /// Reads in a row that did not reach it, and when the network was last searched for it.
    #[serde(default)]
    pub misses: u32,
    #[serde(default)]
    pub sought_at: i64,
}

impl Known {
    /// Whether a TV found on the network is this one: the same Cast id, else the same name and model.
    fn is(&self, found: &Tv) -> bool {
        match (&self.cast, found.id.starts_with("cast-")) {
            (Some(c), true) => *c == found.id,
            _ => !self.name.is_empty() && self.name == found.name && self.model == found.model,
        }
    }
}

const KNOWN_KEY: &str = "tvs";

/// The TVs the person added. The first time, TVs an older build had already read (it connected to
/// whatever it found) are taken over as added, so nothing stops working.
pub fn added_tvs(conn: &Connection, db: &Path) -> Vec<Known> {
    if let Some(v) = myday::setting(conn, KNOWN_KEY) {
        return serde_json::from_str(&v).unwrap_or_default();
    }
    let taken: Vec<Known> = read_status(db)
        .into_values()
        .filter(|s| s.last_pull.is_some())
        .map(|s| Known { cast: s.tv.id.starts_with("cast-").then(|| s.tv.id.clone()), id: s.tv.id, name: s.tv.name, model: s.tv.model, ip: s.tv.ip, added_at: s.last_pull.unwrap_or(0), ..Default::default() })
        .collect();
    save_known(conn, &taken);
    taken
}

fn save_known(conn: &Connection, tvs: &[Known]) {
    let _ = myday::set_setting(conn, KNOWN_KEY, &serde_json::to_string(tvs).unwrap_or_else(|_| "[]".into()));
}

/// Whether any TV was added (cheap: the background loop asks every minute).
pub fn any_known(db: &Path) -> bool {
    store::open(db).map(|c| !added_tvs(&c, db).is_empty()).unwrap_or(false)
}

fn status_path(db: &Path) -> PathBuf {
    db.with_file_name("tv-status.json")
}

/// The last status of each TV, by its address.
pub fn read_status(db: &Path) -> HashMap<String, TvStatus> {
    #[derive(serde::Deserialize)]
    struct Saved {
        id: String,
        state: String,
        last_pull: Option<i64>,
        last_try: Option<i64>,
        added: Option<usize>,
        error: Option<String>,
        history_from: Option<i64>,
        name: String,
        model: Option<String>,
        ip: String,
    }
    let text = std::fs::read_to_string(status_path(db)).unwrap_or_default();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    v.get("tvs")
        .and_then(|t| serde_json::from_value::<Vec<Saved>>(t.clone()).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|s| {
            let ip = s.ip.clone();
            let tv = Tv { id: s.id.clone(), name: s.name, model: s.model, ip: s.ip, ..Default::default() };
            (ip, TvStatus { tv, state: s.state, last_pull: s.last_pull, last_try: s.last_try, added: s.added, error: s.error, history_from: s.history_from })
        })
        .collect()
}

fn write_status(db: &Path, r: &TvReport) {
    let _ = std::fs::write(status_path(db), serde_json::to_string(r).unwrap_or_default());
}

/// The added TVs as Settings shows them, as of the last read (instant: no network).
pub fn report(db: &Path) -> TvReport {
    let before = read_status(db);
    let tvs = store::open(db).map(|c| added_tvs(&c, db)).unwrap_or_default();
    let mut out: Vec<TvStatus> = tvs
        .iter()
        .map(|k| {
            let prev = before.values().find(|s| s.tv.id == k.id).or_else(|| before.get(&k.ip)).cloned().unwrap_or_default();
            TvStatus { tv: Tv { id: k.id.clone(), name: k.name.clone(), model: k.model.clone(), ip: k.ip.clone(), ..Default::default() }, state: if prev.state.is_empty() { "offline".into() } else { prev.state }, ..prev }
        })
        .collect();
    out.sort_by(|a, b| a.tv.name.cmp(&b.tv.name));
    TvReport { adb: Some(BUILT_IN.into()), tvs: out, at: crate::capture::now_ms() }
}

/// How many reads in a row must miss an added TV before the network is searched for it, and how
/// often at most that search runs.
const SEEK_AFTER_MISSES: u32 = 3;
const SEEK_EVERY_MS: i64 = 6 * 3_600_000;

/// Reads the added TVs that are due (or all, with `force`). No TV added: nothing happens, and
/// nothing is looked for. An added TV that has not answered at its address for a while is searched
/// for by its hardware (its address may have changed); other TVs that search turns up are ignored.
pub fn tick(db: &Path, force: bool) -> TvReport {
    let now = crate::capture::now_ms();
    let Ok(conn) = store::open(db) else { return report(db) };
    // Paused: the TV is not asked anything (its history for the paused span is cut out later).
    if myday::paused_now(&conn, now) {
        return report(db);
    }
    let mut tvs = added_tvs(&conn, db);
    if tvs.is_empty() {
        let r = TvReport { adb: Some(BUILT_IN.into()), tvs: Vec::new(), at: now };
        write_status(db, &r);
        return r;
    }
    let before = read_status(db);
    // One search at most per round, shared by every TV that needs it.
    let mut found: Option<Vec<Tv>> = None;
    let mut out = Vec::new();
    for k in tvs.iter_mut() {
        let prev = before.values().find(|s| s.tv.id == k.id).or_else(|| before.get(&k.ip)).cloned().unwrap_or_default();
        let mut st = TvStatus { last_pull: prev.last_pull, history_from: prev.history_from, added: prev.added, last_try: prev.last_try, ..Default::default() };
        // Soon again after a read that brought something (the TV is in use), else every few hours.
        let every = if prev.added.unwrap_or(0) > 0 { ON_EVERY_MS } else { EVERY_MS };
        let due = force || prev.last_pull.map(|p| now - p >= every).unwrap_or(true) && prev.last_try.map(|t| prev.state == "ok" || now - t >= 20 * 60_000).unwrap_or(true);
        let mut tv = Tv { id: k.id.clone(), name: k.name.clone(), model: k.model.clone(), ip: k.ip.clone(), ..Default::default() };
        match due {
            false => {
                st.state = if prev.state.is_empty() { "offline".into() } else { prev.state.clone() };
                st.error = prev.error.clone();
            }
            true => {
                st.last_try = Some(now);
                tv.adb_port = port_open(&tv.ip, ADB_PORT);
                if !tv.adb_port {
                    k.misses += 1;
                    // Off, or at another address now? After a few misses, look for it once.
                    if k.misses >= SEEK_AFTER_MISSES && (force || now - k.sought_at >= SEEK_EVERY_MS) {
                        k.sought_at = now;
                        let list = found.get_or_insert_with(|| discover(4));
                        if let Some(f) = list.iter().find(|f| k.is(f) && f.adb_port) {
                            k.ip = f.ip.clone();
                            tv.ip = f.ip.clone();
                            tv.adb_port = true;
                        }
                    }
                }
                if tv.adb_port {
                    match pull(&conn, db, &mut tv, now) {
                        Ok((n, oldest)) => {
                            st.state = "ok".into();
                            st.last_pull = Some(now);
                            st.added = Some(n);
                            st.history_from = oldest;
                            k.misses = 0;
                            // The serial number, once read, is the TV's identity from then on.
                            k.id = tv.id.clone();
                        }
                        Err((state, e)) => {
                            st.state = state;
                            st.error = Some(e);
                        }
                    }
                } else {
                    st.state = "offline".into();
                }
            }
        }
        st.tv = tv;
        out.push(st);
    }
    save_known(&conn, &tvs);
    // New TV time: open day views re-render (they watch this counter).
    if out.iter().any(|s| s.last_try == Some(now) && s.added.unwrap_or(0) > 0) {
        crate::sync::APPLIED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    out.sort_by(|a, b| a.tv.name.cmp(&b.tv.name));
    let report = TvReport { adb: Some(BUILT_IN.into()), tvs: out, at: now };
    write_status(db, &report);
    report
}

/// A TV found on the network, for "Add a TV", and whether it is already added.
#[derive(Debug, Clone, Serialize)]
pub struct Found {
    #[serde(flatten)]
    pub tv: Tv,
    pub added: bool,
}

/// Looks for TVs on this network, once, because the person asked to add one (about 4 s).
pub fn scan(db: &Path) -> Vec<Found> {
    let tvs = store::open(db).map(|c| added_tvs(&c, db)).unwrap_or_default();
    discover(4).into_iter().map(|tv| Found { added: tvs.iter().any(|k| k.is(&tv) || k.ip == tv.ip), tv }).collect()
}

/// Adds a TV the person picked from `scan`, and reads it right away (the TV then asks to allow
/// this computer).
pub fn add(db: &Path, tv: &Tv) -> Result<TvReport, String> {
    if tv.ip.parse::<std::net::IpAddr>().is_err() {
        return Err("That is not a TV MyDay found".into());
    }
    let conn = store::open(db).map_err(|e| e.to_string())?;
    let mut tvs = added_tvs(&conn, db);
    if !tvs.iter().any(|k| k.is(tv) || k.ip == tv.ip) {
        let clip = |s: &str| s.chars().take(80).collect::<String>();
        tvs.push(Known { id: clip(&tv.id), cast: tv.id.starts_with("cast-").then(|| clip(&tv.id)), name: clip(&tv.name), model: tv.model.as_deref().map(clip), ip: tv.ip.clone(), added_at: crate::capture::now_ms(), ..Default::default() });
        save_known(&conn, &tvs);
    }
    drop(conn);
    Ok(tick(db, true))
}

/// Forgets a TV. The time already read from it stays on the days it belongs to.
pub fn remove(db: &Path, id: &str) -> Result<TvReport, String> {
    let conn = store::open(db).map_err(|e| e.to_string())?;
    let mut tvs = added_tvs(&conn, db);
    tvs.retain(|k| k.id != id);
    save_known(&conn, &tvs);
    drop(conn);
    let mut r = report(db);
    r.tvs.retain(|t| t.tv.id != id);
    write_status(db, &r);
    Ok(r)
}

// ---------------------------------------------------------------------------------------------
// "Do you have a TV?"

/// Whether to ask now, and whether this ask offers "Never ask again".
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Prompt {
    pub show: bool,
    pub can_never: bool,
}

const DAY_MS: i64 = 24 * 3_600_000;

/// MyDay asks whether the person has an Android TV or Google TV: first on their second day, a week
/// after they wave that away, then a month after each later "not now". From the third ask on,
/// there is a "Never ask again". Never asked once a TV is added.
pub fn prompt(conn: &Connection, db: &Path, now: i64) -> Prompt {
    let hidden = Prompt { show: false, can_never: false };
    if !added_tvs(conn, db).is_empty() || myday::setting(conn, "tv_ask_never").as_deref() == Some("1") {
        return hidden;
    }
    let asked: i64 = myday::setting(conn, "tv_ask_count").and_then(|v| v.parse().ok()).unwrap_or(0);
    let due = match myday::setting(conn, "tv_ask_next").and_then(|v| v.parse::<i64>().ok()) {
        Some(next) => now >= next,
        // Never asked: from the day after the first run.
        None => myday::setting(conn, "first_run_at").and_then(|v| v.parse::<i64>().ok()).is_some_and(|first| now > first && myday::date_of(now) != myday::date_of(first)),
    };
    Prompt { show: due, can_never: due && asked >= 2 }
}

/// The answer to the ask: "yes" (they go to add one), "later", or "never".
pub fn prompt_answer(conn: &Connection, answer: &str, now: i64) -> Result<(), String> {
    let e = |e: rusqlite::Error| e.to_string();
    match answer {
        "never" => myday::set_setting(conn, "tv_ask_never", "1").map_err(e),
        "later" | "yes" => {
            let asked: i64 = myday::setting(conn, "tv_ask_count").and_then(|v| v.parse().ok()).unwrap_or(0) + 1;
            myday::set_setting(conn, "tv_ask_count", &asked.to_string()).map_err(e)?;
            // A week after the first "not now"; a month after every later one, and after a "yes"
            // that did not end with a TV added.
            let wait = if answer == "later" && asked == 1 { 7 * DAY_MS } else { 30 * DAY_MS };
            myday::set_setting(conn, "tv_ask_next", &(now + wait).to_string()).map_err(e)
        }
        _ => Err(format!("unknown answer {answer}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(name: &str) -> (PathBuf, Connection) {
        let dir = std::env::temp_dir().join(format!("myday-tv-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("myday.sqlite");
        let conn = store::open(&db).unwrap();
        (db, conn)
    }

    #[test]
    fn nothing_is_looked_for_until_a_tv_is_added_and_old_reads_are_taken_over() {
        let (db, conn) = fresh("known");
        // A fresh install: no TV, and a round does nothing (it returns at once, with no search).
        assert!(added_tvs(&conn, &db).is_empty() && !any_known(&db));
        let t = std::time::Instant::now();
        assert!(tick(&db, true).tvs.is_empty());
        assert!(t.elapsed() < Duration::from_secs(2), "no 4 s search of the network");
        // An older build had read one TV and merely seen another: only the one it read is taken over.
        let (db, conn) = fresh("takeover");
        std::fs::write(
            status_path(&db),
            r#"{"adb":null,"at":1,"tvs":[
                {"id":"tv-SER123","name":"Living room TV","model":"Smart TV Pro","ip":"192.168.1.20","adb_port":true,"current_app":null,"state":"ok","last_pull":1700000000000,"last_try":1700000000000,"added":3,"error":null,"history_from":null},
                {"id":"cast-abcdef012345","name":"Neighbour TV","model":"TV","ip":"192.168.1.30","adb_port":false,"current_app":null,"state":"no_adb_port","last_pull":null,"last_try":null,"added":null,"error":null,"history_from":null}]}"#,
        )
        .unwrap();
        let tvs = added_tvs(&conn, &db);
        assert_eq!(tvs.iter().map(|k| k.id.as_str()).collect::<Vec<_>>(), vec!["tv-SER123"]);
        assert_eq!(report(&db).tvs.len(), 1);
        // Forgetting it leaves none, and it does not come back from the old status file.
        assert!(remove(&db, "tv-SER123").unwrap().tvs.is_empty());
        assert!(added_tvs(&conn, &db).is_empty());
        for d in [db.parent().unwrap()] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn an_added_tv_is_known_again_by_its_hardware_not_its_address() {
        let mut k = Known { id: "cast-abcdef012345".into(), cast: Some("cast-abcdef012345".into()), name: "Living room TV".into(), model: Some("Smart TV Pro".into()), ip: "192.168.1.20".into(), ..Default::default() };
        let tv = |id: &str, name: &str, model: &str, ip: &str| Tv { id: id.into(), name: name.into(), model: Some(model.into()), ip: ip.into(), ..Default::default() };
        // The same Cast id at a new address is the same TV; another TV at the old address is not.
        assert!(k.is(&tv("cast-abcdef012345", "Renamed", "Smart TV Pro", "192.168.1.77")));
        assert!(!k.is(&tv("cast-999999999999", "Living room TV", "Smart TV Pro", "192.168.1.20")));
        // No Cast id on either side: the name and model together.
        k.cast = None;
        assert!(k.is(&tv("ip-192.168.1.77", "Living room TV", "Smart TV Pro", "192.168.1.77")));
        assert!(!k.is(&tv("ip-192.168.1.20", "Living room TV", "Other model", "192.168.1.20")));
    }

    #[test]
    fn the_tv_question_comes_on_day_two_then_a_week_then_monthly_with_never() {
        let (db, conn) = fresh("prompt");
        let day0 = myday::day_bounds("2026-12-01").unwrap().0 + 10 * 3_600_000;
        let hidden = Prompt { show: false, can_never: false };
        // No first run recorded yet, and on the first day: not asked.
        assert_eq!(prompt(&conn, &db, day0), hidden);
        myday::set_setting(&conn, "first_run_at", &day0.to_string()).unwrap();
        assert_eq!(prompt(&conn, &db, day0 + 8 * 3_600_000), hidden);
        // The second day: asked, without "never".
        let day1 = day0 + DAY_MS;
        assert_eq!(prompt(&conn, &db, day1), Prompt { show: true, can_never: false });
        prompt_answer(&conn, "later", day1).unwrap();
        assert_eq!(prompt(&conn, &db, day1 + 6 * DAY_MS), hidden);
        // A week later: asked again, still without "never".
        let week = day1 + 7 * DAY_MS;
        assert_eq!(prompt(&conn, &db, week), Prompt { show: true, can_never: false });
        prompt_answer(&conn, "later", week).unwrap();
        assert_eq!(prompt(&conn, &db, week + 29 * DAY_MS), hidden);
        // A month later: the ask that offers "Never ask again".
        let month = week + 30 * DAY_MS;
        assert_eq!(prompt(&conn, &db, month), Prompt { show: true, can_never: true });
        prompt_answer(&conn, "later", month).unwrap();
        assert_eq!(prompt(&conn, &db, month + 30 * DAY_MS), Prompt { show: true, can_never: true });
        prompt_answer(&conn, "never", month + 30 * DAY_MS).unwrap();
        assert_eq!(prompt(&conn, &db, month + 400 * DAY_MS), hidden);
        assert!(prompt_answer(&conn, "maybe", 0).is_err());
        // Someone with a TV is never asked.
        let (db2, conn2) = fresh("prompt-has-tv");
        myday::set_setting(&conn2, "first_run_at", &day0.to_string()).unwrap();
        save_known(&conn2, &[Known { id: "tv-1".into(), name: "TV".into(), ip: "192.168.1.20".into(), ..Default::default() }]);
        assert_eq!(prompt(&conn2, &db2, month), hidden);
        // "Yes" without adding one: asked again in a month, not the next day.
        let (db3, conn3) = fresh("prompt-yes");
        myday::set_setting(&conn3, "first_run_at", &day0.to_string()).unwrap();
        prompt_answer(&conn3, "yes", day1).unwrap();
        assert_eq!(prompt(&conn3, &db3, day1 + 8 * DAY_MS), hidden);
        assert!(prompt(&conn3, &db3, day1 + 30 * DAY_MS).show);
        for d in [db, db2, db3] {
            let _ = std::fs::remove_dir_all(d.parent().unwrap());
        }
    }

    const CHECKIN: &str = "    events
      time=1795136400000 type=SCREEN_INTERACTIVE package=android flags=0x0
      time=1795136400100 type=ACTIVITY_RESUMED package=com.google.android.apps.tv.launcherx class=x flags=0x0
      time=1795136410000 type=ACTIVITY_RESUMED package=com.google.android.youtube.tv class=y flags=0x0
      time=1795139050000 type=ACTIVITY_RESUMED package=com.google.android.apps.tv.dreamx class=d flags=0x0
      time=1795139170000 type=ACTIVITY_RESUMED package=com.amazon.amazonvideo.livingroom class=z flags=0x0
      time=1795142000000 type=SCREEN_NON_INTERACTIVE package=android flags=0x0
      time=1795142001000 type=ACTIVITY_RESUMED package=com.google.android.apps.tv.launcherx class=x flags=0x0
";

    #[test]
    fn checkin_sessions() {
        let recs = parse(CHECKIN, 0);
        let s = sessions(&recs, 1795200000000);
        let names: Vec<_> = s.iter().map(|x| (x.2.as_str(), (x.1 - x.0) / 60_000)).collect();
        assert_eq!(names, vec![("com.google.android.youtube.tv", 44), ("com.amazon.amazonvideo.livingroom", 47)]);
    }

    #[test]
    fn local_stamps_use_the_tv_offset() {
        // 17:03:00 on a TV set to UTC-4 is 21:03 UTC.
        let r = parse("    time=\"2026-11-21 17:03:00\" type=ACTIVITY_RESUMED package=com.plexapp.android class=a flags=0x0", -240);
        assert_eq!(r[0].0, chrono::DateTime::parse_from_rfc3339("2026-11-21T21:03:00Z").unwrap().timestamp_millis());
        assert_eq!(parse_offset("-0400"), Some(-240));
        assert_eq!(parse_offset("+0530"), Some(330));
    }

    #[test]
    fn app_comes_back_before_the_screen() {
        let recs = parse(
            "time=1000000 type=SCREEN_NON_INTERACTIVE package=android
time=5000000 type=ACTIVITY_RESUMED package=com.plexapp.android
time=5001000 type=SCREEN_INTERACTIVE package=android
time=7000000 type=SCREEN_NON_INTERACTIVE package=android",
            0,
        );
        let s = sessions(&recs, 9_000_000);
        assert_eq!(s, vec![(5_001_000, 7_000_000, "com.plexapp.android".to_string())]);
    }

    #[test]
    fn open_session_runs_to_now_and_names() {
        let recs = parse("time=1000000 type=ACTIVITY_RESUMED package=com.plexapp.android", 0);
        assert_eq!(sessions(&recs, 4_600_000)[0].1, 4_600_000);
        let c = Catalog::shipped();
        assert_eq!(label_of("com.plexapp.android", &c).0, "Plex");
        assert_eq!(label_of("com.example.tv.cooltv", &c), ("Cooltv".to_string(), "play".to_string()));
        assert_eq!(app_name("tv.plex.app.MainApplication"), "Plex");
    }

    #[test]
    fn video_apps_on_tv_are_play_with_proper_names() {
        let c = Catalog::shipped();
        for (pkg, name) in [("com.google.android.youtube.tv", "YouTube"), ("com.google.android.youtube.tvunplugged", "YouTube"), ("com.netflix.ninja", "Netflix"), ("com.amazon.amazonvideo.livingroom", "Prime Video")] {
            assert_eq!(label_of(pkg, &c), (name.to_string(), "play".to_string()), "{pkg}");
        }
    }
}

#[cfg(test)]
mod real {
    /// `MYDAY_DB=<copy> cargo test real_tv -- --ignored --nocapture` (a TV on the network, this
    /// Mac allowed on it).
    #[test]
    #[ignore]
    fn real_tv() {
        let db = std::path::PathBuf::from(std::env::var("MYDAY_DB").unwrap());
        let r = super::tick(&db, true);
        println!("{}", serde_json::to_string_pretty(&r).unwrap());
        let conn = crate::store::open(&db).unwrap();
        for day in ["2026-11-20", "2026-11-21"] {
            let (s, e) = crate::myday::day_bounds(day).unwrap();
            let mut tot: std::collections::BTreeMap<String, i64> = Default::default();
            for ev in crate::myday::events(&conn, s, e).unwrap().iter().filter(|e| e.kind == "tv.app") {
                println!("{day} {} to {} {:?}", chrono::DateTime::from_timestamp_millis(ev.start).unwrap().with_timezone(&chrono::Local).format("%H:%M"), chrono::DateTime::from_timestamp_millis(ev.end).unwrap().with_timezone(&chrono::Local).format("%H:%M"), ev.label);
                *tot.entry(ev.label.clone().unwrap_or_default()).or_default() += (ev.end.min(e) - ev.start.max(s)) / 60_000;
            }
            println!("{day} totals {tot:?}");
            let v = crate::myday::build_day(&conn, day, crate::capture::now_ms()).unwrap();
            println!("{day} tv lane {:?}", v.day.lanes.iter().find(|l| l.id == "tv").map(|l| l.segments.len()));
        }
    }
}
