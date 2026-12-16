//! The only file that talks to macOS. Each probe is cheap and fails soft: a missing permission or
//! an app that does not answer gives `None`, never a stalled sampler.

use std::ffi::c_void;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use core_foundation::base::{CFRelease, CFRetain, CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::{CFString, CFStringRef};

type AXUIElementRef = *const c_void;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    fn CGSessionCopyCurrentDictionary() -> CFDictionaryRef;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> bool;
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(element: AXUIElementRef, attribute: CFStringRef, value: *mut CFTypeRef) -> i32;
    fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, timeout: f32) -> i32;
    fn AXUIElementSetAttributeValue(element: AXUIElementRef, attribute: CFStringRef, value: CFTypeRef) -> i32;
    static kAXTrustedCheckOptionPrompt: CFStringRef;
}

const COMBINED_SESSION_STATE: i32 = 0;
const ANY_INPUT_EVENT: u32 = !0;

/// The app in front, as macOS reports it.
pub struct Frontmost {
    pub bundle_id: String,
    pub name: String,
    pub pid: i32,
}

pub fn frontmost_app() -> Option<Frontmost> {
    use objc2_app_kit::NSWorkspace;
    objc2::rc::autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let app = workspace.frontmostApplication()?;
        let pid = app.processIdentifier();
        let name = app.localizedName().map(|s| s.to_string());
        let bundle_id = app.bundleIdentifier().map(|s| s.to_string());
        let name = name.or_else(|| bundle_id.clone())?;
        Some(Frontmost { bundle_id: bundle_id.unwrap_or_else(|| name.clone()), name, pid })
    })
}

/// Seconds since the last keyboard, mouse or trackpad input anywhere in the session.
pub fn idle_seconds() -> f64 {
    unsafe { CGEventSourceSecondsSinceLastEventType(COMBINED_SESSION_STATE, ANY_INPUT_EVENT) }
}

pub fn screen_locked() -> bool {
    unsafe {
        let raw = CGSessionCopyCurrentDictionary();
        if raw.is_null() {
            // No session dictionary: we are not on the console (fast user switching). Count as locked.
            return true;
        }
        let dict: CFDictionary<CFString, CFType> = CFDictionary::wrap_under_create_rule(raw);
        dict.find(CFString::from_static_string("CGSSessionScreenIsLocked"))
            .and_then(|v| v.downcast::<CFBoolean>())
            .map(bool::from)
            .unwrap_or(false)
    }
}

pub fn accessibility_trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// Shows the system prompt that sends the person to Accessibility settings. Returns the current state.
pub fn request_accessibility() -> bool {
    unsafe {
        let key = CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt);
        let options = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), CFBoolean::true_value().as_CFType())]);
        AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef())
    }
}

/// Title of the focused window of `pid`. Needs Accessibility permission.
pub fn window_title(pid: i32) -> Option<String> {
    unsafe {
        let app = AXUIElementCreateApplication(pid);
        if app.is_null() {
            return None;
        }
        AXUIElementSetMessagingTimeout(app, 0.25);
        let title = copy_attr(app, "AXFocusedWindow").and_then(|window| {
            let t = copy_attr(window as AXUIElementRef, "AXTitle").and_then(|v| {
                let ty = CFType::wrap_under_create_rule(v);
                ty.downcast::<CFString>().map(|s| s.to_string())
            });
            CFRelease(window);
            t
        });
        CFRelease(app as CFTypeRef);
        title.map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
    }
}

/// The file or folder the focused window stands for (AXDocument, the title bar's proxy icon), as a
/// path. Terminal, iTerm2 and Ghostty set it to the shell's folder (OSC 7); editors to the open
/// file. Needs Accessibility permission.
pub fn window_document(pid: i32) -> Option<String> {
    unsafe {
        let app = AXUIElementCreateApplication(pid);
        if app.is_null() {
            return None;
        }
        AXUIElementSetMessagingTimeout(app, 0.25);
        let doc = copy_attr(app, "AXFocusedWindow").and_then(|window| {
            let d = copy_attr(window as AXUIElementRef, "AXDocument").and_then(|v| {
                let ty = CFType::wrap_under_create_rule(v);
                ty.downcast::<CFString>().map(|s| s.to_string())
            });
            CFRelease(window);
            d
        });
        CFRelease(app as CFTypeRef);
        let doc = doc?;
        match url::Url::parse(&doc) {
            Ok(u) if u.scheme() == "file" => u.to_file_path().ok().map(|p| p.to_string_lossy().into_owned()),
            _ => doc.starts_with('/').then_some(doc),
        }
    }
}

