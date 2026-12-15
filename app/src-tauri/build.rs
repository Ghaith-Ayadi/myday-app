fn main() {
    // The Lite OCR helper (Apple Vision), built from Swift next to the app's binary.
    let target = std::env::var("TARGET").unwrap_or_default();
    if target.contains("apple-darwin") {
        println!("cargo:rerun-if-changed=helpers/myday-ocr.swift");
        let out = format!("binaries/myday-ocr-{target}");
        let _ = std::fs::create_dir_all("binaries");
        let arch = if target.starts_with("aarch64") { "arm64" } else { "x86_64" };
        let status = std::process::Command::new("swiftc")
            .args(["-O", "-target", &format!("{arch}-apple-macos13.0"), "-o", &out, "helpers/myday-ocr.swift"])
            .status();
        if !status.is_ok_and(|s| s.success()) {
            println!("cargo:warning=could not build the OCR helper; Lite screenshots will have no text");
            if !std::path::Path::new(&out).exists() {
                let _ = std::fs::write(&out, "#!/bin/sh\nexit 1\n");
            }
        }
    }
    // What's new: the version whose notes are bundled (src/whatsnew/notes/<version>.json; `npm run
    // release` renames next.json to it), or "" when this build has none.
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let has_notes = std::path::Path::new("../src/whatsnew/notes").join(format!("{version}.json")).exists();
    println!("cargo:rerun-if-changed=../src/whatsnew/notes");
    println!("cargo:rustc-env=MYDAY_WHATS_NEW={}", if has_notes { version.as_str() } else { "" });
    // Whether this build updates itself from the release feed (src/updates.rs).
    println!("cargo:rerun-if-env-changed=MYDAY_OFFICIAL_BUILD");
    tauri_build::build()
}
