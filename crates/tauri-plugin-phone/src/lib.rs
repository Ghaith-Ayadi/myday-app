//! Myday's iPhone sources, in Swift (`ios/Sources`), called from the app's Rust side:
//! Apple Health (sleep, workouts, steps), visits (Always location), the pairing QR scanner, the
//! iCloud Drive "Myday" folder (picked once in Files), and Bonjour discovery of the Mac.
//! On other platforms every call answers "unavailable".

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Runtime};

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_phone);

/// One Health sample or workout.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthSample {
    /// Unique per sample (Health's UUID).
    pub id: String,
    /// sleep | workout | steps | mindful
    pub kind: String,
    pub start: i64,
    pub end: i64,
    #[serde(default)]
    pub value: Option<f64>,
    /// Workout type, sleep stage.
    #[serde(default)]
    pub label: Option<String>,
    /// The device or app that recorded it ("Apple Watch").
    #[serde(default)]
    pub source: Option<String>,
}

/// One Health read: the new samples, and per type (sleep, workout, mindful) the anchor to pass
/// next time, once the samples are saved. A type in `reset` had an anchor Health refused: drop it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HealthRead {
    pub samples: Vec<HealthSample>,
    #[serde(default)]
    pub anchors: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub reset: Vec<String>,
    /// Health refused the read (or part of it) because the phone is locked: nothing is lost, the
    /// anchors stay, and the same samples come with the next read.
    #[serde(default)]
    pub locked: bool,
}

/// An app or device that wrote sleep, steps or workouts to Health in the last 30 days.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HealthSource {
    /// Its app id ("com.garmin.connect.mobile"; Apple's own devices are "com.apple.health.<id>").
    pub bundle: String,
    pub name: String,
    /// The model that recorded its newest sample ("Watch7,1"), when Health knows it.
    #[serde(default)]
    pub product: Option<String>,
    /// sleep | steps | workout
    #[serde(default)]
    pub kinds: Vec<String>,
    /// When its newest sample ended (Unix ms).
    pub last: i64,
    /// When its newest sleep sample ended, if it wrote sleep.
    #[serde(default)]
    pub sleep_last: Option<i64>,
}

/// Why the sync loop woke: "health" (sleep or a workout written), "steps" (Health's hourly word
/// on new steps, the regular wake of a closed app), "visit", "unlock", "background", "foreground"
/// or "timer", and whether the app is in the background (where iOS gives it about 30 seconds).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Wake {
    pub reason: String,
    #[serde(default)]
    pub background: bool,
}

/// A stretch the iPhone was moving: walking, running, cycling or in a vehicle, as its own motion
/// activity says with medium or high confidence.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MotionStretch {
    pub start: i64,
    pub end: i64,
    /// walking | running | cycling | automotive
    pub kind: String,
}

/// One motion read: Motion & Fitness's state (granted | denied | unknown | unavailable), the
/// stretches when granted, and whether MyDay was on screen at the time.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MotionRead {
    pub status: String,
    #[serde(default)]
    pub stretches: Vec<MotionStretch>,
    #[serde(default)]
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Visit {
    pub id: String,
    pub arrived: i64,
    /// 0 while still there.
    pub departed: i64,
    /// Rounded coordinates, kept on the phone only (in a file left out of its backups).
    pub lat: f64,
    pub lon: f64,
    /// A name Apple's geocoder gave the place in older versions. No longer looked up or used.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Permissions {
    /// unknown | granted | denied | unavailable
    pub health: String,
    pub location: String,
    pub screen_time: String,
    pub camera: String,
    /// Motion & Fitness: granted | denied | unknown | unavailable.
    #[serde(default)]
    pub motion: String,
    /// Whether iOS lets MyDay itself run in the background: available | denied | restricted.
    /// Denied is the main Background App Refresh switch (or MyDay's own) or Low Power Mode.
    #[serde(default)]
    pub background_refresh: String,
    #[serde(default)]
    pub low_power: bool,
}

