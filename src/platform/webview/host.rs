use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, Once, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, GetAvailableCoreWebView2BrowserVersionString,
    ICoreWebView2, ICoreWebView2Controller, ICoreWebView2Controller2,
    ICoreWebView2CreateCoreWebView2ControllerCompletedHandler, ICoreWebView2Deferral,
    ICoreWebView2DownloadOperation, ICoreWebView2Environment, ICoreWebView2Environment10,
    ICoreWebView2EnvironmentOptions, ICoreWebView2PermissionRequestedEventArgs,
    ICoreWebView2Profile2,
    ICoreWebView2Profile4, ICoreWebView2Settings4, ICoreWebView2WebResourceRequestedEventArgs2,
    ICoreWebView2_11, ICoreWebView2_12, ICoreWebView2_13, ICoreWebView2_14, ICoreWebView2_15,
    ICoreWebView2_16, ICoreWebView2_19, ICoreWebView2_2, ICoreWebView2_22, ICoreWebView2_25,
    ICoreWebView2_4, ICoreWebView2_8, COREWEBVIEW2_BROWSING_DATA_KINDS,
    COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY,
    COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE, COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES,
    COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE,
    COREWEBVIEW2_BROWSING_DATA_KINDS_DOWNLOAD_HISTORY,
    COREWEBVIEW2_BROWSING_DATA_KINDS_INDEXED_DB, COREWEBVIEW2_BROWSING_DATA_KINDS_LOCAL_STORAGE,
    COREWEBVIEW2_BROWSING_DATA_KINDS_SERVICE_WORKERS,
    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG,
    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, COREWEBVIEW2_COLOR,
    COREWEBVIEW2_DOWNLOAD_STATE, COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED,
    COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
    COREWEBVIEW2_PERMISSION_KIND, COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY,
    COREWEBVIEW2_PERMISSION_KIND_CAMERA, COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ,
    COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE, COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION,
    COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS, COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
    COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES,
    COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS,
    COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS, COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS,
    COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT, COREWEBVIEW2_PERMISSION_STATE,
    COREWEBVIEW2_PERMISSION_STATE_ALLOW, COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
    COREWEBVIEW2_PERMISSION_STATE_DENY, COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
    COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT, COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER,
    COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_FRAME_RENDER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
    COREWEBVIEW2_PROCESS_FAILED_KIND_UTILITY_PROCESS_EXITED, COREWEBVIEW2_WEB_RESOURCE_CONTEXT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_DOCUMENT,
    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_NONE,
};
use webview2_com::{
    take_pwstr,
    AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    CapturePreviewCompletedHandler,
    ClearBrowsingDataCompletedHandler,
    CoreWebView2EnvironmentOptions,
    CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler,
    ExecuteScriptCompletedHandler,
    GetCookiesCompletedHandler,
    WebResourceRequestedEventHandler,
};
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError, HWND, POINT, RECT, STILL_ACTIVE};
use windows::Win32::Graphics::Gdi::{
    CreateRoundRectRgn, DeleteObject, ScreenToClient, SetWindowRgn,
};
use windows::Win32::System::Com::{IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{SHCreateMemStream, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GetClassNameW, GetParent, GetWindow, GetWindowRect, IsWindow, IsWindowVisible,
    GW_CHILD, GW_HWNDNEXT, SW_SHOWNORMAL,
};
use windows_core::{w, BOOL, HSTRING, Interface, PCWSTR, PWSTR};

use crate::adblock_engine::AdblockService;
use crate::config::{
    atomic_write_bytes_no_sync, is_internal_url, AppPaths, GpuAccelerationMode, HOME_PAGE_URL,
};
use crate::session::TabId;
use crate::ui::layout::Rect;

use super::helpers::{
    build_cosmetic_inject_js, build_dirty_edit_tracker_doc_created_js,
    build_early_adblock_doc_created_js, build_exit_reader_mode_js, build_find_count_js,
    build_find_js, build_force_dark_css_js, build_reader_mode_js, build_remove_all_cosmetic_js,
    build_remove_early_cosmetic_js, build_request_pip_js, build_screenshot_preview_rgba,
    build_sleep_probe_js, build_toggle_media_playback_js, classify_document_request,
    generate_home_bridge_nonce, generate_session_random_hex32, inject_home_bridge_nonce_script,
    is_exact_or_subdomain, map_resource_context, normalize_permission_origin,
    parse_find_match_count_json, parse_sleep_probe_json, percent_decode_utf8, resize_preview_jpeg,
    sanitize_download_filename, should_abort_sleep_for_dirty_form, should_navigate_on_wake,
    write_screenshot_unique,
};

const MAX_STREAM_BYTES: usize = 64 * 1024 * 1024;
const SCREENSHOT_PREVIEW_MAX_W: u32 = 560;
const SCREENSHOT_PREVIEW_MAX_H: u32 = 320;
use super::{PermissionDecision, WebViewEvent};

use super::handlers::wire_tab_handlers;
use super::popups::*;

pub(super) const MAX_WEB_MESSAGE_BYTES: usize = 256 * 1024;
pub(super) const SLEEP_OP_TIMEOUT: Duration = Duration::from_secs(8);
pub(super) const PERMISSION_PROMPT_TIMEOUT: Duration = Duration::from_secs(30);
pub(super) const MAX_PREVIEW_QUEUE_DEPTH: usize = 8;
pub(super) const POPUP_CLASS_NAME: PCWSTR = w!("AnvilBrowserOAuthPopup");
pub(super) const MIN_ZOOM: f64 = 0.25;
pub(super) const MAX_ZOOM: f64 = 5.0;
pub(super) const DEFAULT_POPUP_W: i32 = 520;
pub(super) const DEFAULT_POPUP_H: i32 = 680;
/// `HRESULT_FROM_WIN32(ERROR_INVALID_STATE)` — returned by WebView2 when another process
/// already initialized the same `UserDataFolder` with different `AdditionalBrowserArguments`.
pub(super) const HRESULT_ERROR_INVALID_STATE: i32 = 0x8007_139Fu32 as i32;
/// `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)` — returned if `TargetCompatibleBrowserVersion`
/// exceeds the installed Evergreen runtime.
pub(super) const HRESULT_ERROR_FILE_NOT_FOUND: i32 = 0x8007_0002u32 as i32;
/// `E_INVALIDARG` — returned if WebView2 rejects a custom environment options argument/version.
pub(super) const HRESULT_E_INVALIDARG: i32 = 0x8007_0057u32 as i32;

/// Ordered list of `AdditionalBrowserArguments` candidates to try when initializing WebView2.
///
/// The first entry is the user's configured `GpuAccelerationMode`. Subsequent entries are tried
/// ONLY if WebView2 returns `ERROR_INVALID_STATE` (`0x8007139F`) because an already-running
/// window holds the same `UserDataFolder` with a different GPU mode (or `None` during upgrade).
pub(crate) fn build_env_option_candidates(
    preferred: GpuAccelerationMode,
) -> Vec<Option<&'static str>> {
    let mut out = Vec::with_capacity(4);
    out.push(Some(preferred.webview_browser_args()));
    for mode in GpuAccelerationMode::ALL {
        let args = mode.webview_browser_args();
        if !out.contains(&Some(args)) {
            out.push(Some(args));
        }
    }
    out.push(None);
    out
}

/// Extracts the 4-component dotted numeric version prefix (e.g. `"145.0.3800.47"` from
/// `"145.0.3800.47 beta"`) for `ICoreWebView2EnvironmentOptions::SetTargetCompatibleBrowserVersion`,
/// preventing failures on machines whose installed Evergreen WebView2 Runtime is older than
/// `webview2-com-sys`'s compile-time `CORE_WEBVIEW_TARGET_PRODUCT_VERSION`.
pub(crate) fn normalize_target_browser_version(runtime_version: &str) -> String {
    let first = runtime_version
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim();
    let mut count = 0usize;
    let all_valid = !first.is_empty()
        && first.split('.').all(|part| {
            count += 1;
            !part.is_empty()
                && part.bytes().all(|b| b.is_ascii_digit())
                && part.parse::<u32>().is_ok()
        });
    if all_valid && count == 4 {
        first.to_string()
    } else {
        String::new()
    }
}

/// Chooses the next candidate index to retry after `CreateCoreWebView2EnvironmentWithOptions`
/// fails with `hr_code` at `current_idx`.
///
/// - `ERROR_INVALID_STATE`: advance sequentially to match an already-running process on the
///   same `UserDataFolder`.
/// - `ERROR_FILE_NOT_FOUND` / `E_INVALIDARG` when custom options were supplied: jump directly
///   to the `None` (default WebView2 options) fallback without repeating custom-option attempts.
pub(crate) fn next_env_init_attempt_idx(
    candidates: &[Option<&'static str>],
    current_idx: usize,
    hr_code: i32,
) -> Option<usize> {
    let used_custom_options = candidates.get(current_idx).copied().flatten().is_some();
    if hr_code == HRESULT_ERROR_INVALID_STATE {
        (current_idx + 1 < candidates.len()).then_some(current_idx + 1)
    } else if used_custom_options
        && (hr_code == HRESULT_ERROR_FILE_NOT_FOUND || hr_code == HRESULT_E_INVALIDARG)
    {
        candidates
            .iter()
            .position(Option::is_none)
            .filter(|&idx| idx > current_idx)
    } else {
        None
    }
}

fn create_env_options(
    browser_args: &str,
    target_version: &str,
) -> ICoreWebView2EnvironmentOptions {
    let opts = CoreWebView2EnvironmentOptions::default();
    unsafe {
        opts.set_additional_browser_arguments(browser_args.to_string());
        if !target_version.is_empty() {
            opts.set_target_compatible_browser_version(target_version.to_string());
        }
    }
    opts.into()
}

pub(super) static POPUP_CLASS_ONCE: Once = Once::new();

pub(super) struct ActiveDownloadEntry {
    pub(super) tab_id: TabId,
    pub(super) op: ICoreWebView2DownloadOperation,
    pub(super) dest_path: PathBuf,
    pub(super) bytes_token: i64,
    pub(super) state_token: i64,
}

pub(super) struct PendingPermissionEntry {
    pub(super) args: ICoreWebView2PermissionRequestedEventArgs,
    pub(super) deferral: ICoreWebView2Deferral,
    pub(super) tab_id: TabId,
    pub(super) origin: String,
    pub(super) permission: String,
    pub(super) created_at: Instant,
}

pub(super) type SharedQueue = Rc<RefCell<VecDeque<InternalMsg>>>;
pub(super) type WeakQueue = Weak<RefCell<VecDeque<InternalMsg>>>;
pub(super) type SharedPendingPopups = Rc<RefCell<HashMap<u64, isize>>>;
pub(super) type SharedCancelledPopups = Rc<RefCell<HashSet<u64>>>;
pub(super) type SharedDownloads = Rc<RefCell<HashMap<u64, ActiveDownloadEntry>>>;
pub(super) type SharedPermissions = Arc<RwLock<HashMap<(String, String), bool>>>;
pub(super) type SharedPendingPermissions = Rc<RefCell<HashMap<u64, PendingPermissionEntry>>>;
pub(super) type PendingMainNav = Rc<RefCell<Option<String>>>;

/// Checks whether the Evergreen WebView2 Runtime is installed and returns its version string.
pub fn check_webview2_runtime_version() -> Result<String, String> {
    let mut version_raw = PWSTR::null();
    unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version_raw) }
        .map_err(|err| {
            format!(
                "WebView2 Runtime bulunamadı. Lütfen Microsoft Edge WebView2 Runtime yükleyin. ({err})"
            )
        })?;
    let version = take_pwstr(version_raw);
    if version.trim().is_empty() {
        return Err(
            "WebView2 Runtime sürüm bilgisi boş döndü. Lütfen WebView2 Runtime kurulumunu kontrol edin."
                .to_string(),
        );
    }
    Ok(version)
}

pub(super) struct PreviewJob {
    pub(super) tab_id: TabId,
    pub(super) op_id: u64,
    pub(super) png_bytes: Vec<u8>,
    pub(super) preview_out_path: PathBuf,
    pub(super) is_sleep: bool,
    pub(super) sleep_guard: Option<SleepOpGuard>,
    pub(super) event_tx: Sender<WebViewEvent>,
    pub(super) preview_tx: Sender<PreviewWorkerResult>,
    pub(super) wake_ui: Arc<dyn Fn() + Send + Sync>,
}

/// Single bounded background preview encoder worker thread (queue cap: 8 frames).
/// Drops stale frames instead of spawning unbounded per-tab encoder threads.
#[derive(Clone)]
pub(super) struct PreviewEncoderPool {
    pub(super) inner: Rc<RefCell<PreviewEncoderPoolInner>>,
}

pub(super) struct PreviewEncoderPoolInner {
    pub(super) tx: Option<Sender<PreviewJob>>,
    pub(super) queued: Arc<AtomicUsize>,
    pub(super) _worker: Option<JoinHandle<()>>,
}

impl PreviewEncoderPool {
    pub(super) fn new() -> Self {
        Self {
            inner: Rc::new(RefCell::new(PreviewEncoderPoolInner {
                tx: None,
                queued: Arc::new(AtomicUsize::new(0)),
                _worker: None,
            })),
        }
    }

    pub(super) fn ensure_started(&self) -> Option<(Sender<PreviewJob>, Arc<AtomicUsize>)> {
        let mut inner = self.inner.borrow_mut();
        if let Some(ref tx) = inner.tx {
            return Some((tx.clone(), Arc::clone(&inner.queued)));
        }
        let (tx, rx) = mpsc::channel::<PreviewJob>();
        let queued = Arc::clone(&inner.queued);
        let queued_worker = Arc::clone(&queued);
        let worker = std::thread::Builder::new()
            .name("anvil-preview-pool".to_string())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    queued_worker.fetch_sub(1, Ordering::AcqRel);
                    if job.sleep_guard.as_ref().is_some_and(|g| !g.is_active()) {
                        continue;
                    }
                    let encoded = resize_preview_jpeg(&job.png_bytes);
                    if job.sleep_guard.as_ref().is_some_and(|g| !g.is_active()) {
                        continue;
                    }
                    let saved = encoded
                        .and_then(|jpeg| {
                            atomic_write_bytes_no_sync(&job.preview_out_path, &jpeg)
                                .map_err(|err| format!("failed to write preview JPEG: {err}"))
                        })
                        .ok()
                        .map(|()| job.preview_out_path);
                    if job.sleep_guard.as_ref().is_some_and(|g| !g.is_active()) {
                        continue;
                    }
                    if let Some(ref path) = saved {
                        let _ = job
                            .event_tx
                            .send(WebViewEvent::PreviewCaptured(job.tab_id, path.clone()));
                    }
                    if job.is_sleep {
                        let _ = job.preview_tx.send(PreviewWorkerResult {
                            tab_id: job.tab_id,
                            op_id: job.op_id,
                            preview_path: saved,
                            is_sleep: true,
                        });
                    }
                    (job.wake_ui)();
                }
            })
            .ok()?;
        inner.tx = Some(tx.clone());
        inner._worker = Some(worker);
        Some((tx, queued))
    }

    pub(super) fn submit(&self, job: PreviewJob) {
        let Some((tx, queued)) = self.ensure_started() else {
            if job.is_sleep {
                let _ = job.preview_tx.send(PreviewWorkerResult {
                    tab_id: job.tab_id,
                    op_id: job.op_id,
                    preview_path: None,
                    is_sleep: true,
                });
                (job.wake_ui)();
            }
            return;
        };
        let prev = queued.fetch_add(1, Ordering::AcqRel);
        if prev >= MAX_PREVIEW_QUEUE_DEPTH {
            queued.fetch_sub(1, Ordering::AcqRel);
            if job.is_sleep {
                let _ = job.preview_tx.send(PreviewWorkerResult {
                    tab_id: job.tab_id,
                    op_id: job.op_id,
                    preview_path: None,
                    is_sleep: true,
                });
                (job.wake_ui)();
            }
            return;
        }
        if let Err(err) = tx.send(job) {
            queued.fetch_sub(1, Ordering::AcqRel);
            let dropped = err.0;
            if dropped.is_sleep {
                let _ = dropped.preview_tx.send(PreviewWorkerResult {
                    tab_id: dropped.tab_id,
                    op_id: dropped.op_id,
                    preview_path: None,
                    is_sleep: true,
                });
                (dropped.wake_ui)();
            }
        }
    }
}

impl Drop for PreviewEncoderPoolInner {
    fn drop(&mut self) {
        // Drop sender to signal worker exit without blocking UI shutdown on join().
        self.tx.take();
        self._worker.take();
    }
}

#[derive(Clone)]
pub(super) struct SleepOpGuard {
    pub(super) op_id: u64,
    pub(super) active_op_id: Arc<AtomicU64>,
}

impl SleepOpGuard {
    pub(super) fn is_active(&self) -> bool {
        self.active_op_id.load(Ordering::Acquire) == self.op_id
    }
}

pub(super) struct PreviewWorkerResult {
    pub(super) tab_id: TabId,
    pub(super) op_id: u64,
    pub(super) preview_path: Option<PathBuf>,
    pub(super) is_sleep: bool,
}

#[derive(Clone)]
pub(super) struct SharedAdblockContext {
    pub(super) adblock: Arc<RwLock<Arc<AdblockService>>>,
    pub(super) paused_domains: Arc<RwLock<Arc<BTreeSet<String>>>>,
    pub(super) adblock_enabled: Arc<AtomicBool>,
    pub(super) force_dark_domains: Arc<RwLock<Arc<BTreeSet<String>>>>,
    pub(super) worker_block_dedup: Arc<Mutex<VecDeque<(String, Instant)>>>,
}