/// The focused window's AXIdentifier, AXDescription and AXSubrole (Safari marks private windows
/// there; see `private.rs`). Empty strings for what is missing.
pub fn window_markers(pid: i32) -> Vec<String> {
    unsafe {
        let app = AXUIElementCreateApplication(pid);
        if app.is_null() {
            return Vec::new();
        }
        AXUIElementSetMessagingTimeout(app, 0.25);
        let out = copy_attr(app, "AXFocusedWindow")
            .map(|window| {
                let v: Vec<String> = ["AXIdentifier", "AXDescription", "AXSubrole"]
                    .iter()
                    .map(|name| {
                        copy_attr(window as AXUIElementRef, name)
                            .and_then(|v| CFType::wrap_under_create_rule(v).downcast::<CFString>().map(|s| s.to_string()))
                            .unwrap_or_default()
                    })
                    .collect();
                CFRelease(window);
                v
            })
            .unwrap_or_default();
        CFRelease(app as CFTypeRef);
        out
    }
}

/// A short look at one element: its role, description, title and value.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AxField {
    pub role: String,
    pub description: String,
    pub value: String,
    /// "selected" and/or "current" when the element is marked as the one on screen.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub state: String,
}

/// Asks an Electron app to build its accessibility tree (Electron leaves it empty unless a screen
/// reader asks). Harmless for other apps.
pub fn enable_electron_accessibility(pid: i32) {
    unsafe {
        let app = AXUIElementCreateApplication(pid);
        if app.is_null() {
            return;
        }
        let attr = CFString::from_static_string("AXManualAccessibility");
        AXUIElementSetAttributeValue(app, attr.as_concrete_TypeRef(), CFBoolean::true_value().as_CFTypeRef());
        CFRelease(app as CFTypeRef);
    }
}