#[derive(Debug)]
pub enum Error {
    Unavailable,
    Plugin(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unavailable => f.write_str("only on the iPhone"),
            Error::Plugin(e) => f.write_str(e),
        }
    }
}

pub struct Phone<R: Runtime> {
    #[cfg(target_os = "ios")]
    handle: tauri::plugin::PluginHandle<R>,
    #[cfg(not(target_os = "ios"))]
    _r: std::marker::PhantomData<fn() -> R>,
}

#[derive(Serialize)]
struct Since {
    since: i64,
}

#[derive(Serialize)]
struct HealthArgs<'a> {
    since: i64,
    anchors: &'a std::collections::HashMap<String, String>,
}

#[derive(Serialize)]
struct WaitArgs {
    seconds: f64,
}

#[derive(Serialize)]
struct Url<'a> {
    url: &'a str,
}

#[derive(Serialize)]
struct Seed<'a> {
    seed: &'a str,
}

#[derive(Serialize)]
struct Post<'a> {
    url: &'a str,
    body: &'a str,
}

#[derive(Serialize)]
struct Group {
    group: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Share<'a> {
    png: &'a str,
    name: &'a str,
    link: Option<&'a str>,
    instagram: bool,
    instagram_app_id: Option<&'a str>,
}

#[derive(Deserialize)]
struct Value<T> {
    value: T,
}

/// One look for the Mac on this Wi-Fi: each Mac found as "ip:port" (or "host:port" when it gave
/// no IPv4 address), and why nothing was found when Bonjour said so (Local Network off, say).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MacScan {
    #[serde(default)]
    pub value: Vec<String>,
    #[serde(default)]
    pub error: Option<String>,
}

impl<R: Runtime> Phone<R> {
    #[allow(unused_variables)]
    fn call<T: DeserializeOwned, P: Serialize>(&self, method: &str, payload: P) -> Result<T, Error> {
        self.call_whole::<Value<T>, P>(method, payload).map(|v| v.value)
    }

    /// The whole answer, for calls that give more than `value`.
    #[allow(unused_variables)]
    fn call_whole<T: DeserializeOwned, P: Serialize>(&self, method: &str, payload: P) -> Result<T, Error> {
        #[cfg(target_os = "ios")]
        {
            self.handle.run_mobile_plugin::<T>(method, payload).map_err(|e| Error::Plugin(e.to_string()))
        }
        #[cfg(not(target_os = "ios"))]
        {
            Err(Error::Unavailable)
        }
    }

    pub fn permissions(&self) -> Result<Permissions, Error> {
        self.call("permissions", ())
    }

    /// Shows Health's permission sheet for sleep, workouts, steps and mindful minutes (read only),
    /// then iOS's Motion & Fitness sheet (when you were moving), if not asked before.
    pub fn request_health(&self) -> Result<String, Error> {
        self.call("requestHealth", ())
    }

    /// Samples that ended after `since` (Unix ms).
    /// Steps since `since` (by date), and sleep, workouts and mindful minutes Health added after
    /// `anchors` (all of the past 30 days for a type with none), plus the past 3 days of each.
    pub fn health_read(&self, since: i64, anchors: &std::collections::HashMap<String, String>) -> Result<HealthRead, Error> {
        self.call("healthRead", HealthArgs { since, anchors })
    }

    /// Who wrote sleep, steps or workouts to Health lately (only what MyDay may read).
    pub fn health_sources(&self) -> Result<Vec<HealthSource>, Error> {
        self.call("healthSources", ())
    }

    /// Blocks until Health, a visit or the app moving to or from the background wakes the sync
    /// loop, or `seconds` pass.
    pub fn wait_wake(&self, seconds: u64) -> Result<Wake, Error> {
        self.call("waitWake", WaitArgs { seconds: seconds as f64 })
    }

    /// The loop has read and sent what woke it: ends the app's background time.
    pub fn background_done(&self) -> Result<bool, Error> {
        self.call("backgroundDone", ())
    }

