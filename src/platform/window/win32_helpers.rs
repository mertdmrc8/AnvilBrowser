use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, POINT, RECT, S_FALSE, S_OK, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush, DeleteDC,
    DeleteObject, EnumFontFamiliesExW, GetDC, GetMonitorInfoW, InvalidateRect, MonitorFromWindow,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, FF_MODERN, FF_SWISS,
    FIXED_PITCH, FW_NORMAL, HBITMAP, HDC, HGDIOBJ, LOGFONTW, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, TEXTMETRICW,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowTextLengthW, GetWindowTextW, IsWindow, LoadImageW,
    SendMessageW, HICON, IMAGE_ICON,
    LR_DEFAULTCOLOR, WM_SETFONT,
};
use windows_core::{w, HSTRING, PCWSTR};

use crate::theme::{Color, ThemeFamily, ThemeTokens};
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

fn is_select_object_error(obj: HGDIOBJ) -> bool {
    obj.is_invalid() || obj.0 as isize == -1
}

pub(super) struct EditScratchDib {
    mem_dc: HDC,
    hbmp: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl Drop for EditScratchDib {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.is_invalid() && !is_select_object_error(self.old_obj) {
                let _ = SelectObject(self.mem_dc, self.old_obj);
            }
            if !self.hbmp.is_invalid() {
                let _ = DeleteObject(self.hbmp.into());
            }
            if !self.mem_dc.is_invalid() {
                let _ = DeleteDC(self.mem_dc);
            }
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
    scratch: RefCell<Option<EditScratchDib>>,
}

impl EditStyle {
    pub(super) fn new() -> Self {
        Self {
            brush: Cell::new(0),
            font: Cell::new(0),
            bg_color: Cell::new(0),
            fg_color: Cell::new(0x00FF_FFFF),
            scratch: RefCell::new(None),
        }
    }