/// What MyDay reads from Claude's window to know the project, thread or Code session on screen:
/// the labels of controls (buttons, pop-up buttons, tabs), and of headings and text only the few
/// that `claude::names_to_read` picks as a thread's name. The words of every other heading and
/// text, which is where the conversation is, are never asked for: the element is noted by its
/// role alone. Links are skipped altogether. Bounded like `window_texts`.
pub fn claude_names(pid: i32) -> Vec<AxField> {
    use super::claude::Seen;
    /// Elements noted before the walk stops. Unread ones cost nothing but their role.
    const MAX_SEEN: usize = 1500;
    unsafe fn walk(element: AXUIElementRef, depth: usize, budget: &mut i32, seen: &mut Vec<Seen>, held: &mut Vec<Option<AXUIElementRef>>) {
        *budget -= 1;
        if *budget <= 0 || depth > 40 || seen.len() >= MAX_SEEN {
            return;
        }
        let role = string_attr(element, "AXRole");
        match role.as_str() {
            "AXButton" | "AXPopUpButton" | "AXTab" | "AXRadioButton" | "AXMenuButton" => {
                let mut text = string_attr(element, "AXValue");
                if text.is_empty() {
                    text = string_attr(element, "AXTitle");
                }
                let description = string_attr(element, "AXDescription");
                if !text.trim().is_empty() || !description.trim().is_empty() {
                    let short = |s: String| s.chars().take(80).collect::<String>();
                    seen.push(Seen::Control(format!("{role}@{depth}"), short(description), short(text)));
                    held.push(None);
                }
            }
            "AXHeading" | "AXStaticText" => {
                // Kept by reference, unread. Released at the end of `claude_names`.
                CFRetain(element as CFTypeRef);
                seen.push(Seen::Unread(format!("{role}@{depth}")));
                held.push(Some(element));
            }
            _ => {}
        }
        let Some(children) = copy_attr(element, "AXChildren") else { return };
        let array = core_foundation::array::CFArray::<CFType>::wrap_under_create_rule(children as core_foundation::array::CFArrayRef);
        for child in array.iter() {
            walk(child.as_CFTypeRef() as AXUIElementRef, depth + 1, budget, seen, held);
            if *budget <= 0 || seen.len() >= MAX_SEEN {
                break;
            }
        }
    }
    unsafe {
        let app = AXUIElementCreateApplication(pid);
        if app.is_null() {
            return Vec::new();
        }
        AXUIElementSetMessagingTimeout(app, 0.25);
        let (mut seen, mut held) = (Vec::new(), Vec::new());
        if let Some(window) = copy_attr(app, "AXFocusedWindow") {
            let mut budget = 4000;
            walk(window as AXUIElementRef, 0, &mut budget, &mut seen, &mut held);
            CFRelease(window);
        }
        CFRelease(app as CFTypeRef);
        let wanted = super::claude::names_to_read(&seen);
        let mut out = Vec::new();
        for (i, (s, element)) in seen.into_iter().zip(held).enumerate() {
            match (s, element) {
                (Seen::Control(role, description, value), _) => out.push(AxField { role, description, value, state: String::new() }),
                (Seen::Unread(role), Some(element)) => {
                    if wanted.contains(&i) {
                        let mut text = string_attr(element, "AXValue");
                        if text.is_empty() {
                            text = string_attr(element, "AXTitle");
                        }
                        let description = string_attr(element, "AXDescription");
                        if !text.trim().is_empty() || !description.trim().is_empty() {
                            let short = |s: String| s.chars().take(80).collect::<String>();
                            out.push(AxField { role, description: short(description), value: short(text), state: String::new() });
                        }
                    }
                    CFRelease(element as CFTypeRef);
                }
                (Seen::Unread(_), None) => {}
            }
        }
        out
    }
}

/// Short texts in the focused window of `pid`, web content included, in tree order: headings,
/// static text, buttons, links. For learning what an app shows, in development builds only (the
/// `debug` switch): a shipped build never calls it. Bounded.
pub fn window_texts(pid: i32, limit: usize) -> Vec<AxField> {
    unsafe {
        let app = AXUIElementCreateApplication(pid);
        if app.is_null() {
            return Vec::new();
        }
        AXUIElementSetMessagingTimeout(app, 0.25);
        let mut out = Vec::new();
        if let Some(window) = copy_attr(app, "AXFocusedWindow") {
            let mut budget = 4000;
            collect_texts(window as AXUIElementRef, 0, &mut budget, limit, &mut out);
            CFRelease(window);
        }
        CFRelease(app as CFTypeRef);
        out
    }
}

unsafe fn collect_texts(element: AXUIElementRef, depth: usize, budget: &mut i32, limit: usize, out: &mut Vec<AxField>) {
    *budget -= 1;
    if *budget <= 0 || depth > 40 || out.len() >= limit {
        return;
    }
    let role = string_attr(element, "AXRole");
    if matches!(role.as_str(), "AXStaticText" | "AXHeading" | "AXButton" | "AXPopUpButton" | "AXLink" | "AXTab" | "AXRadioButton" | "AXMenuButton") {
        let mut text = string_attr(element, "AXValue");
        if text.is_empty() {
            text = string_attr(element, "AXTitle");
        }
        let description = string_attr(element, "AXDescription");
        if !text.trim().is_empty() || !description.trim().is_empty() {
            let short = |s: String| s.chars().take(80).collect::<String>();
            let mut state = Vec::new();
            if bool_attr(element, "AXSelected") {
                state.push("selected");
            }
            let current = string_attr(element, "AXARIACurrent");
            if !current.is_empty() && current != "false" {
                state.push("current");
            }
            out.push(AxField { role: format!("{role}@{depth}"), description: short(description), value: short(text), state: state.join(",") });
        }
    }
    let Some(children) = copy_attr(element, "AXChildren") else { return };
    let array = core_foundation::array::CFArray::<CFType>::wrap_under_create_rule(children as core_foundation::array::CFArrayRef);
    for child in array.iter() {
        collect_texts(child.as_CFTypeRef() as AXUIElementRef, depth + 1, budget, limit, out);
        if *budget <= 0 || out.len() >= limit {
            break;
        }
    }
}

