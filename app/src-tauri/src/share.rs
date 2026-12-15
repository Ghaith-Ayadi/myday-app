//! "Share your day" on the Mac: the story PNG drawn in the webview is saved to Downloads, or
//! handed to the macOS share menu (AirDrop, Messages, Photos...). The link goes on the clipboard.

use base64::Engine;
use std::path::PathBuf;

#[derive(serde::Deserialize, Clone, Copy)]
pub struct Anchor {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

fn safe_name(name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_alphanumeric() || " .()-_".contains(c) { c } else { ' ' }).collect();
    let n = n.trim().to_string();
    if n.to_lowercase().ends_with(".png") && n.len() > 4 {
        n
    } else {
        "MyDay.png".into()
    }
}

/// `dir/name`, or `name (2)` and so on when it exists.
fn free_path(dir: &std::path::Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let stem = name.trim_end_matches(".png");
    (2..1000).map(|i| dir.join(format!("{stem} ({i}).png"))).find(|p| !p.exists()).unwrap_or(p)
}

fn copy_link(link: &str) {
    use std::io::Write;
    if let Ok(mut c) = std::process::Command::new("/usr/bin/pbcopy").stdin(std::process::Stdio::piped()).spawn() {
        if let Some(mut i) = c.stdin.take() {
            let _ = i.write_all(link.as_bytes());
        }
        let _ = c.wait();
    }
}

/// `mode` "save": to Downloads, shown in Finder; returns the path. "share": the share menu at
/// `anchor` (CSS pixels in the window); returns "shown".
#[tauri::command]
#[allow(unused_variables)]
pub async fn share_story(
    window: tauri::WebviewWindow,
    png: String,
    name: String,
    mode: String,
    link: Option<String>,
    instagram_app_id: Option<String>,
    anchor: Option<Anchor>,
) -> Result<String, String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(png.as_bytes()).map_err(|e| e.to_string())?;
    let name = safe_name(&name);
    if let Some(l) = link.as_deref() {
        copy_link(l);
    }
    if mode == "save" {
        let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("No home folder")?;
        let dir = home.join("Downloads");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = free_path(&dir, &name);
        std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
        let _ = std::process::Command::new("/usr/bin/open").arg("-R").arg(&path).spawn();
        return Ok(path.to_string_lossy().into_owned());
    }
    let dir = std::env::temp_dir().join("MyDay Share");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(&name);
    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    show_picker(&window, path, anchor)
}

#[cfg(target_os = "macos")]
fn show_picker(window: &tauri::WebviewWindow, path: PathBuf, anchor: Option<Anchor>) -> Result<String, String> {
    let view = window.ns_view().map_err(|e| e.to_string())? as usize;
    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    window
        .run_on_main_thread(move || {
            use objc2::rc::Retained;
            use objc2::runtime::AnyObject;
            use objc2::{AllocAnyThread, MainThreadMarker};
            use objc2_app_kit::{NSSharingServicePicker, NSView};
            use objc2_foundation::{NSArray, NSPoint, NSRect, NSRectEdge, NSSize, NSString, NSURL};
            let r = (|| {
                MainThreadMarker::new().ok_or("not on the main thread")?;
                // SAFETY: Tauri's window content view, alive while the window is.
                let view: &NSView = unsafe { (view as *const NSView).as_ref() }.ok_or("no view")?;
                let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
                let item: Retained<AnyObject> = url.into();
                let items = NSArray::from_retained_slice(&[item]);
                let picker = unsafe { NSSharingServicePicker::initWithItems(NSSharingServicePicker::alloc(), &items) };
                let b = view.bounds();
                let a = anchor.unwrap_or(Anchor { x: b.size.width / 2.0, y: b.size.height - 60.0, w: 1.0, h: 1.0 });
                let y = if view.isFlipped() { a.y } else { b.size.height - a.y - a.h };
                let rect = NSRect::new(NSPoint::new(a.x, y), NSSize::new(a.w.max(1.0), a.h.max(1.0)));
                picker.showRelativeToRect_ofView_preferredEdge(rect, view, NSRectEdge::MaxY);
                // The picker lives until it closes; keep it alive past this scope.
                std::mem::forget(picker);
                Ok::<(), String>(())
            })();
            let _ = tx.send(r);
        })
        .map_err(|e| e.to_string())?;
    rx.recv_timeout(std::time::Duration::from_secs(5)).map_err(|e| e.to_string())??;
    Ok("shown".into())
}

#[cfg(not(target_os = "macos"))]
fn show_picker(_window: &tauri::WebviewWindow, path: PathBuf, _anchor: Option<Anchor>) -> Result<String, String> {
    Ok(path.to_string_lossy().into_owned())
}
