//! The Slack workspace on screen, from Slack's own saved state
//! (`~/Library/Application Support/Slack/storage/root-state.json`): `workspacesMeta.selectedWorkspaceId`
//! points into `workspaces`, which carries each workspace's name. The channel comes from the window
//! title, read like any other app's.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use serde::Deserialize;

pub const BUNDLE_ID: &str = "com.tinyspeck.slackmacgap";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RootState {
    workspaces_meta: Option<Meta>,
    #[serde(default)]
    workspaces: std::collections::HashMap<String, Workspace>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Meta {
    selected_workspace_id: Option<String>,
}

#[derive(Deserialize)]
struct Workspace {
    name: Option<String>,
    domain: Option<String>,
    icon: Option<std::collections::HashMap<String, serde_json::Value>>,
}

/// Each workspace's name and the address of its largest icon.
pub fn workspace_icons(path: &std::path::Path) -> Vec<(String, String)> {
    #[derive(Deserialize)]
    struct Root {
        workspaces: Option<std::collections::HashMap<String, Workspace>>,
    }
    let Ok(bytes) = std::fs::read(path) else { return Vec::new() };
    let Ok(root) = serde_json::from_slice::<Root>(&bytes) else { return Vec::new() };
    root.workspaces
        .unwrap_or_default()
        .into_values()
        .filter_map(|w| {
            let name = w.name.filter(|n| !n.trim().is_empty())?;
            let icon = w.icon?;
            let url = icon
                .iter()
                .filter_map(|(k, v)| Some((k.strip_prefix("image_")?.parse::<u32>().ok()?, v.as_str()?.to_string())))
                .max_by_key(|(size, _)| *size)?
                .1;
            Some((name, url))
        })
        .collect()
}

pub struct SlackState {
    path: PathBuf,
    modified: Option<SystemTime>,
    last_check: Option<Instant>,
    workspace: Option<String>,
}

impl SlackState {
    pub fn new(path: PathBuf) -> Self {
        SlackState { path, modified: None, last_check: None, workspace: None }
    }

    pub fn default_path() -> PathBuf {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join("Library/Application Support/Slack/storage/root-state.json")
    }

    /// Name of the selected workspace, re-read when the file changes (checked at most every 2s).
    pub fn workspace(&mut self) -> Option<String> {
        if self.last_check.map_or(true, |t| t.elapsed() >= Duration::from_secs(2)) {
            self.last_check = Some(Instant::now());
            let modified = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
            if modified != self.modified {
                self.modified = modified;
                self.workspace = std::fs::read(&self.path).ok().and_then(|b| parse(&b));
            }
        }
        self.workspace.clone()
    }
}

/// "build-pipeline (Channel) - Pinecrest - Slack" gives "#build-pipeline"; a DM gives the
/// person's name. Anything else is returned without the workspace and app suffix.
pub fn conversation(window_title: &str) -> Option<String> {
    // Slack marks unread activity with a leading "!" or "*"; it is not part of the name.
    let first = window_title.split(" - ").next()?.trim().trim_start_matches(['!', '*']).trim();
    if first.is_empty() || first.eq_ignore_ascii_case("Slack") {
        return None;
    }
    for (suffix, prefix) in [(" (Channel)", "#"), (" (Private)", "#"), (" (DM)", ""), (" (Group DM)", "")] {
        if let Some(name) = first.strip_suffix(suffix) {
            return Some(format!("{prefix}{}", name.trim()));
        }
    }
    Some(first.to_string())
}

fn parse(bytes: &[u8]) -> Option<String> {
    let state: RootState = serde_json::from_slice(bytes).ok()?;
    let id = state.workspaces_meta?.selected_workspace_id?;
    let ws = state.workspaces.get(&id)?;
    ws.name.clone().or_else(|| ws.domain.clone()).filter(|n| !n.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_selected_workspace_name() {
        let json = br#"{"workspacesMeta":{"selectedWorkspaceId":"T2"},"workspaces":{
            "T1":{"name":"Altavia","domain":"altavia"},"T2":{"name":"Glade Software","domain":"gladek12","icon":{}}},
            "teams":{},"settings":{"x":1}}"#;
        assert_eq!(parse(json).as_deref(), Some("Glade Software"));
    }

    #[test]
    fn workspace_icons_take_the_largest() {
        let path = std::env::temp_dir().join(format!("uptime-slack-{}.json", std::process::id()));
        std::fs::write(&path, br#"{"workspaces":{"T1":{"name":"Altavia","icon":{"image_68":"https://a/68.png","image_88":"https://a/88.png"}},"T2":{"name":"NoIcon"}}}"#).unwrap();
        assert_eq!(workspace_icons(&path), vec![("Altavia".to_string(), "https://a/88.png".to_string())]);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn falls_back_to_domain_and_survives_junk() {
        assert_eq!(parse(br#"{"workspacesMeta":{"selectedWorkspaceId":"T1"},"workspaces":{"T1":{"domain":"altavia"}}}"#).as_deref(), Some("altavia"));
        assert_eq!(parse(br#"{"workspacesMeta":{"selectedWorkspaceId":"T9"},"workspaces":{}}"#), None);
        assert_eq!(parse(b"not json"), None);
    }

    #[test]
    fn conversation_from_window_title() {
        assert_eq!(conversation("build-pipeline (Channel) - Pinecrest - Slack").as_deref(), Some("#build-pipeline"));
        assert_eq!(conversation("Jane Doe (DM) - Altavia - Slack").as_deref(), Some("Jane Doe"));
        assert_eq!(conversation("Threads - Altavia - Slack").as_deref(), Some("Threads"));
        assert_eq!(conversation("Slack"), None);
        assert_eq!(conversation("! Threads - Altavia - Slack").as_deref(), Some("Threads"));
        assert_eq!(conversation("* general (Channel) - Altavia - Slack").as_deref(), Some("#general"));
    }

    #[test]
    #[ignore]
    fn slack_live() {
        println!("workspace={:?}", SlackState::new(SlackState::default_path()).workspace());
    }
}