    /// Borrows (or allocates/resizes on dimension change) a persistent 32-bit top-down scratch
    /// DIB + memory DC for transparent-glass `url_edit` painting, eliminating per-keystroke
    /// `CreateCompatibleDC` / `CreateDIBSection` / `DeleteObject` / `DeleteDC` churn.
    pub(super) fn with_scratch_dib(
        &self,
        hdc: HDC,
        w: i32,
        h: i32,
        f: impl FnOnce(HDC, *mut u8),
    ) -> bool {
        if w <= 0 || h <= 0 {
            return false;
        }
        let Ok(mut slot) = self.scratch.try_borrow_mut() else {
            return false;
        };
        let needs_new = slot
            .as_ref()
            .is_none_or(|d| d.w != w || d.h != h || d.mem_dc.is_invalid() || d.bits.is_null());
        if needs_new {
            *slot = None;
            let mem_dc = unsafe { CreateCompatibleDC(Some(hdc)) };
            if mem_dc.is_invalid() {
                return false;
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let hbmp = match unsafe {
                CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            } {
                Ok(h) if !h.is_invalid() && !bits.is_null() => h,
                Ok(h) => {
                    if !h.is_invalid() {
                        unsafe {
                            let _ = DeleteObject(h.into());
                        }
                    }
                    unsafe {
                        let _ = DeleteDC(mem_dc);
                    }
                    return false;
                }
                Err(_) => {
                    unsafe {
                        let _ = DeleteDC(mem_dc);
                    }
                    return false;
                }
            };
            let old_obj = unsafe { SelectObject(mem_dc, hbmp.into()) };
            if is_select_object_error(old_obj) {
                unsafe {
                    let _ = DeleteObject(hbmp.into());
                    let _ = DeleteDC(mem_dc);
                }
                return false;
            }
            *slot = Some(EditScratchDib {
                mem_dc,
                hbmp,
                old_obj,
                bits: bits as *mut u8,
                w,
                h,
            });
        }
        if let Some(ref dib) = *slot {
            f(dib.mem_dc, dib.bits);
            true
        } else {
            false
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
        let (pitch_and_family, face_name) = if theme.family == ThemeFamily::SwissEditorial {
            (
                ((FIXED_PITCH.0) | (FF_MODERN.0)) as u32,
                swiss_mono_face_name(),
            )
        } else {
            (((DEFAULT_PITCH.0) | (FF_SWISS.0)) as u32, w!("Segoe UI"))
        };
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
                pitch_and_family,
                face_name,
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
        if let Ok(mut slot) = self.scratch.try_borrow_mut() {
            *slot = None;
        }
    }
}

impl Drop for EditStyle {
    fn drop(&mut self) {
        if let Ok(mut slot) = self.scratch.try_borrow_mut() {
            *slot = None;
        }
        let old_font = self.font.replace(0);
        if old_font != 0 {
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

fn swiss_mono_face_name() -> PCWSTR {
    static HAS_JETBRAINS_MONO: OnceLock<bool> = OnceLock::new();
    let has_jb = *HAS_JETBRAINS_MONO.get_or_init(|| {
        unsafe extern "system" fn enum_cb(
            _lf: *const LOGFONTW,
            _tm: *const TEXTMETRICW,
            _font_type: u32,
            lparam: LPARAM,
        ) -> i32 {
            let found = lparam.0 as *mut bool;
            if !found.is_null() {
                *found = true;
            }
            0
        }
        let hdc = unsafe { GetDC(None) };
        if hdc.is_invalid() {
            return false;
        }
        let mut lf = LOGFONTW {
            lfCharSet: DEFAULT_CHARSET,
            ..Default::default()
        };
        for (dst, src) in lf.lfFaceName.iter_mut().zip("JetBrains Mono".encode_utf16()) {
            *dst = src;
        }
        let mut found = false;
        unsafe {
            let _ = EnumFontFamiliesExW(
                hdc,
                &lf,
                Some(enum_cb),
                LPARAM(&mut found as *mut bool as isize),
                0,
            );
            let _ = ReleaseDC(None, hdc);
        }
        found
    });
    if has_jb {
        w!("JetBrains Mono")
    } else {
        w!("Consolas")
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

/// Returns `true` when pressing `Ctrl+Alt+<vk>` on the current thread's keyboard layout
/// translates to a printable character or dead key (e.g., Turkish Q/F `LCtrl+LAlt+1..9`
/// producing `>`, `£`, `#`, `$`, `½`, `{`, `[`, `]`, `}`).
///
/// Uses `ToUnicodeEx` with flag `0x4` (`MENU_DONOTCHANGE_KEYSTATE`) so dead-key state is
/// never mutated.
pub(crate) fn ctrl_alt_produces_char(vk: u32) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayout, MapVirtualKeyExW, ToUnicodeEx, MAPVK_VK_TO_VSC, VK_CONTROL, VK_MENU,
    };

    const DO_NOT_CHANGE_KEYSTATE: u32 = 0x4;
    let hkl = unsafe { GetKeyboardLayout(0) };
    let scan_code = unsafe { MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC, Some(hkl)) };
    let mut key_state = [0u8; 256];
    key_state[VK_CONTROL.0 as usize] = 0x80;
    key_state[VK_MENU.0 as usize] = 0x80;
    let mut buf = [0u16; 8];
    let res = unsafe {
        ToUnicodeEx(
            vk,
            scan_code,
            &key_state,
            &mut buf,
            DO_NOT_CHANGE_KEYSTATE,
            Some(hkl),
        )
    };
    res != 0
}

/// Translates `vk` with optional `Shift` state on the active thread's keyboard layout
/// without mutating dead-key state (`DO_NOT_CHANGE_KEYSTATE = 0x4`) and without setting
/// `VK_CONTROL` / `VK_MENU`, so layout-shifted keys like Turkish Q `Ctrl+Shift+7` -> `'/'`
/// and `Ctrl+Shift+*` -> `'?'` resolve accurately.
pub(crate) fn map_vk_to_char_with_shift(vk: u32, shift: bool) -> Option<char> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayout, MapVirtualKeyExW, ToUnicodeEx, MAPVK_VK_TO_VSC, VK_SHIFT,
    };

    const DO_NOT_CHANGE_KEYSTATE: u32 = 0x4;
    let hkl = unsafe { GetKeyboardLayout(0) };
    let scan_code = unsafe { MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC, Some(hkl)) };
    let mut key_state = [0u8; 256];
    if shift {
        key_state[VK_SHIFT.0 as usize] = 0x80;
    }
    let mut buf = [0u16; 8];
    let res = unsafe {
        ToUnicodeEx(
            vk,
            scan_code,
            &key_state,
            &mut buf,
            DO_NOT_CHANGE_KEYSTATE,
            Some(hkl),
        )
    };
    if res == 1 {
        char::from_u32(u32::from(buf[0]))
    } else {
        None
    }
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

pub(super) fn show_message_box(
    hwnd: HWND,
    title: &str,
    text: &str,
    is_error: bool,
    theme: &ThemeTokens,
    dpi_scale: f32,
    animations_enabled: bool,
) {
    let _ = crate::ui::dialog::show_modal_dialog(
        hwnd.0 as isize,
        &crate::ui::dialog::DialogSpec {
            title,
            message: text,
            tone: if is_error {
                crate::ui::dialog::DialogTone::Danger
            } else {
                crate::ui::dialog::DialogTone::Info
            },
            primary_label: "Tamam",
            secondary_label: None,
            default_secondary: false,
            checkbox_label: None,
            animations_enabled,
        },
        theme,
        dpi_scale,
    );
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

type MonitorRectKey = (i32, i32, i32, i32);

/// Per-monitor cached autohide taskbar edge: `0..=3` = `ABE_*` edge, `-1` = no autohide taskbar
/// on that monitor.
static AUTOHIDE_TASKBAR_CACHE: OnceLock<Mutex<HashMap<MonitorRectKey, i8>>> = OnceLock::new();

fn autohide_taskbar_cache() -> &'static Mutex<HashMap<MonitorRectKey, i8>> {
    AUTOHIDE_TASKBAR_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn monitor_rect_key(monitor: RECT) -> MonitorRectKey {
    (monitor.left, monitor.top, monitor.right, monitor.bottom)
}

pub(super) fn invalidate_autohide_taskbar_cache() {
    if let Ok(mut map) = autohide_taskbar_cache().lock() {
        map.clear();
    }
}

fn query_autohide_taskbar_edge(monitor: RECT) -> Option<u32> {
    const ABM_GETAUTOHIDEBAREX: u32 = 0x0000_000B;
    const ABE_LEFT: u32 = 0;
    const ABE_TOP: u32 = 1;
    const ABE_RIGHT: u32 = 2;
    const ABE_BOTTOM: u32 = 3;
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

    for edge in [ABE_BOTTOM, ABE_TOP, ABE_LEFT, ABE_RIGHT] {
        let mut abd = APPBARDATA {
            cb_size: size_of::<APPBARDATA>() as u32,
            hwnd: 0,
            u_callback_message: 0,
            u_edge: edge,
            rc: monitor,
            l_param: 0,
        };
        let hwnd = unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut abd) };
        if hwnd != 0 {
            return Some(edge);
        }
    }
    None
}

fn apply_autohide_edge(rc: &mut RECT, edge: i8) {
    match edge {
        0 => rc.left = rc.left.saturating_add(1),
        1 => rc.top = rc.top.saturating_add(1),
        2 => rc.right = rc.right.saturating_sub(1),
        3 => rc.bottom = rc.bottom.saturating_sub(1),
        _ => {}
    }
}

fn adjust_maximized_rect_with_query(
    work: &mut RECT,
    monitor: RECT,
    cache: &Mutex<HashMap<MonitorRectKey, i8>>,
    query_edge: impl FnOnce(RECT) -> Option<u32>,
) {
    // Fast path: when the taskbar is docked (not autohidden), `rcWork` is already smaller than
    // `rcMonitor`, so return immediately with ZERO cross-process `SHAppBarMessage` IPCs.
    if *work != monitor {
        return;
    }

    let key = monitor_rect_key(monitor);
    if let Ok(map) = cache.lock() {
        if let Some(&cached) = map.get(&key) {
            if (0..=3).contains(&cached) {
                apply_autohide_edge(work, cached);
            }
            return;
        }
    }

    let cached: i8 = match query_edge(monitor) {
        Some(edge) if edge <= 3 => edge as i8,
        _ => -1,
    };
    if let Ok(mut map) = cache.lock() {
        if map.len() >= 32 {
            map.clear();
        }
        map.insert(key, cached);
    }
    if (0..=3).contains(&cached) {
        apply_autohide_edge(work, cached);
    }
}

pub(super) fn adjust_maximized_rect_for_autohide_taskbar(work: &mut RECT, monitor: RECT) {
    adjust_maximized_rect_with_query(
        work,
        monitor,
        autohide_taskbar_cache(),
        query_autohide_taskbar_edge,
    );
}

pub(super) fn is_unc_or_network_path(path: &str) -> bool {
    path.starts_with(r"\\") || path.starts_with("//")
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

pub(crate) fn is_anvil_prog_id(prog_id: &str) -> bool {
    let trimmed = prog_id.trim();
    trimmed.eq_ignore_ascii_case("AnvilBrowserURL")
        || trimmed.eq_ignore_ascii_case("AnvilBrowserHTML")
}

fn reg_read_sz(root: windows::Win32::System::Registry::HKEY, subkey: &str, value_name: &str) -> Option<String> {
    use windows::Win32::System::Registry::{
        RegCloseKey, RegGetValueW, RegOpenKeyExW, HKEY, KEY_READ, RRF_RT_REG_SZ,
    };

    let sub_h = HSTRING::from(subkey);
    let val_h = HSTRING::from(value_name);
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(root, &sub_h, Some(0), KEY_READ, &mut hkey) }.is_err()
        || hkey.is_invalid()
    {
        return None;
    }
    let mut byte_len: u32 = 0;
    let size_res = unsafe {
        RegGetValueW(
            hkey,
            None,
            &val_h,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut byte_len),
        )
    };
    let out = if size_res.is_ok() && (2..=16 * 1024).contains(&byte_len) {
        let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
        let mut out_bytes = (buf.len() * 2) as u32;
        if unsafe {
            RegGetValueW(
                hkey,
                None,
                &val_h,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut _),
                Some(&mut out_bytes),
            )
        }
        .is_ok()
        {
            let units = (out_bytes as usize / 2).min(buf.len());
            let end = buf[..units].iter().position(|&c| c == 0).unwrap_or(units);
            Some(String::from_utf16_lossy(&buf[..end]))
        } else {
            None
        }
    } else {
        None
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    out
}

fn reg_write_hkcu_sz(subkey: &str, value_name: Option<&str>, data: &str) -> bool {
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE,
        REG_OPTION_NON_VOLATILE, REG_SZ,
    };

