mod actions;
#[cfg(windows)]
mod app_core;
#[cfg(windows)]
mod app_events;
#[cfg(windows)]
mod app_popups;
#[cfg(windows)]
mod internal_bridge;
#[cfg(windows)]
mod win32_helpers;
#[cfg(windows)]
mod wnd_proc;

pub use self::actions::*;

pub const MAIN_WINDOW_CLASS_NAME: &str = "AnvilBrowserMainWindow";
pub const PRIVATE_WINDOW_CLASS_NAME: &str = "AnvilBrowserPrivateWindow";

#[cfg(windows)]
pub(crate) use self::win32_helpers::load_app_icon;

#[cfg(windows)]
pub fn run_browser_window_with_args(
    args: crate::single_instance::LaunchArgs,
) -> Result<(), String> {
    wnd_proc::run_browser_window_with_args(args)
}

#[cfg(windows)]
pub fn run_browser_window(is_private: bool) -> Result<(), String> {
    run_browser_window_with_args(crate::single_instance::LaunchArgs {
        is_private,
        force_new_window: false,
        open_urls: Vec::new(),
    })
}

#[cfg(not(windows))]
pub fn run_browser_window_with_args(
    _args: crate::single_instance::LaunchArgs,
) -> Result<(), String> {
    Err("AnvilBrowser requires Windows".to_string())
}

#[cfg(not(windows))]
pub fn run_browser_window(_is_private: bool) -> Result<(), String> {
    Err("AnvilBrowser requires Windows".to_string())
}

#[cfg(test)]
mod tests;