pub(super) struct PendingTabRequest {
    pub(super) gen: u64,
    pub(super) parent_hwnd: isize,
    pub(super) url: String,
    pub(super) pending_html: Option<String>,
    pub(super) bounds: Rect,
    pub(super) scroll_y: f64,
    pub(super) zoom_factor: f64,
    pub(super) visible: bool,
    pub(super) low_memory: bool,
    pub(super) muted: bool,
    pub(super) cancelled: bool,
}

pub(super) struct SleepOp {
    pub(super) op_id: u64,
    pub(super) started_at: Instant,
    pub(super) force: bool,
    pub(super) form_dirty: bool,
    pub(super) scroll_done: bool,
    pub(super) preview_done: bool,
    pub(super) scroll_y: Option<f64>,
    pub(super) preview_path: Option<PathBuf>,
}

pub(super) struct TabTokens {
    pub(super) accelerator: i64,
    pub(super) got_focus: i64,
    pub(super) title: i64,
    pub(super) source: i64,
    pub(super) nav_starting: i64,
    pub(super) nav_completed: i64,
    pub(super) fullscreen: i64,
    pub(super) new_window: i64,
    pub(super) window_close: i64,
    pub(super) web_resource: i64,
    pub(super) web_message: i64,
    pub(super) process_failed: i64,
    pub(super) permission: i64,
    pub(super) status_bar: Option<i64>,
    pub(super) cert_error: Option<i64>,
    pub(super) dom_loaded: Option<i64>,
    pub(super) download: Option<i64>,
    pub(super) audio: Option<i64>,
    pub(super) favicon_changed: Option<i64>,
    pub(super) context_menu: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TabCornerRgnState {
    /// Initial or invalidated region state (e.g. after minimize/restore or child HWND change);
    /// the next `apply_tab_corner_rgn` must explicitly apply or clear `SetWindowRgn`.
    Unknown,
    /// Explicitly unclipped via `SetWindowRgn(child, None, true)`.
    Unclipped,
    /// Explicitly clipped to rounded rect `(w, h, radius_px)`.
    Rounded(i32, i32, i32),
}

pub(crate) fn desired_tab_corner_rgn_state(w: i32, h: i32, radius_px: i32) -> TabCornerRgnState {
    let r = radius_px.max(0);
    if r <= 0 {
        TabCornerRgnState::Unclipped
    } else {
        TabCornerRgnState::Rounded(w, h, r)
    }
}

pub(super) struct LiveTab {
    pub(super) parent_hwnd: isize,
    pub(super) bounds: Rect,
    pub(super) child_hwnd: Option<isize>,
    pub(super) last_rgn: TabCornerRgnState,
    pub(super) controller: ICoreWebView2Controller,
    pub(super) webview: ICoreWebView2,
    pub(super) tokens: TabTokens,
    pub(super) doc_created_script_id: Rc<RefCell<Option<String>>>,
    pub(super) doc_created_script_gen: Rc<Cell<u64>>,
    pub(super) pw_capture_script_id: Rc<RefCell<Option<String>>>,
    pub(super) pw_capture_script_gen: Rc<Cell<u64>>,
    pub(super) is_home_page: Rc<Cell<bool>>,
    pub(super) pending_home_loads: Rc<Cell<u32>>,
    pub(super) home_bridge_nonce: Rc<RefCell<Option<String>>>,
    pub(super) cached_source_url: Rc<RefCell<String>>,
    pub(super) pending_scroll_restore: Rc<Cell<Option<f64>>>,
    pub(super) visible: bool,
    pub(super) active_sleep_op: Arc<AtomicU64>,
    pub(super) sleep_op: Option<SleepOp>,
}


pub(super) enum InternalMsg {
    EnvCreated {
        gen: u64,
        attempt_idx: usize,
        result: Result<ICoreWebView2Environment, (Option<i32>, String)>,
    },
    TabCreated {
        tab_id: TabId,
        gen: u64,
        result: Result<ICoreWebView2Controller, String>,
    },
    SleepProbeDone {
        tab_id: TabId,
        op_id: u64,
        scroll_y: Option<f64>,
        form_dirty: bool,
    },
    BrowserProcessExited,
    PopupReady {
        popup_id: u64,
        hwnd: HWND,
        controller: ICoreWebView2Controller,
        webview: ICoreWebView2,
        close_token: i64,
        web_resource_token: i64,
        source_token: i64,
        title_token: i64,
        nav_starting_token: i64,
        cert_error_token: Option<i64>,
        process_failed_token: i64,
        permission_token: i64,
        download_token: Option<i64>,
        new_window_token: i64,
    },
    ResizePopup(u64),
    ClosePopup(u64),
}

/// STA UI-thread host for all WebView2 controllers, adblock interception, OAuth popups,
/// preview captures, and real tab unloading.
pub struct WebViewManager {
    pub(super) paths: AppPaths,
    pub(super) is_private: bool,
    pub(super) private_user_data_dir: Option<PathBuf>,
    pub(super) adblock_ctx: SharedAdblockContext,
    pub(super) event_tx: Sender<WebViewEvent>,
    pub(super) wake_ui: Arc<dyn Fn() + Send + Sync>,
    pub(super) internal_queue: SharedQueue,
    pub(super) preview_tx: Sender<PreviewWorkerResult>,
    pub(super) preview_rx: Receiver<PreviewWorkerResult>,
    pub(super) preview_pool: PreviewEncoderPool,
    pub(super) environment: Option<ICoreWebView2Environment>,
    pub(super) env_initializing: bool,
    pub(super) env_init_gen: u64,
    pub(super) env_init_mode: GpuAccelerationMode,
    pub(super) env_target_version: String,
    pub(super) gpu_acceleration: GpuAccelerationMode,
    pub(super) browser_pid: Option<u32>,
    pub(super) next_gen: u64,
    pub(super) next_op_id: u64,
    pub(super) next_popup_id: Rc<Cell<u64>>,
    pub(super) next_download_id: Rc<Cell<u64>>,
    pub(super) next_permission_id: Rc<Cell<u64>>,
    pub(super) pending_tabs: HashMap<TabId, PendingTabRequest>,
    pub(super) creating_tabs: HashMap<TabId, PendingTabRequest>,
    pub(super) tabs: HashMap<TabId, LiveTab>,
    pub(super) pending_popups: SharedPendingPopups,
    pub(super) cancelled_popups: SharedCancelledPopups,
    pub(super) popups: HashMap<u64, PopupEntry>,
    pub(super) active_downloads: SharedDownloads,
    pub(super) site_permissions: SharedPermissions,
    pub(super) pending_permissions: SharedPendingPermissions,
    pub(super) default_bg: Rc<Cell<(u8, u8, u8, u8)>>,
    pub(super) autofill_state: Rc<Cell<(bool, bool)>>,
    pub(super) preferred_color_scheme_dark: bool,
    pub(super) pending_clear_data: Vec<(i32, Option<(f64, f64)>)>,
    pub(super) download_dir: Arc<RwLock<Option<PathBuf>>>,
    pub(super) viewport_corner_radius: i32,
    pub(super) defer_corner_rgn: bool,
    pub(super) window_minimized: bool,
    pub(super) search_engine_label: Rc<RefCell<String>>,
    pub(super) pw_capture_nonce: Rc<String>,
    pub(super) pw_capture_script: Option<String>,
}

impl WebViewManager {
    pub fn new(
        paths: AppPaths,
        is_private: bool,
        adblock: Arc<RwLock<Arc<AdblockService>>>,
        paused_domains: Arc<RwLock<Arc<BTreeSet<String>>>>,
        adblock_enabled: Arc<AtomicBool>,
        event_tx: Sender<WebViewEvent>,
        wake_ui: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let (preview_tx, preview_rx) = mpsc::channel();
        let private_user_data_dir = is_private.then(make_private_user_data_dir);
        Self {
            paths,
            is_private,
            private_user_data_dir,
            adblock_ctx: SharedAdblockContext {
                adblock,
                paused_domains,
                adblock_enabled,
                force_dark_domains: Arc::new(RwLock::new(Arc::new(BTreeSet::new()))),
                worker_block_dedup: Arc::new(Mutex::new(VecDeque::new())),
            },
            event_tx,
            wake_ui,
            internal_queue: Rc::new(RefCell::new(VecDeque::new())),
            preview_tx,
            preview_rx,
            preview_pool: PreviewEncoderPool::new(),
            environment: None,
            env_initializing: false,
            env_init_gen: 0,
            env_init_mode: GpuAccelerationMode::Auto,
            env_target_version: String::new(),
            gpu_acceleration: GpuAccelerationMode::Auto,
            browser_pid: None,
            next_gen: 1,
            next_op_id: 1,
            next_popup_id: Rc::new(Cell::new(1)),
            next_download_id: Rc::new(Cell::new(1)),
            next_permission_id: Rc::new(Cell::new(1)),
            pending_tabs: HashMap::new(),
            creating_tabs: HashMap::new(),
            tabs: HashMap::new(),
            pending_popups: Rc::new(RefCell::new(HashMap::new())),
            cancelled_popups: Rc::new(RefCell::new(HashSet::new())),
            popups: HashMap::new(),
            active_downloads: Rc::new(RefCell::new(HashMap::new())),
            site_permissions: Arc::new(RwLock::new(HashMap::new())),
            pending_permissions: Rc::new(RefCell::new(HashMap::new())),
            default_bg: Rc::new(Cell::new((18, 18, 22, 255))),
            autofill_state: Rc::new(Cell::new((true, true))),
            preferred_color_scheme_dark: true,
            pending_clear_data: Vec::new(),
            download_dir: Arc::new(RwLock::new(None)),
            viewport_corner_radius: 0,
            defer_corner_rgn: false,
            window_minimized: false,
            search_engine_label: Rc::new(RefCell::new("Google".to_string())),
            pw_capture_nonce: Rc::new(generate_session_random_hex32()),
            pw_capture_script: None,
        }
    }

    /// Defers `SetWindowRgn` updates while a sidebar slide animation is active; once cleared,
    /// the next `set_tab_bounds` applies the final rounded region cleanly.
    pub fn set_defer_corner_rgn(&mut self, defer: bool) {
        self.defer_corner_rgn = defer;
    }

    pub fn set_viewport_corner_radius(&mut self, radius_px: i32) {
        let r = radius_px.max(0);
        let changed = r != self.viewport_corner_radius;
        self.viewport_corner_radius = r;
        if changed && !self.window_minimized {
            for tab in self.tabs.values_mut() {
                if tab.visible {
                    apply_tab_corner_rgn(tab, r);
                }
            }
        }
    }

    pub fn refresh_tab_corner_rgn(&mut self, tab_id: TabId) {
        if self.window_minimized {
            return;
        }
        let r = self.viewport_corner_radius;
        if let Some(tab) = self.tabs.get_mut(&tab_id) {
            if tab.visible {
                apply_tab_corner_rgn(tab, r);
            }
        }
    }

    /// Synchronizes live WebView2 controllers with the host window's minimized/restored state.
    ///
    /// On minimize: hides visible controllers via `SetIsVisible(false)` WITHOUT calling
    /// `SetBounds(0, 0, 0, 0)`, preventing Chromium's DirectComposition swapchain from stalling
    /// when the window is restored from the taskbar.
    /// On restore: reapplies non-empty bounds, transitions `SetIsVisible(false -> true)` to wake
    /// the Viz compositor, calls `NotifyParentWindowPositionChanged()`, and refreshes corner regions.
    pub fn set_window_minimized(&mut self, minimized: bool) {
        if self.window_minimized == minimized {
            return;
        }
        self.window_minimized = minimized;
        let r = self.viewport_corner_radius;
        let defer_rgn = self.defer_corner_rgn;
        if minimized {
            for tab in self.tabs.values_mut() {
                if tab.visible {
                    unsafe {
                        let _ = tab.controller.SetIsVisible(false);
                    }
                    // Keep `child_hwnd` cached (validated by `find_tab_child_hwnd`), but mark
                    // `last_rgn` unknown so restore always reapplies or clears `SetWindowRgn`.
                    tab.last_rgn = TabCornerRgnState::Unknown;
                }
            }
        } else {
            for tab in self.tabs.values_mut() {
                if tab.visible {
                    if tab.bounds.w > 0 && tab.bounds.h > 0 {
                        apply_bounds(&tab.controller, tab.bounds);
                    }
                    set_controller_visibility_and_memory(
                        &tab.controller,
                        &tab.webview,
                        true,
                        false,
                    );
                    unsafe {
                        let _ = tab.controller.NotifyParentWindowPositionChanged();
                    }
                    tab.last_rgn = TabCornerRgnState::Unknown;
                    if !defer_rgn && tab.bounds.w > 0 && tab.bounds.h > 0 {
                        apply_tab_corner_rgn(tab, r);
                    }
                }
            }
        }
    }

    /// Notifies visible WebView2 controllers when the parent window moves or reactivates
    /// so DirectComposition surfaces, popups, and `<select>` menus stay aligned.
    pub fn notify_parent_window_position_changed(&self) {
        if self.window_minimized {
            return;
        }
        for tab in self.tabs.values() {
            if tab.visible {
                unsafe {
                    let _ = tab.controller.NotifyParentWindowPositionChanged();
                }
            }
        }
    }

    pub fn set_gpu_acceleration(&mut self, mode: GpuAccelerationMode) {
        self.gpu_acceleration = mode;
    }

    pub fn init_environment(&mut self) -> Result<(), String> {
        if self.environment.is_some() || self.env_initializing {
            return Ok(());
        }
        let runtime_version = check_webview2_runtime_version().inspect_err(|err| {
            self.emit_event(WebViewEvent::EnvironmentFailed(err.clone()));
        })?;
        self.env_target_version = normalize_target_browser_version(&runtime_version);
        self.env_init_mode = self.gpu_acceleration;
        self.env_init_gen = self.env_init_gen.wrapping_add(1).max(1);
        let gen = self.env_init_gen;
        self.start_env_init_attempt(gen, 0).inspect_err(|err| {
            self.emit_event(WebViewEvent::EnvironmentFailed(err.clone()));
        })
    }

    fn resolve_user_data_path(&self) -> Result<PathBuf, String> {
        if let Some(ref priv_dir) = self.private_user_data_dir {
            std::fs::create_dir_all(priv_dir)
                .map_err(|err| format!("failed to create private WebView2 folder: {err}"))?;
            Ok(priv_dir.clone())
        } else {
            self.paths
                .ensure_dirs()
                .map_err(|err| format!("failed to ensure browser directories: {err}"))?;
            Ok(self.paths.webview_profile_dir())
        }
    }

    fn start_env_init_attempt(&mut self, gen: u64, start_idx: usize) -> Result<(), String> {
        let user_data_path = self.resolve_user_data_path()?;
        let user_data_dir = HSTRING::from(user_data_path.as_os_str());
        let candidates = build_env_option_candidates(self.env_init_mode);

        let mut idx = start_idx;
        while idx < candidates.len() {
            let candidate_args = candidates[idx];
            let weak_q = Rc::downgrade(&self.internal_queue);
            let wake_ui = Arc::clone(&self.wake_ui);
            let attempt_idx = idx;
            let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
                move |hr, env| {
                    let result = match (hr, env) {
                        (Ok(()), Some(environment)) => Ok(environment),
                        (Err(err), _) => Err((
                            Some(err.code().0),
                            format!("WebView2 env error: {err}"),
                        )),
                        (Ok(()), None) => Err((
                            None,
                            "WebView2 returned null environment".to_string(),
                        )),
                    };
                    if let Some(dropped) = push_internal(
                        &weak_q,
                        &wake_ui,
                        InternalMsg::EnvCreated {
                            gen,
                            attempt_idx,
                            result,
                        },
                    ) {
                        cleanup_dropped_msg(dropped);
                    }
                    Ok(())
                },
            ));

            let options_iface: Option<ICoreWebView2EnvironmentOptions> =
                candidate_args.map(|args| create_env_options(args, &self.env_target_version));

            self.env_initializing = true;
            let res = unsafe {
                CreateCoreWebView2EnvironmentWithOptions(
                    PCWSTR::null(),
                    &user_data_dir,
                    options_iface.as_ref(),
                    &handler,
                )
            };
            match res {
                Ok(()) => return Ok(()),
                Err(err) => {
                    self.env_initializing = false;
                    let code = err.code().0;
                    if let Some(next_idx) = next_env_init_attempt_idx(&candidates, idx, code) {
                        idx = next_idx;
                        continue;
                    }
                    return Err(format!(
                        "CreateCoreWebView2EnvironmentWithOptions failed: {err}"
                    ));
                }
            }
        }