    /// iOS's crash reports for MyDay (MetricKit) that arrived since the last call: a native crash
    /// (Swift, WebKit, an abort) that killed the app before it could save a report of its own.
    pub fn take_crashes(&self) -> Result<Vec<serde_json::Value>, Error> {
        self.call("takeCrashes", ())
    }

    /// When the iPhone was moving since `since` (at most the past two days), and whether MyDay is
    /// on screen. Never asks for Motion & Fitness itself: that comes with Health (`request_health`).
    pub fn motion_since(&self, since: i64) -> Result<MotionRead, Error> {
        self.call("motionSince", Since { since })
    }

    /// Asks for Always location and starts monitoring visits (low power, no GPS tracking).
    pub fn request_location(&self) -> Result<String, Error> {
        self.call("requestLocation", ())
    }

    /// Visits recorded since `since`.
    pub fn visits_since(&self, since: i64) -> Result<Vec<Visit>, Error> {
        self.call("visitsSince", Since { since })
    }

    /// Opens the camera and returns the first Myday pairing QR code it sees, or None if cancelled.
    pub fn scan_qr(&self) -> Result<Option<String>, Error> {
        self.call("scanQr", ())
    }

    /// Opens an https link in Safari, or this app's page in Settings for "app-settings:".
    pub fn open_url(&self, url: &str) -> Result<bool, Error> {
        self.call("openUrl", Url { url })
    }

    /// Lets you pick the "Myday" folder in iCloud Drive once; returns its path (access is kept
    /// with a bookmark and reopened on every launch).
    pub fn pick_folder(&self) -> Result<Option<String>, Error> {
        self.call("pickFolder", ())
    }

    /// The folder picked before, reopened, or None.
    pub fn folder(&self) -> Result<Option<String>, Error> {
        self.call("folder", ())
    }

    /// Hands a story PNG (base64) to Instagram Stories, when `instagram` and an app id are given
    /// and Instagram is installed, else to the share sheet. `link` goes on the clipboard. Returns
    /// "instagram", the activity picked, or "cancelled".
    pub fn share_image(&self, png: &str, name: &str, link: Option<&str>, instagram: bool, instagram_app_id: Option<&str>) -> Result<String, Error> {
        self.call("shareImage", Share { png, name, link, instagram, instagram_app_id })
    }

    /// This iPhone's id from the Keychain, which outlives the app's files; the first call stores
    /// `seed` (the id the database has).
    pub fn stable_id(&self, seed: &str) -> Result<String, Error> {
        self.call("stableId", Seed { seed })
    }

    /// POSTs a JSON body with URLSession (15 s timeout) and returns the HTTP status. Used for
    /// opt-in telemetry, since iOS apps cannot run `curl`.
    pub fn post_json(&self, url: &str, body: &str) -> Result<u16, Error> {
        self.call("postJson", Post { url, body })
    }

    /// Macs on this Wi-Fi in the sync group, as "host:port".
    pub fn peers(&self, group: &str) -> Result<Vec<String>, Error> {
        self.call("peers", Group { group: group.to_string() })
    }

    /// `peers`, with the reason when none was found.
    pub fn find_macs(&self, group: &str) -> Result<MacScan, Error> {
        self.call_whole("peers", Group { group: group.to_string() })
    }
}

pub trait PhoneExt<R: Runtime> {
    fn phone(&self) -> &Phone<R>;
}

impl<R: Runtime, T: Manager<R>> PhoneExt<R> for T {
    fn phone(&self) -> &Phone<R> {
        self.state::<Phone<R>>().inner()
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("phone")
        .setup(|app, _api| {
            #[cfg(target_os = "ios")]
            {
                let handle = _api.register_ios_plugin(init_plugin_phone)?;
                app.manage(Phone { handle });
            }
            #[cfg(not(target_os = "ios"))]
            app.manage(Phone::<R> { _r: std::marker::PhantomData });
            Ok(())
        })
        .build()
}