    let sub_h = HSTRING::from(subkey);
    let mut hkey = HKEY::default();
    if unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &sub_h,
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
    }
    .is_err()
        || hkey.is_invalid()
    {
        return false;
    }
    let val_h = value_name.map(HSTRING::from);
    let wide: Vec<u16> = data.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = unsafe {
        std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len().saturating_mul(2))
    };
    let ok = unsafe {
        RegSetValueExW(
            hkey,
            PCWSTR(val_h.as_ref().map_or(std::ptr::null(), |h| h.as_ptr())),
            Some(0),
            REG_SZ,
            Some(bytes),
        )
    }
    .is_ok();
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    ok
}

pub(crate) fn is_default_browser() -> bool {
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;

    reg_read_sz(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice",
        "ProgId",
    )
    .is_some_and(|prog_id| is_anvil_prog_id(&prog_id))
}

pub(super) fn ensure_default_browser_registration() {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    if reg_read_sz(
        HKEY_LOCAL_MACHINE,
        r"Software\RegisteredApplications",
        "AnvilBrowser",
    )
    .is_some()
    {
        return;
    }
    let Ok(exe_path) = std::env::current_exe() else {
        return;
    };
    let exe_str = exe_path.to_string_lossy().to_string();
    if exe_str.trim().is_empty() {
        return;
    }
    let icon_val = format!(r#""{exe_str}",0"#);
    let open_url_cmd = format!(r#""{exe_str}" -- "%1""#);
    let open_exe_cmd = format!(r#""{exe_str}""#);

    if reg_read_sz(
        HKEY_CURRENT_USER,
        r"Software\RegisteredApplications",
        "AnvilBrowser",
    )
    .is_some()
    {
        let existing_cmd = reg_read_sz(
            HKEY_CURRENT_USER,
            r"Software\Classes\AnvilBrowserURL\shell\open\command",
            "",
        );
        let existing_icon = reg_read_sz(
            HKEY_CURRENT_USER,
            r"Software\Classes\AnvilBrowserURL\DefaultIcon",
            "",
        );
        if existing_cmd.as_deref() == Some(open_url_cmd.as_str())
            && existing_icon.as_deref() == Some(icon_val.as_str())
        {
            return;
        }
    }

    let _ = reg_write_hkcu_sz(r"Software\Classes\AnvilBrowserURL", None, "AnvilBrowser URL");
    let _ = reg_write_hkcu_sz(r"Software\Classes\AnvilBrowserURL", Some("URL Protocol"), "");
    let _ = reg_write_hkcu_sz(r"Software\Classes\AnvilBrowserURL\DefaultIcon", None, &icon_val);
    let _ = reg_write_hkcu_sz(
        r"Software\Classes\AnvilBrowserURL\shell\open\command",
        None,
        &open_url_cmd,
    );

    let _ = reg_write_hkcu_sz(
        r"Software\Classes\AnvilBrowserHTML",
        None,
        "AnvilBrowser HTML Document",
    );
    let _ = reg_write_hkcu_sz(r"Software\Classes\AnvilBrowserHTML\DefaultIcon", None, &icon_val);
    let _ = reg_write_hkcu_sz(
        r"Software\Classes\AnvilBrowserHTML\shell\open\command",
        None,
        &open_url_cmd,
    );

    let _ = reg_write_hkcu_sz(
        r"Software\Clients\StartMenuInternet\AnvilBrowser",
        None,
        "AnvilBrowser",
    );
    let _ = reg_write_hkcu_sz(
        r"Software\Clients\StartMenuInternet\AnvilBrowser\DefaultIcon",
        None,
        &icon_val,
    );
    let _ = reg_write_hkcu_sz(
        r"Software\Clients\StartMenuInternet\AnvilBrowser\shell\open\command",
        None,
        &open_exe_cmd,
    );
    let _ = reg_write_hkcu_sz(
        r"Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities",
        Some("ApplicationName"),
        "AnvilBrowser",
    );
    let _ = reg_write_hkcu_sz(
        r"Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities",
        Some("ApplicationDescription"),
        "AnvilBrowser - Hızlı ve hafif Windows web tarayıcısı",
    );
    let _ = reg_write_hkcu_sz(
        r"Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities",
        Some("ApplicationIcon"),
        &icon_val,
    );
    let _ = reg_write_hkcu_sz(
        r"Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities\URLAssociations",
        Some("http"),
        "AnvilBrowserURL",
    );
    let _ = reg_write_hkcu_sz(
        r"Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities\URLAssociations",
        Some("https"),
        "AnvilBrowserURL",
    );
    let _ = reg_write_hkcu_sz(
        r"Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities\FileAssociations",
        Some(".html"),
        "AnvilBrowserHTML",
    );
    let _ = reg_write_hkcu_sz(
        r"Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities\FileAssociations",
        Some(".htm"),
        "AnvilBrowserHTML",
    );
    let _ = reg_write_hkcu_sz(
        r"Software\RegisteredApplications",
        Some("AnvilBrowser"),
        r"Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities",
    );
}

pub(super) fn open_default_apps_settings() {
    ensure_default_browser_registration();
    if !shell_open_path("ms-settings:defaultapps?registeredAppUser=AnvilBrowser") {
        let _ = shell_open_path("ms-settings:defaultapps");
    }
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

pub(super) fn read_clipboard_unicode_text(hwnd: HWND) -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    const MAX_CLIPBOARD_UNITS: usize = 64 * 1024;
    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(h_wnd_new_owner: isize) -> i32;
        fn GetClipboardData(u_format: u32) -> isize;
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
            return None;
        }
        let mut out = None;
        let hdata = GetClipboardData(CF_UNICODETEXT);
        if hdata != 0 {
            let bytes = GlobalSize(hdata);
            let max_units = (bytes / 2).min(MAX_CLIPBOARD_UNITS);
            let ptr = GlobalLock(hdata);
            if !ptr.is_null() && max_units > 0 {
                let mut units = Vec::with_capacity(max_units.min(1024));
                for i in 0..max_units {
                    let lo = *ptr.add(i * 2);
                    let hi = *ptr.add(i * 2 + 1);
                    let u = u16::from_le_bytes([lo, hi]);
                    if u == 0 {
                        break;
                    }
                    units.push(u);
                }
                let _ = GlobalUnlock(hdata);
                out = Some(String::from_utf16_lossy(&units));
            } else if !ptr.is_null() {
                let _ = GlobalUnlock(hdata);
            }
        }
        let _ = CloseClipboard();
        out
    }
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

#[allow(dead_code)] // Consumed by Wave 2 TIMER_ID_CLIPBOARD_CLEAR retry logic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardClearOutcome {
    Cleared,
    Changed,
    Busy,
}

fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut hasher = updater::Sha256Hasher::new();
    hasher.update(data);
    hasher.finalize()
}