        self.env_initializing = false;
        Err("CreateCoreWebView2EnvironmentWithOptions exhausted all candidates".to_string())
    }

    pub fn is_ready(&self) -> bool {
        self.environment.is_some()
    }

    pub fn browser_process_id(&self) -> Option<u32> {
        self.browser_pid
    }

    pub fn is_tab_mounted(&self, tab_id: TabId) -> bool {
        self.tabs.contains_key(&tab_id)
            || self.creating_tabs.contains_key(&tab_id)
            || self.pending_tabs.contains_key(&tab_id)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_or_wake_tab(
        &mut self,
        parent_hwnd: isize,
        tab_id: TabId,
        url: String,
        bounds: Rect,
        scroll_y: f64,
        zoom_factor: f64,
        muted: bool,
    ) {
        let safe_zoom = sanitize_zoom(zoom_factor);
        let safe_scroll = (scroll_y.is_finite() && scroll_y > 0.0).then_some(scroll_y);

        if let Some(tab) = self.tabs.get_mut(&tab_id) {
            tab.active_sleep_op.store(0, Ordering::Release);
            tab.sleep_op = None;
            tab.visible = true;
            if bounds.w > 0 && bounds.h > 0 {
                tab.bounds = bounds;
                if !self.window_minimized {
                    apply_bounds(&tab.controller, bounds);
                }
            }
            apply_zoom(&tab.controller, safe_zoom);
            apply_muted(&tab.webview, muted);
            let effective_visible = !self.window_minimized;
            set_controller_visibility_and_memory(
                &tab.controller,
                &tab.webview,
                effective_visible,
                false,
            );
            if effective_visible && !self.defer_corner_rgn {
                apply_tab_corner_rgn(tab, self.viewport_corner_radius);
            }
            let current_url = read_webview_source(&tab.webview);
            if is_internal_url(&url) {
                // Do not pass internal `anvil://*` routes to Chromium Navigate(); caller invokes navigate_to_html.
                return;
            }
            let will_navigate = should_navigate_on_wake(&current_url, &url);
            if will_navigate {
                tab.is_home_page.set(false);
                tab.pending_home_loads.set(0);
                *tab.home_bridge_nonce.borrow_mut() = None;
                tab.pending_scroll_restore.set(safe_scroll);
                navigate_webview(&tab.webview, &url);
            }
            return;
        }

        if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
            if !req.cancelled && req.parent_hwnd == parent_hwnd {
                if !is_internal_url(&url) && req.url != url {
                    req.pending_html = None;
                }
                req.url = url;
                if bounds.w > 0 && bounds.h > 0 {
                    req.bounds = bounds;
                }
                req.scroll_y = safe_scroll.unwrap_or(0.0);
                req.zoom_factor = safe_zoom;
                req.visible = true;
                req.low_memory = false;
                req.muted = muted;
                return;
            }
        }

        if let Some(req) = self.pending_tabs.get_mut(&tab_id) {
            if !req.cancelled && req.parent_hwnd == parent_hwnd {
                if !is_internal_url(&url) && req.url != url {
                    req.pending_html = None;
                }
                req.url = url;
                if bounds.w > 0 && bounds.h > 0 {
                    req.bounds = bounds;
                }
                req.scroll_y = safe_scroll.unwrap_or(0.0);
                req.zoom_factor = safe_zoom;
                req.visible = true;
                req.low_memory = false;
                req.muted = muted;
                return;
            }
        }

        let gen = self.alloc_gen();
        let req = PendingTabRequest {
            gen,
            parent_hwnd,
            url,
            pending_html: None,
            bounds,
            scroll_y: safe_scroll.unwrap_or(0.0),
            zoom_factor: safe_zoom,
            visible: true,
            low_memory: false,
            muted,
            cancelled: false,
        };

        if let Some(env) = self.environment.clone() {
            self.creating_tabs.insert(tab_id, req);
            self.begin_tab_controller_creation(&env, tab_id, gen, parent_hwnd);
        } else {
            self.pending_tabs.insert(tab_id, req);
        }
    }

    pub fn set_tab_bounds(&mut self, tab_id: TabId, bounds: Rect) {
        if bounds.w <= 0 || bounds.h <= 0 {
            return;
        }
        let r = self.viewport_corner_radius;
        let defer_rgn = self.defer_corner_rgn;
        if let Some(tab) = self.tabs.get_mut(&tab_id) {
            if self.window_minimized {
                tab.bounds = bounds;
                tab.last_rgn = TabCornerRgnState::Unknown;
                return;
            }
            let desired_rgn = desired_tab_corner_rgn_state(bounds.w, bounds.h, r);
            let rgn_up_to_date = defer_rgn || !tab.visible || tab.last_rgn == desired_rgn;
            if tab.bounds == bounds && rgn_up_to_date {
                return;
            }
            if tab.bounds != bounds {
                tab.bounds = bounds;
                apply_bounds(&tab.controller, bounds);
            }
            if tab.visible && !defer_rgn {
                apply_tab_corner_rgn(tab, r);
            }
        } else if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
            req.bounds = bounds;
        } else if let Some(req) = self.pending_tabs.get_mut(&tab_id) {
            req.bounds = bounds;
        }
    }

    pub fn set_tab_visible(&mut self, tab_id: TabId, visible: bool, low_memory: bool) {
        let r = self.viewport_corner_radius;
        let effective_visible = visible && !self.window_minimized;
        if let Some(tab) = self.tabs.get_mut(&tab_id) {
            tab.visible = visible;
            if visible {
                tab.active_sleep_op.store(0, Ordering::Release);
                tab.sleep_op = None;
            } else {
                tab.child_hwnd = None;
            }
            set_controller_visibility_and_memory(
                &tab.controller,
                &tab.webview,
                effective_visible,
                low_memory,
            );
            if effective_visible && !self.defer_corner_rgn {
                apply_tab_corner_rgn(tab, r);
            }
        } else if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
            req.visible = visible;
            req.low_memory = low_memory;
        } else if let Some(req) = self.pending_tabs.get_mut(&tab_id) {
            req.visible = visible;
            req.low_memory = low_memory;
        }
    }

    pub fn capture_preview_only(&mut self, tab_id: TabId, preview_out_path: PathBuf) {
        let Some(tab) = self.tabs.get(&tab_id) else {
            return;
        };
        start_preview_capture(
            &tab.webview,
            tab_id,
            preview_out_path,
            self.event_tx.clone(),
            Arc::clone(&self.wake_ui),
            self.preview_tx.clone(),
            self.preview_pool.clone(),
            None,
        );
    }

    pub fn capture_screenshot_png(&mut self, tab_id: TabId, dir: PathBuf, base_filename: String) {
        let fallback_path = dir
            .join(sanitize_download_filename(&base_filename))
            .to_string_lossy()
            .to_string();
        let Some(tab) = self.tabs.get(&tab_id) else {
            self.emit_event(WebViewEvent::ScreenshotCaptured {
                tab_id,
                path: fallback_path,
                ok: false,
                error: Some("Aktif sekme içeriği henüz hazır değil.".to_string()),
                preview_rgba: None,
            });
            return;
        };
        let Some(stream) = (unsafe { SHCreateMemStream(None) }) else {
            self.emit_event(WebViewEvent::ScreenshotCaptured {
                tab_id,
                path: fallback_path,
                ok: false,
                error: Some("Ekran görüntüsü belleği oluşturulamadı.".to_string()),
                preview_rgba: None,
            });
            return;
        };
        let stream_for_cb = stream.clone();
        let tx = self.event_tx.clone();
        let wake = Arc::clone(&self.wake_ui);
        let cb_path = fallback_path.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |hr| {
            let png_res = if hr.is_ok() {
                read_istream_bytes(&stream_for_cb)
            } else {
                Err(format!("CapturePreview başarısız oldu: {hr:?}"))
            };
            match png_res {
                Ok(png_bytes) if !png_bytes.is_empty() => {
                    let dir_w = dir.clone();
                    let filename_w = base_filename.clone();
                    let tx_w = tx.clone();
                    let wake_w = Arc::clone(&wake);
                    let fallback_w = cb_path.clone();
                    let spawn_res = std::thread::Builder::new()
                        .name("anvil-screenshot-save".to_string())
                        .spawn(move || {
                            match write_screenshot_unique(&dir_w, &filename_w, &png_bytes) {
                                Ok(saved_path) => {
                                    let preview_rgba = build_screenshot_preview_rgba(
                                        &png_bytes,
                                        SCREENSHOT_PREVIEW_MAX_W,
                                        SCREENSHOT_PREVIEW_MAX_H,
                                    );
                                    let _ = tx_w.send(WebViewEvent::ScreenshotCaptured {
                                        tab_id,
                                        path: saved_path.to_string_lossy().to_string(),
                                        ok: true,
                                        error: None,
                                        preview_rgba,
                                    });
                                }
                                Err(err) => {
                                    let _ = tx_w.send(WebViewEvent::ScreenshotCaptured {
                                        tab_id,
                                        path: fallback_w,
                                        ok: false,
                                        error: Some(err),
                                        preview_rgba: None,
                                    });
                                }
                            }
                            wake_w();
                        });
                    if let Err(err) = spawn_res {
                        let _ = tx.send(WebViewEvent::ScreenshotCaptured {
                            tab_id,
                            path: cb_path.clone(),
                            ok: false,
                            error: Some(format!("Kayıt iş parçacığı başlatılamadı: {err}")),
                            preview_rgba: None,
                        });
                        wake();
                    }
                }
                Ok(_) => {
                    let _ = tx.send(WebViewEvent::ScreenshotCaptured {
                        tab_id,
                        path: cb_path.clone(),
                        ok: false,
                        error: Some("Ekran görüntüsü boş döndü.".to_string()),
                        preview_rgba: None,
                    });
                    wake();
                }
                Err(err) => {
                    let _ = tx.send(WebViewEvent::ScreenshotCaptured {
                        tab_id,
                        path: cb_path.clone(),
                        ok: false,
                        error: Some(err),
                        preview_rgba: None,
                    });
                    wake();
                }
            }
            Ok(())
        }));

        if let Err(err) = unsafe {
            tab.webview.CapturePreview(
                COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                &stream,
                &handler,
            )
        } {
            self.emit_event(WebViewEvent::ScreenshotCaptured {
                tab_id,
                path: fallback_path,
                ok: false,
                error: Some(format!("Ekran görüntüsü başlatılamadı: {err}")),
                preview_rgba: None,
            });
        }
    }

    pub fn prepare_and_sleep_tab(
        &mut self,
        tab_id: TabId,
        preview_out_path: Option<PathBuf>,
        force: bool,
    ) {
        if self.pending_tabs.remove(&tab_id).is_some() {
            self.emit_event(WebViewEvent::TabSlept {
                tab_id,
                preview_path: None,
                scroll_y: None,
            });
            return;
        }

        if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
            req.cancelled = true;
            self.emit_event(WebViewEvent::TabSlept {
                tab_id,
                preview_path: None,
                scroll_y: None,
            });
            return;
        }

        let Some(tab) = self.tabs.get_mut(&tab_id) else {
            self.emit_event(WebViewEvent::TabSlept {
                tab_id,
                preview_path: None,
                scroll_y: None,
            });
            return;
        };

        if tab.sleep_op.is_some() {
            return;
        }

        let op_id = self.next_op_id;
        self.next_op_id = self.next_op_id.wrapping_add(1).max(1);
        tab.active_sleep_op.store(op_id, Ordering::Release);
        let sleep_guard = SleepOpGuard {
            op_id,
            active_op_id: Arc::clone(&tab.active_sleep_op),
        };
        tab.sleep_op = Some(SleepOp {
            op_id,
            started_at: Instant::now(),
            force,
            form_dirty: false,
            scroll_done: false,
            preview_done: false,
            scroll_y: None,
            preview_path: None,
        });

        let weak_q_scroll = Rc::downgrade(&self.internal_queue);
        let wake_scroll = Arc::clone(&self.wake_ui);
        let tx_scroll = self.event_tx.clone();
        let scroll_guard = sleep_guard.clone();
        let probe_handler = ExecuteScriptCompletedHandler::create(Box::new(
            move |hr, result_json| {
                if !scroll_guard.is_active() {
                    return Ok(());
                }
                let (scroll_y, form_dirty) = if hr.is_ok() {
                    parse_sleep_probe_json(&result_json)
                } else {
                    (None, false)
                };
                if let Some(y) = scroll_y {
                    let _ = tx_scroll.send(WebViewEvent::ScrollCaptured(tab_id, y));
                }
                if let Some(dropped) = push_internal(
                    &weak_q_scroll,
                    &wake_scroll,
                    InternalMsg::SleepProbeDone {
                        tab_id,
                        op_id,
                        scroll_y,
                        form_dirty,
                    },
                ) {
                    cleanup_dropped_msg(dropped);
                }
                Ok(())
            },
        ));

        let probe_js = HSTRING::from(build_sleep_probe_js());
        let scroll_err = unsafe { tab.webview.ExecuteScript(&probe_js, &probe_handler) }.is_err();
        if scroll_err {
            if let Some(op) = tab.sleep_op.as_mut() {
                op.scroll_done = true;
            }
        }

        let preview_started = match preview_out_path {
            Some(path) => start_preview_capture(
                &tab.webview,
                tab_id,
                path,
                self.event_tx.clone(),
                Arc::clone(&self.wake_ui),
                self.preview_tx.clone(),
                self.preview_pool.clone(),
                Some(sleep_guard),
            ),
            None => false,
        };
        if !preview_started {
            if let Some(op) = tab.sleep_op.as_mut() {
                op.preview_done = true;
            }
        }

        self.maybe_finish_sleep(tab_id);
    }

    pub fn close_tab(&mut self, tab_id: TabId) {
        self.pending_tabs.remove(&tab_id);
        if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
            req.cancelled = true;
        }
        self.drain_pending_permissions_for_tab(tab_id);
        self.cancel_downloads_for_tab(tab_id);
        if let Some(tab) = self.tabs.remove(&tab_id) {
            teardown_live_tab(tab);
        }
    }

    pub fn cancel_downloads_for_tab(&mut self, tab_id: TabId) {
        let to_cancel: Vec<ActiveDownloadEntry> = self
            .active_downloads
            .borrow_mut()
            .extract_if(|_, e| e.tab_id == tab_id)
            .map(|(_, e)| e)
            .collect();
        for entry in to_cancel {
            cancel_and_cleanup_download_entry(entry);
        }
    }

    pub fn close_all(&mut self) {
        self.pending_tabs.clear();
        for req in self.creating_tabs.values_mut() {
            req.cancelled = true;
        }
        self.drain_all_pending_permissions();
        let tabs: Vec<LiveTab> = self.tabs.drain().map(|(_, t)| t).collect();
        for tab in tabs {
            teardown_live_tab(tab);
        }
        let popups: Vec<PopupEntry> = self.popups.drain().map(|(_, p)| p).collect();
        for popup in popups {
            teardown_popup(popup);
        }
        let pending_popups: Vec<(u64, isize)> =
            self.pending_popups.borrow_mut().drain().collect();
        for (popup_id, raw_hwnd) in pending_popups {
            self.cancelled_popups.borrow_mut().insert(popup_id);
            destroy_window_if_valid(HWND(raw_hwnd as *mut _));
        }
        loop {
            let next = self.internal_queue.borrow_mut().pop_front();
            let Some(msg) = next else {
                break;
            };
            cleanup_dropped_msg(msg);
        }
        let downloads: Vec<ActiveDownloadEntry> =
            self.active_downloads.borrow_mut().drain().map(|(_, e)| e).collect();
        for entry in downloads {
            cancel_and_cleanup_download_entry(entry);
        }
        while self.preview_rx.try_recv().is_ok() {}
        if let Some(priv_dir) = self.private_user_data_dir.take() {
            remove_private_dir_with_retry(&priv_dir);
        }
    }

    pub fn navigate(&mut self, tab_id: TabId, url: &str) {
        if is_internal_url(url) {
            return;
        }
        if let Some(tab) = self.tabs.get_mut(&tab_id) {
            tab.active_sleep_op.store(0, Ordering::Release);
            tab.sleep_op = None;
            tab.is_home_page.set(false);
            tab.pending_home_loads.set(0);
            *tab.home_bridge_nonce.borrow_mut() = None;
            tab.pending_scroll_restore.set(None);
            navigate_webview(&tab.webview, url);
        } else if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
            if !req.cancelled {
                req.url = url.to_string();
                req.pending_html = None;
                req.scroll_y = 0.0;
            }
        } else if let Some(req) = self.pending_tabs.get_mut(&tab_id) {
            req.url = url.to_string();
            req.pending_html = None;
            req.scroll_y = 0.0;
        }
    }

    pub fn navigate_to_html(&mut self, tab_id: TabId, html: &str) {
        if let Some(tab) = self.tabs.get_mut(&tab_id) {
            tab.active_sleep_op.store(0, Ordering::Release);
            tab.sleep_op = None;
            let nonce = generate_home_bridge_nonce();
            tab.is_home_page.set(true);
            tab.pending_home_loads
                .set(tab.pending_home_loads.get().saturating_add(1));
            *tab.home_bridge_nonce.borrow_mut() = Some(nonce.clone());
            tab.cached_source_url.borrow_mut().clear();
            tab.pending_scroll_restore.set(None);
            navigate_webview_html(&tab.webview, html, &nonce);
        } else if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
            if !req.cancelled {
                if !is_internal_url(&req.url) {
                    req.url = HOME_PAGE_URL.to_string();
                }
                req.pending_html = Some(html.to_string());
                req.scroll_y = 0.0;
            }
        } else if let Some(req) = self.pending_tabs.get_mut(&tab_id) {
            if !is_internal_url(&req.url) {
                req.url = HOME_PAGE_URL.to_string();
            }
            req.pending_html = Some(html.to_string());
            req.scroll_y = 0.0;
        }
    }

    pub fn apply_autofill_settings(
        &mut self,
        password_autosave: bool,
        general_autofill: bool,
    ) {
        self.autofill_state.set((password_autosave, general_autofill));
        for tab in self.tabs.values() {
            apply_autofill_to_webview(&tab.webview, password_autosave, general_autofill);
        }
        for popup in self.popups.values() {
            apply_autofill_to_webview(&popup.webview, password_autosave, general_autofill);
        }
    }

    pub fn set_default_background_color(&mut self, r: u8, g: u8, b: u8) {
        let rgba = (r, g, b, 255);
        self.default_bg.set(rgba);
        for tab in self.tabs.values() {
            apply_default_background_color(&tab.controller, rgba);
        }
        for popup in self.popups.values() {
            apply_default_background_color(&popup.controller, rgba);
        }
    }

    pub fn set_site_permission(&mut self, origin: &str, permission: &str, allow: Option<bool>) {
        let Some(norm_origin) = normalize_permission_origin(origin) else {
            return;
        };
        let norm_perm = permission.trim().to_ascii_lowercase();
        if norm_perm.is_empty() {
            return;
        }
        let mut perms = self
            .site_permissions
            .write()
            .unwrap_or_else(|e| e.into_inner());
        let key = (norm_origin, norm_perm);
        match allow {
            Some(decision) => {
                perms.insert(key, decision);
            }
            None => {
                perms.remove(&key);
            }
        }
    }

    fn apply_profile_permission_state(
        &mut self,
        origin: &str,
        permission: &str,
        state: COREWEBVIEW2_PERMISSION_STATE,
    ) {
        let Some(norm_origin) = normalize_permission_origin(origin) else {
            return;
        };
        let Some(kind) = parse_permission_kind(permission) else {
            return;
        };
        let Some(tab) = self.tabs.values().next() else {
            return;
        };
        let Ok(wv13) = tab.webview.cast::<ICoreWebView2_13>() else {
            return;
        };
        let Ok(profile) = (unsafe { wv13.Profile() }) else {
            return;
        };
        let Ok(profile4) = profile.cast::<ICoreWebView2Profile4>() else {
            return;
        };
        let origin_w = HSTRING::from(norm_origin);
        unsafe {
            let _ = profile4.SetPermissionState(kind, &origin_w, state, None);
        }
    }

    pub fn set_profile_permission_state(
        &mut self,
        origin: &str,
        permission: &str,
        allowed: bool,
    ) {
        let state = if allowed {
            COREWEBVIEW2_PERMISSION_STATE_ALLOW
        } else {
            COREWEBVIEW2_PERMISSION_STATE_DENY
        };
        self.apply_profile_permission_state(origin, permission, state);
    }

    pub fn reset_profile_permission(&mut self, origin: &str, permission: &str) {
        self.apply_profile_permission_state(
            origin,
            permission,
            COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
        );
    }

    pub fn resolve_permission(&mut self, request_id: u64, decision: PermissionDecision) -> bool {
        let Some(entry) = self.pending_permissions.borrow_mut().remove(&request_id) else {
            return false;
        };
        let allow = decision.is_allow();
        if decision.should_remember() {
            self.set_site_permission(&entry.origin, &entry.permission, Some(allow));
            self.set_profile_permission_state(&entry.origin, &entry.permission, allow);
        }
        complete_pending_permission(entry, allow);
        true
    }

    pub(super) fn drain_pending_permissions_for_tab(&self, tab_id: TabId) {
        let entries: Vec<PendingPermissionEntry> = self
            .pending_permissions
            .borrow_mut()
            .extract_if(|_, e| e.tab_id == tab_id)
            .map(|(_, e)| e)
            .collect();
        for entry in entries {
            complete_pending_permission(entry, false);
        }
    }

    pub(super) fn drain_all_pending_permissions(&self) {
        let entries: Vec<PendingPermissionEntry> = self
            .pending_permissions
            .borrow_mut()
            .drain()
            .map(|(_, e)| e)
            .collect();
        for entry in entries {
            complete_pending_permission(entry, false);
        }
    }

    pub fn clear_browsing_data(
        &mut self,
        include_cookies: bool,
        include_cache: bool,
        include_history: bool,
    ) {
        let _ = self.clear_browsing_data_with_completion(
            include_cookies,
            include_cache,
            include_history,
            None,
        );
    }

    pub fn clear_browsing_data_in_time_range(
        &mut self,
        include_cookies: bool,
        include_cache: bool,
        include_history: bool,
        start_time_secs: f64,
        end_time_secs: f64,
    ) {
        let mask = browsing_data_kinds_mask(include_cookies, include_cache, include_history);
        if mask == 0 {
            return;
        }
        if let Some(tab) = self.tabs.values().next() {
            let _ = clear_profile_browsing_data_in_time_range(
                &tab.webview,
                mask,
                start_time_secs,
                end_time_secs,
                None,
            );
        } else {
            self.pending_clear_data
                .push((mask, Some((start_time_secs, end_time_secs))));
        }
    }

    pub fn clear_browsing_data_with_completion(
        &mut self,
        include_cookies: bool,
        include_cache: bool,
        include_history: bool,
        done: Option<Arc<AtomicBool>>,
    ) -> bool {
        let mask = browsing_data_kinds_mask(include_cookies, include_cache, include_history);
        if mask == 0 {
            if let Some(flag) = done {
                flag.store(true, Ordering::Release);
            }
            return false;
        }
        if let Some(tab) = self.tabs.values().next() {
            clear_profile_browsing_data(&tab.webview, mask, done)
        } else {
            self.pending_clear_data.push((mask, None));
            if let Some(flag) = done {
                flag.store(true, Ordering::Release);
            }
            false
        }
    }

    pub fn clear_cookies_for_host(&mut self, host: &str) -> bool {
        let Some(clean_host) = normalize_cookie_host(host) else {
            return false;
        };
        let Some(tab) = self.tabs.values().next() else {
            return false;
        };
        let Ok(wv2) = tab.webview.cast::<ICoreWebView2_2>() else {
            return false;
        };
        let Ok(cookie_mgr) = (unsafe { wv2.CookieManager() }) else {
            return false;
        };
        // Pass an empty URI so WebView2 returns ALL cookies in the current profile
        // (preserving normal vs InPrivate isolation AND catching subpath cookies like Path=/app).
        let uri = HSTRING::new();
        let mgr_cb = cookie_mgr.clone();
        let handler = GetCookiesCompletedHandler::create(Box::new(move |hr, list| {
            if hr.is_ok() {
                if let Some(cookies) = list {
                    let mut count = 0u32;
                    if unsafe { cookies.Count(&mut count) }.is_ok() {
                        for idx in 0..count {
                            if let Ok(cookie) = unsafe { cookies.GetValueAtIndex(idx) } {
                                let mut raw_domain = PWSTR::null();
                                if unsafe { cookie.Domain(&mut raw_domain) }.is_ok() {
                                    let domain = take_pwstr(raw_domain);
                                    if cookie_domain_matches_host(&domain, &clean_host) {
                                        unsafe {
                                            let _ = mgr_cb.DeleteCookie(&cookie);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Ok(())
        }));
        unsafe { cookie_mgr.GetCookies(&uri, &handler) }.is_ok()
    }

    pub fn set_preferred_color_scheme(&mut self, is_dark: bool) {
        self.preferred_color_scheme_dark = is_dark;
        for tab in self.tabs.values() {
            apply_preferred_color_scheme(&tab.webview, is_dark);
        }
    }

    pub fn set_force_dark_domains(&mut self, domains: BTreeSet<String>) {
        let normalized: BTreeSet<String> = domains
            .into_iter()
            .filter_map(|d| crate::config::Settings::normalize_domain_key(&d))
            .collect();
        *self
            .adblock_ctx
            .force_dark_domains
            .write()
            .unwrap_or_else(|e| e.into_inner()) = Arc::new(normalized);
    }

    pub fn apply_force_dark_to_tab(&self, tab_id: TabId, enable: bool) {
        if let Some(tab) = self.tabs.get(&tab_id) {
            if enable && tab.is_home_page.get() {
                return;
            }
            let js = HSTRING::from(build_force_dark_css_js(enable));
            unsafe {
                let _ = tab.webview.ExecuteScript(&js, None);
            }
        }
    }

    pub fn pause_download(&mut self, download_id: u64) -> bool {
        let op = self
            .active_downloads
            .borrow()
            .get(&download_id)
            .map(|e| e.op.clone());
        op.is_some_and(|d| unsafe { d.Pause() }.is_ok())
    }

    pub fn resume_download(&mut self, download_id: u64) -> bool {
        let op = self
            .active_downloads
            .borrow()
            .get(&download_id)
            .map(|e| e.op.clone());
        op.is_some_and(|d| unsafe { d.Resume() }.is_ok())
    }

    pub fn cancel_download(&mut self, download_id: u64) -> bool {
        let op = self
            .active_downloads
            .borrow()
            .get(&download_id)
            .map(|e| e.op.clone());
        op.is_some_and(|d| unsafe { d.Cancel() }.is_ok())
    }

    pub fn sync_adblock_scripts(&mut self) {
        let enabled = self.adblock_ctx.adblock_enabled.load(Ordering::Relaxed);
        for tab in self.tabs.values() {
            refresh_doc_created_adblock_script(
                &tab.webview,
                &self.adblock_ctx,
                &tab.doc_created_script_id,
                &tab.doc_created_script_gen,
            );
            if !enabled && !tab.is_home_page.get() {
                let rm = HSTRING::from(build_remove_all_cosmetic_js());
                unsafe {
                    let _ = tab.webview.ExecuteScript(&rm, None);
                }
            }
        }
    }

    pub fn set_search_engine_label(&mut self, label: String) {
        let trimmed = label.trim();
        *self.search_engine_label.borrow_mut() = if trimmed.is_empty() {
            "Google".to_string()
        } else {
            trimmed.to_string()
        };
    }

    pub fn pw_capture_nonce(&self) -> &str {
        self.pw_capture_nonce.as_str()
    }

    pub fn set_password_capture_script(&mut self, script: Option<String>) {
        // Strictly never install password capture scripts in private browsing mode.
        let effective = if self.is_private {
            None
        } else {
            script.filter(|s| !s.trim().is_empty())
        };
        self.pw_capture_script = effective;
        for tab in self.tabs.values() {
            refresh_doc_created_pw_capture_script(
                &tab.webview,
                self.is_private,
                self.pw_capture_script.as_deref(),
                &tab.pw_capture_script_id,
                &tab.pw_capture_script_gen,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn enter_reader_mode(
        &self,
        tab_id: TabId,
        bg: &str,
        surface: &str,
        fg: &str,
        muted: &str,
        accent: &str,
        border: &str,
    ) -> bool {
        let Some(tab) = self.tabs.get(&tab_id) else {
            return false;
        };
        if tab.is_home_page.get() {
            return false;
        }
        let js = HSTRING::from(build_reader_mode_js(
            bg,
            surface,
            fg,
            muted,
            accent,
            border,
            self.pw_capture_nonce.as_str(),
        ));
        unsafe { tab.webview.ExecuteScript(&js, None) }.is_ok()
    }

    pub fn exit_reader_mode(&self, tab_id: TabId) {
        if let Some(tab) = self.tabs.get(&tab_id) {
            let js = HSTRING::from(build_exit_reader_mode_js());
            unsafe {
                let _ = tab.webview.ExecuteScript(&js, None);
            }
        }
    }

    pub fn toggle_media_playback(&self, tab_id: TabId) {
        if let Some(tab) = self.tabs.get(&tab_id) {
            if tab.is_home_page.get() {
                return;
            }
            let js = HSTRING::from(build_toggle_media_playback_js());
            unsafe {
                let _ = tab.webview.ExecuteScript(&js, None);
            }
        }
    }

    pub fn request_picture_in_picture(&self, tab_id: TabId) {
        if let Some(tab) = self.tabs.get(&tab_id) {
            if tab.is_home_page.get() {
                return;
            }
            let js = HSTRING::from(build_request_pip_js());
            unsafe {
                let _ = tab.webview.ExecuteScript(&js, None);
            }
        }
    }

    pub fn set_download_dir(&mut self, dir: Option<PathBuf>) {
        *self
            .download_dir
            .write()
            .unwrap_or_else(|e| e.into_inner()) = dir;
    }

    pub fn execute_script(&mut self, tab_id: TabId, script: &str) {
        if let Some(tab) = self.tabs.get(&tab_id) {
            let wide = HSTRING::from(script);
            unsafe {
                let _ = tab.webview.ExecuteScript(&wide, None);
            }
        }
    }

    #[cfg(test)]
    pub(super) fn pending_tab_target(
        &self,
        tab_id: TabId,
    ) -> Option<(&str, Option<&str>)> {
        self.pending_tabs
            .get(&tab_id)
            .or_else(|| self.creating_tabs.get(&tab_id))
            .map(|req| (req.url.as_str(), req.pending_html.as_deref()))
    }

    #[cfg(test)]
    pub(super) fn autofill_settings(&self) -> (bool, bool) {
        self.autofill_state.get()
    }

    #[cfg(test)]
    pub(super) fn default_background_color(&self) -> (u8, u8, u8, u8) {
        self.default_bg.get()
    }

    #[cfg(test)]
    pub(super) fn get_site_permission(&self, origin: &str, permission: &str) -> Option<bool> {
        let norm_origin = normalize_permission_origin(origin)?;
        let norm_perm = permission.trim().to_ascii_lowercase();
        self.site_permissions
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&(norm_origin, norm_perm))
            .copied()
    }

    #[cfg(test)]
    pub(super) fn current_download_dir(&self) -> Option<PathBuf> {
        self.download_dir
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    #[cfg(test)]
    pub(super) fn resolved_user_data_dir(&self) -> PathBuf {
        self.private_user_data_dir
            .clone()
            .unwrap_or_else(|| self.paths.webview_profile_dir())
    }

    pub fn go_back(&mut self, tab_id: TabId) -> bool {
        let Some(tab) = self.tabs.get(&tab_id) else {
            return false;
        };
        let mut can_go_back = BOOL::default();
        if unsafe { tab.webview.CanGoBack(&mut can_go_back) }.is_err() || !can_go_back.as_bool() {
            return false;
        }
        unsafe { tab.webview.GoBack() }.is_ok()
    }

    pub fn go_forward(&mut self, tab_id: TabId) -> bool {
        let Some(tab) = self.tabs.get(&tab_id) else {
            return false;
        };
        let mut can_go_fwd = BOOL::default();
        if unsafe { tab.webview.CanGoForward(&mut can_go_fwd) }.is_err()
            || !can_go_fwd.as_bool()
        {
            return false;
        }
        unsafe { tab.webview.GoForward() }.is_ok()
    }

    pub fn reload(&mut self, tab_id: TabId) {
        if let Some(tab) = self.tabs.get(&tab_id) {
            unsafe {
                let _ = tab.webview.Reload();
            }
        }
    }

    pub fn stop(&mut self, tab_id: TabId) {
        if let Some(tab) = self.tabs.get(&tab_id) {
            unsafe {
                let _ = tab.webview.Stop();
            }
        }
    }

    pub fn reload_bypass_cache(&mut self, tab_id: TabId) {
        if let Some(tab) = self.tabs.get(&tab_id) {
            let cdp_res = unsafe {
                tab.webview.CallDevToolsProtocolMethod(
                    w!("Page.reload"),
                    w!("{\"ignoreCache\":true}"),
                    None,
                )
            };
            if cdp_res.is_err() {
                unsafe {
                    let _ = tab
                        .webview
                        .ExecuteScript(w!("location.reload(true)"), None);
                }
            }
        }
    }

    pub fn set_tab_muted(&mut self, tab_id: TabId, muted: bool) {
        if let Some(tab) = self.tabs.get(&tab_id) {
            apply_muted(&tab.webview, muted);
        } else if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
            req.muted = muted;
        } else if let Some(req) = self.pending_tabs.get_mut(&tab_id) {
            req.muted = muted;
        }
    }

    pub fn print_tab(&mut self, tab_id: TabId) {
        if let Some(tab) = self.tabs.get(&tab_id) {
            let printed = tab
                .webview
                .cast::<ICoreWebView2_16>()
                .is_ok_and(|wv16| {
                    unsafe { wv16.ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER) }.is_ok()
                });
            if !printed {
                unsafe {
                    let _ = tab.webview.ExecuteScript(w!("window.print()"), None);
                }
            }
        }
    }

    pub fn save_page_as(&mut self, tab_id: TabId) {
        if let Some(tab) = self.tabs.get(&tab_id) {
            let saved = tab
                .webview
                .cast::<ICoreWebView2_25>()
                .is_ok_and(|wv25| unsafe { wv25.ShowSaveAsUI(None) }.is_ok());
            if !saved {
                let fallback_js = w!(
                    "(function(){if(!document||!document.documentElement)return;var name=(document.title||'page').replace(/[<>:\"/\\\\|?*\\x00-\\x1f]/g,'_').trim()||'page';var blob=new Blob([document.documentElement.outerHTML],{type:'text/html;charset=utf-8'});var a=document.createElement('a');a.href=URL.createObjectURL(blob);a.download=name+'.html';document.body?document.body.appendChild(a):document.documentElement.appendChild(a);a.click();setTimeout(function(){URL.revokeObjectURL(a.href);a.remove();},1000);})();"
                );
                unsafe {
                    let _ = tab.webview.ExecuteScript(fallback_js, None);
                }
            }
        }
    }

    pub fn set_zoom(&mut self, tab_id: TabId, factor: f64) {
        if !factor.is_finite() {
            return;
        }
        let safe = sanitize_zoom(factor);
        if let Some(tab) = self.tabs.get(&tab_id) {
            apply_zoom(&tab.controller, safe);
        } else if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
            req.zoom_factor = safe;
        } else if let Some(req) = self.pending_tabs.get_mut(&tab_id) {
            req.zoom_factor = safe;
        }
    }

    pub fn open_devtools(&mut self, tab_id: TabId) {
        if let Some(tab) = self.tabs.get(&tab_id) {
            unsafe {
                let _ = tab.webview.OpenDevToolsWindow();
            }
        }
    }

    pub fn focus_tab(&mut self, tab_id: TabId) {
        if self.window_minimized {
            return;
        }
        if let Some(tab) = self.tabs.get(&tab_id) {
            if !tab.visible {
                return;
            }
            unsafe {
                let _ = tab
                    .controller
                    .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            }
        }
    }

    pub fn exit_fullscreen(&mut self, tab_id: TabId) {
        if let Some(tab) = self.tabs.get(&tab_id) {
            unsafe {
                let _ = tab.webview.ExecuteScript(
                    w!("if(document.fullscreenElement&&document.exitFullscreen){document.exitFullscreen().catch(()=>{});}"),
                    None,
                );
            }
        }
    }

    pub fn find_in_page(&mut self, tab_id: TabId, query: &str, forward: bool) {
        let Some(tab) = self.tabs.get(&tab_id) else {
            return;
        };
        let js = build_find_js(query, forward);
        let script = HSTRING::from(js);
        unsafe {
            let _ = tab.webview.ExecuteScript(&script, None);
        }
    }

    pub fn find_in_page_counted(
        &mut self,
        tab_id: TabId,
        query: &str,
        backwards: bool,
        case_sensitive: bool,
        is_incremental: bool,
    ) {
        if query.is_empty() {
            self.find_in_page(tab_id, "", true);
            self.emit_event(WebViewEvent::FindMatchCount {
                tab_id,
                current: 0,
                total: 0,
            });
            return;
        }
        let Some(tab) = self.tabs.get(&tab_id) else {
            return;
        };
        let js = build_find_count_js(query, backwards, case_sensitive, is_incremental);
        let script = HSTRING::from(js);
        let tx = self.event_tx.clone();
        let wake = Arc::clone(&self.wake_ui);
        let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, result_json| {
            let (current, total) = if hr.is_ok() {
                parse_find_match_count_json(&result_json).unwrap_or((0, 0))
            } else {
                (0, 0)
            };
            let _ = tx.send(WebViewEvent::FindMatchCount {
                tab_id,
                current,
                total,
            });
            wake();
            Ok(())
        }));
        unsafe {
            let _ = tab.webview.ExecuteScript(&script, &handler);
        }
    }

    pub fn poll_internal(&mut self) {
        loop {
            let next = self.internal_queue.borrow_mut().pop_front();
            let Some(msg) = next else {
                break;
            };
            match msg {
                InternalMsg::EnvCreated {
                    gen,
                    attempt_idx,
                    result,
                } => {
                    if gen != self.env_init_gen {
                        continue;
                    }
                    match result {
                        Ok(env) => self.handle_env_created(env),
                        Err((hr_code, err)) => {
                            let candidates = build_env_option_candidates(self.env_init_mode);
                            let next_idx = hr_code.and_then(|code| {
                                next_env_init_attempt_idx(&candidates, attempt_idx, code)
                            });
                            self.env_initializing = false;
                            if let Some(next_idx) = next_idx {
                                if let Err(retry_err) =
                                    self.start_env_init_attempt(gen, next_idx)
                                {
                                    self.emit_event(WebViewEvent::EnvironmentFailed(retry_err));
                                }
                            } else {
                                self.emit_event(WebViewEvent::EnvironmentFailed(err));
                            }
                        }
                    }
                }
                InternalMsg::TabCreated {
                    tab_id,
                    gen,
                    result,
                } => self.handle_tab_created(tab_id, gen, result),
                InternalMsg::SleepProbeDone {
                    tab_id,
                    op_id,
                    scroll_y,
                    form_dirty,
                } => {
                    let mut abort_dirty = false;
                    let matched = if let Some(tab) = self.tabs.get_mut(&tab_id) {
                        if let Some(op) = tab.sleep_op.as_mut() {
                            if op.op_id == op_id {
                                op.scroll_y = scroll_y;
                                op.form_dirty = form_dirty;
                                op.scroll_done = true;
                                if should_abort_sleep_for_dirty_form(op.force, form_dirty) {
                                    tab.active_sleep_op.store(0, Ordering::Release);
                                    tab.sleep_op = None;
                                    abort_dirty = true;
                                }
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if abort_dirty {
                        self.emit_event(WebViewEvent::TabSleepAbortedFormDirty(tab_id));
                    } else if matched {
                        self.maybe_finish_sleep(tab_id);
                    }
                }
                InternalMsg::BrowserProcessExited => {
                    self.handle_browser_process_exited();
                }
                InternalMsg::PopupReady {
                    popup_id,
                    hwnd,
                    controller,
                    webview,
                    close_token,
                    web_resource_token,
                    source_token,
                    title_token,
                    nav_starting_token,
                    cert_error_token,
                    process_failed_token,
                    permission_token,
                    download_token,
                    new_window_token,
                } => {
                    self.pending_popups.borrow_mut().remove(&popup_id);
                    let entry = PopupEntry {
                        hwnd,
                        controller,
                        webview,
                        close_token,
                        web_resource_token,
                        source_token,
                        title_token,
                        nav_starting_token,
                        cert_error_token,
                        process_failed_token,
                        permission_token,
                        download_token,
                        new_window_token,
                    };
                    if self.cancelled_popups.borrow_mut().remove(&popup_id) {
                        teardown_popup(entry);
                    } else {
                        self.popups.insert(popup_id, entry);
                    }
                }
                InternalMsg::ResizePopup(popup_id) => {
                    if let Some(popup) = self.popups.get(&popup_id) {
                        resize_popup_controller(popup.hwnd, &popup.controller);
                    }
                }
                InternalMsg::ClosePopup(popup_id) => {
                    if let Some(popup) = self.popups.remove(&popup_id) {
                        teardown_popup(popup);
                    } else {
                        let pending_hwnd = self.pending_popups.borrow_mut().remove(&popup_id);
                        if let Some(raw_hwnd) = pending_hwnd {
                            self.cancelled_popups.borrow_mut().insert(popup_id);
                            destroy_window_if_valid(HWND(raw_hwnd as *mut _));
                        }
                    }
                }
            }
        }

        while let Ok(res) = self.preview_rx.try_recv() {
            if !res.is_sleep {
                continue;
            }
            let matched = if let Some(op) = self
                .tabs
                .get_mut(&res.tab_id)
                .and_then(|t| t.sleep_op.as_mut())
            {
                if op.op_id == res.op_id {
                    op.preview_path = res.preview_path;
                    op.preview_done = true;
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if matched {
                self.maybe_finish_sleep(res.tab_id);
            }
        }

        let timed_out: Vec<TabId> = self
            .tabs
            .iter()
            .filter_map(|(&tid, tab)| {
                tab.sleep_op
                    .as_ref()
                    .is_some_and(|op| op.started_at.elapsed() >= SLEEP_OP_TIMEOUT)
                    .then_some(tid)
            })
            .collect();
        for tid in timed_out {
            if let Some(op) = self.tabs.get_mut(&tid).and_then(|t| t.sleep_op.as_mut()) {
                op.scroll_done = true;
                op.preview_done = true;
            }
            self.maybe_finish_sleep(tid);
        }

        let expired_perms: Vec<(u64, PendingPermissionEntry)> = self
            .pending_permissions
            .borrow_mut()
            .extract_if(|_, e| e.created_at.elapsed() >= PERMISSION_PROMPT_TIMEOUT)
            .collect();
        for (req_id, entry) in expired_perms {
            complete_pending_permission(entry, false);
            self.emit_event(WebViewEvent::PermissionExpired(req_id));
        }
    }

    pub(super) fn reset_state_on_browser_process_exit(&mut self) {
        self.pending_tabs.clear();
        self.creating_tabs.clear();
        self.drain_all_pending_permissions();
        let tabs: Vec<LiveTab> = self.tabs.drain().map(|(_, t)| t).collect();
        for tab in tabs {
            teardown_live_tab(tab);
        }
        let popups: Vec<PopupEntry> = self.popups.drain().map(|(_, p)| p).collect();
        for popup in popups {
            teardown_popup(popup);
        }
        let pending_popups: Vec<(u64, isize)> =
            self.pending_popups.borrow_mut().drain().collect();
        for (popup_id, raw_hwnd) in pending_popups {
            self.cancelled_popups.borrow_mut().insert(popup_id);
            destroy_window_if_valid(HWND(raw_hwnd as *mut _));
        }
        loop {
            let next = self.internal_queue.borrow_mut().pop_front();
            let Some(msg) = next else {
                break;
            };
            cleanup_dropped_msg(msg);
        }
        while self.preview_rx.try_recv().is_ok() {}
        let downloads: Vec<ActiveDownloadEntry> = self
            .active_downloads
            .borrow_mut()
            .drain()
            .map(|(_, e)| e)
            .collect();
        for entry in downloads {
            cancel_and_cleanup_download_entry(entry);
        }
        self.environment = None;
        self.env_initializing = false;
        self.env_init_gen = self.env_init_gen.wrapping_add(1).max(1);
        self.browser_pid = None;
        self.emit_event(WebViewEvent::BrowserProcessExited);
    }

    pub(super) fn handle_browser_process_exited(&mut self) {
        self.reset_state_on_browser_process_exit();
        let _ = self.init_environment();
    }

    pub(super) fn handle_env_created(&mut self, env: ICoreWebView2Environment) {
        self.env_initializing = false;
        self.environment = Some(env.clone());
        self.emit_event(WebViewEvent::EnvironmentReady {
            browser_pid: self.browser_pid,
        });

        let queued: Vec<(TabId, PendingTabRequest)> = self.pending_tabs.drain().collect();
        for (tab_id, req) in queued {
            let gen = req.gen;
            let parent_hwnd = req.parent_hwnd;
            self.creating_tabs.insert(tab_id, req);
            self.begin_tab_controller_creation(&env, tab_id, gen, parent_hwnd);
        }
    }

    pub(super) fn begin_tab_controller_creation(
        &mut self,
        env: &ICoreWebView2Environment,
        tab_id: TabId,
        gen: u64,
        parent_hwnd: isize,
    ) {
        if parent_hwnd == 0 {
            self.creating_tabs.remove(&tab_id);
            self.emit_event(WebViewEvent::TabFailed(
                tab_id,
                "invalid parent HWND (0)".to_string(),
            ));
            return;
        }
        let hwnd = HWND(parent_hwnd as *mut _);
        let weak_q = Rc::downgrade(&self.internal_queue);
        let wake_ui = Arc::clone(&self.wake_ui);
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |hr, controller| {
                let result = match (hr, controller) {
                    (Ok(()), Some(ctrl)) => Ok(ctrl),
                    (Err(err), _) => Err(format!("controller error: {err}")),
                    (Ok(()), None) => Err("WebView2 returned null controller".to_string()),
                };
                if let Some(dropped) = push_internal(
                    &weak_q,
                    &wake_ui,
                    InternalMsg::TabCreated {
                        tab_id,
                        gen,
                        result,
                    },
                ) {
                    cleanup_dropped_msg(dropped);
                }
                Ok(())
            },
        ));

        if let Err(err) = create_controller_with_profile(env, self.is_private, hwnd, &handler) {
            self.creating_tabs.remove(&tab_id);
            self.emit_event(WebViewEvent::TabFailed(tab_id, err));
        }
    }

    pub(super) fn handle_tab_created(
        &mut self,
        tab_id: TabId,
        gen: u64,
        result: Result<ICoreWebView2Controller, String>,
    ) {
        let Some(req) = self.creating_tabs.get(&tab_id) else {
            if let Ok(controller) = result {
                unsafe {
                    let _ = controller.Close();
                }
            }
            return;
        };
        if req.gen != gen {
            if let Ok(controller) = result {
                unsafe {
                    let _ = controller.Close();
                }
            }
            return;
        }
        let req = self.creating_tabs.remove(&tab_id).expect("checked above");
        let controller = match result {
            Ok(ctrl) => ctrl,
            Err(err) => {
                if !req.cancelled {
                    self.emit_event(WebViewEvent::TabFailed(tab_id, err));
                }
                return;
            }
        };
        if req.cancelled {
            unsafe {
                let _ = controller.Close();
            }
            return;
        }
        let Some(env) = self.environment.clone() else {
            unsafe {
                let _ = controller.Close();
            }
            self.emit_event(WebViewEvent::TabFailed(
                tab_id,
                "WebView2 environment unavailable".to_string(),
            ));
            return;
        };
        let webview = match unsafe { controller.CoreWebView2() } {
            Ok(wv) => wv,
            Err(err) => {
                unsafe {
                    let _ = controller.Close();
                }
                self.emit_event(WebViewEvent::TabFailed(
                    tab_id,
                    format!("CoreWebView2 query failed: {err}"),
                ));
                return;
            }
        };

        if self.browser_pid.is_none() {
            let mut pid = 0u32;
            if unsafe { webview.BrowserProcessId(&mut pid) }.is_ok() && pid != 0 {
                self.browser_pid = Some(pid);
            }
        }

        let pending_scroll_restore =
            (req.scroll_y.is_finite() && req.scroll_y > 0.0).then_some(req.scroll_y);
        let scroll_cell = Rc::new(Cell::new(pending_scroll_restore));
        let is_home_cell = Rc::new(Cell::new(false));
        let pending_home_cell = Rc::new(Cell::new(0u32));
        let home_nonce_cell = Rc::new(RefCell::new(None::<String>));
        let cached_source_url = Rc::new(RefCell::new(String::new()));
        let doc_created_script_id = Rc::new(RefCell::new(None));
        let doc_created_script_gen = Rc::new(Cell::new(0u64));
        let pw_capture_script_id = Rc::new(RefCell::new(None));
        let pw_capture_script_gen = Rc::new(Cell::new(0u64));

        apply_default_background_color(&controller, self.default_bg.get());
        let (pw_auto, gen_auto) = self.autofill_state.get();
        apply_autofill_to_webview(&webview, pw_auto, gen_auto);
        apply_preferred_color_scheme(&webview, self.preferred_color_scheme_dark);
        apply_muted(&webview, req.muted);
        for (mask, range) in self.pending_clear_data.drain(..) {
            match range {
                Some((start, end)) => {
                    let _ =
                        clear_profile_browsing_data_in_time_range(&webview, mask, start, end, None);
                }
                None => {
                    let _ = clear_profile_browsing_data(&webview, mask, None);
                }
            }
        }
        refresh_doc_created_adblock_script(
            &webview,
            &self.adblock_ctx,
            &doc_created_script_id,
            &doc_created_script_gen,
        );
        refresh_doc_created_pw_capture_script(
            &webview,
            self.is_private,
            self.pw_capture_script.as_deref(),
            &pw_capture_script_id,
            &pw_capture_script_gen,
        );
        {
            let tracker_js = HSTRING::from(build_dirty_edit_tracker_doc_created_js());
            unsafe {
                let _ = webview.AddScriptToExecuteOnDocumentCreated(&tracker_js, None);
            }
        }

        let tokens = wire_tab_handlers(
            tab_id,
            req.parent_hwnd,
            &env,
            self.is_private,
            &controller,
            &webview,
            &self.adblock_ctx,
            &self.download_dir,
            &self.active_downloads,
            &self.site_permissions,
            &self.pending_permissions,
            &self.default_bg,
            &self.autofill_state,
            &self.event_tx,
            &self.wake_ui,
            &self.internal_queue,
            &self.pending_popups,
            &self.cancelled_popups,
            &self.next_popup_id,
            &self.next_download_id,
            &self.next_permission_id,
            Rc::clone(&scroll_cell),
            Rc::clone(&is_home_cell),
            Rc::clone(&pending_home_cell),
            Rc::clone(&home_nonce_cell),
            Rc::clone(&cached_source_url),
            &self.search_engine_label,
            &self.pw_capture_nonce,
        );

        if req.bounds.w > 0 && req.bounds.h > 0 && !self.window_minimized {
            apply_bounds(&controller, req.bounds);
        }
        apply_zoom(&controller, sanitize_zoom(req.zoom_factor));
        let effective_visible = req.visible && !self.window_minimized;
        set_controller_visibility_and_memory(
            &controller,
            &webview,
            effective_visible,
            req.low_memory,
        );

        if let Some(old) = self.tabs.insert(
            tab_id,
            LiveTab {
                parent_hwnd: req.parent_hwnd,
                bounds: req.bounds,
                child_hwnd: None,
                last_rgn: TabCornerRgnState::Unknown,
                controller,
                webview,
                tokens,
                doc_created_script_id,
                doc_created_script_gen,
                pw_capture_script_id,
                pw_capture_script_gen,
                is_home_page: is_home_cell,
                pending_home_loads: pending_home_cell,
                home_bridge_nonce: home_nonce_cell,
                cached_source_url,
                pending_scroll_restore: scroll_cell,
                visible: req.visible,
                active_sleep_op: Arc::new(AtomicU64::new(0)),
                sleep_op: None,
            },
        ) {
            teardown_live_tab(old);
        }
        if effective_visible && !self.defer_corner_rgn {
            let r = self.viewport_corner_radius;
            if let Some(tab) = self.tabs.get_mut(&tab_id) {
                apply_tab_corner_rgn(tab, r);
            }
        }

        if let Some(html) = req.pending_html {
            if let Some(tab) = self.tabs.get(&tab_id) {
                let nonce = generate_home_bridge_nonce();
                tab.is_home_page.set(true);
                tab.pending_home_loads
                    .set(tab.pending_home_loads.get().saturating_add(1));
                *tab.home_bridge_nonce.borrow_mut() = Some(nonce.clone());
                tab.pending_scroll_restore.set(None);
                navigate_webview_html(&tab.webview, &html, &nonce);
            }
        } else if !req.url.is_empty() && !is_internal_url(&req.url) {
            if let Some(tab) = self.tabs.get(&tab_id) {
                navigate_webview(&tab.webview, &req.url);
            }
        }
        self.emit_event(WebViewEvent::TabReady(tab_id));
    }

    pub(super) fn maybe_finish_sleep(&mut self, tab_id: TabId) {
        let mut abort_dirty = false;
        if let Some(tab) = self.tabs.get_mut(&tab_id) {
            if tab.visible {
                tab.active_sleep_op.store(0, Ordering::Release);
                tab.sleep_op = None;
                return;
            }
            if tab
                .sleep_op
                .as_ref()
                .is_some_and(|op| should_abort_sleep_for_dirty_form(op.force, op.form_dirty))
            {
                tab.active_sleep_op.store(0, Ordering::Release);
                tab.sleep_op = None;
                abort_dirty = true;
            }
        }
        if abort_dirty {
            self.emit_event(WebViewEvent::TabSleepAbortedFormDirty(tab_id));
            return;
        }
        let ready = self
            .tabs
            .get(&tab_id)
            .and_then(|t| t.sleep_op.as_ref())
            .is_some_and(|op| op.scroll_done && op.preview_done);
        if !ready {
            return;
        }
        let Some(mut tab) = self.tabs.remove(&tab_id) else {
            return;
        };
        let op = tab.sleep_op.take().expect("sleep_op verified");
        self.drain_pending_permissions_for_tab(tab_id);
        teardown_live_tab(tab);
        self.emit_event(WebViewEvent::TabSlept {
            tab_id,
            preview_path: op.preview_path,
            scroll_y: op.scroll_y,
        });
    }

    pub(super) fn alloc_gen(&mut self) -> u64 {
        let g = self.next_gen;
        self.next_gen = self.next_gen.wrapping_add(1).max(1);
        g
    }

    pub(super) fn emit_event(&self, event: WebViewEvent) {
        let _ = self.event_tx.send(event);
        (self.wake_ui)();
    }
}

impl Drop for WebViewManager {
    fn drop(&mut self) {
        self.close_all();
    }
}

pub(super) fn push_internal(
    weak_q: &WeakQueue,
    wake_ui: &Arc<dyn Fn() + Send + Sync>,
    msg: InternalMsg,
) -> Option<InternalMsg> {
    if let Some(q) = weak_q.upgrade() {
        q.borrow_mut().push_back(msg);
        wake_ui();
        None
    } else {
        Some(msg)
    }
}

pub(super) fn cleanup_dropped_msg(msg: InternalMsg) {
    match msg {
        InternalMsg::TabCreated {
            result: Ok(controller),
            ..
        } => unsafe {
            let _ = controller.Close();
        },
        InternalMsg::PopupReady {
            hwnd,
            controller,
            webview,
            close_token,
            web_resource_token,
            source_token,
            title_token,
            nav_starting_token,
            cert_error_token,
            process_failed_token,
            permission_token,
            download_token,
            new_window_token,
            ..
        } => teardown_popup(PopupEntry {
            hwnd,
            controller,
            webview,
            close_token,
            web_resource_token,
            source_token,
            title_token,
            nav_starting_token,
            cert_error_token,
            process_failed_token,
            permission_token,
            download_token,
            new_window_token,
        }),
        _ => {}
    }
}

pub(super) fn cancel_and_cleanup_download_entry(entry: ActiveDownloadEntry) {
    unsafe {
        if entry.bytes_token != 0 {
            let _ = entry.op.remove_BytesReceivedChanged(entry.bytes_token);
        }
        if entry.state_token != 0 {
            let _ = entry.op.remove_StateChanged(entry.state_token);
        }
        let _ = entry.op.Cancel();
    }
}

pub(super) fn apply_muted(webview: &ICoreWebView2, muted: bool) {
    if let Ok(wv8) = webview.cast::<ICoreWebView2_8>() {
        unsafe {
            let _ = wv8.SetIsMuted(muted);
        }
    }
}

pub(super) fn destroy_window_if_valid(hwnd: HWND) {
    if unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

pub(super) fn sanitize_zoom(factor: f64) -> f64 {
    if factor.is_finite() {
        factor.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    }
}

pub(super) fn create_controller_with_profile(
    env: &ICoreWebView2Environment,
    is_private: bool,
    hwnd: HWND,
    handler: &ICoreWebView2CreateCoreWebView2ControllerCompletedHandler,
) -> Result<(), String> {
    if is_private {
        let env10: ICoreWebView2Environment10 = env.cast().map_err(|err| {
            format!("Private mode requires ICoreWebView2Environment10: {err}")
        })?;
        let options = unsafe { env10.CreateCoreWebView2ControllerOptions() }
            .map_err(|err| format!("CreateCoreWebView2ControllerOptions failed: {err}"))?;
        unsafe { options.SetIsInPrivateModeEnabled(true) }
            .map_err(|err| format!("SetIsInPrivateModeEnabled failed: {err}"))?;
        unsafe { env10.CreateCoreWebView2ControllerWithOptions(hwnd, &options, handler) }
            .map_err(|err| format!("CreateCoreWebView2ControllerWithOptions failed: {err}"))
    } else {
        unsafe { env.CreateCoreWebView2Controller(hwnd, handler) }
            .map_err(|err| format!("CreateCoreWebView2Controller failed: {err}"))
    }
}

pub(super) fn apply_bounds(controller: &ICoreWebView2Controller, bounds: Rect) {
    let rect = RECT {
        left: bounds.x,
        top: bounds.y,
        right: bounds.right(),
        bottom: bounds.bottom(),
    };
    unsafe {
        let _ = controller.SetBounds(rect);
    }
}

fn find_tab_child_hwnd(parent_hwnd: HWND, bounds: Rect, cached: Option<isize>) -> Option<HWND> {
    let is_valid_tab_child = |child: HWND| -> bool {
        if child.0.is_null() || !unsafe { IsWindow(Some(child)).as_bool() } {
            return false;
        }
        if unsafe { GetParent(child) }.ok() != Some(parent_hwnd) {
            return false;
        }
        let mut cls = [0u16; 64];
        let len = unsafe { GetClassNameW(child, &mut cls) } as usize;
        len > 0 && String::from_utf16_lossy(&cls[..len]).eq_ignore_ascii_case("Chrome_WidgetWin_0")
    };

    // Trust a still-valid cached child HWND without waiting for WebView2's async SetBounds
    // to catch up in GetWindowRect, preventing stale clipping during maximize/split resizes.
    if let Some(raw) = cached {
        let h = HWND(raw as *mut _);
        if is_valid_tab_child(h) {
            return Some(h);
        }
    }

    let matches_bounds = |child: HWND| -> bool {
        if !is_valid_tab_child(child) || !unsafe { IsWindowVisible(child).as_bool() } {
            return false;
        }
        let mut wrc = RECT::default();
        if unsafe { GetWindowRect(child, &mut wrc) }.is_err() {
            return false;
        }
        let mut tl = POINT {
            x: wrc.left,
            y: wrc.top,
        };
        let mut br = POINT {
            x: wrc.right,
            y: wrc.bottom,
        };
        if !unsafe { ScreenToClient(parent_hwnd, &mut tl).as_bool() }
            || !unsafe { ScreenToClient(parent_hwnd, &mut br).as_bool() }
        {
            return false;
        }
        let cw = br.x - tl.x;
        let ch = br.y - tl.y;
        (tl.x - bounds.x).abs() <= 2
            && (tl.y - bounds.y).abs() <= 2
            && (cw - bounds.w).abs() <= 2
            && (ch - bounds.h).abs() <= 2
    };

    let mut child = unsafe { GetWindow(parent_hwnd, GW_CHILD) }.ok()?;
    while !child.0.is_null() {
        if matches_bounds(child) {
            return Some(child);
        }
        match unsafe { GetWindow(child, GW_HWNDNEXT) } {
            Ok(next) if !next.0.is_null() && next != child => child = next,
            _ => break,
        }
    }
    None
}

pub(super) fn apply_tab_corner_rgn(tab: &mut LiveTab, radius_px: i32) {
    if tab.parent_hwnd == 0 || tab.bounds.w <= 0 || tab.bounds.h <= 0 {
        return;
    }
    let parent = HWND(tab.parent_hwnd as *mut _);
    let Some(child) = find_tab_child_hwnd(parent, tab.bounds, tab.child_hwnd) else {
        return;
    };
    if tab.child_hwnd != Some(child.0 as isize) {
        tab.child_hwnd = Some(child.0 as isize);
        tab.last_rgn = TabCornerRgnState::Unknown;
    }
    let desired = desired_tab_corner_rgn_state(tab.bounds.w, tab.bounds.h, radius_px);
    if tab.last_rgn == desired {
        return;
    }
    match desired {
        TabCornerRgnState::Unclipped => {
            let ok = unsafe { SetWindowRgn(child, None, true) };
            if ok != 0 {
                tab.last_rgn = TabCornerRgnState::Unclipped;
            }
        }
        TabCornerRgnState::Rounded(w, h, r) => {
            let d = r.saturating_mul(2).min(w).min(h);
            let hrgn = unsafe { CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d) };
            if hrgn.is_invalid() {
                return;
            }
            // Windows owns `hrgn` upon a successful (nonzero) `SetWindowRgn`; only delete on failure (0).
            let ok = unsafe { SetWindowRgn(child, Some(hrgn), true) };
            if ok == 0 {
                unsafe {
                    let _ = DeleteObject(hrgn.into());
                }
            } else {
                tab.last_rgn = TabCornerRgnState::Rounded(w, h, r);
            }
        }
        TabCornerRgnState::Unknown => {}
    }
}

pub(super) fn apply_zoom(controller: &ICoreWebView2Controller, factor: f64) {
    unsafe {
        let _ = controller.SetZoomFactor(factor);
    }
}

pub(super) fn apply_default_background_color(
    controller: &ICoreWebView2Controller,
    rgba: (u8, u8, u8, u8),
) {
    if let Ok(ctrl2) = controller.cast::<ICoreWebView2Controller2>() {
        let color = COREWEBVIEW2_COLOR {
            A: 255,
            R: rgba.0,
            G: rgba.1,
            B: rgba.2,
        };
        unsafe {
            let _ = ctrl2.SetDefaultBackgroundColor(color);
        }
    }
}

pub(super) fn make_private_user_data_dir() -> PathBuf {
    static PRIVATE_DIR_SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = PRIVATE_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "AnvilBrowser_Private_{}_{}_{}",
        std::process::id(),
        nanos,
        seq
    ))
}

fn remove_private_dir_with_retry(dir: &Path) {
    // Cap shutdown retries to 2 fast attempts (max ~40-80ms); any remaining locked dir is swept
    // on next startup by `sweep_orphaned_private_temp_dirs`.
    for attempt in 0..2 {
        if !dir.exists() {
            return;
        }
        if std::fs::remove_dir_all(dir).is_ok() {
            return;
        }
        if attempt == 0 {
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

fn parse_private_temp_dir_pid(dir_name: &str) -> Option<u32> {
    let rest = dir_name.strip_prefix("AnvilBrowser_Private_")?;
    let (pid_str, suffix) = rest.split_once('_')?;
    if pid_str.is_empty()
        || suffix.is_empty()
        || !pid_str.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let pid = pid_str.parse::<u32>().ok()?;
    (pid > 0).then_some(pid)
}

fn is_pid_alive(pid: u32) -> bool {
    match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        Ok(handle) => {
            let mut exit_code: u32 = 0;
            let got = unsafe { GetExitCodeProcess(handle, &mut exit_code) }.is_ok();
            unsafe {
                let _ = CloseHandle(handle);
            }
            got && exit_code == STILL_ACTIVE.0 as u32
        }
        Err(_) => (unsafe { GetLastError() }) == ERROR_ACCESS_DENIED,
    }
}

fn sweep_orphaned_private_temp_dirs_in(
    base_dir: &Path,
    current_pid: u32,
    mut is_alive: impl FnMut(u32) -> bool,
) {
    let Ok(entries) = std::fs::read_dir(base_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        let Some(pid) = parse_private_temp_dir_pid(name) else {
            continue;
        };
        if pid == current_pid || is_alive(pid) {
            continue;
        }
        let _ = std::fs::remove_dir_all(entry.path());
    }
}

/// Best-effort startup cleanup of leftover `AnvilBrowser_Private_{pid}_*` temp folders
/// belonging to dead processes (e.g. after a crash or locked WebView2 child exit).
pub fn sweep_orphaned_private_temp_dirs() {
    sweep_orphaned_private_temp_dirs_in(&std::env::temp_dir(), std::process::id(), is_pid_alive);
}

fn browsing_data_kinds_mask(
    include_cookies: bool,
    include_cache: bool,
    include_history: bool,
) -> i32 {
    let mut mask = 0i32;
    if include_cookies {
        mask |= COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES.0;
    }
    if include_cache {
        mask |= COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0
            | COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE.0;
    }
    if include_cookies || include_cache {
        mask |= COREWEBVIEW2_BROWSING_DATA_KINDS_LOCAL_STORAGE.0
            | COREWEBVIEW2_BROWSING_DATA_KINDS_INDEXED_DB.0
            | COREWEBVIEW2_BROWSING_DATA_KINDS_SERVICE_WORKERS.0;
    }
    if include_history {
        mask |= COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY.0
            | COREWEBVIEW2_BROWSING_DATA_KINDS_DOWNLOAD_HISTORY.0;
    }
    mask
}

pub(super) fn clear_profile_browsing_data(
    webview: &ICoreWebView2,
    mask: i32,
    done: Option<Arc<AtomicBool>>,
) -> bool {
    let finish = |flag: &Option<Arc<AtomicBool>>| {
        if let Some(ref f) = flag {
            f.store(true, Ordering::Release);
        }
    };
    let Ok(wv13) = webview.cast::<ICoreWebView2_13>() else {
        finish(&done);
        return false;
    };
    let Ok(profile) = (unsafe { wv13.Profile() }) else {
        finish(&done);
        return false;
    };
    let Ok(profile2) = profile.cast::<ICoreWebView2Profile2>() else {
        finish(&done);
        return false;
    };
    if let Some(flag) = done {
        let flag_cb = Arc::clone(&flag);
        let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |_hr| {
            flag_cb.store(true, Ordering::Release);
            Ok(())
        }));
        match unsafe { profile2.ClearBrowsingData(COREWEBVIEW2_BROWSING_DATA_KINDS(mask), &handler) } {
            Ok(()) => true,
            Err(_) => {
                flag.store(true, Ordering::Release);
                false
            }
        }
    } else {
        unsafe { profile2.ClearBrowsingData(COREWEBVIEW2_BROWSING_DATA_KINDS(mask), None) }.is_ok()
    }
}

pub(super) fn clear_profile_browsing_data_in_time_range(
    webview: &ICoreWebView2,
    mask: i32,
    start_time_secs: f64,
    end_time_secs: f64,
    done: Option<Arc<AtomicBool>>,
) -> bool {
    let finish = |flag: &Option<Arc<AtomicBool>>| {
        if let Some(ref f) = flag {
            f.store(true, Ordering::Release);
        }
    };
    let Ok(wv13) = webview.cast::<ICoreWebView2_13>() else {
        finish(&done);
        return false;
    };
    let Ok(profile) = (unsafe { wv13.Profile() }) else {
        finish(&done);
        return false;
    };
    let Ok(profile2) = profile.cast::<ICoreWebView2Profile2>() else {
        finish(&done);
        return false;
    };
    if let Some(flag) = done {
        let flag_cb = Arc::clone(&flag);
        let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |_hr| {
            flag_cb.store(true, Ordering::Release);
            Ok(())
        }));
        match unsafe {
            profile2.ClearBrowsingDataInTimeRange(
                COREWEBVIEW2_BROWSING_DATA_KINDS(mask),
                start_time_secs,
                end_time_secs,
                &handler,
            )
        } {
            Ok(()) => true,
            Err(_) => {
                flag.store(true, Ordering::Release);
                false
            }
        }
    } else {
        unsafe {
            profile2.ClearBrowsingDataInTimeRange(
                COREWEBVIEW2_BROWSING_DATA_KINDS(mask),
                start_time_secs,
                end_time_secs,
                None,
            )
        }
        .is_ok()
    }
}

pub(super) fn launch_external_protocol(url: &str) {
    let wide = HSTRING::from(url);
    unsafe {
        let _ = ShellExecuteW(None, w!("open"), &wide, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

pub(super) fn map_process_failed_kind(
    kind: COREWEBVIEW2_PROCESS_FAILED_KIND,
) -> (&'static str, bool, bool) {
    if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
        ("browser", true, true)
    } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED {
        ("gpu", false, false)
    } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_FRAME_RENDER_PROCESS_EXITED {
        ("frame", false, false)
    } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_UTILITY_PROCESS_EXITED {
        ("utility", false, false)
    } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
        ("renderer", false, true)
    } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE {
        ("unresponsive", false, false)
    } else {
        ("other", false, false)
    }
}

pub(super) fn complete_pending_permission(entry: PendingPermissionEntry, allow: bool) {
    let state = if allow {
        COREWEBVIEW2_PERMISSION_STATE_ALLOW
    } else {
        COREWEBVIEW2_PERMISSION_STATE_DENY
    };
    unsafe {
        let _ = entry.args.SetState(state);
        let _ = entry.deferral.Complete();
    }
}

pub(super) fn parse_permission_kind(permission: &str) -> Option<COREWEBVIEW2_PERMISSION_KIND> {
    match permission.trim().to_ascii_lowercase().as_str() {
        "camera" => Some(COREWEBVIEW2_PERMISSION_KIND_CAMERA),
        "microphone" => Some(COREWEBVIEW2_PERMISSION_KIND_MICROPHONE),
        "geolocation" => Some(COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION),
        "notifications" => Some(COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS),
        "clipboard_read" | "clipboard" => Some(COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ),
        "autoplay" => Some(COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY),
        "local_fonts" => Some(COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS),
        "window_management" => Some(COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT),
        "file_read_write" => Some(COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE),
        "midi" => Some(COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES),
        "multiple_automatic_downloads" => {
            Some(COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS)
        }
        "other_sensors" => Some(COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS),
        _ => None,
    }
}

pub(super) fn map_permission_kind(kind: COREWEBVIEW2_PERMISSION_KIND) -> &'static str {
    if kind == COREWEBVIEW2_PERMISSION_KIND_CAMERA {
        "camera"
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_MICROPHONE {
        "microphone"
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION {
        "geolocation"
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS {
        "notifications"
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ {
        "clipboard_read"
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY {
        "autoplay"
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS {
        "local_fonts"
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT {
        "window_management"
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE {
        "file_read_write"
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES {
        "midi"
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS {
        "multiple_automatic_downloads"
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS {
        "other_sensors"
    } else {
        "other"
    }
}

pub(super) fn refresh_doc_created_adblock_script(
    webview: &ICoreWebView2,
    adblock_ctx: &SharedAdblockContext,
    script_id_cell: &Rc<RefCell<Option<String>>>,
    script_gen_cell: &Rc<Cell<u64>>,
) {
    let my_gen = script_gen_cell.get().wrapping_add(1).max(1);
    script_gen_cell.set(my_gen);
    if let Some(old_id) = script_id_cell.borrow_mut().take() {
        let wide_id = HSTRING::from(old_id.as_str());
        unsafe {
            let _ = webview.RemoveScriptToExecuteOnDocumentCreated(&wide_id);
        }
    }
    if !adblock_ctx.adblock_enabled.load(Ordering::Relaxed) {
        return;
    }
    let js = {
        let (paused, engine) = {
            let p = Arc::clone(
                &adblock_ctx
                    .paused_domains
                    .read()
                    .unwrap_or_else(|e| e.into_inner()),
            );
            let e = Arc::clone(&adblock_ctx.adblock.read().unwrap_or_else(|e| e.into_inner()));
            (p, e)
        };
        let generic_css = engine.generic_cosmetic_css();
        let mut combined_skip = (*paused).clone();
        for dom in engine.custom_allowlisted_domains() {
            combined_skip.insert(dom.clone());
        }
        build_early_adblock_doc_created_js(
            generic_css.as_deref(),
            AdblockService::youtube_mitigation_js(),
            AdblockService::youtube_video_hosts(),
            AdblockService::protected_google_domains(),
            &combined_skip,
        )
    };
    let slot = Rc::clone(script_id_cell);
    let gen_ref = Rc::clone(script_gen_cell);
    let wv_clone = webview.clone();
    let handler = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
        move |hr, id| {
            if hr.is_ok() && !id.is_empty() {
                if gen_ref.get() == my_gen {
                    *slot.borrow_mut() = Some(id);
                } else {
                    let stale = HSTRING::from(id.as_str());
                    unsafe {
                        let _ = wv_clone.RemoveScriptToExecuteOnDocumentCreated(&stale);
                    }
                }
            }
            Ok(())
        },
    ));
    let wide_js = HSTRING::from(js);
    unsafe {
        let _ = webview.AddScriptToExecuteOnDocumentCreated(&wide_js, &handler);
    }
}

pub(super) fn refresh_doc_created_pw_capture_script(
    webview: &ICoreWebView2,
    is_private: bool,
    script: Option<&str>,
    script_id_cell: &Rc<RefCell<Option<String>>>,
    script_gen_cell: &Rc<Cell<u64>>,
) {
    let my_gen = script_gen_cell.get().wrapping_add(1).max(1);
    script_gen_cell.set(my_gen);
    if let Some(old_id) = script_id_cell.borrow_mut().take() {
        let wide_id = HSTRING::from(old_id.as_str());
        unsafe {
            let _ = webview.RemoveScriptToExecuteOnDocumentCreated(&wide_id);
        }
    }
    if is_private {
        return;
    }
    let Some(js) = script.filter(|s| !s.trim().is_empty()) else {
        return;
    };
    let slot = Rc::clone(script_id_cell);
    let gen_ref = Rc::clone(script_gen_cell);
    let wv_clone = webview.clone();
    let handler = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
        move |hr, id| {
            if hr.is_ok() && !id.is_empty() {
                if gen_ref.get() == my_gen {
                    *slot.borrow_mut() = Some(id);
                } else {
                    let stale = HSTRING::from(id.as_str());
                    unsafe {
                        let _ = wv_clone.RemoveScriptToExecuteOnDocumentCreated(&stale);
                    }
                }
            }
            Ok(())
        },
    ));
    let wide_js = HSTRING::from(js);
    unsafe {
        let _ = webview.AddScriptToExecuteOnDocumentCreated(&wide_js, &handler);
    }
}

const WORKER_BLOCK_DEDUP_WINDOW: Duration = Duration::from_millis(250);
const WORKER_BLOCK_DEDUP_MAX_ENTRIES: usize = 64;

fn should_count_worker_block(
    dedup: &Mutex<VecDeque<(String, Instant)>>,
    req_url: &str,
    now: Instant,
) -> bool {
    let mut guard = dedup.lock().unwrap_or_else(|e| e.into_inner());
    while guard
        .front()
        .is_some_and(|(_, ts)| now.saturating_duration_since(*ts) >= WORKER_BLOCK_DEDUP_WINDOW)
    {
        guard.pop_front();
    }
    if guard.iter().any(|(u, _)| u == req_url) {
        return false;
    }
    if guard.len() >= WORKER_BLOCK_DEDUP_MAX_ENTRIES {
        guard.pop_front();
    }
    guard.push_back((req_url.to_string(), now));
    true
}

pub(super) fn apply_autofill_to_webview(
    webview: &ICoreWebView2,
    password_autosave: bool,
    general_autofill: bool,
) {
    if let Ok(settings) = unsafe { webview.Settings() } {
        unsafe {
            let _ = settings.SetIsWebMessageEnabled(true);
        }
        if let Ok(settings4) = settings.cast::<ICoreWebView2Settings4>() {
            unsafe {
                let _ = settings4.SetIsPasswordAutosaveEnabled(password_autosave);
                let _ = settings4.SetIsGeneralAutofillEnabled(general_autofill);
            }
        }
    }
}

pub(super) fn set_controller_visibility_and_memory(
    controller: &ICoreWebView2Controller,
    webview: &ICoreWebView2,
    visible: bool,
    low_memory: bool,
) {
    unsafe {
        let _ = controller.SetIsVisible(visible);
    }
    if let Ok(wv19) = webview.cast::<ICoreWebView2_19>() {
        let level = if low_memory {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        } else if visible {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        } else {
            return;
        };
        unsafe {
            let _ = wv19.SetMemoryUsageTargetLevel(level);
        }
    }
}

pub(super) fn navigate_webview(webview: &ICoreWebView2, url: &str) {
    let wide = HSTRING::from(url);
    unsafe {
        let _ = webview.Navigate(&wide);
    }
}

pub(super) fn navigate_webview_html(webview: &ICoreWebView2, html: &str, nonce: &str) {
    let wrapped = inject_home_bridge_nonce_script(html, nonce);
    let wide = HSTRING::from(wrapped);
    unsafe {
        let _ = webview.NavigateToString(&wide);
    }
}

pub(super) fn read_webview_source(webview: &ICoreWebView2) -> String {
    let mut raw = PWSTR::null();
    if unsafe { webview.Source(&mut raw) }.is_ok() {
        take_pwstr(raw)
    } else {
        String::new()
    }
}

pub(super) fn read_webview_title(webview: &ICoreWebView2) -> String {
    let mut raw = PWSTR::null();
    if unsafe { webview.DocumentTitle(&mut raw) }.is_ok() {
        take_pwstr(raw)
    } else {
        String::new()
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn attach_adblock_handler(
    webview: &ICoreWebView2,
    env: &ICoreWebView2Environment,
    adblock_ctx: &SharedAdblockContext,
    tab_id: Option<TabId>,
    pending_main_nav: Option<PendingMainNav>,
    cached_source_url: Option<Rc<RefCell<String>>>,
    event_tx: &Sender<WebViewEvent>,
    wake_ui: &Arc<dyn Fn() + Send + Sync>,
) -> i64 {
    let filter_added = webview.cast::<ICoreWebView2_22>().is_ok_and(|wv22| {
        unsafe {
            wv22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )
        }
        .is_ok()
    });
    if !filter_added {
        unsafe {
            let _ = webview.AddWebResourceRequestedFilter(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            );
        }
    }
    let env_clone = env.clone();
    let ctx = adblock_ctx.clone();
    let tx = event_tx.clone();
    let wake = Arc::clone(wake_ui);
    let handler = WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
        if !ctx.adblock_enabled.load(Ordering::Relaxed) {
            return Ok(());
        }
        let Some(args) = args else {
            return Ok(());
        };
        // Avoid duplicate work or double-counting when another handler already set a response.
        if unsafe { args.Response() }.is_ok() {
            return Ok(());
        }
        let Ok(req) = (unsafe { args.Request() }) else {
            return Ok(());
        };
        let mut uri_raw = PWSTR::null();
        if unsafe { req.Uri(&mut uri_raw) }.is_err() {
            return Ok(());
        }
        let req_url = take_pwstr(uri_raw);
        if req_url.is_empty() {
            return Ok(());
        }
        let is_worker_source = args
            .cast::<ICoreWebView2WebResourceRequestedEventArgs2>()
            .ok()
            .and_then(|args2| {
                let mut sk = COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_NONE;
                unsafe { args2.RequestedSourceKind(&mut sk) }.ok().map(|()| sk)
            })
            .is_some_and(|sk| {
                sk != COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_NONE
                    && sk != COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_DOCUMENT
            });
        let mut resource_ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT(0);
        unsafe {
            let _ = args.ResourceContext(&mut resource_ctx);
        }
        let cached_src = cached_source_url
            .as_ref()
            .map(|c| c.borrow().clone())
            .filter(|s| !s.is_empty());
        let source_url = match cached_src {
            Some(s) => s,
            None => sender.as_ref().map(read_webview_source).unwrap_or_default(),
        };
        let (resource_type, page_url) = if resource_ctx.0 == 1 {
            let pending_ref = pending_main_nav.as_ref().map(|cell| cell.borrow());
            let pending_str = pending_ref.as_deref().and_then(|opt| opt.as_deref());
            classify_document_request(
                req_url.as_str(),
                source_url.as_str(),
                pending_str,
                pending_main_nav.is_some(),
            )
        } else {
            let ty = map_resource_context(resource_ctx.0);
            let page = if source_url.is_empty() {
                req_url.as_str()
            } else {
                source_url.as_str()
            };
            (ty, page)
        };

        // Hold read locks strictly for ~5ns Arc::clone, then run filter matching completely off-lock.
        let (paused, engine) = {
            let p = Arc::clone(
                &ctx.paused_domains
                    .read()
                    .unwrap_or_else(|e| e.into_inner()),
            );
            let e = Arc::clone(&ctx.adblock.read().unwrap_or_else(|e| e.into_inner()));
            (p, e)
        };
        let decision = engine.check_request(&req_url, page_url, resource_type, &paused, true);
        if decision.blocked {
            let resp = if let Some(ref redir) = decision.redirect {
                let stream = if redir.body.is_empty() {
                    unsafe { SHCreateMemStream(None) }
                } else {
                    unsafe { SHCreateMemStream(Some(&redir.body)) }
                };
                let safe_ct = if redir.content_type.contains(['\r', '\n']) {
                    "application/octet-stream"
                } else {
                    redir.content_type.as_str()
                };
                let headers = HSTRING::from(format!(
                    "Content-Type: {safe_ct}\r\nAccess-Control-Allow-Origin: *"
                ));
                unsafe {
                    env_clone.CreateWebResourceResponse(
                        stream.as_ref(),
                        200,
                        w!("OK"),
                        &headers,
                    )
                }
                .or_else(|_| unsafe {
                    env_clone.CreateWebResourceResponse(None, 204, w!("No Content"), w!(""))
                })
            } else {
                unsafe { env_clone.CreateWebResourceResponse(None, 204, w!("No Content"), w!("")) }
            };
            if let Ok(resp) = resp {
                unsafe {
                    let _ = args.SetResponse(&resp);
                }
                if let Some(tid) = tab_id {
                    let should_count = if is_worker_source {
                        !source_url.is_empty()
                            && should_count_worker_block(
                                &ctx.worker_block_dedup,
                                &req_url,
                                Instant::now(),
                            )
                    } else {
                        true
                    };
                    if should_count {
                        let _ = tx.send(WebViewEvent::AdBlocked(tid));
                        wake();
                    }
                }
            }
        }
        Ok(())
    }));

    let mut token = 0i64;
    unsafe {
        let _ = webview.add_WebResourceRequested(&handler, &mut token);
    }
    token
}

pub(super) fn apply_preferred_color_scheme(webview: &ICoreWebView2, is_dark: bool) {
    let Ok(wv13) = webview.cast::<ICoreWebView2_13>() else {
        return;
    };
    let Ok(profile) = (unsafe { wv13.Profile() }) else {
        return;
    };
    let scheme = if is_dark {
        COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK
    } else {
        COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT
    };
    unsafe {
        let _ = profile.SetPreferredColorScheme(scheme);
    }
}

fn normalize_cookie_host(host: &str) -> Option<String> {
    let trimmed = host.trim();
    if trimmed.is_empty()
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    // Reject explicit ports (including default :443) and unbracketed IPv6 literals.
    if trimmed.starts_with('[') {
        if !trimmed.ends_with(']') {
            return None;
        }
    } else if trimmed.contains(':') {
        return None;
    }
    let parsed = url::Url::parse(&format!("https://{trimmed}/")).ok()?;
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
        || parsed.path() != "/"
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return None;
    }
    parsed
        .host_str()
        .map(|h| h.trim_end_matches('.').to_ascii_lowercase())
        .filter(|h| !h.is_empty())
}

fn cookie_domain_matches_host(raw_cookie_domain: &str, target_host: &str) -> bool {
    let raw_trimmed = raw_cookie_domain.trim();
    let dom = raw_trimmed
        .trim_start_matches('.')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let clean_host = target_host
        .trim()
        .trim_start_matches('.')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if dom.is_empty() || clean_host.is_empty() {
        return false;
    }
    dom == clean_host
        || (raw_trimmed.starts_with('.') && is_exact_or_subdomain(&clean_host, &dom))
        || is_exact_or_subdomain(&dom, &clean_host)
}

pub(super) fn should_apply_force_dark_for_url(page_url: &str, domains: &BTreeSet<String>) -> bool {
    if domains.is_empty() {
        return false;
    }
    let Ok(parsed) = url::Url::parse(page_url.trim()) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let Some(key) = crate::config::Settings::normalize_domain_key(host) else {
        return false;
    };
    domains.contains(&key) || domains.contains(&format!("www.{key}"))
}

pub(super) fn inject_page_scripts(
    webview: &ICoreWebView2,
    page_url: &str,
    adblock_ctx: &SharedAdblockContext,
) {
    if page_url.is_empty() {
        return;
    }
    let force_dark_domains = Arc::clone(
        &adblock_ctx
            .force_dark_domains
            .read()
            .unwrap_or_else(|e| e.into_inner()),
    );
    if should_apply_force_dark_for_url(page_url, &force_dark_domains) {
        let fd_js = HSTRING::from(build_force_dark_css_js(true));
        unsafe {
            let _ = webview.ExecuteScript(&fd_js, None);
        }
    }
    let enabled = adblock_ctx.adblock_enabled.load(Ordering::Relaxed);
    if !enabled {
        return;
    }
    let (paused, engine) = {
        let p = Arc::clone(
            &adblock_ctx
                .paused_domains
                .read()
                .unwrap_or_else(|e| e.into_inner()),
        );
        let e = Arc::clone(&adblock_ctx.adblock.read().unwrap_or_else(|e| e.into_inner()));
        (p, e)
    };
    let cosmetic_plan = engine.cosmetic_plan_for_page(page_url, &paused, true);
    let yt_script = engine.youtube_mitigation_script(page_url, &paused, true);
    if let Some(css) = cosmetic_plan.css {
        if cosmetic_plan.remove_early_css {
            let rm = HSTRING::from(build_remove_early_cosmetic_js());
            unsafe {
                let _ = webview.ExecuteScript(&rm, None);
            }
        }
        let js = HSTRING::from(build_cosmetic_inject_js(&css));
        unsafe {
            let _ = webview.ExecuteScript(&js, None);
        }
    } else {
        let rm = HSTRING::from(build_remove_all_cosmetic_js());
        unsafe {
            let _ = webview.ExecuteScript(&rm, None);
        }
    }
    if let Some(yt_js) = yt_script {
        let js = HSTRING::from(yt_js);
        unsafe {
            let _ = webview.ExecuteScript(&js, None);
        }
    }
}

pub(super) fn teardown_live_tab(tab: LiveTab) {
    tab.active_sleep_op.store(0, Ordering::Release);
    unsafe {
        let _ = tab
            .controller
            .remove_AcceleratorKeyPressed(tab.tokens.accelerator);
        let _ = tab.controller.remove_GotFocus(tab.tokens.got_focus);
        let _ = tab.webview.remove_DocumentTitleChanged(tab.tokens.title);
        let _ = tab.webview.remove_SourceChanged(tab.tokens.source);
        let _ = tab
            .webview
            .remove_NavigationStarting(tab.tokens.nav_starting);
        let _ = tab
            .webview
            .remove_NavigationCompleted(tab.tokens.nav_completed);
        let _ = tab
            .webview
            .remove_ContainsFullScreenElementChanged(tab.tokens.fullscreen);
        let _ = tab
            .webview
            .remove_NewWindowRequested(tab.tokens.new_window);
        let _ = tab
            .webview
            .remove_WindowCloseRequested(tab.tokens.window_close);
        let _ = tab
            .webview
            .remove_WebResourceRequested(tab.tokens.web_resource);
        let _ = tab
            .webview
            .remove_WebMessageReceived(tab.tokens.web_message);
        let _ = tab.webview.remove_ProcessFailed(tab.tokens.process_failed);
        let _ = tab
            .webview
            .remove_PermissionRequested(tab.tokens.permission);
        if let Some(tok) = tab.tokens.status_bar {
            if let Ok(wv12) = tab.webview.cast::<ICoreWebView2_12>() {
                let _ = wv12.remove_StatusBarTextChanged(tok);
            }
        }
        if let Some(tok) = tab.tokens.cert_error {
            if let Ok(wv14) = tab.webview.cast::<ICoreWebView2_14>() {
                let _ = wv14.remove_ServerCertificateErrorDetected(tok);
            }
        }
        if let Some(tok) = tab.tokens.dom_loaded {
            if let Ok(wv2) = tab.webview.cast::<ICoreWebView2_2>() {
                let _ = wv2.remove_DOMContentLoaded(tok);
            }
        }
        if let Some(tok) = tab.tokens.download {
            if let Ok(wv4) = tab.webview.cast::<ICoreWebView2_4>() {
                let _ = wv4.remove_DownloadStarting(tok);
            }
        }
        if let Some(tok) = tab.tokens.audio {
            if let Ok(wv8) = tab.webview.cast::<ICoreWebView2_8>() {
                let _ = wv8.remove_IsDocumentPlayingAudioChanged(tok);
            }
        }
        if let Some(tok) = tab.tokens.favicon_changed {
            if let Ok(wv15) = tab.webview.cast::<ICoreWebView2_15>() {
                let _ = wv15.remove_FaviconChanged(tok);
            }
        }
        if let Some(tok) = tab.tokens.context_menu {
            if let Ok(wv11) = tab.webview.cast::<ICoreWebView2_11>() {
                let _ = wv11.remove_ContextMenuRequested(tok);
            }
        }
        let _ = tab.controller.Close();
    }
    drop(tab);
}


#[allow(clippy::too_many_arguments)]
pub(super) fn start_preview_capture(
    webview: &ICoreWebView2,
    tab_id: TabId,
    preview_out_path: PathBuf,
    event_tx: Sender<WebViewEvent>,
    wake_ui: Arc<dyn Fn() + Send + Sync>,
    preview_tx: Sender<PreviewWorkerResult>,
    preview_pool: PreviewEncoderPool,
    sleep_guard: Option<SleepOpGuard>,
) -> bool {
    let Some(stream) = (unsafe { SHCreateMemStream(None) }) else {
        return false;
    };
    let stream_for_cb = stream.clone();
    let handler = CapturePreviewCompletedHandler::create(Box::new(move |hr| {
        let is_sleep = sleep_guard.is_some();
        let op_id = sleep_guard.as_ref().map_or(0, |g| g.op_id);
        if sleep_guard.as_ref().is_some_and(|g| !g.is_active()) {
            return Ok(());
        }

        let png_bytes = if hr.is_ok() {
            read_istream_bytes(&stream_for_cb).ok()
        } else {
            None
        };

        let Some(png) = png_bytes else {
            if is_sleep {
                let _ = preview_tx.send(PreviewWorkerResult {
                    tab_id,
                    op_id,
                    preview_path: None,
                    is_sleep: true,
                });
                wake_ui();
            }
            return Ok(());
        };

        preview_pool.submit(PreviewJob {
            tab_id,
            op_id,
            png_bytes: png,
            preview_out_path: preview_out_path.clone(),
            is_sleep,
            sleep_guard: sleep_guard.clone(),
            event_tx: event_tx.clone(),
            preview_tx: preview_tx.clone(),
            wake_ui: Arc::clone(&wake_ui),
        });
        Ok(())
    }));

    unsafe {
        webview.CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG,
            &stream,
            &handler,
        )
    }
    .is_ok()
}

pub(super) fn read_istream_bytes(stream: &IStream) -> Result<Vec<u8>, String> {
    read_istream_bytes_capped(stream, MAX_STREAM_BYTES)
}

pub(super) fn read_istream_bytes_capped(stream: &IStream, max_bytes: usize) -> Result<Vec<u8>, String> {
    unsafe {
        stream
            .Seek(0, STREAM_SEEK_SET, None)
            .map_err(|err| format!("IStream::Seek failed: {err}"))?;
    }
    let mut stat = STATSTG::default();
    unsafe {
        stream
            .Stat(&mut stat, STATFLAG_NONAME)
            .map_err(|err| format!("IStream::Stat failed: {err}"))?;
    }
    if stat.cbSize > max_bytes as u64 {
        return Err(format!("stream exceeded {max_bytes} byte limit"));
    }
    let expected = stat.cbSize as usize;
    let mut buf = Vec::with_capacity(expected.min(256 * 1024));
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let mut bytes_read = 0u32;
        let hr = unsafe {
            stream.Read(
                chunk.as_mut_ptr() as *mut _,
                chunk.len() as u32,
                Some(&mut bytes_read),
            )
        };
        if hr.is_err() {
            return Err(format!("IStream::Read failed: {hr:?}"));
        }
        if bytes_read == 0 {
            break;
        }
        let next_len = buf.len().saturating_add(bytes_read as usize);
        if next_len > max_bytes {
            return Err(format!("stream exceeded {max_bytes} byte limit"));
        }
        buf.extend_from_slice(&chunk[..bytes_read as usize]);
    }
    Ok(buf)
}

pub(super) fn download_state_label(state: COREWEBVIEW2_DOWNLOAD_STATE) -> &'static str {
    if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
        "completed"
    } else if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
        "interrupted"
    } else {
        "in_progress"
    }
}

pub(super) fn extract_download_filename(dest_path: &str, url: &str) -> String {
    if let Some(name) = Path::new(dest_path)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
    {
        return name.to_string();
    }
    if let Ok(parsed) = url::Url::parse(url) {
        if let Some(seg) = parsed
            .path_segments()
            .and_then(|mut s| s.next_back())
            .filter(|s| !s.is_empty())
        {
            return percent_decode_utf8(seg);
        }
    }
    "download".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_temp_dir_pid_parsing_and_orphan_sweep_are_strict() {
        assert_eq!(
            parse_private_temp_dir_pid("AnvilBrowser_Private_12345_99999_1"),
            Some(12345)
        );
        assert_eq!(
            parse_private_temp_dir_pid("AnvilBrowser_Private_42_tag"),
            Some(42)
        );
        assert_eq!(parse_private_temp_dir_pid("AnvilBrowser_Private_0_1"), None);
        assert_eq!(parse_private_temp_dir_pid("AnvilBrowser_Private_12345"), None);
        assert_eq!(parse_private_temp_dir_pid("AnvilBrowser_Private_12345_"), None);
        assert_eq!(parse_private_temp_dir_pid("AnvilBrowser_Private_+12_1"), None);
        assert_eq!(parse_private_temp_dir_pid("AnvilBrowser_Private_abc_1"), None);
        assert_eq!(parse_private_temp_dir_pid("AnvilBrowser_Other_12345_1"), None);
        assert_eq!(parse_private_temp_dir_pid("unrelated_folder"), None);

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "anvil_private_sweep_test_{}_{nanos}",
            std::process::id()
        ));
        let dead_dir = root.join("AnvilBrowser_Private_77777_100_1");
        let alive_dir = root.join("AnvilBrowser_Private_88888_100_2");
        let self_dir = root.join("AnvilBrowser_Private_99999_100_3");
        let unrelated_dir = root.join("KeepMe_AnvilBrowser_77777");
        std::fs::create_dir_all(&dead_dir).unwrap();
        std::fs::create_dir_all(&alive_dir).unwrap();
        std::fs::create_dir_all(&self_dir).unwrap();
        std::fs::create_dir_all(&unrelated_dir).unwrap();

        sweep_orphaned_private_temp_dirs_in(&root, 99999, |pid| pid == 88888);

        assert!(!dead_dir.exists(), "dead-PID private dir must be removed");
        assert!(alive_dir.exists(), "alive-PID private dir must be preserved");
        assert!(self_dir.exists(), "current-PID private dir must be preserved");
        assert!(unrelated_dir.exists(), "unrelated dir must never be deleted");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn pending_clear_data_preserves_time_range_and_all_time_entries() {
        let (tx, _rx) = mpsc::channel();
        let mut mgr = WebViewManager::new(
            AppPaths::from_base(std::env::temp_dir().join("anvil_clear_range_test")),
            false,
            Arc::new(RwLock::new(Arc::new(AdblockService::new_empty()))),
            Arc::new(RwLock::new(Arc::new(BTreeSet::new()))),
            Arc::new(AtomicBool::new(true)),
            tx,
            Arc::new(|| {}),
        );

        mgr.clear_browsing_data_in_time_range(true, false, true, 1000.0, 4600.0);
        mgr.clear_browsing_data(false, true, false);
        assert_eq!(mgr.pending_clear_data.len(), 2);
        assert_eq!(mgr.pending_clear_data[0].1, Some((1000.0, 4600.0)));
        assert_eq!(mgr.pending_clear_data[1].1, None);
        assert_ne!(mgr.pending_clear_data[0].0, 0);
        assert_ne!(mgr.pending_clear_data[1].0, 0);
    }

    #[test]
    fn cookie_host_validation_color_scheme_cache_and_force_dark_matching() {
        assert_eq!(
            normalize_cookie_host("  Example.COM.  "),
            Some("example.com".to_string())
        );
        assert_eq!(
            normalize_cookie_host("[::1]"),
            Some("[::1]".to_string())
        );
        assert_eq!(normalize_cookie_host(""), None);
        assert_eq!(normalize_cookie_host("   "), None);
        assert_eq!(normalize_cookie_host("..."), None);
        assert_eq!(normalize_cookie_host("evil.com/path"), None);
        assert_eq!(normalize_cookie_host("bad host"), None);
        assert_eq!(normalize_cookie_host("user@example.com"), None);
        assert_eq!(normalize_cookie_host("user:pass@example.com"), None);
        assert_eq!(normalize_cookie_host("example.com:8080"), None);
        assert_eq!(normalize_cookie_host("example.com:443"), None);
        assert_eq!(normalize_cookie_host("[::1]:443"), None);
        assert_eq!(normalize_cookie_host("::1"), None);
        assert_eq!(normalize_cookie_host("example.com?q=1"), None);
        assert_eq!(normalize_cookie_host("example.com#frag"), None);

        // cookie_domain_matches_host covers exact, leading-dot parent, subdomain, and rejects unrelated hosts.
        assert!(cookie_domain_matches_host("example.com", "example.com"));
        assert!(cookie_domain_matches_host(".example.com", "example.com"));
        assert!(cookie_domain_matches_host(".example.com", "www.example.com"));
        assert!(cookie_domain_matches_host(".example.com", "app.sub.example.com"));
        assert!(cookie_domain_matches_host("sub.example.com", "example.com"));
        assert!(cookie_domain_matches_host(".sub.example.com", "example.com"));
        assert!(!cookie_domain_matches_host("example.com", "sub.example.com"));
        assert!(!cookie_domain_matches_host("evil-example.com", "example.com"));
        assert!(!cookie_domain_matches_host(".evil-example.com", "example.com"));
        assert!(!cookie_domain_matches_host("other.org", "example.com"));
        assert!(!cookie_domain_matches_host("", "example.com"));
        assert!(!cookie_domain_matches_host(".example.com", ""));

        let mut domains = BTreeSet::new();
        domains.insert("example.com".to_string());
        domains.insert("sub.site.org".to_string());
        assert!(should_apply_force_dark_for_url(
            "https://example.com/page",
            &domains
        ));
        assert!(should_apply_force_dark_for_url(
            "https://www.example.com/page",
            &domains
        ));
        assert!(should_apply_force_dark_for_url(
            "http://sub.site.org/",
            &domains
        ));
        assert!(!should_apply_force_dark_for_url(
            "https://other.com/",
            &domains
        ));
        assert!(!should_apply_force_dark_for_url("about:blank", &domains));

        let (tx, _rx) = mpsc::channel();
        let mut mgr = WebViewManager::new(
            AppPaths::from_base(std::env::temp_dir().join("anvil_ux_host_test")),
            false,
            Arc::new(RwLock::new(Arc::new(AdblockService::new_empty()))),
            Arc::new(RwLock::new(Arc::new(BTreeSet::new()))),
            Arc::new(AtomicBool::new(true)),
            tx,
            Arc::new(|| {}),
        );
        assert!(mgr.preferred_color_scheme_dark);
        mgr.set_preferred_color_scheme(false);
        assert!(!mgr.preferred_color_scheme_dark);
        mgr.set_preferred_color_scheme(true);
        assert!(mgr.preferred_color_scheme_dark);

        assert!(!mgr.clear_cookies_for_host(""));
        assert!(!mgr.clear_cookies_for_host("example.com")); // no live tabs

        let mut fd = BTreeSet::new();
        fd.insert("  WWW.DOCS.EXAMPLE.ORG. ".to_string());
        mgr.set_force_dark_domains(fd);
        let stored = mgr
            .adblock_ctx
            .force_dark_domains
            .read()
            .unwrap()
            .clone();
        assert!(stored.contains("docs.example.org"));
        assert!(!stored.contains("www.docs.example.org"));
        assert!(should_apply_force_dark_for_url(
            "https://docs.example.org/guide",
            &stored
        ));
        assert!(should_apply_force_dark_for_url(
            "https://www.docs.example.org/guide",
            &stored
        ));
    }

    #[test]
    fn worker_block_dedup_search_engine_label_and_private_pw_capture_guards() {
        let dedup = Mutex::new(VecDeque::new());
        let t0 = Instant::now();
        assert!(should_count_worker_block(&dedup, "https://ads.test/sw.js", t0));
        assert!(!should_count_worker_block(
            &dedup,
            "https://ads.test/sw.js",
            t0 + Duration::from_millis(50)
        ));
        assert!(should_count_worker_block(
            &dedup,
            "https://ads.test/other.js",
            t0 + Duration::from_millis(50)
        ));
        assert!(should_count_worker_block(
            &dedup,
            "https://ads.test/sw.js",
            t0 + Duration::from_millis(300)
        ));

        let (tx, _rx) = mpsc::channel();
        let mut normal_mgr = WebViewManager::new(
            AppPaths::from_base(std::env::temp_dir().join("anvil_wave1b_normal")),
            false,
            Arc::new(RwLock::new(Arc::new(AdblockService::new_empty()))),
            Arc::new(RwLock::new(Arc::new(BTreeSet::new()))),
            Arc::new(AtomicBool::new(true)),
            tx.clone(),
            Arc::new(|| {}),
        );
        assert_eq!(normal_mgr.search_engine_label.borrow().as_str(), "Google");
        normal_mgr.set_search_engine_label("DuckDuckGo".to_string());
        assert_eq!(normal_mgr.search_engine_label.borrow().as_str(), "DuckDuckGo");
        normal_mgr.set_search_engine_label("   ".to_string());
        assert_eq!(normal_mgr.search_engine_label.borrow().as_str(), "Google");

        assert_eq!(normal_mgr.pw_capture_nonce().len(), 32);
        normal_mgr.set_password_capture_script(Some("console.log('cap');".to_string()));
        assert!(normal_mgr.pw_capture_script.is_some());
        normal_mgr.set_password_capture_script(None);
        assert!(normal_mgr.pw_capture_script.is_none());

        assert!(!normal_mgr.enter_reader_mode(999, "#000", "#111", "#fff", "#aaa", "#09f", "#333"));
        normal_mgr.exit_reader_mode(999);
        normal_mgr.toggle_media_playback(999);
        normal_mgr.request_picture_in_picture(999);

        let mut private_mgr = WebViewManager::new(
            AppPaths::from_base(std::env::temp_dir().join("anvil_wave1b_private")),
            true,
            Arc::new(RwLock::new(Arc::new(AdblockService::new_empty()))),
            Arc::new(RwLock::new(Arc::new(BTreeSet::new()))),
            Arc::new(AtomicBool::new(true)),
            tx,
            Arc::new(|| {}),
        );
        private_mgr.set_password_capture_script(Some("console.log('cap');".to_string()));
        assert!(
            private_mgr.pw_capture_script.is_none(),
            "private mode must strictly never store or install password capture scripts"
        );
    }
}
