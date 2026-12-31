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

use std::fmt;
use std::path::PathBuf;


use crate::session::TabId;

/// Heap string wrapper for in-flight credentials that redacts its `Debug` output and
/// zeroizes its underlying UTF-8 byte buffer on drop.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(inner: String) -> Self {
        Self(inner)
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn into_string(mut self) -> String {
        std::mem::take(&mut self.0)
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            // SAFETY: Writing ASCII 0x00 bytes preserves UTF-8 validity before clearing.
            unsafe {
                crate::passwords::zeroize_bytes(self.0.as_bytes_mut());
            }
            self.0.clear();
        }
    }
}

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

#[derive(Clone)]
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
        password: SecretString,
    },
    ReaderModeClosed(TabId),
}

impl fmt::Debug for WebViewEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EnvironmentReady { browser_pid } => f
                .debug_struct("EnvironmentReady")
                .field("browser_pid", browser_pid)
                .finish(),
            Self::EnvironmentFailed(err) => {
                f.debug_tuple("EnvironmentFailed").field(err).finish()
            }
            Self::TabReady(id) => f.debug_tuple("TabReady").field(id).finish(),
            Self::TabFailed(id, err) => f.debug_tuple("TabFailed").field(id).field(err).finish(),
            Self::TabFocused(id) => f.debug_tuple("TabFocused").field(id).finish(),
            Self::TitleChanged(id, title) => {
                f.debug_tuple("TitleChanged").field(id).field(title).finish()
            }
            Self::UrlChanged(id, url) => f.debug_tuple("UrlChanged").field(id).field(url).finish(),
            Self::LoadingChanged(id, loading) => f
                .debug_tuple("LoadingChanged")
                .field(id)
                .field(loading)
                .finish(),
            Self::NavigationCompleted {
                tab_id,
                ok,
                error_status,
            } => f
                .debug_struct("NavigationCompleted")
                .field("tab_id", tab_id)
                .field("ok", ok)
                .field("error_status", error_status)
                .finish(),
            Self::SecurityStateChanged { tab_id, tls_valid } => f
                .debug_struct("SecurityStateChanged")
                .field("tab_id", tab_id)
                .field("tls_valid", tls_valid)
                .finish(),
            Self::ProcessCrashed { tab_id, kind } => f
                .debug_struct("ProcessCrashed")
                .field("tab_id", tab_id)
                .field("kind", kind)
                .finish(),
            Self::TabUnresponsive(id) => f.debug_tuple("TabUnresponsive").field(id).finish(),
            Self::BrowserProcessExited => f.write_str("BrowserProcessExited"),
            Self::CloseTabRequested(id) => f.debug_tuple("CloseTabRequested").field(id).finish(),
            Self::StatusTextChanged(id, text) => f
                .debug_tuple("StatusTextChanged")
                .field(id)
                .field(text)
                .finish(),
            Self::PermissionSeen {
                tab_id,
                origin,
                permission,
            } => f
                .debug_struct("PermissionSeen")
                .field("tab_id", tab_id)
                .field("origin", origin)
                .field("permission", permission)
                .finish(),
            Self::PermissionRequested {
                request_id,
                tab_id,
                origin,
                permission,
            } => f
                .debug_struct("PermissionRequested")
                .field("request_id", request_id)
                .field("tab_id", tab_id)
                .field("origin", origin)
                .field("permission", permission)
                .finish(),
            Self::PermissionExpired(id) => f.debug_tuple("PermissionExpired").field(id).finish(),
            Self::AudioStateChanged(id, playing) => f
                .debug_tuple("AudioStateChanged")
                .field(id)
                .field(playing)
                .finish(),
            Self::FullscreenChanged(id, fs) => f
                .debug_tuple("FullscreenChanged")
                .field(id)
                .field(fs)
                .finish(),
            Self::AcceleratorKey {
                vk,
                ctrl,
                shift,
                alt,
                alt_gr,
                mapped_char,
            } => f
                .debug_struct("AcceleratorKey")
                .field("vk", vk)
                .field("ctrl", ctrl)
                .field("shift", shift)
                .field("alt", alt)
                .field("alt_gr", alt_gr)
                .field("mapped_char", mapped_char)
                .finish(),
            Self::AdBlocked(id) => f.debug_tuple("AdBlocked").field(id).finish(),
            Self::OpenNewTab(url) => f.debug_tuple("OpenNewTab").field(url).finish(),
            Self::DownloadState {
                download_id,
                tab_id,
                url,
                filename,
                dest_path,
                state,
            } => f
                .debug_struct("DownloadState")
                .field("download_id", download_id)
                .field("tab_id", tab_id)
                .field("url", url)
                .field("filename", filename)
                .field("dest_path", dest_path)
                .field("state", state)
                .finish(),
            Self::DownloadProgress {
                download_id,
                bytes_received,
                total_bytes,
            } => f
                .debug_struct("DownloadProgress")
                .field("download_id", download_id)
                .field("bytes_received", bytes_received)
                .field("total_bytes", total_bytes)
                .finish(),
            Self::PreviewCaptured(id, path) => {
                f.debug_tuple("PreviewCaptured").field(id).field(path).finish()
            }
            Self::ScreenshotCaptured {
                tab_id,
                path,
                ok,
                error,
                preview_rgba,
            } => f
                .debug_struct("ScreenshotCaptured")
                .field("tab_id", tab_id)
                .field("path", path)
                .field("ok", ok)
                .field("error", error)
                .field(
                    "preview_rgba",
                    &preview_rgba.as_ref().map(|(w, h, b)| (*w, *h, b.len())),
                )
                .finish(),
            Self::FaviconCaptured {
                tab_id,
                source_url,
                png_bytes,
            } => f
                .debug_struct("FaviconCaptured")
                .field("tab_id", tab_id)
                .field("source_url", source_url)
                .field("png_bytes_len", &png_bytes.len())
                .finish(),
            Self::WebMessage(id, msg) => {
                f.debug_tuple("WebMessage").field(id).field(msg).finish()
            }
            Self::FindMatchCount {
                tab_id,
                current,
                total,
            } => f
                .debug_struct("FindMatchCount")
                .field("tab_id", tab_id)
                .field("current", current)
                .field("total", total)
                .finish(),
            Self::ScrollCaptured(id, y) => {
                f.debug_tuple("ScrollCaptured").field(id).field(y).finish()
            }
            Self::TabSleepAbortedFormDirty(id) => {
                f.debug_tuple("TabSleepAbortedFormDirty").field(id).finish()
            }
            Self::TabSlept {
                tab_id,
                preview_path,
                scroll_y,
            } => f
                .debug_struct("TabSlept")
                .field("tab_id", tab_id)
                .field("preview_path", preview_path)
                .field("scroll_y", scroll_y)
                .finish(),
            Self::ContextMenuAction { tab_id, action } => f
                .debug_struct("ContextMenuAction")
                .field("tab_id", tab_id)
                .field("action", action)
                .finish(),
            Self::PasswordCaptureCandidate {
                tab_id,
                origin,
                url,
                username,
                password: _,
            } => f
                .debug_struct("PasswordCaptureCandidate")
                .field("tab_id", tab_id)
                .field("origin", origin)
                .field("url", url)
                .field("username", username)
                .field("password", &"[REDACTED]")
                .finish(),
            Self::ReaderModeClosed(id) => f.debug_tuple("ReaderModeClosed").field(id).finish(),
        }
    }
}

#[cfg(test)]
mod tests;
