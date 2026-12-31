#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn install_panic_logger() {
    const MAX_CRASH_LOG_BYTES: u64 = 64 * 1024;
    const MAX_PANIC_MSG_CHARS: usize = 2048;

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let log_path = anvil_browser::config::AppPaths::default_windows()
            .root()
            .join("last_crash.log");
        if let Some(parent) = log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        let raw_msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_string()
        };
        let sanitized_msg: String = raw_msg
            .chars()
            .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
            .filter(|c| !c.is_control())
            .take(MAX_PANIC_MSG_CHARS)
            .collect();
        let entry = format!("[{secs}] panic at {location}: {sanitized_msg}\n");

        let truncate = std::fs::metadata(&log_path)
            .map(|m| m.len().saturating_add(entry.len() as u64) > MAX_CRASH_LOG_BYTES)
            .unwrap_or(false);
        let open_res = if truncate {
            std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&log_path)
        } else {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log_path)
        };
        if let Ok(mut file) = open_res {
            use std::io::Write as _;
            let _ = file.write_all(entry.as_bytes());
        }
        default_hook(info);
    }));
}

fn main() {
    install_panic_logger();

    #[cfg(windows)]
    anvil_browser::single_instance::set_app_user_model_id();

    let args = anvil_browser::single_instance::parse_launch_args(std::env::args());

    #[cfg(windows)]
    let _instance_guard = match anvil_browser::single_instance::try_acquire_or_forward(
        &args,
        anvil_browser::platform::window::MAIN_WINDOW_CLASS_NAME,
    ) {
        Ok(anvil_browser::single_instance::InstanceAcquisition::ForwardedToExisting) => {
            return;
        }
        Ok(anvil_browser::single_instance::InstanceAcquisition::Primary(guard)) => Some(guard),
        Ok(anvil_browser::single_instance::InstanceAcquisition::IndependentWindow) => None,
        Err(err) => {
            report_startup_error(&err);
            std::process::exit(1);
        }
    };

    #[cfg(windows)]
    let _running_mutex = anvil_browser::single_instance::acquire_running_mutex();

    #[cfg(windows)]
    let should_cleanup = !args.is_private && _instance_guard.is_some();
    #[cfg(not(windows))]
    let should_cleanup = !args.is_private;

    if should_cleanup {
        anvil_browser::updater::cleanup_old_binary();
        anvil_browser::platform::webview::sweep_orphaned_private_temp_dirs();
        anvil_browser::single_instance::sweep_stale_detach_tab_files();
    }

    if let Err(err) = anvil_browser::platform::window::run_browser_window_with_args(args) {
        report_startup_error(&err);
        std::process::exit(1);
    }

    // Release mutex handles BEFORE spawning the restarted binary so the new instance
    // cleanly acquires primary ownership without forwarding to our exiting process.
    #[cfg(windows)]
    {
        drop(_instance_guard);
        drop(_running_mutex);
    }

    if anvil_browser::platform::window::take_relaunch_requested() {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).spawn();
        }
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
