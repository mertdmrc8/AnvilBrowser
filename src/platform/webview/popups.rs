use std::sync::Arc;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Controller, ICoreWebView2_14, ICoreWebView2_4,
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, GetWindowLongPtrW, RegisterClassExW, SetWindowLongPtrW, CW_USEDEFAULT,
    GWLP_USERDATA, WINDOW_EX_STYLE, WM_CLOSE, WM_DESTROY, WM_NCDESTROY, WM_SIZE,
    WNDCLASSEXW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};
use windows_core::{w, BOOL, Interface};




use super::host::*;

pub(super) struct PopupEntry {
    pub(super) hwnd: HWND,
    pub(super) controller: ICoreWebView2Controller,
    pub(super) webview: ICoreWebView2,
    pub(super) close_token: i64,
    pub(super) web_resource_token: i64,
    pub(super) source_token: i64,
    pub(super) title_token: i64,
    pub(super) nav_starting_token: i64,
    pub(super) cert_error_token: Option<i64>,
    pub(super) process_failed_token: i64,
    pub(super) permission_token: i64,
    pub(super) download_token: Option<i64>,
    pub(super) new_window_token: i64,
}

pub(super) struct PopupWndState {
    pub(super) popup_id: u64,
    pub(super) queue: WeakQueue,
    pub(super) wake_ui: Arc<dyn Fn() + Send + Sync>,
}


pub(super) fn teardown_popup(popup: PopupEntry) {
    unsafe {
        let _ = popup.webview.remove_WindowCloseRequested(popup.close_token);
        let _ = popup
            .webview
            .remove_WebResourceRequested(popup.web_resource_token);
        let _ = popup.webview.remove_SourceChanged(popup.source_token);
        let _ = popup
            .webview
            .remove_DocumentTitleChanged(popup.title_token);
        let _ = popup
            .webview
            .remove_NavigationStarting(popup.nav_starting_token);
        let _ = popup
            .webview
            .remove_ProcessFailed(popup.process_failed_token);
        let _ = popup
            .webview
            .remove_PermissionRequested(popup.permission_token);
        let _ = popup
            .webview
            .remove_NewWindowRequested(popup.new_window_token);
        if let Some(tok) = popup.download_token {
            if let Ok(wv4) = popup.webview.cast::<ICoreWebView2_4>() {
                let _ = wv4.remove_DownloadStarting(tok);
            }
        }
        if let Some(tok) = popup.cert_error_token {
            if let Ok(wv14) = popup.webview.cast::<ICoreWebView2_14>() {
                let _ = wv14.remove_ServerCertificateErrorDetected(tok);
            }
        }
        let _ = popup.controller.Close();
    }
    destroy_window_if_valid(popup.hwnd);
    drop(popup);
}

#[allow(clippy::too_many_arguments)]

#[derive(Clone, Copy)]
pub(super) struct PopupFeatures {
    pub(super) has_features: bool,
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) w: i32,
    pub(super) h: i32,
}

pub(super) fn read_window_features(
    args: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2NewWindowRequestedEventArgs,
) -> PopupFeatures {
    let Ok(features) = (unsafe { args.WindowFeatures() }) else {
        return PopupFeatures {
            has_features: false,
            x: CW_USEDEFAULT,
            y: CW_USEDEFAULT,
            w: DEFAULT_POPUP_W,
            h: DEFAULT_POPUP_H,
        };
    };
    let mut has_pos = BOOL::default();
    let mut has_size = BOOL::default();
    unsafe {
        let _ = features.HasPosition(&mut has_pos);
        let _ = features.HasSize(&mut has_size);
    }
    let x = if has_pos.as_bool() {
        let mut left = 0u32;
        if unsafe { features.Left(&mut left) }.is_ok() {
            left.min(i32::MAX as u32) as i32
        } else {
            CW_USEDEFAULT
        }
    } else {
        CW_USEDEFAULT
    };
    let y = if has_pos.as_bool() {
        let mut top = 0u32;
        if unsafe { features.Top(&mut top) }.is_ok() {
            top.min(i32::MAX as u32) as i32
        } else {
            CW_USEDEFAULT
        }
    } else {
        CW_USEDEFAULT
    };
    let w = if has_size.as_bool() {
        let mut width = DEFAULT_POPUP_W as u32;
        if unsafe { features.Width(&mut width) }.is_ok() {
            width.clamp(400, 1400) as i32
        } else {
            DEFAULT_POPUP_W
        }
    } else {
        DEFAULT_POPUP_W
    };
    let h = if has_size.as_bool() {
        let mut height = DEFAULT_POPUP_H as u32;
        if unsafe { features.Height(&mut height) }.is_ok() {
            height.clamp(400, 960) as i32
        } else {
            DEFAULT_POPUP_H
        }
    } else {
        DEFAULT_POPUP_H
    };
    PopupFeatures {
        has_features: has_pos.as_bool() || has_size.as_bool(),
        x,
        y,
        w,
        h,
    }
}

