use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use windows::Win32::Foundation::{
    HWND, LPARAM, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_MAINWINDOW, DWMSBT_NONE,
    DWMWINDOWATTRIBUTE, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    InvalidateRect, ScreenToClient, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB,
    DIB_RGB_COLORS, HDC, SRCCOPY,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, GetWindowPlacement, IsIconic, IsWindowVisible, IsZoomed, PostMessageW,
    SetWindowPos, GWL_STYLE, HWND_TOP, SHOW_WINDOW_CMD, SWP_NOACTIVATE, SW_SHOWMAXIMIZED,
    WINDOWPLACEMENT, WM_APP, WM_CLOSE, WS_MAXIMIZE, WS_THICKFRAME,
};

use crate::adblock_engine::AdblockService;
use crate::config::{
    canonical_internal_url, is_internal_url, AnimationSpeed, AppPaths, DiskIoWorker, Settings,
    StartupBehavior, TabBarPosition, CRASH_PAGE_URL, DOWNLOADS_PAGE_URL, HISTORY_PAGE_URL,
    HOME_PAGE_URL, SETTINGS_PAGE_URL,
};
use crate::lifecycle::SleepCoordinator;
use crate::memory::{AsyncRamMonitor, RamBreakdown};
use crate::platform::webview::{
    format_screenshot_filename, PermissionDecision, WebViewEvent, WebViewManager,
};
use crate::session::{
    BrowserSession, TabId, TabLifecycleState, WorkspaceId,
};
use crate::storage::{normalize_site_zoom_host, BrowserDb, PreEncryptedCredential};
use crate::theme::{theme_by_id, Color, ThemeId, ThemeTokens};
use crate::ui::anim::ChromeMotionState;
use crate::ui::layout::{
    bookmark_chip_logical_width, bookmark_folder_chip_logical_width,
    compute_active_tab_scroll_target_with_groups, compute_layout_with_options, scale_px,
    ChromeLayout, HitTarget, LayoutOptions, LayoutTabGroup, Rect,
};
use crate::ui::{build_bookmark_bar_slots, BookmarkBarSlot};
use crate::ui::popups::{
    HoverPreviewData,
    PopoverData, PopupAction, PopupHost, PopupKind,
};
use crate::ui::renderer::{
    decode_favicon_pixmap, tab_favicon_slot_px, ChromeRenderState, ChromeRenderer,
    URL_PLACEHOLDER_DISPLAY,
};
use crate::updater::{ReleaseInfo, UpdateEvent};
use crate::url_input::{extract_domain, format_display_url, resolve_omnibox_with_custom};

use super::actions::{
    compute_url_edit_rect, compute_zoom_on_url_change, expand_ctrl_enter_url,
    should_consume_escape, BrowserAction,
};


use super::win32_helpers::*;

pub(super) const TIMER_ID_HOVER_PREVIEW: usize = 2;
pub(super) const TIMER_ID_ANIM: usize = 3;
pub(super) const TIMER_ID_CLIPBOARD_CLEAR: usize = 4;
pub(super) const TIMER_ID_TOAST_HIDE: usize = 5;
pub(super) const TIMER_ID_URL_AUTOCOMPLETE: usize = 6;
pub(super) const TIMER_ID_SHIELD_THROTTLE: usize = 7;
pub(super) const TIMER_ID_SIDEBAR_HOVER_EXPAND: usize = 8;
pub(super) const TIMER_ID_SIDEBAR_HOVER_COLLAPSE: usize = 9;
pub(super) const TIMER_ID_TAB_SWITCHER_CTRL: usize = 10;
pub(super) const TIMER_ID_EXTERNAL_DROP_EXPIRY: usize = 11;
pub(super) const MAINTENANCE_INTERVAL_MS: u32 = 2000;
pub(super) const HOVER_PREVIEW_DELAY_MS: u32 = 80;
pub(super) const SIDEBAR_HOVER_EXPAND_MS: u32 = 120;
pub(super) const SIDEBAR_HOVER_COLLAPSE_MS: u32 = 220;
pub(super) const TAB_SWITCHER_CTRL_POLL_MS: u32 = 40;
pub(super) const EXTERNAL_DROP_EXPIRY_MS: u32 = 3_000;
pub(super) const ANIM_FRAME_MS: u32 = 16;
pub(super) const CLIPBOARD_CLEAR_MS: u32 = 30_000;
pub(super) const TOAST_HIDE_MS: u32 = 4_000;
pub(super) const URL_AUTOCOMPLETE_DEBOUNCE_MS: u32 = 90;
pub(super) const SHIELD_THROTTLE_MS: u32 = 200;
pub(super) const PREVIEW_CAPTURE_COOLDOWN_SECS: u64 = 20;
pub(super) const MAX_DOWNLOAD_SIZE_CACHE: usize = 512;
pub(super) const SESSION_AUTOSAVE_SECS: u64 = 30;
pub(super) const VAULT_UNLOCK_DURATION_SECS: u64 = 300;
pub(super) const HISTORY_PRUNE_MAX_ROWS: usize = 50_000;

pub(super) const WM_APP_WEBVIEW_WAKE: u32 = WM_APP + 1;
pub(super) const WM_APP_URL_SUBMIT: u32 = WM_APP + 2;
pub(super) const WM_APP_URL_CANCEL: u32 = WM_APP + 3;
pub(super) const WM_APP_POPUP_ACTION: u32 = WM_APP + 4;
pub(super) const WM_APP_ADBLOCK_REFRESH_DONE: u32 = WM_APP + 5;
pub(super) const WM_APP_UPDATE_EVENT: u32 = WM_APP + 6;
pub(super) const WM_APP_RAM_UPDATE: u32 = WM_APP + 7;
pub(super) const WM_APP_IMPORT_DONE: u32 = WM_APP + 8;
pub(super) const WM_APP_AUTO_NAV: u32 = WM_APP + 9;
pub(super) const WM_APP_CHROME_ALL_IMPORT_DONE: u32 = WM_APP + 10;
pub(super) const WM_APP_DEFERRED_REPAINT: u32 = WM_APP + 11;
pub(super) const WM_APP_SYNC_WINDOW_STATE: u32 = WM_APP + 12;

pub(super) const EM_GETSEL: u32 = 0x00B0;
pub(super) const EM_SETSEL: u32 = 0x00B1;
pub(super) const EM_REPLACESEL: u32 = 0x00C2;
pub(super) const EN_SETFOCUS: u32 = 0x0100;
pub(super) const EN_CHANGE: u32 = 0x0300;
pub(super) const EN_KILLFOCUS: u32 = 0x0200;
pub(super) const WM_NCPAINT: u32 = 0x0085;
pub(super) const WM_NCACTIVATE: u32 = 0x0086;
pub(super) const WM_NCMOUSEMOVE: u32 = 0x00A0;
pub(super) const WM_NCLBUTTONDOWN: u32 = 0x00A1;
pub(super) const WM_NCLBUTTONUP: u32 = 0x00A2;
pub(super) const WM_NCMOUSELEAVE: u32 = 0x02A2;
pub(super) const WM_MOUSEHWHEEL: u32 = 0x020E;
pub(super) const WM_XBUTTONDOWN: u32 = 0x020B;
pub(super) const WM_APPCOMMAND: u32 = 0x0319;
pub(super) const WM_QUERYENDSESSION: u32 = 0x0011;
pub(super) const WM_ENDSESSION: u32 = 0x0016;
pub(super) const APPCOMMAND_BROWSER_BACKWARD: u32 = 1;
pub(super) const APPCOMMAND_BROWSER_FORWARD: u32 = 2;
pub(super) const APPCOMMAND_BROWSER_REFRESH: u32 = 3;
pub(super) const APPCOMMAND_BROWSER_STOP: u32 = 4;
pub(super) const APPCOMMAND_BROWSER_HOME: u32 = 7;
pub(super) const XBUTTON1: u16 = 0x0001;
pub(super) const XBUTTON2: u16 = 0x0002;
pub(super) const DWM_BORDER_COLOR_ATTR: i32 = 34;
pub(super) const DWM_COLOR_NONE: u32 = 0xFFFF_FFFE;
pub(super) const MAX_CSV_IMPORT_BYTES: u64 = 20 * 1024 * 1024;
pub(super) const MAX_BOOKMARKS_IMPORT_BYTES: u64 = 20 * 1024 * 1024;
pub(super) const MAX_FAVICON_CACHE_BYTES: usize = 1024 * 1024;
pub(super) const MAX_HOME_FAVICON_DATA_URI_CACHE: usize = 256;
pub(super) const ES_AUTOHSCROLL: u32 = 0x0080;
pub(super) const ES_LEFT: u32 = 0x0000;

pub(super) const MIN_WIN_WIDTH_LOGICAL: i32 = 420;
pub(super) const MIN_WIN_HEIGHT_LOGICAL: i32 = 300;
pub(super) const DEFAULT_WIN_WIDTH_LOGICAL: i32 = 1280;
pub(super) const DEFAULT_WIN_HEIGHT_LOGICAL: i32 = 800;
pub(super) const RESIZE_BORDER_LOGICAL: i32 = 6;
pub(super) const TAB_DRAG_THRESHOLD_LOGICAL: i32 = 6;
pub(super) const ZOOM_STEP: f64 = 0.10;
pub(super) const MIN_ZOOM: f64 = 0.25;
pub(super) const MAX_ZOOM: f64 = 5.0;
pub(super) const LOAD_FADE_DURATION_SECS: f32 = 0.18;

#[derive(Debug, Clone, Copy)]
pub(super) struct TabLoadBarState {
    pub(super) progress: f32,
    pub(super) fade_elapsed: Option<f32>,
}


pub(super) struct TabDragState {
    pub(super) tab_id: TabId,
    pub(super) start_x: i32,
    pub(super) start_y: i32,
    pub(super) active: bool,
    pub(super) hover_workspace: Option<WorkspaceId>,
    pub(super) insert_before_idx: Option<usize>,
    pub(super) hover_bookmarks_bar: bool,
    pub(super) hover_bookmark_folder: Option<usize>,
    pub(super) detach_ready: bool,
    pub(super) merge_target_hwnd: Option<HWND>,
    pub(super) merge_hover_last_ping: Option<Instant>,
}

/// Spawns a new independent AnvilBrowser process for a detached tab, optionally positioned
/// at `drop_screen_pos` and handing off full tab state via `detach_tab_file`. Passes `--` before
/// `url` so URLs beginning with `-` can never inject flags.
pub(super) fn spawn_detached_tab_window(
    url: &str,
    is_private: bool,
    drop_screen_pos: Option<(i32, i32)>,
    detach_tab_file: Option<&Path>,
) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let mut cmd = std::process::Command::new(exe);
    if is_private {
        cmd.arg("--private");
    } else {
        cmd.arg("--new-window");
    }
    if let Some((x, y)) = drop_screen_pos {
        cmd.arg("--window-pos").arg(format!("{x},{y}"));
    }
    if let Some(payload_path) = detach_tab_file {
        cmd.arg("--detach-tab-file").arg(payload_path);
    }
    let trimmed = url.trim();
    if !trimmed.is_empty() {
        cmd.arg("--").arg(trimmed);
    }
    cmd.spawn().is_ok()
}

pub(super) struct BookmarkDragState {
    pub(super) slot_idx: usize,
    pub(super) start_x: i32,
    pub(super) ctrl_held: bool,
    pub(super) active: bool,
    pub(super) target_slot_idx: usize,
    pub(super) insert_x: Option<i32>,
    pub(super) hover_folder_idx: Option<usize>,
}

/// Computes `(active_count, known_aggregate_percent, is_indeterminate)` across active downloads.
///
/// Downloads with known `total_bytes > 0` contribute to the aggregate percentage even when
/// another concurrent active download has unknown total size.
pub(crate) fn compute_aggregate_download_progress(
    active_downloads: &[(u64, Option<u64>)],
) -> (usize, Option<u8>, bool) {
    let active_count = active_downloads.len();
    let mut known_received = 0u64;
    let mut known_total = 0u64;
    for &(received, total_opt) in active_downloads {
        if let Some(tot) = total_opt.filter(|&t| t > 0) {
            known_received = known_received.saturating_add(received.min(tot));
            known_total = known_total.saturating_add(tot);
        }
    }
    let pct = known_received
        .saturating_mul(100)
        .checked_div(known_total)
        .map(|p| p.min(100) as u8);
    let indeterminate = active_count > 0 && pct.is_none();
    (active_count, pct, indeterminate)
}

/// Returns `true` when at least one actively running (`status == "in_progress"`) download has
/// unknown total size AND no aggregate determinate percentage is available across active rows.
/// Paused indeterminate downloads return `false` so `TIMER_ID_ANIM` stops cleanly.
pub(crate) fn compute_indeterminate_download_anim(
    rows: &[(bool, &str, u64, Option<u64>)],
) -> bool {
    let running_pairs: Vec<(u64, Option<u64>)> = rows
        .iter()
        .filter(|&&(in_prog, status, _, _)| in_prog && status == "in_progress")
        .map(|&(_, _, recv, tot)| (recv, tot))
        .collect();
    if running_pairs.is_empty() {
        return false;
    }
    let all_active_pairs: Vec<(u64, Option<u64>)> = rows
        .iter()
        .filter(|&&(in_prog, _, _, _)| in_prog)
        .map(|&(_, _, recv, tot)| (recv, tot))
        .collect();
    let (_, aggregate_pct, _) = compute_aggregate_download_progress(&all_active_pairs);
    aggregate_pct.is_none() && compute_aggregate_download_progress(&running_pairs).2
}

/// Reorders top-level `BookmarkBarSlot::Item` slots by moving `from_item_idx` to the insertion
/// gap `insert_before` (`0..=top_level_item_count`) and returns the resulting ordered URLs for
/// `db.reorder_bookmarks_in_group`, or `None` if no move occurs.
pub(crate) fn compute_bookmark_reorder_urls(
    slots: &[BookmarkBarSlot],
    from_item_idx: usize,
    insert_before: usize,
) -> Option<Vec<String>> {
    let mut urls: Vec<String> = slots
        .iter()
        .take_while(|s| matches!(s, BookmarkBarSlot::Item(_)))
        .filter_map(|s| match s {
            BookmarkBarSlot::Item(bm) => Some(bm.url.clone()),
            BookmarkBarSlot::Folder { .. } => None,
        })
        .collect();
    if from_item_idx >= urls.len() || insert_before > urls.len() {
        return None;
    }
    let to_idx = if from_item_idx < insert_before {
        insert_before - 1
    } else {
        insert_before
    };
    if from_item_idx == to_idx {
        return None;
    }
    let moved = urls.remove(from_item_idx);
    urls.insert(to_idx, moved);
    Some(urls)
}

pub(super) enum PendingHover {
    TabPreview(TabId, Rect),
    Tooltip(Rect, String),
}

pub(super) struct DownloadTrack {
    pub(super) tab_id: TabId,
    pub(super) db_row_id: Option<i64>,
    pub(super) filename: String,
    pub(super) dest_path: String,
    pub(super) status: String,
    pub(super) in_progress: bool,
    pub(super) bytes_received: u64,
    pub(super) total_bytes: Option<u64>,
}

pub(super) const MAX_PRIVATE_DOWNLOAD_RECORDS: usize = 6;

