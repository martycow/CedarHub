#![forbid(unsafe_code)]
// A release build on Windows opens no console window beside the app.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use cedarhub::{app, settings};

fn main() {
    // `cedarhub --mcp <folder>` is the read-only MCP server on stdin / stdout; no window opens.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--version") {
        println!("CedarHub {}", cedarhub::VERSION);
        return;
    }
    if args.first().is_some_and(|a| a == "--mcp") {
        // Read-only unless the user allows proposals, which still change nothing by themselves.
        let propose = args.iter().any(|a| a == "--allow-proposals");
        let Some(folder) = args.iter().skip(1).find(|a| !a.starts_with("--")) else {
            eprintln!("usage: cedarhub --mcp <project folder> [--allow-proposals]");
            std::process::exit(2);
        };
        if let Err(e) = cedarhub::mcp::serve(std::path::Path::new(folder), propose) {
            eprintln!("cedarhub --mcp: {e}");
            std::process::exit(1);
        }
        return;
    }
    // Font smoothing must be known before the first frame; the rest loads in `init`.
    let kept = settings::default_path().map(|p| settings::Settings::load(&p)).unwrap_or_default();
    let mode = kept.font_smoothing;
    let family = if kept.font_ui.is_empty() { cedarhub::ui::theme::READ_FAMILY } else { cedarhub::fonts::lasting(&kept.font_ui) };
    cedarhub::build_in(family).font_smoothing(app::rune_smoothing(mode)).run();
}
