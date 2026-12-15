//! The profiles a Chrome-family browser has, read from its own `Local State` file, so a window
//! title only ever yields a profile the browser really has. Chrome writes more than the profile at
//! the end of a window title ("Audio playing", "High memory usage - 954 MB", localized variants of
//! both), and no list of those can be complete; the browser's list of its own profiles is.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Where each Chrome-family browser keeps `Local State`, under the home folder.
const STATE_DIRS: &[(&str, &str)] = &[
    ("com.google.Chrome", "Library/Application Support/Google/Chrome"),
    ("com.google.Chrome.beta", "Library/Application Support/Google/Chrome Beta"),
    ("com.google.Chrome.dev", "Library/Application Support/Google/Chrome Dev"),
    ("com.brave.Browser", "Library/Application Support/BraveSoftware/Brave-Browser"),
    ("com.microsoft.edgemac", "Library/Application Support/Microsoft Edge"),
    ("com.vivaldi.Vivaldi", "Library/Application Support/Vivaldi"),
    ("org.chromium.Chromium", "Library/Application Support/Chromium"),
];

/// How long a read of `Local State` is trusted before a title naming no known profile re-reads
/// it (a profile added since).
const FRESH: Duration = Duration::from_secs(60);

static CACHE: Mutex<Option<HashMap<String, (Instant, Option<Vec<String>>)>>> = Mutex::new(None);

/// The names a profile shows in window titles, from a `Local State` file's contents: the profile
/// name, and "<given name> (<profile name>)" when it is signed in with a Google account.
pub fn names_in(local_state: &str) -> Option<Vec<String>> {
    let state: serde_json::Value = serde_json::from_str(local_state).ok()?;
    let cache = state.get("profile")?.get("info_cache")?.as_object()?;
    let mut out = Vec::new();
    for info in cache.values() {
        let name = info.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let given = info.get("gaia_given_name").and_then(|v| v.as_str()).unwrap_or("");
        if !name.trim().is_empty() {
            out.push(name.to_string());
            if !given.trim().is_empty() {
                out.push(format!("{given} ({name})"));
            }
        }
    }
    Some(out)
}

/// Whether `candidate` is one of `names`, ignoring case and runs of spaces.
pub fn is_one_of(candidate: &str, names: &[String]) -> bool {
    let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let c = norm(candidate);
    !c.is_empty() && names.iter().any(|n| norm(n) == c)
}

fn read(bundle_id: &str) -> Option<Vec<String>> {
    let (_, dir) = STATE_DIRS.iter().find(|(b, _)| *b == bundle_id)?;
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    names_in(&std::fs::read_to_string(home.join(dir).join("Local State")).ok()?)
}

/// Whether the browser has a profile shown as `candidate`. When its `Local State` cannot be read
/// (an unknown Chromium browser, or no file) the title is trusted as before.
pub fn is_profile(bundle_id: &str, candidate: &str) -> bool {
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = guard.get_or_insert_with(HashMap::new);
    let mut names = match cache.get(bundle_id) {
        Some((at, names)) => (*at, names.clone()),
        None => {
            let n = read(bundle_id);
            cache.insert(bundle_id.to_string(), (Instant::now(), n.clone()));
            (Instant::now(), n)
        }
    };
    if names.1.as_deref().is_some_and(|n| !is_one_of(candidate, n)) && names.0.elapsed() > FRESH {
        names = (Instant::now(), read(bundle_id));
        cache.insert(bundle_id.to_string(), names.clone());
    }
    match names.1 {
        Some(n) => is_one_of(candidate, &n),
        None => !candidate.trim().is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_come_from_the_browsers_own_profile_list() {
        let state = r#"{"profile":{"info_cache":{
            "Default":{"name":"🟡 Personal","gaia_given_name":"Ghaith"},
            "Profile 1":{"name":"altavia.io","gaia_given_name":"Ghaith "},
            "Profile 2":{"name":"Work","gaia_given_name":""}}}}"#;
        let names = names_in(state).unwrap();
        assert!(is_one_of("Ghaith (🟡 Personal)", &names));
        assert!(is_one_of("Ghaith  (altavia.io)", &names));
        assert!(is_one_of("Work", &names));
        // What Chrome adds to a title is never a profile.
        assert!(!is_one_of("954 MB", &names));
        assert!(!is_one_of("High memory usage", &names));
        assert!(!is_one_of("", &names));
        assert_eq!(names_in("not json"), None);
    }
}
