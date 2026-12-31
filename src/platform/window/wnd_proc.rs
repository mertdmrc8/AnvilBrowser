use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::io::Read as _;
use std::mem::size_of;
use std::os::windows::ffi::OsStringExt as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self};
use std::sync::Arc;

use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, EndPaint, GdiFlush, GetMonitorInfoW, InvalidateRect, MonitorFromPoint,
    MonitorFromRect, MonitorFromWindow, ScreenToClient, SetBkColor, SetTextColor, UpdateWindow,
    HDC, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Shell::{
    DefSubclassProc, DragAcceptFiles, DragFinish, DragQueryFileW, RemoveWindowSubclass,
    SetWindowSubclass, HDROP,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, SetFocus, TrackMouseEvent, TME_LEAVE, TME_NONCLIENT,
    TRACKMOUSEEVENT, VK_CONTROL, VK_LCONTROL, VK_MENU, VK_RCONTROL, VK_RMENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
    GetMessageW, GetWindowLongPtrW,
    IsChild, IsIconic, IsWindow, IsZoomed, KillTimer, LoadCursorW,
    PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW, SetCursor,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPlacement, SetWindowPos,
    SetWindowTextW, ShowWindow,
    TranslateMessage, CS_DBLCLKS, GWL_STYLE, GWLP_USERDATA, HTBOTTOM, HTBOTTOMLEFT,
    HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTMAXBUTTON, HTRIGHT, HTTOP, HTTOPLEFT,
    HTTOPRIGHT, HWND_TOP, IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_SIZEALL, IDC_SIZEWE, MINMAXINFO,
    MSG, NCCALCSIZE_PARAMS, PM_REMOVE, SIZE_MAXHIDE, SIZE_MAXSHOW, SIZE_MINIMIZED,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_HIDE, SW_MAXIMIZE, SW_RESTORE,
    SW_SHOW, SW_SHOWMAXIMIZED, WA_INACTIVE, WINDOW_EX_STYLE, WM_ACTIVATE, WM_ACTIVATEAPP,
    WM_CANCELMODE, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_COMMAND, WM_COPYDATA,
    WM_CTLCOLOREDIT, WM_DESTROY,
    WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVE,
    WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_PAINT, WM_QUIT, WM_RBUTTONUP, WM_SETCURSOR,
    WM_SIZE, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN,
    WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};
use windows_core::{w, HSTRING, PCWSTR};

use crate::chrome_import;
use crate::config::{
    atomic_write_bytes, AppPaths, Settings,
};
use crate::passwords::{self};
use crate::platform::webview::check_webview2_runtime_version;
use crate::single_instance::{
    consume_detach_tab_payload_file, decode_copydata_urls, decode_transferred_tab, LaunchArgs,
    MAX_COPYDATA_BYTES,
};
use crate::theme::{theme_by_id, ThemeId, ThemeTokens};
use crate::ui::anim::ChromeMotionState;
use crate::ui::dialog::{show_modal_dialog, DialogSpec, DialogTone};
use crate::ui::layout::{
    hit_test, scale_px,
    HitTarget, Rect,
};
use crate::ui::popups::{
    PopupHost, PopupKind, SettingsCategory,
};
use crate::updater::{self};

use super::actions::{
    compute_restored_window_rect, should_let_popover_handle_key, shortcut_to_action_with_char,
    BrowserAction,
};

const WM_PRINTCLIENT: u32 = 0x0318;
const WM_SETTINGCHANGE: u32 = 0x001A;
const WM_DISPLAYCHANGE: u32 = 0x007E;
const PRF_ERASEBKGND: usize = 0x0008;
const PRF_CLIENT: usize = 0x0004;
const MK_LBUTTON: usize = 0x0001;
const WM_SETFOCUS: u32 = 0x0007;
const WM_SYSCHAR: u32 = 0x0106;
const WM_LBUTTONDBLCLK: u32 = 0x0203;
const WM_DROPFILES: u32 = 0x0233;
const WM_CONTEXTMENU: u32 = 0x007B;
const WM_CUT: u32 = 0x0300;
const WM_COPY: u32 = 0x0301;
const WM_PASTE: u32 = 0x0302;
const WM_CLEAR: u32 = 0x0303;
const WM_UNDO: u32 = 0x0304;

const MAIN_CLASS_NAME: PCWSTR = w!("AnvilBrowserMainWindow");
const PRIVATE_CLASS_NAME: PCWSTR = w!("AnvilBrowserPrivateWindow");
const URL_EDIT_SUBCLASS_ID: usize = 1;
const URL_EDIT_CTRL_ID: usize = 1001;
const TIMER_ID_MAINTENANCE: usize = 1;

use super::app_core::*;
use super::win32_helpers::*;

/// Sanitizes multiline clipboard paste text for the single-line omnibox `EDIT` control.
///
/// Line-wrapped URLs (starting with `http://`, `https://`, `anvil://`, `file://`, `www.`, or
/// containing `://`, with no interior spaces/tabs) have `\r` and `\n` stripped so wrapped URLs
/// from PDF/email/terminal join seamlessly. All other multiline text collapses consecutive
/// whitespace/newlines into single spaces. Strips NULs and caps length to 8192 characters.
pub(crate) fn sanitize_url_bar_paste(raw: &str) -> String {
    const MAX_PASTE_CHARS: usize = 8192;
    let no_nul: String = raw.chars().filter(|&c| c != '\0').collect();
    let trimmed = no_nul.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    let looks_like_url = lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("anvil://")
        || lower.starts_with("file://")
        || lower.starts_with("www.")
        || lower.contains("://");
    let has_interior_spaces = trimmed
        .chars()
        .any(|c| c.is_whitespace() && c != '\r' && c != '\n');
    if looks_like_url && !has_interior_spaces {
        trimmed
            .chars()
            .filter(|&c| c != '\r' && c != '\n')
            .take(MAX_PASTE_CHARS)
            .collect()
    } else {
        let mut out = String::with_capacity(trimmed.len().min(MAX_PASTE_CHARS));
        let mut in_ws = false;
        let mut count = 0usize;
        for ch in trimmed.chars() {
            if count >= MAX_PASTE_CHARS {
                break;
            }
            if ch == '\r' || ch == '\n' || ch.is_whitespace() {
                if !in_ws {
                    out.push(' ');
                    count += 1;
                    in_ws = true;
                }
            } else {
                out.push(ch);
                count += 1;
                in_ws = false;
            }
        }
        out
    }
}

/// Resolves a dropped OS file path into a safe navigable URL.
///
/// - Rejects UNC/SMB paths (`\\server\share`, `//server/share`).
/// - Parses Windows `.url` InternetShortcut INI files (up to 16 KB) and accepts only valid
///   `http://` / `https://` targets.
/// - Converts local files via `Url::from_file_path` and validates with
///   [`crate::url_input::is_safe_local_file_url`].
pub(crate) fn resolve_dropped_path_to_url(path: &Path) -> Option<String> {
    const MAX_URL_SHORTCUT_BYTES: u64 = 16 * 1024;
    let raw_str = path.to_string_lossy();
    if is_unc_or_network_path(&raw_str) {
        return None;
    }
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("url"))
    {
        // Reject symlinks, directories, pipes, and devices so a local `.url` symlink
        // cannot redirect reads to UNC/SMB shares or special files.
        let is_regular = std::fs::symlink_metadata(path)
            .ok()
            .is_some_and(|m| m.file_type().is_file());
        if !is_regular {
            return None;
        }
        let file = std::fs::File::open(path).ok()?;
        let mut buf = Vec::new();
        file.take(MAX_URL_SHORTCUT_BYTES)
            .read_to_end(&mut buf)
            .ok()?;
        let decoded = if buf.starts_with(&[0xFF, 0xFE]) {
            let units: Vec<u16> = buf[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&c| u16::from_le_bytes(c))
                .collect();
            String::from_utf16_lossy(&units)
        } else {
            String::from_utf8_lossy(&buf).into_owned()
        };
        let text = decoded.strip_prefix('\u{FEFF}').unwrap_or(&decoded);
        let mut in_shortcut_section = false;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
                continue;
            }
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                in_shortcut_section = trimmed.eq_ignore_ascii_case("[InternetShortcut]");
                continue;
            }
            if in_shortcut_section {
                if let Some((key, val)) = trimmed.split_once('=') {
                    if key.trim().eq_ignore_ascii_case("url") {
                        return crate::url_input::validate_http_url(val);
                    }
                }
            }
        }
        return None;
    }
    let file_url = url::Url::from_file_path(path).ok()?;
    let url_str = file_url.as_str();
    if crate::url_input::is_safe_local_file_url(url_str) {
        Some(url_str.to_string())
    } else {
        None
    }
}

fn dialog_context(hwnd: HWND) -> (&'static ThemeTokens, f32, bool) {
    with_ctx(hwnd, |ctx| {
        let dpi = ctx.dpi_scale.get();
        let (theme, anims) = ctx
            .app
            .try_borrow()
            .map(|app| (app.theme(), app.popup_animations_enabled()))
            .unwrap_or_else(|_| (theme_by_id(ThemeId::default()), false));
        (theme, dpi, anims)
    })
    .unwrap_or_else(|| (theme_by_id(ThemeId::default()), 1.0, false))
}

struct ModalDepthGuard {
    hwnd: HWND,
}

impl ModalDepthGuard {
    fn enter(hwnd: HWND) -> Self {
        let _ = with_ctx(hwnd, |ctx| {
            ctx.modal_depth.set(ctx.modal_depth.get().saturating_add(1));
        });
        Self { hwnd }
    }
}

