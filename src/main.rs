#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let is_private = std::env::args().skip(1).any(|arg| arg == "--private");
    if !is_private {
        anvil_browser::updater::cleanup_old_binary();
    }
    if let Err(err) = anvil_browser::platform::window::run_browser_window(is_private) {
        report_startup_error(&err);
        std::process::exit(1);
    }
}

#[cfg(all(windows, not(debug_assertions)))]
fn report_startup_error(err: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    use windows_core::{w, HSTRING};

    let text = HSTRING::from(format!("AnvilBrowser başlatılamadı:\n\n{err}"));
    unsafe {
        let _ = MessageBoxW(None, &text, w!("AnvilBrowser Hatası"), MB_OK | MB_ICONERROR);
    }
}

#[cfg(not(all(windows, not(debug_assertions))))]
fn report_startup_error(err: &str) {
    eprintln!("AnvilBrowser failed to start: {err}");
}