/// Walks the focused window of `pid` (browser chrome only: web content is skipped) and returns its
/// text fields and buttons, in tree order. Bounded so it stays cheap.
pub fn toolbar_fields(pid: i32) -> Vec<AxField> {
    unsafe {
        let app = AXUIElementCreateApplication(pid);
        if app.is_null() {
            return Vec::new();
        }
        AXUIElementSetMessagingTimeout(app, 0.25);
        let mut out = Vec::new();
        if let Some(window) = copy_attr(app, "AXFocusedWindow") {
            let mut budget = 2500;
            walk(window as AXUIElementRef, 0, &mut budget, &mut out);
            CFRelease(window);
        }
        CFRelease(app as CFTypeRef);
        out
    }
}

unsafe fn bool_attr(element: AXUIElementRef, name: &'static str) -> bool {
    copy_attr(element, name)
        .and_then(|v| CFType::wrap_under_create_rule(v).downcast::<CFBoolean>().map(bool::from))
        .unwrap_or(false)
}

unsafe fn string_attr(element: AXUIElementRef, name: &'static str) -> String {
    copy_attr(element, name)
        .and_then(|v| CFType::wrap_under_create_rule(v).downcast::<CFString>().map(|s| s.to_string()))
        .unwrap_or_default()
}

unsafe fn walk(element: AXUIElementRef, depth: usize, budget: &mut i32, out: &mut Vec<AxField>) {
    *budget -= 1;
    if *budget <= 0 || depth > 14 {
        return;
    }
    let role = string_attr(element, "AXRole");
    if role == "AXWebArea" {
        return;
    }
    if matches!(role.as_str(), "AXTextField" | "AXComboBox" | "AXButton" | "AXPopUpButton" | "AXMenuButton") {
        let mut description = string_attr(element, "AXDescription");
        if description.is_empty() {
            description = string_attr(element, "AXTitle");
        }
        let value = if role == "AXTextField" || role == "AXComboBox" { string_attr(element, "AXValue") } else { String::new() };
        out.push(AxField { role: role.clone(), description, value, state: String::new() });
    }
    let Some(children) = copy_attr(element, "AXChildren") else { return };
    let array = core_foundation::array::CFArray::<CFType>::wrap_under_create_rule(children as core_foundation::array::CFArrayRef);
    for child in array.iter() {
        walk(child.as_CFTypeRef() as AXUIElementRef, depth + 1, budget, out);
        if *budget <= 0 {
            break;
        }
    }
}

/// The address bar's text, from Chrome's own window (so it is always the Chrome in front, however
/// many are running). Chrome shows it without the scheme, so `https://` is added when missing.
pub fn address_bar(fields: &[AxField]) -> Option<String> {
    let field = fields.iter().find(|f| {
        (f.role == "AXTextField" || f.role == "AXComboBox")
            && (f.description.to_lowercase().contains("address") || looks_like_address(&f.value))
    })?;
    let v = field.value.trim();
    if v.is_empty() || v.contains(' ') {
        return None;
    }
    Some(if v.contains("://") { v.to_string() } else { format!("https://{v}") })
}

fn looks_like_address(v: &str) -> bool {
    let v = v.trim();
    !v.contains(' ') && (v.starts_with("http") || v.split('/').next().is_some_and(|host| host.contains('.') && host.len() > 3))
}

unsafe fn copy_attr(element: AXUIElementRef, name: &'static str) -> Option<CFTypeRef> {
    let attr = CFString::from_static_string(name);
    let mut value: CFTypeRef = std::ptr::null();
    let err = AXUIElementCopyAttributeValue(element, attr.as_concrete_TypeRef(), &mut value);
    (err == 0 && !value.is_null()).then_some(value)
}