fn constant_time_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub(super) fn decode_sha256_hex(hex: &str) -> Option<[u8; 32]> {
    let bytes = hex.trim().as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let hex_nibble = |b: u8| -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    };
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        let hi = hex_nibble(bytes[i * 2])?;
        let lo = hex_nibble(bytes[i * 2 + 1])?;
        *slot = (hi << 4) | lo;
    }
    Some(out)
}

fn clear_clipboard_checked_with_ops(
    expected_sha256: &[u8; 32],
    open_clipboard: impl FnOnce() -> bool,
    read_text: impl FnOnce() -> Option<String>,
    empty_clipboard: impl FnOnce() -> bool,
    close_clipboard: impl FnOnce(),
) -> ClipboardClearOutcome {
    if !open_clipboard() {
        return ClipboardClearOutcome::Busy;
    }
    let matches = if let Some(mut text) = read_text() {
        let digest = sha256_bytes(text.as_bytes());
        zeroize_string(&mut text);
        constant_time_eq_32(&digest, expected_sha256)
    } else {
        false
    };
    let outcome = if matches {
        if empty_clipboard() {
            ClipboardClearOutcome::Cleared
        } else {
            ClipboardClearOutcome::Busy
        }
    } else {
        ClipboardClearOutcome::Changed
    };
    close_clipboard();
    outcome
}

pub fn clear_clipboard_if_matches_sha256_checked(
    hwnd: HWND,
    expected_sha256: &[u8; 32],
) -> ClipboardClearOutcome {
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
    clear_clipboard_checked_with_ops(
        expected_sha256,
        || unsafe { OpenClipboard(hwnd.0 as isize) != 0 },
        || unsafe {
            let hdata = GetClipboardData(CF_UNICODETEXT);
            if hdata == 0 {
                return None;
            }
            let bytes = GlobalSize(hdata);
            let max_units = (bytes / 2).min(64 * 1024);
            let ptr = GlobalLock(hdata);
            if ptr.is_null() {
                return None;
            }
            let text = if max_units > 0 {
                let mut units = Vec::with_capacity(max_units.min(1024));
                for i in 0..max_units {
                    let lo = *ptr.add(i * 2);
                    let hi = *ptr.add(i * 2 + 1);
                    let u = u16::from_le_bytes([lo, hi]);
                    if u == 0 {
                        break;
                    }
                    units.push(u);
                }
                let s = String::from_utf16_lossy(&units);
                for u in &mut units {
                    std::ptr::write_volatile(u, 0);
                }
                std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
                Some(s)
            } else {
                None
            };
            let _ = GlobalUnlock(hdata);
            text
        },
        || unsafe { EmptyClipboard() != 0 },
        || unsafe {
            let _ = CloseClipboard();
        },
    )
}

pub(super) fn prepare_update_close_msg_id() -> u32 {
    static MSG_ID: OnceLock<u32> = OnceLock::new();
    *MSG_ID.get_or_init(|| unsafe {
        windows::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(w!(
            "AnvilBrowser_PrepareUpdateClose_v1"
        ))
    })
}

pub(super) fn tab_drag_hover_msg_id() -> u32 {
    static MSG_ID: OnceLock<u32> = OnceLock::new();
    *MSG_ID.get_or_init(|| unsafe {
        windows::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(w!(
            "AnvilBrowser_TabDragHover_v1"
        ))
    })
}

fn is_window_cloaked(hwnd: HWND) -> bool {
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};

    let mut cloaked: u32 = 0;
    let res = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            size_of::<u32>() as u32,
        )
    };
    res.is_ok() && cloaked != 0
}

