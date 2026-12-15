//! Windows sampling: the window in front, its process, its title, and how long since the last input.
//!
//! What Windows gives without any permission prompt:
//! - the foreground window's title and the program behind it (GetForegroundWindow,
//!   QueryFullProcessImageNameW), and the time since the last input (GetLastInputInfo);
//! - the browser's address bar, over UI Automation (`Uia`), the Windows side of the Mac's
//!   Accessibility + AppleScript reads;
//! - which app used the microphone and when (`mic_uses`, from the CapabilityAccessManager consent
//!   store Windows keeps for its privacy settings): calls in Slack, Zoom, Teams, Meet, WhatsApp;
//! - screenshots (GDI) and text from them with the OCR built into Windows (Windows.Media.Ocr).
//! Apple-only, so not on Windows: iPhone app usage (Biome), Screen Time, Apple Health.
//!
//! Programs are named by a Mac-style bundle id where MyDay already knows the app (chrome.exe is
//! `com.google.Chrome`), so the built-in rules, the work apps list and the matcher treat it the same
//! on both systems. Unknown programs get `exe.<name>` (`exe.photoshop`), never a guessed id.

#[cfg(windows)]
pub use ffi::*;

/// The calls into Windows. Everything below `ffi` is plain Rust, so it builds and tests anywhere.
#[cfg(windows)]
mod ffi {
    use windows_sys::Win32::Foundation::{CloseHandle, HWND};
    use windows_sys::Win32::System::StationsAndDesktops::{CloseDesktop, OpenInputDesktop, DESKTOP_SWITCHDESKTOP};
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId};
    
    /// The program behind the window in front.
    #[derive(Debug, Clone)]
    pub struct FrontApp {
        pub bundle_id: String,
        pub name: String,
        pub pid: u32,
        /// The window in front, for UI Automation reads.
        pub hwnd: isize,
        /// The window title, when the window has one.
        pub title: Option<String>,
    }
    
    /// Seconds since the last keyboard or mouse input anywhere on this session.
    pub fn idle_seconds() -> f64 {
        let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        // SAFETY: `info` is a valid LASTINPUTINFO with cbSize set, as the call requires.
        let ok = unsafe { GetLastInputInfo(&mut info) } != 0;
        if !ok {
            return 0.0;
        }
        // Both are milliseconds since boot and wrap every ~49 days; wrapping_sub keeps the difference right.
        let now = unsafe { GetTickCount() };
        now.wrapping_sub(info.dwTime) as f64 / 1000.0
    }
    
    /// Whether the screen is locked: the input desktop is the secure Winlogon desktop, which a normal
    /// process cannot open, or the lock screen app is in front.
    pub fn screen_locked() -> bool {
        // SAFETY: plain call; a non-null handle is closed right after.
        let desk = unsafe { OpenInputDesktop(0, 0, DESKTOP_SWITCHDESKTOP) };
        if desk.is_null() {
            return true;
        }
        unsafe { CloseDesktop(desk) };
        false
    }
    
    pub fn frontmost_app() -> Option<FrontApp> {
        // SAFETY: GetForegroundWindow takes nothing and may return null (no window in front).
        let hwnd: HWND = unsafe { GetForegroundWindow() };
        if hwnd.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid == 0 {
            return None;
        }
        let exe_path = process_path(pid)?;
        let exe = exe_path.rsplit(['\\', '/']).next().unwrap_or(&exe_path).to_string();
        let title = window_title(hwnd);
        let (bundle_id, name) = super::identify(&exe);
        Some(FrontApp { bundle_id, name, pid, hwnd: hwnd as isize, title })
    }
    
    fn window_title(hwnd: HWND) -> Option<String> {
        // SAFETY: the buffer is sized from GetWindowTextLengthW plus the terminating nul.
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return None;
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if n <= 0 {
            return None;
        }
        let t = String::from_utf16_lossy(&buf[..n as usize]).trim().to_string();
        (!t.is_empty()).then_some(t)
    }
    
    fn process_path(pid: u32) -> Option<String> {
        // SAFETY: the handle is checked for null and closed on every path below.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut size) } != 0;
        unsafe { CloseHandle(handle) };
        ok.then(|| String::from_utf16_lossy(&buf[..size as usize]))
    }

    // -----------------------------------------------------------------------------------------
    // Browser address bar, over UI Automation.

    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationCondition, IUIAutomationValuePattern, TreeScope_Descendants, UIA_ControlTypePropertyId, UIA_EditControlTypeId, UIA_ValuePatternId,
    };

    /// UI Automation, made once on the capture thread.
    pub struct Uia {
        auto: IUIAutomation,
        edit: IUIAutomationCondition,
    }

    impl Uia {
        pub fn new() -> Option<Uia> {
            // SAFETY: COM is initialised for this thread (multi-threaded, so it never needs a message
            // loop); a second call on the same thread is harmless.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let auto: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
                let edit = auto.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_EditControlTypeId.0)).ok()?;
                Some(Uia { auto, edit })
            }
        }

        /// What the address bar of this browser window shows: its first edit field (the toolbar
        /// comes before the page in the tree). Raw text; `super::address_to_url` decides if it is an
        /// address.
        pub fn address_bar(&self, hwnd: isize) -> Option<String> {
            // SAFETY: the window handle came from GetForegroundWindow; UI Automation copes with a
            // window that closed since (it returns an error).
            unsafe {
                let win = self.auto.ElementFromHandle(windows::Win32::Foundation::HWND(hwnd as *mut core::ffi::c_void)).ok()?;
                let field = win.FindFirst(TreeScope_Descendants, &self.edit).ok()?;
                let value: IUIAutomationValuePattern = field.GetCurrentPatternAs(UIA_ValuePatternId).ok()?;
                let text = value.CurrentValue().ok()?.to_string();
                Some(text)
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Microphone use, as Windows records it for Settings > Privacy > Microphone.

    use windows_sys::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ};

    const MIC_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open(parent: HKEY, path: &str) -> Option<HKEY> {
        let mut key: HKEY = std::ptr::null_mut();
        let w = wide(path);
        // SAFETY: `w` is nul-terminated; the key is closed by the caller.
        (unsafe { RegOpenKeyExW(parent, w.as_ptr(), 0, KEY_READ, &mut key) } == 0).then_some(key)
    }

    fn subkeys(key: HKEY) -> Vec<String> {
        let mut out = Vec::new();
        for i in 0.. {
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            // SAFETY: buffer and length describe the same array.
            let r = unsafe { RegEnumKeyExW(key, i, buf.as_mut_ptr(), &mut len, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
            if r != 0 {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        out
    }

    fn qword(key: HKEY, name: &str) -> Option<u64> {
        let w = wide(name);
        let mut v: u64 = 0;
        let mut size = 8u32;
        // SAFETY: an 8-byte buffer for a REG_QWORD.
        let r = unsafe { RegQueryValueExW(key, w.as_ptr(), std::ptr::null(), std::ptr::null_mut(), &mut v as *mut u64 as *mut u8, &mut size) };
        (r == 0 && size == 8).then_some(v)
    }

    /// Every app's last microphone use: (app key, start, stop). Packaged apps are keyed by their
    /// package family name, others by their path with `#` for `\`. Stop is None while in use.
    pub fn mic_uses() -> Vec<(String, i64, Option<i64>)> {
        let mut out = Vec::new();
        let Some(root) = open(HKEY_CURRENT_USER, MIC_KEY) else { return out };
        let mut read = |key: HKEY, name: String| {
            if let Some(start) = qword(key, "LastUsedTimeStart").and_then(super::filetime_ms) {
                let stop = qword(key, "LastUsedTimeStop").and_then(super::filetime_ms).filter(|&t| t >= start);
                out.push((name, start, stop));
            }
        };
        for name in subkeys(root) {
            let Some(k) = open(root, &name) else { continue };
            if name == "NonPackaged" {
                for path in subkeys(k) {
                    if let Some(app) = open(k, &path) {
                        read(app, path);
                        unsafe { RegCloseKey(app) };
                    }
                }
            } else {
                read(k, name);
            }
            unsafe { RegCloseKey(k) };
        }
        unsafe { RegCloseKey(root) };
        out
    }

    // -----------------------------------------------------------------------------------------
    // Screenshots (GDI) and Windows OCR.

    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

    /// The primary screen as top-down BGRA pixels.
    pub fn capture_screen() -> Option<(Vec<u8>, u32, u32)> {
        // SAFETY: every GDI object made here is released before returning.
        unsafe {
            let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            if w <= 0 || h <= 0 {
                return None;
            }
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return None;
            }
            let mem = CreateCompatibleDC(screen);
            let bmp = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(mem, bmp);
            let ok = BitBlt(mem, 0, 0, w, h, screen, 0, 0, SRCCOPY) != 0;
            let mut px = vec![0u8; (w * h * 4) as usize];
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let lines = if ok { GetDIBits(mem, bmp, 0, h as u32, px.as_mut_ptr() as *mut _, &mut info, DIB_RGB_COLORS) } else { 0 };
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            ReleaseDC(std::ptr::null_mut(), screen);
            (lines == h).then_some((px, w as u32, h as u32))
        }
    }

    /// Text in a BGRA image, read with the OCR built into Windows in the person's languages.
    pub fn ocr(bgra: &[u8], w: u32, h: u32) -> Option<String> {
        use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
        use windows::Media::Ocr::OcrEngine;
        use windows::Storage::Streams::DataWriter;
        // Windows OCR refuses images larger than OcrEngine::MaxImageDimension (usually 10000 px).
        let max = OcrEngine::MaxImageDimension().ok()?;
        if w > max || h > max {
            return None;
        }
        let writer = DataWriter::new().ok()?;
        writer.WriteBytes(bgra).ok()?;
        let buffer = writer.DetachBuffer().ok()?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Bgra8, w as i32, h as i32).ok()?;
        let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
        let result = engine.RecognizeAsync(&bitmap).ok()?.join().ok()?;
        let lines = result.Lines().ok()?;
        let mut text = String::new();
        for line in lines {
            if let Ok(t) = line.Text() {
                text.push_str(&t.to_string());
                text.push('\n');
            }
        }
        Some(text.trim().to_string())
    }
}

/// Calls: every 10 s, which apps hold the microphone. A use of at least a minute becomes a "call"
/// event (People), labelled with the app, so Slack, Zoom, Teams, Meet in Chrome and WhatsApp calls
/// count even when another window is in front. Only times are read, never audio.
#[cfg(windows)]
pub fn start_calls(db_path: std::path::PathBuf) {
    const MIN_MS: i64 = 60_000;
    let _ = std::thread::Builder::new().name("myday-calls".into()).spawn(move || {
        // A use already stored, by its key and start, so it is written once (and updated while open).
        let mut seen: std::collections::HashMap<(String, i64), i64> = std::collections::HashMap::new();
        loop {
            let now = crate::capture::now_ms();
            if let Ok(conn) = crate::store::open(&db_path) {
                let paused = crate::myday::setting(&conn, "paused_until").and_then(|v| v.parse::<i64>().ok()).is_some_and(|t| t > now);
                let device = crate::myday::device_id(&conn);
                for (key, start, stop) in mic_uses() {
                    let (bundle_id, name) = mic_app(&key);
                    if paused || bundle_id == "com.pedanticdesign.myday" || now - start > 24 * 3_600_000 {
                        continue;
                    }
                    let end = stop.unwrap_or(now);
                    if end - start < MIN_MS || seen.get(&(key.clone(), start)) == Some(&end) {
                        continue;
                    }
                    let e = myday_core::Event {
                        id: format!("mic:{bundle_id}:{start}"),
                        device_id: device.clone(),
                        kind: "call".into(),
                        start,
                        end,
                        utc_offset_min: crate::myday::local_offset_min(start),
                        zone: String::new(),
                        value: None,
                        label: Some(name),
                        source: Some(bundle_id),
                        estimated: stop.is_none(),
                    };
                    if crate::myday::insert_event(&conn, &e).is_ok() {
                        seen.insert((key, start), end);
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(10));
        }
    });
}

/// Windows FILETIME (100 ns since 1601) to Unix milliseconds; 0 (never) is None.
pub fn filetime_ms(ft: u64) -> Option<i64> {
    (ft > 0).then(|| (ft / 10_000) as i64 - 11_644_473_600_000).filter(|&ms| ms > 0)
}

/// What an address bar shows, as a URL: Chrome and Edge leave out "https://". Text being typed
/// (spaces, no dot, a search) is not an address.
pub fn address_to_url(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() || t.contains(char::is_whitespace) {
        return None;
    }
    let url = if t.contains("://") { t.to_string() } else { format!("https://{t}") };
    let parsed = url::Url::parse(&url).ok()?;
    let host = parsed.host_str()?;
    let local = host == "localhost" || host.parse::<std::net::IpAddr>().is_ok();
    (parsed.scheme().starts_with("http") && (local || host.contains('.'))).then_some(url)
}

/// The app behind a microphone consent-store key: a path with `#` for `\`, or a package family name
/// (`MSTeams_8wekyb3d8bbwe`, `5319275A.WhatsAppDesktop_cv1g1gvanyjgm`). Returns (bundle id, name).
pub fn mic_app(key: &str) -> (String, String) {
    if key.contains('#') {
        let exe = key.rsplit('#').next().unwrap_or(key);
        return identify(exe);
    }
    let family = key.split('_').next().unwrap_or(key);
    let lower = family.to_lowercase();
    const PACKAGED: &[(&str, &str)] = &[("teams", "teams"), ("whatsapp", "whatsapp"), ("zoom", "zoom"), ("discord", "discord"), ("telegram", "telegram"), ("skype", "skype"), ("messenger", "messenger"), ("signal", "signal")];
    if let Some((_, exe)) = PACKAGED.iter().find(|(k, _)| lower.contains(k)) {
        let (id, name) = identify(exe);
        if !id.starts_with("exe.") {
            return (id, name);
        }
        return (format!("exe.{exe}"), display_name(exe));
    }
    let short = family.rsplit('.').next().unwrap_or(family);
    (format!("pkg.{lower}"), display_name(short))
}

/// Programs that mean nobody is working (the lock screen, the sign-in screen).
pub const IGNORED: &[&str] = &["exe.lockapp", "exe.logonui"];

/// Windows' own prompts and shell surfaces (a permission or firewall prompt, the Start menu,
/// search, the notification centre). Like MyDay's own windows, they are not an activity: while one
/// is in front, the time goes to whatever was in front before.
pub const CARRY: &[&str] = &[
    "exe.pickerhost",
    "exe.consent",
    "exe.credentialuibroker",
    "exe.shellexperiencehost",
    "exe.startmenuexperiencehost",
    "exe.searchhost",
    "exe.searchapp",
    "exe.shellhost",
];

/// File Explorer's process also draws the taskbar, the tray overflow and the desktop. Those windows
/// are not an activity either; real Explorer windows carry a folder name as their title.
const SHELL_TITLES: &[&str] = &["", "System tray overflow window.", "Program Manager", "Taskbar"];

/// Whether time in this window goes to whatever was in front before.
pub fn carried(bundle_id: &str, title: Option<&str>) -> bool {
    CARRY.contains(&bundle_id) || (bundle_id == "com.apple.finder" && SHELL_TITLES.contains(&title.unwrap_or("").trim()))
}

/// Windows programs MyDay knows, by executable name (lowercase, no ".exe"), with the bundle id the
/// Mac uses for the same app and the name it shows.
const KNOWN: &[(&str, &str, &str)] = &[
    // MyDay itself, so its own windows carry the focus before them as on the Mac.
    ("myday", "com.pedanticdesign.myday", "MyDay"),
    // Browsers
    ("chrome", "com.google.Chrome", "Google Chrome"),
    ("msedge", "com.microsoft.edgemac", "Microsoft Edge"),
    ("brave", "com.brave.Browser", "Brave Browser"),
    ("vivaldi", "com.vivaldi.Vivaldi", "Vivaldi"),
    ("firefox", "org.mozilla.firefox", "Firefox"),
    ("opera", "com.operasoftware.Opera", "Opera"),
    ("arc", "company.thebrowser.Browser", "Arc"),
    ("zen", "app.zen-browser.zen", "Zen"),
    // Chat and calls
    ("slack", "com.tinyspeck.slackmacgap", "Slack"),
    ("zoom", "us.zoom.xos", "zoom.us"),
    ("ms-teams", "com.microsoft.teams2", "Microsoft Teams"),
    ("teams", "com.microsoft.teams2", "Microsoft Teams"),
    ("discord", "com.hnc.Discord", "Discord"),
    ("skype", "com.skype.skype", "Skype"),
    ("whatsapp", "net.whatsapp.WhatsApp", "WhatsApp"),
    ("telegram", "ru.keepcoder.Telegram", "Telegram"),
    ("signal", "org.whispersystems.signal-desktop", "Signal"),
    ("messenger", "com.facebook.archon", "Messenger"),
    // Work
    ("claude", "com.anthropic.claudefordesktop", "Claude"),
    ("chatgpt", "com.openai.chat", "ChatGPT"),
    ("notion", "notion.id", "Notion"),
    ("figma", "com.figma.Desktop", "Figma"),
    ("code", "com.microsoft.VSCode", "Visual Studio Code"),
    ("cursor", "com.todesktop.230313mzl4w4u92", "Cursor"),
    ("windsurf", "com.exafunction.windsurf", "Windsurf"),
    ("zed", "dev.zed.Zed", "Zed"),
    ("devenv", "com.microsoft.visual-studio", "Visual Studio"),
    ("idea64", "com.jetbrains.intellij", "IntelliJ IDEA"),
    ("pycharm64", "com.jetbrains.pycharm", "PyCharm"),
    ("webstorm64", "com.jetbrains.WebStorm", "WebStorm"),
    ("rider64", "com.jetbrains.rider", "Rider"),
    ("windowsterminal", "com.microsoft.WindowsTerminal", "Windows Terminal"),
    ("powershell", "com.microsoft.powershell", "PowerShell"),
    ("pwsh", "com.microsoft.powershell", "PowerShell"),
    ("cmd", "com.microsoft.cmd", "Command Prompt"),
    ("winword", "com.microsoft.Word", "Microsoft Word"),
    ("excel", "com.microsoft.Excel", "Microsoft Excel"),
    ("powerpnt", "com.microsoft.Powerpoint", "Microsoft PowerPoint"),
    ("outlook", "com.microsoft.Outlook", "Microsoft Outlook"),
    ("olk", "com.microsoft.Outlook", "Microsoft Outlook"),
    ("onenote", "com.microsoft.onenote.mac", "Microsoft OneNote"),
    ("obsidian", "md.obsidian", "Obsidian"),
    ("linear", "com.linear", "Linear"),
    ("postman", "com.postmanlabs.mac", "Postman"),
    ("github desktop", "com.github.GitHubClient", "GitHub Desktop"),
    ("githubdesktop", "com.github.GitHubClient", "GitHub Desktop"),
    ("photoshop", "com.adobe.Photoshop", "Adobe Photoshop"),
    ("illustrator", "com.adobe.illustrator", "Adobe Illustrator"),
    ("afterfx", "com.adobe.AfterEffects", "Adobe After Effects"),
    ("adobe premiere pro", "com.adobe.PremierePro", "Adobe Premiere Pro"),
    ("blender", "org.blenderfoundation.blender", "Blender"),
    ("acrobat", "com.adobe.Acrobat.Pro", "Adobe Acrobat"),
    ("acrord32", "com.adobe.Reader", "Adobe Acrobat Reader"),
    // Play
    ("spotify", "com.spotify.client", "Spotify"),
    ("steam", "com.valvesoftware.steam", "Steam"),
    ("steamwebhelper", "com.valvesoftware.steam", "Steam"),
    ("vlc", "org.videolan.vlc", "VLC"),
    ("netflix", "com.netflix.Netflix", "Netflix"),
    // System
    ("explorer", "com.apple.finder", "File Explorer"),
    ("systemsettings", "com.apple.systempreferences", "Settings"),
    ("lockapp", "exe.lockapp", "Lock screen"),
    ("logonui", "exe.logonui", "Sign-in screen"),
];

/// The bundle id and display name for an executable name such as `chrome.exe`.
pub fn identify(exe: &str) -> (String, String) {
    let stem = exe.strip_suffix(".exe").or_else(|| exe.strip_suffix(".EXE")).unwrap_or(exe);
    let key = stem.to_lowercase();
    if let Some((_, id, name)) = KNOWN.iter().find(|(k, _, _)| *k == key) {
        return (id.to_string(), name.to_string());
    }
    (format!("exe.{key}"), display_name(stem))
}

/// `photoshop` -> `Photoshop`, `my_tool` -> `My tool`. Only the first letter is raised.
fn display_name(stem: &str) -> String {
    let s = stem.replace(['_', '-'], " ");
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => stem.to_string(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shell_windows_are_carried() {
        assert!(super::carried("exe.pickerhost", Some("Allow?")));
        assert!(super::carried("com.apple.finder", Some("System tray overflow window.")));
        assert!(super::carried("com.apple.finder", None));
        assert!(!super::carried("com.apple.finder", Some("Downloads")));
        assert!(!super::carried("com.microsoft.Outlook", Some("")));
    }

    use super::*;

    #[test]
    fn known_and_unknown_programs() {
        assert_eq!(identify("chrome.exe"), ("com.google.Chrome".into(), "Google Chrome".into()));
        assert_eq!(identify("Code.exe"), ("com.microsoft.VSCode".into(), "Visual Studio Code".into()));
        assert_eq!(identify("my_tool.exe"), ("exe.my_tool".into(), "My tool".into()));
    }

    #[test]
    fn address_bar_text_to_url() {
        assert_eq!(address_to_url("github.com/Ghaith-Ayadi").as_deref(), Some("https://github.com/Ghaith-Ayadi"));
        assert_eq!(address_to_url("http://localhost:1420/").as_deref(), Some("http://localhost:1420/"));
        assert_eq!(address_to_url("localhost:3000").as_deref(), Some("https://localhost:3000"));
        assert_eq!(address_to_url("how to cook rice"), None);
        assert_eq!(address_to_url("rice"), None);
        assert_eq!(address_to_url(""), None);
    }

    #[test]
    fn mic_apps() {
        assert_eq!(mic_app("C:#Program Files#Google#Chrome#Application#chrome.exe").1, "Google Chrome");
        assert_eq!(mic_app("C:#Users#a#AppData#Roaming#Zoom#bin#Zoom.exe").0, "us.zoom.xos");
        assert_eq!(mic_app("MSTeams_8wekyb3d8bbwe").1, "Microsoft Teams");
        assert_eq!(mic_app("5319275A.WhatsAppDesktop_cv1g1gvanyjgm").1, "WhatsApp");
        assert_eq!(mic_app("Microsoft.WindowsSoundRecorder_8wekyb3d8bbwe").1, "WindowsSoundRecorder");
    }

    #[test]
    fn filetimes() {
        assert_eq!(filetime_ms(0), None);
        // 2026-11-27 00:00:00 UTC
        assert_eq!(filetime_ms(134_402_112_000_000_000), Some(1_795_737_600_000));
    }
}
