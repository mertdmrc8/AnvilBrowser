use std::collections::BTreeSet;

use crate::adblock_engine::AdblockService;
use crate::session::{NavHistory, SplitPane, SplitState, TabId};
use crate::ui::layout::{scale_px, Rect};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserAction {
    NewTab,
    CloseTab,
    ReopenClosedTab,
    NextTab,
    PrevTab,
    /// 0-based tab index (`Ctrl+1` -> `0`, ..., `Ctrl+9` -> `8`).
    JumpToTab(usize),
    FocusUrlBar,
    ToggleSidebar,
    ToggleSplitView,
    OpenFindBar,
    Reload,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToggleBookmark,
    OpenPrivateWindow,
    ToggleFullscreen,
    OpenDevTools,
    GoBack,
    GoForward,
    Escape,
}

const VK_TAB: u16 = 0x09;
const VK_ESCAPE: u16 = 0x1B;
const VK_LEFT: u16 = 0x25;
const VK_RIGHT: u16 = 0x27;
const VK_0: u16 = 0x30;
const VK_1: u16 = 0x31;
const VK_9: u16 = 0x39;
const VK_B: u16 = 0x42;
const VK_D: u16 = 0x44;
const VK_F: u16 = 0x46;
const VK_L: u16 = 0x4C;
const VK_N: u16 = 0x4E;
const VK_R: u16 = 0x52;
const VK_S: u16 = 0x53;
const VK_T: u16 = 0x54;
const VK_W: u16 = 0x57;
const VK_NUMPAD0: u16 = 0x60;
const VK_ADD: u16 = 0x6B;
const VK_SUBTRACT: u16 = 0x6D;
const VK_F5: u16 = 0x74;
const VK_F11: u16 = 0x7A;
const VK_F12: u16 = 0x7B;
const VK_OEM_PLUS: u16 = 0xBB;
const VK_OEM_MINUS: u16 = 0xBD;

/// Returns which split pane contains `tab_id`, if any.
pub(crate) fn split_pane_for_tab(split: Option<SplitState>, tab_id: TabId) -> Option<SplitPane> {
    let s = split?;
    if s.left == tab_id {
        Some(SplitPane::Left)
    } else if s.right == tab_id {
        Some(SplitPane::Right)
    } else {
        None
    }
}

