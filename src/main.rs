#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let is_private = std::env::args().skip(1).any(|arg| arg == "--private");
    if let Err(err) = anvil_browser::platform::window::run_browser_window(is_private) {
        eprintln!("AnvilBrowser failed to start: {err}");
        std::process::exit(1);
    }
}