pub(super) struct PrivateDownloadRecord {
    pub(super) download_id: u64,
    pub(super) filename: String,
    pub(super) dest_path: String,
    pub(super) status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PendingPermissionUi {
    pub(super) request_id: u64,
    pub(super) tab_id: TabId,
    pub(super) origin: String,
    pub(super) permission: String,
}

pub(super) enum UpdateUiState {
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading {
        info: ReleaseInfo,
        percent: Option<u8>,
    },
    InstalledPortable {
        authenticode_signed: bool,
    },
    Error(String),
}

pub(super) struct PreEncryptedChromeAllResult {
    pub(super) browser_name: &'static str,
    pub(super) profile_name: String,
    pub(super) settings: Option<crate::chrome_import::ImportedChromeSettings>,
    pub(super) bookmarks: Vec<crate::chrome_import::ImportedBookmark>,
    pub(super) preencrypted_credentials: Vec<PreEncryptedCredential>,
    pub(super) v20_protected_count: usize,
    pub(super) failed_count: usize,
    pub(super) warnings: Vec<String>,
}

pub(super) enum AsyncBgJobResult {
    ChromeProfilesScanned(Vec<crate::chrome_import::ChromeProfileDir>),
    BookmarksFileParsed(Result<Vec<crate::chrome_import::ImportedBookmark>, String>),
    ChromeBookmarksAutoImported(
        Result<crate::chrome_import::BookmarksAutoImportOutcome, String>,
    ),
    PasswordsCsvExported(Result<(usize, usize), String>),
    ScreenshotDibReady(Result<Vec<u8>, String>),
    FaviconDecoded {
        tab_id: Option<TabId>,
        expected_url: String,
        pixmap: Option<tiny_skia::Pixmap>,
        invalidated_host: Option<String>,
    },
    SearchSuggestionsReady {
        gen: u64,
        query: String,
        suggestions: Vec<String>,
    },
}

pub(super) enum VaultGatedAction {
    RevealPassword {
        tab_id: TabId,
        id: i64,
    },
    CopyPassword {
        tab_id: Option<TabId>,
        id: i64,
        from_popover: bool,
    },
    ExportPasswordsCsv,
    UpdatePassword {
        id: i64,
        site: String,
        url: String,
        username: String,
        password: Option<String>,
        note: String,
    },
    DeletePassword {
        id: i64,
        from_settings_page: bool,
    },
    ClearAllPasswords {
        from_settings_page: bool,
    },
}

impl Drop for VaultGatedAction {
    fn drop(&mut self) {
        if let VaultGatedAction::UpdatePassword {
            password: Some(ref mut pw),
            ..
        } = self
        {
            zeroize_string(pw);
        }
    }
}

pub(super) struct PendingPasswordSave {
    pub(super) host: String,
    pub(super) url: String,
    pub(super) username: String,
    pub(super) password: String,
    pub(super) existing_id: Option<i64>,
}

impl Drop for PendingPasswordSave {
    fn drop(&mut self) {
        zeroize_string(&mut self.password);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UrlBarEditCommand {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// Pending Win32 focus/visibility calls executed after releasing `RefMut<BrowserApp>`
/// so synchronous `WM_SIZE` / `WM_SETFOCUS` / `WM_KILLFOCUS` never trigger borrow conflicts.
pub(super) enum DeferredWinOp {
    ShowAndFocusUrlEdit {
        rect: Rect,
        initial_text: Option<String>,
        select_all: bool,
    },
    HideUrlEdit {
        focus_webview: Option<TabId>,
    },
    ShowWindow(SHOW_WINDOW_CMD),
    EnterFullscreen {
        style: isize,
        bounds: RECT,
    },
    ExitFullscreen {
        style: Option<isize>,
        placement: Option<WINDOWPLACEMENT>,
    },
    ShowHoverPreview {
        screen_rect: Rect,
        data: HoverPreviewData,
        theme_id: ThemeId,
        dpi_scale: f32,
        below_anchor: bool,
    },
    ShowTooltip {
        screen_rect: Rect,
        text: String,
        theme_id: ThemeId,
        dpi_scale: f32,
    },
    ShowStatusPill {
        viewport_screen_rect: Rect,
        text: String,
        theme_id: ThemeId,
        dpi_scale: f32,
    },
    HideStatusPill,
    ArmHoverTimer,
    CancelHoverTimerAndHide,
    TogglePopover {
        kind: PopupKind,
        screen_rect: Rect,
        data: PopoverData,
        theme_id: ThemeId,
        dpi_scale: f32,
    },
    ShowPopover {
        kind: PopupKind,
        screen_rect: Rect,
        data: PopoverData,
        theme_id: ThemeId,
        dpi_scale: f32,
    },
    RefreshPopover {
        only_kind: Option<PopupKind>,
        data: PopoverData,
        theme_id: ThemeId,
        dpi_scale: f32,
    },
    HidePopover,
    ShowFindBar {
        screen_rect: Rect,
        theme_id: ThemeId,
        dpi_scale: f32,
    },
    ApplyThemeToFindBar {
        theme_id: ThemeId,
        dpi_scale: f32,
    },
    UpdateFindMatchCount {
        current: usize,
        total: usize,
    },
    HideFindBar {
        focus_webview: Option<TabId>,
    },
    HideAllPopups,
    PickCsvAndImport,
    PickBookmarksAndImport,
    ExportBookmarksHtml,
    ExportPasswordsCsv,
    VerifyVaultAndRun(VaultGatedAction),
    PickDownloadDir { reopen_drawer: bool },
    ArmClipboardClearTimer,
    ArmToastTimer,
    CancelToastTimer,
    ArmAutocompleteTimer,
    CancelAutocompleteTimer,
    ArmShieldThrottleTimer,
    ArmSidebarHoverExpandTimer,
    CancelSidebarHoverExpandTimer,
    ArmSidebarHoverCollapseTimer,
    CancelSidebarHoverCollapseTimer,
    ArmTabSwitcherCtrlTimer,
    CancelTabSwitcherCtrlTimer,
    ArmExternalDropExpiryTimer,
    CancelExternalDropExpiryTimer,
    FocusUrlEdit,
    SetUrlEditTextAndFocusEnd(String),
    ConfirmCloseTab(TabId),
    ConfirmDetachDirtyTab {
        tab_id: TabId,
        drop_screen_pos: Option<(i32, i32)>,
    },
    ConfirmMergeDirtyTab {
        tab_id: TabId,
        target_hwnd: HWND,
        drop_screen_pos: Option<(i32, i32)>,
    },
    ConfirmDeleteWorkspace {
        workspace_id: WorkspaceId,
        name: String,
        tab_count: usize,
    },
    OpenDownloadConfirmed {
        path: String,
        warn_dangerous: bool,
    },
    OpenScreenshotFile(String),
    RevealScreenshotFile(String),
    CopyScreenshotImage(String),
    OpenDefaultAppsSettings,
    ShowMessageBox {
        title: String,
        text: String,
        is_error: bool,
    },
    StartAnimTimer,
    StopAnimTimer,
    SetPopupAnimationsEnabled(bool),
    UrlBarEditOp(UrlBarEditCommand),
    DestroyMainWindow,
}

pub(crate) struct BrowserApp {
    pub(super) hwnd: HWND,
    pub(super) url_edit: HWND,
    pub(super) window_alive: Arc<AtomicBool>,
    pub(super) edit_style: Rc<EditStyle>,
    pub(super) paths: AppPaths,
    pub(super) is_private: bool,
    pub(super) is_secondary_window: bool,
    pub(super) settings: Settings,
    pub(super) session: BrowserSession,
    pub(super) recoverable_session: Option<BrowserSession>,
    pub(super) session_dirty: bool,
    pub(super) last_session_save: Instant,
    pub(super) db: Option<BrowserDb>,
    pub(super) db_open_error: Option<String>,
    pub(super) disk_io: DiskIoWorker,
    pub(super) sleep: SleepCoordinator,
    pub(super) adblock_shared: Arc<RwLock<Arc<AdblockService>>>,
    pub(super) adblock_refreshing: bool,
    pub(super) adblock_fail_count: u32,
    pub(super) adblock_backoff_until: Option<Instant>,
    pub(super) adblock_refresh_status: Option<String>,
    pub(super) adblock_refresh_tx:
        mpsc::Sender<(Result<crate::adblock_engine::AdblockRefreshOutcome, String>, Vec<String>)>,
    pub(super) adblock_refresh_rx:
        Receiver<(Result<crate::adblock_engine::AdblockRefreshOutcome, String>, Vec<String>)>,
    pub(super) csv_import_tx: mpsc::Sender<Result<Vec<PreEncryptedCredential>, String>>,
    pub(super) csv_import_rx: Receiver<Result<Vec<PreEncryptedCredential>, String>>,
    pub(super) chrome_all_import_tx: mpsc::Sender<Result<PreEncryptedChromeAllResult, String>>,
    pub(super) chrome_all_import_rx: Receiver<Result<PreEncryptedChromeAllResult, String>>,
    pub(super) chrome_all_importing: bool,
    pub(super) cached_chrome_profiles: Vec<crate::chrome_import::ChromeProfileDir>,
    pub(super) chrome_profile_scan_done: bool,
    pub(super) chrome_profile_scanning: bool,
    pub(super) bg_job_tx: mpsc::Sender<AsyncBgJobResult>,
    pub(super) bg_job_rx: Receiver<AsyncBgJobResult>,
    pub(super) home_favicon_cache:
        RefCell<HashMap<String, (std::time::SystemTime, Option<String>)>>,
    pub(super) download_size_cache: RefCell<HashMap<String, Option<u64>>>,
    pub(super) last_preview_capture: HashMap<TabId, (Instant, String)>,
    pub(super) last_recorded_history: HashMap<TabId, (String, u64)>,
    pub(super) last_shield_paint: Option<Instant>,
    pub(super) shield_paint_pending: bool,
    pub(super) pending_autocomplete_query: Option<String>,
    pub(super) pending_settings_focus_section: Option<(TabId, &'static str)>,
    pub(super) update_state: UpdateUiState,
    pub(super) update_check_silent: bool,
    pub(super) updating_shutdown: bool,
    pub(super) closing_after_merge: bool,
    pub(super) external_tab_drag_hover: bool,
    pub(super) update_tx: mpsc::Sender<UpdateEvent>,
    pub(super) update_rx: Receiver<UpdateEvent>,
    pub(super) update_cancel: Arc<AtomicBool>,
    pub(super) paused_domains_shared: Arc<RwLock<Arc<BTreeSet<String>>>>,
    pub(super) adblock_enabled_shared: Arc<AtomicBool>,
    pub(super) webview_wake_pending: Arc<AtomicBool>,
    pub(super) wake_webview_ui: Arc<dyn Fn() + Send + Sync>,
    pub(super) seen_permissions: HashSet<(String, String)>,
    pub(super) profile_permissions_synced: bool,
    pub(super) webview: WebViewManager,
    pub(super) event_rx: Receiver<WebViewEvent>,
    pub(super) popup_action_rx: Receiver<PopupAction>,
    pub(super) popup_open_flag: Rc<Cell<bool>>,
    pub(super) hover_visible_flag: Rc<Cell<bool>>,
    pub(super) find_visible_flag: Rc<Cell<bool>>,
    pub(super) pending_hover: Option<PendingHover>,
    pub(super) last_popover_kind: Option<PopupKind>,
    pub(super) last_settings_anchor: Rect,
    pub(super) command_palette_query: String,
    pub(super) tab_search_query: String,
    pub(super) suggest_gen: u64,
    pub(super) last_autocomplete_query: String,
    pub(super) last_autocomplete_base_items: Vec<crate::ui::popups::AutocompleteEntry>,
    pub(super) reader_mode_tabs: HashSet<TabId>,
    pub(super) sidebar_hover_open: bool,
    pub(super) sidebar_hover_pending_expand: bool,
    pub(super) sidebar_hover_pending_collapse: bool,
    pub(super) loaded_home_tabs: HashSet<TabId>,
    pub(super) tab_favicons: HashMap<TabId, tiny_skia::Pixmap>,
    pub(super) bookmark_bar_entries: Vec<BookmarkBarSlot>,
    pub(super) domain_favicons: HashMap<String, Option<tiny_skia::Pixmap>>,
    pub(super) cached_password_match_count: usize,
    pub(super) cached_focused_bookmarked: bool,
    pub(super) active_permission_request: Option<PendingPermissionUi>,
    pub(super) pending_permission_queue: VecDeque<PendingPermissionUi>,
    pub(super) password_import_status: Option<String>,
    pub(super) password_search_query: String,
    pub(super) internal_status_msgs: HashMap<&'static str, String>,
    pub(super) last_dl_dom_push: Option<Instant>,
    pub(super) last_dl_popover_push: Option<Instant>,
    pub(super) last_update_dom_push: Option<Instant>,
    pub(super) confirm_clear_passwords_until: Option<Instant>,
    pub(super) vault_unlocked_until: Option<Instant>,
    pub(super) privacy_status: Option<String>,
    pub(super) last_copied_pw_sha256: Option<String>,
    pub(super) clipboard_clear_retries: u8,
    pub(super) pending_password_save: Option<PendingPasswordSave>,
    pub(super) crashed_tab_info: HashMap<TabId, (String, String)>,
    pub(super) tab_status_text: HashMap<TabId, String>,
    pub(super) toast_status: Option<(String, Instant)>,
    pub(super) tab_loading_progress: HashMap<TabId, TabLoadBarState>,
    pub(super) has_any_downloads: bool,
    pub(super) renderer: ChromeRenderer,
    pub(super) layout: ChromeLayout,
    pub(super) client_w: i32,
    pub(super) client_h: i32,
    pub(super) dpi_scale: f32,
    pub(super) tab_scroll_offset: i32,
    pub(super) tab_wheel_accum: i32,
    pub(super) hovered_target: HitTarget,
    pub(super) hovered_preview_tab: Option<TabId>,
    pub(super) hovered_tooltip_target: HitTarget,
    pub(super) tracking_mouse_leave: bool,
    pub(super) tracking_nc_mouse_leave: bool,
    pub(super) win_max_pressed: bool,
    pub(super) glass_backdrop_supported: bool,
    pub(super) glass_active_flag: Rc<Cell<bool>>,
    pub(super) url_edit_active: bool,
    pub(super) url_display: String,
    pub(super) dragging_split: bool,
    pub(super) tab_drag: Option<TabDragState>,
    pub(super) bookmark_drag: Option<BookmarkDragState>,
    pub(super) user_fullscreen: bool,
    pub(super) html_fullscreen: bool,
    pub(super) html_fullscreen_tab: Option<TabId>,
    pub(super) was_maximized: bool,
    pub(super) is_minimized: bool,
    pub(super) saved_placement: Option<WINDOWPLACEMENT>,
    pub(super) saved_style: Option<isize>,
    pub(super) ram_monitor: AsyncRamMonitor,
    pub(super) ram_mb: u64,
    pub(super) ram_breakdown: RamBreakdown,
    pub(super) pending_nav_dir: HashMap<TabId, i8>,
    pub(super) history_desynced_tabs: HashSet<TabId>,
    pub(super) pending_history_jump: HashMap<TabId, usize>,
    pub(super) download_rows: HashMap<u64, DownloadTrack>,
    pub(super) downloads_completed_until: Option<Instant>,
    pub(super) downloads_anim_phase: f32,
    pub(super) private_completed_downloads: VecDeque<PrivateDownloadRecord>,
    pub(super) motion: ChromeMotionState,
    pub(super) anim_timer_running: bool,
    pub(super) last_anim_tick: Instant,
    pub(super) deferred_ops: Vec<DeferredWinOp>,
}

pub(super) struct WindowContext {
    pub(super) main_hwnd: HWND,
    pub(super) url_edit: HWND,
    pub(super) edit_style: Rc<EditStyle>,
    pub(super) popup_host: PopupHost,
    pub(super) glass_active: Rc<Cell<bool>>,
    pub(super) fullscreen_flag: Cell<bool>,
    pub(super) close_confirm_open: Cell<bool>,
    pub(super) modal_depth: Cell<u32>,
    pub(super) pending_update_close: Cell<bool>,
    pub(super) shutting_down: Cell<bool>,
    pub(super) suppress_en_change: Cell<bool>,
    pub(super) pending_url_submit: RefCell<Option<(String, bool, bool)>>,
    pub(super) dpi_scale: Cell<f32>,
    pub(super) webview_wake_pending: Arc<AtomicBool>,
    pub(super) repaint_deferred: Cell<bool>,
    pub(super) window_state_sync_pending: Cell<bool>,
    pub(super) app: RefCell<BrowserApp>,
}


/// Records a history visit in `db` for `tab_id` unless the same fragment-stripped URL was already
/// recorded for this tab within the last 5 seconds (in which case only the title is refreshed so
/// `UrlChanged` + `NavigationCompleted` do not double-count `visit_count`).
pub(super) fn record_history_visit_with_db(
    last_recorded: &mut HashMap<TabId, (String, u64)>,
    db: &BrowserDb,
    tab_id: TabId,
    url: &str,
    title: &str,
    now_ms: u64,
) {
    if extract_domain(url).is_none() {
        return;
    }
    let key = url.split('#').next().unwrap_or(url);
    let is_recent_dup = last_recorded
        .get(&tab_id)
        .is_some_and(|(prev_key, prev_ms)| {
            prev_key == key && now_ms.saturating_sub(*prev_ms) <= 5_000
        });
    if is_recent_dup {
        if !title.trim().is_empty() {
            let _ = db.update_history_title(url, title);
        }
        return;
    }
    let _ = db.add_history(url, title, now_ms as i64);
    last_recorded.insert(tab_id, (key.to_string(), now_ms));
}

impl BrowserApp {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        hwnd: HWND,
        url_edit: HWND,
        window_alive: Arc<AtomicBool>,
        edit_style: Rc<EditStyle>,
        popup_action_rx: Receiver<PopupAction>,
        popup_open_flag: Rc<Cell<bool>>,
        hover_visible_flag: Rc<Cell<bool>>,
        find_visible_flag: Rc<Cell<bool>>,
        paths: AppPaths,
        is_private: bool,
        is_secondary_window: bool,
        dpi_scale: f32,
        client_w: i32,
        client_h: i32,
    ) -> Self {
        let now_ms = now_epoch_ms();
        let mut settings = if !is_private && !is_secondary_window {
            Settings::load_or_detect_first_run(&paths.settings_file())
        } else {
            Settings::load(&paths.settings_file())
        };
        let restore_after_update =
            !is_private && !is_secondary_window && settings.restore_once_after_update;
        if restore_after_update {
            settings.restore_once_after_update = false;
            let _ = settings.save(&paths.settings_file());
        }
        let mut recoverable_session: Option<BrowserSession> = None;
        let (session, db, db_open_error, start_session_dirty) = if is_private {
            (BrowserSession::new_default(now_ms), None, None, false)
        } else if is_secondary_window {
            // Secondary windows (`--new-window` / `Ctrl+N`) start with a clean isolated workspace
            // and never clobber Window 1's active downloads, preview thumbnails, or session.json.
            let mut s = BrowserSession::new_default(now_ms);
            let start_url = match settings.startup_behavior {
                StartupBehavior::OpenHomepage => settings.resolved_homepage_url(),
                _ => settings.resolved_new_tab_url(),
            };
            let focused_id = s.focused_tab_id();
            let def_zoom = settings.default_zoom_factor();
            if let Some(tab) = s.tab_mut(focused_id) {
                tab.url = start_url.clone();
                tab.zoom_factor = def_zoom;
                tab.history = crate::session::NavHistory::new(start_url);
            }
            match BrowserDb::open(&paths.db_file()) {
                Ok(db) => (s, Some(db), None, false),
                Err(err) => (s, None, Some(err.to_string()), false),
            }
        } else {
            if settings.startup_behavior != StartupBehavior::RestoreSession && !restore_after_update
            {
                recoverable_session = BrowserSession::peek_unclean_recovery(&paths.session_file());
            }
            let (loaded_session, dirty_init) = if restore_after_update {
                (
                    BrowserSession::load_cold_start(&paths.session_file(), now_ms)
                        .unwrap_or_else(|_| BrowserSession::new_default(now_ms)),
                    false,
                )
            } else {
                match settings.startup_behavior {
                    StartupBehavior::RestoreSession => (
                        BrowserSession::load_cold_start(&paths.session_file(), now_ms)
                            .unwrap_or_else(|_| BrowserSession::new_default(now_ms)),
                        false,
                    ),
                    StartupBehavior::OpenHomepage => {
                        let start_url = settings.resolved_homepage_url();
                        let s = BrowserSession::load_workspaces_fresh_start_ex(
                            &paths.session_file(),
                            &start_url,
                            settings.default_zoom_factor(),
                            now_ms,
                            !settings.clear_history_on_exit,
                        );
                        let dirty = !s.closed_tabs().is_empty();
                        (s, dirty)
                    }
                    StartupBehavior::OpenNewTab => {
                        let start_url = settings.resolved_new_tab_url();
                        let s = BrowserSession::load_workspaces_fresh_start_ex(
                            &paths.session_file(),
                            &start_url,
                            settings.default_zoom_factor(),
                            now_ms,
                            !settings.clear_history_on_exit,
                        );
                        let dirty = !s.closed_tabs().is_empty();
                        (s, dirty)
                    }
                }
            };
            match BrowserDb::open(&paths.db_file()) {
                Ok(db) => {
                    let _ = db.mark_stale_downloads_interrupted();
                    let _ = db.prune_history(HISTORY_PRUNE_MAX_ROWS);
                    (loaded_session, Some(db), None, dirty_init)
                }
                Err(err) => (loaded_session, None, Some(err.to_string()), dirty_init),
            }
        };
        let has_any_downloads = !is_private
            && db
                .as_ref()
                .and_then(|d| d.list_downloads(1).ok())
                .is_some_and(|v| !v.is_empty());

        if !is_private && !is_secondary_window {
            let live_ids: HashSet<TabId> = session
                .workspaces()
                .iter()
                .flat_map(|w| w.tabs.iter().map(|t| t.id))
                .collect();
            if let Ok(entries) = std::fs::read_dir(paths.previews_dir()) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.is_file() {
                        continue;
                    }
                    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    if let Some(id_str) = name
                        .strip_prefix("tab-")
                        .and_then(|r| r.strip_suffix(".jpg"))
                    {
                        if let Ok(tid) = id_str.parse::<TabId>() {
                            if !live_ids.contains(&tid) {
                                let _ = std::fs::remove_file(&path);
                            }
                        }
                    }
                }
            }
        }

        let adblock = Arc::new(RwLock::new(Arc::new(
            AdblockService::from_cache_with_custom_rules(
                &paths.filters_dir(),
                &settings.custom_adblock_rules,
            ),
        )));
        let paused_domains_shared = Arc::new(RwLock::new(Arc::new(
            settings.adblock_paused_domains.clone(),
        )));
        let adblock_enabled_shared = Arc::new(AtomicBool::new(settings.adblock_enabled));
        let webview_wake_pending = Arc::new(AtomicBool::new(false));
        let (adblock_refresh_tx, adblock_refresh_rx) = mpsc::channel();
        let (csv_import_tx, csv_import_rx) = mpsc::channel();
        let (chrome_all_import_tx, chrome_all_import_rx) = mpsc::channel();
        let (bg_job_tx, bg_job_rx) = mpsc::channel();
        let (update_tx, update_rx) = mpsc::channel();

        let (event_tx, event_rx) = mpsc::channel();
        let raw_hwnd = hwnd.0 as isize;
        let alive_cb = Arc::clone(&window_alive);
        let wake_pending_cb = Arc::clone(&webview_wake_pending);
        let wake_ui: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if alive_cb.load(Ordering::Acquire) && !wake_pending_cb.swap(true, Ordering::SeqCst) {
                let posted = unsafe {
                    PostMessageW(
                        Some(HWND(raw_hwnd as *mut _)),
                        WM_APP_WEBVIEW_WAKE,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
                if posted.is_err() {
                    wake_pending_cb.store(false, Ordering::SeqCst);
                }
            }
        });
        let alive_ram = Arc::clone(&window_alive);
        let ram_monitor = AsyncRamMonitor::new(Arc::new(move || {
            if alive_ram.load(Ordering::Acquire) {
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(raw_hwnd as *mut _)),
                        WM_APP_RAM_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }));

        let webview = WebViewManager::new(
            paths.clone(),
            is_private,
            Arc::clone(&adblock),
            Arc::clone(&paused_domains_shared),
            Arc::clone(&adblock_enabled_shared),
            event_tx,
            Arc::clone(&wake_ui),
        );

        let tab_ids: Vec<TabId> = session.active_workspace().tabs.iter().map(|t| t.id).collect();
        let ws_ids: Vec<_> = session.workspaces().iter().map(|w| w.id).collect();
        let layout_opts = LayoutOptions {
            tab_bar_position: settings.tab_bar_position,
            show_home_button: settings.show_home_button,
            show_ram_pill: settings.show_ram_pill,
            show_workspaces: settings.show_workspaces,
            show_passwords_btn: !is_private,
            show_downloads_btn: has_any_downloads,
            show_game_mode_btn: settings.game_flow_mode,
            show_bookmark_star: !is_private
                && session
                    .tab(session.focused_tab_id())
                    .is_some_and(|t| Self::is_bookmarkable_url(&t.url)),
            is_private,
            show_bookmarks_bar: settings.show_bookmarks_bar && !is_private,
            ..LayoutOptions::default()
        };
        let layout = compute_layout_with_options(
            client_w,
            client_h,
            dpi_scale,
            settings.sidebar_expanded,
            false,
            session.active_workspace().split.map(|s| s.ratio),
            &tab_ids,
            0,
            &ws_ids,
            layout_opts,
        );

        let sidebar_expanded = settings.sidebar_expanded;
        let anim_scale = settings.animation_speed.duration_scale();
        let mut motion = ChromeMotionState::new(sidebar_expanded);
        motion.set_speed_scale(anim_scale);
        let mut app = Self {
            hwnd,
            url_edit,
            window_alive,
            edit_style,
            paths,
            is_private,
            is_secondary_window,
            settings,
            session,
            recoverable_session,
            session_dirty: start_session_dirty,
            last_session_save: Instant::now(),
            db,
            db_open_error,
            disk_io: DiskIoWorker::new(),
            sleep: SleepCoordinator::new(),
            adblock_shared: adblock,
            adblock_refreshing: false,
            adblock_fail_count: 0,
            adblock_backoff_until: None,
            adblock_refresh_status: None,
            adblock_refresh_tx,
            adblock_refresh_rx,
            csv_import_tx,
            csv_import_rx,
            chrome_all_import_tx,
            chrome_all_import_rx,
            chrome_all_importing: false,
            cached_chrome_profiles: Vec::new(),
            chrome_profile_scan_done: false,
            chrome_profile_scanning: false,
            bg_job_tx,
            bg_job_rx,
            home_favicon_cache: RefCell::new(HashMap::new()),
            download_size_cache: RefCell::new(HashMap::new()),
            last_preview_capture: HashMap::new(),
            last_recorded_history: HashMap::new(),
            last_shield_paint: None,
            shield_paint_pending: false,
            pending_autocomplete_query: None,
            pending_settings_focus_section: None,
            update_state: UpdateUiState::Idle,
            update_check_silent: false,
            updating_shutdown: false,
            closing_after_merge: false,
            external_tab_drag_hover: false,
            update_tx,
            update_rx,
            update_cancel: Arc::new(AtomicBool::new(false)),
            paused_domains_shared,
            adblock_enabled_shared,
            webview_wake_pending,
            wake_webview_ui: wake_ui,
            seen_permissions: HashSet::new(),
            profile_permissions_synced: false,
            webview,
            event_rx,
            popup_action_rx,
            popup_open_flag,
            hover_visible_flag,
            find_visible_flag,
            pending_hover: None,
            last_popover_kind: None,
            last_settings_anchor: Rect::ZERO,
            command_palette_query: String::new(),
            tab_search_query: String::new(),
            suggest_gen: 0,
            last_autocomplete_query: String::new(),
            last_autocomplete_base_items: Vec::new(),
            reader_mode_tabs: HashSet::new(),
            sidebar_hover_open: false,
            sidebar_hover_pending_expand: false,
            sidebar_hover_pending_collapse: false,
            loaded_home_tabs: HashSet::new(),
            tab_favicons: HashMap::new(),
            bookmark_bar_entries: Vec::new(),
            domain_favicons: HashMap::new(),
            cached_password_match_count: 0,
            cached_focused_bookmarked: false,
            active_permission_request: None,
            pending_permission_queue: VecDeque::new(),
            password_import_status: None,
            password_search_query: String::new(),
            internal_status_msgs: HashMap::new(),
            last_dl_dom_push: None,
            last_dl_popover_push: None,
            last_update_dom_push: None,
            confirm_clear_passwords_until: None,
            vault_unlocked_until: None,
            privacy_status: None,
            last_copied_pw_sha256: None,
            clipboard_clear_retries: 0,
            pending_password_save: None,
            crashed_tab_info: HashMap::new(),
            tab_status_text: HashMap::new(),
            toast_status: None,
            tab_loading_progress: HashMap::new(),
            has_any_downloads,
            renderer: ChromeRenderer::new(),
            layout,
            client_w,
            client_h,
            dpi_scale,
            tab_scroll_offset: 0,
            tab_wheel_accum: 0,
            hovered_target: HitTarget::None,
            hovered_preview_tab: None,
            hovered_tooltip_target: HitTarget::None,
            tracking_mouse_leave: false,
            tracking_nc_mouse_leave: false,
            win_max_pressed: false,
            glass_backdrop_supported: false,
            glass_active_flag: Rc::new(Cell::new(false)),
            url_edit_active: false,
            url_display: String::new(),
            dragging_split: false,
            tab_drag: None,
            bookmark_drag: None,
            user_fullscreen: false,
            html_fullscreen: false,
            html_fullscreen_tab: None,
            was_maximized: false,
            is_minimized: false,
            saved_placement: None,
            saved_style: None,
            ram_monitor,
            ram_mb: 0,
            ram_breakdown: RamBreakdown::default(),
            pending_nav_dir: HashMap::new(),
            history_desynced_tabs: HashSet::new(),
            pending_history_jump: HashMap::new(),
            download_rows: HashMap::new(),
            downloads_completed_until: None,
            downloads_anim_phase: 0.0,
            private_completed_downloads: VecDeque::new(),
            motion,
            anim_timer_running: false,
            last_anim_tick: Instant::now(),
            deferred_ops: Vec::new(),
        };
        app.sync_url_display();
        app.refresh_password_match_cache();
        app.reload_bookmark_bar_entries();
        app.recompute_chrome_layout_only();
        app.load_cached_favicons_for_active_workspace();
        app.sync_active_tab_indicator_target(false);
        app.ram_monitor.request(vec![std::process::id()]);
        app
    }

    pub(super) fn layout_options(&self) -> LayoutOptions {
        let sidebar_width_override_logical = if self.motion.sidebar_progress.is_active() {
            Some(self.motion.sidebar_width_logical())
        } else {
            None
        };
        let focused_id = self.session.focused_tab_id();
        let focused_tab = self.session.tab(focused_id);
        let zoom_pct = focused_tab
            .map(|t| (t.zoom_factor * 100.0).round() as u16)
            .unwrap_or(self.settings.default_zoom_percent);
        let url_security_pill_width_logical = if self.url_edit_active {
            0
        } else if let Some(tab) = focused_tab {
            if tab.tls_valid == Some(false) {
                76
            } else if super::app_popups::is_insecure_non_loopback_http(&tab.url) {
                56
            } else {
                0
            }
        } else {
            0
        };
        let active_dl = self.download_rows.values().any(|d| d.in_progress);
        let ws = self.session.active_workspace();
        let tabs = &ws.tabs;
        let mut audio_tab_ids = Vec::new();
        let mut pinned_tab_ids = Vec::new();
        let mut tab_group_memberships = Vec::new();
        for t in tabs {
            if t.playing_audio || t.muted {
                audio_tab_ids.push(t.id);
            }
            if t.pinned {
                pinned_tab_ids.push(t.id);
            }
            if let Some(gid) = t.group_id {
                if !t.pinned {
                    tab_group_memberships.push((t.id, gid));
                }
            }
        }
        let tab_groups: Vec<LayoutTabGroup> = ws
            .groups
            .iter()
            .map(|g| {
                let tab_count = tabs
                    .iter()
                    .filter(|t| t.group_id == Some(g.id) && !t.pinned)
                    .count();
                LayoutTabGroup {
                    id: g.id,
                    name: g.name.clone(),
                    collapsed: g.collapsed,
                    tab_count,
                }
            })
            .collect();
        let show_media_hub = self
            .session
            .workspaces()
            .iter()
            .flat_map(|w| w.tabs.iter())
            .any(|t| t.playing_audio || t.muted);
        let show_bookmarks_bar = self.settings.show_bookmarks_bar && !self.is_private;
        let bookmark_bar_widths_logical = if show_bookmarks_bar {
            self.bookmark_bar_entries
                .iter()
                .map(|slot| match slot {
                    BookmarkBarSlot::Item(bm) => {
                        let label = if !bm.title.trim().is_empty() {
                            bm.title.trim()
                        } else {
                            bm.url.trim()
                        };
                        bookmark_chip_logical_width(label)
                    }
                    BookmarkBarSlot::Folder { group_name, .. } => {
                        bookmark_folder_chip_logical_width(group_name)
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        LayoutOptions {
            tab_bar_position: self.settings.tab_bar_position,
            show_home_button: self.settings.show_home_button,
            show_ram_pill: self.settings.show_ram_pill,
            show_workspaces: self.settings.show_workspaces,
            show_passwords_btn: !self.is_private,
            show_zoom_pill: zoom_pct != self.settings.default_zoom_percent,
            show_downloads_btn: active_dl || self.has_any_downloads,
            show_media_hub,
            show_game_mode_btn: self.settings.game_flow_mode,
            show_bookmark_star: self.focused_shows_bookmark_star(),
            show_reader_btn: self.focused_shows_reader_btn(),
            url_security_pill_width_logical,
            is_private: self.is_private,
            show_bookmarks_bar,
            bookmark_bar_widths_logical,
            audio_tab_ids,
            pinned_tab_ids,
            tab_groups,
            tab_group_memberships,
            sidebar_width_override_logical,
        }
    }

    pub(super) fn effective_sidebar_expanded(&self) -> bool {
        self.settings.sidebar_expanded
            || (self.settings.tab_bar_position == TabBarPosition::Left
                && self.settings.sidebar_hover_expand
                && !self.is_fullscreen()
                && self.sidebar_hover_open)
    }

    pub(super) fn focused_shows_reader_btn(&self) -> bool {
        self.session
            .tab(self.session.focused_tab_id())
            .is_some_and(|t| Self::is_bookmarkable_url(&t.url))
    }

    pub(super) fn apply_reader_mode_to_tab(&self, tab_id: TabId) -> bool {
        let theme = self.theme();
        let fallback = if theme.is_dark {
            Color::hex(0x000000)
        } else {
            Color::hex(0xFFFFFF)
        };
        let bg = theme.bg.opaque_over(fallback);
        let surface = theme.surface.opaque_over(bg);
        let fg = theme.fg.opaque_over(bg);
        let muted = theme.muted_fg.opaque_over(bg);
        let accent = theme.accent.opaque_over(bg);
        let border = theme.border.opaque_over(surface);
        self.webview.enter_reader_mode(
            tab_id,
            &bg.to_hex_rgb(),
            &surface.to_hex_rgb(),
            &fg.to_hex_rgb(),
            &muted.to_hex_rgb(),
            &accent.to_hex_rgb(),
            &border.to_hex_rgb(),
        )
    }

    pub(super) fn toggle_reader_mode(&mut self) {
        let focused = self.session.focused_tab_id();
        let is_web = self
            .session
            .tab(focused)
            .is_some_and(|t| Self::is_bookmarkable_url(&t.url));
        if !is_web {
            return;
        }
        if self.reader_mode_tabs.remove(&focused) {
            self.webview.exit_reader_mode(focused);
            self.show_toast("Okuyucu modu kapatıldı");
        } else if self.apply_reader_mode_to_tab(focused) {
            self.reader_mode_tabs.insert(focused);
            self.show_toast("Okuyucu modu açıldı");
        }
        self.invalidate_rect(self.layout.url_box);
    }

    pub(super) fn set_last_popover_kind(&mut self, kind: Option<PopupKind>) {
        if matches!(
            self.last_popover_kind,
            Some(PopupKind::SavePasswordPopover(_))
        ) && !matches!(kind, Some(PopupKind::SavePasswordPopover(_)))
        {
            self.pending_password_save = None;
        }
        if matches!(self.last_popover_kind, Some(PopupKind::TabSwitcher { .. }))
            && !matches!(kind, Some(PopupKind::TabSwitcher { .. }))
        {
            self.deferred_ops
                .push(DeferredWinOp::CancelTabSwitcherCtrlTimer);
        }
        self.last_popover_kind = kind;
    }

    pub(super) fn maybe_arm_sidebar_hover_collapse_from_cursor(&mut self) {
        if !self.sidebar_hover_open
            || self.settings.sidebar_expanded
            || self.settings.tab_bar_position != TabBarPosition::Left
            || !self.settings.sidebar_hover_expand
            || self.tab_drag.is_some()
            || self.has_sidebar_anchored_context_menu()
        {
            return;
        }
        let mut pt = windows::Win32::Foundation::POINT::default();
        let outside = if unsafe {
            windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok()
                && windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut pt).as_bool()
        } {
            self.layout.left_rail.is_empty() || !self.layout.left_rail.contains(pt.x, pt.y)
        } else {
            true
        };
        if outside && !self.sidebar_hover_pending_collapse {
            self.sidebar_hover_pending_collapse = true;
            self.deferred_ops
                .push(DeferredWinOp::ArmSidebarHoverCollapseTimer);
        }
    }

    pub(super) fn has_sidebar_anchored_context_menu(&self) -> bool {
        self.popup_open_flag.get()
            && matches!(
                self.last_popover_kind,
                Some(
                    PopupKind::TabContextMenu(_)
                        | PopupKind::TabGroupContextMenu { .. }
                        | PopupKind::WorkspaceContextMenu { .. }
                )
            )
    }

    pub(super) fn cancel_sidebar_hover_timers(&mut self) {
        if self.sidebar_hover_pending_expand {
            self.sidebar_hover_pending_expand = false;
            self.deferred_ops
                .push(DeferredWinOp::CancelSidebarHoverExpandTimer);
        }
        if self.sidebar_hover_pending_collapse {
            self.sidebar_hover_pending_collapse = false;
            self.deferred_ops
                .push(DeferredWinOp::CancelSidebarHoverCollapseTimer);
        }
    }

    pub(super) fn on_sidebar_hover_expand_timer(&mut self) {
        self.sidebar_hover_pending_expand = false;
        if self.settings.tab_bar_position != TabBarPosition::Left
            || self.settings.sidebar_expanded
            || !self.settings.sidebar_hover_expand
            || self.is_fullscreen()
        {
            return;
        }
        if !self.sidebar_hover_open {
            self.sidebar_hover_open = true;
            self.motion
                .sidebar_progress
                .set_target(1.0, ChromeMotionState::SIDEBAR_DURATION_SECS);
            self.ensure_anim_timer();
            self.sync_layout_and_views();
            self.invalidate();
        }
    }

    pub(super) fn on_sidebar_hover_collapse_timer(&mut self) {
        self.sidebar_hover_pending_collapse = false;
        if self.tab_drag.is_some() || self.has_sidebar_anchored_context_menu() {
            return;
        }
        if self.sidebar_hover_open {
            self.sidebar_hover_open = false;
            if !self.settings.sidebar_expanded
                && self.settings.tab_bar_position == TabBarPosition::Left
            {
                self.motion
                    .sidebar_progress
                    .set_target(0.0, ChromeMotionState::SIDEBAR_DURATION_SECS);
                self.ensure_anim_timer();
                self.sync_layout_and_views();
                self.invalidate();
            }
        }
    }

    pub(super) fn popup_animations_enabled(&self) -> bool {
        !self.settings.game_flow_mode && self.settings.animation_speed != AnimationSpeed::Off
    }

    pub(super) fn is_loading_animating(&self) -> bool {
        if !self.popup_animations_enabled() {
            return false;
        }
        let focused_id = self.session.focused_tab_id();
        let Some(lb) = self.tab_loading_progress.get(&focused_id) else {
            return false;
        };
        if lb.fade_elapsed.is_some() {
            return true;
        }
        self.session
            .tab(focused_id)
            .is_some_and(|t| t.is_loading)
            && lb.progress < 0.879
    }

    pub(super) fn ensure_active_tab_scrolled_into_view(&mut self) {
        if self.layout.max_tab_scroll <= 0 || self.layout.tab_list_clip.is_empty() {
            return;
        }
        let focused_id = self.session.focused_tab_id();
        let ws = self.session.active_workspace();
        let tab_ids: Vec<TabId> = ws.tabs.iter().map(|t| t.id).collect();
        let pinned_ids: Vec<TabId> = ws
            .tabs
            .iter()
            .filter(|t| t.pinned)
            .map(|t| t.id)
            .collect();
        let tab_groups: Vec<LayoutTabGroup> = ws
            .groups
            .iter()
            .map(|g| {
                let tab_count = ws
                    .tabs
                    .iter()
                    .filter(|t| t.group_id == Some(g.id) && !t.pinned)
                    .count();
                LayoutTabGroup {
                    id: g.id,
                    name: g.name.clone(),
                    collapsed: g.collapsed,
                    tab_count,
                }
            })
            .collect();
        let tab_group_memberships: Vec<(TabId, u64)> = ws
            .tabs
            .iter()
            .filter_map(|t| (!t.pinned).then_some(t.group_id).flatten().map(|gid| (t.id, gid)))
            .collect();
        let next = compute_active_tab_scroll_target_with_groups(
            &self.layout,
            &tab_ids,
            &pinned_ids,
            &tab_groups,
            &tab_group_memberships,
            focused_id,
            self.tab_scroll_offset,
            self.dpi_scale,
        );
        if next != self.tab_scroll_offset {
            self.tab_scroll_offset = next;
            self.motion.tab_scroll.snap(next as f32);
            self.sync_layout_and_views();
        }
    }

    pub(super) fn has_indeterminate_downloads(&self) -> bool {
        let rows: Vec<(bool, &str, u64, Option<u64>)> = self
            .download_rows
            .values()
            .map(|d| (d.in_progress, d.status.as_str(), d.bytes_received, d.total_bytes))
            .collect();
        compute_indeterminate_download_anim(&rows)
    }

    pub(super) fn is_downloads_animating(&self) -> bool {
        let completed_active = self
            .downloads_completed_until
            .is_some_and(|until| Instant::now() < until);
        if !self.popup_animations_enabled() {
            return completed_active;
        }
        self.has_indeterminate_downloads() || completed_active
    }

    pub(super) fn ensure_anim_timer(&mut self) {
        if self.is_minimized {
            if self.anim_timer_running {
                self.anim_timer_running = false;
                self.deferred_ops.push(DeferredWinOp::StopAnimTimer);
            }
            return;
        }
        if !self.popup_animations_enabled() {
            let prev_scroll = self.tab_scroll_offset;
            self.motion.snap_all();
            self.tab_loading_progress
                .retain(|_, lb| lb.fade_elapsed.is_none());
            let next_scroll = self.motion.tab_scroll.value().round() as i32;
            if next_scroll != prev_scroll {
                self.tab_scroll_offset = next_scroll;
                self.sync_layout_and_views();
            }
            if !self.is_downloads_animating() && self.anim_timer_running {
                self.anim_timer_running = false;
                self.deferred_ops.push(DeferredWinOp::StopAnimTimer);
            } else if self.is_downloads_animating() && !self.anim_timer_running {
                self.anim_timer_running = true;
                self.last_anim_tick = Instant::now();
                self.deferred_ops.push(DeferredWinOp::StartAnimTimer);
            }
            return;
        }
        if (self.motion.is_animating()
            || self.is_loading_animating()
            || self.is_downloads_animating())
            && !self.anim_timer_running
        {
            self.anim_timer_running = true;
            self.last_anim_tick = Instant::now();
            self.deferred_ops.push(DeferredWinOp::StartAnimTimer);
        }
    }

    pub(super) fn reset_find_match_count_if_visible(&mut self) {
        if self.find_visible_flag.get() {
            self.deferred_ops.push(DeferredWinOp::UpdateFindMatchCount {
                current: 0,
                total: 0,
            });
        }
    }

    pub(super) fn clear_find_highlights_if_open(&mut self, tab_id: TabId) {
        if self.find_visible_flag.get()
            && self
                .session
                .tab(tab_id)
                .is_some_and(|t| t.lifecycle != TabLifecycleState::Sleeping)
        {
            self.webview.execute_script(
                tab_id,
                crate::platform::webview::build_clear_find_highlights_js(),
            );
        }
    }

    pub(crate) fn exit_html_fullscreen_if_tab_hidden(&mut self) {
        if self.html_fullscreen {
            let still_visible = self
                .html_fullscreen_tab
                .is_some_and(|tid| self.session.visible_tab_ids().contains(&tid));
            if !still_visible {
                if let Some(tid) = self.html_fullscreen_tab {
                    self.webview.exit_fullscreen(tid);
                }
                let user_fs = self.user_fullscreen;
                self.set_fullscreen_state(user_fs, false);
            }
        }
    }

    pub(super) fn sync_webview_search_engine_label(&mut self) {
        let label = super::internal_bridge::search_engine_display_label(
            self.settings.search_engine,
            self.settings.custom_search_url.as_deref(),
        );
        self.webview.set_search_engine_label(label);
    }

    pub(super) fn sync_webview_password_capture_script(&mut self) {
        let script = if !self.is_private && self.settings.password_autosave_enabled {
            Some(crate::passwords::build_password_capture_doc_created_js(
                self.webview.pw_capture_nonce(),
            ))
        } else {
            None
        };
        self.webview.set_password_capture_script(script);
    }

    pub(super) fn sync_active_tab_indicator_target(&mut self, animate: bool) {
        let focused_id = self.session.focused_tab_id();
        let Some((_, tab_r, _)) = self
            .layout
            .tab_rects
            .iter()
            .find(|(id, r, _)| *id == focused_id && !r.is_empty())
        else {
            return;
        };
        let target = if self.layout.is_top_tabs {
            tab_r.x as f32 + tab_r.w as f32 * 0.5
        } else {
            tab_r.y as f32 + tab_r.h as f32 * 0.5
        };
        if animate {
            self.motion
                .set_active_tab_target(target, ChromeMotionState::ACTIVE_TAB_DURATION_SECS);
            self.ensure_anim_timer();
        } else {
            self.motion.snap_active_tab_pos(target);
        }
    }

    pub(super) fn on_anim_timer(&mut self) {
        if self.is_minimized || unsafe { IsIconic(self.hwnd).as_bool() } {
            if self.anim_timer_running {
                self.anim_timer_running = false;
                self.deferred_ops.push(DeferredWinOp::StopAnimTimer);
            }
            return;
        }
        let now = Instant::now();
        let mut dl_btn_dirty = false;
        if let Some(until) = self.downloads_completed_until {
            if now >= until {
                self.downloads_completed_until = None;
                dl_btn_dirty = true;
            }
        }
        if !self.popup_animations_enabled() {
            self.motion.snap_all();
            self.tab_loading_progress
                .retain(|_, lb| lb.fade_elapsed.is_none());
            if dl_btn_dirty {
                self.invalidate_rect(self.layout.downloads_btn);
            }
            if !self.is_downloads_animating() && self.anim_timer_running {
                self.anim_timer_running = false;
                self.deferred_ops.push(DeferredWinOp::StopAnimTimer);
            }
            return;
        }
        let dt = now
            .saturating_duration_since(self.last_anim_tick)
            .as_secs_f32()
            .clamp(0.001, 0.05);
        self.last_anim_tick = now;

        if self.has_indeterminate_downloads() {
            self.downloads_anim_phase = (self.downloads_anim_phase + dt * 1.15).rem_euclid(1.0);
            dl_btn_dirty = true;
        }

        let step = self.motion.step(dt);
        if step.scroll_changed {
            self.tab_scroll_offset = self.motion.tab_scroll.value().round() as i32;
        }
        if step.sidebar_changed {
            self.sync_layout_and_views();
            if step.scroll_changed {
                self.sync_active_tab_indicator_target(false);
            }
        } else if step.scroll_changed {
            // F7: Recompute chrome tab strip layout ONLY during tab scroll without touching WebView2.
            self.recompute_chrome_layout_only();
            self.sync_active_tab_indicator_target(false);
        }

        let mut load_changed = false;
        let focused_id = self.session.focused_tab_id();
        let focused_loading = self.session.tab(focused_id).is_some_and(|t| t.is_loading);
        let mut remove_load_entry = false;
        if let Some(lb) = self.tab_loading_progress.get_mut(&focused_id) {
            if let Some(ref mut fade) = lb.fade_elapsed {
                *fade += dt;
                load_changed = true;
                if *fade >= LOAD_FADE_DURATION_SECS {
                    remove_load_entry = true;
                }
            } else if focused_loading {
                let remaining = (0.88 - lb.progress).max(0.0);
                if remaining > 0.001 {
                    lb.progress = (lb.progress + remaining * (1.0 - (-1.45 * dt).exp())).min(0.88);
                    load_changed = true;
                } else if lb.progress < 0.88 {
                    lb.progress = 0.88;
                }
            } else {
                remove_load_entry = true;
                load_changed = true;
            }
        }
        if remove_load_entry {
            self.tab_loading_progress.remove(&focused_id);
        }

        if step.sidebar_changed {
            self.invalidate();
        } else if step.changed || load_changed || dl_btn_dirty {
            if !step.changed && !load_changed && dl_btn_dirty {
                self.invalidate_rect(self.layout.downloads_btn);
            } else if !step.changed && load_changed {
                // F1: Only loading progress animated -> invalidate ONLY the bottom loading strip of top_bar.
                let tb = self.layout.top_bar;
                if !tb.is_empty() {
                    let bar_h = scale_px(2, self.dpi_scale).max(2);
                    let glow_h = (bar_h + scale_px(2, self.dpi_scale)).min(tb.h);
                    self.invalidate_rect(Rect::new(tb.x, tb.bottom() - glow_h, tb.w, glow_h));
                }
                if dl_btn_dirty {
                    self.invalidate_rect(self.layout.downloads_btn);
                }
            } else {
                let tab_strip = if self.layout.is_top_tabs {
                    self.layout.top_tab_strip
                } else {
                    self.layout.left_rail
                };
                if step.scroll_changed || step.tab_changed || step.pulse_changed {
                    self.invalidate_rect(tab_strip);
                }
                if step.url_changed || load_changed {
                    self.invalidate_rect(self.layout.top_bar);
                } else if dl_btn_dirty {
                    self.invalidate_rect(self.layout.downloads_btn);
                }
                if step.hover_changed {
                    self.invalidate_for_hit_target(self.hovered_target);
                }
            }
        }
        if !self.motion.is_animating()
            && !self.is_loading_animating()
            && !self.is_downloads_animating()
        {
            self.anim_timer_running = false;
            self.deferred_ops.push(DeferredWinOp::StopAnimTimer);
        }
    }

    pub(super) fn is_bookmarkable_url(url: &str) -> bool {
        let trimmed = url.trim();
        (trimmed
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
            || trimmed
                .get(..8)
                .is_some_and(|p| p.eq_ignore_ascii_case("https://")))
            && extract_domain(trimmed).is_some()
    }

    pub(super) fn focused_shows_bookmark_star(&self) -> bool {
        !self.is_private
            && self
                .session
                .tab(self.session.focused_tab_id())
                .is_some_and(|t| Self::is_bookmarkable_url(&t.url))
    }

    pub(super) fn refresh_bookmark_star_state(&mut self) {
        if self.is_private {
            self.cached_focused_bookmarked = false;
            return;
        }
        let focused_url = self
            .session
            .tab(self.session.focused_tab_id())
            .map(|t| t.url.clone())
            .unwrap_or_default();
        self.cached_focused_bookmarked = Self::is_bookmarkable_url(&focused_url)
            && self
                .db
                .as_ref()
                .and_then(|db| db.is_bookmarked(&focused_url).ok())
                .unwrap_or(false);
    }

    pub(super) fn reload_bookmark_bar_entries(&mut self) {
        self.refresh_bookmark_star_state();
        if self.is_private || !self.settings.show_bookmarks_bar {
            self.bookmark_bar_entries.clear();
            return;
        }
        let raw_entries = self
            .db
            .as_ref()
            .and_then(|db| db.list_bookmarks().ok())
            .unwrap_or_default();
        let next_slots = build_bookmark_bar_slots(&raw_entries);
        let entries_changed = next_slots != self.bookmark_bar_entries;
        self.bookmark_bar_entries = next_slots;
        self.queue_bookmark_bar_favicon_decodes();
        if entries_changed && !self.layout.bookmarks_bar.is_empty() {
            self.recompute_chrome_layout_only();
        }
    }

    pub(super) fn queue_bookmark_bar_favicon_decodes(&mut self) {
        if self.is_private || !self.settings.show_bookmarks_bar {
            return;
        }
        let slot_px = scale_px(14, self.dpi_scale).max(12) as u32;
        let fav_dir = self.paths.favicons_dir();
        let mut to_decode: Vec<(String, PathBuf)> = Vec::new();
        for slot in self.bookmark_bar_entries.iter().take(40) {
            let BookmarkBarSlot::Item(bm) = slot else {
                continue;
            };
            let Some(domain) = extract_domain(&bm.url) else {
                continue;
            };
            let key = domain.to_ascii_lowercase();
            if self.domain_favicons.contains_key(&key) {
                continue;
            }
            if self.domain_favicons.len() >= 128 {
                self.domain_favicons.clear();
            }
            // Pre-insert None as a negative/in-flight cache entry so repeated calls never re-queue disk I/O.
            self.domain_favicons.insert(key.clone(), None);
            let path = favicon_cache_path(&fav_dir, &key);
            to_decode.push((key, path));
        }
        if to_decode.is_empty() {
            return;
        }
        let tx = self.bg_job_tx.clone();
        let wake = Arc::clone(&self.wake_webview_ui);
        self.disk_io.run_task(move || {
            let mut decoded_any = false;
            for (key, path) in to_decode {
                let pm = std::fs::read(&path)
                    .ok()
                    .filter(|b| !b.is_empty() && b.len() <= MAX_FAVICON_CACHE_BYTES)
                    .and_then(|bytes| decode_favicon_pixmap(&bytes, slot_px));
                if pm.is_some() {
                    decoded_any = true;
                    let _ = tx.send(AsyncBgJobResult::FaviconDecoded {
                        tab_id: None,
                        expected_url: String::new(),
                        pixmap: pm,
                        invalidated_host: Some(key),
                    });
                }
            }
            if decoded_any {
                wake();
            }
        });
    }

    pub(super) fn toggle_bookmarks_bar(&mut self) {
        if self.is_private {
            return;
        }
        self.settings.show_bookmarks_bar = !self.settings.show_bookmarks_bar;
        self.save_settings_if_normal();
        self.reload_bookmark_bar_entries();
        self.sync_layout_and_views();
        self.invalidate();
        self.refresh_settings_popover();
        self.patch_open_settings_tabs(serde_json::json!({
            "toggles": { "show_bookmarks_bar": self.settings.show_bookmarks_bar },
        }));
    }

    pub(super) fn refresh_password_match_cache(&mut self) {
        if self.is_private {
            self.cached_password_match_count = 0;
            return;
        }
        let focused_url = self
            .session
            .tab(self.session.focused_tab_id())
            .map(|t| t.url.clone())
            .unwrap_or_default();
        self.cached_password_match_count = self
            .db
            .as_ref()
            .and_then(|db| db.find_passwords_for_url(&focused_url).ok())
            .map(|rows| rows.len())
            .unwrap_or(0);
    }

    pub(super) fn load_tab_favicon_from_cache(&mut self, tab_id: TabId, url: &str) {
        if self.is_private || url == HOME_PAGE_URL || url == "about:blank" {
            self.tab_favicons.remove(&tab_id);
            return;
        }
        let Some(host) = extract_domain(url) else {
            self.tab_favicons.remove(&tab_id);
            return;
        };
        let path = favicon_cache_path(&self.paths.favicons_dir(), &host);
        let Ok(bytes) = std::fs::read(&path) else {
            self.tab_favicons.remove(&tab_id);
            return;
        };
        if bytes.is_empty() || bytes.len() > MAX_FAVICON_CACHE_BYTES {
            self.tab_favicons.remove(&tab_id);
            return;
        }
        let icon_px = tab_favicon_slot_px(self.dpi_scale);
        if let Some(pm) = decode_favicon_pixmap(&bytes, icon_px) {
            self.tab_favicons.insert(tab_id, pm);
        } else {
            self.tab_favicons.remove(&tab_id);
        }
    }

    pub(super) fn load_cached_favicons_for_active_workspace(&mut self) {
        let pairs: Vec<(TabId, String)> = self
            .session
            .active_workspace()
            .tabs
            .iter()
            .map(|t| (t.id, t.url.clone()))
            .collect();
        for (tid, url) in pairs {
            self.load_tab_favicon_from_cache(tid, &url);
        }
    }


    pub(super) fn resolve_zoom_for_url(&self, url: &str) -> f64 {
        let default_zoom = self.settings.default_zoom_factor();
        if self.is_private {
            return default_zoom;
        }
        let Some(host) = normalize_site_zoom_host(url) else {
            return default_zoom;
        };
        self.db
            .as_ref()
            .and_then(|db| db.get_site_zoom(&host))
            .unwrap_or(default_zoom)
    }

    pub(super) fn apply_site_zoom_if_host_changed(
        &mut self,
        tab_id: TabId,
        old_url: &str,
        new_url: &str,
    ) -> bool {
        let Some(current_zoom) = self.session.tab(tab_id).map(|t| t.zoom_factor) else {
            return false;
        };
        let default_zoom = self.settings.default_zoom_factor();
        let db_ref = if self.is_private {
            None
        } else {
            self.db.as_ref()
        };
        let next = compute_zoom_on_url_change(
            old_url,
            new_url,
            current_zoom,
            default_zoom,
            |host| db_ref.and_then(|db| db.get_site_zoom(host)),
        );
        if let Some(zoom) = next {
            if let Some(tab) = self.session.tab_mut(tab_id) {
                tab.zoom_factor = zoom;
            }
            self.webview.set_zoom(tab_id, zoom);
            if tab_id == self.session.focused_tab_id() {
                self.sync_layout_and_views();
            }
            true
        } else {
            false
        }
    }

    pub(super) fn navigate_tab(&mut self, tab_id: TabId, target_url: &str) {
        let trimmed = target_url.trim();
        if trimmed.is_empty() {
            return;
        }
        self.session_dirty = true;
        self.reader_mode_tabs.remove(&tab_id);
        self.pending_nav_dir.remove(&tab_id);
        self.pending_history_jump.remove(&tab_id);
        let internal_route = canonical_internal_url(trimmed);
        let title = if let Some(route) = internal_route {
            Self::internal_page_title(route).to_string()
        } else {
            String::new()
        };
        let final_url = internal_route.unwrap_or(trimmed);
        let old_url = self
            .session
            .tab(tab_id)
            .map(|t| t.url.clone())
            .unwrap_or_default();
        if let Some(tab) = self.session.tab_mut(tab_id) {
            tab.crashed = false;
            tab.tls_valid = None;
            tab.form_dirty = false;
        }
        let prev_star = self.focused_shows_bookmark_star();
        self.session.record_navigation(tab_id, final_url, title);
        let _ = self.apply_site_zoom_if_host_changed(tab_id, &old_url, final_url);
        if let Some(route) = internal_route {
            if route == SETTINGS_PAGE_URL || route == crate::config::PASSWORDS_PAGE_URL {
                self.trigger_chrome_profile_scan_if_needed(false);
            }
            self.tab_favicons.remove(&tab_id);
            self.loaded_home_tabs.remove(&tab_id);
            let woke = self.wake_tab_if_sleeping(tab_id);
            if !woke {
                let html = self.render_internal_page(route, tab_id);
                self.webview.navigate_to_html(tab_id, &html);
                self.loaded_home_tabs.insert(tab_id);
            }
        } else {
            self.crashed_tab_info.remove(&tab_id);
            self.loaded_home_tabs.remove(&tab_id);
            self.load_tab_favicon_from_cache(tab_id, final_url);
            if !self.wake_tab_if_sleeping(tab_id) {
                self.webview.navigate(tab_id, final_url);
            }
        }
        if tab_id == self.session.focused_tab_id() {
            self.reset_find_match_count_if_visible();
        }
        self.sync_url_display();
        self.refresh_password_match_cache();
        self.refresh_bookmark_star_state();
        if prev_star != self.focused_shows_bookmark_star() {
            self.sync_layout_and_views();
        }
        self.invalidate();
    }

    pub(super) fn is_fullscreen(&self) -> bool {
        self.user_fullscreen || self.html_fullscreen
    }

    pub(super) fn theme(&self) -> &'static ThemeTokens {
        theme_by_id(self.settings.theme)
    }

    pub(super) fn should_consume_escape(&self) -> bool {
        should_consume_escape(
            self.url_edit_active,
            self.user_fullscreen,
            self.popup_open_flag.get() || self.find_visible_flag.get(),
        )
    }

    pub(super) fn preview_path_for(&self, tab_id: TabId) -> Option<PathBuf> {
        if self.is_private {
            None
        } else {
            Some(self.paths.previews_dir().join(format!("tab-{tab_id}.jpg")))
        }
    }

    pub(super) fn is_vault_unlocked(&self) -> bool {
        self.vault_unlocked_until
            .is_some_and(|until| Instant::now() < until)
    }

    pub(super) fn mark_vault_unlocked(&mut self) {
        self.vault_unlocked_until =
            Some(Instant::now() + std::time::Duration::from_secs(VAULT_UNLOCK_DURATION_SECS));
    }

    pub(super) fn push_password_feedback(
        &mut self,
        tab_id: Option<TabId>,
        id: i64,
        ok: bool,
        msg: &str,
    ) {
        self.internal_status_msgs
            .insert(crate::config::PASSWORDS_PAGE_URL, msg.to_string());
        self.show_toast(msg.to_string());
        if let Some(tid) = tab_id {
            let on_pw = self
                .session
                .tab(tid)
                .and_then(|t| canonical_internal_url(&t.url))
                == Some(crate::config::PASSWORDS_PAGE_URL);
            if on_pw {
                let json_msg = serde_json::to_string(msg)
                    .unwrap_or_else(|_| "\"İşlem tamamlanamadı.\"".to_string())
                    .replace("</", "<\\/")
                    .replace('\u{2028}', "\\u2028")
                    .replace('\u{2029}', "\\u2029");
                let ok_js = if ok { "true" } else { "false" };
                let js = format!(
                    "window.__anvilPasswordFeedback&&window.__anvilPasswordFeedback({id},{ok_js},{json_msg});"
                );
                self.webview.execute_script(tid, &js);
            }
        }
    }

    pub(super) fn execute_vault_gated_action(&mut self, action: VaultGatedAction) {
        if self.is_private {
            return;
        }
        match action {
            VaultGatedAction::RevealPassword { tab_id, id } => {
                let on_passwords_route = self
                    .session
                    .tab(tab_id)
                    .and_then(|t| canonical_internal_url(&t.url))
                    == Some(crate::config::PASSWORDS_PAGE_URL);
                if !on_passwords_route {
                    return;
                }
                let Some(ref db) = self.db else {
                    self.push_password_feedback(
                        Some(tab_id),
                        id,
                        false,
                        "Veritabanı kullanılamıyor.",
                    );
                    return;
                };
                match db.get_password_by_id(id) {
                    Ok(Some(rec)) => match crate::passwords::decrypt_password(&rec.password_blob) {
                        Ok(mut plain) => {
                            let mut json_pw = serde_json::to_string(&plain)
                                .unwrap_or_else(|_| "\"\"".to_string())
                                .replace("</", "<\\/")
                                .replace('\u{2028}', "\\u2028")
                                .replace('\u{2029}', "\\u2029");
                            let mut js = format!(
                                "window.__anvilRevealPassword&&window.__anvilRevealPassword({id},{json_pw});"
                            );
                            if self
                                .session
                                .tab(tab_id)
                                .and_then(|t| canonical_internal_url(&t.url))
                                == Some(crate::config::PASSWORDS_PAGE_URL)
                            {
                                self.webview.execute_script(tab_id, &js);
                            }
                            zeroize_string(&mut js);
                            zeroize_string(&mut json_pw);
                            zeroize_string(&mut plain);
                        }
                        Err(err) => {
                            self.push_password_feedback(
                                Some(tab_id),
                                id,
                                false,
                                &format!("Şifre çözülemedi: {err}"),
                            );
                        }
                    },
                    Ok(None) => {
                        self.push_password_feedback(
                            Some(tab_id),
                            id,
                            false,
                            "Şifre kaydı bulunamadı.",
                        );
                    }
                    Err(err) => {
                        self.push_password_feedback(
                            Some(tab_id),
                            id,
                            false,
                            &format!("Şifre okunamadı: {err}"),
                        );
                    }
                }
            }
            VaultGatedAction::CopyPassword {
                tab_id,
                id,
                from_popover,
            } => {
                let rec_res = if from_popover {
                    let focused = self.session.focused_tab_id();
                    let current_url = self
                        .session
                        .tab(focused)
                        .map(|t| t.url.clone())
                        .unwrap_or_default();
                    self.db.as_ref().map(|db| {
                        db.find_passwords_for_url(&current_url)
                            .map(|rows| rows.into_iter().find(|r| r.id == id))
                    })
                } else {
                    self.db.as_ref().map(|db| db.get_password_by_id(id))
                };
                match rec_res {
                    Some(Ok(Some(rec))) => match crate::passwords::decrypt_password(&rec.password_blob) {
                        Ok(mut plain) => {
                            if copy_text_to_clipboard_sensitive(self.hwnd, &plain) {
                                self.last_copied_pw_sha256 =
                                    Some(crate::updater::sha256_hex(plain.as_bytes()));
                                self.clipboard_clear_retries = 0;
                                self.deferred_ops.push(DeferredWinOp::ArmClipboardClearTimer);
                                self.push_password_feedback(
                                    tab_id,
                                    id,
                                    true,
                                    "Şifre panoya kopyalandı (30 sn sonra temizlenir).",
                                );
                            } else {
                                self.push_password_feedback(
                                    tab_id,
                                    id,
                                    false,
                                    "Şifre panoya kopyalanamadı.",
                                );
                            }
                            zeroize_string(&mut plain);
                        }
                        Err(err) => {
                            self.push_password_feedback(
                                tab_id,
                                id,
                                false,
                                &format!("Şifre çözülemedi: {err}"),
                            );
                        }
                    },
                    Some(Ok(None)) => {
                        self.push_password_feedback(
                            tab_id,
                            id,
                            false,
                            "Şifre kaydı bulunamadı.",
                        );
                    }
                    Some(Err(err)) => {
                        self.push_password_feedback(
                            tab_id,
                            id,
                            false,
                            &format!("Şifre okunamadı: {err}"),
                        );
                    }
                    None => {
                        self.push_password_feedback(
                            tab_id,
                            id,
                            false,
                            "Veritabanı kullanılamıyor.",
                        );
                    }
                }
                if from_popover {
                    self.refresh_passwords_popover();
                }
            }
            VaultGatedAction::ExportPasswordsCsv => {
                self.deferred_ops.push(DeferredWinOp::ExportPasswordsCsv);
            }
            VaultGatedAction::UpdatePassword {
                id,
                ref site,
                ref url,
                ref username,
                ref password,
                ref note,
            } => {
                let now_ms = now_epoch_ms();
                self.password_import_status = None;
                let (msg, is_err) = if let Some(ref db) = self.db {
                    match db.update_password_by_id(
                        id,
                        site,
                        url,
                        username,
                        password.as_deref(),
                        note,
                        now_ms as i64,
                    ) {
                        Ok(true) => ("Şifre güncellendi.".to_string(), false),
                        Ok(false) => ("Güncellenecek şifre bulunamadı.".to_string(), true),
                        Err(err) => (format!("Güncelleme hatası: {err}"), true),
                    }
                } else {
                    ("Veritabanı kullanılamıyor.".to_string(), true)
                };
                self.internal_status_msgs
                    .insert(crate::config::PASSWORDS_PAGE_URL, msg.clone());
                self.refresh_password_match_cache();
                self.patch_open_passwords_tabs(Some((&msg, is_err)));
            }
            VaultGatedAction::DeletePassword {
                id,
                from_settings_page,
            } => {
                self.confirm_clear_passwords_until = None;
                self.password_import_status = None;
                let (msg, is_err, deleted) = if let Some(ref db) = self.db {
                    match db.delete_password(id) {
                        Ok(true) => ("Şifre silindi.".to_string(), false, true),
                        Ok(false) => ("Silinecek şifre bulunamadı.".to_string(), true, false),
                        Err(err) => (format!("Silme hatası: {err}"), true, false),
                    }
                } else {
                    ("Veritabanı kullanılamıyor.".to_string(), true, false)
                };
                self.internal_status_msgs
                    .insert(crate::config::PASSWORDS_PAGE_URL, msg.clone());
                self.refresh_password_match_cache();
                self.invalidate();
                if deleted {
                    self.remove_password_row_in_open_tabs(
                        id,
                        from_settings_page.then_some((msg.as_str(), is_err)),
                    );
                } else if from_settings_page {
                    self.patch_open_passwords_tabs(Some((&msg, is_err)));
                }
                self.refresh_settings_popover();
            }
            VaultGatedAction::ClearAllPasswords { from_settings_page } => {
                self.confirm_clear_passwords_until = None;
                self.password_import_status = None;
                if let Some(ref db) = self.db {
                    match db.clear_passwords() {
                        Ok(n) => {
                            let msg = format!("{n} kayıtlı şifre silindi.");
                            if from_settings_page {
                                self.internal_status_msgs
                                    .insert(crate::config::PASSWORDS_PAGE_URL, msg);
                            } else {
                                self.password_import_status = Some(msg);
                                self.internal_status_msgs
                                    .remove(crate::config::PASSWORDS_PAGE_URL);
                            }
                        }
                        Err(err) => {
                            let msg = format!("Silme hatası: {err}");
                            if from_settings_page {
                                self.internal_status_msgs
                                    .insert(crate::config::PASSWORDS_PAGE_URL, msg);
                            } else {
                                self.password_import_status = Some(msg);
                            }
                        }
                    }
                }
                self.refresh_password_match_cache();
                self.invalidate();
                self.refresh_open_internal_tabs(Some(crate::config::PASSWORDS_PAGE_URL));
                self.refresh_settings_popover();
            }
        }
    }

    pub(super) fn notify_vault_auth_failure(&mut self, action: &VaultGatedAction, msg: &str) {
        match action {
            VaultGatedAction::RevealPassword { tab_id, id } => {
                self.push_password_feedback(Some(*tab_id), *id, false, msg);
            }
            VaultGatedAction::CopyPassword { tab_id, id, .. } => {
                self.push_password_feedback(*tab_id, *id, false, msg);
            }
            VaultGatedAction::ExportPasswordsCsv => {
                self.internal_status_msgs
                    .insert(crate::config::PASSWORDS_PAGE_URL, msg.to_string());
                self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                    title: "Kimlik Doğrulama Gerekli".to_string(),
                    text: msg.to_string(),
                    is_error: false,
                });
            }
            VaultGatedAction::UpdatePassword { .. }
            | VaultGatedAction::DeletePassword {
                from_settings_page: true,
                ..
            }
            | VaultGatedAction::ClearAllPasswords {
                from_settings_page: true,
            } => {
                self.internal_status_msgs
                    .insert(crate::config::PASSWORDS_PAGE_URL, msg.to_string());
                self.show_toast(msg.to_string());
                self.patch_open_passwords_tabs(Some((msg, true)));
            }
            VaultGatedAction::DeletePassword {
                from_settings_page: false,
                ..
            }
            | VaultGatedAction::ClearAllPasswords {
                from_settings_page: false,
            } => {
                self.password_import_status = Some(msg.to_string());
                self.show_toast(msg.to_string());
                self.refresh_settings_popover();
            }
        }
    }

    pub(super) fn clear_disk_caches_best_effort(&self) {
        for dir in [self.paths.favicons_dir(), self.paths.previews_dir()] {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file() {
                        let _ = std::fs::remove_file(&path);
                    }
                }
            }
        }
    }

