//! Myday: where each minute of your day went. One crate for the Mac app and the iPhone app; the
//! day model, labels and merge live in `myday-core`.

#[cfg(desktop)]
mod backfill;
#[cfg(desktop)]
#[cfg(desktop)]
mod biome;
mod capture;
mod commands;
#[cfg(desktop)]
mod contribute;
#[cfg(desktop)]
mod desktop;
#[cfg(desktop)]
pub mod dev_api;
#[cfg(desktop)]
mod discover;
pub mod mcp;
#[cfg(desktop)]
mod menubar;
#[cfg(mobile)]
mod mobile;
mod myday;
#[cfg(test)]
mod matcher_report;
mod rules;
#[cfg(desktop)]
mod screens;
#[cfg(desktop)]
mod share;
mod store;
mod sync;
mod telemetry;
#[cfg(desktop)]
mod tv;
#[cfg(desktop)]
mod updates;

#[cfg(desktop)]
pub(crate) use desktop::{popover_open, stop_capture};

/// Prints one day's view as JSON (debug and checking; reads the same database as the app).
pub fn dump_day(date: Option<String>) {
    let path = store::default_path();
    store::migrate_from_uptime(&path);
    match store::open(&path).map_err(|e| e.to_string()).and_then(|c| myday::build_day(&c, &date.unwrap_or_else(myday::today), capture::now_ms())) {
        Ok(v) => println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default()),
        Err(e) => eprintln!("{e}"),
    }
}

/// `myday --build-info`: the version, and whether this copy updates itself from the release feed.
/// The release script checks it before publishing, so a release that could not update is never shipped.
pub fn build_info() -> String {
    #[cfg(desktop)]
    let official = updates::official();
    #[cfg(not(desktop))]
    let official = false;
    format!("{{\"version\":\"{}\",\"official\":{official}}}", env!("CARGO_PKG_VERSION"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(desktop)]
    desktop::run();
    #[cfg(mobile)]
    mobile::run();
}