/// The bundle ids of the apps the system would open an https link with: every browser on this
/// Mac, known to MyDay by name or not. Asked through LaunchServices; an older call that newer
/// systems may drop, so it is looked up when needed and its absence only means an empty list.
pub fn web_apps() -> Vec<String> {
    type Handlers = unsafe extern "C" fn(CFStringRef) -> core_foundation::array::CFArrayRef;
    unsafe {
        let sym = libc::dlsym(libc::RTLD_DEFAULT, c"LSCopyAllHandlersForURLScheme".as_ptr());
        if sym.is_null() {
            return Vec::new();
        }
        let handlers: Handlers = std::mem::transmute(sym);
        let scheme = CFString::from_static_string("https");
        let raw = handlers(scheme.as_concrete_TypeRef());
        if raw.is_null() {
            return Vec::new();
        }
        let array = core_foundation::array::CFArray::<CFType>::wrap_under_create_rule(raw);
        array.iter().filter_map(|v| v.downcast::<CFString>().map(|s| s.to_string())).collect()
    }
}

/// Whether the app's own scripting dictionary describes windows the way Chrome's does: a window
/// has a `mode` ("incognito" for a private one) and an `active tab`. Chromium browsers that keep
/// Chrome's dictionary can then be asked, like Chrome, whether the window in front is private.
/// Read from the `.sdef` file inside the app, once per app.
pub(crate) fn scripts_like_chrome(bundle_id: &str) -> bool {
    static KNOWN: std::sync::Mutex<Option<std::collections::HashMap<String, bool>>> = std::sync::Mutex::new(None);
    if let Some(known) = KNOWN.lock().ok().and_then(|k| k.as_ref().and_then(|m| m.get(bundle_id).copied())) {
        return known;
    }
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::NSString;
    let app_path: Option<String> = objc2::rc::autoreleasepool(|_| {
        let url = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))?;
        url.path().map(|p| p.to_string())
    });
    let like = app_path.is_some_and(|app| {
        std::fs::read_dir(std::path::Path::new(&app).join("Contents/Resources")).is_ok_and(|files| {
            files.flatten().filter(|f| f.path().extension().is_some_and(|x| x == "sdef")).any(|f| {
                // A dictionary is a few hundred kB of XML at most.
                std::fs::metadata(f.path()).is_ok_and(|m| m.len() < 4_000_000)
                    && std::fs::read_to_string(f.path()).is_ok_and(|x| x.contains("property name=\"mode\"") && x.contains("name=\"active tab\""))
            })
        })
    });
    if let Ok(mut k) = KNOWN.lock() {
        k.get_or_insert_with(Default::default).insert(bundle_id.to_string(), like);
    }
    like
}

/// Browsers whose current URL can be read over AppleScript. Firefox has no such interface; it gets
/// the window title only.
pub fn is_scriptable_browser(bundle_id: &str) -> bool {
    url_script(bundle_id).is_some()
}