/// Maps a Win32 virtual-key code and modifier state to a browser shortcut action.
///
/// Leaves standard text-editing combos (`Ctrl+A/C/V/X/Z`) and unmodified typing keys as `None`
/// so native inputs handle them directly.
pub fn shortcut_to_action(vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<BrowserAction> {
    if ctrl && !shift && !alt {
        return match vk {
            VK_T => Some(BrowserAction::NewTab),
            VK_W => Some(BrowserAction::CloseTab),
            VK_TAB => Some(BrowserAction::NextTab),
            VK_1..=VK_9 => Some(BrowserAction::JumpToTab((vk - VK_1) as usize)),
            VK_L => Some(BrowserAction::FocusUrlBar),
            VK_B => Some(BrowserAction::ToggleSidebar),
            VK_F => Some(BrowserAction::OpenFindBar),
            VK_R => Some(BrowserAction::Reload),
            VK_OEM_PLUS | VK_ADD => Some(BrowserAction::ZoomIn),
            VK_OEM_MINUS | VK_SUBTRACT => Some(BrowserAction::ZoomOut),
            VK_0 | VK_NUMPAD0 => Some(BrowserAction::ZoomReset),
            VK_D => Some(BrowserAction::ToggleBookmark),
            _ => None,
        };
    }

    if ctrl && shift && !alt {
        return match vk {
            VK_T => Some(BrowserAction::ReopenClosedTab),
            VK_TAB => Some(BrowserAction::PrevTab),
            VK_S => Some(BrowserAction::ToggleSplitView),
            VK_N => Some(BrowserAction::OpenPrivateWindow),
            // Allow Ctrl+Shift+= on US/Turkish layouts where '+' sits on the shifted '=' key.
            VK_OEM_PLUS => Some(BrowserAction::ZoomIn),
            _ => None,
        };
    }

    if alt && !ctrl && !shift {
        return match vk {
            VK_LEFT => Some(BrowserAction::GoBack),
            VK_RIGHT => Some(BrowserAction::GoForward),
            _ => None,
        };
    }

    if !ctrl && !shift && !alt {
        return match vk {
            VK_F5 => Some(BrowserAction::Reload),
            VK_F11 => Some(BrowserAction::ToggleFullscreen),
            VK_F12 => Some(BrowserAction::OpenDevTools),
            VK_ESCAPE => Some(BrowserAction::Escape),
            _ => None,
        };
    }

    None
}

/// Computes the native child `EDIT` rectangle inset cleanly inside `url_box` so text
/// never overlaps the left lock/globe icon or the right `"Gizli"` private badge.
///
/// Mirrors `draw_url_box` geometry in `crate::ui::renderer`.
pub fn compute_url_edit_rect(url_box: Rect, dpi_scale: f32, is_private: bool) -> Rect {
    if url_box.is_empty() {
        return Rect::ZERO;
    }
    let dpi = if dpi_scale.is_finite() {
        dpi_scale.clamp(1.0, 4.0)
    } else {
        1.0
    };
    let pad_x = scale_px(9, dpi);
    let icon_sz = scale_px(13, dpi).max(1);
    let text_x = url_box.x + pad_x + icon_sz + scale_px(7, dpi);
    let mut right_limit = url_box.right() - pad_x;
    if is_private && url_box.w >= scale_px(170, dpi) {
        let badge_w = scale_px(42, dpi);
        right_limit = right_limit - badge_w - scale_px(6, dpi);
    }
    let text_w = right_limit - text_x;
    let v_inset = scale_px(3, dpi);
    let edit_h = url_box.h - 2 * v_inset;
    if text_w <= 0 || edit_h <= 0 {
        return Rect::ZERO;
    }
    Rect::new(text_x, url_box.y + v_inset, text_w, edit_h)
}

/// Returns `true` when `AcceleratorKeyPressed` inside WebView2 should intercept `action`.
///
/// `Escape` is intentionally left unhandled inside WebView2 so HTML5 fullscreen exit,
/// Unity Pointer Lock, and web dialogs receive it natively.
pub(crate) fn should_intercept_webview_accelerator(action: BrowserAction) -> bool {
    !matches!(action, BrowserAction::Escape)
}

/// Returns `true` when the main Win32 message loop should consume `Escape` instead of
/// forwarding it to WebView2 (only when URL edit, user `F11` fullscreen, or a popup is active).
pub(crate) fn should_consume_escape(
    url_edit_active: bool,
    user_fullscreen: bool,
    popup_active: bool,
) -> bool {
    url_edit_active || user_fullscreen || popup_active
}

fn nav_urls_equivalent(a: &str, b: &str) -> bool {
    let at = a.trim();
    let bt = b.trim();
    if at == bt {
        return true;
    }
    match (url::Url::parse(at), url::Url::parse(bt)) {
        (Ok(ua), Ok(ub)) => ua == ub,
        _ => false,
    }
}

/// Updates `history` for a `UrlChanged` notification, stepping Back/Forward instead of
/// pushing a duplicate when a native WebView2 `GoBack`/`GoForward` navigation was pending.
pub(crate) fn apply_pending_nav_direction(
    history: &mut NavHistory,
    new_url: &str,
    pending_dir: Option<i8>,
) {
    match pending_dir {
        Some(-1) if history.can_go_back() => {
            if let Some(prev) = history.entries.get(history.index - 1) {
                if nav_urls_equivalent(prev, new_url) {
                    let _ = history.go_back();
                    return;
                }
            }
            history.push_url(new_url);
        }
        Some(1) if history.can_go_forward() => {
            if let Some(next) = history.entries.get(history.index + 1) {
                if nav_urls_equivalent(next, new_url) {
                    let _ = history.go_forward();
                    return;
                }
            }
            history.push_url(new_url);
        }
        _ => history.push_url(new_url),
    }
}

pub(crate) fn step_history_if_about_blank_home(
    history: &mut NavHistory,
    url: &str,
    pending_dir: Option<i8>,
) -> bool {
    if !url.trim().eq_ignore_ascii_case("about:blank") {
        return false;
    }
    let Some(dir) = pending_dir else {
        return false;
    };
    if target_history_is_home(history, dir) {
        if dir < 0 {
            let _ = history.go_back();
        } else {
            let _ = history.go_forward();
        }
        return true;
    }
    false
}

pub(crate) fn target_history_is_home(history: &NavHistory, dir: i8) -> bool {
    if dir < 0 {
        history.can_go_back()
            && history
                .entries
                .get(history.index - 1)
                .is_some_and(|u| u == crate::config::HOME_PAGE_URL)
    } else if dir > 0 {
        history.can_go_forward()
            && history
                .entries
                .get(history.index + 1)
                .is_some_and(|u| u == crate::config::HOME_PAGE_URL)
    } else {
        false
    }
}

pub(crate) fn favicon_source_matches_tab(source_url: &str, tab_url: &str) -> bool {
    match (
        crate::url_input::extract_domain(source_url),
        crate::url_input::extract_domain(tab_url),
    ) {
        (Some(src_dom), Some(tab_dom)) => src_dom == tab_dom,
        _ => false,
    }
}

/// Toggles adblock pause for `page_url`/`clicked_domain` using the same subdomain/`www.`
/// matching semantics as [`AdblockService::is_page_paused`].
///
/// When `page_url` is currently paused, every matching entry is removed so toggling on
/// `www.example.com` cleanly unpauses `example.com`. When enabling pause, strips a single
/// leading `www.` prefix if the remainder still contains a dot.
pub(crate) fn toggle_adblock_paused_domain(
    paused: &mut BTreeSet<String>,
    page_url: &str,
    clicked_domain: &str,
) {
    let normalized_clicked = clicked_domain
        .trim()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let effective_url = if !page_url.trim().is_empty() {
        page_url.to_string()
    } else if !normalized_clicked.is_empty() {
        format!("https://{normalized_clicked}/")
    } else {
        return;
    };

    if AdblockService::is_page_paused(&effective_url, paused) {
        paused.retain(|entry| {
            let mut single = BTreeSet::new();
            single.insert(entry.clone());
            !AdblockService::is_page_paused(&effective_url, &single)
        });
    } else if !normalized_clicked.is_empty() {
        let canonical = normalized_clicked
            .strip_prefix("www.")
            .filter(|rest| rest.contains('.'))
            .unwrap_or(&normalized_clicked)
            .to_string();
        paused.insert(canonical);
    }
}

#[cfg(windows)]
mod win_window {
    use std::cell::{Cell, RefCell};
    use std::collections::{BTreeSet, HashMap, HashSet};
    use std::mem::size_of;
    use std::io::Read as _;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, Receiver};
    use std::sync::{Arc, RwLock};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use windows::Win32::Foundation::{
        COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, S_FALSE, S_OK, WPARAM,
    };
    use windows::Win32::Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_AUTO, DWMSBT_MAINWINDOW,
        DWMWINDOWATTRIBUTE, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
    };
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, ClientToScreen, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint,
        GetMonitorInfoW, InvalidateRect, MonitorFromWindow, ScreenToClient, SetBkColor,
        SetTextColor, StretchDIBits, UpdateWindow, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS,
        FF_SWISS, FW_NORMAL, HDC, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows::Win32::UI::HiDpi::{
        GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE,
        TRACKMOUSEEVENT, VK_CONTROL, VK_MENU, VK_SHIFT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
        GetMessageW, GetWindowLongPtrW, GetWindowPlacement, GetWindowTextLengthW, GetWindowTextW,
        IsChild, IsIconic, IsWindow, IsWindowVisible, IsZoomed, KillTimer, LoadCursorW, LoadImageW,
        PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW, SetCursor, SetTimer,
        SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, SetWindowTextW, ShowWindow,
        TranslateMessage, CS_DBLCLKS, GWL_STYLE, GWLP_USERDATA, HICON, HTBOTTOM, HTBOTTOMLEFT,
        HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
        HWND_TOP, IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_SIZEWE, IMAGE_ICON, LR_DEFAULTCOLOR,
        MINMAXINFO, MSG, NCCALCSIZE_PARAMS, SHOW_WINDOW_CMD, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE,
        SW_RESTORE, SW_SHOW, WINDOWPLACEMENT, WINDOW_EX_STYLE, WM_ACTIVATEAPP, WM_APP,
        WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_COMMAND, WM_COPYDATA, WM_CTLCOLOREDIT, WM_DESTROY,
        WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
        WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVE, WM_NCCALCSIZE, WM_NCDESTROY,
        WM_NCHITTEST, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SETFONT, WM_SIZE, WM_SYSKEYDOWN,
        WM_TIMER, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_MAXIMIZE, WS_MAXIMIZEBOX,
        WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
    };
    use windows_core::{w, HSTRING, PCWSTR};

    use crate::adblock_engine::AdblockService;
    use crate::config::{
        atomic_write_bytes, AppPaths, Settings, StartupBehavior, TabBarPosition, HOME_PAGE_URL,
    };
    use crate::home_page::{self, HomeBookmarkCard, HomeBridgeMessage};
    use crate::lifecycle::SleepCoordinator;
    use crate::memory::measure_browser_tree_ram_mb;
    use crate::passwords;
    use crate::platform::webview::{check_webview2_runtime_version, WebViewEvent, WebViewManager};
    use crate::session::{
        BrowserSession, TabId, TabLifecycleState, DEFAULT_NEW_TAB_URL,
    };
    use crate::single_instance::{decode_copydata_urls, LaunchArgs, MAX_COPYDATA_BYTES};
    use crate::storage::{fold_tr_unicode, AutocompleteKind, BrowserDb};
    use crate::theme::{theme_by_id, Color, ThemeId, ThemeTokens};
    use crate::ui::anim::ChromeMotionState;
    use crate::ui::layout::{
        compute_layout_with_options, hit_test, scale_px, split_ratio_from_x, ChromeLayout,
        HitTarget, LayoutOptions, Rect, TAB_ROW_HEIGHT_LOGICAL,
    };
    use crate::ui::popups::{
        AutocompleteEntry, HoverPreviewData, LibraryTab, PasswordSummary, PopoverData, PopupAction,
        PopupHost, PopupKind, SettingsCategory,
    };
    use crate::ui::renderer::{
        decode_favicon_pixmap, tab_favicon_slot_px, ChromeRenderState, ChromeRenderer,
    };
    use crate::updater::{self, ReleaseInfo, UpdateEvent};
    use crate::url_input::{extract_domain, resolve_omnibox};

    use super::{
        apply_pending_nav_direction, compute_url_edit_rect, favicon_source_matches_tab,
        should_consume_escape, should_intercept_webview_accelerator, shortcut_to_action,
        split_pane_for_tab, step_history_if_about_blank_home, target_history_is_home,
        toggle_adblock_paused_domain, BrowserAction,
    };

    const MAIN_CLASS_NAME: PCWSTR = w!("AnvilBrowserMainWindow");
    const URL_EDIT_SUBCLASS_ID: usize = 1;
    const URL_EDIT_CTRL_ID: usize = 1001;
    const TIMER_ID_MAINTENANCE: usize = 1;
    const TIMER_ID_HOVER_PREVIEW: usize = 2;
    const TIMER_ID_ANIM: usize = 3;
    const MAINTENANCE_INTERVAL_MS: u32 = 2000;
    const HOVER_PREVIEW_DELAY_MS: u32 = 80;
    const ANIM_FRAME_MS: u32 = 16;

    const WM_APP_WEBVIEW_WAKE: u32 = WM_APP + 1;
    const WM_APP_URL_SUBMIT: u32 = WM_APP + 2;
    const WM_APP_URL_CANCEL: u32 = WM_APP + 3;
    const WM_APP_POPUP_ACTION: u32 = WM_APP + 4;
    const WM_APP_ADBLOCK_REFRESH_DONE: u32 = WM_APP + 5;
    const WM_APP_UPDATE_EVENT: u32 = WM_APP + 6;

    const EM_SETSEL: u32 = 0x00B1;
    const EN_SETFOCUS: u32 = 0x0100;
    const EN_CHANGE: u32 = 0x0300;
    const EN_KILLFOCUS: u32 = 0x0200;
    const WM_NCPAINT: u32 = 0x0085;
    const WM_NCACTIVATE: u32 = 0x0086;
    const DWM_BORDER_COLOR_ATTR: i32 = 34;
    const DWM_COLOR_NONE: u32 = 0xFFFF_FFFE;
    const MAX_CSV_IMPORT_BYTES: u64 = 20 * 1024 * 1024;
    const MAX_FAVICON_CACHE_BYTES: usize = 1024 * 1024;
    const MAX_HOME_FAVICON_BYTES: usize = 32 * 1024;
    const ES_AUTOHSCROLL: u32 = 0x0080;
    const ES_LEFT: u32 = 0x0000;

    const MIN_WIN_WIDTH_LOGICAL: i32 = 420;
    const MIN_WIN_HEIGHT_LOGICAL: i32 = 300;
    const DEFAULT_WIN_WIDTH_LOGICAL: i32 = 1280;
    const DEFAULT_WIN_HEIGHT_LOGICAL: i32 = 800;
    const RESIZE_BORDER_LOGICAL: i32 = 6;
    const TAB_DRAG_THRESHOLD_LOGICAL: i32 = 6;
    const ZOOM_STEP: f64 = 0.10;
    const MIN_ZOOM: f64 = 0.25;
    const MAX_ZOOM: f64 = 5.0;
    const URL_PLACEHOLDER_DISPLAY: &str = "Arama yap veya adres yaz...";

    struct ComGuard {
        active: bool,
    }

    impl ComGuard {
        fn init_sta() -> Result<Self, String> {
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            if hr == S_OK || hr == S_FALSE {
                Ok(Self { active: true })
            } else {
                Err(format!("CoInitializeEx failed: {hr:?}"))
            }
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.active {
                unsafe { CoUninitialize() };
            }
        }
    }

    /// GDI resources for the native URL `EDIT` control, stored outside `RefCell<BrowserApp>`
    /// so `WM_CTLCOLOREDIT` always succeeds safely even during re-entrant `ShowWindow`/`SetFocus`.
    struct EditStyle {
        brush: Cell<isize>,
        font: Cell<isize>,
        bg_color: Cell<u32>,
        fg_color: Cell<u32>,
    }

    impl EditStyle {
        fn new() -> Self {
            Self {
                brush: Cell::new(0),
                font: Cell::new(0),
                bg_color: Cell::new(0),
                fg_color: Cell::new(0x00FF_FFFF),
            }
        }

        fn apply(&self, url_edit: HWND, theme: &ThemeTokens, dpi_scale: f32) {
            let fallback = if theme.is_dark {
                Color::hex(0x000000)
            } else {
                Color::hex(0xFFFFFF)
            };
            let base_bg = theme.bg.opaque_over(fallback);
            let input_bg_eff = theme.input_bg.opaque_over(base_bg);
            let bg_ref = color_to_colorref(input_bg_eff);
            let fg_ref = color_to_colorref(theme.fg);
            self.bg_color.set(bg_ref.0);
            self.fg_color.set(fg_ref.0);

            let new_brush = unsafe { CreateSolidBrush(bg_ref) };
            let old_brush = self.brush.replace(new_brush.0 as isize);
            if old_brush != 0 {
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(old_brush as *mut _));
                }
            }

            let font_height = -(scale_px(12, dpi_scale).max(10));
            let new_font = unsafe {
                CreateFontW(
                    font_height,
                    0,
                    0,
                    0,
                    FW_NORMAL.0 as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    CLEARTYPE_QUALITY,
                    ((DEFAULT_PITCH.0) | (FF_SWISS.0)) as u32,
                    w!("Segoe UI"),
                )
            };
            if !new_font.0.is_null() {
                unsafe {
                    let _ = SendMessageW(
                        url_edit,
                        WM_SETFONT,
                        Some(WPARAM(new_font.0 as usize)),
                        Some(LPARAM(1)),
                    );
                }
                let old_font = self.font.replace(new_font.0 as isize);
                if old_font != 0 {
                    unsafe {
                        let _ = DeleteObject(HGDIOBJ(old_font as *mut _));
                    }
                }
            }
            if unsafe { IsWindow(Some(url_edit)).as_bool() } {
                unsafe {
                    let _ = InvalidateRect(Some(url_edit), None, true);
                }
            }
        }

        fn destroy(&self, url_edit: HWND) {
            let old_font = self.font.replace(0);
            if old_font != 0 {
                if unsafe { IsWindow(Some(url_edit)).as_bool() } {
                    unsafe {
                        let _ = SendMessageW(url_edit, WM_SETFONT, Some(WPARAM(0)), Some(LPARAM(0)));
                    }
                }
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(old_font as *mut _));
                }
            }
            let old_brush = self.brush.replace(0);
            if old_brush != 0 {
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(old_brush as *mut _));
                }
            }
        }
    }

    struct TabDragState {
        tab_id: TabId,
        start_x: i32,
        start_y: i32,
        active: bool,
    }

    enum PendingHover {
        TabPreview(TabId, Rect),
        Tooltip(Rect, String),
    }

    struct DownloadTrack {
        tab_id: TabId,
        db_row_id: Option<i64>,
        in_progress: bool,
    }

    enum UpdateUiState {
        Idle,
        Checking,
        UpToDate,
        Available(ReleaseInfo),
        Downloading(ReleaseInfo),
        InstalledPortable,
        Error(String),
    }

    /// Pending Win32 focus/visibility calls executed after releasing `RefMut<BrowserApp>`
    /// so synchronous `WM_SIZE` / `WM_SETFOCUS` / `WM_KILLFOCUS` never trigger borrow conflicts.
    enum DeferredWinOp {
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
        HideFindBar {
            focus_webview: Option<TabId>,
        },
        HideAllPopups,
        PickCsvAndImport,
        PickDownloadDir,
        StartAnimTimer,
        StopAnimTimer,
        DestroyMainWindow,
    }

    pub(crate) struct BrowserApp {
        hwnd: HWND,
        url_edit: HWND,
        window_alive: Arc<AtomicBool>,
        edit_style: Rc<EditStyle>,
        paths: AppPaths,
        is_private: bool,
        settings: Settings,
        session: BrowserSession,
        db: Option<BrowserDb>,
        sleep: SleepCoordinator,
        adblock_shared: Arc<RwLock<AdblockService>>,
        adblock_refreshing: bool,
        adblock_refresh_status: Option<String>,
        adblock_refresh_tx: mpsc::Sender<Result<usize, String>>,
        adblock_refresh_rx: Receiver<Result<usize, String>>,
        update_state: UpdateUiState,
        update_check_silent: bool,
        update_tx: mpsc::Sender<UpdateEvent>,
        update_rx: Receiver<UpdateEvent>,
        paused_domains_shared: Arc<RwLock<BTreeSet<String>>>,
        adblock_enabled_shared: Arc<AtomicBool>,
        webview: WebViewManager,
        event_rx: Receiver<WebViewEvent>,
        popup_action_rx: Receiver<PopupAction>,
        popup_open_flag: Rc<Cell<bool>>,
        hover_visible_flag: Rc<Cell<bool>>,
        find_visible_flag: Rc<Cell<bool>>,
        pending_hover: Option<PendingHover>,
        last_popover_kind: Option<PopupKind>,
        last_settings_anchor: Rect,
        loaded_home_tabs: HashSet<TabId>,
        tab_favicons: HashMap<TabId, tiny_skia::Pixmap>,
        cached_password_match_count: usize,
        password_import_status: Option<String>,
        confirm_clear_passwords_until: Option<Instant>,
        privacy_status: Option<String>,
        renderer: ChromeRenderer,
        layout: ChromeLayout,
        client_w: i32,
        client_h: i32,
        dpi_scale: f32,
        tab_scroll_offset: i32,
        hovered_target: HitTarget,
        hovered_preview_tab: Option<TabId>,
        hovered_tooltip_target: HitTarget,
        tracking_mouse_leave: bool,
        url_edit_active: bool,
        url_display: String,
        dragging_split: bool,
        tab_drag: Option<TabDragState>,
        user_fullscreen: bool,
        html_fullscreen: bool,
        was_maximized: bool,
        saved_placement: Option<WINDOWPLACEMENT>,
        saved_style: Option<isize>,
        ram_mb: u64,
        pending_nav_dir: HashMap<TabId, i8>,
        download_rows: HashMap<u64, DownloadTrack>,
        motion: ChromeMotionState,
        anim_timer_running: bool,
        last_anim_tick: Instant,
        deferred_ops: Vec<DeferredWinOp>,
    }

    struct WindowContext {
        main_hwnd: HWND,
        url_edit: HWND,
        edit_style: Rc<EditStyle>,
        popup_host: PopupHost,
        fullscreen_flag: Cell<bool>,
        suppress_en_change: Cell<bool>,
        pending_url_submit: RefCell<Option<String>>,
        dpi_scale: Cell<f32>,
        app: RefCell<BrowserApp>,
    }

    impl BrowserApp {
        #[allow(clippy::too_many_arguments)]
        fn new(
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
            dpi_scale: f32,
            client_w: i32,
            client_h: i32,
        ) -> Self {
            let now_ms = now_epoch_ms();
            let settings = Settings::load(&paths.settings_file());
            let (session, db) = if is_private {
                (BrowserSession::new_default(now_ms), None)
            } else {
                let loaded_session = match settings.startup_behavior {
                    StartupBehavior::RestoreSession => {
                        BrowserSession::load_cold_start(&paths.session_file(), now_ms)
                            .unwrap_or_else(|_| BrowserSession::new_default(now_ms))
                    }
                    StartupBehavior::OpenHomepage => {
                        let mut s = BrowserSession::new_default(now_ms);
                        let start_url = settings.resolved_homepage_url();
                        let active_id = s.focused_tab_id();
                        let title = if start_url == HOME_PAGE_URL {
                            "Yeni Sekme"
                        } else {
                            ""
                        };
                        s.record_navigation(active_id, &start_url, title);
                        if let Some(tab) = s.tab_mut(active_id) {
                            tab.zoom_factor = settings.default_zoom_factor();
                        }
                        s
                    }
                    StartupBehavior::OpenNewTab => {
                        let mut s = BrowserSession::new_default(now_ms);
                        let start_url = settings.resolved_new_tab_url();
                        let active_id = s.focused_tab_id();
                        let title = if start_url == HOME_PAGE_URL {
                            "Yeni Sekme"
                        } else {
                            ""
                        };
                        s.record_navigation(active_id, &start_url, title);
                        if let Some(tab) = s.tab_mut(active_id) {
                            tab.zoom_factor = settings.default_zoom_factor();
                        }
                        s
                    }
                };
                let opened_db = BrowserDb::open(&paths.db_file()).ok();
                (loaded_session, opened_db)
            };

            let adblock = Arc::new(RwLock::new(AdblockService::from_bundled_or_cache(
                &paths.filters_dir(),
            )));
            let paused_domains_shared =
                Arc::new(RwLock::new(settings.adblock_paused_domains.clone()));
            let adblock_enabled_shared = Arc::new(AtomicBool::new(settings.adblock_enabled));
            let (adblock_refresh_tx, adblock_refresh_rx) = mpsc::channel();
            let (update_tx, update_rx) = mpsc::channel();

            let (event_tx, event_rx) = mpsc::channel();
            let raw_hwnd = hwnd.0 as isize;
            let alive_cb = Arc::clone(&window_alive);
            let wake_ui: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                if alive_cb.load(Ordering::Acquire) {
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(raw_hwnd as *mut _)),
                            WM_APP_WEBVIEW_WAKE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            });

            let webview = WebViewManager::new(
                paths.clone(),
                is_private,
                Arc::clone(&adblock),
                Arc::clone(&paused_domains_shared),
                Arc::clone(&adblock_enabled_shared),
                event_tx,
                wake_ui,
            );

            let tab_ids: Vec<TabId> = session.active_workspace().tabs.iter().map(|t| t.id).collect();
            let ws_ids: Vec<_> = session.workspaces().iter().map(|w| w.id).collect();
            let layout_opts = LayoutOptions {
                tab_bar_position: settings.tab_bar_position,
                show_home_button: settings.show_home_button,
                show_ram_pill: settings.show_ram_pill,
                show_workspaces: settings.show_workspaces,
                show_passwords_btn: !is_private,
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
            let ram_mb = measure_browser_tree_ram_mb(&[std::process::id()]);
            let mut app = Self {
                hwnd,
                url_edit,
                window_alive,
                edit_style,
                paths,
                is_private,
                settings,
                session,
                db,
                sleep: SleepCoordinator::new(),
                adblock_shared: adblock,
                adblock_refreshing: false,
                adblock_refresh_status: None,
                adblock_refresh_tx,
                adblock_refresh_rx,
                update_state: UpdateUiState::Idle,
                update_check_silent: false,
                update_tx,
                update_rx,
                paused_domains_shared,
                adblock_enabled_shared,
                webview,
                event_rx,
                popup_action_rx,
                popup_open_flag,
                hover_visible_flag,
                find_visible_flag,
                pending_hover: None,
                last_popover_kind: None,
                last_settings_anchor: Rect::ZERO,
                loaded_home_tabs: HashSet::new(),
                tab_favicons: HashMap::new(),
                cached_password_match_count: 0,
                password_import_status: None,
                confirm_clear_passwords_until: None,
                privacy_status: None,
                renderer: ChromeRenderer::new(),
                layout,
                client_w,
                client_h,
                dpi_scale,
                tab_scroll_offset: 0,
                hovered_target: HitTarget::None,
                hovered_preview_tab: None,
                hovered_tooltip_target: HitTarget::None,
                tracking_mouse_leave: false,
                url_edit_active: false,
                url_display: String::new(),
                dragging_split: false,
                tab_drag: None,
                user_fullscreen: false,
                html_fullscreen: false,
                was_maximized: false,
                saved_placement: None,
                saved_style: None,
                ram_mb,
                pending_nav_dir: HashMap::new(),
                download_rows: HashMap::new(),
                motion: ChromeMotionState::new(sidebar_expanded),
                anim_timer_running: false,
                last_anim_tick: Instant::now(),
                deferred_ops: Vec::new(),
            };
            app.sync_url_display();
            app.refresh_password_match_cache();
            app.load_cached_favicons_for_active_workspace();
            app.sync_active_tab_indicator_target(false);
            app
        }

        fn layout_options(&self) -> LayoutOptions {
            let sidebar_width_override_logical = if self.motion.sidebar_progress.is_active() {
                Some(self.motion.sidebar_width_logical())
            } else {
                None
            };
            LayoutOptions {
                tab_bar_position: self.settings.tab_bar_position,
                show_home_button: self.settings.show_home_button,
                show_ram_pill: self.settings.show_ram_pill,
                show_workspaces: self.settings.show_workspaces,
                show_passwords_btn: !self.is_private,
                sidebar_width_override_logical,
                ..LayoutOptions::default()
            }
        }

        fn ensure_anim_timer(&mut self) {
            if self.motion.is_animating() && !self.anim_timer_running {
                self.anim_timer_running = true;
                self.last_anim_tick = Instant::now();
                self.deferred_ops.push(DeferredWinOp::StartAnimTimer);
            }
        }

        fn sync_active_tab_indicator_target(&mut self, animate: bool) {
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

        fn on_anim_timer(&mut self) {
            let now = Instant::now();
            let dt = now
                .saturating_duration_since(self.last_anim_tick)
                .as_secs_f32()
                .clamp(0.001, 0.05);
            self.last_anim_tick = now;

            let step = self.motion.step(dt);
            if step.scroll_changed {
                self.tab_scroll_offset = self.motion.tab_scroll.value().round() as i32;
            }
            if step.layout_changed {
                self.sync_layout_and_views();
                if step.scroll_changed {
                    self.sync_active_tab_indicator_target(false);
                }
            }
            if step.changed || step.layout_changed {
                self.invalidate();
            }
            if !self.motion.is_animating() {
                self.anim_timer_running = false;
                self.deferred_ops.push(DeferredWinOp::StopAnimTimer);
            }
        }

        fn refresh_password_match_cache(&mut self) {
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

        fn load_tab_favicon_from_cache(&mut self, tab_id: TabId, url: &str) {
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

        fn load_cached_favicons_for_active_workspace(&mut self) {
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

        fn render_current_home_html(&self) -> String {
            let (bookmarks, groups) = if self.is_private {
                (Vec::new(), Vec::new())
            } else if let Some(ref db) = self.db {
                (
                    db.list_bookmarks().unwrap_or_default(),
                    db.list_bookmark_groups().unwrap_or_default(),
                )
            } else {
                (Vec::new(), Vec::new())
            };
            let fav_dir = self.paths.favicons_dir();
            let cards: Vec<HomeBookmarkCard> = bookmarks
                .into_iter()
                .map(|bm| {
                    let domain = extract_domain(&bm.url).unwrap_or_default();
                    let favicon_data_uri = if !domain.is_empty() {
                        load_home_favicon_data_uri(&fav_dir, &domain)
                    } else {
                        None
                    };
                    HomeBookmarkCard {
                        url: bm.url,
                        title: bm.title,
                        domain,
                        group_name: bm.group_name,
                        favicon_data_uri,
                    }
                })
                .collect();
            home_page::render_home_html(
                self.theme(),
                self.settings.search_engine.name(),
                &cards,
                &groups,
                self.is_private,
            )
        }

        fn refresh_open_home_tabs(&mut self) {
            let home_tabs: Vec<TabId> = self
                .loaded_home_tabs
                .iter()
                .copied()
                .filter(|tid| {
                    self.session.tab(*tid).is_some_and(|t| {
                        t.url == HOME_PAGE_URL && t.lifecycle != TabLifecycleState::Sleeping
                    })
                })
                .collect();
            if home_tabs.is_empty() {
                return;
            }
            let html = self.render_current_home_html();
            for tid in home_tabs {
                self.webview.navigate_to_html(tid, &html);
            }
        }

        fn navigate_tab(&mut self, tab_id: TabId, target_url: &str) {
            let trimmed = target_url.trim();
            if trimmed.is_empty() {
                return;
            }
            self.pending_nav_dir.remove(&tab_id);
            let title = if trimmed == HOME_PAGE_URL {
                "Yeni Sekme".to_string()
            } else {
                self.session
                    .tab(tab_id)
                    .map(|t| t.title.clone())
                    .unwrap_or_default()
            };
            self.session.record_navigation(tab_id, trimmed, title);
            if trimmed == HOME_PAGE_URL {
                self.tab_favicons.remove(&tab_id);
                self.loaded_home_tabs.remove(&tab_id);
                let woke = self.wake_tab_if_sleeping(tab_id);
                if !woke {
                    let html = self.render_current_home_html();
                    self.webview.navigate_to_html(tab_id, &html);
                    self.loaded_home_tabs.insert(tab_id);
                }
            } else {
                self.loaded_home_tabs.remove(&tab_id);
                self.load_tab_favicon_from_cache(tab_id, trimmed);
                if !self.wake_tab_if_sleeping(tab_id) {
                    self.webview.navigate(tab_id, trimmed);
                }
            }
            self.sync_url_display();
            self.refresh_password_match_cache();
            self.invalidate();
        }

        fn is_fullscreen(&self) -> bool {
            self.user_fullscreen || self.html_fullscreen
        }

        fn theme(&self) -> &'static ThemeTokens {
            theme_by_id(self.settings.theme)
        }

        fn should_consume_escape(&self) -> bool {
            should_consume_escape(
                self.url_edit_active,
                self.user_fullscreen,
                self.popup_open_flag.get() || self.find_visible_flag.get(),
            )
        }

        fn preview_path_for(&self, tab_id: TabId) -> Option<PathBuf> {
            if self.is_private {
                None
            } else {
                Some(self.paths.previews_dir().join(format!("tab-{tab_id}.jpg")))
            }
        }

        fn init_webview_and_initial_tabs(&mut self) {
            let bg = opaque_theme_bg(self.theme());
            self.webview.set_default_background_color(bg.r, bg.g, bg.b);
            self.webview.apply_autofill_settings(
                self.settings.password_autosave_enabled,
                self.settings.general_autofill_enabled,
            );
            self.webview.set_download_dir(
                self.settings
                    .download_dir
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(PathBuf::from),
            );
            let _ = self.webview.init_environment();
            self.ensure_visible_tabs_mounted();
        }

        fn apply_launch_urls(&mut self, urls: &[String]) {
            if urls.is_empty() {
                return;
            }
            let first_tab = self.session.focused_tab_id();
            self.navigate_tab(first_tab, &urls[0]);
            for url in &urls[1..] {
                self.open_new_tab(url.clone());
            }
        }

        fn sync_layout_and_views(&mut self) {
            let ws = self.session.active_workspace();
            let tab_ids: Vec<TabId> = ws.tabs.iter().map(|t| t.id).collect();
            let ws_ids: Vec<_> = self.session.workspaces().iter().map(|w| w.id).collect();
            let split_ratio = ws.split.map(|s| s.ratio);
            let fullscreen = self.is_fullscreen();
            let opts = self.layout_options();

            let probe = compute_layout_with_options(
                self.client_w,
                self.client_h,
                self.dpi_scale,
                self.settings.sidebar_expanded,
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
                    self.settings.sidebar_expanded,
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

            self.apply_webview_bounds_for_active_workspace();
            if self.url_edit_active {
                let edit_rect =
                    compute_url_edit_rect(self.layout.url_box, self.dpi_scale, self.is_private);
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

        fn apply_webview_bounds_for_active_workspace(&mut self) {
            let ws = self.session.active_workspace();
            if let Some(split) = ws.split {
                self.webview
                    .set_tab_bounds(split.left, self.layout.primary_webview);
                if let Some(secondary) = self.layout.secondary_webview {
                    self.webview.set_tab_bounds(split.right, secondary);
                }
            } else {
                self.webview
                    .set_tab_bounds(ws.active_tab, self.layout.primary_webview);
            }
        }

        fn ensure_visible_tabs_mounted(&mut self) {
            let parent = self.hwnd.0 as isize;
            let visible_pairs: Vec<(TabId, Rect)> = match self.session.active_workspace().split {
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
                if let Some(tab) = self.session.tab(tab_id) {
                    let url = tab.url.clone();
                    let scroll_y = tab.scroll_y;
                    let zoom = tab.zoom_factor;
                    let was_sleeping = tab.lifecycle == TabLifecycleState::Sleeping;
                    if was_sleeping {
                        self.loaded_home_tabs.remove(&tab_id);
                    }
                    self.webview
                        .create_or_wake_tab(parent, tab_id, url.clone(), bounds, scroll_y, zoom);
                    if url == HOME_PAGE_URL && !self.loaded_home_tabs.contains(&tab_id) {
                        let html = self.render_current_home_html();
                        self.webview.navigate_to_html(tab_id, &html);
                        self.loaded_home_tabs.insert(tab_id);
                    }
                    self.webview.set_tab_visible(tab_id, true, false);
                }
            }
        }

        fn capture_visible_previews(&mut self, tab_ids: &[TabId]) {
            if self.is_private {
                return;
            }
            for &tab_id in tab_ids {
                if self
                    .session
                    .tab(tab_id)
                    .is_some_and(|t| t.lifecycle != TabLifecycleState::Sleeping)
                {
                    if let Some(out) = self.preview_path_for(tab_id) {
                        self.webview.capture_preview_only(tab_id, out);
                    }
                }
            }
        }

        fn wake_tab_if_sleeping(&mut self, tab_id: TabId) -> bool {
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

        fn sync_url_display(&mut self) {
            let focused_id = self.session.focused_tab_id();
            if let Some(tab) = self.session.tab(focused_id) {
                self.url_display = if tab.url == HOME_PAGE_URL || tab.url == "about:blank" {
                    URL_PLACEHOLDER_DISPLAY.to_string()
                } else {
                    tab.url.clone()
                };
            } else {
                self.url_display.clear();
            }
        }

        fn invalidate(&self) {
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), None, false);
            }
        }

        fn paint(&mut self, hdc: HDC) {
            let w = self.client_w.max(0) as u32;
            let h = self.client_h.max(0) as u32;
            if w == 0 || h == 0 {
                return;
            }

            let focused_id = self.session.focused_tab_id();
            let (is_https, shield_count, adblock_paused_on_site) =
                if let Some(tab) = self.session.tab(focused_id) {
                    (
                        tab.url.starts_with("https://"),
                        tab.blocked_count,
                        AdblockService::is_page_paused(
                            &tab.url,
                            &self.settings.adblock_paused_domains,
                        ),
                    )
                } else {
                    (false, 0, false)
                };

            let ws = self.session.active_workspace();
            let sidebar_w = self.motion.sidebar_width_logical();
            let render_sidebar_expanded = sidebar_w >= 130;
            let mut motion_snap = self.motion.snapshot(self.url_edit_active);
            motion_snap.sidebar_label_alpha = ((sidebar_w - 130) as f32 / 60.0).clamp(0.0, 1.0);
            let state = ChromeRenderState {
                theme: self.theme(),
                layout: &self.layout,
                dpi_scale: self.dpi_scale,
                tabs: &ws.tabs,
                workspaces: self.session.workspaces(),
                active_workspace_id: self.session.active_workspace_id(),
                active_tab_id: focused_id,
                tab_favicons: &self.tab_favicons,
                split_focused_pane: ws.split.map(|s| s.focused),
                url_display: &self.url_display,
                url_edit_active: self.url_edit_active,
                is_https,
                shield_count,
                password_match_count: self.cached_password_match_count,
                adblock_paused_on_site,
                adblock_enabled: self.settings.adblock_enabled,
                ram_mb: self.ram_mb,
                hovered_target: self.hovered_target,
                sidebar_expanded: render_sidebar_expanded,
                is_private: self.is_private,
                motion: motion_snap,
                can_go_back: true,
                can_go_forward: true,
                is_loading: false,
                loading_progress: 0.0,
                tls_error: false,
                status_text: "",
                zoom_percent: self.settings.default_zoom_percent,
                active_downloads_count: 0,
                download_progress_pct: None,
                game_flow_mode: self.settings.game_flow_mode,
                split_titles: None,
                tab_scroll_offset: self.tab_scroll_offset,
                transparent_glass_backdrop: false,
            };

            let bgra = self.renderer.render_to_bgra(w, h, &state);
            let Some(expected) = (w as usize)
                .checked_mul(h as usize)
                .and_then(|px| px.checked_mul(4))
            else {
                return;
            };
            if bgra.len() < expected {
                return;
            }

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32), // Top-down DIB matches renderer BGRA buffer.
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
                    0,
                    0,
                    w as i32,
                    h as i32,
                    0,
                    0,
                    w as i32,
                    h as i32,
                    Some(bgra.as_ptr() as *const _),
                    &bmi,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
            }
        }

        fn save_settings_if_normal(&self) {
            if !self.is_private {
                let _ = self.settings.save(&self.paths.settings_file());
            }
        }

        fn save_state_if_normal(&self) {
            if !self.is_private {
                let _ = self.settings.save(&self.paths.settings_file());
                let _ = self.session.save(&self.paths.session_file());
            }
        }

        fn apply_dwm_attributes(&self) {
            let theme = self.theme();
            let dark_mode: i32 = i32::from(theme.is_dark);
            let no_frame = self.is_fullscreen() || unsafe { IsZoomed(self.hwnd).as_bool() };
            let corners: i32 = if no_frame {
                DWMWCP_DONOTROUND.0
            } else {
                DWMWCP_ROUND.0
            };
            let backdrop: i32 = if theme.uses_mica {
                DWMSBT_MAINWINDOW.0
            } else {
                DWMSBT_AUTO.0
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
            let margins = MARGINS {
                cxLeftWidth: 0,
                cxRightWidth: 0,
                cyTopHeight: 0,
                cyBottomHeight: if no_frame { 0 } else { 1 },
            };
            unsafe {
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
                let _ = DwmSetWindowAttribute(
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
                let _ = DwmExtendFrameIntoClientArea(self.hwnd, &margins);
            }
        }

        fn focus_url_bar(&mut self) {
            self.focus_url_bar_with_options(false, None);
        }

        fn focus_url_bar_with_options(
            &mut self,
            select_all_if_active: bool,
            force_text: Option<String>,
        ) {
            if self.is_fullscreen() {
                return;
            }
            let edit_rect =
                compute_url_edit_rect(self.layout.url_box, self.dpi_scale, self.is_private);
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

        fn cancel_url_edit(&mut self, focus_webview: bool) {
            if !self.url_edit_active && !unsafe { IsWindowVisible(self.url_edit).as_bool() } {
                return;
            }
            self.url_edit_active = false;
            self.motion
                .url_focus_alpha
                .set_target(0.0, ChromeMotionState::URL_FOCUS_DURATION_SECS);
            self.ensure_anim_timer();
            if matches!(self.last_popover_kind, Some(PopupKind::Autocomplete)) {
                self.last_popover_kind = None;
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            self.sync_url_display();
            let focus_target = focus_webview.then(|| self.session.focused_tab_id());
            self.deferred_ops.push(DeferredWinOp::HideUrlEdit {
                focus_webview: focus_target,
            });
            self.invalidate();
        }

        fn submit_url_edit_with_text(&mut self, pending_text: Option<String>) {
            let raw = match pending_text {
                Some(text) => text,
                None => {
                    if !self.url_edit_active
                        && !unsafe { IsWindowVisible(self.url_edit).as_bool() }
                    {
                        return;
                    }
                    read_window_text(self.url_edit)
                }
            };
            if raw.trim().is_empty() {
                self.cancel_url_edit(true);
                return;
            }
            self.url_edit_active = false;
            self.motion
                .url_focus_alpha
                .set_target(0.0, ChromeMotionState::URL_FOCUS_DURATION_SECS);
            self.ensure_anim_timer();
            self.dismiss_popups();

            let target_url = resolve_omnibox(&raw, self.settings.search_engine);
            let tab_id = self.session.focused_tab_id();
            self.navigate_tab(tab_id, &target_url);
            self.deferred_ops.push(DeferredWinOp::HideUrlEdit {
                focus_webview: Some(tab_id),
            });
        }

        fn open_new_tab(&mut self, url: String) {
            let now_ms = now_epoch_ms();
            let old_visible = self.session.visible_tab_ids();
            self.capture_visible_previews(&old_visible);
            let new_id = self.session.open_tab(url.clone(), now_ms);
            let default_zoom = self.settings.default_zoom_factor();
            if let Some(tab) = self.session.tab_mut(new_id) {
                tab.zoom_factor = default_zoom;
            }
            self.loaded_home_tabs.remove(&new_id);
            self.load_tab_favicon_from_cache(new_id, &url);
            let new_visible = self.session.visible_tab_ids();
            for prev_id in old_visible {
                if !new_visible.contains(&prev_id) {
                    self.webview.set_tab_visible(prev_id, false, true);
                }
            }
            self.sync_layout_and_views();
            self.sync_active_tab_indicator_target(true);
            self.ensure_visible_tabs_mounted();
            self.sync_url_display();
            self.refresh_password_match_cache();
            self.invalidate();
        }

        fn close_tab_by_id(&mut self, tab_id: TabId) {
            let now_ms = now_epoch_ms();
            let Some(outcome) = self.session.close_tab(tab_id, now_ms) else {
                return;
            };
            self.sleep.cancel_grace(tab_id);
            self.webview.close_tab(tab_id);
            self.pending_nav_dir.remove(&tab_id);
            self.loaded_home_tabs.remove(&tab_id);
            self.tab_favicons.remove(&tab_id);
            self.download_rows.retain(|_, track| track.tab_id != tab_id);
            if let Some(path) = outcome.preview_to_delete {
                let _ = std::fs::remove_file(path);
            }
            self.sync_layout_and_views();
            self.sync_active_tab_indicator_target(true);
            self.ensure_visible_tabs_mounted();
            self.sync_url_display();
            self.refresh_password_match_cache();
            self.invalidate();
        }

        fn reopen_closed_tab(&mut self) {
            let now_ms = now_epoch_ms();
            let old_visible = self.session.visible_tab_ids();
            self.capture_visible_previews(&old_visible);
            let Some(new_id) = self.session.reopen_closed_tab(now_ms) else {
                return;
            };
            if let Some(url) = self.session.tab(new_id).map(|t| t.url.clone()) {
                self.load_tab_favicon_from_cache(new_id, &url);
            }
            self.sleep
                .cancel_grace_for_workspace(self.session.active_workspace());
            let new_visible = self.session.visible_tab_ids();
            for prev_id in old_visible {
                if !new_visible.contains(&prev_id) {
                    self.webview.set_tab_visible(prev_id, false, true);
                }
            }
            self.sync_layout_and_views();
            self.sync_active_tab_indicator_target(true);
            self.ensure_visible_tabs_mounted();
            self.sync_url_display();
            self.refresh_password_match_cache();
            self.invalidate();
        }

        fn activate_tab_by_id(&mut self, tab_id: TabId) {
            let now_ms = now_epoch_ms();
            let old_visible = self.session.visible_tab_ids();
            if self.session.focused_tab_id() == tab_id && old_visible.contains(&tab_id) {
                return;
            }
            self.capture_visible_previews(&old_visible);
            if !self.session.activate_tab(tab_id, now_ms) {
                return;
            }
            self.sleep.cancel_grace(tab_id);
            let new_visible = self.session.visible_tab_ids();
            for prev_id in old_visible {
                if !new_visible.contains(&prev_id) {
                    self.webview.set_tab_visible(prev_id, false, true);
                }
            }
            self.sync_layout_and_views();
            self.sync_active_tab_indicator_target(true);
            self.ensure_visible_tabs_mounted();
            self.sync_url_display();
            self.refresh_password_match_cache();
            self.invalidate();
        }

        fn cycle_tab(&mut self, delta: isize) {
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

        fn jump_to_tab(&mut self, idx: usize) {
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

        fn switch_workspace_by_id(&mut self, ws_id: u64) {
            if ws_id == self.session.active_workspace_id() {
                return;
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
            self.tab_scroll_offset = 0;
            self.motion.tab_scroll.snap(0.0);
            self.dismiss_popups();
            self.sync_layout_and_views();
            self.sync_active_tab_indicator_target(false);
            self.load_cached_favicons_for_active_workspace();
            self.ensure_visible_tabs_mounted();
            self.sync_url_display();
            self.refresh_password_match_cache();
            self.invalidate();
        }

        fn toggle_sidebar(&mut self) {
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

        fn toggle_split_view(&mut self) {
            let now_ms = now_epoch_ms();
            let old_visible = self.session.visible_tab_ids();
            self.capture_visible_previews(&old_visible);
            let _ = self.session.toggle_split_view(now_ms);
            let new_visible = self.session.visible_tab_ids();
            for prev_id in old_visible {
                if !new_visible.contains(&prev_id) {
                    self.webview.set_tab_visible(prev_id, false, true);
                }
            }
            self.sync_layout_and_views();
            self.ensure_visible_tabs_mounted();
            self.sync_url_display();
            self.invalidate();
        }

        fn navigate_history_home(&mut self, tab_id: TabId, dir: i8) -> bool {
            let is_home = self
                .session
                .tab(tab_id)
                .is_some_and(|t| target_history_is_home(&t.history, dir));
            if !is_home {
                return false;
            }
            if let Some(tab) = self.session.tab_mut(tab_id) {
                let stepped = if dir < 0 {
                    tab.history.go_back()
                } else {
                    tab.history.go_forward()
                };
                if stepped.is_some() {
                    tab.url = HOME_PAGE_URL.to_string();
                    tab.title = "Yeni Sekme".to_string();
                }
            }
            self.pending_nav_dir.remove(&tab_id);
            self.loaded_home_tabs.insert(tab_id);
            self.tab_favicons.remove(&tab_id);
            if !self.wake_tab_if_sleeping(tab_id) {
                let html = self.render_current_home_html();
                self.webview.navigate_to_html(tab_id, &html);
            }
            self.sync_url_display();
            self.refresh_password_match_cache();
            self.invalidate();
            true
        }

        fn go_back(&mut self) {
            let tab_id = self.session.focused_tab_id();
            if self.navigate_history_home(tab_id, -1) {
                return;
            }
            let currently_home = self
                .session
                .tab(tab_id)
                .is_some_and(|t| t.url == HOME_PAGE_URL);
            if !currently_home && self.webview.go_back(tab_id) {
                self.pending_nav_dir.insert(tab_id, -1);
                return;
            }
            let fallback = self.session.tab_mut(tab_id).and_then(|t| {
                let prev = t.history.go_back()?.to_string();
                t.url = prev.clone();
                if prev == HOME_PAGE_URL {
                    t.title = "Yeni Sekme".to_string();
                }
                Some(prev)
            });
            if let Some(url) = fallback {
                self.pending_nav_dir.remove(&tab_id);
                if url == HOME_PAGE_URL {
                    self.loaded_home_tabs.insert(tab_id);
                    self.tab_favicons.remove(&tab_id);
                    if !self.wake_tab_if_sleeping(tab_id) {
                        let html = self.render_current_home_html();
                        self.webview.navigate_to_html(tab_id, &html);
                    }
                } else {
                    self.loaded_home_tabs.remove(&tab_id);
                    self.load_tab_favicon_from_cache(tab_id, &url);
                    if !self.wake_tab_if_sleeping(tab_id) {
                        self.webview.navigate(tab_id, &url);
                    }
                }
                self.sync_url_display();
                self.refresh_password_match_cache();
                self.invalidate();
            }
        }

        fn go_forward(&mut self) {
            let tab_id = self.session.focused_tab_id();
            if self.navigate_history_home(tab_id, 1) {
                return;
            }
            let currently_home = self
                .session
                .tab(tab_id)
                .is_some_and(|t| t.url == HOME_PAGE_URL);
            if !currently_home && self.webview.go_forward(tab_id) {
                self.pending_nav_dir.insert(tab_id, 1);
                return;
            }
            let fallback = self.session.tab_mut(tab_id).and_then(|t| {
                let next = t.history.go_forward()?.to_string();
                t.url = next.clone();
                if next == HOME_PAGE_URL {
                    t.title = "Yeni Sekme".to_string();
                }
                Some(next)
            });
            if let Some(url) = fallback {
                self.pending_nav_dir.remove(&tab_id);
                if url == HOME_PAGE_URL {
                    self.loaded_home_tabs.insert(tab_id);
                    self.tab_favicons.remove(&tab_id);
                    if !self.wake_tab_if_sleeping(tab_id) {
                        let html = self.render_current_home_html();
                        self.webview.navigate_to_html(tab_id, &html);
                    }
                } else {
                    self.loaded_home_tabs.remove(&tab_id);
                    self.load_tab_favicon_from_cache(tab_id, &url);
                    if !self.wake_tab_if_sleeping(tab_id) {
                        self.webview.navigate(tab_id, &url);
                    }
                }
                self.sync_url_display();
                self.refresh_password_match_cache();
                self.invalidate();
            }
        }

        fn reload_focused_tab(&mut self) {
            let tab_id = self.session.focused_tab_id();
            if self.wake_tab_if_sleeping(tab_id) {
                return;
            }
            let is_home = self
                .session
                .tab(tab_id)
                .is_some_and(|t| t.url == HOME_PAGE_URL);
            if is_home {
                self.loaded_home_tabs.insert(tab_id);
                self.tab_favicons.remove(&tab_id);
                let html = self.render_current_home_html();
                self.webview.navigate_to_html(tab_id, &html);
            } else {
                self.webview.reload(tab_id);
            }
        }

        fn adjust_zoom(&mut self, delta: Option<f64>) {
            let tab_id = self.session.focused_tab_id();
            let Some(tab) = self.session.tab_mut(tab_id) else {
                return;
            };
            let new_zoom = match delta {
                Some(d) => (tab.zoom_factor + d).clamp(MIN_ZOOM, MAX_ZOOM),
                None => 1.0,
            };
            tab.zoom_factor = new_zoom;
            self.webview.set_zoom(tab_id, new_zoom);
        }

        fn toggle_bookmark(&mut self) {
            if self.is_private {
                return;
            }
            let tab_id = self.session.focused_tab_id();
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
                self.refresh_open_home_tabs();
            }
        }

        fn spawn_private_window(&self) {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).arg("--private").spawn();
            }
        }

        fn set_fullscreen_state(&mut self, user: bool, html: bool) {
            let was_fs = self.is_fullscreen();
            self.user_fullscreen = user;
            self.html_fullscreen = html;
            let now_fs = self.is_fullscreen();
            if was_fs == now_fs {
                return;
            }

            self.dismiss_popups();
            if now_fs {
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
            self.sync_active_tab_indicator_target(false);
            self.invalidate();
        }

        fn handle_action(&mut self, action: BrowserAction) {
            if self.url_edit_active
                && matches!(
                    action,
                    BrowserAction::CloseTab
                        | BrowserAction::ReopenClosedTab
                        | BrowserAction::NextTab
                        | BrowserAction::PrevTab
                        | BrowserAction::JumpToTab(_)
                        | BrowserAction::ToggleSplitView
                        | BrowserAction::Reload
                        | BrowserAction::GoBack
                        | BrowserAction::GoForward
                )
            {
                self.cancel_url_edit(true);
            }
            match action {
                BrowserAction::NewTab => {
                    let url = self.settings.resolved_new_tab_url();
                    let focus = url == HOME_PAGE_URL || url == "about:blank";
                    self.open_new_tab(url);
                    if focus {
                        self.focus_url_bar_with_options(true, Some(String::new()));
                    } else if self.url_edit_active {
                        self.cancel_url_edit(true);
                    }
                }
                BrowserAction::CloseTab => {
                    let focused = self.session.focused_tab_id();
                    self.close_tab_by_id(focused);
                }
                BrowserAction::ReopenClosedTab => self.reopen_closed_tab(),
                BrowserAction::NextTab => self.cycle_tab(1),
                BrowserAction::PrevTab => self.cycle_tab(-1),
                BrowserAction::JumpToTab(idx) => self.jump_to_tab(idx),
                BrowserAction::FocusUrlBar => self.focus_url_bar_with_options(true, None),
                BrowserAction::ToggleSidebar => self.toggle_sidebar(),
                BrowserAction::ToggleSplitView => self.toggle_split_view(),
                BrowserAction::OpenFindBar => self.on_find_bar_requested(),
                BrowserAction::Reload => self.reload_focused_tab(),
                BrowserAction::ZoomIn => self.adjust_zoom(Some(ZOOM_STEP)),
                BrowserAction::ZoomOut => self.adjust_zoom(Some(-ZOOM_STEP)),
                BrowserAction::ZoomReset => self.adjust_zoom(None),
                BrowserAction::ToggleBookmark => self.toggle_bookmark(),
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
                BrowserAction::Escape => {
                    if self.url_edit_active {
                        self.cancel_url_edit(true);
                    } else if self.find_visible_flag.get() {
                        self.close_find_bar();
                    } else if self.popup_open_flag.get() {
                        self.last_popover_kind = None;
                        self.deferred_ops.push(DeferredWinOp::HidePopover);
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

        fn build_popover_data(
            &self,
            target_tab: Option<TabId>,
            autocomplete: Vec<AutocompleteEntry>,
            include_library: bool,
        ) -> PopoverData {
            let focused_id = self.session.focused_tab_id();
            let focused_tab = self.session.tab(focused_id);
            let current_url = focused_tab.map(|t| t.url.clone()).unwrap_or_default();
            let current_domain = extract_domain(&current_url).unwrap_or_default();
            let current_tab_blocked = focused_tab.map(|t| t.blocked_count).unwrap_or(0);
            let adblock_paused_on_site =
                AdblockService::is_page_paused(&current_url, &self.settings.adblock_paused_domains);

            let mut total_blocked = 0u32;
            let mut active_tab_count = 0usize;
            let mut live_bg_tab_count = 0usize;
            let mut sleeping_tab_count = 0usize;
            for ws in self.session.workspaces() {
                for tab in &ws.tabs {
                    total_blocked = total_blocked.saturating_add(tab.blocked_count);
                    match tab.lifecycle {
                        TabLifecycleState::Active => active_tab_count += 1,
                        TabLifecycleState::BackgroundLive => live_bg_tab_count += 1,
                        TabLifecycleState::Sleeping => sleeping_tab_count += 1,
                    }
                }
            }

            let is_bookmarked = !self.is_private
                && autocomplete.is_empty()
                && !current_url.is_empty()
                && self
                    .db
                    .as_ref()
                    .and_then(|db| db.is_bookmarked(&current_url).ok())
                    .unwrap_or(false);

            let visible_ids = self.session.visible_tab_ids();
            let (target_pinned, target_can_sleep, target_is_visible, target_can_split) =
                match target_tab.and_then(|tid| self.session.tab(tid)) {
                    Some(tab) => {
                        let is_vis = visible_ids.contains(&tab.id);
                        let can_sleep = tab.lifecycle == TabLifecycleState::BackgroundLive
                            && !tab.active_download
                            && !is_vis;
                        let in_active_ws = self
                            .session
                            .active_workspace()
                            .tabs
                            .iter()
                            .any(|t| t.id == tab.id);
                        let can_split = in_active_ws
                            && (self.session.active_workspace().split.is_some()
                                || tab.id != self.session.active_workspace().active_tab);
                        (tab.pinned, can_sleep, is_vis, can_split)
                    }
                    None => (false, false, false, false),
                };

            let workspaces = self
                .session
                .workspaces()
                .iter()
                .map(|w| (w.id, w.name.clone(), w.badge.clone()))
                .collect();

            let (bookmarks, history, downloads) = if !include_library || self.is_private {
                (Vec::new(), Vec::new(), Vec::new())
            } else if let Some(ref db) = self.db {
                (
                    db.list_bookmarks().unwrap_or_default(),
                    db.search_history("", 16).unwrap_or_default(),
                    db.list_downloads(16).unwrap_or_default(),
                )
            } else {
                (Vec::new(), Vec::new(), Vec::new())
            };

            let (matching_passwords, saved_passwords, saved_password_count) = if self.is_private {
                (Vec::new(), Vec::new(), 0)
            } else if let Some(ref db) = self.db {
                let matching = db
                    .find_passwords_for_url(&current_url)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|p| PasswordSummary {
                        id: p.id,
                        site_name: p.site_name,
                        host: p.host,
                        username: p.username,
                    })
                    .collect();
                let saved = db
                    .list_passwords(50)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|p| PasswordSummary {
                        id: p.id,
                        site_name: p.site_name,
                        host: p.host,
                        username: p.username,
                    })
                    .collect();
                let count = db.count_passwords().unwrap_or(0);
                (matching, saved, count)
            } else {
                (Vec::new(), Vec::new(), 0)
            };

            let (update_status_text, update_available_version, update_busy) =
                self.update_ui_fields();
            PopoverData {
                is_private: self.is_private,
                current_url,
                current_domain,
                current_tab_blocked,
                total_blocked,
                adblock_enabled: self.settings.adblock_enabled,
                adblock_paused_on_site,
                adblock_refresh_status: self.adblock_refresh_status.clone(),
                adblock_refreshing: self.adblock_refreshing,
                update_status_text,
                update_available_version,
                update_busy,
                is_bookmarked,
                ram_mb: self.ram_mb,
                active_tab_count,
                live_bg_tab_count,
                sleeping_tab_count,
                settings: self.settings.clone(),
                target_tab_id: target_tab,
                target_tab_pinned: target_pinned,
                target_tab_can_sleep: target_can_sleep,
                target_tab_is_visible: target_is_visible,
                target_tab_can_split: target_can_split,
                active_workspace_id: self.session.active_workspace_id(),
                workspaces,
                bookmarks,
                history,
                downloads,
                autocomplete_items: autocomplete,
                matching_passwords,
                saved_passwords,
                saved_password_count,
                confirm_clear_passwords: self.is_clear_passwords_armed(),
                password_import_status: self.password_import_status.clone(),
                privacy_status: self.privacy_status.clone(),
            }
        }

        fn build_hover_preview_data(&self, tab_id: TabId) -> Option<HoverPreviewData> {
            let tab = self.session.tab(tab_id)?;
            let domain = extract_domain(&tab.url).unwrap_or_default();
            let is_sleeping = tab.lifecycle == TabLifecycleState::Sleeping;
            let is_protected = tab.pinned
                || (!domain.is_empty()
                    && crate::lifecycle::SleepCoordinator::domain_matches_allowlist(
                        &domain,
                        &self.settings.never_sleep_domains,
                    ));
            let status_label = if is_sleeping {
                "Uykuda · 0 MB".to_string()
            } else if tab.playing_audio {
                "Ses Açık".to_string()
            } else if is_protected {
                "Korumalı".to_string()
            } else {
                "Aktif".to_string()
            };
            let preview_path = if self.is_private {
                None
            } else {
                tab.preview_path
                    .as_ref()
                    .map(PathBuf::from)
                    .or_else(|| self.preview_path_for(tab_id))
                    .filter(|p| p.is_file())
            };
            Some(HoverPreviewData {
                tab_id,
                title: tab.title.clone(),
                domain,
                status_label,
                is_sleeping,
                preview_path,
            })
        }

        fn show_pending_hover_preview(&mut self) {
            if self.is_fullscreen() || self.popup_open_flag.get() {
                self.pending_hover = None;
                self.deferred_ops
                    .push(DeferredWinOp::CancelHoverTimerAndHide);
                return;
            }
            let Some(item) = self.pending_hover.as_ref() else {
                self.deferred_ops
                    .push(DeferredWinOp::CancelHoverTimerAndHide);
                return;
            };
            match item {
                PendingHover::TabPreview(tab_id, client_rect) => {
                    let tab_id = *tab_id;
                    let client_rect = *client_rect;
                    let Some(data) = self.build_hover_preview_data(tab_id) else {
                        self.deferred_ops
                            .push(DeferredWinOp::CancelHoverTimerAndHide);
                        return;
                    };
                    let screen_rect = client_rect_to_screen(self.hwnd, client_rect);
                    self.deferred_ops.push(DeferredWinOp::ShowHoverPreview {
                        screen_rect,
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                        below_anchor: self.layout.is_top_tabs,
                    });
                }
                PendingHover::Tooltip(client_rect, text) => {
                    let screen_rect = client_rect_to_screen(self.hwnd, *client_rect);
                    self.deferred_ops.push(DeferredWinOp::ShowTooltip {
                        screen_rect,
                        text: text.clone(),
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                }
            }
        }

        fn close_find_bar(&mut self) {
            let focused = self.session.focused_tab_id();
            self.webview.find_in_page(focused, "", true);
            self.deferred_ops.push(DeferredWinOp::HideFindBar {
                focus_webview: Some(focused),
            });
        }

        fn start_adblock_refresh_background(&mut self) {
            if self.adblock_refreshing {
                return;
            }
            self.adblock_refreshing = true;
            self.adblock_refresh_status = Some("Filtre listeleri indiriliyor...".to_string());
            self.refresh_settings_popover();

            let filters_dir = self.paths.filters_dir();
            let adblock_arc = Arc::clone(&self.adblock_shared);
            let tx = self.adblock_refresh_tx.clone();
            let alive = Arc::clone(&self.window_alive);
            let raw_hwnd = self.hwnd.0 as isize;
            std::thread::spawn(move || {
                // Build and persist refreshed engine completely off-lock so WebResourceRequested
                // readers never block during network I/O.
                let mut fresh = AdblockService::from_bundled_or_cache(&filters_dir);
                let result = fresh.refresh_online_lists(&filters_dir);
                if result.is_ok() {
                    if let Ok(mut guard) = adblock_arc.write() {
                        *guard = fresh;
                    }
                }
                let _ = tx.send(result);
                if alive.load(Ordering::Acquire) {
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(raw_hwnd as *mut _)),
                            WM_APP_ADBLOCK_REFRESH_DONE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            });
        }

        fn drain_adblock_refresh(&mut self) {
            let mut updated = false;
            while let Ok(res) = self.adblock_refresh_rx.try_recv() {
                self.adblock_refreshing = false;
                self.adblock_refresh_status = Some(match res {
                    Ok(count) => format!("Güncellendi ({count} kural)"),
                    Err(err) => {
                        let short: String = err.chars().take(48).collect();
                        format!("Hata: {short}")
                    }
                });
                updated = true;
            }
            if updated {
                self.webview.sync_adblock_scripts();
                self.refresh_settings_popover();
            }
        }

        fn update_ui_fields(&self) -> (String, Option<String>, bool) {
            match &self.update_state {
                UpdateUiState::Idle => ("Sürüm kontrol edilmedi".to_string(), None, false),
                UpdateUiState::Checking => ("Denetleniyor...".to_string(), None, true),
                UpdateUiState::UpToDate => (
                    "Güncel sürümü kullanıyorsunuz".to_string(),
                    None,
                    false,
                ),
                UpdateUiState::Available(info) => (
                    format!("Yeni sürüm hazır: v{}", info.version),
                    Some(info.version.clone()),
                    false,
                ),
                UpdateUiState::Downloading(info) => (
                    "İndiriliyor ve doğrulanıyor...".to_string(),
                    Some(info.version.clone()),
                    true,
                ),
                UpdateUiState::InstalledPortable => (
                    "Güncellendi — yeniden başlatın".to_string(),
                    None,
                    false,
                ),
                UpdateUiState::Error(msg) => (format!("Hata: {msg}"), None, false),
            }
        }

        fn make_update_waker(&self) -> Arc<dyn Fn() + Send + Sync> {
            let alive = Arc::clone(&self.window_alive);
            let raw_hwnd = self.hwnd.0 as isize;
            Arc::new(move || {
                if alive.load(Ordering::Acquire) {
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(raw_hwnd as *mut _)),
                            WM_APP_UPDATE_EVENT,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            })
        }

        fn active_settings_kind(&self) -> Option<PopupKind> {
            match self.last_popover_kind {
                Some(PopupKind::SettingsDrawer(cat)) => Some(PopupKind::SettingsDrawer(cat)),
                _ => None,
            }
        }

        fn refresh_settings_popover(&mut self) {
            let only_kind = self
                .active_settings_kind()
                .unwrap_or(PopupKind::SettingsDrawer(SettingsCategory::General));
            let data = self.build_popover_data(None, Vec::new(), false);
            self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                only_kind: Some(only_kind),
                data,
                theme_id: self.settings.theme,
                dpi_scale: self.dpi_scale,
            });
        }

        fn refresh_passwords_popover(&mut self) {
            let data = self.build_popover_data(None, Vec::new(), false);
            self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                only_kind: Some(PopupKind::PasswordsPopover),
                data,
                theme_id: self.settings.theme,
                dpi_scale: self.dpi_scale,
            });
        }

        fn settings_anchor_screen_rect(&self) -> Rect {
            if !self.last_settings_anchor.is_empty() {
                return self.last_settings_anchor;
            }
            let client = if !self.layout.settings_btn.is_empty() {
                self.layout.settings_btn
            } else if !self.layout.menu_btn.is_empty() {
                self.layout.menu_btn
            } else {
                Rect::new(self.client_w - 40, 36, 32, 28)
            };
            client_rect_to_screen(self.hwnd, client)
        }

        fn start_update_check(&mut self, silent: bool) {
            if matches!(
                self.update_state,
                UpdateUiState::Checking | UpdateUiState::Downloading(_)
            ) {
                return;
            }
            self.update_check_silent = silent;
            self.update_state = UpdateUiState::Checking;
            self.refresh_settings_popover();
            updater::check_for_updates_async(self.update_tx.clone(), self.make_update_waker());
        }

        fn start_update_install(&mut self) {
            let info = match &self.update_state {
                UpdateUiState::Available(info) => info.clone(),
                _ => return,
            };
            if let Some(download_url) = info.download_url.clone() {
                let is_setup = info.is_setup_installer;
                let owner_hwnd = self.hwnd.0 as isize;
                self.update_check_silent = false;
                self.update_state = UpdateUiState::Downloading(info);
                self.refresh_settings_popover();
                updater::download_and_install_async(
                    download_url,
                    is_setup,
                    owner_hwnd,
                    self.update_tx.clone(),
                    self.make_update_waker(),
                );
            } else {
                let url = info.html_url;
                self.last_popover_kind = None;
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.open_new_tab(url);
            }
        }

        fn drain_update_events(&mut self) {
            let mut updated = false;
            while let Ok(ev) = self.update_rx.try_recv() {
                match ev {
                    UpdateEvent::UpToDate => {
                        self.update_check_silent = false;
                        self.update_state = UpdateUiState::UpToDate;
                        updated = true;
                    }
                    UpdateEvent::Available(info) => {
                        self.update_check_silent = false;
                        self.update_state = UpdateUiState::Available(info);
                        updated = true;
                    }
                    UpdateEvent::Error(err) => {
                        if self.update_check_silent {
                            self.update_state = UpdateUiState::Idle;
                        } else {
                            let short: String = err.chars().take(42).collect();
                            self.update_state = UpdateUiState::Error(short);
                        }
                        self.update_check_silent = false;
                        updated = true;
                    }
                    UpdateEvent::DownloadProgress { .. } => {}
                    UpdateEvent::DownloadError(err) => {
                        self.update_check_silent = false;
                        let short: String = err.chars().take(42).collect();
                        self.update_state = UpdateUiState::Error(short);
                        updated = true;
                    }
                    UpdateEvent::InstallerLaunched => {
                        self.save_state_if_normal();
                        unsafe {
                            let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                        }
                        return;
                    }
                    UpdateEvent::DownloadFinished(_path) => {
                        self.update_check_silent = false;
                        self.update_state = UpdateUiState::InstalledPortable;
                        updated = true;
                    }
                }
            }
            if updated {
                self.refresh_settings_popover();
            }
        }

        fn drain_popup_actions(&mut self) {
            let mut actions = Vec::new();
            while let Ok(action) = self.popup_action_rx.try_recv() {
                actions.push(action);
            }
            for action in actions {
                self.handle_popup_action(action);
            }
        }

        fn handle_popup_action(&mut self, action: PopupAction) {
            match action {
                PopupAction::SelectTheme(theme_id) => {
                    self.set_theme(theme_id);
                    let include_lib = matches!(
                        self.last_popover_kind,
                        Some(PopupKind::LibraryDrawer(_))
                    );
                    let data = self.build_popover_data(None, Vec::new(), include_lib);
                    self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                        only_kind: None,
                        data,
                        theme_id,
                        dpi_scale: self.dpi_scale,
                    });
                    self.deferred_ops.push(DeferredWinOp::ApplyThemeToFindBar {
                        theme_id,
                        dpi_scale: self.dpi_scale,
                    });
                }
                PopupAction::ToggleAdblockSite(domain) => {
                    let focused = self.session.focused_tab_id();
                    let page_url = self
                        .session
                        .tab(focused)
                        .map(|t| t.url.clone())
                        .unwrap_or_default();
                    toggle_adblock_paused_domain(
                        &mut self.settings.adblock_paused_domains,
                        &page_url,
                        &domain,
                    );
                    if let Ok(mut guard) = self.paused_domains_shared.write() {
                        *guard = self.settings.adblock_paused_domains.clone();
                    }
                    self.webview.sync_adblock_scripts();
                    self.save_settings_if_normal();
                    self.webview.reload(focused);
                    self.invalidate();
                    let data = self.build_popover_data(None, Vec::new(), false);
                    self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                        only_kind: Some(PopupKind::ShieldMenu),
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                }
                PopupAction::ToggleAdblockGlobal => {
                    self.settings.adblock_enabled = !self.settings.adblock_enabled;
                    self.adblock_enabled_shared
                        .store(self.settings.adblock_enabled, Ordering::Release);
                    self.webview.sync_adblock_scripts();
                    self.save_settings_if_normal();
                    let focused = self.session.focused_tab_id();
                    self.webview.reload(focused);
                    self.invalidate();
                    let data = self.build_popover_data(None, Vec::new(), false);
                    self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                        only_kind: Some(PopupKind::ShieldMenu),
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                }
                PopupAction::RefreshAdblockLists => self.start_adblock_refresh_background(),
                PopupAction::CheckForUpdates => self.start_update_check(false),
                PopupAction::InstallUpdate => self.start_update_install(),
                PopupAction::SleepAllInactive => {
                    let due = self
                        .sleep
                        .sleep_all_inactive_now(&self.session, &self.settings);
                    for tab_id in due {
                        let preview = self.preview_path_for(tab_id);
                        self.webview.prepare_and_sleep_tab(tab_id, preview);
                    }
                    self.refresh_ram_mb();
                    self.invalidate();
                    let data = self.build_popover_data(None, Vec::new(), false);
                    self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                        only_kind: Some(PopupKind::RamMenu),
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                }
                PopupAction::TogglePinTab(tab_id) => {
                    self.session.toggle_pin(tab_id);
                    self.last_popover_kind = None;
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                    self.invalidate();
                }
                PopupAction::SleepTabNow(tab_id) => {
                    if self.sleep.sleep_tab_now(&self.session, tab_id) {
                        let preview = self.preview_path_for(tab_id);
                        self.webview.prepare_and_sleep_tab(tab_id, preview);
                        self.refresh_ram_mb();
                    }
                    self.last_popover_kind = None;
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                    self.invalidate();
                }
                PopupAction::OpenTabInSplit(tab_id) => {
                    let now_ms = now_epoch_ms();
                    let old_visible = self.session.visible_tab_ids();
                    self.capture_visible_previews(&old_visible);
                    if self.session.open_tab_in_split(tab_id, now_ms) {
                        let new_visible = self.session.visible_tab_ids();
                        for prev_id in old_visible {
                            if !new_visible.contains(&prev_id) {
                                self.webview.set_tab_visible(prev_id, false, true);
                            }
                        }
                        self.sync_layout_and_views();
                        self.ensure_visible_tabs_mounted();
                        self.sync_url_display();
                    }
                    self.last_popover_kind = None;
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                    self.invalidate();
                }
                PopupAction::MoveTabWorkspace(tab_id, ws_id) => {
                    let now_ms = now_epoch_ms();
                    let was_visible = self.session.visible_tab_ids().contains(&tab_id);
                    if self.session.move_tab_to_workspace(tab_id, ws_id, now_ms) {
                        if was_visible {
                            self.webview.set_tab_visible(tab_id, false, true);
                        }
                        self.sync_layout_and_views();
                        self.ensure_visible_tabs_mounted();
                        self.sync_url_display();
                    }
                    self.last_popover_kind = None;
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                    self.invalidate();
                }
                PopupAction::DuplicateTab(tab_id) => {
                    if let Some(url) = self.session.tab(tab_id).map(|t| t.url.clone()) {
                        self.open_new_tab(url);
                    }
                    self.last_popover_kind = None;
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                }
                PopupAction::CloseTab(tab_id) => {
                    self.close_tab_by_id(tab_id);
                    self.last_popover_kind = None;
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                }
                PopupAction::Navigate(url) => {
                    if self.url_edit_active {
                        self.url_edit_active = false;
                        self.deferred_ops.push(DeferredWinOp::HideUrlEdit {
                            focus_webview: Some(self.session.focused_tab_id()),
                        });
                    }
                    self.last_popover_kind = None;
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                    let target_url = resolve_omnibox(&url, self.settings.search_engine);
                    let tab_id = self.session.focused_tab_id();
                    self.navigate_tab(tab_id, &target_url);
                }
                PopupAction::SwitchToTab(tab_id) => {
                    if self.url_edit_active {
                        self.url_edit_active = false;
                        self.deferred_ops.push(DeferredWinOp::HideUrlEdit {
                            focus_webview: Some(tab_id),
                        });
                    }
                    self.last_popover_kind = None;
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                    let owner_ws = self
                        .session
                        .workspaces()
                        .iter()
                        .find(|w| w.tabs.iter().any(|t| t.id == tab_id))
                        .map(|w| w.id);
                    if let Some(ws_id) = owner_ws {
                        if ws_id != self.session.active_workspace_id() {
                            self.switch_workspace_by_id(ws_id);
                        }
                    }
                    self.activate_tab_by_id(tab_id);
                }
                PopupAction::OpenLibrary(lib_tab) => {
                    let kind = PopupKind::LibraryDrawer(lib_tab);
                    let anchor = if !self.layout.menu_btn.is_empty() {
                        self.layout.menu_btn
                    } else {
                        Rect::new(self.client_w - 40, 32, 32, 28)
                    };
                    let screen_rect = client_rect_to_screen(self.hwnd, anchor);
                    let data = self.build_popover_data(None, Vec::new(), true);
                    self.last_popover_kind = Some(kind.clone());
                    self.deferred_ops.push(DeferredWinOp::ShowPopover {
                        kind,
                        screen_rect,
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                }
                PopupAction::OpenSettings => {
                    let anchor = if !self.layout.settings_btn.is_empty() {
                        self.layout.settings_btn
                    } else {
                        self.layout.menu_btn
                    };
                    let screen_rect = client_rect_to_screen(self.hwnd, anchor);
                    self.last_settings_anchor = screen_rect;
                    let kind = PopupKind::SettingsDrawer(SettingsCategory::General);
                    let data = self.build_popover_data(None, Vec::new(), false);
                    self.last_popover_kind = Some(kind.clone());
                    self.deferred_ops.push(DeferredWinOp::ShowPopover {
                        kind,
                        screen_rect,
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                }
                PopupAction::SetSettingsCategory(cat) => {
                    if cat != SettingsCategory::Passwords {
                        self.confirm_clear_passwords_until = None;
                    }
                    let screen_rect = self.settings_anchor_screen_rect();
                    let kind = PopupKind::SettingsDrawer(cat);
                    let data = self.build_popover_data(None, Vec::new(), false);
                    self.last_popover_kind = Some(kind.clone());
                    self.deferred_ops.push(DeferredWinOp::ShowPopover {
                        kind,
                        screen_rect,
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                }
                PopupAction::SetHomepage(url) => {
                    let trimmed = url.trim();
                    if trimmed.eq_ignore_ascii_case(HOME_PAGE_URL)
                        || trimmed.eq_ignore_ascii_case("about:blank")
                        || trimmed.starts_with("http://")
                        || trimmed.starts_with("https://")
                    {
                        self.settings.homepage_url = trimmed.to_string();
                        self.save_settings_if_normal();
                    }
                    self.refresh_settings_popover();
                }
                PopupAction::SetHomepageToCurrent => {
                    let focused = self.session.focused_tab_id();
                    if let Some(cur) = self.session.tab(focused).map(|t| t.url.clone()) {
                        if cur == HOME_PAGE_URL
                            || cur.starts_with("http://")
                            || cur.starts_with("https://")
                        {
                            self.settings.homepage_url = cur;
                            self.save_settings_if_normal();
                        }
                    }
                    self.refresh_settings_popover();
                }
                PopupAction::SetNewTabBehavior(beh) => {
                    self.settings.new_tab_behavior = beh;
                    self.save_settings_if_normal();
                    self.refresh_settings_popover();
                }
                PopupAction::SetStartupBehavior(beh) => {
                    self.settings.startup_behavior = beh;
                    self.save_settings_if_normal();
                    self.refresh_settings_popover();
                }
                PopupAction::SetDefaultZoomPercent(pct) => {
                    self.settings.default_zoom_percent = pct.clamp(80, 150);
                    self.save_settings_if_normal();
                    let factor = self.settings.default_zoom_factor();
                    let all_ids: Vec<TabId> = self
                        .session
                        .workspaces()
                        .iter()
                        .flat_map(|w| w.tabs.iter().map(|t| t.id))
                        .collect();
                    for tid in all_ids {
                        if let Some(tab) = self.session.tab_mut(tid) {
                            tab.zoom_factor = factor;
                        }
                        self.webview.set_zoom(tid, factor);
                    }
                    self.refresh_settings_popover();
                }
                PopupAction::SetTabBarPosition(pos) => {
                    self.settings.tab_bar_position = pos;
                    self.tab_scroll_offset = 0;
                    self.motion.tab_scroll.snap(0.0);
                    if pos == TabBarPosition::Top {
                        let target = if self.settings.sidebar_expanded {
                            1.0
                        } else {
                            0.0
                        };
                        self.motion.sidebar_progress.snap(target);
                    }
                    self.save_settings_if_normal();
                    self.sync_layout_and_views();
                    self.sync_active_tab_indicator_target(false);
                    self.invalidate();
                    self.refresh_settings_popover();
                }
                PopupAction::SetSidebarExpanded(expanded) => {
                    self.settings.sidebar_expanded = expanded;
                    self.save_settings_if_normal();
                    let target = if expanded { 1.0 } else { 0.0 };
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
                    self.refresh_settings_popover();
                }
                PopupAction::ToggleHoverPreview => {
                    self.settings.hover_preview_enabled = !self.settings.hover_preview_enabled;
                    if !self.settings.hover_preview_enabled {
                        self.hovered_preview_tab = None;
                        self.pending_hover = None;
                        self.deferred_ops
                            .push(DeferredWinOp::CancelHoverTimerAndHide);
                    }
                    self.save_settings_if_normal();
                    self.refresh_settings_popover();
                }
                PopupAction::ToggleShowHomeButton => {
                    self.settings.show_home_button = !self.settings.show_home_button;
                    self.save_settings_if_normal();
                    self.sync_layout_and_views();
                    self.invalidate();
                    self.refresh_settings_popover();
                }
                PopupAction::ToggleShowRamPill => {
                    self.settings.show_ram_pill = !self.settings.show_ram_pill;
                    self.save_settings_if_normal();
                    self.sync_layout_and_views();
                    self.invalidate();
                    self.refresh_settings_popover();
                }
                PopupAction::ToggleShowWorkspaces => {
                    self.settings.show_workspaces = !self.settings.show_workspaces;
                    self.save_settings_if_normal();
                    self.sync_layout_and_views();
                    self.invalidate();
                    self.refresh_settings_popover();
                }
                PopupAction::SetWorkspaceGraceSeconds(secs) => {
                    self.settings.workspace_grace_seconds = secs;
                    self.save_settings_if_normal();
                    self.refresh_settings_popover();
                }
                PopupAction::SleepBackgroundTabsNow => {
                    let due = self
                        .sleep
                        .sleep_all_inactive_now(&self.session, &self.settings);
                    for tab_id in due {
                        let preview = self.preview_path_for(tab_id);
                        self.loaded_home_tabs.remove(&tab_id);
                        self.webview.prepare_and_sleep_tab(tab_id, preview);
                    }
                    self.refresh_ram_mb();
                    self.invalidate();
                    self.refresh_settings_popover();
                }
                PopupAction::TogglePasswordAutosave => {
                    self.settings.password_autosave_enabled =
                        !self.settings.password_autosave_enabled;
                    self.webview.apply_autofill_settings(
                        self.settings.password_autosave_enabled,
                        self.settings.general_autofill_enabled,
                    );
                    self.save_settings_if_normal();
                    self.refresh_settings_popover();
                }
                PopupAction::ToggleGeneralAutofill => {
                    self.settings.general_autofill_enabled =
                        !self.settings.general_autofill_enabled;
                    self.webview.apply_autofill_settings(
                        self.settings.password_autosave_enabled,
                        self.settings.general_autofill_enabled,
                    );
                    self.save_settings_if_normal();
                    self.refresh_settings_popover();
                }
                PopupAction::ImportPasswordsCsv => {
                    self.confirm_clear_passwords_until = None;
                    if !self.is_private {
                        self.deferred_ops.push(DeferredWinOp::PickCsvAndImport);
                    }
                }
                PopupAction::DeleteSavedPassword(id) => {
                    self.confirm_clear_passwords_until = None;
                    if !self.is_private {
                        if let Some(ref db) = self.db {
                            let _ = db.delete_password(id);
                        }
                        self.refresh_password_match_cache();
                        self.invalidate();
                    }
                    self.refresh_settings_popover();
                }
                PopupAction::ClearAllPasswords => {
                    if !self.is_private {
                        if self.is_clear_passwords_armed() {
                            self.confirm_clear_passwords_until = None;
                            if let Some(ref db) = self.db {
                                match db.clear_passwords() {
                                    Ok(n) => {
                                        self.password_import_status =
                                            Some(format!("{n} kayıtlı şifre silindi."));
                                    }
                                    Err(err) => {
                                        self.password_import_status =
                                            Some(format!("Silme hatası: {err}"));
                                    }
                                }
                            }
                            self.refresh_password_match_cache();
                            self.invalidate();
                        } else {
                            self.confirm_clear_passwords_until =
                                Some(Instant::now() + Duration::from_secs(5));
                        }
                    }
                    self.refresh_settings_popover();
                }
                PopupAction::AutofillPassword(id) => {
                    if !self.is_private {
                        let focused = self.session.focused_tab_id();
                        let current_url = self
                            .session
                            .tab(focused)
                            .map(|t| t.url.clone())
                            .unwrap_or_default();
                        if let Some(rec) = self
                            .db
                            .as_ref()
                            .and_then(|db| db.find_passwords_for_url(&current_url).ok())
                            .and_then(|rows| rows.into_iter().find(|r| r.id == id))
                        {
                            if let Ok(mut plain) = passwords::decrypt_password(&rec.password_blob) {
                                let mut js = passwords::build_autofill_js(&rec.username, &plain);
                                self.webview.execute_script(focused, &js);
                                zeroize_string(&mut js);
                                zeroize_string(&mut plain);
                            }
                        }
                    }
                    self.last_popover_kind = None;
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                }
                PopupAction::CopyPassword(id) => {
                    if !self.is_private {
                        let focused = self.session.focused_tab_id();
                        let current_url = self
                            .session
                            .tab(focused)
                            .map(|t| t.url.clone())
                            .unwrap_or_default();
                        if let Some(rec) = self
                            .db
                            .as_ref()
                            .and_then(|db| db.find_passwords_for_url(&current_url).ok())
                            .and_then(|rows| rows.into_iter().find(|r| r.id == id))
                        {
                            if let Ok(mut plain) = passwords::decrypt_password(&rec.password_blob) {
                                let _ = copy_text_to_clipboard_sensitive(self.hwnd, &plain);
                                zeroize_string(&mut plain);
                            }
                        }
                    }
                    self.refresh_passwords_popover();
                }
                PopupAction::RemoveAdblockPausedDomain(domain) => {
                    self.settings.adblock_paused_domains.remove(&domain);
                    if let Ok(mut guard) = self.paused_domains_shared.write() {
                        *guard = self.settings.adblock_paused_domains.clone();
                    }
                    self.webview.sync_adblock_scripts();
                    self.save_settings_if_normal();
                    self.invalidate();
                    self.refresh_settings_popover();
                }
                PopupAction::ToggleClearHistoryOnExit => {
                    self.settings.clear_history_on_exit = !self.settings.clear_history_on_exit;
                    self.save_settings_if_normal();
                    self.refresh_settings_popover();
                }
                PopupAction::ClearHistoryNow => {
                    if !self.is_private {
                        if let Some(ref db) = self.db {
                            match db.clear_history() {
                                Ok(()) => {
                                    self.privacy_status =
                                        Some("Tarama geçmişi temizlendi.".to_string());
                                }
                                Err(err) => {
                                    self.privacy_status = Some(format!("Hata: {err}"));
                                }
                            }
                        }
                    }
                    self.refresh_settings_popover();
                }
                PopupAction::ClearPreviewCacheNow => {
                    if !self.is_private {
                        let mut removed = 0usize;
                        if let Ok(entries) = std::fs::read_dir(self.paths.previews_dir()) {
                            for entry in entries.flatten() {
                                if entry.path().is_file()
                                    && std::fs::remove_file(entry.path()).is_ok()
                                {
                                    removed += 1;
                                }
                            }
                        }
                        let all_ids: Vec<TabId> = self
                            .session
                            .workspaces()
                            .iter()
                            .flat_map(|w| w.tabs.iter().map(|t| t.id))
                            .collect();
                        for tid in all_ids {
                            if let Some(tab) = self.session.tab_mut(tid) {
                                tab.preview_path = None;
                            }
                        }
                        self.privacy_status =
                            Some(format!("{removed} önizleme dosyası silindi."));
                    }
                    self.refresh_settings_popover();
                }
                PopupAction::PickDownloadDir => {
                    self.deferred_ops.push(DeferredWinOp::PickDownloadDir);
                }
                PopupAction::ResetDownloadDir => {
                    self.settings.download_dir = None;
                    self.webview.set_download_dir(None);
                    self.save_settings_if_normal();
                    self.refresh_settings_popover();
                }
                PopupAction::ToggleAutoCheckUpdates => {
                    self.settings.auto_check_updates = !self.settings.auto_check_updates;
                    self.save_settings_if_normal();
                    self.refresh_settings_popover();
                }
                PopupAction::OpenPrivateWindow => {
                    self.last_popover_kind = None;
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                    self.spawn_private_window();
                }
                PopupAction::OpenDevTools => {
                    self.last_popover_kind = None;
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                    let focused = self.session.focused_tab_id();
                    self.webview.open_devtools(focused);
                }
                PopupAction::ToggleBookmark => {
                    self.toggle_bookmark();
                    self.last_popover_kind = None;
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                }
                PopupAction::RemoveBookmark(url) => {
                    if !self.is_private {
                        if let Some(ref db) = self.db {
                            let _ = db.remove_bookmark(&url);
                        }
                        self.refresh_open_home_tabs();
                    }
                    let data = self.build_popover_data(None, Vec::new(), true);
                    self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                        only_kind: Some(PopupKind::LibraryDrawer(LibraryTab::Bookmarks)),
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                }
                PopupAction::FindQuery { query, forward } => {
                    let focused = self.session.focused_tab_id();
                    self.webview.find_in_page(focused, &query, forward);
                }
                PopupAction::CloseFindBar => self.close_find_bar(),
                PopupAction::SetAutoSleepMinutes(mins) => {
                    self.settings.auto_sleep_minutes = mins;
                    self.save_settings_if_normal();
                    self.refresh_settings_popover();
                }
                PopupAction::SetSearchEngine(engine) => {
                    self.settings.search_engine = engine;
                    self.save_settings_if_normal();
                    self.refresh_open_home_tabs();
                    self.refresh_settings_popover();
                }
                PopupAction::AddNeverSleepDomain(domain) => {
                    if !self.is_private && !domain.is_empty() {
                        self.settings.never_sleep_domains.insert(domain);
                        self.save_settings_if_normal();
                    }
                    self.refresh_settings_popover();
                }
                PopupAction::RemoveNeverSleepDomain(domain) => {
                    if !self.is_private {
                        self.settings.never_sleep_domains.remove(&domain);
                        self.save_settings_if_normal();
                    }
                    self.refresh_settings_popover();
                }
                PopupAction::Dismiss => {
                    self.last_popover_kind = None;
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                }
            }
        }

        pub(crate) fn set_theme(&mut self, theme_id: ThemeId) {
            self.settings.theme = theme_id;
            let theme = theme_by_id(theme_id);
            let bg = opaque_theme_bg(theme);
            self.webview.set_default_background_color(bg.r, bg.g, bg.b);
            self.edit_style
                .apply(self.url_edit, theme, self.dpi_scale);
            self.apply_dwm_attributes();
            self.save_settings_if_normal();
            self.refresh_open_home_tabs();
            self.invalidate();
        }

        pub(crate) fn on_tab_hover_changed(&mut self, tab_id: Option<TabId>, tab_rect: Option<Rect>) {
            if self.is_fullscreen() || self.popup_open_flag.get() || !self.settings.hover_preview_enabled {
                if matches!(self.pending_hover, Some(PendingHover::TabPreview(..))) {
                    self.pending_hover = None;
                    self.deferred_ops
                        .push(DeferredWinOp::CancelHoverTimerAndHide);
                }
                return;
            }
            match (tab_id, tab_rect) {
                (Some(tid), Some(rect)) => {
                    self.pending_hover = Some(PendingHover::TabPreview(tid, rect));
                    if self.hover_visible_flag.get() {
                        self.show_pending_hover_preview();
                    } else {
                        self.deferred_ops.push(DeferredWinOp::ArmHoverTimer);
                    }
                }
                _ => {
                    if matches!(self.pending_hover, Some(PendingHover::TabPreview(..))) {
                        self.pending_hover = None;
                        self.deferred_ops
                            .push(DeferredWinOp::CancelHoverTimerAndHide);
                    }
                }
            }
        }

        fn on_tooltip_hover_changed(&mut self, target: HitTarget) {
            if self.is_fullscreen() || self.popup_open_flag.get() {
                self.pending_hover = None;
                self.deferred_ops
                    .push(DeferredWinOp::CancelHoverTimerAndHide);
                return;
            }
            let tip: Option<(Rect, String)> = match target {
                HitTarget::Workspace(ws_id) => self
                    .session
                    .workspaces()
                    .iter()
                    .find(|w| w.id == ws_id)
                    .zip(
                        self.layout
                            .workspace_rects
                            .iter()
                            .find(|(id, _)| *id == ws_id)
                            .map(|(_, r)| *r),
                    )
                    .map(|(ws, r)| {
                        (
                            r,
                            format!("Çalışma Alanı: {} ({} sekme)", ws.name, ws.tabs.len()),
                        )
                    }),
                HitTarget::Home if !self.layout.home_btn.is_empty() => {
                    Some((self.layout.home_btn, "Anasayfa".to_string()))
                }
                HitTarget::Passwords if !self.layout.passwords_btn.is_empty() => {
                    let lbl = if self.cached_password_match_count > 0 {
                        format!("Kayıtlı Şifreler ({})", self.cached_password_match_count)
                    } else {
                        "Şifre Yöneticisi".to_string()
                    };
                    Some((self.layout.passwords_btn, lbl))
                }
                HitTarget::Settings if !self.layout.settings_btn.is_empty() => {
                    Some((self.layout.settings_btn, "Ayarlar".to_string()))
                }
                _ => None,
            };
            if let Some((rect, text)) = tip {
                self.pending_hover = Some(PendingHover::Tooltip(rect, text));
                self.deferred_ops.push(DeferredWinOp::ArmHoverTimer);
            } else if matches!(self.pending_hover, Some(PendingHover::Tooltip(..))) {
                self.pending_hover = None;
                self.deferred_ops
                    .push(DeferredWinOp::CancelHoverTimerAndHide);
            }
        }

        pub(crate) fn on_passwords_clicked(&mut self, anchor: Rect) {
            let data = self.build_popover_data(None, Vec::new(), false);
            let screen_rect = client_rect_to_screen(self.hwnd, anchor);
            self.last_popover_kind = Some(PopupKind::PasswordsPopover);
            self.deferred_ops.push(DeferredWinOp::TogglePopover {
                kind: PopupKind::PasswordsPopover,
                screen_rect,
                data,
                theme_id: self.settings.theme,
                dpi_scale: self.dpi_scale,
            });
        }

        pub(crate) fn on_shield_clicked(&mut self, anchor: Rect) {
            let data = self.build_popover_data(None, Vec::new(), false);
            let screen_rect = client_rect_to_screen(self.hwnd, anchor);
            self.last_popover_kind = Some(PopupKind::ShieldMenu);
            self.deferred_ops.push(DeferredWinOp::TogglePopover {
                kind: PopupKind::ShieldMenu,
                screen_rect,
                data,
                theme_id: self.settings.theme,
                dpi_scale: self.dpi_scale,
            });
        }

        pub(crate) fn on_ram_pill_clicked(&mut self, anchor: Rect) {
            self.refresh_ram_mb();
            let data = self.build_popover_data(None, Vec::new(), false);
            let screen_rect = client_rect_to_screen(self.hwnd, anchor);
            self.last_popover_kind = Some(PopupKind::RamMenu);
            self.deferred_ops.push(DeferredWinOp::TogglePopover {
                kind: PopupKind::RamMenu,
                screen_rect,
                data,
                theme_id: self.settings.theme,
                dpi_scale: self.dpi_scale,
            });
        }

        pub(crate) fn on_menu_clicked(&mut self, anchor: Rect) {
            let data = self.build_popover_data(None, Vec::new(), false);
            let screen_rect = client_rect_to_screen(self.hwnd, anchor);
            self.last_popover_kind = Some(PopupKind::MainMenu);
            self.deferred_ops.push(DeferredWinOp::TogglePopover {
                kind: PopupKind::MainMenu,
                screen_rect,
                data,
                theme_id: self.settings.theme,
                dpi_scale: self.dpi_scale,
            });
        }

        pub(crate) fn on_settings_clicked(&mut self, anchor: Rect) {
            let screen_rect = client_rect_to_screen(self.hwnd, anchor);
            self.last_settings_anchor = screen_rect;
            let kind = PopupKind::SettingsDrawer(SettingsCategory::General);
            let data = self.build_popover_data(None, Vec::new(), false);
            self.last_popover_kind = Some(kind.clone());
            self.deferred_ops.push(DeferredWinOp::TogglePopover {
                kind,
                screen_rect,
                data,
                theme_id: self.settings.theme,
                dpi_scale: self.dpi_scale,
            });
        }

        pub(crate) fn on_tab_context_menu(&mut self, tab_id: TabId, client_x: i32, client_y: i32) {
            self.pending_hover = None;
            self.deferred_ops
                .push(DeferredWinOp::CancelHoverTimerAndHide);
            let anchor = client_rect_to_screen(self.hwnd, Rect::new(client_x, client_y, 1, 1));
            let data = self.build_popover_data(Some(tab_id), Vec::new(), false);
            let kind = PopupKind::TabContextMenu(tab_id);
            self.last_popover_kind = Some(kind.clone());
            self.deferred_ops.push(DeferredWinOp::ShowPopover {
                kind,
                screen_rect: anchor,
                data,
                theme_id: self.settings.theme,
                dpi_scale: self.dpi_scale,
            });
        }

        pub(crate) fn on_find_bar_requested(&mut self) {
            let target_vp = match self.session.active_workspace().split {
                Some(split) if split.focused == crate::session::SplitPane::Right => {
                    self.layout.secondary_webview.unwrap_or(self.layout.primary_webview)
                }
                _ => self.layout.primary_webview,
            };
            if target_vp.is_empty() {
                return;
            }
            let screen_rect = client_rect_to_screen(self.hwnd, target_vp);
            self.deferred_ops.push(DeferredWinOp::ShowFindBar {
                screen_rect,
                theme_id: self.settings.theme,
                dpi_scale: self.dpi_scale,
            });
        }

        pub(crate) fn on_url_text_changed(&mut self, text: &str) {
            if !self.url_edit_active {
                return;
            }
            let trimmed = text.trim();
            if trimmed.is_empty() {
                if matches!(self.last_popover_kind, Some(PopupKind::Autocomplete)) {
                    self.last_popover_kind = None;
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                }
                return;
            }
            let q = fold_tr_unicode(trimmed);
            let mut items: Vec<AutocompleteEntry> = Vec::new();
            let mut seen_urls = std::collections::HashSet::new();

            // 1. Open tabs across workspaces (up to 3).
            'tabs: for ws in self.session.workspaces() {
                for tab in &ws.tabs {
                    if items.len() >= 3 {
                        break 'tabs;
                    }
                    if tab.url == DEFAULT_NEW_TAB_URL {
                        continue;
                    }
                    if (fold_tr_unicode(&tab.title).contains(&q)
                        || fold_tr_unicode(&tab.url).contains(&q))
                        && seen_urls.insert(tab.url.clone())
                    {
                        items.push(AutocompleteEntry {
                            kind_label: "Sekme".to_string(),
                            title: tab.title.clone(),
                            url: tab.url.clone(),
                            tab_id: Some(tab.id),
                        });
                    }
                }
            }

            // 2. Bookmarks & History from SQLite (skipped in private mode).
            if !self.is_private {
                if let Some(ref db) = self.db {
                    if let Ok(rows) = db.autocomplete(trimmed, 6) {
                        for row in rows {
                            if items.len() >= 6 {
                                break;
                            }
                            if seen_urls.insert(row.url.clone()) {
                                let label = match row.kind {
                                    AutocompleteKind::Bookmark => "Yer İmi",
                                    AutocompleteKind::History => "Geçmiş",
                                };
                                items.push(AutocompleteEntry {
                                    kind_label: label.to_string(),
                                    title: row.title,
                                    url: row.url,
                                    tab_id: None,
                                });
                            }
                        }
                    }
                }
            }

            if items.is_empty() {
                if matches!(self.last_popover_kind, Some(PopupKind::Autocomplete)) {
                    self.last_popover_kind = None;
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                }
                return;
            }

            let screen_rect = client_rect_to_screen(self.hwnd, self.layout.url_box);
            let data = self.build_popover_data(None, items, false);
            self.last_popover_kind = Some(PopupKind::Autocomplete);
            self.deferred_ops.push(DeferredWinOp::ShowPopover {
                kind: PopupKind::Autocomplete,
                screen_rect,
                data,
                theme_id: self.settings.theme,
                dpi_scale: self.dpi_scale,
            });
        }

        fn is_clear_passwords_armed(&self) -> bool {
            self.confirm_clear_passwords_until
                .is_some_and(|until| Instant::now() < until)
        }

        pub(crate) fn dismiss_popups(&mut self) {
            self.pending_hover = None;
            self.hovered_preview_tab = None;
            self.hovered_tooltip_target = HitTarget::None;
            self.confirm_clear_passwords_until = None;
            self.last_popover_kind = None;
            self.deferred_ops.push(DeferredWinOp::CancelHoverTimerAndHide);
            self.deferred_ops.push(DeferredWinOp::HideAllPopups);
        }

        // ------------------------------------------------------------------
        // WebView2 event draining & periodic maintenance
        // ------------------------------------------------------------------

        fn drain_webview_events(&mut self) {
            self.webview.poll_internal();
            let mut needs_paint = false;
            let mut pending_fs: Option<(TabId, bool)> = None;
            let mut pending_actions: Vec<BrowserAction> = Vec::new();
            let mut new_tabs: Vec<String> = Vec::new();
            let mut home_messages: Vec<(TabId, HomeBridgeMessage)> = Vec::new();
            let mut refresh_pw_badge = false;
            let now_ms = now_epoch_ms();

            while let Ok(ev) = self.event_rx.try_recv() {
                match ev {
                    WebViewEvent::EnvironmentReady { .. } => {
                        self.refresh_ram_mb();
                        needs_paint = true;
                    }
                    WebViewEvent::EnvironmentFailed(_err) => {
                        needs_paint = true;
                    }
                    WebViewEvent::TabReady(tab_id) => {
                        let is_visible = self.session.visible_tab_ids().contains(&tab_id);
                        if let Some(tab) = self.session.tab_mut(tab_id) {
                            tab.lifecycle = if is_visible {
                                TabLifecycleState::Active
                            } else {
                                TabLifecycleState::BackgroundLive
                            };
                        }
                        needs_paint = true;
                    }
                    WebViewEvent::TabFailed(tab_id, _err) => {
                        if let Some(tab) = self.session.tab_mut(tab_id) {
                            tab.lifecycle = TabLifecycleState::Sleeping;
                        }
                        needs_paint = true;
                    }
                    WebViewEvent::TabFocused(tab_id) => {
                        let split = self.session.active_workspace().split;
                        if let Some(pane) = split_pane_for_tab(split, tab_id) {
                            if split.is_some_and(|s| s.focused != pane) {
                                self.session.focus_split_pane(pane);
                                self.sync_url_display();
                                needs_paint = true;
                            }
                        }
                    }
                    WebViewEvent::TitleChanged(tab_id, title) => {
                        if let Some(tab) = self.session.tab_mut(tab_id) {
                            if !title.trim().is_empty() {
                                tab.title = title;
                            }
                        }
                        needs_paint = true;
                    }
                    WebViewEvent::UrlChanged(tab_id, url) => {
                        let pending_dir = self.pending_nav_dir.remove(&tab_id);
                        let mut changed_url = None;
                        let mut rerender_home = false;
                        if let Some(tab) = self.session.tab_mut(tab_id) {
                            let trimmed = url.trim();
                            if step_history_if_about_blank_home(
                                &mut tab.history,
                                trimmed,
                                pending_dir,
                            ) {
                                tab.url = HOME_PAGE_URL.to_string();
                                tab.title = "Yeni Sekme".to_string();
                                changed_url = Some(HOME_PAGE_URL.to_string());
                                rerender_home = true;
                            } else if !trimmed.is_empty()
                                && !trimmed.eq_ignore_ascii_case("about:blank")
                            {
                                tab.url = trimmed.to_string();
                                apply_pending_nav_direction(&mut tab.history, trimmed, pending_dir);
                                changed_url = Some(trimmed.to_string());
                            }
                        }
                        if rerender_home {
                            self.loaded_home_tabs.insert(tab_id);
                            self.tab_favicons.remove(&tab_id);
                            let html = self.render_current_home_html();
                            self.webview.navigate_to_html(tab_id, &html);
                        } else if let Some(ref u) = changed_url {
                            if u != HOME_PAGE_URL {
                                self.loaded_home_tabs.remove(&tab_id);
                            }
                            self.load_tab_favicon_from_cache(tab_id, u);
                        }
                        if tab_id == self.session.focused_tab_id() {
                            self.sync_url_display();
                            refresh_pw_badge = true;
                        }
                        needs_paint = true;
                    }
                    WebViewEvent::LoadingChanged(_tab_id, _loading) => {
                        needs_paint = true;
                    }
                    WebViewEvent::NavigationCompleted {
                        tab_id,
                        ok,
                        error_status: _,
                    } => {
                        self.pending_nav_dir.remove(&tab_id);
                        if ok && !self.is_private {
                            if let (Some(ref db), Some(tab)) =
                                (&self.db, self.session.tab(tab_id))
                            {
                                if extract_domain(&tab.url).is_some() {
                                    let _ = db.add_history(&tab.url, &tab.title, now_ms as i64);
                                }
                            }
                        }
                        if tab_id == self.session.focused_tab_id() {
                            self.sync_url_display();
                        }
                        needs_paint = true;
                    }
                    WebViewEvent::SecurityStateChanged { .. } => {
                        needs_paint = true;
                    }
                    WebViewEvent::ProcessCrashed { tab_id, kind: _ } => {
                        if let Some(tab) = self.session.tab_mut(tab_id) {
                            tab.lifecycle = TabLifecycleState::Sleeping;
                        }
                        needs_paint = true;
                    }
                    WebViewEvent::StatusTextChanged(_, _)
                    | WebViewEvent::PermissionSeen { .. }
                    | WebViewEvent::DownloadProgress { .. } => {}
                    WebViewEvent::AudioStateChanged(tab_id, playing) => {
                        if let Some(tab) = self.session.tab_mut(tab_id) {
                            tab.playing_audio = playing;
                        }
                        needs_paint = true;
                    }
                    WebViewEvent::FullscreenChanged(tab_id, entering) => {
                        if self.session.visible_tab_ids().contains(&tab_id)
                            || (!entering && self.html_fullscreen)
                        {
                            pending_fs = Some((tab_id, entering));
                        }
                    }
                    WebViewEvent::AcceleratorKey {
                        vk,
                        ctrl,
                        shift,
                        alt,
                    } => {
                        if let Some(action) = shortcut_to_action(vk, ctrl, shift, alt) {
                            if should_intercept_webview_accelerator(action) {
                                pending_actions.push(action);
                            }
                        }
                    }
                    WebViewEvent::AdBlocked(tab_id) => {
                        if let Some(tab) = self.session.tab_mut(tab_id) {
                            tab.blocked_count = tab.blocked_count.saturating_add(1);
                        }
                        if tab_id == self.session.focused_tab_id() {
                            needs_paint = true;
                        }
                    }
                    WebViewEvent::OpenNewTab(url) => {
                        new_tabs.push(url);
                    }
                    WebViewEvent::DownloadState {
                        download_id,
                        tab_id,
                        url,
                        filename,
                        dest_path,
                        state,
                    } => {
                        let in_progress = state == "in_progress";
                        let mut db_row_id = self
                            .download_rows
                            .get(&download_id)
                            .and_then(|t| t.db_row_id);
                        if !self.is_private {
                            if let Some(ref db) = self.db {
                                if let Some(row_id) = db_row_id {
                                    let _ = db.update_download_status(row_id, &state);
                                } else if let Ok(row_id) = db.record_download(
                                    &url,
                                    &filename,
                                    &dest_path,
                                    &state,
                                    now_ms as i64,
                                ) {
                                    db_row_id = Some(row_id);
                                }
                            }
                        }
                        if in_progress {
                            self.download_rows.insert(
                                download_id,
                                DownloadTrack {
                                    tab_id,
                                    db_row_id,
                                    in_progress: true,
                                },
                            );
                        } else {
                            self.download_rows.remove(&download_id);
                        }
                        let any_active = self
                            .download_rows
                            .values()
                            .any(|t| t.tab_id == tab_id && t.in_progress);
                        if let Some(tab) = self.session.tab_mut(tab_id) {
                            tab.active_download = any_active;
                        }
                        needs_paint = true;
                    }
                    WebViewEvent::PreviewCaptured(tab_id, path) => {
                        if let Some(tab) = self.session.tab_mut(tab_id) {
                            tab.preview_path = Some(path.to_string_lossy().to_string());
                        }
                    }
                    WebViewEvent::FaviconCaptured {
                        tab_id,
                        source_url,
                        png_bytes,
                    } => {
                        if !png_bytes.is_empty() && png_bytes.len() <= MAX_FAVICON_CACHE_BYTES {
                            let tab_url = self.session.tab(tab_id).map(|t| t.url.clone());
                            if let Some(url) = tab_url {
                                if url != HOME_PAGE_URL
                                    && url != "about:blank"
                                    && favicon_source_matches_tab(&source_url, &url)
                                {
                                    let icon_px = tab_favicon_slot_px(self.dpi_scale);
                                    if let Some(pm) = decode_favicon_pixmap(&png_bytes, icon_px) {
                                        self.tab_favicons.insert(tab_id, pm);
                                        needs_paint = true;
                                    }
                                    if !self.is_private {
                                        if let Some(host) = extract_domain(&url) {
                                            let path = favicon_cache_path(
                                                &self.paths.favicons_dir(),
                                                &host,
                                            );
                                            let _ = atomic_write_bytes(&path, &png_bytes);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    WebViewEvent::WebMessage(tab_id, json) => {
                        if let Some(msg) = home_page::parse_home_message(&json) {
                            home_messages.push((tab_id, msg));
                        }
                    }
                    WebViewEvent::ScrollCaptured(tab_id, scroll_y) => {
                        if let Some(tab) = self.session.tab_mut(tab_id) {
                            tab.scroll_y = scroll_y;
                        }
                    }
                    WebViewEvent::TabSlept {
                        tab_id,
                        preview_path,
                        scroll_y,
                    } => {
                        let is_visible = self.session.visible_tab_ids().contains(&tab_id);
                        if !is_visible {
                            self.loaded_home_tabs.remove(&tab_id);
                            if let Some(tab) = self.session.tab_mut(tab_id) {
                                tab.lifecycle = TabLifecycleState::Sleeping;
                                if let Some(y) = scroll_y {
                                    tab.scroll_y = y;
                                }
                                if let Some(path) = preview_path {
                                    tab.preview_path = Some(path.to_string_lossy().to_string());
                                }
                            }
                        }
                        needs_paint = true;
                    }
                }
            }

            if refresh_pw_badge {
                self.refresh_password_match_cache();
            }
            if let Some((_, entering)) = pending_fs {
                self.set_fullscreen_state(self.user_fullscreen, entering);
            }
            for action in pending_actions {
                self.handle_action(action);
            }
            for url in new_tabs {
                self.open_new_tab(url);
            }
            for (tab_id, msg) in home_messages {
                match msg {
                    HomeBridgeMessage::Search { query } => {
                        let target = resolve_omnibox(&query, self.settings.search_engine);
                        self.navigate_tab(tab_id, &target);
                    }
                    HomeBridgeMessage::Navigate { url } => {
                        if url == HOME_PAGE_URL
                            || url == "about:blank"
                            || url.starts_with("http://")
                            || url.starts_with("https://")
                        {
                            self.navigate_tab(tab_id, &url);
                        }
                    }
                    HomeBridgeMessage::AddBookmark {
                        url,
                        title,
                        group_name,
                    } => {
                        if !self.is_private {
                            if let Some(ref db) = self.db {
                                let _ = db.add_bookmark_in_group(
                                    &url,
                                    &title,
                                    &group_name,
                                    now_ms as i64,
                                );
                            }
                            self.refresh_open_home_tabs();
                        }
                    }
                    HomeBridgeMessage::RemoveBookmark { url } => {
                        if !self.is_private {
                            if let Some(ref db) = self.db {
                                let _ = db.remove_bookmark(&url);
                            }
                            self.refresh_open_home_tabs();
                        }
                    }
                    HomeBridgeMessage::MoveBookmarkGroup { url, group_name } => {
                        if !self.is_private {
                            if let Some(ref db) = self.db {
                                let _ = db.update_bookmark_group(&url, &group_name);
                            }
                            self.refresh_open_home_tabs();
                        }
                    }
                    HomeBridgeMessage::OpenNewTab { url } => {
                        self.open_new_tab(url);
                    }
                    HomeBridgeMessage::EditBookmark { .. }
                    | HomeBridgeMessage::ReorderBookmarks { .. } => {}
                    HomeBridgeMessage::OpenSettings => {
                        let anchor = if !self.layout.settings_btn.is_empty() {
                            self.layout.settings_btn
                        } else if !self.layout.menu_btn.is_empty() {
                            self.layout.menu_btn
                        } else {
                            Rect::new(
                                (self.client_w - 48).max(8),
                                36.min((self.client_h - 32).max(8)),
                                32,
                                28,
                            )
                        };
                        let screen_rect = client_rect_to_screen(self.hwnd, anchor);
                        self.last_settings_anchor = screen_rect;
                        let kind = PopupKind::SettingsDrawer(SettingsCategory::General);
                        let data = self.build_popover_data(None, Vec::new(), false);
                        self.last_popover_kind = Some(kind.clone());
                        self.deferred_ops.push(DeferredWinOp::ShowPopover {
                            kind,
                            screen_rect,
                            data,
                            theme_id: self.settings.theme,
                            dpi_scale: self.dpi_scale,
                        });
                    }
                }
            }
            if needs_paint {
                self.invalidate();
            }
        }

        fn refresh_ram_mb(&mut self) -> bool {
            let mut roots = Vec::with_capacity(2);
            roots.push(std::process::id());
            if let Some(bp) = self.webview.browser_process_id() {
                if bp != 0 {
                    roots.push(bp);
                }
            }
            let updated = measure_browser_tree_ram_mb(&roots);
            if updated != self.ram_mb {
                self.ram_mb = updated;
                true
            } else {
                false
            }
        }

        fn on_maintenance_timer(&mut self) {
            let mut dirty = self.refresh_ram_mb();
            let now_ms = now_epoch_ms();
            let due = self
                .sleep
                .evaluate_due_sleeps(&self.session, &self.settings, now_ms);
            for tab_id in due {
                let preview = self.preview_path_for(tab_id);
                self.webview.prepare_and_sleep_tab(tab_id, preview);
                dirty = true;
            }
            if dirty {
                self.invalidate();
            }
        }

        // ------------------------------------------------------------------
        // Mouse handling
        // ------------------------------------------------------------------

        fn find_tab_rect(&self, tab_id: TabId) -> Option<Rect> {
            self.layout
                .tab_rects
                .iter()
                .find(|(id, _, _)| *id == tab_id)
                .map(|(_, r, _)| *r)
        }

        fn on_mouse_move(&mut self, x: i32, y: i32) {
            if !self.tracking_mouse_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.hwnd,
                    dwHoverTime: 0,
                };
                if unsafe { TrackMouseEvent(&mut tme) }.is_ok() {
                    self.tracking_mouse_leave = true;
                }
            }

            if self.dragging_split {
                if let Some(ratio) = split_ratio_from_x(&self.layout, x) {
                    self.session.set_split_ratio(ratio);
                    self.sync_layout_and_views();
                    self.invalidate();
                }
                return;
            }

            if let Some(mut drag) = self.tab_drag.take() {
                let threshold = scale_px(TAB_DRAG_THRESHOLD_LOGICAL, self.dpi_scale);
                let is_top = self.layout.is_top_tabs;
                let moved = if is_top {
                    (x - drag.start_x).abs() > threshold
                } else {
                    (y - drag.start_y).abs() > threshold
                };
                if !drag.active && moved {
                    drag.active = true;
                }
                if drag.active {
                    if let Some(from_idx) = self
                        .session
                        .active_workspace()
                        .tabs
                        .iter()
                        .position(|t| t.id == drag.tab_id)
                    {
                        if let Some((target_id, _, _)) = self
                            .layout
                            .tab_rects
                            .iter()
                            .find(|(_, r, _)| {
                                !r.is_empty()
                                    && if is_top {
                                        x >= r.x && x < r.right()
                                    } else {
                                        y >= r.y && y < r.bottom()
                                    }
                            })
                            .copied()
                        {
                            if let Some(to_idx) = self
                                .session
                                .active_workspace()
                                .tabs
                                .iter()
                                .position(|t| t.id == target_id)
                            {
                                if from_idx != to_idx {
                                    self.session.reorder_tab(from_idx, to_idx);
                                    self.sync_layout_and_views();
                                    self.sync_active_tab_indicator_target(false);
                                    self.invalidate();
                                }
                            }
                        }
                    }
                }
                self.tab_drag = Some(drag);
                return;
            }

            let target = hit_test(&self.layout, x, y);
            if target != self.hovered_target {
                self.hovered_target = target;
                if target != HitTarget::None && target != HitTarget::DragArea {
                    self.motion.hover_alpha.snap(0.15);
                    self.motion
                        .hover_alpha
                        .set_target(1.0, ChromeMotionState::HOVER_DURATION_SECS);
                    self.ensure_anim_timer();
                } else {
                    self.motion.hover_alpha.snap(1.0);
                }
                self.invalidate();
            }

            let next_hover_tab = match target {
                HitTarget::Tab(id) | HitTarget::TabClose(id) => Some(id),
                _ => None,
            };
            if next_hover_tab != self.hovered_preview_tab {
                self.hovered_preview_tab = next_hover_tab;
                let rect = next_hover_tab.and_then(|id| self.find_tab_rect(id));
                self.on_tab_hover_changed(next_hover_tab, rect);
            }

            let next_tip_target = match target {
                HitTarget::Workspace(_)
                | HitTarget::Home
                | HitTarget::Passwords
                | HitTarget::Settings => target,
                _ => HitTarget::None,
            };
            if next_tip_target != self.hovered_tooltip_target {
                self.hovered_tooltip_target = next_tip_target;
                if next_hover_tab.is_none() {
                    self.on_tooltip_hover_changed(next_tip_target);
                }
            }
        }

        fn on_mouse_leave(&mut self) {
            self.tracking_mouse_leave = false;
            let mut dirty = false;
            if self.hovered_target != HitTarget::None {
                self.hovered_target = HitTarget::None;
                self.motion.hover_alpha.snap(1.0);
                dirty = true;
            }
            if self.hovered_preview_tab.take().is_some() {
                self.on_tab_hover_changed(None, None);
            }
            if self.hovered_tooltip_target != HitTarget::None {
                self.hovered_tooltip_target = HitTarget::None;
                self.on_tooltip_hover_changed(HitTarget::None);
            }
            if dirty {
                self.invalidate();
            }
        }

        fn on_left_button_down(&mut self, x: i32, y: i32) {
            if !self.popup_open_flag.get() {
                self.last_popover_kind = None;
                self.confirm_clear_passwords_until = None;
            }
            let target = hit_test(&self.layout, x, y);
            self.pending_hover = None;
            self.hovered_preview_tab = None;
            self.hovered_tooltip_target = HitTarget::None;
            self.deferred_ops.push(DeferredWinOp::CancelHoverTimerAndHide);
            if self.url_edit_active && !matches!(target, HitTarget::UrlBox | HitTarget::NewTab) {
                self.cancel_url_edit(matches!(target, HitTarget::DragArea | HitTarget::None));
            }
            match target {
                HitTarget::SidebarToggle => self.toggle_sidebar(),
                HitTarget::Back => self.go_back(),
                HitTarget::Forward => self.go_forward(),
                HitTarget::Reload => self.reload_focused_tab(),
                HitTarget::Home => {
                    let focused = self.session.focused_tab_id();
                    let target_url = self.settings.resolved_homepage_url();
                    self.navigate_tab(focused, &target_url);
                }
                HitTarget::UrlBox => self.focus_url_bar(),
                HitTarget::Shield => self.on_shield_clicked(self.layout.shield_btn),
                HitTarget::Passwords => self.on_passwords_clicked(self.layout.passwords_btn),
                HitTarget::SplitToggle => self.toggle_split_view(),
                HitTarget::RamPill => self.on_ram_pill_clicked(self.layout.ram_btn),
                HitTarget::Menu => self.on_menu_clicked(self.layout.menu_btn),
                HitTarget::WinMin => {
                    self.deferred_ops.push(DeferredWinOp::ShowWindow(SW_MINIMIZE));
                }
                HitTarget::WinMax => {
                    let cmd = if unsafe { IsZoomed(self.hwnd).as_bool() } {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    };
                    self.deferred_ops.push(DeferredWinOp::ShowWindow(cmd));
                }
                HitTarget::WinClose => unsafe {
                    let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                },
                HitTarget::Tab(tab_id) => {
                    self.activate_tab_by_id(tab_id);
                    self.tab_drag = Some(TabDragState {
                        tab_id,
                        start_x: x,
                        start_y: y,
                        active: false,
                    });
                    unsafe {
                        SetCapture(self.hwnd);
                    }
                }
                HitTarget::TabClose(tab_id) => self.close_tab_by_id(tab_id),
                HitTarget::NewTab => {
                    let url = self.settings.resolved_new_tab_url();
                    let focus = url == HOME_PAGE_URL || url == "about:blank";
                    self.open_new_tab(url);
                    if focus {
                        self.focus_url_bar_with_options(true, Some(String::new()));
                    } else if self.url_edit_active {
                        self.cancel_url_edit(true);
                    }
                }
                HitTarget::Workspace(ws_id) => self.switch_workspace_by_id(ws_id),
                HitTarget::Settings => self.on_settings_clicked(self.layout.settings_btn),
                HitTarget::SplitDivider => {
                    self.dragging_split = true;
                    unsafe {
                        SetCapture(self.hwnd);
                    }
                }
                HitTarget::DragArea | HitTarget::None => {
                    if self.url_edit_active {
                        self.cancel_url_edit(true);
                    }
                    self.dismiss_popups();
                }
                HitTarget::TabMute(_)
                | HitTarget::ZoomPill
                | HitTarget::Downloads
                | HitTarget::GameMode
                | HitTarget::SplitCloseLeft
                | HitTarget::SplitCloseRight
                | HitTarget::SplitSwap => {}
            }
        }

        fn on_left_button_up(&mut self) {
            let had_capture = self.dragging_split || self.tab_drag.is_some();
            self.dragging_split = false;
            self.tab_drag = None;
            if had_capture {
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
        }

        fn on_middle_button_down(&mut self, x: i32, y: i32) {
            if let HitTarget::Tab(tab_id) | HitTarget::TabClose(tab_id) =
                hit_test(&self.layout, x, y)
            {
                self.pending_hover = None;
                self.hovered_preview_tab = None;
                self.deferred_ops
                    .push(DeferredWinOp::CancelHoverTimerAndHide);
                self.close_tab_by_id(tab_id);
            }
        }

        fn on_right_button_up(&mut self, x: i32, y: i32) {
            if let HitTarget::Tab(tab_id) | HitTarget::TabClose(tab_id) =
                hit_test(&self.layout, x, y)
            {
                self.on_tab_context_menu(tab_id, x, y);
            }
        }

        fn on_mouse_wheel(&mut self, screen_x: i32, screen_y: i32, delta: i32) {
            let mut pt = POINT {
                x: screen_x,
                y: screen_y,
            };
            if !unsafe { ScreenToClient(self.hwnd, &mut pt) }.as_bool() {
                return;
            }
            let in_strip = if self.layout.is_top_tabs {
                self.layout.top_tab_strip.contains(pt.x, pt.y)
            } else {
                self.layout.left_rail.contains(pt.x, pt.y)
            };
            if !in_strip || self.layout.max_tab_scroll <= 0 {
                return;
            }
            let step = if self.layout.is_top_tabs {
                scale_px(88, self.dpi_scale).max(1)
            } else {
                scale_px(TAB_ROW_HEIGHT_LOGICAL, self.dpi_scale).max(1)
            };
            let scroll_delta = -((delta as i64 * step as i64) / 120) as i32;
            let base = if self.motion.tab_scroll.is_active() {
                self.motion.tab_scroll.target().round() as i32
            } else {
                self.tab_scroll_offset
            };
            let next = (base.saturating_add(scroll_delta)).clamp(0, self.layout.max_tab_scroll);
            if next != base || (!self.motion.tab_scroll.is_active() && next != self.tab_scroll_offset)
            {
                if !self.motion.tab_scroll.is_active() {
                    self.motion.tab_scroll.snap(self.tab_scroll_offset as f32);
                }
                self.motion
                    .tab_scroll
                    .set_target(next as f32, ChromeMotionState::TAB_SCROLL_DURATION_SECS);
                self.ensure_anim_timer();
                self.pending_hover = None;
                self.hovered_preview_tab = None;
                self.hovered_tooltip_target = HitTarget::None;
                self.deferred_ops.push(DeferredWinOp::CancelHoverTimerAndHide);
            }
        }

        fn take_deferred_ops(&mut self) -> Vec<DeferredWinOp> {
            std::mem::take(&mut self.deferred_ops)
        }

        fn shutdown_resources(&mut self) {
            self.window_alive.store(false, Ordering::Release);
            self.anim_timer_running = false;
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_ID_MAINTENANCE);
                let _ = KillTimer(Some(self.hwnd), TIMER_ID_HOVER_PREVIEW);
                let _ = KillTimer(Some(self.hwnd), TIMER_ID_ANIM);
            }
            self.webview.close_all();
        }
    }

    pub(crate) fn load_app_icon(hinst: HINSTANCE, cx: i32, cy: i32) -> HICON {
        unsafe {
            LoadImageW(
                Some(hinst),
                PCWSTR(std::ptr::without_provenance::<u16>(1)),
                IMAGE_ICON,
                cx,
                cy,
                LR_DEFAULTCOLOR,
            )
        }
        .map(|handle| HICON(handle.0))
        .unwrap_or_default()
    }

    pub fn run_browser_window_with_args(args: LaunchArgs) -> Result<(), String> {
        let is_private = args.is_private;
        let _runtime_version = check_webview2_runtime_version()?;
        let _com = ComGuard::init_sta()?;

        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }

        let hmod = unsafe { GetModuleHandleW(None) }
            .map_err(|err| format!("GetModuleHandleW failed: {err}"))?;
        let hinst = HINSTANCE(hmod.0);

        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(main_wnd_proc),
            hInstance: hinst,
            hIcon: load_app_icon(hinst, 32, 32),
            hIconSm: load_app_icon(hinst, 16, 16),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            lpszClassName: MAIN_CLASS_NAME,
            ..Default::default()
        };
        let _ = unsafe { RegisterClassExW(&wc) };

        let paths = AppPaths::default_windows();
        let initial_settings = Settings::load(&paths.settings_file());
        let win_w = DEFAULT_WIN_WIDTH_LOGICAL;
        let win_h = DEFAULT_WIN_HEIGHT_LOGICAL;
        let style = WS_POPUP
            | WS_THICKFRAME
            | WS_MINIMIZEBOX
            | WS_MAXIMIZEBOX
            | WS_SYSMENU
            | WS_CLIPCHILDREN;

        let title = if is_private {
            w!("AnvilBrowser — Gizli")
        } else {
            w!("AnvilBrowser")
        };

        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                MAIN_CLASS_NAME,
                title,
                style,
                120,
                80,
                win_w,
                win_h,
                None,
                None,
                Some(hinst),
                None,
            )
        }
        .map_err(|err| format!("CreateWindowExW main window failed: {err}"))?;

        let dpi = unsafe { GetDpiForWindow(hwnd) };
        let dpi_scale = if dpi == 0 {
            1.0
        } else {
            (dpi as f32 / 96.0).clamp(1.0, 4.0)
        };

        let target_w = scale_px(DEFAULT_WIN_WIDTH_LOGICAL, dpi_scale);
        let target_h = scale_px(DEFAULT_WIN_HEIGHT_LOGICAL, dpi_scale);
        let mon_rc = monitor_work_rect(hwnd);
        let mw = (mon_rc.right - mon_rc.left).max(MIN_WIN_WIDTH_LOGICAL);
        let mh = (mon_rc.bottom - mon_rc.top).max(MIN_WIN_HEIGHT_LOGICAL);
        let final_w = target_w.min(mw);
        let final_h = target_h.min(mh);
        let final_x = mon_rc.left + (mw - final_w) / 2;
        let final_y = mon_rc.top + (mh - final_h) / 2;
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                None,
                final_x,
                final_y,
                final_w,
                final_h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }

        let mut client = RECT::default();
        let _ = unsafe { GetClientRect(hwnd, &mut client) };
        let client_w = (client.right - client.left).max(0);
        let client_h = (client.bottom - client.top).max(0);

        let url_edit = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                w!(""),
                WS_CHILD | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_LEFT | ES_AUTOHSCROLL),
                0,
                0,
                10,
                10,
                Some(hwnd),
                Some(windows::Win32::UI::WindowsAndMessaging::HMENU(
                    URL_EDIT_CTRL_ID as *mut _,
                )),
                Some(hinst),
                None,
            )
        }
        .map_err(|err| format!("CreateWindowExW URL EDIT failed: {err}"))?;

        let edit_style = Rc::new(EditStyle::new());
        edit_style.apply(url_edit, theme_by_id(initial_settings.theme), dpi_scale);

        let _ = unsafe {
            SetWindowSubclass(
                url_edit,
                Some(url_edit_subclass_proc),
                URL_EDIT_SUBCLASS_ID,
                hwnd.0 as usize,
            )
        };

        let window_alive = Arc::new(AtomicBool::new(true));
        let (popup_action_tx, popup_action_rx) = mpsc::channel();
        let raw_hwnd = hwnd.0 as isize;
        let alive_popup = Arc::clone(&window_alive);
        let wake_popup: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if alive_popup.load(Ordering::Acquire) {
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(raw_hwnd as *mut _)),
                        WM_APP_POPUP_ACTION,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        });
        let popup_host = PopupHost::new(raw_hwnd, popup_action_tx, wake_popup)?;
        let popup_open_flag = popup_host.popover_open_flag();
        let hover_visible_flag = popup_host.hover_visible_flag();
        let find_visible_flag = popup_host.find_visible_flag();

        let mut app = BrowserApp::new(
            hwnd,
            url_edit,
            window_alive,
            Rc::clone(&edit_style),
            popup_action_rx,
            popup_open_flag,
            hover_visible_flag,
            find_visible_flag,
            paths,
            is_private,
            dpi_scale,
            client_w,
            client_h,
        );
        app.apply_dwm_attributes();
        app.init_webview_and_initial_tabs();
        app.apply_launch_urls(&args.open_urls);

        let ctx = Box::new(WindowContext {
            main_hwnd: hwnd,
            url_edit,
            edit_style,
            popup_host,
            fullscreen_flag: Cell::new(false),
            suppress_en_change: Cell::new(false),
            pending_url_submit: RefCell::new(None),
            dpi_scale: Cell::new(dpi_scale),
            app: RefCell::new(app),
        });
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(ctx) as isize);
            SetTimer(Some(hwnd), TIMER_ID_MAINTENANCE, MAINTENANCE_INTERVAL_MS, None);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = UpdateWindow(hwnd);
        }

        if !is_private && initial_settings.auto_check_updates {
            let _ = with_ctx(hwnd, |ctx| {
                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                    app.start_update_check(true);
                }
            });
        }

        let mut msg = MSG::default();
        loop {
            let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
            if ret.0 <= 0 {
                break;
            }
            if !try_handle_shortcut(&msg, hwnd) {
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        Ok(())
    }

    fn try_handle_shortcut(msg: &MSG, main_hwnd: HWND) -> bool {
        if msg.message != WM_KEYDOWN && msg.message != WM_SYSKEYDOWN {
            return false;
        }
        if !unsafe { IsWindow(Some(main_hwnd)).as_bool() } {
            return false;
        }
        let target = msg.hwnd;
        let is_owned_target = target == main_hwnd
            || unsafe { IsChild(main_hwnd, target).as_bool() }
            || with_ctx(main_hwnd, |ctx| {
                let raw = target.0 as isize;
                let popover_raw = ctx.popup_host.popover_hwnd_raw();
                let find_raw = ctx.popup_host.find_hwnd_raw();
                (popover_raw != 0 && raw == popover_raw)
                    || (find_raw != 0
                        && (raw == find_raw
                            || unsafe { IsChild(HWND(find_raw as *mut _), target).as_bool() }))
            })
            .unwrap_or(false);
        if !is_owned_target {
            return false;
        }

        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        let alt = unsafe { GetKeyState(VK_MENU.0 as i32) } < 0;
        let vk = msg.wParam.0 as u16;
        let Some(action) = shortcut_to_action(vk, ctrl, shift, alt) else {
            return false;
        };

        if action == BrowserAction::Escape {
            let consume = with_ctx(main_hwnd, |ctx| {
                ctx.app
                    .try_borrow()
                    .map(|app| app.should_consume_escape())
                    .unwrap_or(false)
            })
            .unwrap_or(false);
            if !consume {
                return false;
            }
        }

        let deferred = with_ctx(main_hwnd, |ctx| {
            if let Ok(mut app) = ctx.app.try_borrow_mut() {
                app.handle_action(action);
                ctx.fullscreen_flag.set(app.is_fullscreen());
                app.take_deferred_ops()
            } else {
                Vec::new()
            }
        });
        if let Some(ops) = deferred {
            run_deferred_ops(main_hwnd, ops);
        }
        true
    }

    fn with_ctx<R>(hwnd: HWND, f: impl FnOnce(&WindowContext) -> R) -> Option<R> {
        let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const WindowContext;
        if ptr.is_null() {
            return None;
        }
        Some(f(unsafe { &*ptr }))
    }

    fn run_deferred_ops(hwnd: HWND, ops: Vec<DeferredWinOp>) {
        if ops.is_empty() {
            return;
        }
        let _ = with_ctx(hwnd, |ctx| {
            exec_deferred_ops(ctx.main_hwnd, ctx.url_edit, &ctx.popup_host, ops);
        });
    }

    fn exec_deferred_ops(
        hwnd: HWND,
        url_edit: HWND,
        popup_host: &PopupHost,
        ops: Vec<DeferredWinOp>,
    ) {
        for op in ops {
            match op {
                DeferredWinOp::ShowAndFocusUrlEdit {
                    rect,
                    initial_text,
                    select_all,
                } => {
                    if let Some(text) = initial_text {
                        let wide = HSTRING::from(text.as_str());
                        let _ = with_ctx(hwnd, |ctx| ctx.suppress_en_change.set(true));
                        unsafe {
                            let _ = SetWindowTextW(url_edit, &wide);
                        }
                        let _ = with_ctx(hwnd, |ctx| ctx.suppress_en_change.set(false));
                    }
                    unsafe {
                        let _ = SetWindowPos(
                            url_edit,
                            Some(HWND_TOP),
                            rect.x,
                            rect.y,
                            rect.w,
                            rect.h,
                            SWP_SHOWWINDOW,
                        );
                        let _ = SetFocus(Some(url_edit));
                        if select_all {
                            let _ = SendMessageW(
                                url_edit,
                                EM_SETSEL,
                                Some(WPARAM(0)),
                                Some(LPARAM(-1)),
                            );
                        }
                    }
                }
                DeferredWinOp::HideUrlEdit { focus_webview } => {
                    unsafe {
                        let _ = ShowWindow(url_edit, SW_HIDE);
                        if focus_webview.is_some() && IsWindow(Some(hwnd)).as_bool() {
                            let _ = SetFocus(Some(hwnd));
                        }
                    }
                    if let Some(tab_id) = focus_webview {
                        let _ = with_ctx(hwnd, |ctx| {
                            if let Ok(mut app) = ctx.app.try_borrow_mut() {
                                app.webview.focus_tab(tab_id);
                            }
                        });
                    }
                }
                DeferredWinOp::ShowWindow(cmd) => unsafe {
                    let _ = ShowWindow(hwnd, cmd);
                },
                DeferredWinOp::EnterFullscreen { style, bounds } => unsafe {
                    SetWindowLongPtrW(hwnd, GWL_STYLE, style);
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        bounds.left,
                        bounds.top,
                        bounds.right - bounds.left,
                        bounds.bottom - bounds.top,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                    );
                },
                DeferredWinOp::ExitFullscreen { style, placement } => unsafe {
                    if let Some(orig_style) = style {
                        SetWindowLongPtrW(hwnd, GWL_STYLE, orig_style);
                    }
                    if let Some(wp) = placement {
                        let _ = SetWindowPlacement(hwnd, &wp);
                    }
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                    );
                },
                DeferredWinOp::ShowHoverPreview {
                    screen_rect,
                    data,
                    theme_id,
                    dpi_scale,
                    below_anchor,
                } => {
                    popup_host.show_hover_preview_at(
                        screen_rect,
                        data,
                        theme_by_id(theme_id),
                        dpi_scale,
                        below_anchor,
                    );
                }
                DeferredWinOp::ShowTooltip {
                    screen_rect,
                    text,
                    theme_id,
                    dpi_scale,
                } => {
                    popup_host.show_tooltip(
                        screen_rect,
                        &text,
                        theme_by_id(theme_id),
                        dpi_scale,
                    );
                }
                DeferredWinOp::ArmHoverTimer => unsafe {
                    SetTimer(Some(hwnd), TIMER_ID_HOVER_PREVIEW, HOVER_PREVIEW_DELAY_MS, None);
                },
                DeferredWinOp::CancelHoverTimerAndHide => {
                    unsafe {
                        let _ = KillTimer(Some(hwnd), TIMER_ID_HOVER_PREVIEW);
                    }
                    popup_host.hide_hover_preview();
                }
                DeferredWinOp::TogglePopover {
                    kind,
                    screen_rect,
                    data,
                    theme_id,
                    dpi_scale,
                } => {
                    if popup_host.current_popover_kind().as_ref() == Some(&kind) {
                        popup_host.hide_popover();
                    } else if !popup_host.recently_deactivated_kind(&kind) {
                        popup_host.hide_hover_preview();
                        popup_host.show_popover(
                            kind,
                            screen_rect,
                            data,
                            theme_by_id(theme_id),
                            dpi_scale,
                        );
                    }
                }
                DeferredWinOp::ShowPopover {
                    kind,
                    screen_rect,
                    data,
                    theme_id,
                    dpi_scale,
                } => {
                    popup_host.hide_hover_preview();
                    if !matches!(kind, PopupKind::Autocomplete)
                        && !popup_host.has_open_interactive_popup()
                        && unsafe { IsWindow(Some(hwnd)).as_bool() }
                    {
                        unsafe {
                            let _ = SetFocus(Some(hwnd));
                        }
                    }
                    popup_host.show_popover(
                        kind,
                        screen_rect,
                        data,
                        theme_by_id(theme_id),
                        dpi_scale,
                    );
                }
                DeferredWinOp::RefreshPopover {
                    only_kind,
                    data,
                    theme_id,
                    dpi_scale,
                } => {
                    popup_host.refresh_popover_if_open(
                        only_kind.as_ref(),
                        data,
                        theme_by_id(theme_id),
                        dpi_scale,
                    );
                }
                DeferredWinOp::HidePopover => {
                    popup_host.hide_popover();
                }
                DeferredWinOp::ShowFindBar {
                    screen_rect,
                    theme_id,
                    dpi_scale,
                } => {
                    popup_host.hide_hover_preview();
                    popup_host.show_find_bar(screen_rect, theme_by_id(theme_id), dpi_scale);
                }
                DeferredWinOp::ApplyThemeToFindBar {
                    theme_id,
                    dpi_scale,
                } => {
                    popup_host.apply_theme_to_find_bar(theme_by_id(theme_id), dpi_scale);
                }
                DeferredWinOp::HideFindBar { focus_webview } => {
                    popup_host.hide_find_bar();
                    if let Some(tab_id) = focus_webview {
                        let _ = with_ctx(hwnd, |ctx| {
                            if let Ok(mut app) = ctx.app.try_borrow_mut() {
                                app.webview.focus_tab(tab_id);
                            }
                        });
                    }
                }
                DeferredWinOp::HideAllPopups => {
                    unsafe {
                        let _ = KillTimer(Some(hwnd), TIMER_ID_HOVER_PREVIEW);
                    }
                    popup_host.hide_all();
                }
                DeferredWinOp::PickCsvAndImport => {
                    if let Some(csv_path) = passwords::pick_csv_file_dialog(hwnd.0 as isize) {
                        let status_msg = match std::fs::File::open(&csv_path) {
                            Ok(file) => {
                                let mut buf = Vec::new();
                                match file
                                    .take(MAX_CSV_IMPORT_BYTES.saturating_add(1))
                                    .read_to_end(&mut buf)
                                {
                                    Ok(_) if buf.len() as u64 > MAX_CSV_IMPORT_BYTES => {
                                        zeroize_bytes(&mut buf);
                                        "CSV dosyası çok büyük (en fazla 20 MB).".to_string()
                                    }
                                    Ok(_) => match String::from_utf8(buf) {
                                        Ok(mut raw) => {
                                            let parsed = passwords::parse_google_chrome_csv(&raw);
                                            zeroize_string(&mut raw);
                                            match parsed {
                                                Ok(mut creds) => {
                                                    let now_ms = now_epoch_ms() as i64;
                                                    let msg = with_ctx(hwnd, |ctx| {
                                                        if let Ok(mut app) =
                                                            ctx.app.try_borrow_mut()
                                                        {
                                                            let msg = if let Some(ref db) = app.db {
                                                                match db.import_credentials(
                                                                    &creds, now_ms,
                                                                ) {
                                                                    Ok((ins, upd)) => format!(
                                                                        "İçe aktarıldı: {ins} yeni, {upd} güncellendi"
                                                                    ),
                                                                    Err(e) => {
                                                                        format!("Hata: {e}")
                                                                    }
                                                                }
                                                            } else {
                                                                "Veritabanı kullanılamıyor."
                                                                    .to_string()
                                                            };
                                                            app.password_import_status =
                                                                Some(msg.clone());
                                                            app.refresh_password_match_cache();
                                                            app.invalidate();
                                                            msg
                                                        } else {
                                                            "İçe aktarma tamamlanamadı.".to_string()
                                                        }
                                                    })
                                                    .unwrap_or_else(|| {
                                                        "İçe aktarma tamamlanamadı.".to_string()
                                                    });
                                                    for cred in &mut creds {
                                                        zeroize_string(&mut cred.password);
                                                    }
                                                    msg
                                                }
                                                Err(err) => err,
                                            }
                                        }
                                        Err(err) => {
                                            let mut invalid = err.into_bytes();
                                            zeroize_bytes(&mut invalid);
                                            "CSV dosyası geçerli UTF-8 kodlamasında değil."
                                                .to_string()
                                        }
                                    },
                                    Err(err) => {
                                        zeroize_bytes(&mut buf);
                                        format!("Dosya okunamadı: {err}")
                                    }
                                }
                            }
                            Err(err) => format!("Dosya açılamadı: {err}"),
                        };
                        let reopen = with_ctx(hwnd, |ctx| {
                            let Ok(mut app) = ctx.app.try_borrow_mut() else {
                                return None;
                            };
                            app.password_import_status = Some(status_msg);
                            let anchor = app.settings_anchor_screen_rect();
                            let kind = PopupKind::SettingsDrawer(SettingsCategory::Passwords);
                            let data = app.build_popover_data(None, Vec::new(), false);
                            let theme_id = app.settings.theme;
                            let dpi = app.dpi_scale;
                            app.last_popover_kind = Some(kind.clone());
                            Some((kind, anchor, data, theme_id, dpi))
                        })
                        .flatten();
                        if let Some((kind, anchor, data, theme_id, dpi)) = reopen {
                            popup_host.show_popover(kind, anchor, data, theme_by_id(theme_id), dpi);
                        }
                    }
                }
                DeferredWinOp::PickDownloadDir => {
                    if let Some(dir) =
                        passwords::pick_folder_dialog(hwnd.0 as isize, "İndirme Klasörü Seç")
                    {
                        let reopen = with_ctx(hwnd, |ctx| {
                            let Ok(mut app) = ctx.app.try_borrow_mut() else {
                                return None;
                            };
                            app.settings.download_dir = Some(dir.to_string_lossy().to_string());
                            app.webview.set_download_dir(Some(dir));
                            app.save_settings_if_normal();
                            let anchor = app.settings_anchor_screen_rect();
                            let kind = PopupKind::SettingsDrawer(SettingsCategory::Updates);
                            let data = app.build_popover_data(None, Vec::new(), false);
                            let theme_id = app.settings.theme;
                            let dpi = app.dpi_scale;
                            app.last_popover_kind = Some(kind.clone());
                            Some((kind, anchor, data, theme_id, dpi))
                        })
                        .flatten();
                        if let Some((kind, anchor, data, theme_id, dpi)) = reopen {
                            popup_host.show_popover(kind, anchor, data, theme_by_id(theme_id), dpi);
                        }
                    }
                }
                DeferredWinOp::StartAnimTimer => unsafe {
                    SetTimer(Some(hwnd), TIMER_ID_ANIM, ANIM_FRAME_MS, None);
                },
                DeferredWinOp::StopAnimTimer => unsafe {
                    let _ = KillTimer(Some(hwnd), TIMER_ID_ANIM);
                },
                DeferredWinOp::DestroyMainWindow => unsafe {
                    let _ = DestroyWindow(hwnd);
                },
            }
        }
    }

    unsafe extern "system" fn main_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_NCACTIVATE => {
                if IsIconic(hwnd).as_bool() {
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                } else {
                    LRESULT(1)
                }
            }
            WM_NCPAINT => LRESULT(0),
            WM_NCCALCSIZE => {
                if wparam.0 != 0 {
                    let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
                    let is_fs = with_ctx(hwnd, |ctx| ctx.fullscreen_flag.get()).unwrap_or(false);
                    if !is_fs && IsZoomed(hwnd).as_bool() {
                        params.rgrc[0] = monitor_work_rect(hwnd);
                    }
                }
                LRESULT(0)
            }
            WM_GETMINMAXINFO => {
                let info = &mut *(lparam.0 as *mut MINMAXINFO);
                let dpi = with_ctx(hwnd, |ctx| ctx.dpi_scale.get()).unwrap_or(1.0);
                info.ptMinTrackSize.x = scale_px(MIN_WIN_WIDTH_LOGICAL, dpi);
                info.ptMinTrackSize.y = scale_px(MIN_WIN_HEIGHT_LOGICAL, dpi);
                LRESULT(0)
            }
            WM_NCHITTEST => {
                let sx = (lparam.0 & 0xFFFF) as i16 as i32;
                let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let mut pt = POINT { x: sx, y: sy };
                if !ScreenToClient(hwnd, &mut pt).as_bool() {
                    return DefWindowProcW(hwnd, msg, wparam, lparam);
                }
                let hit = with_ctx(hwnd, |ctx| {
                    let Ok(app) = ctx.app.try_borrow() else {
                        return HTCLIENT as isize;
                    };
                    if !app.is_fullscreen() && !IsZoomed(hwnd).as_bool() {
                        let b = scale_px(RESIZE_BORDER_LOGICAL, app.dpi_scale);
                        let w = app.client_w;
                        let h = app.client_h;
                        let on_left = pt.x >= 0 && pt.x < b;
                        let on_right = pt.x >= w - b && pt.x < w;
                        let on_top = pt.y >= 0 && pt.y < b;
                        let on_bottom = pt.y >= h - b && pt.y < h;
                        let over_win_ctrl = matches!(
                            hit_test(&app.layout, pt.x, pt.y),
                            HitTarget::WinMin | HitTarget::WinMax | HitTarget::WinClose
                        );
                        if !over_win_ctrl {
                            if on_top && on_left {
                                return HTTOPLEFT as isize;
                            }
                            if on_top && on_right {
                                return HTTOPRIGHT as isize;
                            }
                            if on_bottom && on_left {
                                return HTBOTTOMLEFT as isize;
                            }
                            if on_bottom && on_right {
                                return HTBOTTOMRIGHT as isize;
                            }
                            if on_left {
                                return HTLEFT as isize;
                            }
                            if on_right {
                                return HTRIGHT as isize;
                            }
                            if on_top {
                                return HTTOP as isize;
                            }
                            if on_bottom {
                                return HTBOTTOM as isize;
                            }
                        }
                    }
                    match hit_test(&app.layout, pt.x, pt.y) {
                        HitTarget::DragArea => HTCAPTION as isize,
                        _ => HTCLIENT as isize,
                    }
                });
                LRESULT(hit.unwrap_or(HTCLIENT as isize))
            }
            WM_SETCURSOR => {
                if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                    let cursor_id = with_ctx(hwnd, |ctx| {
                        let Ok(app) = ctx.app.try_borrow() else {
                            return IDC_ARROW;
                        };
                        if app.dragging_split || app.hovered_target == HitTarget::SplitDivider {
                            IDC_SIZEWE
                        } else if app.hovered_target == HitTarget::UrlBox {
                            IDC_IBEAM
                        } else if matches!(
                            app.hovered_target,
                            HitTarget::SidebarToggle
                                | HitTarget::Back
                                | HitTarget::Forward
                                | HitTarget::Reload
                                | HitTarget::Home
                                | HitTarget::Shield
                                | HitTarget::Passwords
                                | HitTarget::SplitToggle
                                | HitTarget::RamPill
                                | HitTarget::Menu
                                | HitTarget::WinMin
                                | HitTarget::WinMax
                                | HitTarget::WinClose
                                | HitTarget::Tab(_)
                                | HitTarget::TabMute(_)
                                | HitTarget::TabClose(_)
                                | HitTarget::ZoomPill
                                | HitTarget::Downloads
                                | HitTarget::GameMode
                                | HitTarget::SplitCloseLeft
                                | HitTarget::SplitCloseRight
                                | HitTarget::SplitSwap
                                | HitTarget::NewTab
                                | HitTarget::Workspace(_)
                                | HitTarget::Settings
                        ) {
                            IDC_HAND
                        } else {
                            IDC_ARROW
                        }
                    })
                    .unwrap_or(IDC_ARROW);
                    if let Ok(cursor) = LoadCursorW(None, cursor_id) {
                        SetCursor(Some(cursor));
                    }
                    return LRESULT(1);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let _ = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.paint(hdc);
                    }
                });
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_SIZE => {
                let w = (lparam.0 & 0xFFFF) as u16 as i32;
                let h = ((lparam.0 >> 16) & 0xFFFF) as u16 as i32;
                let is_max = IsZoomed(hwnd).as_bool();
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.client_w = w;
                        app.client_h = h;
                        if is_max != app.was_maximized {
                            app.was_maximized = is_max;
                            app.apply_dwm_attributes();
                        }
                        app.dismiss_popups();
                        app.sync_layout_and_views();
                        let scroll_snap = app.tab_scroll_offset as f32;
                        app.motion.tab_scroll.snap(scroll_snap);
                        app.sync_active_tab_indicator_target(false);
                        app.invalidate();
                        ctx.fullscreen_flag.set(app.is_fullscreen());
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                LRESULT(0)
            }
            WM_MOVE => {
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.dismiss_popups();
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let new_dpi = (wparam.0 & 0xFFFF) as f32;
                let new_scale = (new_dpi / 96.0).clamp(1.0, 4.0);
                let suggested = *(lparam.0 as *const RECT);
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    ctx.dpi_scale.set(new_scale);
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.dpi_scale = new_scale;
                        app.edit_style
                            .apply(app.url_edit, app.theme(), new_scale);
                        app.dismiss_popups();
                        app.sync_layout_and_views();
                        let scroll_snap = app.tab_scroll_offset as f32;
                        app.motion.tab_scroll.snap(scroll_snap);
                        app.sync_active_tab_indicator_target(false);
                        app.invalidate();
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                LRESULT(0)
            }
            WM_CTLCOLOREDIT => {
                let hdc = HDC(wparam.0 as *mut _);
                if let Some(brush_raw) = with_ctx(hwnd, |ctx| {
                    if lparam.0 == ctx.url_edit.0 as isize {
                        let bg = ctx.edit_style.bg_color.get();
                        let fg = ctx.edit_style.fg_color.get();
                        SetBkColor(hdc, COLORREF(bg));
                        SetTextColor(hdc, COLORREF(fg));
                        ctx.edit_style.brush.get()
                    } else {
                        0
                    }
                }) {
                    if brush_raw != 0 {
                        return LRESULT(brush_raw);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_COMMAND => {
                let ctrl_id = wparam.0 & 0xFFFF;
                let notify_code = ((wparam.0 >> 16) & 0xFFFF) as u32;
                if ctrl_id == URL_EDIT_CTRL_ID {
                    if notify_code == EN_SETFOCUS {
                        if let Some(ops) = with_ctx(hwnd, |ctx| {
                            if let Ok(mut app) = ctx.app.try_borrow_mut() {
                                app.url_edit_active = true;
                                app.motion.url_focus_alpha.set_target(
                                    1.0,
                                    ChromeMotionState::URL_FOCUS_DURATION_SECS,
                                );
                                app.ensure_anim_timer();
                                app.invalidate();
                                app.take_deferred_ops()
                            } else {
                                Vec::new()
                            }
                        }) {
                            run_deferred_ops(hwnd, ops);
                        }
                    } else if notify_code == EN_CHANGE {
                        let suppressed =
                            with_ctx(hwnd, |ctx| ctx.suppress_en_change.get()).unwrap_or(false);
                        if !suppressed {
                            let text = with_ctx(hwnd, |ctx| read_window_text(ctx.url_edit));
                            if let Some(text) = text {
                                if let Some(ops) = with_ctx(hwnd, |ctx| {
                                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                                        app.on_url_text_changed(&text);
                                        app.take_deferred_ops()
                                    } else {
                                        Vec::new()
                                    }
                                }) {
                                    run_deferred_ops(hwnd, ops);
                                }
                            }
                        }
                    } else if notify_code == EN_KILLFOCUS {
                        if let Some(ops) = with_ctx(hwnd, |ctx| {
                            if let Ok(mut app) = ctx.app.try_borrow_mut() {
                                app.cancel_url_edit(false);
                                app.take_deferred_ops()
                            } else {
                                Vec::new()
                            }
                        }) {
                            run_deferred_ops(hwnd, ops);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_APP_URL_SUBMIT => {
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    let pending_text = ctx.pending_url_submit.borrow_mut().take();
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.submit_url_edit_with_text(pending_text);
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                LRESULT(0)
            }
            WM_APP_URL_CANCEL => {
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.cancel_url_edit(true);
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                LRESULT(0)
            }
            WM_APP_WEBVIEW_WAKE => {
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.drain_webview_events();
                        ctx.fullscreen_flag.set(app.is_fullscreen());
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                LRESULT(0)
            }
            WM_APP_POPUP_ACTION => {
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.drain_popup_actions();
                        ctx.fullscreen_flag.set(app.is_fullscreen());
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                LRESULT(0)
            }
            WM_APP_ADBLOCK_REFRESH_DONE => {
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.drain_adblock_refresh();
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                LRESULT(0)
            }
            WM_APP_UPDATE_EVENT => {
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.drain_update_events();
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                LRESULT(0)
            }
            WM_COPYDATA => {
                if lparam.0 != 0 {
                    let cds = &*(lparam.0 as *const COPYDATASTRUCT);
                    let len = cds.cbData as usize;
                    if !cds.lpData.is_null() && len > 0 && len <= MAX_COPYDATA_BYTES {
                        let bytes = std::slice::from_raw_parts(cds.lpData as *const u8, len);
                        if let Some(urls) = decode_copydata_urls(cds.dwData, bytes) {
                            if let Some(ops) = with_ctx(hwnd, |ctx| {
                                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                                    for url in urls {
                                        app.open_new_tab(url);
                                    }
                                    app.take_deferred_ops()
                                } else {
                                    Vec::new()
                                }
                            }) {
                                run_deferred_ops(hwnd, ops);
                            }
                            return LRESULT(1);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == TIMER_ID_MAINTENANCE {
                    let _ = with_ctx(hwnd, |ctx| {
                        if let Ok(mut app) = ctx.app.try_borrow_mut() {
                            app.on_maintenance_timer();
                        }
                    });
                } else if wparam.0 == TIMER_ID_HOVER_PREVIEW {
                    let _ = KillTimer(Some(hwnd), TIMER_ID_HOVER_PREVIEW);
                    if let Some(ops) = with_ctx(hwnd, |ctx| {
                        if let Ok(mut app) = ctx.app.try_borrow_mut() {
                            app.show_pending_hover_preview();
                            app.take_deferred_ops()
                        } else {
                            Vec::new()
                        }
                    }) {
                        run_deferred_ops(hwnd, ops);
                    }
                } else if wparam.0 == TIMER_ID_ANIM {
                    if let Some(ops) = with_ctx(hwnd, |ctx| {
                        if let Ok(mut app) = ctx.app.try_borrow_mut() {
                            app.on_anim_timer();
                            app.take_deferred_ops()
                        } else {
                            Vec::new()
                        }
                    }) {
                        run_deferred_ops(hwnd, ops);
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_mouse_move(x, y);
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_mouse_leave();
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_left_button_down(x, y);
                        ctx.fullscreen_flag.set(app.is_fullscreen());
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                let _ = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_left_button_up();
                    }
                });
                LRESULT(0)
            }
            WM_ACTIVATEAPP => {
                if wparam.0 == 0 {
                    let _ = KillTimer(Some(hwnd), TIMER_ID_HOVER_PREVIEW);
                    let hide_auto = with_ctx(hwnd, |ctx| {
                        let was_auto = if let Ok(mut app) = ctx.app.try_borrow_mut() {
                            app.pending_hover = None;
                            app.hovered_preview_tab = None;
                            app.confirm_clear_passwords_until = None;
                            if matches!(app.last_popover_kind, Some(PopupKind::Autocomplete)) {
                                app.last_popover_kind = None;
                                true
                            } else {
                                if !app.popup_open_flag.get() {
                                    app.last_popover_kind = None;
                                }
                                false
                            }
                        } else {
                            false
                        };
                        ctx.popup_host.hide_hover_preview();
                        was_auto
                    })
                    .unwrap_or(false);
                    if hide_auto {
                        let _ = with_ctx(hwnd, |ctx| {
                            ctx.popup_host.hide_popover();
                        });
                    }
                }
                LRESULT(0)
            }
            WM_MBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_middle_button_down(x, y);
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_right_button_up(x, y);
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let sx = (lparam.0 & 0xFFFF) as i16 as i32;
                let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_mouse_wheel(sx, sy, delta);
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        if !app.is_private && app.settings.clear_history_on_exit {
                            if let Some(ref db) = app.db {
                                let _ = db.clear_history();
                            }
                        }
                        app.save_state_if_normal();
                        app.shutdown_resources();
                        app.deferred_ops.push(DeferredWinOp::DestroyMainWindow);
                        app.take_deferred_ops()
                    } else {
                        vec![DeferredWinOp::DestroyMainWindow]
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                } else {
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.shutdown_resources();
                    }
                    ctx.popup_host.destroy();
                    ctx.edit_style.destroy(ctx.url_edit);
                });
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_NCDESTROY => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowContext;
                if !ptr.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(ptr));
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe extern "system" fn url_edit_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        uid_subclass: usize,
        dw_ref_data: usize,
    ) -> LRESULT {
        let main_hwnd = HWND(dw_ref_data as *mut _);
        match msg {
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                if vk == 0x0D {
                    // VK_RETURN: snapshot text before EN_KILLFOCUS can clear/hide url_edit.
                    let raw = read_window_text(hwnd);
                    let _ = with_ctx(main_hwnd, |ctx| {
                        *ctx.pending_url_submit.borrow_mut() = Some(raw);
                    });
                    let _ = PostMessageW(
                        Some(main_hwnd),
                        WM_APP_URL_SUBMIT,
                        WPARAM(0),
                        LPARAM(0),
                    );
                    return LRESULT(0);
                }
                if vk == 0x1B {
                    // VK_ESCAPE
                    let _ = with_ctx(main_hwnd, |ctx| {
                        *ctx.pending_url_submit.borrow_mut() = None;
                    });
                    let _ = PostMessageW(
                        Some(main_hwnd),
                        WM_APP_URL_CANCEL,
                        WPARAM(0),
                        LPARAM(0),
                    );
                    return LRESULT(0);
                }
                if vk == 0x41 {
                    // Ctrl+A select all
                    let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                    let alt = GetKeyState(VK_MENU.0 as i32) < 0;
                    let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    if ctrl && !alt && !shift {
                        let _ = SendMessageW(
                            hwnd,
                            EM_SETSEL,
                            Some(WPARAM(0)),
                            Some(LPARAM(-1)),
                        );
                        return LRESULT(0);
                    }
                }
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            WM_CHAR => {
                // Suppress system ding beep for handled Enter, Escape, and Ctrl+A keys.
                let ch = wparam.0 as u32;
                if ch == 0x0D || ch == 0x0A || ch == 0x1B || ch == 0x01 {
                    return LRESULT(0);
                }
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(hwnd, Some(url_edit_subclass_proc), uid_subclass);
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            _ => DefSubclassProc(hwnd, msg, wparam, lparam),
        }
    }

    fn read_window_text(hwnd: HWND) -> String {
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let copied = unsafe { GetWindowTextW(hwnd, &mut buf) };
        if copied <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..copied as usize])
    }

    fn color_to_colorref(c: Color) -> COLORREF {
        COLORREF((c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16))
    }

    fn opaque_theme_bg(theme: &ThemeTokens) -> Color {
        let fallback = if theme.is_dark {
            Color::hex(0x000000)
        } else {
            Color::hex(0xFFFFFF)
        };
        theme.bg.opaque_over(fallback)
    }

    fn monitor_work_rect(hwnd: HWND) -> RECT {
        let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
            mi.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1280,
                bottom: 800,
            }
        }
    }

    fn monitor_full_rect(hwnd: HWND) -> RECT {
        let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
            mi.rcMonitor
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1280,
                bottom: 800,
            }
        }
    }

    fn client_rect_to_screen(hwnd: HWND, r: Rect) -> Rect {
        let mut pt = POINT { x: r.x, y: r.y };
        let _ = unsafe { ClientToScreen(hwnd, &mut pt) };
        Rect::new(pt.x, pt.y, r.w, r.h)
    }

    fn now_epoch_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    fn fnv1a_64(input: &str) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for b in input.bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash
    }

    fn favicon_cache_path(favicons_dir: &Path, host: &str) -> PathBuf {
        let norm = host.trim().trim_end_matches('.').to_ascii_lowercase();
        favicons_dir.join(format!("{:016x}.png", fnv1a_64(&norm)))
    }

    fn load_home_favicon_data_uri(favicons_dir: &Path, host: &str) -> Option<String> {
        let path = favicon_cache_path(favicons_dir, host);
        let meta = std::fs::metadata(&path).ok()?;
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_HOME_FAVICON_BYTES as u64 {
            return None;
        }
        let bytes = std::fs::read(&path).ok()?;
        if bytes.len() < 8 || bytes[..8] != [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
            return None;
        }
        Some(format!("data:image/png;base64,{}", encode_base64(&bytes)))
    }

    fn encode_base64(input: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
        let mut i = 0;
        while i < input.len() {
            let b0 = input[i] as u32;
            let b1 = if i + 1 < input.len() { input[i + 1] as u32 } else { 0 };
            let b2 = if i + 2 < input.len() { input[i + 2] as u32 } else { 0 };
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
            if i + 1 < input.len() {
                out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
            } else {
                out.push('=');
            }
            if i + 2 < input.len() {
                out.push(TABLE[(n & 0x3F) as usize] as char);
            } else {
                out.push('=');
            }
            i += 3;
        }
        out
    }

    fn zeroize_bytes(bytes: &mut [u8]) {
        unsafe {
            for b in bytes {
                std::ptr::write_volatile(b, 0);
            }
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }

    fn zeroize_string(s: &mut String) {
        // SAFETY: We overwrite bytes with valid ASCII 0x00, keeping UTF-8 validity intact.
        unsafe {
            zeroize_bytes(s.as_bytes_mut());
        }
        s.clear();
    }

    fn copy_text_to_clipboard_sensitive(hwnd: HWND, text: &str) -> bool {
        const CF_UNICODETEXT: u32 = 13;
        const GMEM_MOVEABLE: u32 = 0x0002;
        #[link(name = "user32")]
        extern "system" {
            fn OpenClipboard(h_wnd_new_owner: isize) -> i32;
            fn EmptyClipboard() -> i32;
            fn SetClipboardData(u_format: u32, h_mem: isize) -> isize;
            fn RegisterClipboardFormatW(lpsz_format: *const u16) -> u32;
            fn CloseClipboard() -> i32;
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> isize;
            fn GlobalLock(h_mem: isize) -> *mut u8;
            fn GlobalUnlock(h_mem: isize) -> i32;
            fn GlobalFree(h_mem: isize) -> isize;
        }

        unsafe fn set_clipboard_dword_format(name: &str, value: u32) {
            let mut wide_name: Vec<u16> = name.encode_utf16().collect();
            wide_name.push(0);
            let fmt = RegisterClipboardFormatW(wide_name.as_ptr());
            if fmt == 0 {
                return;
            }
            let hmem = GlobalAlloc(GMEM_MOVEABLE, size_of::<u32>());
            if hmem == 0 {
                return;
            }
            let ptr = GlobalLock(hmem);
            if !ptr.is_null() {
                let bytes = value.to_le_bytes();
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
                let _ = GlobalUnlock(hmem);
                if SetClipboardData(fmt, hmem) == 0 {
                    let _ = GlobalFree(hmem);
                }
            } else {
                let _ = GlobalFree(hmem);
            }
        }

        let mut wide: Vec<u16> = text.encode_utf16().collect();
        wide.push(0);
        let byte_len = wide.len().saturating_mul(2);

        let ok = unsafe {
            if OpenClipboard(hwnd.0 as isize) == 0 {
                false
            } else {
                let mut success = false;
                if EmptyClipboard() != 0 {
                    let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
                    if hmem != 0 {
                        let ptr = GlobalLock(hmem);
                        if !ptr.is_null() {
                            std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr, byte_len);
                            let _ = GlobalUnlock(hmem);
                            if SetClipboardData(CF_UNICODETEXT, hmem) != 0 {
                                // Windows 10/11 clipboard privacy markers: block history, cloud sync, and monitors.
                                set_clipboard_dword_format("CanIncludeInClipboardHistory", 0);
                                set_clipboard_dword_format("CanUploadToCloudClipboard", 0);
                                set_clipboard_dword_format(
                                    "ExcludeClipboardContentFromMonitorProcessing",
                                    1,
                                );
                                success = true;
                            } else {
                                let wipe_ptr = GlobalLock(hmem);
                                if !wipe_ptr.is_null() {
                                    for i in 0..byte_len {
                                        std::ptr::write_volatile(wipe_ptr.add(i), 0);
                                    }
                                    std::sync::atomic::compiler_fence(
                                        std::sync::atomic::Ordering::SeqCst,
                                    );
                                    let _ = GlobalUnlock(hmem);
                                }
                                let _ = GlobalFree(hmem);
                            }
                        } else {
                            let _ = GlobalFree(hmem);
                        }
                    }
                }
                let _ = CloseClipboard();
                success
            }
        };

        // Zeroize staging buffer.
        for u in &mut wide {
            unsafe {
                std::ptr::write_volatile(u, 0);
            }
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
        ok
    }
}