fn expected_window_class_for_mode(is_private: bool) -> &'static str {
    if is_private {
        super::PRIVATE_WINDOW_CLASS_NAME
    } else {
        super::MAIN_WINDOW_CLASS_NAME
    }
}

/// Finds the topmost visible non-minimized AnvilBrowser window at `(screen_x, screen_y)`
/// matching the exact same privacy mode (`normal <-> normal` or `private <-> private`).
///
/// Traverses top-level windows in Z-order: skips invisible, minimized, cloaked UWP, click-through
/// layered overlays, and popup windows owned by `self_hwnd`. If `self_hwnd` itself or any
/// unrelated/opposite-mode window covers `(screen_x, screen_y)` above a candidate target,
/// returns `None`.
pub(super) fn find_anvil_drop_target_window(
    self_hwnd: HWND,
    is_private: bool,
    screen_x: i32,
    screen_y: i32,
) -> Option<HWND> {
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetLayeredWindowAttributes, GetWindow, GetWindowLongW,
        GetWindowRect, IsIconic, IsWindowVisible, GWL_EXSTYLE, GW_OWNER,
        LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };
    use windows_core::BOOL;

    struct Probe {
        self_hwnd: HWND,
        expected_class: &'static str,
        screen_x: i32,
        screen_y: i32,
        found: Option<HWND>,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let probe = &mut *(lparam.0 as *mut Probe);
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }
        if is_window_cloaked(hwnd) {
            return BOOL(1);
        }
        if hwnd != probe.self_hwnd {
            if let Ok(owner) = GetWindow(hwnd, GW_OWNER) {
                if owner == probe.self_hwnd {
                    return BOOL(1);
                }
            }
            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if (ex_style & WS_EX_LAYERED.0) != 0 {
                if (ex_style & WS_EX_TRANSPARENT.0) != 0 {
                    return BOOL(1);
                }
                let mut alpha: u8 = 255;
                let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
                if GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags))
                    .is_ok()
                    && (flags.0 & LWA_ALPHA.0) != 0
                    && alpha == 0
                {
                    return BOOL(1);
                }
            }
        }
        let mut rc = RECT::default();
        if GetWindowRect(hwnd, &mut rc).is_err() {
            return BOOL(1);
        }
        if rc.right <= rc.left || rc.bottom <= rc.top {
            return BOOL(1);
        }
        if probe.screen_x < rc.left
            || probe.screen_x >= rc.right
            || probe.screen_y < rc.top
            || probe.screen_y >= rc.bottom
        {
            return BOOL(1);
        }
        // First topmost window containing `(screen_x, screen_y)` decides the result.
        if hwnd == probe.self_hwnd {
            return BOOL(0);
        }
        let mut buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut buf);
        if len > 0 {
            let cls = String::from_utf16_lossy(&buf[..len as usize]);
            if cls == probe.expected_class {
                probe.found = Some(hwnd);
            }
        }
        BOOL(0)
    }

    let mut probe = Probe {
        self_hwnd,
        expected_class: expected_window_class_for_mode(is_private),
        screen_x,
        screen_y,
        found: None,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut probe as *mut Probe as isize));
    }
    probe.found
}

/// Finds the topmost visible other AnvilBrowser window matching the exact same privacy mode
/// (`normal <-> normal` or `private <-> private`), preferring non-minimized windows first.
pub(super) fn find_any_other_anvil_window(self_hwnd: HWND, is_private: bool) -> Option<HWND> {
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, IsIconic, IsWindowVisible,
    };
    use windows_core::BOOL;

    struct Probe {
        self_hwnd: HWND,
        expected_class: &'static str,
        first_visible: Option<HWND>,
        first_minimized: Option<HWND>,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let probe = &mut *(lparam.0 as *mut Probe);
        if hwnd == probe.self_hwnd || !IsWindowVisible(hwnd).as_bool() || is_window_cloaked(hwnd) {
            return BOOL(1);
        }
        let mut buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut buf);
        if len > 0 {
            let cls = String::from_utf16_lossy(&buf[..len as usize]);
            if cls == probe.expected_class {
                if !IsIconic(hwnd).as_bool() {
                    probe.first_visible = Some(hwnd);
                    return BOOL(0);
                } else if probe.first_minimized.is_none() {
                    probe.first_minimized = Some(hwnd);
                }
            }
        }
        BOOL(1)
    }

    let mut probe = Probe {
        self_hwnd,
        expected_class: expected_window_class_for_mode(is_private),
        first_visible: None,
        first_minimized: None,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut probe as *mut Probe as isize));
    }
    probe.first_visible.or(probe.first_minimized)
}

/// Posts a non-blocking cross-process tab-drag hover highlight update to `target`.
pub(super) fn send_tab_drag_hover(target: HWND, hovering: bool, screen_x: i32, screen_y: i32) {
    use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

    let msg_id = tab_drag_hover_msg_id();
    if msg_id == 0 || target.0.is_null() {
        return;
    }
    let packed = ((screen_x as i16 as u16) as usize) | (((screen_y as i16 as u16) as usize) << 16);
    unsafe {
        let _ = PostMessageW(
            Some(target),
            msg_id,
            WPARAM(usize::from(hovering)),
            LPARAM(packed as isize),
        );
    }
}

