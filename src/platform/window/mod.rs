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

use std::sync::atomic::{AtomicBool, Ordering};

pub const MAIN_WINDOW_CLASS_NAME: &str = "AnvilBrowserMainWindow";
pub const PRIVATE_WINDOW_CLASS_NAME: &str = "AnvilBrowserPrivateWindow";

static RELAUNCH_REQUESTED: AtomicBool = AtomicBool::new(false);

pub fn request_relaunch_on_exit() {
    RELAUNCH_REQUESTED.store(true, Ordering::Release);
}

pub fn take_relaunch_requested() -> bool {
    RELAUNCH_REQUESTED.swap(false, Ordering::AcqRel)
}

#[cfg(windows)]
pub(crate) use self::win32_helpers::{
    ctrl_alt_produces_char, load_app_icon, map_vk_to_char_with_shift,
};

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
        window_pos: None,
        detach_tab_file: None,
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