fn url_script(bundle_id: &str) -> Option<String> {
    let safari = |id: &str| {
        format!(
            r#"tell application id "{id}"
if (count of windows) = 0 then return ""
return (URL of current tab of front window) & linefeed & (name of current tab of front window)
end tell"#
        )
    };
    // `mode` tells incognito windows apart in Chrome-family browsers. A private front window answers
    // `SCRIPT_PRIVATE` instead of a tab, so nothing about it is read. Wrapped in `try`: a browser
    // whose dictionary lacks `mode` (Opera, Arc) falls through to the window title check.
    let private = super::private::SCRIPT_PRIVATE;
    let chromium = |id: &str| {
        format!(
            r#"tell application id "{id}"
if (count of windows) = 0 then return ""
try
if mode of front window is "incognito" then return "{private}"
end try
return (URL of active tab of front window) & linefeed & (title of active tab of front window)
end tell"#
        )
    };
    // Arc and Opera: `mode` where the dictionary has it, else Arc's `incognito` flag.
    let tolerant_chromium = |id: &str| {
        format!(
            r#"tell application id "{id}"
if (count of windows) = 0 then return ""
try
if mode of front window is "incognito" then return "{private}"
end try
try
if incognito of front window is true then return "{private}"
end try
return (URL of active tab of front window) & linefeed & (title of active tab of front window)
end tell"#
        )
    };
    Some(match bundle_id {
        "com.apple.Safari" | "com.apple.SafariTechnologyPreview" => safari(bundle_id),
        "com.google.Chrome" | "com.google.Chrome.beta" | "com.google.Chrome.dev" | "com.brave.Browser"
        | "com.microsoft.edgemac" | "com.vivaldi.Vivaldi" | "org.chromium.Chromium" => chromium(bundle_id),
        "company.thebrowser.Browser" | "com.operasoftware.Opera" => tolerant_chromium(bundle_id),
        // A browser not known by name whose dictionary is Chrome's: asked the same way, so its
        // incognito windows are told apart. The id goes into a script, so only a plain one will do.
        _ if super::private::is_browser(bundle_id) && bundle_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_') && scripts_like_chrome(bundle_id) => tolerant_chromium(bundle_id),
        _ => return None,
    })
}

/// The front tab of a scriptable browser.
pub struct Tab {
    pub url: String,
    pub title: String,
    /// The front window is private: `url` and `title` are empty and must not be recorded.
    pub private: bool,
}

/// Browsers that refused MyDay's question for their address (macOS Automation said no), by bundle
/// id, with when that was last seen. A browser leaves the list as soon as it answers. Setup can
/// only tell that macOS asked, not what the person chose, so this is how Settings learns that a
/// site never shows up because of a "Don't Allow" (a tester, 8 Dec: "one website doesn't show up").
static AUTOMATION_DENIED: std::sync::Mutex<Option<std::collections::HashMap<String, i64>>> = std::sync::Mutex::new(None);

/// The browsers whose Automation answer is "no" right now: (bundle id, name), last refusal first.
pub fn automation_denied() -> Vec<(String, String)> {
    let mut v: Vec<(String, i64)> = AUTOMATION_DENIED.lock().ok().and_then(|m| m.as_ref().map(|m| m.iter().map(|(k, t)| (k.clone(), *t)).collect())).unwrap_or_default();
    v.sort_by_key(|(_, t)| -t);
    v.into_iter().map(|(b, _)| (browser_name(&b), b)).map(|(n, b)| (b, n)).collect()
}

fn set_automation_denied(bundle_id: &str, denied: bool) {
    if let Ok(mut m) = AUTOMATION_DENIED.lock() {
        let m = m.get_or_insert_with(Default::default);
        if denied {
            m.insert(bundle_id.to_string(), crate::capture::now_ms());
        } else {
            m.remove(bundle_id);
        }
    }
}

/// A browser's everyday name, for "Chrome said no".
fn browser_name(bundle_id: &str) -> String {
    match bundle_id {
        "com.google.Chrome" | "com.google.Chrome.beta" | "com.google.Chrome.dev" => "Chrome".into(),
        "com.apple.Safari" | "com.apple.SafariTechnologyPreview" => "Safari".into(),
        "company.thebrowser.Browser" => "Arc".into(),
        "com.brave.Browser" => "Brave".into(),
        "com.microsoft.edgemac" => "Edge".into(),
        "com.vivaldi.Vivaldi" => "Vivaldi".into(),
        "com.operasoftware.Opera" => "Opera".into(),
        "org.chromium.Chromium" => "Chromium".into(),
        other => other.rsplit('.').next().unwrap_or(other).to_string(),
    }
}

/// Whether osascript's error says macOS Automation refused (errAEEventNotPermitted, -1743).
pub(crate) fn automation_refused(stderr: &str) -> bool {
    stderr.contains("-1743") || stderr.contains("Not authorized to send Apple events")
}