impl Drop for ModalDepthGuard {
    fn drop(&mut self) {
        let repost_close = with_ctx(self.hwnd, |ctx| {
            let next = ctx.modal_depth.get().saturating_sub(1);
            ctx.modal_depth.set(next);
            next == 0 && ctx.pending_update_close.replace(false)
        })
        .unwrap_or(false);
        if repost_close && unsafe { IsWindow(Some(self.hwnd)).as_bool() } {
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn show_tracked_modal_dialog(
    hwnd: HWND,
    spec: &DialogSpec<'_>,
    theme: &ThemeTokens,
    dpi: f32,
) -> crate::ui::dialog::DialogResult {
    let _depth = ModalDepthGuard::enter(hwnd);
    show_modal_dialog(hwnd.0 as isize, spec, theme, dpi)
}

fn show_tracked_message_box(hwnd: HWND, title: &str, text: &str, is_error: bool) {
    let (theme, dpi, anims) = dialog_context(hwnd);
    let _depth = ModalDepthGuard::enter(hwnd);
    show_message_box(hwnd, title, text, is_error, theme, dpi, anims);
}

pub(super) fn count_meaningful_open_tabs(session: &crate::session::BrowserSession) -> usize {
    session.meaningful_open_tab_count()
}

pub(super) fn should_clear_history_on_exit(
    is_private: bool,
    is_secondary_window: bool,
    clear_history_on_exit: bool,
    closing_after_merge: bool,
) -> bool {
    !is_private && !is_secondary_window && !closing_after_merge && clear_history_on_exit
}

pub(super) fn can_accept_copydata(
    shutting_down: bool,
    modal_depth: u32,
    closing_after_merge: bool,
    updating_shutdown: bool,
) -> bool {
    !shutting_down && modal_depth == 0 && !closing_after_merge && !updating_shutdown
}

pub(super) fn is_secondary_launch(args: &LaunchArgs) -> bool {
    args.force_new_window || args.detach_tab_file.is_some()
}

pub(super) fn build_close_confirm_prompt(
    total_tabs: usize,
    has_active_dl: bool,
    confirm_multi_tabs: bool,
    updating_shutdown: bool,
) -> Option<(&'static str, String)> {
    if updating_shutdown {
        return None;
    }
    if has_active_dl && total_tabs > 1 {
        Some((
            "Tarayıcıyı Kapat",
            format!(
                "Şu anda {total_tabs} açık sekme ve devam eden indirmeler var.\n\nTarayıcıyı kapatırsanız tüm sekmeler kapanacak ve indirmeler kesilecek. Kapatmak istediğinize emin misiniz?"
            ),
        ))
    } else if has_active_dl {
        Some((
            "Aktif İndirme Uyarısı",
            "Devam eden indirmeler var.\n\nTarayıcıyı kapatırsanız indirmeler kesilecek. Yine de kapatmak istiyor musunuz?".to_string(),
        ))
    } else if confirm_multi_tabs && total_tabs > 1 {
        Some((
            "Çoklu Sekme Uyarısı",
            format!(
                "Şu anda {total_tabs} açık sekme var.\n\nTüm sekmeleri kapatmak istediğinize emin misiniz?"
            ),
        ))
    } else {
        None
    }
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

    let class_name = if is_private {
        PRIVATE_CLASS_NAME
    } else {
        MAIN_CLASS_NAME
    };
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_DBLCLKS,
        lpfnWndProc: Some(main_wnd_proc),
        hInstance: hinst,
        hIcon: load_app_icon(hinst, 32, 32),
        hIconSm: load_app_icon(hinst, 16, 16),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
        lpszClassName: class_name,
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
            class_name,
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
    let mut dpi_scale = if dpi == 0 {
        1.0
    } else {
        (dpi as f32 / 96.0).clamp(1.0, 4.0)
    };

    let target_w = scale_px(DEFAULT_WIN_WIDTH_LOGICAL, dpi_scale);
    let target_h = scale_px(DEFAULT_WIN_HEIGHT_LOGICAL, dpi_scale);
    let saved_geom = match (
        initial_settings.window_x,
        initial_settings.window_y,
        initial_settings.window_w,
        initial_settings.window_h,
    ) {
        (Some(x), Some(y), Some(w), Some(h)) if w > 0 && h > 0 => Some((x, y, w, h)),
        _ => None,
    };
    let explicit_pos = args.window_pos;
    let effective_geom = if let Some((px, py)) = explicit_pos {
        let (w, h) = saved_geom
            .map(|(_, _, sw, sh)| (sw, sh))
            .unwrap_or((target_w, target_h));
        Some((px, py, w, h))
    } else {
        saved_geom
    };
    let mon_rc = if let Some((px, py)) = explicit_pos {
        let mon = unsafe { MonitorFromPoint(POINT { x: px, y: py }, MONITOR_DEFAULTTONEAREST) };
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
            mi.rcWork
        } else {
            monitor_work_rect(hwnd)
        }
    } else if let Some((sx, sy, sw, sh)) = saved_geom {
        let saved_rc = RECT {
            left: sx,
            top: sy,
            right: sx.saturating_add(sw),
            bottom: sy.saturating_add(sh),
        };
        let mon = unsafe { MonitorFromRect(&saved_rc, MONITOR_DEFAULTTONEAREST) };
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
            mi.rcWork
        } else {
            monitor_work_rect(hwnd)
        }
    } else {
        monitor_work_rect(hwnd)
    };
    let mon_rect = Rect::new(
        mon_rc.left,
        mon_rc.top,
        mon_rc.right - mon_rc.left,
        mon_rc.bottom - mon_rc.top,
    );
    let restored = compute_restored_window_rect(
        effective_geom,
        mon_rect,
        target_w,
        target_h,
        scale_px(MIN_WIN_WIDTH_LOGICAL, dpi_scale),
        scale_px(MIN_WIN_HEIGHT_LOGICAL, dpi_scale),
    );
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            restored.x,
            restored.y,
            restored.w,
            restored.h,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }

