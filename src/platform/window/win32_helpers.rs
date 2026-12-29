use std::cell::Cell;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, POINT, RECT, S_FALSE, S_OK, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CreateFontW, CreateSolidBrush, DeleteObject,
    GetMonitorInfoW, InvalidateRect, MonitorFromWindow, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FF_SWISS, FW_NORMAL, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowTextLengthW, GetWindowTextW, IsWindow, LoadImageW,
    MessageBoxW, SendMessageW, HICON, IMAGE_ICON,
    LR_DEFAULTCOLOR, MB_ICONERROR, MB_ICONWARNING, MB_OK, WM_SETFONT,
};
use windows_core::{w, HSTRING, PCWSTR};

use crate::theme::{Color, ThemeTokens};
use crate::ui::layout::{
    scale_px, Rect,
};
use crate::updater::{self};



use super::app_core::*;

pub(super) struct ComGuard {
    pub(super) active: bool,
}

impl ComGuard {
    pub(super) fn init_sta() -> Result<Self, String> {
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
pub(super) struct EditStyle {
    pub(super) brush: Cell<isize>,
    pub(super) font: Cell<isize>,
    pub(super) bg_color: Cell<u32>,
    pub(super) fg_color: Cell<u32>,
}

impl EditStyle {
    pub(super) fn new() -> Self {
        Self {
            brush: Cell::new(0),
            font: Cell::new(0),
            bg_color: Cell::new(0),
            fg_color: Cell::new(0x00FF_FFFF),
        }
    }

    pub(super) fn apply(&self, url_edit: HWND, theme: &ThemeTokens, dpi_scale: f32) {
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

    pub(super) fn destroy(&self, url_edit: HWND) {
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


pub(super) fn read_window_text(hwnd: HWND) -> String {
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

pub(super) fn color_to_colorref(c: Color) -> COLORREF {
    COLORREF((c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16))
}

pub(super) fn opaque_theme_bg(theme: &ThemeTokens) -> Color {
    let fallback = if theme.is_dark {
        Color::hex(0x000000)
    } else {
        Color::hex(0xFFFFFF)
    };
    theme.bg.opaque_over(fallback)
}

pub(super) fn now_epoch_secs() -> u64 {
    now_epoch_ms() / 1000
}

pub(super) fn format_epoch_label(epoch_ms: i64) -> String {
    if epoch_ms <= 0 {
        return String::new();
    }
    let secs = (epoch_ms / 1000) as u64;
    let now_secs = now_epoch_secs();
    let diff = now_secs.saturating_sub(secs);
    if diff < 60 {
        "Az önce".to_string()
    } else if diff < 3600 {
        format!("{} dk önce", diff / 60)
    } else if diff < 86_400 {
        format!("{} sa önce", diff / 3600)
    } else {
        format!("{} gün önce", diff / 86_400)
    }
}

pub(super) fn build_find_count_js(query: &str, forward: bool, case_sensitive: bool) -> String {
    let q_json = serde_json::to_string(query)
        .unwrap_or_else(|_| "\"\"".to_string())
        .replace("</", "<\\/");
    let bw = if forward { "false" } else { "true" };
    let cs = if case_sensitive { "true" } else { "false" };
    format!(
        r#"(function(){{try{{var q={q_json};var cs={cs};var found=window.find&&window.find(q,cs,{bw},true,false,false,false);var txt=(document.body&&document.body.innerText)||"";var hay=cs?txt:txt.toLocaleLowerCase("tr-TR");var nd=cs?q:q.toLocaleLowerCase("tr-TR");var total=0;var pos=0;var cur=0;if(nd.length>0){{while((pos=hay.indexOf(nd,pos))!==-1&&total<10000){{total++;pos+=Math.max(1,nd.length);}}if(total>0&&found){{cur=1;var sel=window.getSelection&&window.getSelection();if(sel&&sel.rangeCount>0){{var pre=document.createRange();pre.selectNodeContents(document.body);pre.setEnd(sel.getRangeAt(0).startContainer,sel.getRangeAt(0).startOffset);var before=cs?pre.toString():pre.toString().toLocaleLowerCase("tr-TR");var p=0,c=0;while((p=before.indexOf(nd,p))!==-1&&c<10000){{c++;p+=Math.max(1,nd.length);}}cur=Math.min(total,c+1);}}}}}}window.chrome&&window.chrome.webview&&window.chrome.webview.postMessage(JSON.stringify({{type:"anvil_find_count",current:cur,total:total}}));}}catch(_){{}}}})();"#
    )
}

pub(super) fn show_message_box(hwnd: HWND, title: &str, text: &str, is_error: bool) {
    let t = HSTRING::from(title);
    let m = HSTRING::from(text);
    let flags = MB_OK | if is_error { MB_ICONERROR } else { MB_ICONWARNING };
    unsafe {
        let _ = MessageBoxW(Some(hwnd), &m, &t, flags);
    }
}

pub(super) fn delete_prev_word_in_edit(hwnd: HWND) {
    let mut start: u32 = 0;
    let mut end: u32 = 0;
    unsafe {
        let _ = SendMessageW(
            hwnd,
            EM_GETSEL,
            Some(WPARAM(&mut start as *mut u32 as usize)),
            Some(LPARAM(&mut end as *mut u32 as isize)),
        );
    }
    let text = read_window_text(hwnd);
    let units: Vec<u16> = text.encode_utf16().collect();
    let s_idx = (start as usize).min(units.len());
    let e_idx = (end as usize).min(units.len());
    let del_from = if s_idx != e_idx {
        s_idx.min(e_idx)
    } else {
        let mut i = s_idx;
        let is_ws = |u: u16| char::from_u32(u as u32).is_some_and(char::is_whitespace);
        let is_sep = |u: u16| {
            char::from_u32(u as u32)
                .is_some_and(|c| !c.is_alphanumeric() && c != '_' && !c.is_whitespace())
        };
        while i > 0 && is_ws(units[i - 1]) {
            i -= 1;
        }
        if i > 0 && is_sep(units[i - 1]) {
            while i > 0 && is_sep(units[i - 1]) {
                i -= 1;
            }
        } else {
            while i > 0 && !is_ws(units[i - 1]) && !is_sep(units[i - 1]) {
                i -= 1;
            }
        }
        i
    };
    let del_to = s_idx.max(e_idx);
    let empty = HSTRING::from("");
    unsafe {
        let _ = SendMessageW(
            hwnd,
            EM_SETSEL,
            Some(WPARAM(del_from)),
            Some(LPARAM(del_to as isize)),
        );
        let _ = SendMessageW(
            hwnd,
            EM_REPLACESEL,
            Some(WPARAM(1)),
            Some(LPARAM(empty.as_ptr() as isize)),
        );
    }
}

pub(super) fn adjust_maximized_rect_for_autohide_taskbar(rc: &mut RECT) {
    const ABM_GETSTATE: u32 = 0x0000_0004;
    const ABM_GETTASKBARPOS: u32 = 0x0000_0005;
    const ABS_AUTOHIDE: usize = 0x1;
    #[repr(C)]
    #[allow(clippy::upper_case_acronyms)]
    struct APPBARDATA {
        cb_size: u32,
        hwnd: isize,
        u_callback_message: u32,
        u_edge: u32,
        rc: RECT,
        l_param: isize,
    }
    #[link(name = "shell32")]
    extern "system" {
        fn SHAppBarMessage(dw_message: u32, p_data: *mut APPBARDATA) -> usize;
    }
    let mut abd = APPBARDATA {
        cb_size: size_of::<APPBARDATA>() as u32,
        hwnd: 0,
        u_callback_message: 0,
        u_edge: 0,
        rc: RECT::default(),
        l_param: 0,
    };
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut abd) };
    if (state & ABS_AUTOHIDE) == 0 {
        return;
    }
    let ok = unsafe { SHAppBarMessage(ABM_GETTASKBARPOS, &mut abd) };
    if ok != 0 {
        match abd.u_edge {
            0 => rc.left = rc.left.saturating_add(1),
            1 => rc.top = rc.top.saturating_add(1),
            2 => rc.right = rc.right.saturating_sub(1),
            _ => rc.bottom = rc.bottom.saturating_sub(1),
        }
    } else {
        rc.bottom = rc.bottom.saturating_sub(1);
    }
}

pub(super) fn shell_open_path(path: &str) -> bool {
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }
    let op = HSTRING::from("open");
    let file = HSTRING::from(path);
    let res = unsafe {
        ShellExecuteW(
            0,
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    res > 32
}

pub(super) fn shell_reveal_in_explorer(path: &str) -> bool {
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }
    let op = HSTRING::from("open");
    let exe = HSTRING::from("explorer.exe");
    let args = HSTRING::from(format!("/select,\"{path}\""));
    let res = unsafe {
        ShellExecuteW(
            0,
            op.as_ptr(),
            exe.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            1,
        )
    };
    res > 32
}

pub(super) fn copy_text_to_clipboard_plain(hwnd: HWND, text: &str) -> bool {
    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;
    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(h_wnd_new_owner: isize) -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(u_format: u32, h_mem: isize) -> isize;
        fn CloseClipboard() -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> isize;
        fn GlobalLock(h_mem: isize) -> *mut u8;
        fn GlobalUnlock(h_mem: isize) -> i32;
        fn GlobalFree(h_mem: isize) -> isize;
    }
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len().saturating_mul(2);
    unsafe {
        if OpenClipboard(hwnd.0 as isize) == 0 {
            return false;
        }
        let mut ok = false;
        if EmptyClipboard() != 0 {
            let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
            if hmem != 0 {
                let ptr = GlobalLock(hmem);
                if !ptr.is_null() {
                    std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr, byte_len);
                    let _ = GlobalUnlock(hmem);
                    if SetClipboardData(CF_UNICODETEXT, hmem) != 0 {
                        ok = true;
                    } else {
                        let _ = GlobalFree(hmem);
                    }
                } else {
                    let _ = GlobalFree(hmem);
                }
            }
        }
        let _ = CloseClipboard();
        ok
    }
}

pub(super) fn clear_clipboard_if_matches_sha256(hwnd: HWND, expected_sha256: &str) {
    const CF_UNICODETEXT: u32 = 13;
    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(h_wnd_new_owner: isize) -> i32;
        fn GetClipboardData(u_format: u32) -> isize;
        fn EmptyClipboard() -> i32;
        fn CloseClipboard() -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalLock(h_mem: isize) -> *mut u8;
        fn GlobalUnlock(h_mem: isize) -> i32;
        fn GlobalSize(h_mem: isize) -> usize;
    }
    unsafe {
        if OpenClipboard(hwnd.0 as isize) == 0 {
            return;
        }
        let hdata = GetClipboardData(CF_UNICODETEXT);
        let mut matches = false;
        if hdata != 0 {
            let bytes = GlobalSize(hdata);
            let max_units = (bytes / 2).min(64 * 1024);
            let ptr = GlobalLock(hdata);
            if !ptr.is_null() && max_units > 0 {
                let mut units = Vec::with_capacity(max_units);
                for i in 0..max_units {
                    let lo = *ptr.add(i * 2);
                    let hi = *ptr.add(i * 2 + 1);
                    let u = u16::from_le_bytes([lo, hi]);
                    if u == 0 {
                        break;
                    }
                    units.push(u);
                }
                let mut text = String::from_utf16_lossy(&units);
                let digest = updater::sha256_hex(text.as_bytes());
                zeroize_string(&mut text);
                for u in &mut units {
                    std::ptr::write_volatile(u, 0);
                }
                std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
                matches = digest == expected_sha256;
                let _ = GlobalUnlock(hdata);
            }
        }
        if matches {
            let _ = EmptyClipboard();
        }
        let _ = CloseClipboard();
    }
}

pub(super) fn monitor_work_rect(hwnd: HWND) -> RECT {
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

pub(super) fn monitor_full_rect(hwnd: HWND) -> RECT {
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

pub(super) fn client_rect_to_screen(hwnd: HWND, r: Rect) -> Rect {
    let mut pt = POINT { x: r.x, y: r.y };
    let _ = unsafe { ClientToScreen(hwnd, &mut pt) };
    Rect::new(pt.x, pt.y, r.w, r.h)
}

pub(super) fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(super) fn fnv1a_64(input: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in input.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

pub(super) fn favicon_cache_path(favicons_dir: &Path, host: &str) -> PathBuf {
    let norm = host.trim().trim_end_matches('.').to_ascii_lowercase();
    favicons_dir.join(format!("{:016x}.png", fnv1a_64(&norm)))
}

pub(super) fn load_home_favicon_data_uri(favicons_dir: &Path, host: &str) -> Option<String> {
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

pub(super) fn encode_base64(input: &[u8]) -> String {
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

pub(super) fn zeroize_bytes(bytes: &mut [u8]) {
    unsafe {
        for b in bytes {
            std::ptr::write_volatile(b, 0);
        }
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

pub(super) fn zeroize_string(s: &mut String) {
    // SAFETY: We overwrite bytes with valid ASCII 0x00, keeping UTF-8 validity intact.
    unsafe {
        zeroize_bytes(s.as_bytes_mut());
    }
    s.clear();
}

pub(super) fn copy_text_to_clipboard_sensitive(hwnd: HWND, text: &str) -> bool {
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