/// Current tab of a scriptable browser. Needs Automation permission for that browser; the first
/// call shows the system prompt.
pub fn browser_tab(bundle_id: &str) -> Option<Tab> {
    let script = url_script(bundle_id)?;
    let mut child = Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_millis(1500);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let out = child.wait_with_output().ok()?;
    if !out.status.success() {
        if automation_refused(&String::from_utf8_lossy(&out.stderr)) {
            set_automation_denied(bundle_id, true);
        }
        return None;
    }
    set_automation_denied(bundle_id, false);
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.trim_end_matches('\n').splitn(2, '\n');
    let url = lines.next()?.trim().to_string();
    if url == super::private::SCRIPT_PRIVATE {
        return Some(Tab { url: String::new(), title: String::new(), private: true });
    }
    let title = lines.next().unwrap_or("").trim().to_string();
    (url.starts_with("http://") || url.starts_with("https://")).then_some(Tab { url, title, private: false })
}

#[repr(C)]
struct AudioObjectPropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectGetPropertyDataSize(id: u32, address: *const AudioObjectPropertyAddress, qualifier_size: u32, qualifier: *const c_void, out_size: *mut u32) -> i32;
    fn AudioObjectGetPropertyData(id: u32, address: *const AudioObjectPropertyAddress, qualifier_size: u32, qualifier: *const c_void, io_size: *mut u32, out: *mut c_void) -> i32;
}

/// Core Audio's four-character codes, from AudioHardware.h and AudioHardwareBase.h.
const fn fourcc(c: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*c)
}
const AUDIO_SYSTEM_OBJECT: u32 = 1;
const SCOPE_GLOBAL: u32 = fourcc(b"glob");
const ELEMENT_MAIN: u32 = 0;
const PROCESS_OBJECT_LIST: u32 = fourcc(b"prs#");
const PROCESS_PID: u32 = fourcc(b"ppid");
const PROCESS_BUNDLE_ID: u32 = fourcc(b"pbid");
const PROCESS_IS_RUNNING_INPUT: u32 = fourcc(b"piri");

fn audio_address(selector: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { selector, scope: SCOPE_GLOBAL, element: ELEMENT_MAIN }
}

/// A plain value (u32, i32) of a Core Audio object.
fn audio_value<T: Copy + Default>(object: u32, selector: u32) -> Option<T> {
    let mut value = T::default();
    let mut size = std::mem::size_of::<T>() as u32;
    let status = unsafe { AudioObjectGetPropertyData(object, &audio_address(selector), 0, std::ptr::null(), &mut size, &mut value as *mut T as *mut c_void) };
    (status == 0 && size as usize == std::mem::size_of::<T>()).then_some(value)
}

/// The processes recording from a microphone right now, as (pid, bundle id). Read from Core Audio's
/// process objects (macOS 14 and later): whether each one runs an input stream is metadata the
/// system keeps for the orange mic dot, so no audio is touched and no permission is asked. `None`
/// on an older macOS or when Core Audio does not answer.
pub fn mic_users() -> Option<Vec<(i32, String)>> {
    let address = audio_address(PROCESS_OBJECT_LIST);
    let mut size: u32 = 0;
    if unsafe { AudioObjectGetPropertyDataSize(AUDIO_SYSTEM_OBJECT, &address, 0, std::ptr::null(), &mut size) } != 0 {
        return None;
    }
    let mut ids = vec![0u32; size as usize / std::mem::size_of::<u32>()];
    if !ids.is_empty() {
        let status = unsafe { AudioObjectGetPropertyData(AUDIO_SYSTEM_OBJECT, &address, 0, std::ptr::null(), &mut size, ids.as_mut_ptr() as *mut c_void) };
        if status != 0 {
            return None;
        }
        ids.truncate(size as usize / std::mem::size_of::<u32>());
    }
    let mut out = Vec::new();
    for id in ids {
        if audio_value::<u32>(id, PROCESS_IS_RUNNING_INPUT) != Some(1) {
            continue;
        }
        let pid = audio_value::<i32>(id, PROCESS_PID).unwrap_or(-1);
        let mut raw: CFStringRef = std::ptr::null();
        let mut size = std::mem::size_of::<CFStringRef>() as u32;
        let status = unsafe { AudioObjectGetPropertyData(id, &audio_address(PROCESS_BUNDLE_ID), 0, std::ptr::null(), &mut size, &mut raw as *mut CFStringRef as *mut c_void) };
        let bundle = if status == 0 && !raw.is_null() { unsafe { CFString::wrap_under_create_rule(raw) }.to_string() } else { String::new() };
        out.push((pid, bundle));
    }
    Some(out)
}

