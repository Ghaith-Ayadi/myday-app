// Prevents an extra console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `myday --mcp`: the local MCP server for outside assistants, no window, no tracking.
    if std::env::args().any(|a| a == "--mcp") {
        myday_lib::mcp::serve_stdio();
        return;
    }
    if std::env::args().any(|a| a == "--build-info") {
        println!("{}", myday_lib::build_info());
        return;
    }
    // `myday --dump-day [date]`: the day as the window gets it, as JSON (for checking the merge).
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--dump-day") {
        myday_lib::dump_day(args.get(i + 1).cloned());
        return;
    }
    // `myday --dev-api <port>`: the commands over HTTP on 127.0.0.1, on a copy of the database.
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    if let Some(i) = args.iter().position(|a| a == "--dev-api") {
        myday_lib::dev_api::serve(args.get(i + 1).and_then(|p| p.parse().ok()).unwrap_or(1432));
        return;
    }
    myday_lib::run()
}
