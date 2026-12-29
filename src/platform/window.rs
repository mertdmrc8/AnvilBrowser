use crate::session::NavHistory;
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

#[cfg(windows)]
mod win_window {
    use std::cell::{Cell, RefCell};
    use std::collections::{BTreeSet, HashMap};
    use std::mem::size_of;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, Receiver};
    use std::sync::{Arc, RwLock};
    use std::time::{SystemTime, UNIX_EPOCH};

    use windows::Win32::Foundation::{
        COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, S_FALSE, S_OK, WPARAM,
    };
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMSBT_AUTO, DWMSBT_MAINWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        DWMWCP_ROUND,
    };
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint, GetMonitorInfoW,
        InvalidateRect, MonitorFromWindow, ScreenToClient, SetBkColor, SetTextColor, StretchDIBits,
        UpdateWindow, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
        DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, FF_SWISS, FW_NORMAL, HDC, HGDIOBJ,
        MONITORINFO, MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Controls::WM_MOUSELEAVE;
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
        IsChild, IsWindow, IsZoomed, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage,
        RegisterClassExW, SendMessageW, SetCursor, SetTimer, SetWindowLongPtrW, SetWindowPlacement,
        SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage, CS_DBLCLKS, GWL_STYLE,
        GWLP_USERDATA, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT,
        HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_SIZEWE,
        MINMAXINFO, MSG, NCCALCSIZE_PARAMS, SHOW_WINDOW_CMD, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE,
        SW_RESTORE, SW_SHOW, WINDOWPLACEMENT, WINDOW_EX_STYLE, WM_APP, WM_CAPTURECHANGED, WM_CHAR,
        WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND,
        WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE,
        WM_MOUSEWHEEL, WM_MOVE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_PAINT,
        WM_RBUTTONUP, WM_SETCURSOR, WM_SETFONT, WM_SIZE, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSEXW,
        WS_CHILD, WS_CLIPCHILDREN, WS_MAXIMIZE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
        WS_SYSMENU, WS_THICKFRAME,
    };
    use windows_core::{w, HSTRING, PCWSTR};

    use crate::adblock_engine::AdblockService;
    use crate::config::{AppPaths, Settings};
    use crate::lifecycle::SleepCoordinator;
    use crate::memory::measure_browser_tree_ram_mb;
    use crate::platform::webview::{WebViewEvent, WebViewManager};
    use crate::session::{
        BrowserSession, TabId, TabLifecycleState, DEFAULT_NEW_TAB_URL,
    };
    use crate::storage::BrowserDb;
    use crate::theme::{all_themes, theme_by_id, Color, ThemeId, ThemeTokens};
    use crate::ui::layout::{
        compute_layout, hit_test, scale_px, split_ratio_from_x, ChromeLayout, HitTarget, Rect,
        TAB_ROW_HEIGHT_LOGICAL,
    };
    use crate::ui::renderer::{ChromeRenderState, ChromeRenderer};
    use crate::url_input::{extract_domain, resolve_omnibox};

    use super::{
        apply_pending_nav_direction, compute_url_edit_rect, should_consume_escape,
        should_intercept_webview_accelerator, shortcut_to_action, BrowserAction,
    };

    const MAIN_CLASS_NAME: PCWSTR = w!("AnvilBrowserMainWindow");
    const URL_EDIT_SUBCLASS_ID: usize = 1;
    const URL_EDIT_CTRL_ID: usize = 1001;
    const TIMER_ID_MAINTENANCE: usize = 1;
    const MAINTENANCE_INTERVAL_MS: u32 = 2000;

    const WM_APP_WEBVIEW_WAKE: u32 = WM_APP + 1;
    const WM_APP_URL_SUBMIT: u32 = WM_APP + 2;
    const WM_APP_URL_CANCEL: u32 = WM_APP + 3;

    const EM_SETSEL: u32 = 0x00B1;
    const EN_CHANGE: u32 = 0x0300;
    const EN_KILLFOCUS: u32 = 0x0200;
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
        start_y: i32,
        active: bool,
    }

    struct DownloadTrack {
        tab_id: TabId,
        db_row_id: Option<i64>,
        in_progress: bool,
    }

    /// Pending Win32 focus/visibility calls executed after releasing `RefMut<BrowserApp>`
    /// so synchronous `WM_SIZE` / `WM_SETFOCUS` / `WM_KILLFOCUS` never trigger borrow conflicts.
    enum DeferredWinOp {
        ShowAndFocusUrlEdit(Rect, String),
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
        paused_domains_shared: Arc<RwLock<BTreeSet<String>>>,
        adblock_enabled_shared: Arc<AtomicBool>,
        webview: WebViewManager,
        event_rx: Receiver<WebViewEvent>,
        renderer: ChromeRenderer,
        layout: ChromeLayout,
        client_w: i32,
        client_h: i32,
        dpi_scale: f32,
        tab_scroll_offset: i32,
        hovered_target: HitTarget,
        hovered_preview_tab: Option<TabId>,
        tracking_mouse_leave: bool,
        url_edit_active: bool,
        url_display: String,
        dragging_split: bool,
        tab_drag: Option<TabDragState>,
        user_fullscreen: bool,
        html_fullscreen: bool,
        saved_placement: Option<WINDOWPLACEMENT>,
        saved_style: Option<isize>,
        ram_mb: u64,
        pending_nav_dir: HashMap<TabId, i8>,
        download_rows: HashMap<u64, DownloadTrack>,
        deferred_ops: Vec<DeferredWinOp>,
    }

    struct WindowContext {
        main_hwnd: HWND,
        url_edit: HWND,
        edit_style: Rc<EditStyle>,
        fullscreen_flag: Cell<bool>,
        suppress_en_change: Cell<bool>,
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
                let loaded_session = BrowserSession::load_cold_start(&paths.session_file(), now_ms)
                    .unwrap_or_else(|_| BrowserSession::new_default(now_ms));
                let opened_db = BrowserDb::open(&paths.db_file()).ok();
                (loaded_session, opened_db)
            };

            let adblock = Arc::new(RwLock::new(AdblockService::from_bundled_or_cache(
                &paths.filters_dir(),
            )));
            let paused_domains_shared =
                Arc::new(RwLock::new(settings.adblock_paused_domains.clone()));
            let adblock_enabled_shared = Arc::new(AtomicBool::new(settings.adblock_enabled));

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
                adblock,
                Arc::clone(&paused_domains_shared),
                Arc::clone(&adblock_enabled_shared),
                event_tx,
                wake_ui,
            );

            let tab_ids: Vec<TabId> = session.active_workspace().tabs.iter().map(|t| t.id).collect();
            let ws_ids: Vec<_> = session.workspaces().iter().map(|w| w.id).collect();
            let layout = compute_layout(
                client_w,
                client_h,
                dpi_scale,
                settings.sidebar_expanded,
                false,
                session.active_workspace().split.map(|s| s.ratio),
                &tab_ids,
                0,
                &ws_ids,
            );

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
                paused_domains_shared,
                adblock_enabled_shared,
                webview,
                event_rx,
                renderer: ChromeRenderer::new(),
                layout,
                client_w,
                client_h,
                dpi_scale,
                tab_scroll_offset: 0,
                hovered_target: HitTarget::None,
                hovered_preview_tab: None,
                tracking_mouse_leave: false,
                url_edit_active: false,
                url_display: String::new(),
                dragging_split: false,
                tab_drag: None,
                user_fullscreen: false,
                html_fullscreen: false,
                saved_placement: None,
                saved_style: None,
                ram_mb,
                pending_nav_dir: HashMap::new(),
                download_rows: HashMap::new(),
                deferred_ops: Vec::new(),
            };
            app.sync_url_display();
            app
        }

        fn is_fullscreen(&self) -> bool {
            self.user_fullscreen || self.html_fullscreen
        }

        fn theme(&self) -> &'static ThemeTokens {
            theme_by_id(self.settings.theme)
        }

        fn should_consume_escape(&self) -> bool {
            should_consume_escape(self.url_edit_active, self.user_fullscreen, false)
        }

        fn preview_path_for(&self, tab_id: TabId) -> Option<PathBuf> {
            if self.is_private {
                None
            } else {
                Some(self.paths.previews_dir().join(format!("tab-{tab_id}.jpg")))
            }
        }

        fn init_webview_and_initial_tabs(&mut self) {
            let _ = self.webview.init_environment();
            self.ensure_visible_tabs_mounted();
        }

        fn sync_layout_and_views(&mut self) {
            let ws = self.session.active_workspace();
            let tab_ids: Vec<TabId> = ws.tabs.iter().map(|t| t.id).collect();
            let ws_ids: Vec<_> = self.session.workspaces().iter().map(|w| w.id).collect();
            let split_ratio = ws.split.map(|s| s.ratio);
            let fullscreen = self.is_fullscreen();

            let probe = compute_layout(
                self.client_w,
                self.client_h,
                self.dpi_scale,
                self.settings.sidebar_expanded,
                fullscreen,
                split_ratio,
                &tab_ids,
                self.tab_scroll_offset,
                &ws_ids,
            );
            let clamped_scroll = self.tab_scroll_offset.clamp(0, probe.max_tab_scroll);
            let scroll_changed = clamped_scroll != self.tab_scroll_offset;
            self.tab_scroll_offset = clamped_scroll;
            self.layout = if scroll_changed {
                compute_layout(
                    self.client_w,
                    self.client_h,
                    self.dpi_scale,
                    self.settings.sidebar_expanded,
                    fullscreen,
                    split_ratio,
                    &tab_ids,
                    clamped_scroll,
                    &ws_ids,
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
                            None,
                            edit_rect.x,
                            edit_rect.y,
                            edit_rect.w,
                            edit_rect.h,
                            SWP_NOZORDER | SWP_NOACTIVATE,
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
                    self.webview
                        .create_or_wake_tab(parent, tab_id, url, bounds, scroll_y, zoom);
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
                self.url_display = if tab.url == DEFAULT_NEW_TAB_URL {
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
            let state = ChromeRenderState {
                theme: self.theme(),
                layout: &self.layout,
                dpi_scale: self.dpi_scale,
                tabs: &ws.tabs,
                workspaces: self.session.workspaces(),
                active_workspace_id: self.session.active_workspace_id(),
                active_tab_id: focused_id,
                split_focused_pane: ws.split.map(|s| s.focused),
                url_display: &self.url_display,
                url_edit_active: self.url_edit_active,
                is_https,
                shield_count,
                adblock_paused_on_site,
                adblock_enabled: self.settings.adblock_enabled,
                ram_mb: self.ram_mb,
                hovered_target: self.hovered_target,
                sidebar_expanded: self.settings.sidebar_expanded,
                is_private: self.is_private,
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
            let corners: i32 = if self.is_fullscreen() {
                DWMWCP_DONOTROUND.0
            } else {
                DWMWCP_ROUND.0
            };
            let backdrop: i32 = if theme.uses_mica {
                DWMSBT_MAINWINDOW.0
            } else {
                DWMSBT_AUTO.0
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
            }
        }

        fn focus_url_bar(&mut self) {
            if self.is_fullscreen() {
                return;
            }
            let edit_rect =
                compute_url_edit_rect(self.layout.url_box, self.dpi_scale, self.is_private);
            if edit_rect.is_empty() {
                return;
            }
            let focused_id = self.session.focused_tab_id();
            let initial_text = self
                .session
                .tab(focused_id)
                .map(|t| {
                    if t.url == DEFAULT_NEW_TAB_URL {
                        String::new()
                    } else {
                        t.url.clone()
                    }
                })
                .unwrap_or_default();
            self.url_edit_active = true;
            self.deferred_ops
                .push(DeferredWinOp::ShowAndFocusUrlEdit(edit_rect, initial_text));
            self.invalidate();
        }

        fn cancel_url_edit(&mut self, focus_webview: bool) {
            if !self.url_edit_active {
                return;
            }
            self.url_edit_active = false;
            self.sync_url_display();
            let focus_target = focus_webview.then(|| self.session.focused_tab_id());
            self.deferred_ops.push(DeferredWinOp::HideUrlEdit {
                focus_webview: focus_target,
            });
            self.invalidate();
        }

        fn submit_url_edit(&mut self) {
            if !self.url_edit_active {
                return;
            }
            let raw = read_window_text(self.url_edit);
            self.url_edit_active = false;
            self.dismiss_popups();

            let target_url = resolve_omnibox(&raw, self.settings.search_engine);
            let tab_id = self.session.focused_tab_id();
            self.pending_nav_dir.remove(&tab_id);
            let title = self
                .session
                .tab(tab_id)
                .map(|t| t.title.clone())
                .unwrap_or_default();
            self.session.record_navigation(tab_id, &target_url, title);
            if !self.wake_tab_if_sleeping(tab_id) {
                self.webview.navigate(tab_id, &target_url);
            }
            self.sync_url_display();
            self.deferred_ops.push(DeferredWinOp::HideUrlEdit {
                focus_webview: Some(tab_id),
            });
            self.invalidate();
        }

        fn open_new_tab(&mut self, url: String) {
            let now_ms = now_epoch_ms();
            let old_visible = self.session.visible_tab_ids();
            self.capture_visible_previews(&old_visible);
            let new_id = self.session.open_tab(url, now_ms);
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
            let _ = new_id;
        }

        fn close_tab_by_id(&mut self, tab_id: TabId) {
            let now_ms = now_epoch_ms();
            let Some(outcome) = self.session.close_tab(tab_id, now_ms) else {
                return;
            };
            self.sleep.cancel_grace(tab_id);
            self.webview.close_tab(tab_id);
            self.pending_nav_dir.remove(&tab_id);
            self.download_rows.retain(|_, track| track.tab_id != tab_id);
            if let Some(path) = outcome.preview_to_delete {
                let _ = std::fs::remove_file(path);
            }
            self.sync_layout_and_views();
            self.ensure_visible_tabs_mounted();
            self.sync_url_display();
            self.invalidate();
        }

        fn reopen_closed_tab(&mut self) {
            let now_ms = now_epoch_ms();
            let old_visible = self.session.visible_tab_ids();
            self.capture_visible_previews(&old_visible);
            let Some(_) = self.session.reopen_closed_tab(now_ms) else {
                return;
            };
            self.sleep
                .cancel_grace_for_workspace(self.session.active_workspace());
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
            self.ensure_visible_tabs_mounted();
            self.sync_url_display();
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
            self.dismiss_popups();
            self.sync_layout_and_views();
            self.ensure_visible_tabs_mounted();
            self.sync_url_display();
            self.invalidate();
        }

        fn toggle_sidebar(&mut self) {
            self.settings.sidebar_expanded = !self.settings.sidebar_expanded;
            self.save_settings_if_normal();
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

        fn go_back(&mut self) {
            let tab_id = self.session.focused_tab_id();
            if self.webview.go_back(tab_id) {
                self.pending_nav_dir.insert(tab_id, -1);
                return;
            }
            let fallback = self.session.tab_mut(tab_id).and_then(|t| {
                let prev = t.history.go_back()?.to_string();
                t.url = prev.clone();
                Some(prev)
            });
            if let Some(url) = fallback {
                self.pending_nav_dir.remove(&tab_id);
                if !self.wake_tab_if_sleeping(tab_id) {
                    self.webview.navigate(tab_id, &url);
                }
                self.sync_url_display();
                self.invalidate();
            }
        }

        fn go_forward(&mut self) {
            let tab_id = self.session.focused_tab_id();
            if self.webview.go_forward(tab_id) {
                self.pending_nav_dir.insert(tab_id, 1);
                return;
            }
            let fallback = self.session.tab_mut(tab_id).and_then(|t| {
                let next = t.history.go_forward()?.to_string();
                t.url = next.clone();
                Some(next)
            });
            if let Some(url) = fallback {
                self.pending_nav_dir.remove(&tab_id);
                if !self.wake_tab_if_sleeping(tab_id) {
                    self.webview.navigate(tab_id, &url);
                }
                self.sync_url_display();
                self.invalidate();
            }
        }

        fn reload_focused_tab(&mut self) {
            let tab_id = self.session.focused_tab_id();
            if !self.wake_tab_if_sleeping(tab_id) {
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
            if tab.url == DEFAULT_NEW_TAB_URL {
                return;
            }
            if let Some(ref db) = self.db {
                if db.is_bookmarked(&tab.url).unwrap_or(false) {
                    let _ = db.remove_bookmark(&tab.url);
                } else {
                    let _ = db.add_bookmark(&tab.url, &tab.title, now_epoch_ms() as i64);
                }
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
                    self.open_new_tab(DEFAULT_NEW_TAB_URL.to_string());
                    self.focus_url_bar();
                }
                BrowserAction::CloseTab => {
                    let focused = self.session.focused_tab_id();
                    self.close_tab_by_id(focused);
                }
                BrowserAction::ReopenClosedTab => self.reopen_closed_tab(),
                BrowserAction::NextTab => self.cycle_tab(1),
                BrowserAction::PrevTab => self.cycle_tab(-1),
                BrowserAction::JumpToTab(idx) => self.jump_to_tab(idx),
                BrowserAction::FocusUrlBar => self.focus_url_bar(),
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
                    } else if self.user_fullscreen {
                        let html = self.html_fullscreen;
                        self.set_fullscreen_state(false, html);
                    } else {
                        self.dismiss_popups();
                    }
                }
            }
        }

        fn cycle_theme(&mut self) {
            let themes = all_themes();
            let cur_idx = themes
                .iter()
                .position(|t| t.id == self.settings.theme)
                .unwrap_or(0);
            let next_id = themes[(cur_idx + 1) % themes.len()].id;
            self.set_theme(next_id);
        }

        // ------------------------------------------------------------------
        // Task 10 (`PopupHost`) hook points — clean baseline implementations
        // ------------------------------------------------------------------

        pub(crate) fn set_theme(&mut self, theme_id: ThemeId) {
            self.settings.theme = theme_id;
            self.edit_style
                .apply(self.url_edit, theme_by_id(theme_id), self.dpi_scale);
            self.apply_dwm_attributes();
            self.save_settings_if_normal();
            self.invalidate();
        }

        #[allow(dead_code)]
        pub(crate) fn on_tab_hover_changed(&mut self, _tab_id: Option<TabId>, _tab_rect: Option<Rect>) {
            // Task 10 attaches hover preview popup window here.
        }

        pub(crate) fn on_shield_clicked(&mut self, _anchor: Rect) {
            let tab_id = self.session.focused_tab_id();
            let Some(domain) = self.session.tab(tab_id).and_then(|t| extract_domain(&t.url)) else {
                return;
            };
            if self.settings.adblock_paused_domains.contains(&domain) {
                self.settings.adblock_paused_domains.remove(&domain);
            } else {
                self.settings.adblock_paused_domains.insert(domain);
            }
            if let Ok(mut guard) = self.paused_domains_shared.write() {
                *guard = self.settings.adblock_paused_domains.clone();
            }
            self.adblock_enabled_shared
                .store(self.settings.adblock_enabled, Ordering::Release);
            self.save_settings_if_normal();
            self.webview.reload(tab_id);
            self.invalidate();
        }

        pub(crate) fn on_ram_pill_clicked(&mut self, _anchor: Rect) {
            let due = self
                .sleep
                .sleep_all_inactive_now(&self.session, &self.settings);
            for tab_id in due {
                let preview = self.preview_path_for(tab_id);
                self.webview.prepare_and_sleep_tab(tab_id, preview);
            }
            self.refresh_ram_mb();
            self.invalidate();
        }

        pub(crate) fn on_menu_clicked(&mut self, _anchor: Rect) {
            self.cycle_theme();
        }

        pub(crate) fn on_settings_clicked(&mut self, _anchor: Rect) {
            self.cycle_theme();
        }

        #[allow(dead_code)]
        pub(crate) fn on_tab_context_menu(&mut self, _tab_id: TabId, _screen_x: i32, _screen_y: i32) {
            // Task 10 attaches tab context menu popup here.
        }

        #[allow(dead_code)]
        pub(crate) fn on_find_bar_requested(&mut self) {
            // Task 10 attaches transient FindBar popup here.
        }

        #[allow(dead_code)]
        pub(crate) fn on_url_text_changed(&mut self, _text: &str) {
            // Task 10 attaches URL autocomplete dropdown here.
        }

        #[allow(dead_code)]
        pub(crate) fn dismiss_popups(&mut self) {
            // Task 10 hides all transient popups here.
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
                        if let Some(tab) = self.session.tab_mut(tab_id) {
                            let trimmed = url.trim();
                            if !trimmed.is_empty() {
                                tab.url = trimmed.to_string();
                                apply_pending_nav_direction(&mut tab.history, trimmed, pending_dir);
                            }
                        }
                        if tab_id == self.session.focused_tab_id() {
                            self.sync_url_display();
                        }
                        needs_paint = true;
                    }
                    WebViewEvent::NavigationCompleted(tab_id) => {
                        self.pending_nav_dir.remove(&tab_id);
                        if !self.is_private {
                            if let (Some(ref db), Some(tab)) =
                                (&self.db, self.session.tab(tab_id))
                            {
                                if tab.url != DEFAULT_NEW_TAB_URL {
                                    let _ = db.add_history(&tab.url, &tab.title, now_ms as i64);
                                }
                            }
                        }
                        if tab_id == self.session.focused_tab_id() {
                            self.sync_url_display();
                        }
                        needs_paint = true;
                    }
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
                            if let Some(tab) = self.session.tab_mut(tab_id) {
                                tab.lifecycle = TabLifecycleState::Sleeping;
                                tab.scroll_y = scroll_y;
                                if let Some(path) = preview_path {
                                    tab.preview_path = Some(path.to_string_lossy().to_string());
                                }
                            }
                        }
                        needs_paint = true;
                    }
                }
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
                if !drag.active && (y - drag.start_y).abs() > threshold {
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
                            .find(|(_, r, _)| !r.is_empty() && y >= r.y && y < r.bottom())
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
        }

        fn on_mouse_leave(&mut self) {
            self.tracking_mouse_leave = false;
            let mut dirty = false;
            if self.hovered_target != HitTarget::None {
                self.hovered_target = HitTarget::None;
                dirty = true;
            }
            if self.hovered_preview_tab.take().is_some() {
                self.on_tab_hover_changed(None, None);
            }
            if dirty {
                self.invalidate();
            }
        }

        fn on_left_button_down(&mut self, x: i32, y: i32) {
            let target = hit_test(&self.layout, x, y);
            if self.url_edit_active && target != HitTarget::UrlBox {
                self.cancel_url_edit(matches!(target, HitTarget::DragArea | HitTarget::None));
            }
            match target {
                HitTarget::SidebarToggle => self.toggle_sidebar(),
                HitTarget::Back => self.go_back(),
                HitTarget::Forward => self.go_forward(),
                HitTarget::Reload => self.reload_focused_tab(),
                HitTarget::UrlBox => self.focus_url_bar(),
                HitTarget::Shield => self.on_shield_clicked(self.layout.shield_btn),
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
                        start_y: y,
                        active: false,
                    });
                    unsafe {
                        SetCapture(self.hwnd);
                    }
                }
                HitTarget::TabClose(tab_id) => self.close_tab_by_id(tab_id),
                HitTarget::NewTab => {
                    self.open_new_tab(DEFAULT_NEW_TAB_URL.to_string());
                    self.focus_url_bar();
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
            if !self.layout.left_rail.contains(pt.x, pt.y) || self.layout.max_tab_scroll <= 0 {
                return;
            }
            let step = scale_px(TAB_ROW_HEIGHT_LOGICAL, self.dpi_scale).max(1);
            let scroll_delta = -((delta as i64 * step as i64) / 120) as i32;
            let next = (self.tab_scroll_offset.saturating_add(scroll_delta))
                .clamp(0, self.layout.max_tab_scroll);
            if next != self.tab_scroll_offset {
                self.tab_scroll_offset = next;
                self.sync_layout_and_views();
                self.invalidate();
            }
        }

        fn take_deferred_ops(&mut self) -> Vec<DeferredWinOp> {
            std::mem::take(&mut self.deferred_ops)
        }

        fn shutdown_resources(&mut self) {
            self.window_alive.store(false, Ordering::Release);
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_ID_MAINTENANCE);
            }
            self.webview.close_all();
        }
    }

    pub fn run_browser_window(is_private: bool) -> Result<(), String> {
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
        let mut app = BrowserApp::new(
            hwnd,
            url_edit,
            window_alive,
            Rc::clone(&edit_style),
            paths,
            is_private,
            dpi_scale,
            client_w,
            client_h,
        );
        app.apply_dwm_attributes();
        app.init_webview_and_initial_tabs();

        let ctx = Box::new(WindowContext {
            main_hwnd: hwnd,
            url_edit,
            edit_style,
            fullscreen_flag: Cell::new(false),
            suppress_en_change: Cell::new(false),
            dpi_scale: Cell::new(dpi_scale),
            app: RefCell::new(app),
        });
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(ctx) as isize);
            SetTimer(Some(hwnd), TIMER_ID_MAINTENANCE, MAINTENANCE_INTERVAL_MS, None);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = UpdateWindow(hwnd);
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
        if target != main_hwnd && !unsafe { IsChild(main_hwnd, target).as_bool() } {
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
            let ops = if let Ok(mut app) = ctx.app.try_borrow_mut() {
                app.handle_action(action);
                ctx.fullscreen_flag.set(app.is_fullscreen());
                app.take_deferred_ops()
            } else {
                Vec::new()
            };
            (ctx.main_hwnd, ctx.url_edit, ops)
        });
        if let Some((hwnd, url_edit, ops)) = deferred {
            exec_deferred_ops(hwnd, url_edit, ops);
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

    fn exec_deferred_ops(hwnd: HWND, url_edit: HWND, ops: Vec<DeferredWinOp>) {
        for op in ops {
            match op {
                DeferredWinOp::ShowAndFocusUrlEdit(rect, initial_text) => {
                    let wide = HSTRING::from(initial_text.as_str());
                    let _ = with_ctx(hwnd, |ctx| ctx.suppress_en_change.set(true));
                    unsafe {
                        let _ = SetWindowTextW(url_edit, &wide);
                    }
                    let _ = with_ctx(hwnd, |ctx| ctx.suppress_en_change.set(false));
                    unsafe {
                        let _ = SetWindowPos(
                            url_edit,
                            None,
                            rect.x,
                            rect.y,
                            rect.w,
                            rect.h,
                            SWP_NOZORDER | SWP_SHOWWINDOW,
                        );
                        let _ = SetFocus(Some(url_edit));
                        let _ = SendMessageW(
                            url_edit,
                            EM_SETSEL,
                            Some(WPARAM(0)),
                            Some(LPARAM(-1)),
                        );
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
                                | HitTarget::Shield
                                | HitTarget::SplitToggle
                                | HitTarget::RamPill
                                | HitTarget::Menu
                                | HitTarget::WinMin
                                | HitTarget::WinMax
                                | HitTarget::WinClose
                                | HitTarget::Tab(_)
                                | HitTarget::TabClose(_)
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
                if let Some((main_hwnd, url_edit, ops)) = with_ctx(hwnd, |ctx| {
                    let ops = if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.client_w = w;
                        app.client_h = h;
                        app.sync_layout_and_views();
                        app.invalidate();
                        ctx.fullscreen_flag.set(app.is_fullscreen());
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    };
                    (ctx.main_hwnd, ctx.url_edit, ops)
                }) {
                    exec_deferred_ops(main_hwnd, url_edit, ops);
                }
                LRESULT(0)
            }
            WM_MOVE => {
                let _ = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.dismiss_popups();
                    }
                });
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let new_dpi = (wparam.0 & 0xFFFF) as f32;
                let new_scale = (new_dpi / 96.0).clamp(1.0, 4.0);
                let suggested = *(lparam.0 as *const RECT);
                if let Some((main_hwnd, url_edit, ops)) = with_ctx(hwnd, |ctx| {
                    ctx.dpi_scale.set(new_scale);
                    let ops = if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.dpi_scale = new_scale;
                        app.edit_style
                            .apply(app.url_edit, app.theme(), new_scale);
                        app.sync_layout_and_views();
                        app.invalidate();
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    };
                    (ctx.main_hwnd, ctx.url_edit, ops)
                }) {
                    exec_deferred_ops(main_hwnd, url_edit, ops);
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
                    if notify_code == EN_CHANGE {
                        let suppressed =
                            with_ctx(hwnd, |ctx| ctx.suppress_en_change.get()).unwrap_or(false);
                        if !suppressed {
                            let text = with_ctx(hwnd, |ctx| read_window_text(ctx.url_edit));
                            if let Some(text) = text {
                                let _ = with_ctx(hwnd, |ctx| {
                                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                                        app.on_url_text_changed(&text);
                                    }
                                });
                            }
                        }
                    } else if notify_code == EN_KILLFOCUS {
                        if let Some((main_hwnd, url_edit, ops)) = with_ctx(hwnd, |ctx| {
                            let ops = if let Ok(mut app) = ctx.app.try_borrow_mut() {
                                app.cancel_url_edit(false);
                                app.take_deferred_ops()
                            } else {
                                Vec::new()
                            };
                            (ctx.main_hwnd, ctx.url_edit, ops)
                        }) {
                            exec_deferred_ops(main_hwnd, url_edit, ops);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_APP_URL_SUBMIT => {
                if let Some((main_hwnd, url_edit, ops)) = with_ctx(hwnd, |ctx| {
                    let ops = if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.submit_url_edit();
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    };
                    (ctx.main_hwnd, ctx.url_edit, ops)
                }) {
                    exec_deferred_ops(main_hwnd, url_edit, ops);
                }
                LRESULT(0)
            }
            WM_APP_URL_CANCEL => {
                if let Some((main_hwnd, url_edit, ops)) = with_ctx(hwnd, |ctx| {
                    let ops = if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.cancel_url_edit(true);
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    };
                    (ctx.main_hwnd, ctx.url_edit, ops)
                }) {
                    exec_deferred_ops(main_hwnd, url_edit, ops);
                }
                LRESULT(0)
            }
            WM_APP_WEBVIEW_WAKE => {
                if let Some((main_hwnd, url_edit, ops)) = with_ctx(hwnd, |ctx| {
                    let ops = if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.drain_webview_events();
                        ctx.fullscreen_flag.set(app.is_fullscreen());
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    };
                    (ctx.main_hwnd, ctx.url_edit, ops)
                }) {
                    exec_deferred_ops(main_hwnd, url_edit, ops);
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
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let _ = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_mouse_move(x, y);
                    }
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                let _ = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_mouse_leave();
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if let Some((main_hwnd, url_edit, ops)) = with_ctx(hwnd, |ctx| {
                    let ops = if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_left_button_down(x, y);
                        ctx.fullscreen_flag.set(app.is_fullscreen());
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    };
                    (ctx.main_hwnd, ctx.url_edit, ops)
                }) {
                    exec_deferred_ops(main_hwnd, url_edit, ops);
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
            WM_MBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let _ = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_middle_button_down(x, y);
                    }
                });
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let _ = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_right_button_up(x, y);
                    }
                });
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let sx = (lparam.0 & 0xFFFF) as i16 as i32;
                let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let _ = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_mouse_wheel(sx, sy, delta);
                    }
                });
                LRESULT(0)
            }
            WM_CLOSE => {
                if let Some((main_hwnd, url_edit, ops)) = with_ctx(hwnd, |ctx| {
                    let ops = if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.save_state_if_normal();
                        app.shutdown_resources();
                        app.deferred_ops.push(DeferredWinOp::DestroyMainWindow);
                        app.take_deferred_ops()
                    } else {
                        vec![DeferredWinOp::DestroyMainWindow]
                    };
                    (ctx.main_hwnd, ctx.url_edit, ops)
                }) {
                    exec_deferred_ops(main_hwnd, url_edit, ops);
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
                    // VK_RETURN
                    let _ = SendMessageW(
                        main_hwnd,
                        WM_APP_URL_SUBMIT,
                        Some(WPARAM(0)),
                        Some(LPARAM(0)),
                    );
                    return LRESULT(0);
                }
                if vk == 0x1B {
                    // VK_ESCAPE
                    let _ = SendMessageW(
                        main_hwnd,
                        WM_APP_URL_CANCEL,
                        Some(WPARAM(0)),
                        Some(LPARAM(0)),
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

    fn now_epoch_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

#[cfg(windows)]
pub fn run_browser_window(is_private: bool) -> Result<(), String> {
    win_window::run_browser_window(is_private)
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
}