    pub(super) fn focus_active_webview_if_unobscured(&mut self) {
        if !self.url_edit_active
            && !self.popup_open_flag.get()
            && !self.find_visible_flag.get()
        {
            let focused_id = self.session.focused_tab_id();
            self.webview.focus_tab(focused_id);
        }
    }

    pub(super) fn focused_webview_rect(&self) -> Rect {
        if self.html_fullscreen {
            return self.layout.canvas_outer;
        }
        match self.session.active_workspace().split {
            Some(split) if split.focused == crate::session::SplitPane::Right => {
                self.layout.secondary_webview.unwrap_or(self.layout.primary_webview)
            }
            _ => self.layout.primary_webview,
        }
    }

    pub(super) fn init_webview_and_initial_tabs(&mut self) {
        let theme = self.theme();
        let bg = opaque_theme_bg(theme);
        self.webview.set_default_background_color(bg.r, bg.g, bg.b);
        self.webview.set_preferred_color_scheme(theme.is_dark);
        if self.is_private {
            self.webview.apply_autofill_settings(false, false);
        } else {
            self.webview.apply_autofill_settings(
                self.settings.password_autosave_enabled,
                self.settings.general_autofill_enabled,
            );
            for (origin, perms) in &self.settings.site_permissions {
                for (perm, &allow) in perms {
                    self.webview.set_site_permission(origin, perm, Some(allow));
                }
            }
        }
        self.webview
            .set_force_dark_domains(self.settings.force_dark_domains.clone());
        self.sync_webview_search_engine_label();
        self.sync_webview_password_capture_script();
        self.webview.set_download_dir(
            self.settings
                .download_dir
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from),
        );
        self.webview
            .set_gpu_acceleration(self.settings.gpu_acceleration);
        let _ = self.webview.init_environment();
        self.ensure_visible_tabs_mounted();
    }

    pub(super) fn apply_launch_urls(&mut self, urls: &[String]) {
        if urls.is_empty() {
            return;
        }
        let first_tab = self.session.focused_tab_id();
        let reset_initial_history = (self.is_secondary_window || self.is_private)
            && self
                .session
                .tab(first_tab)
                .is_some_and(|t| t.history.entries.len() <= 1);
        self.navigate_tab(first_tab, &urls[0]);
        if reset_initial_history {
            if let Some(tab) = self.session.tab_mut(first_tab) {
                let final_url = tab.url.clone();
                tab.history = crate::session::NavHistory::new(final_url);
            }
            self.invalidate_rect(self.layout.top_bar);
        }
        for url in &urls[1..] {
            self.open_new_tab(url.clone());
        }
    }

    pub(super) fn apply_transferred_tab_on_startup(
        &mut self,
        payload: crate::single_instance::TransferredTabPayload,
    ) {
        let first_tab = self.session.focused_tab_id();
        if !self.session.apply_transferred_tab_to(first_tab, &payload) {
            return;
        }
        if let Some(tab) = self.session.tab_mut(first_tab) {
            if payload.title.trim().is_empty() {
                if let Some(route) = canonical_internal_url(&tab.url) {
                    tab.title = Self::internal_page_title(route).to_string();
                }
            }
            if tab.history.entries.len() > 1 {
                self.history_desynced_tabs.insert(first_tab);
            }
        }
        if let Some(url) = self.session.tab(first_tab).map(|t| t.url.clone()) {
            if !is_internal_url(&url) {
                self.load_tab_favicon_from_cache(first_tab, &url);
            }
        }
        self.sync_layout_and_views();
        self.sync_active_tab_indicator_target(false);
        self.sync_url_display();
        self.refresh_password_match_cache();
        self.refresh_bookmark_star_state();
        self.invalidate();
    }

    pub(super) fn accept_merged_tab(
        &mut self,
        payload: crate::single_instance::TransferredTabPayload,
    ) {
        self.external_tab_drag_hover = false;
        self.deferred_ops
            .push(DeferredWinOp::CancelExternalDropExpiryTimer);
        self.dismiss_tab_scoped_popovers();

        let insert_index = if payload.screen_x != i32::MIN && payload.screen_y != i32::MIN {
            let mut pt = POINT {
                x: payload.screen_x,
                y: payload.screen_y,
            };
            if unsafe { ScreenToClient(self.hwnd, &mut pt).as_bool() } {
                let is_top = self.layout.is_top_tabs;
                self.layout
                    .tab_rects
                    .iter()
                    .find(|(_, r, _)| !r.is_empty() && r.contains(pt.x, pt.y))
                    .and_then(|&(target_tid, rect, _)| {
                        let pos = self
                            .session
                            .active_workspace()
                            .tabs
                            .iter()
                            .position(|t| t.id == target_tid)?;
                        let after_half = if is_top {
                            pt.x >= rect.x + rect.w / 2
                        } else {
                            pt.y >= rect.y + rect.h / 2
                        };
                        Some(if after_half { pos + 1 } else { pos })
                    })
            } else {
                None
            }
        } else {
            None
        };

        let now_ms = now_epoch_ms();
        let old_visible = self.session.visible_tab_ids();
        self.capture_visible_previews(&old_visible);
        let new_id = self
            .session
            .insert_transferred_tab(&payload, insert_index, now_ms);
        if let Some(tab) = self.session.tab_mut(new_id) {
            if payload.title.trim().is_empty() {
                if let Some(route) = canonical_internal_url(&tab.url) {
                    tab.title = Self::internal_page_title(route).to_string();
                }
            }
            if tab.history.entries.len() > 1 {
                self.history_desynced_tabs.insert(new_id);
            }
        }
        self.session_dirty = true;
        self.loaded_home_tabs.remove(&new_id);
        if let Some(url) = self.session.tab(new_id).map(|t| t.url.clone()) {
            if !is_internal_url(&url) {
                self.load_tab_favicon_from_cache(new_id, &url);
            }
        }
        let new_visible = self.session.visible_tab_ids();
        for prev_id in old_visible {
            if !new_visible.contains(&prev_id) {
                self.webview.set_tab_visible(prev_id, false, true);
            }
        }
        self.exit_html_fullscreen_if_tab_hidden();
        self.sync_layout_and_views();
        self.ensure_active_tab_scrolled_into_view();
        self.motion.trigger_tab_switch_pulse();
        self.ensure_anim_timer();
        self.sync_active_tab_indicator_target(true);
        self.ensure_visible_tabs_mounted();
        self.reset_find_match_count_if_visible();
        self.sync_url_display();
        self.refresh_password_match_cache();
        self.refresh_bookmark_star_state();
        self.sync_status_pill();
        self.flush_session_if_primary();
        self.show_toast("Sekme bu pencereye birleştirildi");
        self.focus_active_webview_if_unobscured();
        self.invalidate();
    }

    pub(super) fn recompute_chrome_layout_only(&mut self) {
        let ws = self.session.active_workspace();
        let tab_ids: Vec<TabId> = ws.tabs.iter().map(|t| t.id).collect();
        let ws_ids: Vec<_> = self.session.workspaces().iter().map(|w| w.id).collect();
        let split_ratio = if self.html_fullscreen {
            None
        } else {
            ws.split.map(|s| s.ratio)
        };
        let fullscreen = self.is_fullscreen();
        let sidebar_exp = self.effective_sidebar_expanded();
        let opts = self.layout_options();

        let probe = compute_layout_with_options(
            self.client_w,
            self.client_h,
            self.dpi_scale,
            sidebar_exp,
            fullscreen,
            split_ratio,
            &tab_ids,
            self.tab_scroll_offset,
            &ws_ids,
            opts.clone(),
        );
        let clamped_scroll = self.tab_scroll_offset.clamp(0, probe.max_tab_scroll);
        let scroll_changed = clamped_scroll != self.tab_scroll_offset;
        self.tab_scroll_offset = clamped_scroll;
        if !self.motion.tab_scroll.is_active() {
            self.motion.tab_scroll.snap(clamped_scroll as f32);
        }
        self.layout = if scroll_changed {
            compute_layout_with_options(
                self.client_w,
                self.client_h,
                self.dpi_scale,
                sidebar_exp,
                fullscreen,
                split_ratio,
                &tab_ids,
                clamped_scroll,
                &ws_ids,
                opts,
            )
        } else {
            probe
        };
    }

    pub(super) fn sync_layout_and_views(&mut self) {
        self.recompute_chrome_layout_only();

        self.apply_webview_bounds_for_active_workspace();
        if self.url_edit_active {
            let edit_rect = compute_url_edit_rect(
                self.layout.url_box,
                self.dpi_scale,
                self.is_private,
                self.focused_shows_bookmark_star(),
                self.focused_shows_reader_btn(),
            );
            if edit_rect.is_empty() {
                self.url_edit_active = false;
                self.deferred_ops.push(DeferredWinOp::HideUrlEdit {
                    focus_webview: None,
                });
            } else {
                unsafe {
                    let _ = SetWindowPos(
                        self.url_edit,
                        Some(HWND_TOP),
                        edit_rect.x,
                        edit_rect.y,
                        edit_rect.w,
                        edit_rect.h,
                        SWP_NOACTIVATE,
                    );
                }
            }
        }
    }

    pub(super) fn viewport_corner_radius_px(&self) -> i32 {
        if self.is_fullscreen() {
            0
        } else {
            (self.theme().canvas_radius * self.dpi_scale)
                .round()
                .max(0.0) as i32
        }
    }

    pub(super) fn apply_webview_bounds_for_active_workspace(&mut self) {
        if self.is_minimized || self.client_w <= 0 || self.client_h <= 0 {
            return;
        }
        let corner_r = self.viewport_corner_radius_px();
        self.webview
            .set_defer_corner_rgn(self.motion.sidebar_progress.is_active());
        self.webview.set_viewport_corner_radius(corner_r);
        let ws = self.session.active_workspace();
        if let Some(split) = ws.split {
            if self.html_fullscreen {
                let fs_tab = self
                    .html_fullscreen_tab
                    .filter(|&tid| tid == split.left || tid == split.right)
                    .unwrap_or_else(|| self.session.focused_tab_id());
                let other_tab = if fs_tab == split.left {
                    split.right
                } else {
                    split.left
                };
                self.webview.set_tab_visible(other_tab, false, false);
                self.webview
                    .set_tab_bounds(fs_tab, self.layout.primary_webview);
                self.webview.set_tab_visible(fs_tab, true, false);
            } else {
                self.webview
                    .set_tab_bounds(split.left, self.layout.primary_webview);
                if let Some(secondary) = self.layout.secondary_webview {
                    self.webview.set_tab_bounds(split.right, secondary);
                }
            }
        } else {
            self.webview
                .set_tab_bounds(ws.active_tab, self.layout.primary_webview);
        }
    }

    pub(super) fn ensure_visible_tabs_mounted(&mut self) {
        let parent = self.hwnd.0 as isize;
        let visible_pairs: Vec<(TabId, Rect)> = match self.session.active_workspace().split {
            Some(split) if self.html_fullscreen => {
                let fs_tab = self
                    .html_fullscreen_tab
                    .filter(|&tid| tid == split.left || tid == split.right)
                    .unwrap_or_else(|| self.session.focused_tab_id());
                vec![(fs_tab, self.layout.primary_webview)]
            }
            Some(split) => {
                let mut pairs = vec![(split.left, self.layout.primary_webview)];
                if let Some(sec) = self.layout.secondary_webview {
                    pairs.push((split.right, sec));
                }
                pairs
            }
            None => vec![(
                self.session.active_workspace().active_tab,
                self.layout.primary_webview,
            )],
        };
        for (tab_id, bounds) in visible_pairs {
            if let Some(tab_info) = self.session.tab(tab_id).map(|t| {
                (
                    t.url.clone(),
                    t.scroll_y,
                    t.zoom_factor,
                    t.muted,
                    t.lifecycle == TabLifecycleState::Sleeping,
                )
            }) {
                let (url, scroll_y, mut zoom, muted, was_sleeping) = tab_info;
                if was_sleeping {
                    if !self.is_private {
                        let default_zoom = self.settings.default_zoom_factor();
                        if let Some(host) = normalize_site_zoom_host(&url) {
                            let target_zoom = self
                                .db
                                .as_ref()
                                .and_then(|db| db.get_site_zoom(&host))
                                .unwrap_or(default_zoom);
                            if (target_zoom - zoom).abs() >= 0.005 {
                                zoom = target_zoom;
                                if let Some(t) = self.session.tab_mut(tab_id) {
                                    t.zoom_factor = zoom;
                                }
                            }
                        }
                    }
                    self.loaded_home_tabs.remove(&tab_id);
                }
                self.webview.create_or_wake_tab(
                    parent,
                    tab_id,
                    url.clone(),
                    bounds,
                    scroll_y,
                    zoom,
                    muted,
                );
                if let Some(route) = canonical_internal_url(&url) {
                    if route == SETTINGS_PAGE_URL || route == crate::config::PASSWORDS_PAGE_URL {
                        self.trigger_chrome_profile_scan_if_needed(false);
                    }
                    if !self.loaded_home_tabs.contains(&tab_id) {
                        let html = self.render_internal_page(route, tab_id);
                        self.webview.navigate_to_html(tab_id, &html);
                        self.loaded_home_tabs.insert(tab_id);
                    }
                }
                self.webview.set_tab_visible(tab_id, true, false);
            }
        }
    }

    pub(super) fn capture_visible_previews(&mut self, tab_ids: &[TabId]) {
        if self.is_private
            || !self.settings.hover_preview_enabled
            || self.settings.game_flow_mode
        {
            return;
        }
        let now = Instant::now();
        let cooldown = std::time::Duration::from_secs(PREVIEW_CAPTURE_COOLDOWN_SECS);
        for &tab_id in tab_ids {
            let Some(tab_url) = self
                .session
                .tab(tab_id)
                .filter(|t| t.lifecycle != TabLifecycleState::Sleeping)
                .map(|t| t.url.clone())
            else {
                continue;
            };
            if let Some((last_ts, last_url)) = self.last_preview_capture.get(&tab_id) {
                if *last_url == tab_url && now.saturating_duration_since(*last_ts) < cooldown {
                    continue;
                }
            }
            if let Some(out) = self.preview_path_for(tab_id) {
                self.last_preview_capture.insert(tab_id, (now, tab_url));
                self.webview.capture_preview_only(tab_id, out);
            }
        }
    }

    pub(super) fn wake_tab_if_sleeping(&mut self, tab_id: TabId) -> bool {
        let is_sleeping = self
            .session
            .tab(tab_id)
            .is_some_and(|t| t.lifecycle == TabLifecycleState::Sleeping);
        if is_sleeping {
            self.ensure_visible_tabs_mounted();
            true
        } else {
            false
        }
    }

    pub(super) fn sync_url_display(&mut self) {
        let focused_id = self.session.focused_tab_id();
        if let Some(tab) = self.session.tab(focused_id) {
            self.url_display = if tab.url == HOME_PAGE_URL || tab.url == "about:blank" {
                URL_PLACEHOLDER_DISPLAY.to_string()
            } else {
                format_display_url(&tab.url)
            };
        } else {
            self.url_display.clear();
        }
    }

    pub(super) fn invalidate(&self) {
        if self.is_minimized {
            return;
        }
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    pub(super) fn invalidate_rect(&self, rect: Rect) {
        if self.is_minimized || rect.is_empty() {
            return;
        }
        let rc = RECT {
            left: rect.x,
            top: rect.y,
            right: rect.right(),
            bottom: rect.bottom(),
        };
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), Some(&rc), false);
        }
    }

    pub(super) fn invalidate_for_hit_target(&self, target: HitTarget) {
        match target {
            HitTarget::Tab(_)
            | HitTarget::TabClose(_)
            | HitTarget::TabMute(_)
            | HitTarget::TabGroupHeader(_)
            | HitTarget::NewTab => {
                let strip = if self.layout.is_top_tabs {
                    self.layout.top_tab_strip
                } else {
                    self.layout.left_rail
                };
                self.invalidate_rect(strip);
            }
            HitTarget::Workspace(_) | HitTarget::Settings => {
                if self.layout.is_top_tabs {
                    self.invalidate_rect(self.layout.top_bar);
                } else {
                    self.invalidate_rect(self.layout.left_rail);
                }
            }
            HitTarget::WinMin | HitTarget::WinMax | HitTarget::WinClose => {
                if self.layout.is_top_tabs {
                    self.invalidate_rect(self.layout.top_tab_strip);
                } else {
                    self.invalidate_rect(self.layout.top_bar);
                }
            }
            HitTarget::SplitDivider => {
                if let Some(div) = self.layout.split_divider {
                    self.invalidate_rect(div);
                }
            }
            HitTarget::SplitHeaderLeft | HitTarget::SplitCloseLeft | HitTarget::SplitSwap => {
                self.invalidate_rect(self.layout.split_left_header);
            }
            HitTarget::SplitHeaderRight | HitTarget::SplitCloseRight => {
                self.invalidate_rect(self.layout.split_right_header);
            }
            HitTarget::BookmarkBarItem(_) | HitTarget::BookmarkBarOverflow => {
                self.invalidate_rect(self.layout.bookmarks_bar);
            }
            HitTarget::None | HitTarget::DragArea => {}
            _ => {
                self.invalidate_rect(self.layout.top_bar);
            }
        }
    }

    pub(super) fn cached_download_file_size(&self, path: &str) -> Option<u64> {
        if path.is_empty() || is_unc_or_network_path(path) {
            return None;
        }
        if let Some(&cached) = self.download_size_cache.borrow().get(path) {
            return cached;
        }
        let size = std::fs::metadata(path).ok().map(|m| m.len());
        let mut cache = self.download_size_cache.borrow_mut();
        if cache.len() >= MAX_DOWNLOAD_SIZE_CACHE {
            cache.clear();
        }
        cache.insert(path.to_string(), size);
        size
    }

    pub(super) fn paint(&mut self, hdc: HDC, rc_paint: RECT) {
        let w = self.client_w.max(0) as u32;
        let h = self.client_h.max(0) as u32;
        if w == 0 || h == 0 {
            return;
        }

        let x1 = rc_paint.left.clamp(0, w as i32);
        let y1 = rc_paint.top.clamp(0, h as i32);
        let x2 = rc_paint.right.clamp(0, w as i32);
        let y2 = rc_paint.bottom.clamp(0, h as i32);
        let dirty = if x2 > x1 && y2 > y1 {
            Rect::new(x1, y1, x2 - x1, y2 - y1)
        } else {
            Rect::new(0, 0, w as i32, h as i32)
        };

        let focused_id = self.session.focused_tab_id();
        let focused_tab = self.session.tab(focused_id);
        let (
            is_https,
            is_insecure_http,
            shield_count,
            adblock_paused_on_site,
            can_go_back,
            can_go_forward,
            is_loading,
            tls_error,
            zoom_percent,
        ) = if let Some(tab) = focused_tab {
            (
                tab.url
                    .get(..8)
                    .is_some_and(|p| p.eq_ignore_ascii_case("https://")),
                super::app_popups::is_insecure_non_loopback_http(&tab.url),
                tab.blocked_count,
                AdblockService::is_page_paused(
                    &tab.url,
                    &self.settings.adblock_paused_domains,
                ),
                tab.history.can_go_back(),
                tab.history.can_go_forward(),
                tab.is_loading,
                tab.tls_valid == Some(false),
                (tab.zoom_factor * 100.0).round().clamp(25.0, 500.0) as u16,
            )
        } else {
            (
                false,
                false,
                0,
                false,
                false,
                false,
                false,
                false,
                self.settings.default_zoom_percent,
            )
        };
        let (loading_progress, loading_bar_alpha) =
            if let Some(lb) = self.tab_loading_progress.get(&focused_id) {
                let alpha = match lb.fade_elapsed {
                    Some(elapsed) => (1.0 - elapsed / LOAD_FADE_DURATION_SECS).clamp(0.0, 1.0),
                    None => 1.0,
                };
                (lb.progress, alpha)
            } else if is_loading {
                (0.12, 1.0)
            } else {
                (0.0, 0.0)
            };
        let is_maximized = unsafe { IsZoomed(self.hwnd).as_bool() };
        let status_text = self
            .tab_status_text
            .get(&focused_id)
            .map(String::as_str)
            .unwrap_or("");
        let active_dl_pairs: Vec<(u64, Option<u64>)> = self
            .download_rows
            .values()
            .filter(|dl| dl.in_progress)
            .map(|dl| (dl.bytes_received, dl.total_bytes))
            .collect();
        let (active_downloads_count, download_progress_pct, _) =
            compute_aggregate_download_progress(&active_dl_pairs);
        let downloads_indeterminate = self.has_indeterminate_downloads();
        let downloads_completed_dot = self
            .downloads_completed_until
            .is_some_and(|until| Instant::now() < until);
        let (bookmark_drag_source_idx, bookmark_drag_insert_x, bookmark_drag_hover_folder) =
            match self.bookmark_drag.as_ref() {
                Some(d) if d.active => (Some(d.slot_idx), d.insert_x, d.hover_folder_idx),
                _ => (None, None, None),
            };
        let (
            dragging_tab_id,
            drag_insert_slot,
            drag_hover_workspace,
            tab_drag_hover_bookmarks_bar,
            tab_drag_hover_bookmark_folder,
            drag_detach_ready,
            drag_merge_ready,
        ) = match self.tab_drag.as_ref() {
            Some(d) if d.active => (
                Some(d.tab_id),
                d.insert_before_idx,
                d.hover_workspace,
                d.hover_bookmarks_bar,
                d.hover_bookmark_folder,
                d.detach_ready,
                d.merge_target_hwnd.is_some(),
            ),
            _ => (None, None, None, false, None, false, false),
        };

        let audio_workspace_ids: Vec<WorkspaceId> = self
            .session
            .workspaces()
            .iter()
            .filter(|w| w.tabs.iter().any(|t| t.playing_audio && !t.muted))
            .map(|w| w.id)
            .collect();
        let media_hub_playing_count = self
            .session
            .workspaces()
            .iter()
            .flat_map(|w| w.tabs.iter())
            .filter(|t| t.playing_audio && !t.muted)
            .count();
        let is_reader_mode = self.reader_mode_tabs.contains(&focused_id);

        let ws = self.session.active_workspace();
        let split_titles = ws.split.map(|sp| {
            let lt = self
                .session
                .tab(sp.left)
                .map(|t| t.title.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Sol Panel");
            let rt = self
                .session
                .tab(sp.right)
                .map(|t| t.title.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Sağ Panel");
            (lt, rt)
        });
        let transparent_glass_backdrop =
            self.theme().uses_mica && self.glass_backdrop_supported && !self.is_fullscreen();

        let sidebar_w = self.motion.sidebar_width_logical();
        let render_sidebar_expanded = sidebar_w >= 130;
        let mut motion_snap = self.motion.snapshot(self.url_edit_active);
        motion_snap.sidebar_label_alpha = ((sidebar_w - 130) as f32 / 60.0).clamp(0.0, 1.0);
        let state = ChromeRenderState {
            theme: self.theme(),
            layout: &self.layout,
            dpi_scale: self.dpi_scale,
            tabs: &ws.tabs,
            tab_groups: &ws.groups,
            workspaces: self.session.workspaces(),
            active_workspace_id: self.session.active_workspace_id(),
            audio_workspace_ids: &audio_workspace_ids,
            active_tab_id: focused_id,
            dragging_tab_id,
            drag_insert_slot,
            drag_hover_workspace,
            tab_drag_hover_bookmarks_bar,
            tab_drag_hover_bookmark_folder,
            drag_detach_ready,
            drag_merge_ready,
            external_tab_drop_target: self.external_tab_drag_hover,
            tab_favicons: &self.tab_favicons,
            bookmark_bar_entries: &self.bookmark_bar_entries,
            bookmark_drag_source_idx,
            bookmark_drag_insert_x,
            bookmark_drag_hover_folder,
            domain_favicons: &self.domain_favicons,
            split_focused_pane: ws.split.map(|s| s.focused),
            url_display: &self.url_display,
            url_edit_active: self.url_edit_active,
            is_https,
            is_bookmarked: self.cached_focused_bookmarked,
            is_reader_mode,
            media_hub_playing_count,
            shield_count,
            password_match_count: self.cached_password_match_count,
            adblock_paused_on_site,
            adblock_enabled: self.settings.adblock_enabled,
            ram_mb: self.ram_mb,
            hovered_target: self.hovered_target,
            sidebar_expanded: render_sidebar_expanded,
            is_private: self.is_private,
            motion: motion_snap,
            can_go_back,
            can_go_forward,
            is_loading,
            loading_progress,
            loading_bar_alpha,
            tls_error,
            is_insecure_http,
            is_maximized,
            status_text,
            zoom_percent,
            default_zoom_percent: self.settings.default_zoom_percent,
            active_downloads_count,
            download_progress_pct,
            downloads_indeterminate,
            downloads_completed_dot,
            downloads_anim_phase: self.downloads_anim_phase,
            game_flow_mode: self.settings.game_flow_mode,
            split_titles,
            tab_scroll_offset: self.tab_scroll_offset,
            transparent_glass_backdrop,
        };

        let bgra = self.renderer.render_dirty_to_bgra(w, h, &state, dirty);
        let Some(expected) = (w as usize)
            .checked_mul(h as usize)
            .and_then(|px| px.checked_mul(4))
        else {
            return;
        };
        if bgra.len() < expected {
            return;
        }

        let row_bytes = (w as usize) * 4;
        let start_byte = (dirty.y as usize) * row_bytes;
        let sub_bytes = (dirty.h as usize) * row_bytes;
        if start_byte + sub_bytes > bgra.len() {
            return;
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                // Top-down sub-DIB of height `dirty.h` starting at row `dirty.y` avoids
                // bottom-up vs top-down `ySrc` ambiguity while blitting ONLY `dirty`.
                biHeight: -dirty.h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        unsafe {
            StretchDIBits(
                hdc,
                dirty.x,
                dirty.y,
                dirty.w,
                dirty.h,
                dirty.x,
                0,
                dirty.w,
                dirty.h,
                Some(bgra.as_ptr().add(start_byte) as *const _),
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }

    pub(super) fn capture_window_geometry(&mut self) {
        if self.is_private {
            return;
        }
        let is_zoomed = if self.is_fullscreen() {
            self.saved_placement
                .is_some_and(|wp| wp.showCmd == SW_SHOWMAXIMIZED.0 as u32)
        } else {
            unsafe { IsZoomed(self.hwnd).as_bool() }
        };
        let wp_opt = if self.is_fullscreen() {
            self.saved_placement
        } else {
            let mut wp = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            unsafe { GetWindowPlacement(self.hwnd, &mut wp) }
                .ok()
                .map(|()| wp)
        };
        if let Some(wp) = wp_opt {
            let rc = wp.rcNormalPosition;
            let w = rc.right - rc.left;
            let h = rc.bottom - rc.top;
            if w > 0 && h > 0 {
                self.settings.window_x = Some(rc.left);
                self.settings.window_y = Some(rc.top);
                self.settings.window_w = Some(w);
                self.settings.window_h = Some(h);
            }
        }
        self.settings.window_maximized = is_zoomed;
    }

    pub(super) fn save_settings_if_normal(&self) {
        if !self.is_private {
            if let Ok(json) = serde_json::to_string_pretty(&self.settings) {
                self.disk_io
                    .save_settings(self.paths.settings_file(), json.into_bytes());
            }
        }
    }

    pub(super) fn flush_session_if_primary(&mut self) {
        if !self.is_private && !self.is_secondary_window && !self.closing_after_merge {
            if let Ok(bytes) = self.session.serialize_with_clean_flag(false) {
                self.disk_io.save_session(self.paths.session_file(), bytes);
            }
            self.session_dirty = false;
            self.last_session_save = Instant::now();
        }
    }

    pub(super) fn save_state_if_normal(&mut self) {
        if !self.is_private && !self.is_secondary_window {
            self.capture_window_geometry();
            if let Ok(json) = serde_json::to_string_pretty(&self.settings) {
                self.disk_io
                    .save_settings(self.paths.settings_file(), json.into_bytes());
            }
            if !self.closing_after_merge {
                if let Ok(bytes) = self.session.serialize_with_clean_flag(false) {
                    self.disk_io.save_session(self.paths.session_file(), bytes);
                }
            }
            self.session_dirty = false;
            self.last_session_save = Instant::now();
        }
    }

    pub(super) fn save_state_sync_on_exit(&mut self) {
        if !self.is_private {
            self.disk_io.abort_queued_saves();
            self.disk_io
                .flush_timeout(std::time::Duration::from_millis(500));
            if !self.is_secondary_window {
                self.capture_window_geometry();
                let _ = self.settings.save(&self.paths.settings_file());
                if !self.closing_after_merge {
                    let _ = self
                        .session
                        .save_with_clean_flag(&self.paths.session_file(), true);
                }
            }
            self.session_dirty = false;
            self.last_session_save = Instant::now();
        }
    }

    pub(super) fn record_history_visit_if_needed(
        &mut self,
        tab_id: TabId,
        url: &str,
        title: &str,
        now_ms: u64,
    ) {
        if self.is_private {
            return;
        }
        let Some(ref db) = self.db else {
            return;
        };
        record_history_visit_with_db(
            &mut self.last_recorded_history,
            db,
            tab_id,
            url,
            title,
            now_ms,
        );
    }

    pub(super) fn apply_dwm_attributes(&mut self) {
        if self.is_minimized || unsafe { IsIconic(self.hwnd).as_bool() } {
            return;
        }
        let theme = self.theme();
        let dark_mode: i32 = i32::from(theme.is_dark);
        let maximized = self.was_maximized || unsafe { IsZoomed(self.hwnd).as_bool() };
        let no_frame = self.is_fullscreen() || maximized;
        let corners: i32 = if no_frame {
            DWMWCP_DONOTROUND.0
        } else {
            DWMWCP_ROUND.0
        };
        let backdrop: i32 = if theme.uses_mica {
            DWMSBT_MAINWINDOW.0
        } else {
            DWMSBT_NONE.0
        };
        let border_color: u32 = if no_frame {
            DWM_COLOR_NONE
        } else {
            let fallback = if theme.is_dark {
                Color::hex(0x000000)
            } else {
                Color::hex(0xFFFFFF)
            };
            let base_bg = theme.bg.opaque_over(fallback);
            let effective_border = theme.border.opaque_over(base_bg);
            color_to_colorref(effective_border).0
        };
        let hr_backdrop = unsafe {
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_mode as *const _ as *const _,
                size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corners as *const _ as *const _,
                size_of::<i32>() as u32,
            );
            let hr = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const _ as *const _,
                size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWINDOWATTRIBUTE(DWM_BORDER_COLOR_ATTR),
                &border_color as *const _ as *const _,
                size_of::<u32>() as u32,
            );
            hr
        };
        self.glass_backdrop_supported = theme.uses_mica && hr_backdrop.is_ok();
        let use_glass =
            theme.uses_mica && self.glass_backdrop_supported && !self.is_fullscreen();
        self.glass_active_flag.set(use_glass);
        let margins = if use_glass {
            MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            }
        } else {
            MARGINS {
                cxLeftWidth: 0,
                cxRightWidth: 0,
                cyTopHeight: 0,
                cyBottomHeight: if no_frame { 0 } else { 1 },
            }
        };
        unsafe {
            let _ = DwmExtendFrameIntoClientArea(self.hwnd, &margins);
        }
    }

    pub(super) fn show_toast(&mut self, text: impl Into<String>) {
        let msg = text.into();
        if msg.trim().is_empty() {
            return;
        }
        self.toast_status = Some((
            msg,
            Instant::now() + std::time::Duration::from_millis(u64::from(TOAST_HIDE_MS)),
        ));
        self.deferred_ops.push(DeferredWinOp::ArmToastTimer);
        self.sync_status_pill();
    }

    pub(super) fn enter_minimized_state(&mut self) {
        self.is_minimized = true;
        if self.anim_timer_running {
            self.anim_timer_running = false;
            self.deferred_ops.push(DeferredWinOp::StopAnimTimer);
        }
        // Cancel any active drag without invoking synchronous ReleaseCapture() re-entrancy.
        self.dragging_split = false;
        self.bookmark_drag = None;
        if let Some(mut drag) = self.tab_drag.take() {
            if let Some(old) = drag.merge_target_hwnd.take() {
                send_tab_drag_hover(old, false, 0, 0);
            }
        }
        // Re-queue any open permission prompt so it re-appears cleanly after restore.
        if let Some(active) = self.active_permission_request.take() {
            self.pending_permission_queue.push_front(active);
        }
        if self.url_edit_active {
            self.cancel_url_edit(false);
        }
        self.set_last_popover_kind(None);
        self.pending_hover = None;
        self.hovered_preview_tab = None;
        self.hovered_tooltip_target = HitTarget::None;
        self.deferred_ops.push(DeferredWinOp::HideAllPopups);
        self.webview.set_window_minimized(true);
    }

    pub(super) fn restore_from_minimized(&mut self, w: i32, h: i32, is_max: bool) {
        self.is_minimized = false;
        if w > 0 && h > 0 {
            self.client_w = w;
            self.client_h = h;
        }
        self.was_maximized = is_max;
        self.apply_dwm_attributes();
        self.pending_hover = None;
        self.hovered_preview_tab = None;
        self.hovered_tooltip_target = HitTarget::None;
        self.deferred_ops.push(DeferredWinOp::CancelHoverTimerAndHide);
        self.sync_layout_and_views();
        self.webview.set_window_minimized(false);
        let needs_mount = self.session.visible_tab_ids().into_iter().any(|tid| {
            !self.webview.is_tab_mounted(tid)
                || self
                    .session
                    .tab(tid)
                    .is_some_and(|t| t.lifecycle == TabLifecycleState::Sleeping)
        });
        if needs_mount {
            self.ensure_visible_tabs_mounted();
        }
        if self.is_downloads_animating()
            || self.motion.is_animating()
            || !self.tab_loading_progress.is_empty()
        {
            self.ensure_anim_timer();
        }
        let scroll_snap = self.tab_scroll_offset as f32;
        self.motion.tab_scroll.snap(scroll_snap);
        self.sync_active_tab_indicator_target(false);
        self.sync_status_pill();
        if !self.popup_open_flag.get() && !self.url_edit_active {
            self.show_next_permission_popover();
        }
        self.invalidate();
    }

    pub(super) fn reconcile_minimized_state_from_hwnd(&mut self) -> bool {
        let iconic = unsafe { IsIconic(self.hwnd).as_bool() };
        if iconic {
            if !self.is_minimized {
                self.enter_minimized_state();
                return true;
            }
            return false;
        }
        if self.is_minimized {
            let mut rc = RECT::default();
            let (w, h) = if unsafe {
                windows::Win32::UI::WindowsAndMessaging::GetClientRect(self.hwnd, &mut rc).is_ok()
            } {
                (rc.right - rc.left, rc.bottom - rc.top)
            } else {
                (self.client_w, self.client_h)
            };
            if w > 0 && h > 0 {
                let is_max = unsafe { IsZoomed(self.hwnd).as_bool() };
                self.restore_from_minimized(w, h, is_max);
                return true;
            }
        }
        false
    }

    pub(super) fn sync_status_pill(&mut self) {
        let minimized = self.is_minimized || unsafe { IsIconic(self.hwnd).as_bool() };
        if minimized || self.is_fullscreen() {
            self.deferred_ops.push(DeferredWinOp::HideStatusPill);
            return;
        }
        let toast_active = self
            .toast_status
            .as_ref()
            .filter(|(_, until)| Instant::now() < *until)
            .map(|(msg, _)| msg.clone());
        if toast_active.is_none() && self.toast_status.is_some() {
            self.toast_status = None;
            self.deferred_ops.push(DeferredWinOp::CancelToastTimer);
        }
        let focused_id = self.session.focused_tab_id();
        let text_owned = toast_active.unwrap_or_else(|| {
            self.tab_status_text
                .get(&focused_id)
                .map(String::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        });
        let target_vp = self.focused_webview_rect();
        if text_owned.is_empty() || target_vp.is_empty() {
            self.deferred_ops.push(DeferredWinOp::HideStatusPill);
        } else {
            self.deferred_ops.push(DeferredWinOp::ShowStatusPill {
                viewport_screen_rect: client_rect_to_screen(self.hwnd, target_vp),
                text: text_owned,
                theme_id: self.settings.theme,
                dpi_scale: self.dpi_scale,
            });
        }
    }

    pub(super) fn focus_url_bar(&mut self) {
        self.focus_url_bar_with_options(false, None);
    }

    pub(super) fn focus_url_bar_with_options(
        &mut self,
        select_all_if_active: bool,
        force_text: Option<String>,
    ) {
        if self.is_fullscreen() {
            return;
        }
        let edit_rect = compute_url_edit_rect(
            self.layout.url_box,
            self.dpi_scale,
            self.is_private,
            self.focused_shows_bookmark_star(),
            self.focused_shows_reader_btn(),
        );
        if edit_rect.is_empty() {
            return;
        }
        if select_all_if_active && self.find_visible_flag.get() {
            self.deferred_ops.push(DeferredWinOp::HideFindBar {
                focus_webview: None,
            });
        }
        if let Some(txt) = force_text {
            self.url_edit_active = true;
            if self.motion.url_focus_alpha.value() < 0.05 {
                self.motion.url_focus_alpha.snap(0.08);
            }
            self.motion
                .url_focus_alpha
                .set_target(1.0, ChromeMotionState::URL_FOCUS_DURATION_SECS);
            self.ensure_anim_timer();
            self.deferred_ops.push(DeferredWinOp::ShowAndFocusUrlEdit {
                rect: edit_rect,
                initial_text: Some(txt),
                select_all: true,
            });
            self.invalidate();
            return;
        }
        if self.url_edit_active {
            self.deferred_ops.push(DeferredWinOp::ShowAndFocusUrlEdit {
                rect: edit_rect,
                initial_text: None,
                select_all: select_all_if_active,
            });
            return;
        }
        let focused_id = self.session.focused_tab_id();
        let initial_text = self
            .session
            .tab(focused_id)
            .map(|t| {
                if t.url == HOME_PAGE_URL || t.url == "about:blank" {
                    String::new()
                } else {
                    t.url.clone()
                }
            })
            .unwrap_or_default();
        self.url_edit_active = true;
        if self.motion.url_focus_alpha.value() < 0.05 {
            self.motion.url_focus_alpha.snap(0.08);
        }
        self.motion
            .url_focus_alpha
            .set_target(1.0, ChromeMotionState::URL_FOCUS_DURATION_SECS);
        self.ensure_anim_timer();
        self.deferred_ops.push(DeferredWinOp::ShowAndFocusUrlEdit {
            rect: edit_rect,
            initial_text: Some(initial_text),
            select_all: true,
        });
        self.invalidate();
    }

    pub(super) fn cancel_url_edit(&mut self, focus_webview: bool) {
        if !self.url_edit_active && !unsafe { IsWindowVisible(self.url_edit).as_bool() } {
            return;
        }
        self.url_edit_active = false;
        self.pending_autocomplete_query = None;
        self.deferred_ops.push(DeferredWinOp::CancelAutocompleteTimer);
        self.motion
            .url_focus_alpha
            .set_target(0.0, ChromeMotionState::URL_FOCUS_DURATION_SECS);
        self.ensure_anim_timer();
        if matches!(self.last_popover_kind, Some(PopupKind::Autocomplete)) {
            self.set_last_popover_kind(None);
            self.deferred_ops.push(DeferredWinOp::HidePopover);
        }
        self.sync_url_display();
        let focus_target = focus_webview.then(|| self.session.focused_tab_id());
        self.deferred_ops.push(DeferredWinOp::HideUrlEdit {
            focus_webview: focus_target,
        });
        if !self.popup_open_flag.get() && self.active_permission_request.is_none() {
            self.show_next_permission_popover();
        }
        self.invalidate_rect(self.layout.top_bar);
    }

    pub(super) fn submit_url_edit_with_text(
        &mut self,
        pending: Option<(String, bool, bool)>,
    ) {
        let (raw, ctrl, alt) = match pending {
            Some(triple) => triple,
            None => {
                if !self.url_edit_active
                    && !unsafe { IsWindowVisible(self.url_edit).as_bool() }
                {
                    return;
                }
                (read_window_text(self.url_edit), false, false)
            }
        };
        if raw.trim().is_empty() {
            self.cancel_url_edit(true);
            return;
        }
        self.url_edit_active = false;
        self.pending_autocomplete_query = None;
        self.deferred_ops.push(DeferredWinOp::CancelAutocompleteTimer);
        self.motion
            .url_focus_alpha
            .set_target(0.0, ChromeMotionState::URL_FOCUS_DURATION_SECS);
        self.ensure_anim_timer();
        self.dismiss_popups();

        let effective_raw = if ctrl && !alt {
            expand_ctrl_enter_url(&raw)
        } else {
            raw
        };
        let target_url = resolve_omnibox_with_custom(
            &effective_raw,
            self.settings.search_engine,
            self.settings.custom_search_url.as_deref(),
        );
        if alt {
            self.open_new_tab(target_url);
            let tab_id = self.session.focused_tab_id();
            self.deferred_ops.push(DeferredWinOp::HideUrlEdit {
                focus_webview: Some(tab_id),
            });
        } else {
            let tab_id = self.session.focused_tab_id();
            self.navigate_tab(tab_id, &target_url);
            self.deferred_ops.push(DeferredWinOp::HideUrlEdit {
                focus_webview: Some(tab_id),
            });
        }
        if !self.popup_open_flag.get() && self.active_permission_request.is_none() {
            self.show_next_permission_popover();
        }
    }

    pub(super) fn dismiss_tab_scoped_popovers(&mut self) {
        if matches!(
            self.last_popover_kind,
            Some(
                PopupKind::ShieldMenu
                    | PopupKind::SiteInfoPopover
                    | PopupKind::ZoomPopover
                    | PopupKind::TabContextMenu(_)
                    | PopupKind::PasswordsPopover
                    | PopupKind::SavePasswordPopover(_)
                    | PopupKind::BookmarkPopover(_)
                    | PopupKind::PermissionPopover(_)
            )
        ) {
            if let Some(active) = self.active_permission_request.take() {
                let _ = self
                    .webview
                    .resolve_permission(active.request_id, PermissionDecision::Dismiss);
            }
            self.set_last_popover_kind(None);
            self.deferred_ops.push(DeferredWinOp::HidePopover);
            if !self.url_edit_active {
                self.show_next_permission_popover();
            }
        }
    }

    pub(super) fn open_new_tab(&mut self, url: String) {
        self.open_new_tab_ex(url, true);
    }

    pub(super) fn open_new_tab_ex(&mut self, url: String, focus_webview: bool) {
        self.dismiss_tab_scoped_popovers();
        self.session_dirty = true;
        let now_ms = now_epoch_ms();
        let old_visible = self.session.visible_tab_ids();
        self.capture_visible_previews(&old_visible);
        let final_url = canonical_internal_url(&url).unwrap_or(url.as_str()).to_string();
        let new_id = self.session.open_tab(final_url.clone(), now_ms);
        let initial_zoom = self.resolve_zoom_for_url(&final_url);
        if let Some(tab) = self.session.tab_mut(new_id) {
            tab.zoom_factor = initial_zoom;
            if let Some(route) = canonical_internal_url(&final_url) {
                tab.title = Self::internal_page_title(route).to_string();
            }
        }
        self.loaded_home_tabs.remove(&new_id);
        if !is_internal_url(&final_url) {
            self.load_tab_favicon_from_cache(new_id, &final_url);
        }
        let new_visible = self.session.visible_tab_ids();
        for prev_id in old_visible {
            if !new_visible.contains(&prev_id) {
                self.webview.set_tab_visible(prev_id, false, true);
            }
        }
        self.exit_html_fullscreen_if_tab_hidden();
        self.sync_layout_and_views();
        self.ensure_active_tab_scrolled_into_view();
        self.motion.trigger_tab_switch_pulse();
        self.ensure_anim_timer();
        self.sync_active_tab_indicator_target(true);
        self.ensure_visible_tabs_mounted();
        self.reset_find_match_count_if_visible();
        self.sync_url_display();
        self.refresh_password_match_cache();
        self.refresh_bookmark_star_state();
        self.sync_status_pill();
        if focus_webview {
            self.focus_active_webview_if_unobscured();
        }
        self.invalidate();
    }

    pub(super) fn open_background_tab(&mut self, url: String) {
        let now_ms = now_epoch_ms();
        let final_url = canonical_internal_url(&url)
            .unwrap_or(url.as_str())
            .to_string();
        let new_id = self.session.open_tab_background(final_url.clone(), now_ms);
        let initial_zoom = self.resolve_zoom_for_url(&final_url);
        if let Some(tab) = self.session.tab_mut(new_id) {
            tab.zoom_factor = initial_zoom;
            if let Some(route) = canonical_internal_url(&final_url) {
                tab.title = Self::internal_page_title(route).to_string();
            }
        }
        if !is_internal_url(&final_url) {
            self.load_tab_favicon_from_cache(new_id, &final_url);
        }
        self.session_dirty = true;
        self.sync_layout_and_views();
        self.show_toast("Arka planda yeni sekme açıldı");
        self.invalidate();
    }

    pub(super) fn open_url_in_split(&mut self, url: String) {
        let now_ms = now_epoch_ms();
        let old_visible = self.session.visible_tab_ids();
        self.capture_visible_previews(&old_visible);
        let final_url = canonical_internal_url(&url)
            .unwrap_or(url.as_str())
            .to_string();
        let new_id = self.session.open_url_in_split(final_url.clone(), now_ms);
        let initial_zoom = self.resolve_zoom_for_url(&final_url);
        if let Some(tab) = self.session.tab_mut(new_id) {
            tab.zoom_factor = initial_zoom;
            if let Some(route) = canonical_internal_url(&final_url) {
                tab.title = Self::internal_page_title(route).to_string();
            }
        }
        if !is_internal_url(&final_url) {
            self.load_tab_favicon_from_cache(new_id, &final_url);
        }
        self.session_dirty = true;
        let new_visible = self.session.visible_tab_ids();
        for prev_id in old_visible {
            if !new_visible.contains(&prev_id) {
                self.webview.set_tab_visible(prev_id, false, true);
            }
        }
        self.exit_html_fullscreen_if_tab_hidden();
        self.sync_layout_and_views();
        self.ensure_active_tab_scrolled_into_view();
        self.sync_active_tab_indicator_target(true);
        self.ensure_visible_tabs_mounted();
        self.reset_find_match_count_if_visible();
        self.sync_url_display();
        self.refresh_password_match_cache();
        self.refresh_bookmark_star_state();
        self.sync_status_pill();
        self.focus_active_webview_if_unobscured();
        self.invalidate();
    }

    pub(super) fn copy_clean_url_for_tab(&mut self, tab_id: TabId) {
        if let Some(url) = self.session.tab(tab_id).map(|t| t.url.clone()) {
            let cleaned = crate::url_input::strip_tracking_params(&url);
            if copy_text_to_clipboard_plain(self.hwnd, &cleaned) {
                self.show_toast("Temiz bağlantı kopyalandı");
            }
        }
    }

    pub(super) fn close_tab_by_id(&mut self, tab_id: TabId) {
        self.close_tab_by_id_ex(tab_id, false, false);
    }

    pub(super) fn close_tab_by_id_ex(&mut self, tab_id: TabId, force_pinned: bool, skip_dl_confirm: bool) {
        self.close_tab_by_id_full(tab_id, force_pinned, skip_dl_confirm, true);
    }

    pub(super) fn close_tab_by_id_full(
        &mut self,
        tab_id: TabId,
        force_pinned: bool,
        skip_dl_confirm: bool,
        record_closed: bool,
    ) {
        let Some(tab) = self.session.tab(tab_id) else {
            return;
        };
        if !force_pinned && tab.pinned {
            return;
        }
        if !skip_dl_confirm && tab.active_download {
            self.deferred_ops.push(DeferredWinOp::ConfirmCloseTab(tab_id));
            return;
        }
        self.session_dirty = true;
        let now_ms = now_epoch_ms();
        let Some(outcome) = self.session.close_tab_ex(tab_id, now_ms, record_closed) else {
            return;
        };
        self.sleep.cancel_grace(tab_id);
        self.webview.close_tab(tab_id);
        self.pending_nav_dir.remove(&tab_id);
        self.history_desynced_tabs.remove(&tab_id);
        self.pending_history_jump.remove(&tab_id);
        self.loaded_home_tabs.remove(&tab_id);
        self.reader_mode_tabs.remove(&tab_id);
        self.tab_favicons.remove(&tab_id);
        self.crashed_tab_info.remove(&tab_id);
        self.tab_status_text.remove(&tab_id);
        self.tab_loading_progress.remove(&tab_id);
        self.last_preview_capture.remove(&tab_id);
        self.last_recorded_history.remove(&tab_id);
        let mut interrupted_any = false;
        for track in self.download_rows.values() {
            if track.tab_id == tab_id && track.in_progress {
                interrupted_any = true;
                if !self.is_private {
                    if let (Some(ref db), Some(row_id)) = (&self.db, track.db_row_id) {
                        let _ = db.update_download_progress(
                            row_id,
                            track.bytes_received as i64,
                            track.total_bytes.map(|t| t as i64),
                        );
                        let _ = db.update_download_status(row_id, "interrupted");
                    }
                }
            }
        }
        self.download_rows.retain(|_, track| track.tab_id != tab_id);
        if self.html_fullscreen && self.html_fullscreen_tab == Some(tab_id) {
            self.html_fullscreen_tab = None;
            let user_fs = self.user_fullscreen;
            self.set_fullscreen_state(user_fs, false);
        }
        if let Some(path) = outcome.preview_to_delete {
            let _ = std::fs::remove_file(path);
        }
        self.sync_layout_and_views();
        self.ensure_active_tab_scrolled_into_view();
        self.sync_active_tab_indicator_target(true);
        self.ensure_visible_tabs_mounted();
        self.reset_find_match_count_if_visible();
        self.sync_url_display();
        self.refresh_password_match_cache();
        self.refresh_bookmark_star_state();
        self.sync_status_pill();
        if interrupted_any {
            self.refresh_downloads_popover_if_open();
            self.refresh_open_internal_tabs(Some(DOWNLOADS_PAGE_URL));
        }
        self.focus_active_webview_if_unobscured();
        self.invalidate();
        self.clear_pending_permissions_for_tabs(&[tab_id]);
    }

    pub(super) fn close_tabs_to_right(&mut self, tab_id: TabId) {
        let ids: Vec<TabId> = {
            let tabs = &self.session.active_workspace().tabs;
            let Some(pos) = tabs.iter().position(|t| t.id == tab_id) else {
                return;
            };
            tabs[pos + 1..]
                .iter()
                .filter(|t| !t.pinned)
                .map(|t| t.id)
                .collect()
        };
        for id in ids {
            self.close_tab_by_id_ex(id, false, false);
        }
    }

    pub(super) fn close_other_tabs(&mut self, tab_id: TabId) {
        let ids: Vec<TabId> = self
            .session
            .active_workspace()
            .tabs
            .iter()
            .filter(|t| t.id != tab_id && !t.pinned)
            .map(|t| t.id)
            .collect();
        for id in ids {
            self.close_tab_by_id_ex(id, false, false);
        }
    }

    pub(super) fn toggle_mute_tab(&mut self, tab_id: TabId) {
        let new_muted = if let Some(tab) = self.session.tab_mut(tab_id) {
            tab.muted = !tab.muted;
            tab.muted
        } else {
            return;
        };
        self.session_dirty = true;
        self.webview.set_tab_muted(tab_id, new_muted);
        self.sync_layout_and_views();
        if matches!(self.last_popover_kind, Some(PopupKind::MediaHubPopover))
            && self.popup_open_flag.get()
        {
            let data = self.build_popover_data(None, Vec::new(), false, false);
            self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                only_kind: Some(PopupKind::MediaHubPopover),
                data,
                theme_id: self.settings.theme,
                dpi_scale: self.dpi_scale,
            });
        }
        self.invalidate();
    }

    pub(super) fn reopen_closed_tab(&mut self) {
        let len = self.session.closed_tabs().len();
        if len > 0 {
            self.reopen_closed_tab_at(len - 1);
        }
    }

    pub(super) fn reopen_closed_tab_at(&mut self, index: usize) {
        self.dismiss_tab_scoped_popovers();
        let now_ms = now_epoch_ms();
        let prev_ws_id = self.session.active_workspace_id();
        let old_visible = self.session.visible_tab_ids();
        self.capture_visible_previews(&old_visible);
        let Some((new_id, switched_candidates)) =
            self.session.reopen_closed_tab_at_with_candidates(index, now_ms)
        else {
            return;
        };
        self.session_dirty = true;
        self.sleep
            .cancel_grace_for_workspace(self.session.active_workspace());
        if !switched_candidates.is_empty() {
            self.sleep.schedule_workspace_grace(
                switched_candidates.iter().copied(),
                now_ms,
                self.settings.workspace_grace_seconds,
            );
        }
        if self.session.active_workspace_id() != prev_ws_id {
            self.load_cached_favicons_for_active_workspace();
        }
        if let Some(url) = self.session.tab(new_id).map(|t| t.url.clone()) {
            if !is_internal_url(&url) {
                self.load_tab_favicon_from_cache(new_id, &url);
            }
        }
        let new_visible = self.session.visible_tab_ids();
        for prev_id in old_visible {
            if !new_visible.contains(&prev_id) {
                self.webview.set_tab_visible(prev_id, false, true);
            }
        }
        for cand_id in switched_candidates {
            if !new_visible.contains(&cand_id) {
                self.webview.set_tab_visible(cand_id, false, true);
            }
        }
        self.exit_html_fullscreen_if_tab_hidden();
        self.sync_layout_and_views();
        self.ensure_active_tab_scrolled_into_view();
        self.motion.trigger_tab_switch_pulse();
        self.ensure_anim_timer();
        self.sync_active_tab_indicator_target(true);
        self.ensure_visible_tabs_mounted();
        self.reset_find_match_count_if_visible();
        self.sync_url_display();
        self.refresh_password_match_cache();
        self.refresh_bookmark_star_state();
        self.sync_status_pill();
        self.focus_active_webview_if_unobscured();
        self.invalidate();
    }

    pub(super) fn activate_tab_by_id(&mut self, tab_id: TabId) {
        let now_ms = now_epoch_ms();
        let old_visible = self.session.visible_tab_ids();
        if self.session.focused_tab_id() == tab_id && old_visible.contains(&tab_id) {
            return;
        }
        self.dismiss_tab_scoped_popovers();
        self.capture_visible_previews(&old_visible);
        if !self.session.activate_tab(tab_id, now_ms) {
            return;
        }
        self.session_dirty = true;
        self.sleep.cancel_grace(tab_id);
        let new_visible = self.session.visible_tab_ids();
        for prev_id in old_visible {
            if !new_visible.contains(&prev_id) {
                self.webview.set_tab_visible(prev_id, false, true);
            }
        }
        self.exit_html_fullscreen_if_tab_hidden();
        self.sync_layout_and_views();
        self.ensure_active_tab_scrolled_into_view();
        self.motion.trigger_tab_switch_pulse();
        self.ensure_anim_timer();
        self.sync_active_tab_indicator_target(true);
        self.ensure_visible_tabs_mounted();
        self.reset_find_match_count_if_visible();
        self.sync_url_display();
        self.refresh_password_match_cache();
        self.refresh_bookmark_star_state();
        self.sync_status_pill();
        self.focus_active_webview_if_unobscured();
        self.invalidate();
    }

    pub(super) fn cycle_tab(&mut self, delta: isize) {
        let tabs = &self.session.active_workspace().tabs;
        if tabs.len() <= 1 {
            return;
        }
        let focused_id = self.session.focused_tab_id();
        let cur_idx = tabs.iter().position(|t| t.id == focused_id).unwrap_or(0) as isize;
        let len = tabs.len() as isize;
        let next_idx = (cur_idx + delta).rem_euclid(len) as usize;
        let next_id = tabs[next_idx].id;
        self.activate_tab_by_id(next_id);
    }

    pub(super) fn jump_to_tab(&mut self, idx: usize) {
        let tabs = &self.session.active_workspace().tabs;
        if tabs.is_empty() {
            return;
        }
        let target_idx = if idx >= 8 {
            tabs.len() - 1
        } else {
            idx.min(tabs.len() - 1)
        };
        let target_id = tabs[target_idx].id;
        self.activate_tab_by_id(target_id);
    }

    pub(super) fn sync_after_workspace_change(&mut self) {
        self.exit_html_fullscreen_if_tab_hidden();
        self.tab_scroll_offset = 0;
        self.motion.tab_scroll.snap(0.0);
        self.sync_layout_and_views();
        self.sync_active_tab_indicator_target(false);
        self.load_cached_favicons_for_active_workspace();
        self.ensure_visible_tabs_mounted();
        self.reset_find_match_count_if_visible();
        self.sync_url_display();
        self.refresh_password_match_cache();
        self.refresh_bookmark_star_state();
        self.sync_status_pill();
        self.focus_active_webview_if_unobscured();
        self.invalidate();
    }

    pub(super) fn cycle_workspace(&mut self, delta: isize) {
        let workspaces = self.session.workspaces();
        if workspaces.len() <= 1 {
            return;
        }
        let active_id = self.session.active_workspace_id();
        let cur_idx = workspaces
            .iter()
            .position(|w| w.id == active_id)
            .unwrap_or(0) as isize;
        let next_idx = (cur_idx + delta).rem_euclid(workspaces.len() as isize) as usize;
        let next_id = workspaces[next_idx].id;
        self.switch_workspace_by_id(next_id);
    }

    pub(super) fn switch_workspace_by_index(&mut self, idx: usize) {
        if let Some(ws_id) = self.session.workspaces().get(idx).map(|w| w.id) {
            self.switch_workspace_by_id(ws_id);
        }
    }

    pub(super) fn scroll_settings_tab_to_section(&mut self, tab_id: TabId, section_id: &str) {
        let js = format!(
            "(function(){{var el=document.getElementById({id:?});if(!el)return;el.scrollIntoView({{behavior:'smooth',block:'start'}});var nav=document.querySelector('#navLinks .nav-item[data-sec='+{id:?}+']');if(nav){{document.querySelectorAll('#navLinks .nav-item').forEach(function(x){{x.classList.toggle('active',x===nav);}});}}var prev=el.style.boxShadow;el.style.boxShadow='0 0 0 2px var(--accent)';setTimeout(function(){{el.style.boxShadow=prev;}},1400);}})();",
            id = section_id
        );
        self.webview.execute_script(tab_id, &js);
    }

    pub(super) fn open_clear_browsing_data_section(&mut self) {
        self.open_or_focus_internal_page(SETTINGS_PAGE_URL);
        let tab_id = self.session.focused_tab_id();
        self.pending_settings_focus_section = Some((tab_id, "gizlilik"));
        if self.loaded_home_tabs.contains(&tab_id) {
            self.scroll_settings_tab_to_section(tab_id, "gizlilik");
        }
    }

    pub(super) fn open_shortcuts_section(&mut self) {
        self.open_or_focus_internal_page(SETTINGS_PAGE_URL);
        let tab_id = self.session.focused_tab_id();
        self.pending_settings_focus_section = Some((tab_id, "kisayollar"));
        if self.loaded_home_tabs.contains(&tab_id) {
            self.scroll_settings_tab_to_section(tab_id, "kisayollar");
        }
    }

    pub(super) fn delete_workspace_by_id(&mut self, id: WorkspaceId) {
        let now_ms = now_epoch_ms();
        let deleted_tabs: Vec<(TabId, Option<String>)> = self
            .session
            .workspaces()
            .iter()
            .find(|w| w.id == id)
            .map(|w| {
                w.tabs
                    .iter()
                    .map(|t| (t.id, t.preview_path.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let deleted_tab_ids: Vec<TabId> = deleted_tabs.iter().map(|(tid, _)| *tid).collect();
        if self.session.delete_workspace(id, now_ms) {
            let mut interrupted_any = false;
            for (tid, preview_path) in &deleted_tabs {
                let tid = *tid;
                for track in self.download_rows.values() {
                    if track.tab_id == tid && track.in_progress {
                        interrupted_any = true;
                        if !self.is_private {
                            if let (Some(ref db), Some(row_id)) = (&self.db, track.db_row_id) {
                                let _ = db.update_download_progress(
                                    row_id,
                                    track.bytes_received as i64,
                                    track.total_bytes.map(|t| t as i64),
                                );
                                let _ = db.update_download_status(row_id, "interrupted");
                            }
                        }
                    }
                }
                self.sleep.cancel_grace(tid);
                self.webview.cancel_downloads_for_tab(tid);
                self.webview.close_tab(tid);
                self.loaded_home_tabs.remove(&tid);
                self.reader_mode_tabs.remove(&tid);
                self.tab_favicons.remove(&tid);
                self.crashed_tab_info.remove(&tid);
                self.tab_status_text.remove(&tid);
                self.tab_loading_progress.remove(&tid);
                self.last_preview_capture.remove(&tid);
                self.last_recorded_history.remove(&tid);
                self.pending_nav_dir.remove(&tid);
                self.history_desynced_tabs.remove(&tid);
                self.pending_history_jump.remove(&tid);
                self.download_rows.retain(|_, track| track.tab_id != tid);
                if let Some(path) = preview_path {
                    let _ = std::fs::remove_file(path);
                }
            }
            self.session_dirty = true;
            self.clear_pending_permissions_for_tabs(&deleted_tab_ids);
            self.sync_after_workspace_change();
            if interrupted_any {
                self.refresh_downloads_popover_if_open();
                self.refresh_open_internal_tabs(Some(DOWNLOADS_PAGE_URL));
            }
        }
        self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
    }

    pub(super) fn switch_workspace_by_id(&mut self, ws_id: u64) {
        if ws_id == self.session.active_workspace_id() {
            return;
        }
        self.session_dirty = true;
        if self.html_fullscreen {
            self.html_fullscreen_tab = None;
            let user_fs = self.user_fullscreen;
            self.set_fullscreen_state(user_fs, false);
        }
        if self.url_edit_active {
            self.cancel_url_edit(true);
        }
        let now_ms = now_epoch_ms();
        let old_visible = self.session.visible_tab_ids();
        self.capture_visible_previews(&old_visible);
        let candidates = self.session.switch_workspace(ws_id, now_ms);
        self.sleep
            .cancel_grace_for_workspace(self.session.active_workspace());
        self.sleep.schedule_workspace_grace(
            candidates.iter().copied(),
            now_ms,
            self.settings.workspace_grace_seconds,
        );
        let new_visible = self.session.visible_tab_ids();
        for prev_id in old_visible {
            if !new_visible.contains(&prev_id) {
                self.webview.set_tab_visible(prev_id, false, true);
            }
        }
        for cand_id in candidates {
            if !new_visible.contains(&cand_id) {
                self.webview.set_tab_visible(cand_id, false, true);
            }
        }
        self.dismiss_popups();
        self.sync_after_workspace_change();
    }

    pub(super) fn toggle_sidebar(&mut self) {
        self.cancel_sidebar_hover_timers();
        self.sidebar_hover_open = false;
        self.settings.sidebar_expanded = !self.settings.sidebar_expanded;
        self.save_settings_if_normal();
        let target = if self.settings.sidebar_expanded {
            1.0
        } else {
            0.0
        };
        if self.settings.tab_bar_position == TabBarPosition::Top {
            self.motion.sidebar_progress.snap(target);
        } else {
            self.motion
                .sidebar_progress
                .set_target(target, ChromeMotionState::SIDEBAR_DURATION_SECS);
            self.ensure_anim_timer();
        }
        self.sync_layout_and_views();
        self.invalidate();
    }

    pub(super) fn toggle_split_view(&mut self) {
        let now_ms = now_epoch_ms();
        let old_visible = self.session.visible_tab_ids();
        let prev_tab_count = self.session.active_workspace().tabs.len();
        self.capture_visible_previews(&old_visible);
        let enabled = self.session.toggle_split_view(now_ms);
        if enabled && self.session.active_workspace().tabs.len() > prev_tab_count {
            if let Some(right_id) = self.session.active_workspace().split.map(|s| s.right) {
                if let Some(url) = self.session.tab(right_id).map(|t| t.url.clone()) {
                    let initial_zoom = self.resolve_zoom_for_url(&url);
                    if let Some(tab) = self.session.tab_mut(right_id) {
                        tab.zoom_factor = initial_zoom;
                    }
                }
            }
        }
        self.session_dirty = true;
        let new_visible = self.session.visible_tab_ids();
        for prev_id in old_visible {
            if !new_visible.contains(&prev_id) {
                self.webview.set_tab_visible(prev_id, false, true);
            }
        }
        self.sync_layout_and_views();
        self.sync_active_tab_indicator_target(false);
        self.ensure_visible_tabs_mounted();
        self.reset_find_match_count_if_visible();
        self.sync_url_display();
        self.refresh_bookmark_star_state();
        self.refresh_password_match_cache();
        self.sync_status_pill();
        self.invalidate();
    }

    pub(super) fn navigate_history_home(&mut self, tab_id: TabId, dir: i8) -> bool {
        let target_route = self.session.tab(tab_id).and_then(|t| {
            if dir < 0 && t.history.can_go_back() {
                t.history
                    .entries
                    .get(t.history.index - 1)
                    .and_then(|u| canonical_internal_url(u))
            } else if dir > 0 && t.history.can_go_forward() {
                t.history
                    .entries
                    .get(t.history.index + 1)
                    .and_then(|u| canonical_internal_url(u))
            } else {
                None
            }
        });
        let Some(route) = target_route else {
            return false;
        };
        let old_url = self
            .session
            .tab(tab_id)
            .map(|t| t.url.clone())
            .unwrap_or_default();
        if let Some(tab) = self.session.tab_mut(tab_id) {
            let stepped = if dir < 0 {
                tab.history.go_back()
            } else {
                tab.history.go_forward()
            };
            if stepped.is_some() {
                tab.url = route.to_string();
                tab.title = Self::internal_page_title(route).to_string();
                tab.crashed = false;
                tab.form_dirty = false;
            }
        }
        let _ = self.apply_site_zoom_if_host_changed(tab_id, &old_url, route);
        self.session_dirty = true;
        self.reader_mode_tabs.remove(&tab_id);
        self.pending_nav_dir.remove(&tab_id);
        self.pending_history_jump.remove(&tab_id);
        self.loaded_home_tabs.insert(tab_id);
        self.tab_favicons.remove(&tab_id);
        if !self.wake_tab_if_sleeping(tab_id) {
            let html = self.render_internal_page(route, tab_id);
            self.webview.navigate_to_html(tab_id, &html);
        }
        self.sync_url_display();
        self.refresh_password_match_cache();
        self.refresh_bookmark_star_state();
        self.sync_layout_and_views();
        self.invalidate();
        true
    }

    pub(super) fn go_back(&mut self) {
        let tab_id = self.session.focused_tab_id();
        if !self
            .session
            .tab(tab_id)
            .is_some_and(|t| t.history.can_go_back())
        {
            return;
        }
        if self.navigate_history_home(tab_id, -1) {
            return;
        }
        let currently_internal = self
            .session
            .tab(tab_id)
            .is_some_and(|t| is_internal_url(&t.url));
        let desynced = self.history_desynced_tabs.contains(&tab_id);
        if !currently_internal && !desynced && self.webview.go_back(tab_id) {
            self.session_dirty = true;
            self.pending_history_jump.remove(&tab_id);
            self.pending_nav_dir.insert(tab_id, -1);
            return;
        }
        let old_url = self
            .session
            .tab(tab_id)
            .map(|t| t.url.clone())
            .unwrap_or_default();
        let fallback = self.session.tab_mut(tab_id).and_then(|t| {
            let prev = t.history.go_back()?.to_string();
            let new_idx = t.history.index;
            t.url = prev.clone();
            t.crashed = false;
            t.form_dirty = false;
            if let Some(route) = canonical_internal_url(&prev) {
                t.title = Self::internal_page_title(route).to_string();
            }
            Some((prev, new_idx))
        });
        if let Some((url, new_idx)) = fallback {
            self.session_dirty = true;
            let _ = self.apply_site_zoom_if_host_changed(tab_id, &old_url, &url);
            self.pending_nav_dir.remove(&tab_id);
            if let Some(route) = canonical_internal_url(&url) {
                self.pending_history_jump.remove(&tab_id);
                self.loaded_home_tabs.insert(tab_id);
                self.tab_favicons.remove(&tab_id);
                if !self.wake_tab_if_sleeping(tab_id) {
                    let html = self.render_internal_page(route, tab_id);
                    self.webview.navigate_to_html(tab_id, &html);
                }
            } else {
                self.loaded_home_tabs.remove(&tab_id);
                self.load_tab_favicon_from_cache(tab_id, &url);
                self.pending_history_jump.insert(tab_id, new_idx);
                if !self.wake_tab_if_sleeping(tab_id) {
                    self.webview.navigate(tab_id, &url);
                }
            }
            self.reset_find_match_count_if_visible();
            self.sync_url_display();
            self.refresh_password_match_cache();
            self.refresh_bookmark_star_state();
            self.sync_layout_and_views();
            self.invalidate();
        }
    }

    pub(super) fn go_forward(&mut self) {
        let tab_id = self.session.focused_tab_id();
        if !self
            .session
            .tab(tab_id)
            .is_some_and(|t| t.history.can_go_forward())
        {
            return;
        }
        if self.navigate_history_home(tab_id, 1) {
            return;
        }
        let currently_internal = self
            .session
            .tab(tab_id)
            .is_some_and(|t| is_internal_url(&t.url));
        let desynced = self.history_desynced_tabs.contains(&tab_id);
        if !currently_internal && !desynced && self.webview.go_forward(tab_id) {
            self.session_dirty = true;
            self.pending_history_jump.remove(&tab_id);
            self.pending_nav_dir.insert(tab_id, 1);
            return;
        }
        let old_url = self
            .session
            .tab(tab_id)
            .map(|t| t.url.clone())
            .unwrap_or_default();
        let fallback = self.session.tab_mut(tab_id).and_then(|t| {
            let next = t.history.go_forward()?.to_string();
            let new_idx = t.history.index;
            t.url = next.clone();
            t.crashed = false;
            t.form_dirty = false;
            if let Some(route) = canonical_internal_url(&next) {
                t.title = Self::internal_page_title(route).to_string();
            }
            Some((next, new_idx))
        });
        if let Some((url, new_idx)) = fallback {
            self.session_dirty = true;
            let _ = self.apply_site_zoom_if_host_changed(tab_id, &old_url, &url);
            self.pending_nav_dir.remove(&tab_id);
            if let Some(route) = canonical_internal_url(&url) {
                self.pending_history_jump.remove(&tab_id);
                self.loaded_home_tabs.insert(tab_id);
                self.tab_favicons.remove(&tab_id);
                if !self.wake_tab_if_sleeping(tab_id) {
                    let html = self.render_internal_page(route, tab_id);
                    self.webview.navigate_to_html(tab_id, &html);
                }
            } else {
                self.loaded_home_tabs.remove(&tab_id);
                self.load_tab_favicon_from_cache(tab_id, &url);
                self.pending_history_jump.insert(tab_id, new_idx);
                if !self.wake_tab_if_sleeping(tab_id) {
                    self.webview.navigate(tab_id, &url);
                }
            }
            self.reset_find_match_count_if_visible();
            self.sync_url_display();
            self.refresh_password_match_cache();
            self.refresh_bookmark_star_state();
            self.sync_layout_and_views();
            self.invalidate();
        }
    }

    pub(super) fn reload_tab_by_id(&mut self, tab_id: TabId, bypass_cache: bool) {
        self.reader_mode_tabs.remove(&tab_id);
        if let Some(tab) = self.session.tab_mut(tab_id) {
            tab.form_dirty = false;
        }
        if self.wake_tab_if_sleeping(tab_id) {
            return;
        }
        let route_opt = self
            .session
            .tab(tab_id)
            .and_then(|t| canonical_internal_url(&t.url));
        if let Some(route) = route_opt {
            if route == CRASH_PAGE_URL {
                if let Some((crashed_url, _)) = self.crashed_tab_info.remove(&tab_id) {
                    if !crashed_url.is_empty() {
                        self.navigate_tab(tab_id, &crashed_url);
                        return;
                    }
                }
            }
            self.loaded_home_tabs.insert(tab_id);
            self.tab_favicons.remove(&tab_id);
            let html = self.render_internal_page(route, tab_id);
            self.webview.navigate_to_html(tab_id, &html);
        } else if bypass_cache {
            self.webview.reload_bypass_cache(tab_id);
        } else {
            self.webview.reload(tab_id);
        }
    }

    pub(super) fn reload_focused_tab(&mut self) {
        let tab_id = self.session.focused_tab_id();
        self.reload_tab_by_id(tab_id, false);
    }

    pub(super) fn adjust_zoom(&mut self, delta: Option<f64>) {
        let tab_id = self.session.focused_tab_id();
        let default_zoom = self.settings.default_zoom_factor();
        let Some((new_zoom, tab_url)) = self.session.tab_mut(tab_id).map(|tab| {
            let z = match delta {
                Some(d) => (tab.zoom_factor + d).clamp(MIN_ZOOM, MAX_ZOOM),
                None => default_zoom,
            };
            tab.zoom_factor = z;
            (z, tab.url.clone())
        }) else {
            return;
        };
        if !self.is_private {
            if let (Some(ref db), Some(host)) = (&self.db, normalize_site_zoom_host(&tab_url)) {
                db.set_site_zoom_with_default(&host, new_zoom, default_zoom);
            }
        }
        self.session_dirty = true;
        self.webview.set_zoom(tab_id, new_zoom);
        self.sync_layout_and_views();
        self.invalidate();
    }

    pub(super) fn resolve_screenshot_dir(&self) -> PathBuf {
        if let Some(custom) = self
            .settings
            .download_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let pb = PathBuf::from(custom);
            if pb.is_dir() {
                return pb;
            }
        }
        resolve_default_downloads_dir()
    }

    pub(super) fn take_screenshot(&mut self) {
        let tab_id = self.session.focused_tab_id();
        let dir = self.resolve_screenshot_dir();
        let (y, m, d, hh, mm, ss) = local_timestamp_ymdhms();
        let filename = format_screenshot_filename(y, m, d, hh, mm, ss);
        self.webview.capture_screenshot_png(tab_id, dir, filename);
    }

    pub(super) fn toggle_bookmark_for_tab(&mut self, tab_id: TabId) {
        if self.is_private {
            return;
        }
        let Some(tab) = self.session.tab(tab_id) else {
            return;
        };
        if extract_domain(&tab.url).is_none() {
            return;
        }
        if let Some(ref db) = self.db {
            if db.is_bookmarked(&tab.url).unwrap_or(false) {
                let _ = db.remove_bookmark(&tab.url);
            } else {
                let _ = db.add_bookmark(&tab.url, &tab.title, now_epoch_ms() as i64);
            }
            self.reload_bookmark_bar_entries();
            self.refresh_open_home_tabs();
            self.invalidate();
        }
    }

    pub(super) fn toggle_bookmark(&mut self) {
        self.open_bookmark_popover_for_focused();
    }

    pub(super) fn spawn_normal_window(&self) {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).arg("--new-window").spawn();
        }
    }

    pub(super) fn spawn_private_window(&self) {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).arg("--private").spawn();
        }
    }

    pub(super) fn spawn_private_window_with_url(&self, url: &str) {
        let Some(valid) = crate::home_page::validate_http_url(url) else {
            return;
        };
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe)
                .arg("--private")
                .arg("--")
                .arg(valid)
                .spawn();
        }
    }

    pub(super) fn build_transferred_tab_payload(
        &self,
        tab_id: TabId,
        screen_pos: Option<(i32, i32)>,
    ) -> Option<crate::single_instance::TransferredTabPayload> {
        let tab = self.session.tab(tab_id)?;
        let (screen_x, screen_y) = screen_pos.unwrap_or((i32::MIN, i32::MIN));
        Some(crate::single_instance::TransferredTabPayload {
            url: tab.url.clone(),
            title: tab.title.clone(),
            pinned: tab.pinned,
            muted: tab.muted,
            zoom_factor: tab.zoom_factor,
            scroll_y: tab.scroll_y,
            history_entries: tab.history.entries.clone(),
            history_index: tab.history.index,
            screen_x,
            screen_y,
        })
    }

    pub(super) fn detach_tab_to_new_window(
        &mut self,
        tab_id: TabId,
        drop_screen_pos: Option<(i32, i32)>,
    ) {
        if self.session.meaningful_open_tab_count() <= 1 {
            self.show_toast("Penceredeki son sekme ayrılamaz");
            return;
        }
        let Some(tab) = self.session.tab(tab_id) else {
            return;
        };
        if tab.active_download {
            self.show_toast("Aktif indirme devam ederken sekme ayrılamaz");
            return;
        }
        if tab.form_dirty {
            self.deferred_ops.push(DeferredWinOp::ConfirmDetachDirtyTab {
                tab_id,
                drop_screen_pos,
            });
            return;
        }
        self.finish_detach_tab_to_new_window(tab_id, drop_screen_pos);
    }

    pub(super) fn finish_detach_tab_to_new_window(
        &mut self,
        tab_id: TabId,
        drop_screen_pos: Option<(i32, i32)>,
    ) {
        if self.session.meaningful_open_tab_count() <= 1 {
            self.show_toast("Penceredeki son sekme ayrılamaz");
            return;
        }
        let Some((tab_url, active_download)) = self
            .session
            .tab(tab_id)
            .map(|t| (t.url.clone(), t.active_download))
        else {
            return;
        };
        if active_download {
            self.show_toast("Aktif indirme devam ederken sekme ayrılamaz");
            return;
        }
        let payload_file = self
            .build_transferred_tab_payload(tab_id, drop_screen_pos)
            .and_then(|p| crate::single_instance::write_detach_tab_payload_file(&p));
        if !spawn_detached_tab_window(
            &tab_url,
            self.is_private,
            drop_screen_pos,
            payload_file.as_deref(),
        ) {
            if let Some(path) = payload_file {
                let _ = std::fs::remove_file(path);
            }
            self.show_toast("Yeni pencere açılamadı");
            return;
        }
        self.close_tab_by_id_full(tab_id, true, true, false);
        self.flush_session_if_primary();
        self.exit_html_fullscreen_if_tab_hidden();
        self.reset_find_match_count_if_visible();
        self.show_toast("Sekme yeni pencereye taşındı");
    }

    pub(super) fn merge_tab_to_window(
        &mut self,
        tab_id: TabId,
        target_hwnd: HWND,
        drop_screen_pos: Option<(i32, i32)>,
    ) {
        let Some(tab) = self.session.tab(tab_id) else {
            return;
        };
        if tab.active_download {
            self.show_toast("Aktif indirme devam ederken sekme birleştirilemez");
            return;
        }
        if tab.form_dirty {
            self.deferred_ops.push(DeferredWinOp::ConfirmMergeDirtyTab {
                tab_id,
                target_hwnd,
                drop_screen_pos,
            });
            return;
        }
        self.finish_merge_tab_to_window(tab_id, target_hwnd, drop_screen_pos);
    }

    pub(super) fn finish_merge_tab_to_window(
        &mut self,
        tab_id: TabId,
        target_hwnd: HWND,
        drop_screen_pos: Option<(i32, i32)>,
    ) {
        let Some(active_download) = self.session.tab(tab_id).map(|t| t.active_download) else {
            return;
        };
        if active_download {
            self.show_toast("Aktif indirme devam ederken sekme birleştirilemez");
            return;
        }
        let was_last_meaningful = self.session.meaningful_open_tab_count() <= 1;
        let Some(payload) = self.build_transferred_tab_payload(tab_id, drop_screen_pos) else {
            return;
        };
        if !send_merge_tab_copydata(self.hwnd, target_hwnd, self.is_private, &payload) {
            self.show_toast("Sekme diğer pencereye birleştirilemedi");
            return;
        }
        if was_last_meaningful {
            self.sleep.cancel_grace(tab_id);
            self.webview.close_tab(tab_id);
            self.pending_nav_dir.remove(&tab_id);
            self.history_desynced_tabs.remove(&tab_id);
            self.pending_history_jump.remove(&tab_id);
            self.loaded_home_tabs.remove(&tab_id);
            self.reader_mode_tabs.remove(&tab_id);
            self.tab_favicons.remove(&tab_id);
            self.crashed_tab_info.remove(&tab_id);
            self.tab_status_text.remove(&tab_id);
            self.tab_loading_progress.remove(&tab_id);
            self.last_preview_capture.remove(&tab_id);
            self.last_recorded_history.remove(&tab_id);
            self.clear_pending_permissions_for_tabs(&[tab_id]);
            self.closing_after_merge = true;
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        } else {
            self.close_tab_by_id_full(tab_id, true, true, false);
            self.flush_session_if_primary();
            self.exit_html_fullscreen_if_tab_hidden();
            self.reset_find_match_count_if_visible();
            self.show_toast("Sekme diğer pencereye birleştirildi");
        }
    }

    pub(super) fn set_animation_speed(&mut self, speed: AnimationSpeed) {
        self.settings.animation_speed = speed;
        self.motion.set_speed_scale(speed.duration_scale());
        self.deferred_ops
            .push(DeferredWinOp::SetPopupAnimationsEnabled(
                self.popup_animations_enabled(),
            ));
        if speed == AnimationSpeed::Off {
            self.tab_loading_progress
                .retain(|_, lb| lb.fade_elapsed.is_none());
            self.tab_scroll_offset = self.motion.tab_scroll.value().round() as i32;
            if self.anim_timer_running {
                self.anim_timer_running = false;
                self.deferred_ops.push(DeferredWinOp::StopAnimTimer);
            }
        }
        self.save_settings_if_normal();
        self.sync_layout_and_views();
        self.invalidate();
        self.refresh_settings_popover();
        self.patch_open_settings_tabs(serde_json::json!({
            "animation_speed": speed,
        }));
        self.refresh_non_settings_internal_tabs();
    }

    pub(super) fn set_game_flow_mode(&mut self, enabled: bool) {
        self.settings.game_flow_mode = enabled;
        self.save_settings_if_normal();
        self.deferred_ops
            .push(DeferredWinOp::SetPopupAnimationsEnabled(
                self.popup_animations_enabled(),
            ));
        if enabled {
            let due = self
                .sleep
                .sleep_all_inactive_now(&self.session, &self.settings);
            for tid in due {
                let preview = self.preview_path_for(tid);
                self.loaded_home_tabs.remove(&tid);
                self.webview.prepare_and_sleep_tab(tid, preview, true);
            }
            self.pending_hover = None;
            self.hovered_preview_tab = None;
            self.deferred_ops
                .push(DeferredWinOp::CancelHoverTimerAndHide);
            self.motion.snap_all();
            self.tab_loading_progress
                .retain(|_, lb| lb.fade_elapsed.is_none());
            self.tab_scroll_offset = self.motion.tab_scroll.value().round() as i32;
            if self.anim_timer_running {
                self.anim_timer_running = false;
                self.deferred_ops.push(DeferredWinOp::StopAnimTimer);
            }
        }
        self.sync_layout_and_views();
        self.refresh_open_internal_tabs(None);
        self.invalidate();
    }

    pub(super) fn toggle_game_flow_mode(&mut self) {
        self.set_game_flow_mode(!self.settings.game_flow_mode);
    }

    pub(super) fn set_fullscreen_state(&mut self, user: bool, html: bool) {
        let was_fs = self.is_fullscreen();
        let was_html = self.html_fullscreen;
        self.user_fullscreen = user;
        self.html_fullscreen = html;
        if !html {
            self.html_fullscreen_tab = None;
        }
        let now_fs = self.is_fullscreen();
        if was_fs == now_fs {
            if was_html != html {
                self.sync_layout_and_views();
                if !html {
                    self.ensure_visible_tabs_mounted();
                }
                self.sync_status_pill();
                self.invalidate();
            }
            return;
        }

        self.dismiss_popups();
        if now_fs {
            self.cancel_sidebar_hover_timers();
            self.sidebar_hover_open = false;
            let mut wp = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            if unsafe { GetWindowPlacement(self.hwnd, &mut wp) }.is_ok() {
                self.saved_placement = Some(wp);
            }
            let orig_style = unsafe { GetWindowLongPtrW(self.hwnd, GWL_STYLE) };
            self.saved_style = Some(orig_style);
            let fs_style = orig_style & !((WS_THICKFRAME.0 | WS_MAXIMIZE.0) as isize);
            if self.url_edit_active {
                self.url_edit_active = false;
                self.deferred_ops.push(DeferredWinOp::HideUrlEdit {
                    focus_webview: None,
                });
            }
            let mon_rect = monitor_full_rect(self.hwnd);
            self.deferred_ops.push(DeferredWinOp::EnterFullscreen {
                style: fs_style,
                bounds: mon_rect,
            });
        } else {
            self.deferred_ops.push(DeferredWinOp::ExitFullscreen {
                style: self.saved_style.take(),
                placement: self.saved_placement.take(),
            });
        }
        self.apply_dwm_attributes();
        self.sync_layout_and_views();
        if !html {
            self.ensure_visible_tabs_mounted();
        }
        self.sync_active_tab_indicator_target(false);
        self.sync_status_pill();
        self.invalidate();
    }

    pub(super) fn toggle_pin_tab(&mut self, tab_id: TabId) {
        if self.session.toggle_pin(tab_id) {
            self.session_dirty = true;
            self.sync_layout_and_views();
            self.ensure_active_tab_scrolled_into_view();
            self.sync_active_tab_indicator_target(true);
            self.sync_status_pill();
            self.invalidate();
        }
    }

    pub(super) fn handle_action(&mut self, action: BrowserAction) {
        if self.url_edit_active
            && matches!(
                action,
                BrowserAction::CloseTab
                    | BrowserAction::ReopenClosedTab
                    | BrowserAction::NextTab
                    | BrowserAction::PrevTab
                    | BrowserAction::JumpToTab(_)
                    | BrowserAction::SwitchWorkspace(_)
                    | BrowserAction::PrevWorkspace
                    | BrowserAction::NextWorkspace
                    | BrowserAction::ClearBrowsingData
                    | BrowserAction::ToggleSplitView
                    | BrowserAction::Reload
                    | BrowserAction::HardReload
                    | BrowserAction::GoBack
                    | BrowserAction::GoForward
                    | BrowserAction::GoHome
                    | BrowserAction::OpenCommandPalette
                    | BrowserAction::OpenTabSearch
                    | BrowserAction::ToggleReaderMode
                    | BrowserAction::OpenHistory
                    | BrowserAction::OpenDownloads
                    | BrowserAction::OpenSettingsPage
                    | BrowserAction::CopyCleanUrl
                    | BrowserAction::OpenPasswordAutofill
                    | BrowserAction::OpenShortcuts
            )
        {
            self.cancel_url_edit(!matches!(
                action,
                BrowserAction::OpenCommandPalette
                    | BrowserAction::OpenTabSearch
                    | BrowserAction::OpenPasswordAutofill
            ));
        }
        if matches!(
            action,
            BrowserAction::Reload
                | BrowserAction::HardReload
                | BrowserAction::GoBack
                | BrowserAction::GoForward
                | BrowserAction::GoHome
        ) {
            self.dismiss_tab_scoped_popovers();
        }
        match action {
            BrowserAction::NewTab => {
                let url = self.settings.resolved_new_tab_url();
                let focus = url == HOME_PAGE_URL || url == "about:blank";
                self.open_new_tab_ex(url, !focus);
                if focus {
                    self.focus_url_bar_with_options(true, Some(String::new()));
                } else if self.url_edit_active {
                    self.cancel_url_edit(true);
                }
            }
            BrowserAction::NewNormalWindow => self.spawn_normal_window(),
            BrowserAction::CloseTab => {
                let focused = self.session.focused_tab_id();
                self.close_tab_by_id(focused);
            }
            BrowserAction::ReopenClosedTab => self.reopen_closed_tab(),
            BrowserAction::NextTab => {
                if self.settings.ctrl_tab_mru && self.session.active_workspace().tabs.len() >= 2 {
                    self.step_mru_tab_switcher(1);
                } else {
                    self.cycle_tab(1);
                }
            }
            BrowserAction::PrevTab => {
                if self.settings.ctrl_tab_mru && self.session.active_workspace().tabs.len() >= 2 {
                    self.step_mru_tab_switcher(-1);
                } else {
                    self.cycle_tab(-1);
                }
            }
            BrowserAction::JumpToTab(idx) => self.jump_to_tab(idx),
            BrowserAction::SwitchWorkspace(idx) => self.switch_workspace_by_index(idx),
            BrowserAction::PrevWorkspace => self.cycle_workspace(-1),
            BrowserAction::NextWorkspace => self.cycle_workspace(1),
            BrowserAction::ClearBrowsingData => self.open_clear_browsing_data_section(),
            BrowserAction::FocusUrlBar => self.focus_url_bar_with_options(true, None),
            BrowserAction::CopyCleanUrl => {
                let focused = self.session.focused_tab_id();
                self.copy_clean_url_for_tab(focused);
            }
            BrowserAction::OpenPasswordAutofill => {
                if !self.is_private {
                    let anchor = if !self.layout.passwords_btn.is_empty() {
                        self.layout.passwords_btn
                    } else {
                        self.layout.url_box
                    };
                    if !anchor.is_empty() {
                        self.on_passwords_clicked(anchor);
                    }
                }
            }
            BrowserAction::OpenShortcuts => self.open_shortcuts_section(),
            BrowserAction::OpenCommandPalette => self.open_command_palette(),
            BrowserAction::OpenTabSearch => self.open_tab_search(),
            BrowserAction::ToggleReaderMode => self.toggle_reader_mode(),
            BrowserAction::OpenHistory => self.open_or_focus_internal_page(HISTORY_PAGE_URL),
            BrowserAction::OpenDownloads => {
                self.open_or_focus_internal_page(DOWNLOADS_PAGE_URL);
            }
            BrowserAction::OpenSettingsPage => {
                self.open_or_focus_internal_page(SETTINGS_PAGE_URL);
            }
            BrowserAction::PrintPage => {
                let focused = self.session.focused_tab_id();
                self.webview.print_tab(focused);
            }
            BrowserAction::SavePage => {
                let focused = self.session.focused_tab_id();
                self.webview.save_page_as(focused);
            }
            BrowserAction::TakeScreenshot => self.take_screenshot(),
            BrowserAction::ViewSource => {
                let focused = self.session.focused_tab_id();
                if let Some(url) = self.session.tab(focused).map(|t| t.url.clone()) {
                    if url.starts_with("http://") || url.starts_with("https://") {
                        self.open_new_tab(format!("view-source:{url}"));
                    }
                }
            }
            BrowserAction::ToggleSidebar => self.toggle_sidebar(),
            BrowserAction::ToggleSplitView => self.toggle_split_view(),
            BrowserAction::OpenFindBar => self.on_find_bar_requested(),
            BrowserAction::FindNext => self.trigger_find_step(true),
            BrowserAction::FindPrev => self.trigger_find_step(false),
            BrowserAction::Reload => self.reload_focused_tab(),
            BrowserAction::HardReload => {
                let focused = self.session.focused_tab_id();
                self.reload_tab_by_id(focused, true);
            }
            BrowserAction::TogglePinTab => {
                let focused = self.session.focused_tab_id();
                self.toggle_pin_tab(focused);
            }
            BrowserAction::ToggleMuteTab => {
                let focused = self.session.focused_tab_id();
                self.toggle_mute_tab(focused);
            }
            BrowserAction::ToggleGameFlowMode => self.toggle_game_flow_mode(),
            BrowserAction::ZoomIn => self.adjust_zoom(Some(ZOOM_STEP)),
            BrowserAction::ZoomOut => self.adjust_zoom(Some(-ZOOM_STEP)),
            BrowserAction::ZoomReset => self.adjust_zoom(None),
            BrowserAction::ToggleBookmark => self.toggle_bookmark(),
            BrowserAction::ToggleBookmarksBar => self.toggle_bookmarks_bar(),
            BrowserAction::OpenPrivateWindow => self.spawn_private_window(),
            BrowserAction::ToggleFullscreen => {
                if self.html_fullscreen {
                    for tab_id in self.session.visible_tab_ids() {
                        self.webview.exit_fullscreen(tab_id);
                    }
                    self.set_fullscreen_state(false, false);
                } else {
                    self.set_fullscreen_state(!self.user_fullscreen, false);
                }
            }
            BrowserAction::OpenDevTools => {
                let focused = self.session.focused_tab_id();
                self.webview.open_devtools(focused);
            }
            BrowserAction::GoBack => self.go_back(),
            BrowserAction::GoForward => self.go_forward(),
            BrowserAction::GoHome => {
                let focused = self.session.focused_tab_id();
                let target_url = self.settings.resolved_homepage_url();
                self.navigate_tab(focused, &target_url);
            }
            BrowserAction::Escape => {
                if self.url_edit_active {
                    self.cancel_url_edit(true);
                } else if self.popup_open_flag.get() {
                    if let Some(active) = self.active_permission_request.take() {
                        let _ = self
                            .webview
                            .resolve_permission(active.request_id, PermissionDecision::Dismiss);
                    }
                    self.set_last_popover_kind(None);
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                    self.maybe_arm_sidebar_hover_collapse_from_cursor();
                    if !self.url_edit_active {
                        self.show_next_permission_popover();
                    }
                } else if self.find_visible_flag.get() {
                    self.close_find_bar();
                } else if self.user_fullscreen {
                    let html = self.html_fullscreen;
                    self.set_fullscreen_state(false, html);
                } else {
                    self.dismiss_popups();
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Task 10 (`PopupHost`) wiring & action dispatch
    // ------------------------------------------------------------------

}
