#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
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