/// Synchronously transfers a validated [`crate::single_instance::TransferredTabPayload`] to
/// `target_hwnd` via `WM_COPYDATA` (`COPYDATA_MERGE_TAB_MAGIC`) with a 2-second timeout.
/// Re-verifies `IsWindow(target_hwnd)` and exact expected window class immediately before sending
/// (preventing stale/recycled HWND hazards across modal dialogs) and grants foreground permission
/// via `AllowSetForegroundWindow`.
/// Returns `true` only when `target_hwnd` accepted and processed the tab (`result == 1`).
pub(super) fn send_merge_tab_copydata(
    sender_hwnd: HWND,
    target_hwnd: HWND,
    is_private: bool,
    payload: &crate::single_instance::TransferredTabPayload,
) -> bool {
    use std::ffi::c_void;
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, GetClassNameW, GetWindowThreadProcessId, IsIconic, IsWindow,
        SendMessageTimeoutW, SetForegroundWindow, ShowWindow, SMTO_ABORTIFHUNG, SMTO_BLOCK,
        SW_RESTORE, WM_COPYDATA,
    };

    if target_hwnd.0.is_null() || target_hwnd == sender_hwnd {
        return false;
    }
    if !unsafe { IsWindow(Some(target_hwnd)).as_bool() } {
        return false;
    }
    let mut cls_buf = [0u16; 64];
    let cls_len = unsafe { GetClassNameW(target_hwnd, &mut cls_buf) };
    if cls_len <= 0 {
        return false;
    }
    let cls = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
    if cls != expected_window_class_for_mode(is_private) {
        return false;
    }
    let Some(bytes) = crate::single_instance::encode_transferred_tab(payload) else {
        return false;
    };
    let mut target_pid: u32 = 0;
    let _ = unsafe { GetWindowThreadProcessId(target_hwnd, Some(&mut target_pid)) };
    if target_pid != 0 {
        unsafe {
            let _ = AllowSetForegroundWindow(target_pid);
        }
    }
    let cds = COPYDATASTRUCT {
        dwData: crate::single_instance::COPYDATA_MERGE_TAB_MAGIC,
        cbData: bytes.len() as u32,
        lpData: bytes.as_ptr() as *mut c_void,
    };
    let mut result = 0usize;
    let sent = unsafe {
        SendMessageTimeoutW(
            target_hwnd,
            WM_COPYDATA,
            WPARAM(sender_hwnd.0 as usize),
            LPARAM(&cds as *const COPYDATASTRUCT as isize),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            2000,
            Some(&mut result),
        )
    };
    let accepted = sent.0 != 0 && result == 1;
    if accepted && unsafe { IsWindow(Some(target_hwnd)).as_bool() } {
        unsafe {
            if IsIconic(target_hwnd).as_bool() {
                let _ = ShowWindow(target_hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(target_hwnd);
        }
    }
    accepted
}

/// Broadcasts `AnvilBrowser_PrepareUpdateClose_v1` to all sibling AnvilBrowser top-level windows
/// (both normal and private windows, excluding `self_hwnd`) so they set `updating_shutdown = true`
/// and close cleanly before Inno Setup runs without hanging on multi-tab confirmation dialogs.
pub(super) fn broadcast_prepare_update_close(self_hwnd: HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, PostMessageW};
    use windows_core::BOOL;

    let msg_id = prepare_update_close_msg_id();
    if msg_id == 0 {
        return;
    }

    struct EnumPayload {
        self_hwnd: HWND,
        msg_id: u32,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let payload = &*(lparam.0 as *const EnumPayload);
        if hwnd == payload.self_hwnd {
            return BOOL(1);
        }
        let mut buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut buf);
        if len > 0 {
            let cls = String::from_utf16_lossy(&buf[..len as usize]);
            if cls == super::MAIN_WINDOW_CLASS_NAME || cls == super::PRIVATE_WINDOW_CLASS_NAME {
                let _ = PostMessageW(Some(hwnd), payload.msg_id, WPARAM(1), LPARAM(0));
            }
        }
        BOOL(1)
    }

    let payload = EnumPayload { self_hwnd, msg_id };
    unsafe {
        let _ = EnumWindows(
            Some(enum_cb),
            LPARAM(&payload as *const EnumPayload as isize),
        );
    }
}

pub(super) fn clear_clipboard_if_matches_sha256(hwnd: HWND, expected_sha256: &str) {
    if let Some(expected) = decode_sha256_hex(expected_sha256) {
        let _ = clear_clipboard_if_matches_sha256_checked(hwnd, &expected);
    }
}

pub(super) fn monitor_work_and_full_rects(hwnd: HWND) -> (RECT, RECT) {
    let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
        (mi.rcWork, mi.rcMonitor)
    } else {
        let fallback = RECT {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 800,
        };
        (fallback, fallback)
    }
}

pub(super) fn monitor_work_rect(hwnd: HWND) -> RECT {
    monitor_work_and_full_rects(hwnd).0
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

pub(super) fn local_timestamp_ymdhms() -> (u16, u16, u16, u16, u16, u16) {
    #[repr(C)]
    #[allow(clippy::upper_case_acronyms)]
    struct SYSTEMTIME {
        w_year: u16,
        w_month: u16,
        w_day_of_week: u16,
        w_day: u16,
        w_hour: u16,
        w_minute: u16,
        w_second: u16,
        w_milliseconds: u16,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(lp_system_time: *mut SYSTEMTIME);
    }
    let mut st = SYSTEMTIME {
        w_year: 0,
        w_month: 0,
        w_day_of_week: 0,
        w_day: 0,
        w_hour: 0,
        w_minute: 0,
        w_second: 0,
        w_milliseconds: 0,
    };
    unsafe {
        GetLocalTime(&mut st);
    }
    (
        st.w_year,
        st.w_month,
        st.w_day,
        st.w_hour,
        st.w_minute,
        st.w_second,
    )
}

pub(super) fn resolve_default_downloads_dir() -> PathBuf {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

    if let Ok(raw) = unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) } {
        let path_str = if !raw.is_null() {
            unsafe { raw.to_string() }.ok()
        } else {
            None
        };
        unsafe {
            CoTaskMemFree(Some(raw.0 as *const _));
        }
        if let Some(p) = path_str.filter(|s| !s.trim().is_empty()) {
            let pb = PathBuf::from(p);
            if pb.is_dir() {
                return pb;
            }
        }
    }

    if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        let dl = PathBuf::from(profile).join("Downloads");
        if dl.is_dir() {
            return dl;
        }
    }

    std::env::temp_dir()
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

pub(super) fn read_file_bounded_utf8(
    path: &Path,
    max_bytes: u64,
    too_large_msg: &str,
) -> Result<String, String> {
    use std::io::Read as _;
    let file = std::fs::File::open(path).map_err(|e| format!("Dosya açılamadı: {e}"))?;
    let mut buf = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| format!("Dosya okunamadı: {e}"))?;
    if buf.len() as u64 > max_bytes {
        return Err(too_large_msg.to_string());
    }
    String::from_utf8(buf).map_err(|_| "Dosya geçerli UTF-8 kodlamasında değil.".to_string())
}