/// Keeps macOS from throttling the sampler while the app has no visible window (App Nap).
pub fn disable_app_nap() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
    let info = NSProcessInfo::processInfo();
    let reason = NSString::from_str("Recording active time");
    let token = info.beginActivityWithOptions_reason(NSActivityOptions::UserInitiatedAllowingIdleSystemSleep, &reason);
    // The activity lasts as long as the token lives, which is the life of the app.
    std::mem::forget(token);
}

pub fn open_url(url: &str) {
    let _ = Command::new("/usr/bin/open").arg(url).spawn();
}

pub fn reveal(path: &std::path::Path) {
    let _ = Command::new("/usr/bin/open").arg("-R").arg(path).spawn();
}

/// The App Store category an installed app declares for itself (`LSApplicationCategoryType` in its
/// Info.plist, "public.app-category.developer-tools"), or `None` when it is not installed or names
/// none. The matcher reads it for apps on no list (`myday_core::matcher_v3::AppKinds`). Read once
/// per app for the life of the process; an app installed later is read when first seen.
pub fn declared_category(bundle_id: &str) -> Option<String> {
    static KNOWN: std::sync::Mutex<Option<std::collections::HashMap<String, Option<String>>>> = std::sync::Mutex::new(None);
    if let Some(known) = KNOWN.lock().ok().and_then(|k| k.as_ref().and_then(|m| m.get(bundle_id).cloned())) {
        return known;
    }
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::NSString;
    let app_path: Option<String> = objc2::rc::autoreleasepool(|_| {
        let url = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))?;
        url.path().map(|p| p.to_string())
    });
    let found = app_path.and_then(|app| {
        let out = Command::new("/usr/bin/plutil")
            .args(["-extract", "LSApplicationCategoryType", "raw", "-o", "-"])
            .arg(std::path::Path::new(&app).join("Contents/Info.plist"))
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())?;
        let c = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (!c.is_empty()).then_some(c)
    });
    if let Ok(mut k) = KNOWN.lock() {
        k.get_or_insert_with(Default::default).insert(bundle_id.to_string(), found.clone());
    }
    found
}

/// The app's icon as a 64 px PNG, or `None` if the app is not installed or ships no `.icns` file
/// (then the UI shows a letter). Slow (tens of ms): cache it.
pub fn app_icon_png(bundle_id: &str, scratch: &std::path::Path) -> Option<Vec<u8>> {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::NSString;
    let app_path: String = objc2::rc::autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let url = workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))?;
        url.path().map(|p| p.to_string())
    })?;
    let app = std::path::Path::new(&app_path);

    let out = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleIconFile", "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let mut name = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if name.is_empty() {
        return None;
    }
    if !name.ends_with(".icns") {
        name.push_str(".icns");
    }
    let icns = app.join("Contents/Resources").join(name);
    if !icns.exists() {
        return None;
    }

    let _ = std::fs::create_dir_all(scratch);
    let output = scratch.join(format!("{bundle_id}.png"));
    let ok = Command::new("/usr/bin/sips")
        .args(["-s", "format", "png", "-Z", "64"])
        .arg(&icns)
        .arg("--out")
        .arg(&output)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?
        .success();
    let png = if ok { std::fs::read(&output).ok() } else { None };
    let _ = std::fs::remove_file(&output);
    png
}

#[cfg(test)]
mod automation_tests {
    #[test]
    fn a_refused_browser_is_recognized() {
        assert!(super::automation_refused("execution error: Not authorized to send Apple events to Google Chrome. (-1743)"));
        assert!(super::automation_refused("(-1743)"));
        assert!(!super::automation_refused("execution error: Google Chrome got an error: Can't get window 1. (-1719)"));
        assert!(!super::automation_refused(""));
    }
}