    // Re-query DPI after moving onto the target (possibly secondary) monitor so initial layout
    // and native EDIT font metrics match that monitor's actual scale factor.
    let post_dpi = unsafe { GetDpiForWindow(hwnd) };
    let post_scale = if post_dpi == 0 {
        dpi_scale
    } else {
        (post_dpi as f32 / 96.0).clamp(1.0, 4.0)
    };
    if (post_scale - dpi_scale).abs() > 0.001 {
        dpi_scale = post_scale;
        let post_target_w = scale_px(DEFAULT_WIN_WIDTH_LOGICAL, dpi_scale);
        let post_target_h = scale_px(DEFAULT_WIN_HEIGHT_LOGICAL, dpi_scale);
        let post_geom = if let Some((px, py)) = explicit_pos {
            let (w, h) = saved_geom
                .map(|(_, _, sw, sh)| (sw, sh))
                .unwrap_or((post_target_w, post_target_h));
            Some((px, py, w, h))
        } else {
            saved_geom
        };
        let recomputed = compute_restored_window_rect(
            post_geom,
            mon_rect,
            post_target_w,
            post_target_h,
            scale_px(MIN_WIN_WIDTH_LOGICAL, dpi_scale),
            scale_px(MIN_WIN_HEIGHT_LOGICAL, dpi_scale),
        );
        if recomputed != restored {
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    recomputed.x,
                    recomputed.y,
                    recomputed.w,
                    recomputed.h,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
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
    let popup_host =
        PopupHost::new(raw_hwnd, initial_settings.theme, popup_action_tx, wake_popup)?;
    popup_host.set_animations_enabled(
        !initial_settings.game_flow_mode
            && initial_settings.animation_speed != crate::config::AnimationSpeed::Off,
    );
    let popup_open_flag = popup_host.popover_open_flag();
    let hover_visible_flag = popup_host.hover_visible_flag();
    let find_visible_flag = popup_host.find_visible_flag();

    let is_secondary_window = is_secondary_launch(&args);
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
        is_secondary_window,
        dpi_scale,
        client_w,
        client_h,
    );
    let db_err_warning = app.db_open_error.take();
    let start_maximized = initial_settings.window_maximized && explicit_pos.is_none();
    app.was_maximized = start_maximized;
    app.apply_dwm_attributes();
    let glass_active = Rc::clone(&app.glass_active_flag);
    let startup_detach_payload = args
        .detach_tab_file
        .as_deref()
        .and_then(consume_detach_tab_payload_file);
    if let Some(detach_payload) = startup_detach_payload {
        app.apply_transferred_tab_on_startup(detach_payload);
        app.init_webview_and_initial_tabs();
    } else {
        app.init_webview_and_initial_tabs();
        app.apply_launch_urls(&args.open_urls);
    }
    let show_cmd = if start_maximized {
        SW_SHOWMAXIMIZED
    } else {
        SW_SHOW
    };

    let webview_wake_pending = Arc::clone(&app.webview_wake_pending);
    let ctx = Box::new(WindowContext {
        main_hwnd: hwnd,
        url_edit,
        edit_style,
        popup_host,
        glass_active,
        fullscreen_flag: Cell::new(false),
        close_confirm_open: Cell::new(false),
        modal_depth: Cell::new(0),
        pending_update_close: Cell::new(false),
        shutting_down: Cell::new(false),
        suppress_en_change: Cell::new(false),
        pending_url_submit: RefCell::new(None),
        dpi_scale: Cell::new(dpi_scale),
        webview_wake_pending,
        repaint_deferred: Cell::new(false),
        window_state_sync_pending: Cell::new(false),
        app: RefCell::new(app),
    });
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(ctx) as isize);
        DragAcceptFiles(hwnd, true);
        SetTimer(Some(hwnd), TIMER_ID_MAINTENANCE, MAINTENANCE_INTERVAL_MS, None);
        let _ = ShowWindow(hwnd, show_cmd);
        let _ = UpdateWindow(hwnd);
    }

    if let Some(err) = db_err_warning {
        let init_theme = theme_by_id(initial_settings.theme);
        let anims = !initial_settings.game_flow_mode
            && initial_settings.animation_speed != crate::config::AnimationSpeed::Off;
        let msg = format!(
            "Yerel veritabanı (browser.db) açılamadı. Geçmiş, yer imleri ve şifre kasası bu oturumda devre dışı kalacak.\n\nAyrıntı: {err}"
        );
        let _ = show_tracked_modal_dialog(
            hwnd,
            &DialogSpec {
                title: "AnvilBrowser Veritabanı Uyarısı",
                message: &msg,
                tone: DialogTone::Warning,
                primary_label: "Tamam",
                secondary_label: None,
                default_secondary: false,
                checkbox_label: None,
                animations_enabled: anims,
            },
            init_theme,
            dpi_scale,
        );
    }

    if !is_private
        && initial_settings.auto_check_updates
        && updater::should_run_silent_check(
            initial_settings.last_update_check_secs,
            now_epoch_secs(),
        )
    {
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

pub(super) fn try_handle_shortcut(msg: &MSG, main_hwnd: HWND) -> bool {
    if msg.message == WM_KEYUP || msg.message == WM_SYSKEYUP {
        let vk = msg.wParam.0 as u16;
        if vk == VK_CONTROL.0 || vk == VK_LCONTROL.0 || vk == VK_RCONTROL.0 {
            let committed = with_ctx(main_hwnd, |ctx| {
                let target_tab = ctx.popup_host.current_tab_switcher_tab_id();
                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                    if app.commit_tab_switcher(target_tab) {
                        return Some(app.take_deferred_ops());
                    }
                }
                None
            })
            .flatten();
            if let Some(ops) = committed {
                run_deferred_ops(main_hwnd, ops);
                return true;
            }
        }
        return false;
    }
    if msg.message != WM_KEYDOWN && msg.message != WM_SYSKEYDOWN {
        return false;
    }
    if !unsafe { IsWindow(Some(main_hwnd)).as_bool() } {
        return false;
    }
    if with_ctx(main_hwnd, |ctx| ctx.shutting_down.get()).unwrap_or(false) {
        return false;
    }
    let target = msg.hwnd;
    let (is_popover_target, is_find_target) = with_ctx(main_hwnd, |ctx| {
        let raw = target.0 as isize;
        let popover_raw = ctx.popup_host.popover_hwnd_raw();
        let find_raw = ctx.popup_host.find_hwnd_raw();
        let in_popover = popover_raw != 0
            && (raw == popover_raw
                || unsafe { IsChild(HWND(popover_raw as *mut _), target).as_bool() });
        let in_find = find_raw != 0
            && (raw == find_raw
                || unsafe { IsChild(HWND(find_raw as *mut _), target).as_bool() });
        (in_popover, in_find)
    })
    .unwrap_or((false, false));
    let is_owned_target = target == main_hwnd
        || unsafe { IsChild(main_hwnd, target).as_bool() }
        || is_popover_target
        || is_find_target;
    if !is_owned_target {
        return false;
    }

    let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
    let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
    let alt = unsafe { GetKeyState(VK_MENU.0 as i32) } < 0;
    let alt_gr = unsafe { GetKeyState(VK_RMENU.0 as i32) } < 0
        && unsafe { GetKeyState(VK_LCONTROL.0 as i32) } < 0;
    let vk = msg.wParam.0 as u16;
    if alt_gr || (ctrl && alt && !shift && ctrl_alt_produces_char(u32::from(vk))) {
        return false;
    }
    let mapped_char = if ctrl && !alt {
        map_vk_to_char_with_shift(u32::from(vk), shift)
    } else {
        None
    };
    let Some(action) =
        shortcut_to_action_with_char(vk, ctrl, shift, alt, alt_gr, mapped_char)
    else {
        return false;
    };

    if should_let_popover_handle_key(action, is_popover_target) {
        return false;
    }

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

pub(super) fn with_ctx<R>(hwnd: HWND, f: impl FnOnce(&WindowContext) -> R) -> Option<R> {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const WindowContext;
    if ptr.is_null() {
        return None;
    }
    Some(f(unsafe { &*ptr }))
}

pub(super) fn run_deferred_ops(hwnd: HWND, ops: Vec<DeferredWinOp>) {
    if ops.is_empty() {
        return;
    }
    let _ = with_ctx(hwnd, |ctx| {
        exec_deferred_ops(ctx.main_hwnd, ctx.url_edit, &ctx.popup_host, ops);
    });
}

pub(super) fn exec_deferred_ops(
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
            DeferredWinOp::ShowStatusPill {
                viewport_screen_rect,
                text,
                theme_id,
                dpi_scale,
            } => {
                popup_host.show_status_pill(
                    viewport_screen_rect,
                    &text,
                    theme_by_id(theme_id),
                    dpi_scale,
                );
            }
            DeferredWinOp::HideStatusPill => {
                popup_host.hide_status_pill();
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
                if popup_host
                    .current_popover_kind()
                    .as_ref()
                    .is_some_and(|cur| cur.same_slot(&kind))
                {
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
                let synced_kind = popup_host.current_popover_kind();
                let _ = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.set_last_popover_kind(synced_kind);
                    }
                });
            }
            DeferredWinOp::ShowPopover {
                kind,
                screen_rect,
                data,
                theme_id,
                dpi_scale,
            } => {
                let is_tab_switcher = matches!(kind, PopupKind::TabSwitcher { .. });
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
                if is_tab_switcher && unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) >= 0 } {
                    let target_tab = popup_host.current_tab_switcher_tab_id();
                    let next_ops = with_ctx(hwnd, |ctx| {
                        if let Ok(mut app) = ctx.app.try_borrow_mut() {
                            if app.commit_tab_switcher(target_tab) {
                                return Some(app.take_deferred_ops());
                            }
                        }
                        None
                    })
                    .flatten();
                    if let Some(nops) = next_ops {
                        exec_deferred_ops(hwnd, url_edit, popup_host, nops);
                    }
                }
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
            DeferredWinOp::UpdateFindMatchCount { current, total } => {
                popup_host.update_find_match_count(current, total);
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
                let picked = {
                    let _modal = ModalDepthGuard::enter(hwnd);
                    passwords::pick_csv_file_dialog(hwnd.0 as isize)
                };
                if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
                    return;
                }
                if let Some(csv_path) = picked {
                    let worker_args = with_ctx(hwnd, |ctx| {
                        let mut app = ctx.app.try_borrow_mut().ok()?;
                        app.password_import_status =
                            Some("CSV dosyası arka planda okunuyor...".to_string());
                        Some((
                            app.csv_import_tx.clone(),
                            Arc::clone(&app.window_alive),
                            app.hwnd.0 as isize,
                        ))
                    })
                    .flatten();
                    if let Some((tx, alive, raw_hwnd)) = worker_args {
                        std::thread::spawn(move || {
                            let result = match std::fs::File::open(&csv_path) {
                                Ok(file) => {
                                    let mut buf = Vec::new();
                                    match file
                                        .take(MAX_CSV_IMPORT_BYTES.saturating_add(1))
                                        .read_to_end(&mut buf)
                                    {
                                        Ok(_) if buf.len() as u64 > MAX_CSV_IMPORT_BYTES => {
                                            zeroize_bytes(&mut buf);
                                            Err("CSV dosyası çok büyük (en fazla 20 MB)."
                                                .to_string())
                                        }
                                        Ok(_) => match String::from_utf8(buf) {
                                            Ok(mut raw) => {
                                                let parsed =
                                                    passwords::parse_google_chrome_csv(&raw);
                                                zeroize_string(&mut raw);
                                                parsed.and_then(|mut creds| {
                                                    crate::storage::encrypt_imported_credentials(
                                                        &mut creds,
                                                    )
                                                })
                                            }
                                            Err(err) => {
                                                let mut invalid = err.into_bytes();
                                                zeroize_bytes(&mut invalid);
                                                Err(
                                                    "CSV dosyası geçerli UTF-8 kodlamasında değil."
                                                        .to_string(),
                                                )
                                            }
                                        },
                                        Err(err) => {
                                            zeroize_bytes(&mut buf);
                                            Err(format!("Dosya okunamadı: {err}"))
                                        }
                                    }
                                }
                                Err(err) => Err(format!("Dosya açılamadı: {err}")),
                            };
                            let _ = tx.send(result);
                            if alive.load(Ordering::Acquire) {
                                unsafe {
                                    let _ = PostMessageW(
                                        Some(HWND(raw_hwnd as *mut _)),
                                        WM_APP_IMPORT_DONE,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            }
                        });
                    }
                }
            }
            DeferredWinOp::PickBookmarksAndImport => {
                let picked = {
                    let _modal = ModalDepthGuard::enter(hwnd);
                    passwords::pick_bookmarks_file_dialog(hwnd.0 as isize)
                };
                if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
                    return;
                }
                if let Some(bm_path) = picked {
                    let worker_args = with_ctx(hwnd, |ctx| {
                        let app = ctx.app.try_borrow().ok()?;
                        Some((
                            app.bg_job_tx.clone(),
                            Arc::clone(&app.window_alive),
                            app.hwnd.0 as isize,
                        ))
                    })
                    .flatten();
                    if let Some((tx, alive, raw_hwnd)) = worker_args {
                        std::thread::spawn(move || {
                            let res = read_file_bounded_utf8(
                                &bm_path,
                                MAX_BOOKMARKS_IMPORT_BYTES,
                                "Yer imleri dosyası çok büyük (en fazla 20 MB).",
                            )
                            .and_then(|raw| chrome_import::parse_bookmarks_auto(&raw));
                            let _ = tx.send(AsyncBgJobResult::BookmarksFileParsed(res));
                            if alive.load(Ordering::Acquire) {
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
                    }
                }
            }
            DeferredWinOp::ExportBookmarksHtml => {
                let filter = "HTML Dosyaları (*.html)|*.html|Tüm Dosyalar (*.*)|*.*";
                let dest_opt = {
                    let _modal = ModalDepthGuard::enter(hwnd);
                    passwords::save_file_dialog(
                        hwnd.0 as isize,
                        filter,
                        "html",
                        "AnvilBrowser-YerImleri.html",
                    )
                };
                if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
                    return;
                }
                if let Some(dest) = dest_opt {
                    let html_opt = with_ctx(hwnd, |ctx| {
                        let app = ctx.app.try_borrow().ok()?;
                        let list = app.db.as_ref()?.list_bookmarks().ok()?;
                        Some(chrome_import::export_netscape_bookmarks_html(&list))
                    })
                    .flatten();
                    if let Some(html) = html_opt {
                        match atomic_write_bytes(&dest, html.as_bytes()) {
                            Ok(()) => show_tracked_message_box(
                                hwnd,
                                "Dışa Aktarma Tamamlandı",
                                "Yer imleri HTML dosyası kaydedildi.",
                                false,
                            ),
                            Err(err) => show_tracked_message_box(
                                hwnd,
                                "Dışa Aktarma Hatası",
                                &format!("Dosya yazılamadı: {err}"),
                                true,
                            ),
                        }
                    }
                }
            }
            DeferredWinOp::VerifyVaultAndRun(action) => {
                if with_ctx(hwnd, |ctx| ctx.modal_depth.get() > 0).unwrap_or(false) {
                    let next_ops = with_ctx(hwnd, |ctx| {
                        if let Ok(mut app) = ctx.app.try_borrow_mut() {
                            app.notify_vault_auth_failure(
                                &action,
                                "Başka bir doğrulama veya iletişim kutusu zaten açık.",
                            );
                            app.take_deferred_ops()
                        } else {
                            Vec::new()
                        }
                    });
                    if let Some(nops) = next_ops {
                        exec_deferred_ops(hwnd, url_edit, popup_host, nops);
                    }
                    continue;
                }
                let (caption, message) = match action {
                    VaultGatedAction::RevealPassword { .. } => (
                        "AnvilBrowser Şifre Kasası",
                        "Kayıtlı şifreyi görüntülemek için Windows kimliğinizi doğrulayın.",
                    ),
                    VaultGatedAction::CopyPassword { .. } => (
                        "AnvilBrowser Şifre Kasası",
                        "Kayıtlı şifreyi kopyalamak için Windows kimliğinizi doğrulayın.",
                    ),
                    VaultGatedAction::ExportPasswordsCsv => (
                        "AnvilBrowser Şifre Kasası",
                        "Şifreleri CSV olarak dışa aktarmak için Windows kimliğinizi doğrulayın.",
                    ),
                    VaultGatedAction::UpdatePassword { .. } => (
                        "AnvilBrowser Şifre Kasası",
                        "Kayıtlı şifreyi güncellemek için Windows kimliğinizi doğrulayın.",
                    ),
                    VaultGatedAction::DeletePassword { .. } => (
                        "AnvilBrowser Şifre Kasası",
                        "Kayıtlı şifreyi silmek için Windows kimliğinizi doğrulayın.",
                    ),
                    VaultGatedAction::ClearAllPasswords { .. } => (
                        "AnvilBrowser Şifre Kasası",
                        "Tüm kayıtlı şifreleri silmek için Windows kimliğinizi doğrulayın.",
                    ),
                };
                let consent_res = {
                    let _modal = ModalDepthGuard::enter(hwnd);
                    passwords::verify_windows_user_consent(hwnd.0 as isize, caption, message)
                };
                if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
                    return;
                }
                match consent_res {
                    Ok(true) => {
                        let next_ops = with_ctx(hwnd, |ctx| {
                            if let Ok(mut app) = ctx.app.try_borrow_mut() {
                                app.mark_vault_unlocked();
                                app.execute_vault_gated_action(action);
                                app.take_deferred_ops()
                            } else {
                                Vec::new()
                            }
                        });
                        if let Some(nops) = next_ops {
                            exec_deferred_ops(hwnd, url_edit, popup_host, nops);
                        }
                    }
                    Ok(false) => {
                        let next_ops = with_ctx(hwnd, |ctx| {
                            if let Ok(mut app) = ctx.app.try_borrow_mut() {
                                app.notify_vault_auth_failure(
                                    &action,
                                    "Windows kimlik doğrulaması iptal edildi veya doğrulanamadı.",
                                );
                                app.take_deferred_ops()
                            } else {
                                Vec::new()
                            }
                        });
                        if let Some(nops) = next_ops {
                            exec_deferred_ops(hwnd, url_edit, popup_host, nops);
                        }
                    }
                    Err(err) => {
                        let next_ops = with_ctx(hwnd, |ctx| {
                            if let Ok(mut app) = ctx.app.try_borrow_mut() {
                                app.notify_vault_auth_failure(&action, &err);
                                app.take_deferred_ops()
                            } else {
                                Vec::new()
                            }
                        });
                        if let Some(nops) = next_ops {
                            exec_deferred_ops(hwnd, url_edit, popup_host, nops);
                        }
                    }
                }
            }
            DeferredWinOp::ExportPasswordsCsv => {
                let filter = "CSV Dosyaları (*.csv)|*.csv|Tüm Dosyalar (*.*)|*.*";
                let dest_opt = {
                    let _modal = ModalDepthGuard::enter(hwnd);
                    passwords::save_file_dialog(
                        hwnd.0 as isize,
                        filter,
                        "csv",
                        "AnvilBrowser-Sifreler.csv",
                    )
                };
                if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
                    return;
                }
                if let Some(dest) = dest_opt {
                    let snapshot = with_ctx(hwnd, |ctx| {
                        let app = ctx.app.try_borrow().ok()?;
                        let rows_res = app
                            .db
                            .as_ref()
                            .map(|db| db.list_encrypted_passwords_for_export())?;
                        Some((
                            rows_res,
                            app.bg_job_tx.clone(),
                            Arc::clone(&app.window_alive),
                            app.hwnd.0 as isize,
                        ))
                    })
                    .flatten();
                    if let Some((rows_res, tx, alive, raw_hwnd)) = snapshot {
                        match rows_res {
                            Ok(encrypted_rows) => {
                                std::thread::spawn(move || {
                                    let res: Result<(usize, usize), String> = {
                                        let mut plain_rows: Vec<(
                                            String,
                                            String,
                                            String,
                                            String,
                                            String,
                                        )> = Vec::with_capacity(encrypted_rows.len());
                                        let mut skipped_count = 0usize;
                                        for (site, url, user, blob, note) in encrypted_rows {
                                            match passwords::decrypt_password(&blob) {
                                                Ok(pw) => plain_rows.push((site, url, user, pw, note)),
                                                Err(_) => {
                                                    skipped_count = skipped_count.saturating_add(1);
                                                }
                                            }
                                        }
                                        let exported_count = plain_rows.len();
                                        let mut csv = passwords::export_credentials_csv(&plain_rows);
                                        for (_, _, _, ref mut pw, _) in &mut plain_rows {
                                            zeroize_string(pw);
                                        }
                                        let write_res = atomic_write_bytes(&dest, csv.as_bytes())
                                            .map(|()| (exported_count, skipped_count))
                                            .map_err(|err| format!("Dosya yazılamadı: {err}"));
                                        zeroize_string(&mut csv);
                                        write_res
                                    };
                                    let _ = tx.send(AsyncBgJobResult::PasswordsCsvExported(res));
                                    if alive.load(Ordering::Acquire) {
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
                            }
                            Err(err) => {
                                show_tracked_message_box(hwnd, "Dışa Aktarma Hatası", &err, true);
                            }
                        }
                    }
                }
            }
            DeferredWinOp::ArmClipboardClearTimer => unsafe {
                SetTimer(Some(hwnd), TIMER_ID_CLIPBOARD_CLEAR, CLIPBOARD_CLEAR_MS, None);
            },
            DeferredWinOp::ArmToastTimer => unsafe {
                SetTimer(Some(hwnd), TIMER_ID_TOAST_HIDE, TOAST_HIDE_MS, None);
            },
            DeferredWinOp::CancelToastTimer => unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_ID_TOAST_HIDE);
            },
            DeferredWinOp::ArmAutocompleteTimer => unsafe {
                SetTimer(
                    Some(hwnd),
                    TIMER_ID_URL_AUTOCOMPLETE,
                    URL_AUTOCOMPLETE_DEBOUNCE_MS,
                    None,
                );
            },
            DeferredWinOp::CancelAutocompleteTimer => unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_ID_URL_AUTOCOMPLETE);
            },
            DeferredWinOp::ArmShieldThrottleTimer => unsafe {
                SetTimer(
                    Some(hwnd),
                    TIMER_ID_SHIELD_THROTTLE,
                    SHIELD_THROTTLE_MS,
                    None,
                );
            },
            DeferredWinOp::ArmSidebarHoverExpandTimer => unsafe {
                SetTimer(
                    Some(hwnd),
                    TIMER_ID_SIDEBAR_HOVER_EXPAND,
                    SIDEBAR_HOVER_EXPAND_MS,
                    None,
                );
            },
            DeferredWinOp::CancelSidebarHoverExpandTimer => unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_ID_SIDEBAR_HOVER_EXPAND);
            },
            DeferredWinOp::ArmSidebarHoverCollapseTimer => unsafe {
                SetTimer(
                    Some(hwnd),
                    TIMER_ID_SIDEBAR_HOVER_COLLAPSE,
                    SIDEBAR_HOVER_COLLAPSE_MS,
                    None,
                );
            },
            DeferredWinOp::CancelSidebarHoverCollapseTimer => unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_ID_SIDEBAR_HOVER_COLLAPSE);
            },
            DeferredWinOp::ArmTabSwitcherCtrlTimer => unsafe {
                SetTimer(
                    Some(hwnd),
                    TIMER_ID_TAB_SWITCHER_CTRL,
                    TAB_SWITCHER_CTRL_POLL_MS,
                    None,
                );
            },
            DeferredWinOp::CancelTabSwitcherCtrlTimer => unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_ID_TAB_SWITCHER_CTRL);
            },
            DeferredWinOp::ArmExternalDropExpiryTimer => unsafe {
                SetTimer(
                    Some(hwnd),
                    TIMER_ID_EXTERNAL_DROP_EXPIRY,
                    EXTERNAL_DROP_EXPIRY_MS,
                    None,
                );
            },
            DeferredWinOp::CancelExternalDropExpiryTimer => unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_ID_EXTERNAL_DROP_EXPIRY);
            },
            DeferredWinOp::FocusUrlEdit => unsafe {
                if IsWindow(Some(url_edit)).as_bool() {
                    let _ = SetFocus(Some(url_edit));
                }
            },
            DeferredWinOp::SetUrlEditTextAndFocusEnd(text) => {
                let wide = HSTRING::from(text.as_str());
                let utf16_len = text.encode_utf16().count();
                let _ = with_ctx(hwnd, |ctx| ctx.suppress_en_change.set(true));
                unsafe {
                    let _ = SetWindowTextW(url_edit, &wide);
                    let _ = SetFocus(Some(url_edit));
                    let _ = SendMessageW(
                        url_edit,
                        EM_SETSEL,
                        Some(WPARAM(utf16_len)),
                        Some(LPARAM(utf16_len as isize)),
                    );
                }
                let _ = with_ctx(hwnd, |ctx| ctx.suppress_en_change.set(false));
                let next_ops = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_url_text_changed(&text);
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                });
                if let Some(nops) = next_ops {
                    exec_deferred_ops(hwnd, url_edit, popup_host, nops);
                }
            }
            DeferredWinOp::ConfirmCloseTab(tab_id) => {
                let (theme, dpi, anims) = dialog_context(hwnd);
                let confirmed = show_tracked_modal_dialog(
                    hwnd,
                    &DialogSpec {
                        title: "Aktif İndirme Uyarısı",
                        message: "Bu sekmede devam eden bir indirme var.\n\nSekmeyi kapatırsanız indirme kesilebilir. Devam etmek istiyor musunuz?",
                        tone: DialogTone::Warning,
                        primary_label: "Sekmeyi Kapat",
                        secondary_label: Some("İptal"),
                        default_secondary: true,
                        checkbox_label: None,
                        animations_enabled: anims,
                    },
                    theme,
                    dpi,
                )
                .confirmed;
                if confirmed {
                    let next_ops = with_ctx(hwnd, |ctx| {
                        if let Ok(mut app) = ctx.app.try_borrow_mut() {
                            app.close_tab_by_id_ex(tab_id, true, true);
                            app.take_deferred_ops()
                        } else {
                            Vec::new()
                        }
                    });
                    if let Some(nops) = next_ops {
                        exec_deferred_ops(hwnd, url_edit, popup_host, nops);
                    }
                }
            }
            DeferredWinOp::ConfirmDetachDirtyTab {
                tab_id,
                drop_screen_pos,
            } => {
                let (theme, dpi, anims) = dialog_context(hwnd);
                let confirmed = show_tracked_modal_dialog(
                    hwnd,
                    &DialogSpec {
                        title: "Kaydedilmemiş Form Verisi",
                        message: "Kaydedilmemiş form verisi olabilir. Sekmeyi yeni pencerede açmak istiyor musunuz?",
                        tone: DialogTone::Warning,
                        primary_label: "Yeni Pencerede Aç",
                        secondary_label: Some("İptal"),
                        default_secondary: true,
                        checkbox_label: None,
                        animations_enabled: anims,
                    },
                    theme,
                    dpi,
                )
                .confirmed;
                if confirmed {
                    let next_ops = with_ctx(hwnd, |ctx| {
                        if let Ok(mut app) = ctx.app.try_borrow_mut() {
                            app.finish_detach_tab_to_new_window(tab_id, drop_screen_pos);
                            app.take_deferred_ops()
                        } else {
                            Vec::new()
                        }
                    });
                    if let Some(nops) = next_ops {
                        exec_deferred_ops(hwnd, url_edit, popup_host, nops);
                    }
                }
            }
            DeferredWinOp::ConfirmMergeDirtyTab {
                tab_id,
                target_hwnd,
                drop_screen_pos,
            } => {
                let (theme, dpi, anims) = dialog_context(hwnd);
                let confirmed = show_tracked_modal_dialog(
                    hwnd,
                    &DialogSpec {
                        title: "Kaydedilmemiş Form Verisi",
                        message: "Kaydedilmemiş form verisi olabilir. Sekmeyi diğer pencereye birleştirmek istiyor musunuz?",
                        tone: DialogTone::Warning,
                        primary_label: "Birleştir",
                        secondary_label: Some("İptal"),
                        default_secondary: true,
                        checkbox_label: None,
                        animations_enabled: anims,
                    },
                    theme,
                    dpi,
                )
                .confirmed;
                if confirmed {
                    let next_ops = with_ctx(hwnd, |ctx| {
                        if let Ok(mut app) = ctx.app.try_borrow_mut() {
                            app.finish_merge_tab_to_window(tab_id, target_hwnd, drop_screen_pos);
                            app.take_deferred_ops()
                        } else {
                            Vec::new()
                        }
                    });
                    if let Some(nops) = next_ops {
                        exec_deferred_ops(hwnd, url_edit, popup_host, nops);
                    }
                }
            }
            DeferredWinOp::ConfirmDeleteWorkspace {
                workspace_id,
                name,
                tab_count,
            } => {
                let (theme, dpi, anims) = dialog_context(hwnd);
                let msg = format!(
                    "'{name}' çalışma alanında {tab_count} açık sekme bulunuyor.\n\nÇalışma alanını silerseniz içindeki tüm sekmeler kapanacak. Devam etmek istiyor musunuz?"
                );
                let confirmed = show_tracked_modal_dialog(
                    hwnd,
                    &DialogSpec {
                        title: "Çalışma Alanını Sil",
                        message: &msg,
                        tone: DialogTone::Danger,
                        primary_label: "Alanı Sil",
                        secondary_label: Some("İptal"),
                        default_secondary: true,
                        checkbox_label: None,
                        animations_enabled: anims,
                    },
                    theme,
                    dpi,
                )
                .confirmed;
                if confirmed {
                    let next_ops = with_ctx(hwnd, |ctx| {
                        if let Ok(mut app) = ctx.app.try_borrow_mut() {
                            app.delete_workspace_by_id(workspace_id);
                            app.take_deferred_ops()
                        } else {
                            Vec::new()
                        }
                    });
                    if let Some(nops) = next_ops {
                        exec_deferred_ops(hwnd, url_edit, popup_host, nops);
                    }
                }
            }
            DeferredWinOp::OpenDownloadConfirmed {
                path,
                warn_dangerous,
            } => {
                if warn_dangerous {
                    let (theme, dpi, anims) = dialog_context(hwnd);
                    let msg = format!(
                        "Bu dosya çalıştırılabilir bir program veya betik olabilir:\n\n{path}\n\nYalnızca güvendiğiniz kaynaklardan indirilen dosyaları açın. Açmak istiyor musunuz?"
                    );
                    let confirmed = show_tracked_modal_dialog(
                        hwnd,
                        &DialogSpec {
                            title: "Güvenlik Uyarısı",
                            message: &msg,
                            tone: DialogTone::Danger,
                            primary_label: "Yine de Aç",
                            secondary_label: Some("İptal"),
                            default_secondary: true,
                            checkbox_label: None,
                            animations_enabled: anims,
                        },
                        theme,
                        dpi,
                    )
                    .confirmed;
                    if !confirmed {
                        continue;
                    }
                }
                let _ = shell_open_path(&path);
            }
            DeferredWinOp::OpenScreenshotFile(path) => {
                let ok = is_screenshot_png_path(&path) && shell_open_path(&path);
                if !ok {
                    let next_ops = with_ctx(hwnd, |ctx| {
                        if let Ok(mut app) = ctx.app.try_borrow_mut() {
                            app.show_toast("Ekran görüntüsü açılamadı.");
                            app.take_deferred_ops()
                        } else {
                            Vec::new()
                        }
                    });
                    if let Some(nops) = next_ops {
                        exec_deferred_ops(hwnd, url_edit, popup_host, nops);
                    }
                }
            }
            DeferredWinOp::RevealScreenshotFile(path) => {
                let ok = is_screenshot_png_path(&path) && shell_reveal_in_explorer(&path);
                if !ok {
                    let next_ops = with_ctx(hwnd, |ctx| {
                        if let Ok(mut app) = ctx.app.try_borrow_mut() {
                            app.show_toast("Ekran görüntüsü klasörü açılamadı.");
                            app.take_deferred_ops()
                        } else {
                            Vec::new()
                        }
                    });
                    if let Some(nops) = next_ops {
                        exec_deferred_ops(hwnd, url_edit, popup_host, nops);
                    }
                }
            }
            DeferredWinOp::CopyScreenshotImage(path) => {
                let worker_args = with_ctx(hwnd, |ctx| {
                    let app = ctx.app.try_borrow().ok()?;
                    Some((
                        app.bg_job_tx.clone(),
                        Arc::clone(&app.window_alive),
                        app.hwnd.0 as isize,
                    ))
                })
                .flatten();
                if let Some((tx, alive, raw_hwnd)) = worker_args {
                    std::thread::spawn(move || {
                        let res = decode_png_file_to_cf_dib(&path);
                        let _ = tx.send(AsyncBgJobResult::ScreenshotDibReady(res));
                        if alive.load(Ordering::Acquire) {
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
                }
            }
            DeferredWinOp::OpenDefaultAppsSettings => {
                open_default_apps_settings();
            }
            DeferredWinOp::ShowMessageBox {
                title,
                text,
                is_error,
            } => {
                show_tracked_message_box(hwnd, &title, &text, is_error);
            }
            DeferredWinOp::PickDownloadDir { reopen_drawer } => {
                let picked_dir = {
                    let _modal = ModalDepthGuard::enter(hwnd);
                    passwords::pick_folder_dialog(hwnd.0 as isize, "İndirme Klasörü Seç")
                };
                if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
                    return;
                }
                if let Some(dir) = picked_dir {
                    let reopen = with_ctx(hwnd, |ctx| {
                        let Ok(mut app) = ctx.app.try_borrow_mut() else {
                            return None;
                        };
                        let dir_str = dir.to_string_lossy().to_string();
                        app.settings.download_dir = Some(dir_str.clone());
                        app.webview.set_download_dir(Some(dir));
                        app.save_settings_if_normal();
                        app.patch_open_settings_tabs(serde_json::json!({
                            "download_dir": dir_str,
                        }));
                        if !reopen_drawer {
                            return None;
                        }
                        let anchor = app.settings_anchor_screen_rect();
                        let kind = PopupKind::SettingsDrawer(SettingsCategory::Updates);
                        let data = app.build_popover_data(None, Vec::new(), false, false);
                        let theme_id = app.settings.theme;
                        let dpi = app.dpi_scale;
                        app.set_last_popover_kind(Some(kind.clone()));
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
            DeferredWinOp::SetPopupAnimationsEnabled(enabled) => {
                popup_host.set_animations_enabled(enabled);
            }
            DeferredWinOp::UrlBarEditOp(cmd) => unsafe {
                if IsWindow(Some(url_edit)).as_bool() {
                    let _ = SetFocus(Some(url_edit));
                    match cmd {
                        UrlBarEditCommand::Cut => {
                            let _ = SendMessageW(url_edit, WM_CUT, Some(WPARAM(0)), Some(LPARAM(0)));
                        }
                        UrlBarEditCommand::Copy => {
                            let _ = SendMessageW(url_edit, WM_COPY, Some(WPARAM(0)), Some(LPARAM(0)));
                        }
                        UrlBarEditCommand::Paste => {
                            let _ = SendMessageW(url_edit, WM_PASTE, Some(WPARAM(0)), Some(LPARAM(0)));
                        }
                        UrlBarEditCommand::SelectAll => {
                            let _ = SendMessageW(
                                url_edit,
                                EM_SETSEL,
                                Some(WPARAM(0)),
                                Some(LPARAM(-1)),
                            );
                        }
                    }
                    if with_ctx(hwnd, |ctx| ctx.glass_active.get()).unwrap_or(false) {
                        let _ = InvalidateRect(Some(url_edit), None, false);
                    }
                }
            },
            DeferredWinOp::DestroyMainWindow => unsafe {
                let _ = DestroyWindow(hwnd);
            },
        }
    }
}

/// Returns `true` when `WM_SIZE` is a `WS_POPUP` system broadcast (`SIZE_MAXHIDE` / `SIZE_MAXSHOW`)
/// triggered by *another* window maximizing/restoring on the desktop, which arrives with `(0, 0)`
/// and must be ignored completely.
pub(crate) fn is_ignored_wm_size(size_type: u32) -> bool {
    size_type == SIZE_MAXHIDE || size_type == SIZE_MAXSHOW
}

/// Returns `true` when a `WM_SIZE` notification represents a minimized or zero-area window
/// whose layout and WebView2 controller bounds must NOT be overwritten with `(0, 0)`.
pub(crate) fn is_minimized_wm_size(size_type: u32, is_iconic: bool, w: i32, h: i32) -> bool {
    if is_ignored_wm_size(size_type) {
        return false;
    }
    size_type == SIZE_MINIMIZED || is_iconic || w <= 0 || h <= 0
}

fn schedule_window_state_sync(hwnd: HWND, ctx: &WindowContext) {
    if !ctx.shutting_down.get() && !ctx.window_state_sync_pending.replace(true) {
        unsafe {
            if PostMessageW(Some(hwnd), WM_APP_SYNC_WINDOW_STATE, WPARAM(0), LPARAM(0)).is_err() {
                ctx.window_state_sync_pending.set(false);
            }
        }
    }
}

fn schedule_deferred_repaint(hwnd: HWND, ctx: &WindowContext) {
    if !ctx.shutting_down.get() && !ctx.repaint_deferred.replace(true) {
        unsafe {
            if PostMessageW(Some(hwnd), WM_APP_DEFERRED_REPAINT, WPARAM(0), LPARAM(0)).is_err() {
                ctx.repaint_deferred.set(false);
            }
        }
    }
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg != 0 && msg == prepare_update_close_msg_id() {
        let _ = with_ctx(hwnd, |ctx| {
            if let Ok(mut app) = ctx.app.try_borrow_mut() {
                app.updating_shutdown = true;
                if wparam.0 == 1 && !app.is_private && !app.is_secondary_window {
                    app.settings.restore_once_after_update = true;
                }
            }
        });
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        return LRESULT(0);
    }
    if msg != 0 && msg == tab_drag_hover_msg_id() {
        let hovering = wparam.0 != 0;
        if let Some(ops) = with_ctx(hwnd, |ctx| {
            if ctx.shutting_down.get() {
                return Vec::new();
            }
            if let Ok(mut app) = ctx.app.try_borrow_mut() {
                if app.external_tab_drag_hover != hovering {
                    app.external_tab_drag_hover = hovering;
                    app.invalidate();
                }
                if hovering {
                    app.deferred_ops
                        .push(DeferredWinOp::ArmExternalDropExpiryTimer);
                } else {
                    app.deferred_ops
                        .push(DeferredWinOp::CancelExternalDropExpiryTimer);
                }
                app.take_deferred_ops()
            } else {
                Vec::new()
            }
        }) {
            run_deferred_ops(hwnd, ops);
        }
        return LRESULT(0);
    }
    if matches!(
        msg,
        WM_TIMER
            | WM_LBUTTONDOWN
            | WM_RBUTTONUP
            | WM_MBUTTONDOWN
            | WM_KEYDOWN
            | WM_SYSKEYDOWN
            | WM_COMMAND
            | WM_COPYDATA
    ) && with_ctx(hwnd, |ctx| ctx.shutting_down.get()).unwrap_or(false)
    {
        return LRESULT(0);
    }
    match msg {
        WM_NCACTIVATE => {
            if IsIconic(hwnd).as_bool() {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            } else {
                LRESULT(1)
            }
        }
        WM_NCPAINT => LRESULT(0),
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE => {
            invalidate_autohide_taskbar_cache();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCCALCSIZE => {
            if wparam.0 != 0 {
                let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
                let is_fs = with_ctx(hwnd, |ctx| ctx.fullscreen_flag.get()).unwrap_or(false);
                if !is_fs && IsZoomed(hwnd).as_bool() {
                    let (mut rc, monitor) = monitor_work_and_full_rects(hwnd);
                    adjust_maximized_rect_for_autohide_taskbar(&mut rc, monitor);
                    params.rgrc[0] = rc;
                }
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(lparam.0 as *mut MINMAXINFO);
            let dpi = with_ctx(hwnd, |ctx| ctx.dpi_scale.get()).unwrap_or(1.0);
            info.ptMinTrackSize.x = scale_px(MIN_WIN_WIDTH_LOGICAL, dpi);
            info.ptMinTrackSize.y = scale_px(MIN_WIN_HEIGHT_LOGICAL, dpi);
            let is_fs = with_ctx(hwnd, |ctx| ctx.fullscreen_flag.get()).unwrap_or(false);
            if !is_fs {
                let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(mon, &mut mi).as_bool() {
                    let mut work = mi.rcWork;
                    adjust_maximized_rect_for_autohide_taskbar(&mut work, mi.rcMonitor);
                    info.ptMaxPosition.x = work.left - mi.rcMonitor.left;
                    info.ptMaxPosition.y = work.top - mi.rcMonitor.top;
                    info.ptMaxSize.x = (work.right - work.left).max(1);
                    info.ptMaxSize.y = (work.bottom - work.top).max(1);
                }
            }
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
                    HitTarget::WinMax => HTMAXBUTTON as isize,
                    _ => HTCLIENT as isize,
                }
            });
            LRESULT(hit.unwrap_or(HTCLIENT as isize))
        }
        WM_NCMOUSEMOVE => {
            if wparam.0 as i32 == HTMAXBUTTON as i32 {
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        if !app.tracking_nc_mouse_leave {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_NONCLIENT | TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            if TrackMouseEvent(&mut tme).is_ok() {
                                app.tracking_nc_mouse_leave = true;
                            }
                        }
                        if app.hovered_target != HitTarget::WinMax {
                            let prev = app.hovered_target;
                            app.hovered_target = HitTarget::WinMax;
                            if app.popup_animations_enabled() {
                                app.motion.hover_alpha.snap(0.15);
                                app.motion
                                    .hover_alpha
                                    .set_target(1.0, ChromeMotionState::HOVER_DURATION_SECS);
                                app.ensure_anim_timer();
                            } else {
                                app.motion.hover_alpha.snap(1.0);
                            }
                            app.invalidate_for_hit_target(prev);
                            app.invalidate_for_hit_target(HitTarget::WinMax);
                        }
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
            } else {
                let _ = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        if app.hovered_target == HitTarget::WinMax {
                            app.hovered_target = HitTarget::None;
                            app.motion.hover_alpha.snap(1.0);
                            app.invalidate_for_hit_target(HitTarget::WinMax);
                        }
                    }
                });
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCMOUSELEAVE => {
            let _ = with_ctx(hwnd, |ctx| {
                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                    app.tracking_nc_mouse_leave = false;
                    app.win_max_pressed = false;
                    if app.hovered_target == HitTarget::WinMax {
                        app.hovered_target = HitTarget::None;
                        app.motion.hover_alpha.snap(1.0);
                        app.invalidate();
                    }
                }
            });
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCLBUTTONDOWN => {
            if wparam.0 as i32 == HTMAXBUTTON as i32 {
                let _ = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.win_max_pressed = true;
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCLBUTTONUP => {
            if wparam.0 as i32 == HTMAXBUTTON as i32 {
                let should_toggle = with_ctx(hwnd, |ctx| {
                    ctx.app
                        .try_borrow_mut()
                        .ok()
                        .map(|mut app| std::mem::replace(&mut app.win_max_pressed, false))
                        .unwrap_or(false)
                })
                .unwrap_or(false);
                if should_toggle {
                    let cmd = if IsZoomed(hwnd).as_bool() {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    };
                    let _ = ShowWindow(hwnd, cmd);
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_SETCURSOR => {
            let hit_code = (lparam.0 & 0xFFFF) as u32;
            if hit_code == HTMAXBUTTON {
                if let Ok(cursor) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(Some(cursor));
                }
                return LRESULT(1);
            }
            if hit_code == HTCLIENT {
                let cursor_id = with_ctx(hwnd, |ctx| {
                    let Ok(app) = ctx.app.try_borrow() else {
                        return IDC_ARROW;
                    };
                    if app
                        .tab_drag
                        .as_ref()
                        .is_some_and(|d| d.active && d.merge_target_hwnd.is_some())
                    {
                        IDC_HAND
                    } else if app.tab_drag.as_ref().is_some_and(|d| d.active && d.detach_ready) {
                        IDC_SIZEALL
                    } else if app.dragging_split || app.hovered_target == HitTarget::SplitDivider {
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
                            | HitTarget::UrlSecurity
                            | HitTarget::UrlReader
                            | HitTarget::UrlBookmark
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
                            | HitTarget::TabGroupHeader(_)
                            | HitTarget::ZoomPill
                            | HitTarget::Downloads
                            | HitTarget::MediaHub
                            | HitTarget::GameMode
                            | HitTarget::SplitHeaderLeft
                            | HitTarget::SplitHeaderRight
                            | HitTarget::SplitCloseLeft
                            | HitTarget::SplitCloseRight
                            | HitTarget::SplitSwap
                            | HitTarget::NewTab
                            | HitTarget::Workspace(_)
                            | HitTarget::Settings
                            | HitTarget::BookmarkBarItem(_)
                            | HitTarget::BookmarkBarOverflow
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
                    if !app.is_minimized {
                        app.paint(hdc, ps.rcPaint);
                    }
                } else if !IsIconic(hwnd).as_bool() {
                    schedule_deferred_repaint(hwnd, ctx);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_SIZE => {
            let size_type = wparam.0 as u32;
            if is_ignored_wm_size(size_type) {
                return LRESULT(0);
            }
            let w = (lparam.0 & 0xFFFF) as u16 as i32;
            let h = ((lparam.0 >> 16) & 0xFFFF) as u16 as i32;
            let iconic = IsIconic(hwnd).as_bool();
            if is_minimized_wm_size(size_type, iconic, w, h) {
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.enter_minimized_state();
                        app.take_deferred_ops()
                    } else {
                        schedule_window_state_sync(hwnd, ctx);
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                return LRESULT(0);
            }
            let is_max = IsZoomed(hwnd).as_bool();
            let repo_info = with_ctx(hwnd, |ctx| {
                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                    let was_minimized = app.is_minimized;
                    if was_minimized {
                        app.restore_from_minimized(w, h, is_max);
                    } else {
                        app.client_w = w;
                        app.client_h = h;
                        if is_max != app.was_maximized {
                            app.was_maximized = is_max;
                            app.apply_dwm_attributes();
                        }
                        let keep_open = matches!(
                            app.last_popover_kind,
                            Some(
                                PopupKind::SettingsDrawer(_)
                                    | PopupKind::CommandPalette
                                    | PopupKind::TabSearch { .. }
                            )
                        );
                        if !keep_open && app.popup_open_flag.get() {
                            app.set_last_popover_kind(None);
                            app.deferred_ops.push(DeferredWinOp::HidePopover);
                        }
                        app.pending_hover = None;
                        app.hovered_preview_tab = None;
                        app.hovered_tooltip_target = HitTarget::None;
                        app.deferred_ops.push(DeferredWinOp::CancelHoverTimerAndHide);
                        app.sync_layout_and_views();
                        let scroll_snap = app.tab_scroll_offset as f32;
                        app.motion.tab_scroll.snap(scroll_snap);
                        app.sync_active_tab_indicator_target(false);
                        app.sync_status_pill();
                        app.invalidate();
                    }
                    ctx.fullscreen_flag.set(app.is_fullscreen());
                    let ops = app.take_deferred_ops();
                    let sa = app.settings_anchor_screen_rect();
                    app.last_settings_anchor = sa;
                    let pa = app.command_palette_anchor_screen_rect();
                    let vp = client_rect_to_screen(hwnd, app.focused_webview_rect());
                    Some((ops, sa, pa, vp, app.settings.theme, app.dpi_scale))
                } else {
                    schedule_window_state_sync(hwnd, ctx);
                    None
                }
            })
            .flatten();
            if let Some((ops, sa, pa, vp, tid, dpi)) = repo_info {
                run_deferred_ops(hwnd, ops);
                let _ = with_ctx(hwnd, |ctx| {
                    ctx.popup_host
                        .reposition_if_open(sa, pa, vp, theme_by_id(tid), dpi);
                });
            }
            LRESULT(0)
        }
        WM_MOVE => {
            if IsIconic(hwnd).as_bool() {
                return LRESULT(0);
            }
            let repo_info = with_ctx(hwnd, |ctx| {
                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                    if app.is_minimized {
                        return None;
                    }
                    app.webview.notify_parent_window_position_changed();
                    let keep_open = matches!(
                        app.last_popover_kind,
                        Some(
                            PopupKind::SettingsDrawer(_)
                                | PopupKind::CommandPalette
                                | PopupKind::TabSearch { .. }
                        )
                    );
                    if !keep_open && app.popup_open_flag.get() {
                        app.set_last_popover_kind(None);
                        app.deferred_ops.push(DeferredWinOp::HidePopover);
                    }
                    app.pending_hover = None;
                    app.hovered_preview_tab = None;
                    app.deferred_ops.push(DeferredWinOp::CancelHoverTimerAndHide);
                    app.sync_status_pill();
                    let ops = app.take_deferred_ops();
                    let sa = if !app.layout.settings_btn.is_empty() {
                        client_rect_to_screen(hwnd, app.layout.settings_btn)
                    } else if !app.layout.menu_btn.is_empty() {
                        client_rect_to_screen(hwnd, app.layout.menu_btn)
                    } else {
                        app.settings_anchor_screen_rect()
                    };
                    app.last_settings_anchor = sa;
                    let pa = app.command_palette_anchor_screen_rect();
                    let vp = client_rect_to_screen(hwnd, app.focused_webview_rect());
                    Some((ops, sa, pa, vp, app.settings.theme, app.dpi_scale))
                } else {
                    None
                }
            })
            .flatten();
            if let Some((ops, sa, pa, vp, tid, dpi)) = repo_info {
                run_deferred_ops(hwnd, ops);
                let _ = with_ctx(hwnd, |ctx| {
                    ctx.popup_host
                        .reposition_if_open(sa, pa, vp, theme_by_id(tid), dpi);
                });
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
                    app.domain_favicons.clear();
                    app.queue_bookmark_bar_favicon_decodes();
                    app.load_cached_favicons_for_active_workspace();
                    app.dismiss_popups();
                    app.sync_layout_and_views();
                    let scroll_snap = app.tab_scroll_offset as f32;
                    app.motion.tab_scroll.snap(scroll_snap);
                    app.sync_active_tab_indicator_target(false);
                    app.sync_status_pill();
                    app.invalidate();
                    app.take_deferred_ops()
                } else {
                    Vec::new()
                }
            }) {
                run_deferred_ops(hwnd, ops);
            }
            if !IsIconic(hwnd).as_bool() {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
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
                    let (suppressed, glass_active) = with_ctx(hwnd, |ctx| {
                        (ctx.suppress_en_change.get(), ctx.glass_active.get())
                    })
                    .unwrap_or((false, false));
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
                    if glass_active {
                        if let Some(url_edit) = with_ctx(hwnd, |ctx| ctx.url_edit) {
                            let _ = InvalidateRect(Some(url_edit), None, false);
                        }
                    }
                } else if notify_code == EN_KILLFOCUS {
                    if let Some(ops) = with_ctx(hwnd, |ctx| {
                        if let Ok(mut app) = ctx.app.try_borrow_mut() {
                            if matches!(
                                app.last_popover_kind,
                                Some(PopupKind::UrlBarContextMenu(_))
                            ) {
                                return Vec::new();
                            }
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
                let pending = ctx.pending_url_submit.borrow_mut().take();
                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                    app.submit_url_edit_with_text(pending);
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
                let shutting_down = ctx.shutting_down.get();
                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                    if shutting_down {
                        app.webview_wake_pending.store(false, Ordering::SeqCst);
                        app.webview.poll_internal();
                        return Vec::new();
                    }
                    app.drain_webview_events();
                    ctx.fullscreen_flag.set(app.is_fullscreen());
                    app.take_deferred_ops()
                } else {
                    if PostMessageW(Some(hwnd), WM_APP_WEBVIEW_WAKE, WPARAM(0), LPARAM(0)).is_err()
                    {
                        ctx.webview_wake_pending.store(false, Ordering::SeqCst);
                    }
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
        WM_APP_RAM_UPDATE => {
            if let Some(ops) = with_ctx(hwnd, |ctx| {
                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                    app.drain_ram_updates();
                    app.take_deferred_ops()
                } else {
                    Vec::new()
                }
            }) {
                run_deferred_ops(hwnd, ops);
            }
            LRESULT(0)
        }
        WM_APP_IMPORT_DONE => {
            if let Some(ops) = with_ctx(hwnd, |ctx| {
                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                    app.drain_csv_import();
                    app.take_deferred_ops()
                } else {
                    Vec::new()
                }
            }) {
                run_deferred_ops(hwnd, ops);
            }
            LRESULT(0)
        }
        WM_APP_CHROME_ALL_IMPORT_DONE => {
            if let Some(ops) = with_ctx(hwnd, |ctx| {
                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                    app.drain_chrome_all_import();
                    app.take_deferred_ops()
                } else {
                    let _ = PostMessageW(
                        Some(hwnd),
                        WM_APP_CHROME_ALL_IMPORT_DONE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                    Vec::new()
                }
            }) {
                run_deferred_ops(hwnd, ops);
            }
            LRESULT(0)
        }
        WM_APP_AUTO_NAV => {
            let delta = wparam.0 as isize;
            let _ = with_ctx(hwnd, |ctx| {
                ctx.popup_host.move_autocomplete_selection(delta);
            });
            LRESULT(0)
        }
        WM_APP_DEFERRED_REPAINT => {
            let should_invalidate = with_ctx(hwnd, |ctx| {
                ctx.repaint_deferred.set(false);
                !ctx.shutting_down.get() && !IsIconic(hwnd).as_bool()
            })
            .unwrap_or(false);
            if should_invalidate {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_APP_SYNC_WINDOW_STATE => {
            if let Some(ops) = with_ctx(hwnd, |ctx| {
                ctx.window_state_sync_pending.set(false);
                if ctx.shutting_down.get() {
                    return Vec::new();
                }
                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                    let changed = app.reconcile_minimized_state_from_hwnd();
                    if !changed && !IsIconic(hwnd).as_bool() && !app.is_minimized {
                        let mut rc = RECT::default();
                        if GetClientRect(hwnd, &mut rc).is_ok() {
                            let w = rc.right - rc.left;
                            let h = rc.bottom - rc.top;
                            let is_max = IsZoomed(hwnd).as_bool();
                            if w > 0 && h > 0 && (w != app.client_w || h != app.client_h || is_max != app.was_maximized) {
                                app.client_w = w;
                                app.client_h = h;
                                if is_max != app.was_maximized {
                                    app.was_maximized = is_max;
                                    app.apply_dwm_attributes();
                                }
                                app.sync_layout_and_views();
                                app.invalidate();
                            }
                        }
                    }
                    ctx.fullscreen_flag.set(app.is_fullscreen());
                    app.take_deferred_ops()
                } else {
                    schedule_window_state_sync(hwnd, ctx);
                    Vec::new()
                }
            }) {
                run_deferred_ops(hwnd, ops);
            }
            LRESULT(0)
        }
        WM_XBUTTONDOWN => {
            let btn = ((wparam.0 >> 16) & 0xFFFF) as u16;
            let action = match btn {
                XBUTTON1 => Some(BrowserAction::GoBack),
                XBUTTON2 => Some(BrowserAction::GoForward),
                _ => None,
            };
            if let Some(act) = action {
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.handle_action(act);
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_APPCOMMAND => {
            let cmd = ((lparam.0 >> 16) & 0x0FFF) as u32;
            let handled = match cmd {
                APPCOMMAND_BROWSER_BACKWARD => Some(BrowserAction::GoBack),
                APPCOMMAND_BROWSER_FORWARD => Some(BrowserAction::GoForward),
                APPCOMMAND_BROWSER_REFRESH => Some(BrowserAction::Reload),
                APPCOMMAND_BROWSER_HOME => Some(BrowserAction::GoHome),
                _ => None,
            };
            if cmd == APPCOMMAND_BROWSER_STOP {
                let _ = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        let focused = app.session.focused_tab_id();
                        app.webview.stop(focused);
                    }
                });
                return LRESULT(1);
            }
            if let Some(act) = handled {
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.handle_action(act);
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            let blocked = with_ctx(hwnd, |ctx| {
                ctx.shutting_down.get() || ctx.modal_depth.get() > 0
            })
            .unwrap_or(true);
            let mut urls = Vec::new();
            if !blocked {
                let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
                let limit = count.min(10);
                for idx in 0..limit {
                    let len = DragQueryFileW(hdrop, idx, None);
                    if len == 0 || len > 32_768 {
                        continue;
                    }
                    let mut buf = vec![0u16; (len as usize) + 1];
                    let copied = DragQueryFileW(hdrop, idx, Some(&mut buf));
                    if copied > 0 {
                        let os = OsString::from_wide(&buf[..copied as usize]);
                        let path = PathBuf::from(os);
                        if let Some(url) = resolve_dropped_path_to_url(&path) {
                            urls.push(url);
                        }
                    }
                }
            }
            DragFinish(hdrop);
            if !urls.is_empty() {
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
            }
            LRESULT(0)
        }
        WM_COPYDATA => {
            if lparam.0 != 0 {
                let cds = &*(lparam.0 as *const COPYDATASTRUCT);
                let len = cds.cbData as usize;
                if !cds.lpData.is_null() && len > 0 && len <= MAX_COPYDATA_BYTES {
                    let bytes = std::slice::from_raw_parts(cds.lpData as *const u8, len);
                    if let Some(payload) = decode_transferred_tab(cds.dwData, bytes) {
                        let accepted = with_ctx(hwnd, |ctx| {
                            if ctx.shutting_down.get() || ctx.modal_depth.get() > 0 {
                                return None;
                            }
                            if let Ok(mut app) = ctx.app.try_borrow_mut() {
                                if !can_accept_copydata(
                                    ctx.shutting_down.get(),
                                    ctx.modal_depth.get(),
                                    app.closing_after_merge,
                                    app.updating_shutdown,
                                ) {
                                    return None;
                                }
                                app.accept_merged_tab(payload);
                                Some(app.take_deferred_ops())
                            } else {
                                None
                            }
                        })
                        .flatten();
                        if let Some(ops) = accepted {
                            run_deferred_ops(hwnd, ops);
                            if IsIconic(hwnd).as_bool() {
                                let _ = ShowWindow(hwnd, SW_RESTORE);
                            }
                            let _ = SetForegroundWindow(hwnd);
                            return LRESULT(1);
                        }
                        return LRESULT(0);
                    }
                    if let Some(urls) = decode_copydata_urls(cds.dwData, bytes) {
                        let accepted = with_ctx(hwnd, |ctx| {
                            if ctx.shutting_down.get() || ctx.modal_depth.get() > 0 {
                                return None;
                            }
                            if let Ok(mut app) = ctx.app.try_borrow_mut() {
                                if !can_accept_copydata(
                                    ctx.shutting_down.get(),
                                    ctx.modal_depth.get(),
                                    app.closing_after_merge,
                                    app.updating_shutdown,
                                ) {
                                    return None;
                                }
                                for url in urls {
                                    app.open_new_tab(url);
                                }
                                Some(app.take_deferred_ops())
                            } else {
                                None
                            }
                        })
                        .flatten();
                        if let Some(ops) = accepted {
                            run_deferred_ops(hwnd, ops);
                            return LRESULT(1);
                        }
                        return LRESULT(0);
                    }
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_ID_MAINTENANCE {
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_maintenance_timer();
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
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
            } else if wparam.0 == TIMER_ID_CLIPBOARD_CLEAR {
                let _ = KillTimer(Some(hwnd), TIMER_ID_CLIPBOARD_CLEAR);
                let expected_hash = with_ctx(hwnd, |ctx| {
                    ctx.app
                        .try_borrow()
                        .ok()
                        .and_then(|app| app.last_copied_pw_sha256.clone())
                })
                .flatten();
                if let Some(hash) = expected_hash {
                    if let Some(expected_bytes) = decode_sha256_hex(&hash) {
                        match clear_clipboard_if_matches_sha256_checked(hwnd, &expected_bytes) {
                            ClipboardClearOutcome::Cleared | ClipboardClearOutcome::Changed => {
                                let _ = with_ctx(hwnd, |ctx| {
                                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                                        app.last_copied_pw_sha256 = None;
                                        app.clipboard_clear_retries = 0;
                                    }
                                });
                            }
                            ClipboardClearOutcome::Busy => {
                                let should_retry = with_ctx(hwnd, |ctx| {
                                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                                        if app.clipboard_clear_retries < 10 {
                                            app.clipboard_clear_retries += 1;
                                            true
                                        } else {
                                            app.last_copied_pw_sha256 = None;
                                            app.clipboard_clear_retries = 0;
                                            false
                                        }
                                    } else {
                                        false
                                    }
                                })
                                .unwrap_or(false);
                                if should_retry {
                                    SetTimer(Some(hwnd), TIMER_ID_CLIPBOARD_CLEAR, 1000, None);
                                }
                            }
                        }
                    } else {
                        let _ = with_ctx(hwnd, |ctx| {
                            if let Ok(mut app) = ctx.app.try_borrow_mut() {
                                app.last_copied_pw_sha256 = None;
                                app.clipboard_clear_retries = 0;
                            }
                        });
                    }
                }
            } else if wparam.0 == TIMER_ID_TOAST_HIDE {
                let _ = KillTimer(Some(hwnd), TIMER_ID_TOAST_HIDE);
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.toast_status = None;
                        app.sync_status_pill();
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
            } else if wparam.0 == TIMER_ID_URL_AUTOCOMPLETE {
                let _ = KillTimer(Some(hwnd), TIMER_ID_URL_AUTOCOMPLETE);
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.run_debounced_url_autocomplete();
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
            } else if wparam.0 == TIMER_ID_SHIELD_THROTTLE {
                let _ = KillTimer(Some(hwnd), TIMER_ID_SHIELD_THROTTLE);
                let _ = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.shield_paint_pending = false;
                        app.last_shield_paint = Some(std::time::Instant::now());
                        app.invalidate_rect(app.layout.shield_btn);
                    }
                });
            } else if wparam.0 == TIMER_ID_SIDEBAR_HOVER_EXPAND {
                let _ = KillTimer(Some(hwnd), TIMER_ID_SIDEBAR_HOVER_EXPAND);
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_sidebar_hover_expand_timer();
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
            } else if wparam.0 == TIMER_ID_SIDEBAR_HOVER_COLLAPSE {
                let _ = KillTimer(Some(hwnd), TIMER_ID_SIDEBAR_HOVER_COLLAPSE);
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.on_sidebar_hover_collapse_timer();
                        app.take_deferred_ops()
                    } else {
                        Vec::new()
                    }
                }) {
                    run_deferred_ops(hwnd, ops);
                }
            } else if wparam.0 == TIMER_ID_TAB_SWITCHER_CTRL
                && GetAsyncKeyState(VK_CONTROL.0 as i32) >= 0
            {
                let _ = KillTimer(Some(hwnd), TIMER_ID_TAB_SWITCHER_CTRL);
                let committed = with_ctx(hwnd, |ctx| {
                    let target_tab = ctx.popup_host.current_tab_switcher_tab_id();
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        if app.commit_tab_switcher(target_tab) {
                            return Some(app.take_deferred_ops());
                        }
                    }
                    None
                })
                .flatten();
                if let Some(ops) = committed {
                    run_deferred_ops(hwnd, ops);
                }
            } else if wparam.0 == TIMER_ID_EXTERNAL_DROP_EXPIRY {
                let _ = KillTimer(Some(hwnd), TIMER_ID_EXTERNAL_DROP_EXPIRY);
                let _ = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        if app.external_tab_drag_hover {
                            app.external_tab_drag_hover = false;
                            app.invalidate();
                        }
                    }
                });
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
        WM_LBUTTONUP | WM_CAPTURECHANGED | WM_CANCELMODE => {
            let canceled = msg != WM_LBUTTONUP;
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let ops = with_ctx(hwnd, |ctx| {
                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                    app.win_max_pressed = false;
                    app.on_left_button_up(x, y, canceled);
                    app.take_deferred_ops()
                } else {
                    Vec::new()
                }
            })
            .unwrap_or_default();
            run_deferred_ops(hwnd, ops);
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                let next_hwnd = HWND(lparam.0 as *mut _);
                let is_popover = with_ctx(hwnd, |ctx| {
                    let pr = ctx.popup_host.popover_hwnd_raw();
                    pr != 0 && next_hwnd.0 as isize == pr
                })
                .unwrap_or(false);
                if !is_popover {
                    if let Some(ops) = with_ctx(hwnd, |ctx| {
                        if let Ok(mut app) = ctx.app.try_borrow_mut() {
                            if app.cancel_tab_switcher_if_open() {
                                return app.take_deferred_ops();
                            }
                        }
                        Vec::new()
                    }) {
                        run_deferred_ops(hwnd, ops);
                    }
                }
            } else if !IsIconic(hwnd).as_bool() {
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        if app.reconcile_minimized_state_from_hwnd() {
                            ctx.fullscreen_flag.set(app.is_fullscreen());
                            return app.take_deferred_ops();
                        }
                    } else {
                        schedule_window_state_sync(hwnd, ctx);
                    }
                    Vec::new()
                }) {
                    run_deferred_ops(hwnd, ops);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KILLFOCUS => {
            let next_hwnd = HWND(wparam.0 as *mut _);
            let is_owned_popup = with_ctx(hwnd, |ctx| {
                let pr = ctx.popup_host.popover_hwnd_raw();
                pr != 0
                    && (next_hwnd.0 as isize == pr
                        || IsChild(HWND(pr as *mut _), next_hwnd).as_bool())
            })
            .unwrap_or(false);
            if !is_owned_popup {
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        if app.cancel_tab_switcher_if_open() {
                            return app.take_deferred_ops();
                        }
                    }
                    Vec::new()
                }) {
                    run_deferred_ops(hwnd, ops);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_ACTIVATEAPP => {
            if wparam.0 == 0 {
                let _ = KillTimer(Some(hwnd), TIMER_ID_HOVER_PREVIEW);
                let _ = KillTimer(Some(hwnd), TIMER_ID_SIDEBAR_HOVER_EXPAND);
                let _ = KillTimer(Some(hwnd), TIMER_ID_TAB_SWITCHER_CTRL);
                let hide_pop = with_ctx(hwnd, |ctx| {
                    let was_pop = if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.pending_hover = None;
                        app.hovered_preview_tab = None;
                        app.sidebar_hover_pending_expand = false;
                        app.win_max_pressed = false;
                        app.confirm_clear_passwords_until = None;
                        if matches!(
                            app.last_popover_kind,
                            Some(PopupKind::Autocomplete | PopupKind::TabSwitcher { .. })
                        ) {
                            app.set_last_popover_kind(None);
                            true
                        } else {
                            if !app.popup_open_flag.get() {
                                app.set_last_popover_kind(None);
                            }
                            false
                        }
                    } else {
                        false
                    };
                    ctx.popup_host.hide_hover_preview();
                    ctx.popup_host.hide_status_pill();
                    was_pop
                })
                .unwrap_or(false);
                if hide_pop {
                    let _ = with_ctx(hwnd, |ctx| {
                        ctx.popup_host.hide_popover();
                    });
                }
            } else if !IsIconic(hwnd).as_bool() {
                // Belt-and-suspenders recovery when reactivating from taskbar / Alt+Tab /
                // virtual desktop switch so WebView2 compositor never remains paused.
                if let Some(ops) = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        if app.reconcile_minimized_state_from_hwnd() {
                            ctx.fullscreen_flag.set(app.is_fullscreen());
                            return app.take_deferred_ops();
                        }
                        app.webview.notify_parent_window_position_changed();
                    } else {
                        schedule_window_state_sync(hwnd, ctx);
                    }
                    Vec::new()
                }) {
                    run_deferred_ops(hwnd, ops);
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
        WM_MOUSEHWHEEL => {
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if let Some(ops) = with_ctx(hwnd, |ctx| {
                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                    app.on_mouse_hwheel(sx, sy, delta);
                    app.take_deferred_ops()
                } else {
                    Vec::new()
                }
            }) {
                run_deferred_ops(hwnd, ops);
            }
            LRESULT(0)
        }
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                let _ = with_ctx(hwnd, |ctx| ctx.shutting_down.set(true));
                let clear_done_flag = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        if should_clear_history_on_exit(
                            app.is_private,
                            app.is_secondary_window,
                            app.settings.clear_history_on_exit,
                            app.closing_after_merge,
                        ) {
                            if let Some(ref db) = app.db {
                                let _ = db.clear_history();
                            }
                            app.clear_disk_caches_best_effort();
                            let done = Arc::new(AtomicBool::new(false));
                            let started = app.webview.clear_browsing_data_with_completion(
                                false,
                                false,
                                true,
                                Some(Arc::clone(&done)),
                            );
                            if started {
                                return Some(done);
                            }
                        }
                    }
                    None
                })
                .flatten();
                if let Some(done) = clear_done_flag {
                    let deadline =
                        std::time::Instant::now() + std::time::Duration::from_millis(900);
                    let mut pump_msg = MSG::default();
                    let mut quit_code: Option<i32> = None;
                    'wait_end: while !done.load(Ordering::Acquire)
                        && std::time::Instant::now() < deadline
                    {
                        while PeekMessageW(&mut pump_msg, None, 0, 0, PM_REMOVE).as_bool() {
                            if pump_msg.message == WM_QUIT {
                                quit_code = Some(pump_msg.wParam.0 as i32);
                                break 'wait_end;
                            }
                            let _ = TranslateMessage(&pump_msg);
                            DispatchMessageW(&pump_msg);
                        }
                        if !done.load(Ordering::Acquire) {
                            std::thread::sleep(std::time::Duration::from_millis(10));
                        }
                    }
                    if let Some(code) = quit_code {
                        PostQuitMessage(code);
                    }
                }
                let _ = with_ctx(hwnd, |ctx| {
                    if let Ok(mut app) = ctx.app.try_borrow_mut() {
                        app.save_state_sync_on_exit();
                        app.shutdown_resources();
                    }
                });
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let skip_close = with_ctx(hwnd, |ctx| {
                if ctx.close_confirm_open.get() || ctx.shutting_down.get() {
                    return true;
                }
                if ctx.modal_depth.get() > 0 {
                    let is_update = ctx
                        .app
                        .try_borrow()
                        .map(|app| app.updating_shutdown)
                        .unwrap_or(false);
                    if is_update {
                        ctx.pending_update_close.set(true);
                    }
                    return true;
                }
                false
            })
            .unwrap_or(false);
            if skip_close {
                return LRESULT(0);
            }
            let close_info = with_ctx(hwnd, |ctx| {
                ctx.app
                    .try_borrow()
                    .map(|app| {
                        let total_tabs = count_meaningful_open_tabs(&app.session);
                        let has_active_dl = app.download_rows.values().any(|d| d.in_progress);
                        (
                            total_tabs,
                            has_active_dl,
                            app.settings.confirm_close_multiple_tabs,
                            app.updating_shutdown || app.closing_after_merge,
                        )
                    })
                    .unwrap_or((1, false, true, false))
            })
            .unwrap_or((1, false, true, false));
            if let Some((title, text)) =
                build_close_confirm_prompt(close_info.0, close_info.1, close_info.2, close_info.3)
            {
                let (theme, dpi, anims) = dialog_context(hwnd);
                let is_multi_tab_only = !close_info.1 && close_info.2 && close_info.0 > 1;
                let _ = with_ctx(hwnd, |ctx| ctx.close_confirm_open.set(true));
                let res = show_tracked_modal_dialog(
                    hwnd,
                    &DialogSpec {
                        title,
                        message: &text,
                        tone: DialogTone::Warning,
                        primary_label: "Kapat",
                        secondary_label: Some("İptal"),
                        default_secondary: true,
                        checkbox_label: is_multi_tab_only
                            .then_some("Çoklu sekme uyarısını bir daha gösterme"),
                        animations_enabled: anims,
                    },
                    theme,
                    dpi,
                );
                let _ = with_ctx(hwnd, |ctx| ctx.close_confirm_open.set(false));
                if !res.confirmed {
                    return LRESULT(0);
                }
                if is_multi_tab_only && res.checkbox_checked {
                    let _ = with_ctx(hwnd, |ctx| {
                        if let Ok(mut app) = ctx.app.try_borrow_mut() {
                            if !app.is_private {
                                app.settings.confirm_close_multiple_tabs = false;
                                app.save_settings_if_normal();
                            }
                        }
                    });
                }
            }
            let _ = with_ctx(hwnd, |ctx| ctx.shutting_down.set(true));
            let clear_done_flag = with_ctx(hwnd, |ctx| {
                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                    if should_clear_history_on_exit(
                        app.is_private,
                        app.is_secondary_window,
                        app.settings.clear_history_on_exit,
                        app.closing_after_merge,
                    ) {
                        if let Some(ref db) = app.db {
                            let _ = db.clear_history();
                        }
                        app.clear_disk_caches_best_effort();
                        let done = Arc::new(AtomicBool::new(false));
                        let started = app.webview.clear_browsing_data_with_completion(
                            false,
                            false,
                            true,
                            Some(Arc::clone(&done)),
                        );
                        if started {
                            return Some(done);
                        }
                    }
                }
                None
            })
            .flatten();
            if let Some(done) = clear_done_flag {
                let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1500);
                let mut pump_msg = MSG::default();
                let mut quit_code: Option<i32> = None;
                'wait: while !done.load(Ordering::Acquire)
                    && std::time::Instant::now() < deadline
                {
                    while PeekMessageW(&mut pump_msg, None, 0, 0, PM_REMOVE).as_bool() {
                        if pump_msg.message == WM_QUIT {
                            quit_code = Some(pump_msg.wParam.0 as i32);
                            break 'wait;
                        }
                        let _ = TranslateMessage(&pump_msg);
                        DispatchMessageW(&pump_msg);
                    }
                    if !done.load(Ordering::Acquire) {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                }
                if let Some(code) = quit_code {
                    PostQuitMessage(code);
                }
            }
            if let Some(ops) = with_ctx(hwnd, |ctx| {
                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                    app.save_state_sync_on_exit();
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
        WM_PAINT => {
            let glass_active =
                with_ctx(main_hwnd, |ctx| ctx.glass_active.get()).unwrap_or(false);
            if !glass_active {
                return DefSubclassProc(hwnd, msg, wparam, lparam);
            }
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w = rc.right - rc.left;
            let h = rc.bottom - rc.top;
            if w <= 0 || h <= 0 {
                return DefSubclassProc(hwnd, msg, wparam, lparam);
            }
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let painted = with_ctx(main_hwnd, |ctx| {
                ctx.edit_style.with_scratch_dib(hdc, w, h, |mem_dc, bits| {
                    let _ = DefSubclassProc(
                        hwnd,
                        WM_PRINTCLIENT,
                        WPARAM(mem_dc.0 as usize),
                        LPARAM((PRF_CLIENT | PRF_ERASEBKGND) as isize),
                    );
                    let _ = GdiFlush();
                    if let Some(byte_len) = (w as usize)
                        .checked_mul(h as usize)
                        .and_then(|px| px.checked_mul(4))
                    {
                        let buf = std::slice::from_raw_parts_mut(bits, byte_len);
                        for px in buf.as_chunks_mut::<4>().0 {
                            px[3] = 0xFF;
                        }
                    }
                    let _ = BitBlt(hdc, 0, 0, w, h, Some(mem_dc), 0, 0, SRCCOPY);
                })
            })
            .unwrap_or(false);
            if !painted {
                let _ = DefSubclassProc(
                    hwnd,
                    WM_PRINTCLIENT,
                    WPARAM(hdc.0 as usize),
                    LPARAM((PRF_CLIENT | PRF_ERASEBKGND) as isize),
                );
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wparam.0 as u16;
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let alt = GetKeyState(VK_MENU.0 as i32) < 0;
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            if msg == WM_SYSKEYDOWN && vk != 0x0D {
                return DefSubclassProc(hwnd, msg, wparam, lparam);
            }
            if (vk == 0x26 || vk == 0x28) && !ctrl && !alt && !shift {
                let is_auto = with_ctx(main_hwnd, |ctx| {
                    matches!(
                        ctx.popup_host.current_popover_kind(),
                        Some(PopupKind::Autocomplete)
                    )
                })
                .unwrap_or(false);
                if is_auto {
                    let delta: isize = if vk == 0x26 { -1 } else { 1 };
                    let _ = PostMessageW(
                        Some(main_hwnd),
                        WM_APP_AUTO_NAV,
                        WPARAM(delta as usize),
                        LPARAM(0),
                    );
                    return LRESULT(0);
                }
            }
            if vk == 0x0D {
                let auto_action = with_ctx(main_hwnd, |ctx| {
                    ctx.popup_host.take_selected_autocomplete_action()
                })
                .flatten();
                if let Some(action) = auto_action {
                    let ops = with_ctx(main_hwnd, |ctx| {
                        if let Ok(mut app) = ctx.app.try_borrow_mut() {
                            if alt {
                                app.open_autocomplete_action_in_new_tab(action);
                            } else {
                                app.handle_popup_action(action);
                            }
                            app.take_deferred_ops()
                        } else {
                            Vec::new()
                        }
                    });
                    if let Some(ops) = ops {
                        run_deferred_ops(main_hwnd, ops);
                    }
                    return LRESULT(0);
                }
                // VK_RETURN: snapshot text & modifiers before EN_KILLFOCUS can clear/hide url_edit.
                let raw = read_window_text(hwnd);
                let _ = with_ctx(main_hwnd, |ctx| {
                    *ctx.pending_url_submit.borrow_mut() = Some((raw, ctrl, alt));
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
            if vk == 0x56 && ctrl && shift && !alt {
                // Ctrl+Shift+V: Paste-and-Go in the URL bar.
                if let Some(raw) = read_clipboard_unicode_text(hwnd) {
                    let sanitized = sanitize_url_bar_paste(&raw);
                    if !sanitized.is_empty() {
                        let wide = HSTRING::from(sanitized.as_str());
                        let _ = with_ctx(main_hwnd, |ctx| ctx.suppress_en_change.set(true));
                        let _ = SetWindowTextW(hwnd, &wide);
                        let _ = with_ctx(main_hwnd, |ctx| {
                            ctx.suppress_en_change.set(false);
                            *ctx.pending_url_submit.borrow_mut() = Some((sanitized, false, false));
                        });
                        let _ = PostMessageW(
                            Some(main_hwnd),
                            WM_APP_URL_SUBMIT,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                return LRESULT(0);
            }
            if vk == 0x41 && ctrl && !alt && !shift {
                let _ = SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                if with_ctx(main_hwnd, |ctx| ctx.glass_active.get()).unwrap_or(false) {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return LRESULT(0);
            }
            if vk == 0x08 && ctrl && !alt && !shift {
                delete_prev_word_in_edit(hwnd);
                if with_ctx(main_hwnd, |ctx| ctx.glass_active.get()).unwrap_or(false) {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return LRESULT(0);
            }
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            if with_ctx(main_hwnd, |ctx| ctx.glass_active.get()).unwrap_or(false) {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            res
        }
        WM_CONTEXTMENU => {
            let mut sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let mut sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if sx == -1 && sy == -1 {
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let mut pt = POINT {
                    x: (rc.right - rc.left) / 2,
                    y: rc.bottom,
                };
                let _ = windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut pt);
                sx = pt.x;
                sy = pt.y;
            }
            let mut sel_start: u32 = 0;
            let mut sel_end: u32 = 0;
            let _ = SendMessageW(
                hwnd,
                EM_GETSEL,
                Some(WPARAM(&mut sel_start as *mut u32 as usize)),
                Some(LPARAM(&mut sel_end as *mut u32 as isize)),
            );
            let text = read_window_text(hwnd);
            let has_selection = sel_end > sel_start;
            let has_text = !text.is_empty();
            let can_paste = read_clipboard_unicode_text(hwnd)
                .is_some_and(|raw| !sanitize_url_bar_paste(&raw).is_empty());
            let can_copy_clean = !text.trim().is_empty();
            if let Some(ops) = with_ctx(main_hwnd, |ctx| {
                if let Ok(mut app) = ctx.app.try_borrow_mut() {
                    app.open_url_bar_context_menu(
                        sx,
                        sy,
                        has_selection,
                        has_text,
                        can_paste,
                        can_copy_clean,
                    );
                    app.take_deferred_ops()
                } else {
                    Vec::new()
                }
            }) {
                run_deferred_ops(main_hwnd, ops);
            }
            LRESULT(0)
        }
        WM_PASTE => {
            if let Some(raw) = read_clipboard_unicode_text(hwnd) {
                let sanitized = sanitize_url_bar_paste(&raw);
                if !sanitized.is_empty() {
                    let wide = HSTRING::from(sanitized.as_str());
                    let _ = SendMessageW(
                        hwnd,
                        EM_REPLACESEL,
                        Some(WPARAM(1)),
                        Some(LPARAM(wide.as_ptr() as isize)),
                    );
                }
            }
            if with_ctx(main_hwnd, |ctx| ctx.glass_active.get()).unwrap_or(false) {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN
        | WM_LBUTTONUP
        | WM_LBUTTONDBLCLK
        | WM_CUT
        | WM_CLEAR
        | WM_UNDO
        | EM_SETSEL
        | WM_SETFOCUS => {
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            if with_ctx(main_hwnd, |ctx| ctx.glass_active.get()).unwrap_or(false) {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            res
        }
        WM_MOUSEMOVE => {
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            if (wparam.0 & MK_LBUTTON) != 0
                && with_ctx(main_hwnd, |ctx| ctx.glass_active.get()).unwrap_or(false)
            {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            res
        }
        WM_CHAR | WM_SYSCHAR => {
            // Suppress system ding beep for handled Enter, Alt+Enter, Escape, Ctrl+A, and Ctrl+Backspace keys.
            let ch = wparam.0 as u32;
            if ch == 0x0D || ch == 0x0A || ch == 0x1B || ch == 0x01 || ch == 0x7F {
                return LRESULT(0);
            }
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            if with_ctx(main_hwnd, |ctx| ctx.glass_active.get()).unwrap_or(false) {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            res
        }
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(hwnd, Some(url_edit_subclass_proc), uid_subclass);
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        _ => DefSubclassProc(hwnd, msg, wparam, lparam),
    }
}