pub(super) fn load_home_favicon_data_uri(favicons_dir: &Path, host: &str) -> Option<String> {
    use std::io::Read as _;
    let path = favicon_cache_path(favicons_dir, host);
    let file = std::fs::File::open(&path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() == 0 {
        return None;
    }
    let mut bytes = Vec::new();
    file.take((MAX_FAVICON_CACHE_BYTES as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty() || bytes.len() > MAX_FAVICON_CACHE_BYTES {
        return None;
    }
    if bytes.len() < 8 || bytes[..8] != [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return None;
    }
    crate::home_page::downscale_favicon_to_data_uri(&bytes)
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

pub(super) const MAX_SCREENSHOT_CLIPBOARD_BYTES: u64 = 64 * 1024 * 1024;
const MAX_SCREENSHOT_CLIPBOARD_DIM: u32 = 8192;
const MAX_SCREENSHOT_CLIPBOARD_ALLOC: u64 = 128 * 1024 * 1024;

pub(super) fn is_screenshot_png_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return false;
    }
    let p = Path::new(trimmed);
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
        && p.is_file()
}

/// Encodes straight RGBA8 pixels as a 32-bit `BI_RGB` bottom-up Windows `CF_DIB` payload
/// starting with a 40-byte `BITMAPINFOHEADER`.
pub(super) fn encode_rgba_as_cf_dib(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
        return None;
    }
    let pixel_bytes = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if pixel_bytes > u32::MAX as usize || rgba.len() != pixel_bytes {
        return None;
    }
    const HEADER_LEN: usize = 40;
    let total_len = HEADER_LEN.checked_add(pixel_bytes)?;
    let mut dib = vec![0u8; total_len];
    dib[0..4].copy_from_slice(&(HEADER_LEN as u32).to_le_bytes()); // biSize
    dib[4..8].copy_from_slice(&(width as i32).to_le_bytes()); // biWidth
    dib[8..12].copy_from_slice(&(height as i32).to_le_bytes()); // biHeight (positive = bottom-up)
    dib[12..14].copy_from_slice(&1u16.to_le_bytes()); // biPlanes
    dib[14..16].copy_from_slice(&32u16.to_le_bytes()); // biBitCount
    dib[16..20].copy_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
    dib[20..24].copy_from_slice(&(pixel_bytes as u32).to_le_bytes()); // biSizeImage

    let row_bytes = (width as usize) * 4;
    let h_usize = height as usize;
    for dst_y in 0..h_usize {
        let src_y = h_usize - 1 - dst_y;
        let src_off = src_y * row_bytes;
        let dst_off = HEADER_LEN + dst_y * row_bytes;
        for (s, d) in rgba[src_off..src_off + row_bytes]
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dib[dst_off..dst_off + row_bytes].as_chunks_mut::<4>().0.iter_mut())
        {
            d[0] = s[2]; // B
            d[1] = s[1]; // G
            d[2] = s[0]; // R
            d[3] = s[3]; // A
        }
    }
    Some(dib)
}

/// Decodes a screenshot PNG file and converts it to a `CF_DIB` payload on a background thread.
pub(super) fn decode_png_file_to_cf_dib(path: &str) -> Result<Vec<u8>, String> {
    use std::io::Read as _;

    if !is_screenshot_png_path(path) {
        return Err("PNG dosyası bulunamadı veya geçersiz.".to_string());
    }
    let file = std::fs::File::open(path).map_err(|e| format!("Dosya açılamadı: {e}"))?;
    let mut png_bytes = Vec::new();
    file.take(MAX_SCREENSHOT_CLIPBOARD_BYTES.saturating_add(1))
        .read_to_end(&mut png_bytes)
        .map_err(|e| format!("Dosya okunamadı: {e}"))?;
    if png_bytes.is_empty() || png_bytes.len() as u64 > MAX_SCREENSHOT_CLIPBOARD_BYTES {
        return Err("PNG dosyası boş veya boyut sınırı (64 MB) aşıldı.".to_string());
    }
    let mut reader = image::ImageReader::with_format(
        std::io::Cursor::new(&png_bytes),
        image::ImageFormat::Png,
    );
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SCREENSHOT_CLIPBOARD_DIM);
    limits.max_image_height = Some(MAX_SCREENSHOT_CLIPBOARD_DIM);
    limits.max_alloc = Some(MAX_SCREENSHOT_CLIPBOARD_ALLOC);
    reader.limits(limits);
    let img = reader
        .decode()
        .map_err(|e| format!("PNG çözümlenemedi: {e}"))?;
    let rgba = img.into_rgba8();
    encode_rgba_as_cf_dib(rgba.width(), rgba.height(), rgba.as_raw())
        .ok_or_else(|| "DIB dönüştürme başarısız oldu.".to_string())
}