pub(super) fn ensure_popup_class_registered() -> HINSTANCE {
    let hmod = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let hinst = HINSTANCE(hmod.0);
    POPUP_CLASS_ONCE.call_once(|| {
        let hicon_large = crate::platform::window::load_app_icon(hinst, 32, 32);
        let hicon_small = crate::platform::window::load_app_icon(hinst, 16, 16);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(popup_wnd_proc),
            hInstance: hinst,
            hIcon: hicon_large,
            hIconSm: hicon_small,
            lpszClassName: POPUP_CLASS_NAME,
            ..Default::default()
        };
        unsafe {
            let _ = RegisterClassExW(&wc);
        }
    });
    hinst
}

pub(super) fn clamp_popup_rect_for_work_area(
    work: RECT,
    features: PopupFeatures,
) -> (i32, i32, i32, i32) {
    let raw_w = (work.right - work.left).max(1);
    let raw_h = (work.bottom - work.top).max(1);
    let w = features.w.clamp(1, raw_w);
    let h = features.h.clamp(1, raw_h);
    let max_x = (work.right - w).max(work.left);
    let max_y = (work.bottom - h).max(work.top);
    let x = if features.x == CW_USEDEFAULT {
        work.left + (raw_w - w) / 2
    } else {
        features.x.clamp(work.left, max_x)
    };
    let y = if features.y == CW_USEDEFAULT {
        work.top + (raw_h - h) / 2
    } else {
        features.y.clamp(work.top, max_y)
    };
    (x, y, w, h)
}

pub(super) fn clamp_popup_rect_to_work_area(
    owner_hwnd: isize,
    features: PopupFeatures,
) -> (i32, i32, i32, i32) {
    let mon = if features.x != CW_USEDEFAULT && features.y != CW_USEDEFAULT {
        unsafe {
            MonitorFromPoint(
                POINT {
                    x: features.x,
                    y: features.y,
                },
                MONITOR_DEFAULTTONEAREST,
            )
        }
    } else if owner_hwnd != 0 {
        unsafe { MonitorFromWindow(HWND(owner_hwnd as *mut _), MONITOR_DEFAULTTONEAREST) }
    } else {
        unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST) }
    };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let work = if unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
        mi.rcWork
    } else {
        RECT {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 800,
        }
    };
    clamp_popup_rect_for_work_area(work, features)
}

pub(super) fn create_oauth_popup_window(
    owner_hwnd: isize,
    popup_id: u64,
    features: PopupFeatures,
    queue: &WeakQueue,
    wake_ui: &Arc<dyn Fn() + Send + Sync>,
) -> Result<HWND, String> {
    let hinst = ensure_popup_class_registered();
    let owner = (owner_hwnd != 0).then_some(HWND(owner_hwnd as *mut _));
    let (x, y, w, h) = clamp_popup_rect_to_work_area(owner_hwnd, features);
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            POPUP_CLASS_NAME,
            w!("AnvilBrowser"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            x,
            y,
            w,
            h,
            owner,
            None,
            Some(hinst),
            None,
        )
    }
    .map_err(|err| format!("CreateWindowExW popup failed: {err}"))?;

    let state = Box::new(PopupWndState {
        popup_id,
        queue: queue.clone(),
        wake_ui: Arc::clone(wake_ui),
    });
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
    }
    Ok(hwnd)
}

pub(super) fn resize_popup_controller(hwnd: HWND, controller: &ICoreWebView2Controller) {
    let mut rect = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut rect) }.is_ok() {
        unsafe {
            let _ = controller.SetBounds(rect);
        }
    }
}

unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_SIZE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PopupWndState;
            if !ptr.is_null() {
                let state = &*ptr;
                let _ = push_internal(
                    &state.queue,
                    &state.wake_ui,
                    InternalMsg::ResizePopup(state.popup_id),
                );
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PopupWndState;
            if !ptr.is_null() {
                let state = &*ptr;
                if state.queue.upgrade().is_some() {
                    let _ = push_internal(
                        &state.queue,
                        &state.wake_ui,
                        InternalMsg::ClosePopup(state.popup_id),
                    );
                    return LRESULT(0);
                }
            }
            destroy_window_if_valid(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PopupWndState;
            if !ptr.is_null() {
                let state = &*ptr;
                let _ = push_internal(
                    &state.queue,
                    &state.wake_ui,
                    InternalMsg::ClosePopup(state.popup_id),
                );
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCDESTROY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PopupWndState;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
