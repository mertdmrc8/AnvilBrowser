mod helpers;
#[cfg(windows)]
mod handlers;
#[cfg(windows)]
mod host;
#[cfg(windows)]
mod popups;

pub use self::helpers::*;
#[cfg(windows)]
pub use self::host::{
    check_webview2_runtime_version, sweep_orphaned_private_temp_dirs, WebViewManager,
};
#[cfg(not(windows))]
pub fn sweep_orphaned_private_temp_dirs() {}

use std::path::PathBuf;


use crate::session::TabId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionDecision {
    AllowOnce,
    AllowAlways,
    DenyOnce,
    DenyAlways,
    Dismiss,
}

impl PermissionDecision {
    pub fn is_allow(self) -> bool {
        matches!(
            self,
            PermissionDecision::AllowOnce | PermissionDecision::AllowAlways
        )
    }

    pub fn should_remember(self) -> bool {
        matches!(
            self,
            PermissionDecision::AllowAlways | PermissionDecision::DenyAlways
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebViewContextMenuAction {
    OpenInSplit(String),
    OpenInPrivate(String),
    OpenInBackgroundTab(String),
    CopyCleanLink(String),
    SearchSelection(String),
}

#[derive(Debug, Clone)]
pub enum WebViewEvent {
    EnvironmentReady {
        browser_pid: Option<u32>,
    },
    EnvironmentFailed(String),
    TabReady(TabId),
    TabFailed(TabId, String),
    TabFocused(TabId),
    TitleChanged(TabId, String),
    UrlChanged(TabId, String),
    LoadingChanged(TabId, bool),
    NavigationCompleted {
        tab_id: TabId,
        ok: bool,
        error_status: i32,
    },
    SecurityStateChanged {
        tab_id: TabId,
        tls_valid: bool,
    },
    ProcessCrashed {
        tab_id: TabId,
        kind: String,
    },
    TabUnresponsive(TabId),
    BrowserProcessExited,
    CloseTabRequested(TabId),
    StatusTextChanged(TabId, String),
    PermissionSeen {
        tab_id: TabId,
        origin: String,
        permission: String,
    },
    PermissionRequested {
        request_id: u64,
        tab_id: TabId,
        origin: String,
        permission: String,
    },
    PermissionExpired(u64),
    AudioStateChanged(TabId, bool),
    FullscreenChanged(TabId, bool),
    AcceleratorKey {
        vk: u16,
        ctrl: bool,
        shift: bool,
        alt: bool,
        alt_gr: bool,
        mapped_char: Option<char>,
    },
    AdBlocked(TabId),
    OpenNewTab(String),
    DownloadState {
        download_id: u64,
        tab_id: TabId,
        url: String,
        filename: String,
        dest_path: String,
        state: String,
    },
    DownloadProgress {
        download_id: u64,
        bytes_received: i64,
        total_bytes: Option<i64>,
    },
    PreviewCaptured(TabId, PathBuf),
    ScreenshotCaptured {
        tab_id: TabId,
        path: String,
        ok: bool,
        error: Option<String>,
        preview_rgba: Option<(u32, u32, Vec<u8>)>,
    },
    FaviconCaptured {
        tab_id: TabId,
        source_url: String,
        png_bytes: Vec<u8>,
    },
    WebMessage(TabId, String),
    FindMatchCount {
        tab_id: TabId,
        current: usize,
        total: usize,
    },
    ScrollCaptured(TabId, f64),
    TabSleepAbortedFormDirty(TabId),
    TabSlept {
        tab_id: TabId,
        preview_path: Option<PathBuf>,
        scroll_y: Option<f64>,
    },
    ContextMenuAction {
        tab_id: TabId,
        action: WebViewContextMenuAction,
    },
    PasswordCaptureCandidate {
        tab_id: TabId,
        origin: String,
        url: String,
        username: String,
        password: String,
    },
}

#[cfg(test)]
mod tests;