/// Writes an already-encoded `CF_DIB` buffer to the Windows clipboard on the UI thread.
pub(super) fn write_cf_dib_to_clipboard(hwnd: HWND, dib: &[u8]) -> Result<(), String> {
    const CF_DIB: u32 = 8;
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

    if dib.is_empty() {
        return Err("DIB verisi boş.".to_string());
    }

    unsafe {
        if OpenClipboard(hwnd.0 as isize) == 0 {
            return Err("Pano açılamadı.".to_string());
        }
        let mut ok = false;
        if EmptyClipboard() != 0 {
            let hmem = GlobalAlloc(GMEM_MOVEABLE, dib.len());
            if hmem != 0 {
                let ptr = GlobalLock(hmem);
                if !ptr.is_null() {
                    std::ptr::copy_nonoverlapping(dib.as_ptr(), ptr, dib.len());
                    let _ = GlobalUnlock(hmem);
                    if SetClipboardData(CF_DIB, hmem) != 0 {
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
        if ok {
            Ok(())
        } else {
            Err("Görsel panoya yazılamadı.".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn select_object_error_detects_null_and_hgdi_error() {
        assert!(is_select_object_error(HGDIOBJ(std::ptr::null_mut())));
        assert!(is_select_object_error(HGDIOBJ((-1isize) as *mut _)));
        assert!(!is_select_object_error(HGDIOBJ(0x1234usize as *mut _)));
    }

    #[test]
    fn autohide_taskbar_cache_isolates_monitors_and_invalidates() {
        let cache = Mutex::new(HashMap::new());
        let primary = make_rect(0, 0, 1920, 1080);
        let secondary = make_rect(1920, 0, 3840, 1080);
        let tertiary = make_rect(-1920, 0, 0, 1080);

        // Docked taskbar fast-path: work != monitor must never query or trim.
        let mut docked_work = make_rect(0, 0, 1920, 1040);
        let mut query_calls = 0usize;
        adjust_maximized_rect_with_query(&mut docked_work, primary, &cache, |_| {
            query_calls += 1;
            Some(3)
        });
        assert_eq!(query_calls, 0);
        assert_eq!(docked_work, make_rect(0, 0, 1920, 1040));

        // Primary monitor has a bottom autohide taskbar (edge 3) -> trims bottom by 1px.
        let mut p_work = primary;
        adjust_maximized_rect_with_query(&mut p_work, primary, &cache, |m| {
            query_calls += 1;
            assert_eq!(m, primary);
            Some(3)
        });
        assert_eq!(query_calls, 1);
        assert_eq!(p_work, make_rect(0, 0, 1920, 1079));

        // Secondary monitor has NO autohide taskbar -> must NEVER be trimmed.
        let mut s_work = secondary;
        adjust_maximized_rect_with_query(&mut s_work, secondary, &cache, |m| {
            query_calls += 1;
            assert_eq!(m, secondary);
            None
        });
        assert_eq!(query_calls, 2);
        assert_eq!(s_work, secondary);

        // Tertiary monitor has a left autohide taskbar (edge 0) -> trims left by 1px.
        let mut t_work = tertiary;
        adjust_maximized_rect_with_query(&mut t_work, tertiary, &cache, |m| {
            query_calls += 1;
            assert_eq!(m, tertiary);
            Some(0)
        });
        assert_eq!(query_calls, 3);
        assert_eq!(t_work, make_rect(-1919, 0, 0, 1080));

        // Repeat queries hit the per-monitor cache without invoking query_edge.
        let mut p_work2 = primary;
        let mut s_work2 = secondary;
        let mut t_work2 = tertiary;
        adjust_maximized_rect_with_query(&mut p_work2, primary, &cache, |_| {
            query_calls += 1;
            None
        });
        adjust_maximized_rect_with_query(&mut s_work2, secondary, &cache, |_| {
            query_calls += 1;
            Some(3)
        });
        adjust_maximized_rect_with_query(&mut t_work2, tertiary, &cache, |_| {
            query_calls += 1;
            Some(2)
        });
        assert_eq!(query_calls, 3);
        assert_eq!(p_work2, make_rect(0, 0, 1920, 1079));
        assert_eq!(s_work2, secondary);
        assert_eq!(t_work2, make_rect(-1919, 0, 0, 1080));

        // Clearing the cache re-queries and picks up the updated edge (top = 1).
        cache.lock().unwrap().clear();
        let mut p_work3 = primary;
        adjust_maximized_rect_with_query(&mut p_work3, primary, &cache, |_| {
            query_calls += 1;
            Some(1)
        });
        assert_eq!(query_calls, 4);
        assert_eq!(p_work3, make_rect(0, 1, 1920, 1080));

        // Right edge (2) trims right by 1px.
        let mut s_work3 = secondary;
        adjust_maximized_rect_with_query(&mut s_work3, secondary, &cache, |_| {
            query_calls += 1;
            Some(2)
        });
        assert_eq!(query_calls, 5);
        assert_eq!(s_work3, make_rect(1920, 0, 3839, 1080));
    }

    #[test]
    fn invalidate_global_autohide_taskbar_cache_clears_entries() {
        let mon = make_rect(10_000, 10_000, 11_920, 11_080);
        let key = monitor_rect_key(mon);
        {
            let mut map = autohide_taskbar_cache().lock().unwrap();
            map.insert(key, 3);
            assert_eq!(map.get(&key), Some(&3));
        }
        invalidate_autohide_taskbar_cache();
        let map = autohide_taskbar_cache().lock().unwrap();
        assert!(!map.contains_key(&key));
    }

    #[test]
    fn clipboard_clear_checked_handles_busy_cleared_and_changed() {
        let secret = "S3cret!Pass#2026";
        let expected = sha256_bytes(secret.as_bytes());
        let expected_hex = updater::sha256_hex(secret.as_bytes());
        assert_eq!(decode_sha256_hex(&expected_hex), Some(expected));
        assert_eq!(decode_sha256_hex(&expected_hex.to_uppercase()), Some(expected));
        assert_eq!(decode_sha256_hex("too-short"), None);
        assert_eq!(decode_sha256_hex(&"z".repeat(64)), None);

        // Busy when OpenClipboard fails — must NOT read, empty, or close.
        let mut closed = false;
        let mut emptied = false;
        let out_busy = clear_clipboard_checked_with_ops(
            &expected,
            || false,
            || panic!("must not read when OpenClipboard fails"),
            || {
                emptied = true;
                true
            },
            || {
                closed = true;
            },
        );
        assert_eq!(out_busy, ClipboardClearOutcome::Busy);
        assert!(!closed);
        assert!(!emptied);

        // Cleared when clipboard text matches expected SHA-256 — must empty AND close.
        let mut closed = false;
        let mut emptied = false;
        let out_cleared = clear_clipboard_checked_with_ops(
            &expected,
            || true,
            || Some(secret.to_string()),
            || {
                emptied = true;
                true
            },
            || {
                closed = true;
            },
        );
        assert_eq!(out_cleared, ClipboardClearOutcome::Cleared);
        assert!(emptied);
        assert!(closed);

        // Changed when clipboard text differs — must NOT empty, MUST close.
        let mut closed = false;
        let mut emptied = false;
        let out_changed = clear_clipboard_checked_with_ops(
            &expected,
            || true,
            || Some("something else copied by user".to_string()),
            || {
                emptied = true;
                true
            },
            || {
                closed = true;
            },
        );
        assert_eq!(out_changed, ClipboardClearOutcome::Changed);
        assert!(!emptied);
        assert!(closed);

        // Changed when clipboard has no text — must NOT empty, MUST close.
        let mut closed = false;
        let mut emptied = false;
        let out_empty = clear_clipboard_checked_with_ops(
            &expected,
            || true,
            || None,
            || {
                emptied = true;
                true
            },
            || {
                closed = true;
            },
        );
        assert_eq!(out_empty, ClipboardClearOutcome::Changed);
        assert!(!emptied);
        assert!(closed);
    }
}