pub const MAIN_WINDOW_CLASS_NAME: &str = "AnvilBrowserMainWindow";

#[cfg(windows)]
pub(crate) use win_window::load_app_icon;

#[cfg(windows)]
pub fn run_browser_window_with_args(
    args: crate::single_instance::LaunchArgs,
) -> Result<(), String> {
    win_window::run_browser_window_with_args(args)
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
mod tests {
    use super::*;

    const VK_TAB: u16 = 0x09;
    const VK_ESCAPE: u16 = 0x1B;
    const VK_LEFT: u16 = 0x25;
    const VK_RIGHT: u16 = 0x27;
    const VK_0: u16 = 0x30;
    const VK_1: u16 = 0x31;
    const VK_9: u16 = 0x39;
    const VK_A: u16 = 0x41;
    const VK_B: u16 = 0x42;
    const VK_C: u16 = 0x43;
    const VK_D: u16 = 0x44;
    const VK_F: u16 = 0x46;
    const VK_L: u16 = 0x4C;
    const VK_N: u16 = 0x4E;
    const VK_R: u16 = 0x52;
    const VK_S: u16 = 0x53;
    const VK_T: u16 = 0x54;
    const VK_V: u16 = 0x56;
    const VK_W: u16 = 0x57;
    const VK_X: u16 = 0x58;
    const VK_Z: u16 = 0x5A;
    const VK_NUMPAD0: u16 = 0x60;
    const VK_ADD: u16 = 0x6B;
    const VK_SUBTRACT: u16 = 0x6D;
    const VK_F5: u16 = 0x74;
    const VK_F11: u16 = 0x7A;
    const VK_F12: u16 = 0x7B;
    const VK_OEM_PLUS: u16 = 0xBB;
    const VK_OEM_MINUS: u16 = 0xBD;

    #[test]
    fn shortcut_to_action_maps_all_spec_and_navigation_shortcuts() {
        assert_eq!(
            shortcut_to_action(VK_T, true, false, false),
            Some(BrowserAction::NewTab)
        );
        assert_eq!(
            shortcut_to_action(VK_W, true, false, false),
            Some(BrowserAction::CloseTab)
        );
        assert_eq!(
            shortcut_to_action(VK_T, true, true, false),
            Some(BrowserAction::ReopenClosedTab)
        );
        assert_eq!(
            shortcut_to_action(VK_TAB, true, false, false),
            Some(BrowserAction::NextTab)
        );
        assert_eq!(
            shortcut_to_action(VK_TAB, true, true, false),
            Some(BrowserAction::PrevTab)
        );
        for digit in 0..9u16 {
            assert_eq!(
                shortcut_to_action(VK_1 + digit, true, false, false),
                Some(BrowserAction::JumpToTab(digit as usize))
            );
        }
        assert_eq!(
            shortcut_to_action(VK_9, true, false, false),
            Some(BrowserAction::JumpToTab(8))
        );
        assert_eq!(
            shortcut_to_action(VK_L, true, false, false),
            Some(BrowserAction::FocusUrlBar)
        );
        assert_eq!(
            shortcut_to_action(VK_B, true, false, false),
            Some(BrowserAction::ToggleSidebar)
        );
        assert_eq!(
            shortcut_to_action(VK_S, true, true, false),
            Some(BrowserAction::ToggleSplitView)
        );
        assert_eq!(
            shortcut_to_action(VK_F, true, false, false),
            Some(BrowserAction::OpenFindBar)
        );
        assert_eq!(
            shortcut_to_action(VK_R, true, false, false),
            Some(BrowserAction::Reload)
        );
        assert_eq!(
            shortcut_to_action(VK_F5, false, false, false),
            Some(BrowserAction::Reload)
        );
        assert_eq!(
            shortcut_to_action(VK_OEM_PLUS, true, false, false),
            Some(BrowserAction::ZoomIn)
        );
        assert_eq!(
            shortcut_to_action(VK_OEM_PLUS, true, true, false),
            Some(BrowserAction::ZoomIn)
        );
        assert_eq!(
            shortcut_to_action(VK_ADD, true, false, false),
            Some(BrowserAction::ZoomIn)
        );
        assert_eq!(
            shortcut_to_action(VK_OEM_MINUS, true, false, false),
            Some(BrowserAction::ZoomOut)
        );
        assert_eq!(
            shortcut_to_action(VK_SUBTRACT, true, false, false),
            Some(BrowserAction::ZoomOut)
        );
        assert_eq!(
            shortcut_to_action(VK_0, true, false, false),
            Some(BrowserAction::ZoomReset)
        );
        assert_eq!(
            shortcut_to_action(VK_NUMPAD0, true, false, false),
            Some(BrowserAction::ZoomReset)
        );
        assert_eq!(
            shortcut_to_action(VK_D, true, false, false),
            Some(BrowserAction::ToggleBookmark)
        );
        assert_eq!(
            shortcut_to_action(VK_N, true, true, false),
            Some(BrowserAction::OpenPrivateWindow)
        );
        assert_eq!(
            shortcut_to_action(VK_F11, false, false, false),
            Some(BrowserAction::ToggleFullscreen)
        );
        assert_eq!(
            shortcut_to_action(VK_F12, false, false, false),
            Some(BrowserAction::OpenDevTools)
        );
        assert_eq!(
            shortcut_to_action(VK_LEFT, false, false, true),
            Some(BrowserAction::GoBack)
        );
        assert_eq!(
            shortcut_to_action(VK_RIGHT, false, false, true),
            Some(BrowserAction::GoForward)
        );
        assert_eq!(
            shortcut_to_action(VK_ESCAPE, false, false, false),
            Some(BrowserAction::Escape)
        );
    }

    #[test]
    fn shortcut_to_action_ignores_unmodified_edit_and_mismatched_modifiers() {
        for vk in [
            VK_T, VK_W, VK_L, VK_B, VK_S, VK_F, VK_R, VK_D, VK_N, VK_1, VK_0, VK_LEFT, VK_RIGHT,
            VK_TAB,
        ] {
            assert_eq!(shortcut_to_action(vk, false, false, false), None);
        }
        for vk in [VK_A, VK_C, VK_V, VK_X, VK_Z] {
            assert_eq!(shortcut_to_action(vk, true, false, false), None);
        }
        assert_eq!(shortcut_to_action(VK_S, true, false, false), None);
        assert_eq!(shortcut_to_action(VK_N, true, false, false), None);
        assert_eq!(shortcut_to_action(VK_W, true, true, false), None);
        assert_eq!(shortcut_to_action(VK_T, true, false, true), None);
        assert_eq!(shortcut_to_action(VK_TAB, false, false, true), None);
        assert_eq!(shortcut_to_action(VK_F11, true, false, false), None);
        assert_eq!(shortcut_to_action(VK_F12, true, false, false), None);
        assert_eq!(shortcut_to_action(VK_F5, false, false, true), None);
        assert_eq!(shortcut_to_action(VK_LEFT, true, false, false), None);
        assert_eq!(shortcut_to_action(VK_RIGHT, false, true, true), None);
        assert_eq!(shortcut_to_action(VK_ESCAPE, true, false, false), None);
        assert_eq!(shortcut_to_action(VK_ESCAPE, false, true, false), None);
    }

    #[test]
    fn compute_url_edit_rect_clears_lock_icon_and_private_badge() {
        let url_box = Rect::new(200, 5, 400, 26);

        let normal = compute_url_edit_rect(url_box, 1.0, false);
        assert_eq!(normal.x, 229);
        assert_eq!(normal.right(), 591);
        assert!(normal.y > url_box.y && normal.bottom() < url_box.bottom());
        assert_eq!(normal.h, 20);

        let private = compute_url_edit_rect(url_box, 1.0, true);
        assert_eq!(private.x, normal.x);
        assert_eq!(private.right(), 543);
        assert_eq!(private.w, normal.w - 48);

        let hidpi_box = Rect::new(300, 8, 600, 39);
        let hidpi_priv = compute_url_edit_rect(hidpi_box, 1.5, true);
        assert_eq!(hidpi_priv.x, 300 + 14 + 20 + 11);
        assert_eq!(hidpi_priv.right(), 900 - 14 - 63 - 9);
        assert!(hidpi_priv.y > hidpi_box.y && hidpi_priv.bottom() < hidpi_box.bottom());

        let narrow = Rect::new(100, 5, 160, 26);
        assert_eq!(
            compute_url_edit_rect(narrow, 1.0, true),
            compute_url_edit_rect(narrow, 1.0, false)
        );

        assert_eq!(compute_url_edit_rect(Rect::ZERO, 1.0, false), Rect::ZERO);
        assert_eq!(
            compute_url_edit_rect(Rect::new(0, 0, 30, 26), 1.0, false),
            Rect::ZERO
        );
        assert_eq!(
            compute_url_edit_rect(Rect::new(0, 0, 200, 1), 1.0, false),
            Rect::ZERO
        );
        assert_eq!(compute_url_edit_rect(url_box, f32::NAN, false), normal);
    }

    #[test]
    fn escape_consumption_and_webview_accelerator_rules() {
        // WebView2 intercepts browser shortcuts, never Escape.
        assert!(should_intercept_webview_accelerator(BrowserAction::NewTab));
        assert!(should_intercept_webview_accelerator(
            BrowserAction::ToggleFullscreen
        ));
        assert!(should_intercept_webview_accelerator(
            BrowserAction::FocusUrlBar
        ));
        assert!(should_intercept_webview_accelerator(
            BrowserAction::GoBack
        ));
        assert!(!should_intercept_webview_accelerator(BrowserAction::Escape));

        // Main loop consumes Escape only when URL edit, user F11 fullscreen, or a popup is active.
        assert!(!should_consume_escape(false, false, false));
        assert!(should_consume_escape(true, false, false));
        assert!(should_consume_escape(false, true, false));
        assert!(should_consume_escape(false, false, true));
    }

    #[test]
    fn apply_pending_nav_direction_syncs_back_forward_without_duplicates() {
        let mut hist = NavHistory::new("https://a.example/");
        hist.push_url("https://b.example/");
        hist.push_url("https://c.example/");
        assert_eq!(hist.index, 2);

        // Native Back matching previous entry (including trailing-slash equivalence) steps index.
        apply_pending_nav_direction(&mut hist, "https://b.example", Some(-1));
        assert_eq!(hist.index, 1);
        assert_eq!(hist.entries.len(), 3);
        assert!(hist.can_go_forward());

        // Native Forward matching next entry steps forward cleanly.
        apply_pending_nav_direction(&mut hist, "https://c.example/", Some(1));
        assert_eq!(hist.index, 2);
        assert_eq!(hist.entries.len(), 3);

        // Back followed by a server redirect mismatch pushes instead of corrupting history.
        apply_pending_nav_direction(&mut hist, "https://login.example/", Some(-1));
        assert_eq!(hist.index, 3);
        assert_eq!(hist.current(), "https://login.example/");

        // Normal navigation (no pending direction) pushes directly.
        apply_pending_nav_direction(&mut hist, "https://d.example/", None);
        assert_eq!(hist.index, 4);
        assert_eq!(hist.entries.len(), 5);
    }

    #[test]
    fn toggle_adblock_paused_domain_handles_www_and_subdomains() {
        let mut paused = BTreeSet::new();
        // Pausing on www.example.com inserts canonical example.com.
        toggle_adblock_paused_domain(&mut paused, "https://www.example.com/news", "www.example.com");
        assert!(paused.contains("example.com"));
        assert!(!paused.contains("www.example.com"));

        // Toggling again from www.example.com unpauses cleanly.
        toggle_adblock_paused_domain(&mut paused, "https://www.example.com/news", "www.example.com");
        assert!(paused.is_empty());

        // Pausing root example.com then toggling on sub.example.com removes matching entry.
        paused.insert("example.com".to_string());
        paused.insert("other.org".to_string());
        toggle_adblock_paused_domain(&mut paused, "https://sub.example.com/", "sub.example.com");
        assert!(!paused.contains("example.com"));
        assert!(paused.contains("other.org"));

        // Single-label remainder after www. is preserved as www.com.
        paused.clear();
        toggle_adblock_paused_domain(&mut paused, "https://www.com/", "www.com");
        assert!(paused.contains("www.com"));
    }

    #[test]
    fn split_pane_for_tab_matches_left_right_or_none() {
        let split = Some(SplitState {
            left: 10,
            right: 20,
            ratio: 0.5,
            focused: SplitPane::Left,
        });
        assert_eq!(split_pane_for_tab(split, 10), Some(SplitPane::Left));
        assert_eq!(split_pane_for_tab(split, 20), Some(SplitPane::Right));
        assert_eq!(split_pane_for_tab(split, 30), None);
        assert_eq!(split_pane_for_tab(None, 10), None);
    }

    #[test]
    fn home_history_and_favicon_domain_helpers_work() {
        let mut hist = NavHistory::new(crate::config::HOME_PAGE_URL);
        hist.push_url("https://example.com/");
        assert!(target_history_is_home(&hist, -1));
        assert!(!target_history_is_home(&hist, 1));
        assert!(!step_history_if_about_blank_home(
            &mut hist,
            "https://example.com/",
            Some(-1)
        ));
        assert!(!step_history_if_about_blank_home(
            &mut hist,
            "about:blank",
            None
        ));
        assert!(step_history_if_about_blank_home(
            &mut hist,
            "ABOUT:BLANK",
            Some(-1)
        ));
        assert_eq!(hist.current(), crate::config::HOME_PAGE_URL);
        assert!(hist.can_go_forward());

        // Forward back to site, then back again to home via non-home check.
        hist.go_forward();
        hist.push_url(crate::config::HOME_PAGE_URL);
        hist.go_back();
        assert!(target_history_is_home(&hist, 1));
        assert!(step_history_if_about_blank_home(
            &mut hist,
            "about:blank",
            Some(1)
        ));
        assert_eq!(hist.current(), crate::config::HOME_PAGE_URL);

        // Favicon cross-domain poisoning guard (strict extract_domain equality).
        assert!(favicon_source_matches_tab(
            "https://GITHUB.COM/login",
            "https://github.com/settings"
        ));
        assert!(!favicon_source_matches_tab(
            "https://www.github.com/login",
            "https://github.com/settings"
        ));
        assert!(!favicon_source_matches_tab(
            "https://a.example/",
            "https://b.example/"
        ));
        assert!(!favicon_source_matches_tab(
            "about:blank",
            "https://example.com/"
        ));
        assert!(!favicon_source_matches_tab(
            "https://example.com/",
            crate::config::HOME_PAGE_URL
        ));
    }
}
