use std::cell::{Cell, RefCell};
use std::mem::size_of;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Instant;

use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWINDOWATTRIBUTE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, GetMonitorInfoW,
    InvalidateRect, MonitorFromRect, StretchDIBits, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DIB_RGB_COLORS, FF_SWISS, FW_NORMAL, HDC, HGDIOBJ, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SetActiveWindow, SetFocus,
};
use windows::Win32::UI::Shell::SetWindowSubclass;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetWindowLongPtrW, IsWindow, IsWindowVisible, KillTimer,
    LoadCursorW, RegisterClassExW, SendMessageW, SetForegroundWindow,
    SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW,
    ShowWindow, CS_DROPSHADOW, GWLP_USERDATA, HWND_TOP, IDC_ARROW, LWA_ALPHA, SET_WINDOW_POS_FLAGS, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_HIDE, SW_SHOW, WM_SETFONT, WNDCLASSEXW, WS_CHILD,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};
use windows_core::{w, HSTRING, PCWSTR};

use crate::theme::{theme_by_id, Color, ThemeId, ThemeTokens};
use crate::ui::layout::{scale_px, Rect};

use super::layout::build_popover_regions_with_scroll;
use super::render::{
    render_find_bar_bgra_ex_into, render_hover_preview_card_into,
    render_popover_bgra_scrolled_sel_into, render_status_pill_bgra_into, render_tooltip_bgra_into,
};
use super::{
    compute_anchored_popup_rect, compute_bookmark_edit_rect, compute_find_bar_edit_rect,
    compute_hover_preview_rect_at, compute_palette_edit_rect, compute_status_pill_rect,
    compute_tooltip_rect_dpi, compute_workspace_rename_edit_rect, find_bar_size,
    popover_preferred_size, status_pill_preferred_size, tooltip_preferred_size, HoverPreviewData,
    PopoverData, PopupAction, PopupKind, DWM_BORDER_COLOR_ATTR,
};

pub(super) const HOVER_CLASS_NAME: PCWSTR = w!("AnvilBrowserHoverPreview");
pub(super) const POPOVER_CLASS_NAME: PCWSTR = w!("AnvilBrowserPopover");
pub(super) const FIND_CLASS_NAME: PCWSTR = w!("AnvilBrowserFindBar");
pub(super) const STATUS_CLASS_NAME: PCWSTR = w!("AnvilBrowserStatusPill");
pub(super) const STATUS_PILL_ALPHA: u8 = 242;

use super::host_procs::{
    color_to_colorref, find_edit_subclass_proc, find_wnd_proc, hover_wnd_proc,
    interactive_region_indices, move_state_selection, palette_edit_subclass_proc,
    popover_wnd_proc, read_hwnd_text, status_wnd_proc,
};

pub(super) const FIND_EDIT_CTRL_ID: usize = 2001;
pub(super) const FIND_EDIT_SUBCLASS_ID: usize = 2;
pub(super) const PALETTE_EDIT_CTRL_ID: usize = 2002;
pub(super) const PALETTE_EDIT_SUBCLASS_ID: usize = 3;
pub(super) const TIMER_ID_POPUP_ANIM: usize = 10;
pub(super) const TIMER_ID_FIND_DEBOUNCE: usize = 11;
pub(super) const FIND_DEBOUNCE_MS: u32 = 120;
pub(super) const POPUP_ANIM_FRAME_MS: u32 = 16;
pub(super) const POPUP_ANIM_DURATION_MS: u64 = 135;
pub(super) const POPUP_START_ALPHA: u8 = 20;

#[derive(Debug, Clone, Copy)]

pub(super) struct PopupRevealAnim {
    pub(super) start_time: Instant,
    pub(super) duration_ms: u64,
    pub(super) target_rect: Rect,
    pub(super) slide_y: i32,
    pub(super) active: bool,
}

impl PopupRevealAnim {
    pub(super) fn inactive() -> Self {
        Self {
            start_time: Instant::now(),
            duration_ms: POPUP_ANIM_DURATION_MS,
            target_rect: Rect::ZERO,
            slide_y: 0,
            active: false,
        }
    }

    pub(super) fn begin(&mut self, target_rect: Rect, slide_y: i32) {
        self.start_time = Instant::now();
        self.duration_ms = POPUP_ANIM_DURATION_MS;
        self.target_rect = target_rect;
        self.slide_y = slide_y;
        self.active = true;
    }

    pub(super) fn cancel(&mut self) {
        self.active = false;
    }

    /// Returns `Some((alpha, rect, finished))` when an animation step should be applied.
    pub(super) fn step(&mut self) -> Option<(u8, Rect, bool)> {
        if !self.active {
            return None;
        }
        let elapsed_ms = self.start_time.elapsed().as_secs_f32() * 1000.0;
        let progress = (elapsed_ms / (self.duration_ms.max(1) as f32)).clamp(0.0, 1.0);
        if progress >= 1.0 {
            self.active = false;
            Some((255, self.target_rect, true))
        } else {
            let eased = crate::ui::anim::ease_out_cubic(progress);
            let span = (255 - POPUP_START_ALPHA) as f32;
            let alpha = (POPUP_START_ALPHA as f32 + span * eased)
                .round()
                .clamp(POPUP_START_ALPHA as f32, 255.0) as u8;
            let y_off = ((self.slide_y as f32) * (1.0 - eased)).round() as i32;
            let r = Rect::new(
                self.target_rect.x,
                self.target_rect.y + y_off,
                self.target_rect.w,
                self.target_rect.h,
            );
            Some((alpha, r, false))
        }
    }
}

pub(super) fn apply_reveal_start(
    hwnd: HWND,
    insert_after: Option<HWND>,
    target: Rect,
    slide_y: i32,
    swp_flags: SET_WINDOW_POS_FLAGS,
) {
    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), POPUP_START_ALPHA, LWA_ALPHA);
        let _ = SetWindowPos(
            hwnd,
            insert_after,
            target.x,
            target.y + slide_y,
            target.w,
            target.h,
            swp_flags,
        );
        let _ = SetTimer(Some(hwnd), TIMER_ID_POPUP_ANIM, POPUP_ANIM_FRAME_MS, None);
    }
}

pub(super) fn apply_reveal_step(hwnd: HWND, step: Option<(u8, Rect, bool)>) {
    let Some((alpha, rect, finished)) = step else {
        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            let _ = KillTimer(Some(hwnd), TIMER_ID_POPUP_ANIM);
        }
        return;
    };
    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
        let _ = SetWindowPos(
            hwnd,
            None,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        if finished {
            let _ = KillTimer(Some(hwnd), TIMER_ID_POPUP_ANIM);
        }
    }
}

pub(super) fn stop_reveal_timer(hwnd: HWND) {
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_ID_POPUP_ANIM);
    }
}

pub(super) fn stop_find_debounce_timer(hwnd: HWND) {
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_ID_FIND_DEBOUNCE);
    }
}

pub(super) const EM_GETSEL: u32 = 0x00B0;
pub(super) const EM_SETSEL: u32 = 0x00B1;
pub(super) const EM_REPLACESEL: u32 = 0x00C2;
pub(super) const EM_SETCUEBANNER: u32 = 0x1501;
pub(super) const EN_CHANGE: u32 = 0x0300;
pub(super) const ES_AUTOHSCROLL: u32 = 0x0080;
pub(super) const ES_LEFT: u32 = 0x0000;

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
    let text = read_hwnd_text(hwnd);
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
        let _ = SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(del_from)), Some(LPARAM(del_to as isize)));
        let _ = SendMessageW(
            hwnd,
            EM_REPLACESEL,
            Some(WPARAM(1)),
            Some(LPARAM(empty.as_ptr() as isize)),
        );
    }
}

pub(super) struct HoverState {
    pub(super) bgra: Vec<u8>,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) anim: PopupRevealAnim,
}

pub(super) struct StatusState {
    pub(super) bgra: Vec<u8>,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) last_text: String,
    pub(super) theme_id: ThemeId,
    pub(super) dpi_scale: f32,
}

pub(super) struct PopoverState {
    pub(super) owner_hwnd: HWND,
    pub(super) palette_edit_hwnd: HWND,
    pub(super) palette_edit_style: FindEditStyle,
    pub(super) palette_suppress_en_change: bool,
    pub(super) kind: Option<PopupKind>,
    pub(super) data: Option<PopoverData>,
    pub(super) anchor_rect: Rect,
    pub(super) theme_id: ThemeId,
    pub(super) dpi_scale: f32,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) hovered_idx: Option<usize>,
    pub(super) selected_idx: Option<usize>,
    pub(super) scroll_offset: i32,
    pub(super) max_scroll: i32,
    pub(super) wheel_accum: i32,
    pub(super) tracking_leave: bool,
    pub(super) opened_at: Option<Instant>,
    pub(super) reasserted_focus: bool,
    pub(super) bgra: Vec<u8>,
    pub(super) anim: PopupRevealAnim,
    pub(super) action_tx: Sender<PopupAction>,
    pub(super) wake_ui: Arc<dyn Fn() + Send + Sync>,
    pub(super) open_flag: Rc<Cell<bool>>,
    pub(super) last_deactivated: Rc<RefCell<Option<(PopupKind, Instant)>>>,
}

pub(super) struct FindEditStyle {
    pub(super) brush: Cell<isize>,
    pub(super) font: Cell<isize>,
    pub(super) bg_color: Cell<u32>,
    pub(super) fg_color: Cell<u32>,
}

impl FindEditStyle {
    pub(super) fn new() -> Self {
        Self {
            brush: Cell::new(0),
            font: Cell::new(0),
            bg_color: Cell::new(0),
            fg_color: Cell::new(0x00FF_FFFF),
        }
    }

    pub(super) fn apply(&self, edit: HWND, theme: &ThemeTokens, dpi_scale: f32) {
        let fallback = if theme.is_dark {
            Color::hex(0x000000)
        } else {
            Color::hex(0xFFFFFF)
        };
        let base_bg = theme.bg.opaque_over(fallback);
        let pop_bg = theme.pop_bg.opaque_over(base_bg);
        let input_bg = theme.input_bg.opaque_over(pop_bg);
        let bg_ref = color_to_colorref(input_bg);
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

        let font_h = -(scale_px(12, dpi_scale).max(10));
        let new_font = unsafe {
            CreateFontW(
                font_h,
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
                    edit,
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
        if unsafe { IsWindow(Some(edit)).as_bool() } {
            unsafe {
                let _ = InvalidateRect(Some(edit), None, true);
            }
        }
    }

    pub(super) fn destroy(&self, edit: HWND) {
        let old_font = self.font.replace(0);
        if old_font != 0 {
            if unsafe { IsWindow(Some(edit)).as_bool() } {
                unsafe {
                    let _ = SendMessageW(edit, WM_SETFONT, Some(WPARAM(0)), Some(LPARAM(0)));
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

impl Drop for FindEditStyle {
    fn drop(&mut self) {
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

pub(super) struct FindBarState {
    pub(super) edit_hwnd: HWND,
    pub(super) edit_style: FindEditStyle,
    pub(super) theme_id: ThemeId,
    pub(super) dpi_scale: f32,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) hovered_btn: Option<usize>,
    pub(super) case_sensitive: bool,
    pub(super) match_current: usize,
    pub(super) match_total: usize,
    pub(super) last_query_nonempty: bool,
    pub(super) tracking_leave: bool,
    pub(super) suppress_en_change: bool,
    pub(super) debounce_pending: bool,
    pub(super) bgra: Vec<u8>,
    pub(super) anim: PopupRevealAnim,
    pub(super) action_tx: Sender<PopupAction>,
    pub(super) wake_ui: Arc<dyn Fn() + Send + Sync>,
}

impl FindBarState {
    pub(super) fn match_text(&self) -> String {
        if !self.last_query_nonempty {
            String::new()
        } else if self.match_total == 0 {
            "0/0".to_string()
        } else {
            format!("{}/{}", self.match_current.min(self.match_total), self.match_total)
        }
    }
}

pub struct PopupHost {
    pub(super) hover_hwnd: HWND,
    pub(super) popover_hwnd: HWND,
    pub(super) find_hwnd: HWND,
    pub(super) status_hwnd: HWND,
    pub(super) hover_dwm_theme: Cell<Option<ThemeId>>,
    pub(super) popover_dwm_theme: Cell<Option<ThemeId>>,
    pub(super) find_dwm_theme: Cell<Option<ThemeId>>,
    pub(super) status_dwm_theme: Cell<Option<ThemeId>>,
    pub(super) popover_open_flag: Rc<Cell<bool>>,
    pub(super) hover_visible_flag: Rc<Cell<bool>>,
    pub(super) find_visible_flag: Rc<Cell<bool>>,
    pub(super) status_visible_flag: Cell<bool>,
    pub(super) animations_enabled: Cell<bool>,
    pub(super) last_deactivated: Rc<RefCell<Option<(PopupKind, Instant)>>>,
    pub(super) popover_kind: RefCell<Option<PopupKind>>,
    pub(super) destroyed: Cell<bool>,
}

impl PopupHost {
    pub fn new(
        owner_hwnd: isize,
        initial_theme: ThemeId,
        action_tx: Sender<PopupAction>,
        wake_ui: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        let hmod = unsafe { GetModuleHandleW(None) }
            .map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
        let hinst = HINSTANCE(hmod.0);
        let owner = HWND(owner_hwnd as *mut _);

        register_popup_class(HOVER_CLASS_NAME, hinst, hover_wnd_proc, false);
        register_popup_class(POPOVER_CLASS_NAME, hinst, popover_wnd_proc, false);
        register_popup_class(FIND_CLASS_NAME, hinst, find_wnd_proc, false);
        register_popup_class(STATUS_CLASS_NAME, hinst, status_wnd_proc, false);

        let hover_hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
                HOVER_CLASS_NAME,
                w!(""),
                WS_POPUP,
                0,
                0,
                248,
                174,
                Some(owner),
                None,
                Some(hinst),
                None,
            )
        }
        .map_err(|e| format!("CreateWindowExW hover failed: {e}"))?;

        let popover_hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                POPOVER_CLASS_NAME,
                w!(""),
                WS_POPUP,
                0,
                0,
                260,
                200,
                Some(owner),
                None,
                Some(hinst),
                None,
            )
        }
        .map_err(|e| {
            unsafe {
                let _ = DestroyWindow(hover_hwnd);
            }
            format!("CreateWindowExW popover failed: {e}")
        })?;

        let find_hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                FIND_CLASS_NAME,
                w!(""),
                WS_POPUP,
                0,
                0,
                312,
                40,
                Some(owner),
                None,
                Some(hinst),
                None,
            )
        }
        .map_err(|e| {
            unsafe {
                let _ = DestroyWindow(hover_hwnd);
                let _ = DestroyWindow(popover_hwnd);
            }
            format!("CreateWindowExW find bar failed: {e}")
        })?;

        let status_hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
                STATUS_CLASS_NAME,
                w!(""),
                WS_POPUP,
                0,
                0,
                200,
                24,
                Some(owner),
                None,
                Some(hinst),
                None,
            )
        }
        .map_err(|e| {
            unsafe {
                let _ = DestroyWindow(hover_hwnd);
                let _ = DestroyWindow(popover_hwnd);
                let _ = DestroyWindow(find_hwnd);
            }
            format!("CreateWindowExW status pill failed: {e}")
        })?;

        let palette_edit = unsafe {
            CreateWindowExW(
                windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0),
                w!("EDIT"),
                w!(""),
                WS_CHILD
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                        ES_LEFT | ES_AUTOHSCROLL,
                    ),
                36,
                14,
                480,
                26,
                Some(popover_hwnd),
                Some(windows::Win32::UI::WindowsAndMessaging::HMENU(
                    PALETTE_EDIT_CTRL_ID as *mut _,
                )),
                Some(hinst),
                None,
            )
        }
        .map_err(|e| {
            unsafe {
                let _ = DestroyWindow(hover_hwnd);
                let _ = DestroyWindow(popover_hwnd);
                let _ = DestroyWindow(find_hwnd);
                let _ = DestroyWindow(status_hwnd);
            }
            format!("CreateWindowExW palette EDIT failed: {e}")
        })?;

        let _ = unsafe {
            SetWindowSubclass(
                palette_edit,
                Some(palette_edit_subclass_proc),
                PALETTE_EDIT_SUBCLASS_ID,
                popover_hwnd.0 as usize,
            )
        };
        let palette_cue = HSTRING::from("Komut, sekme veya yer imi ara...");
        unsafe {
            let _ = SendMessageW(
                palette_edit,
                EM_SETCUEBANNER,
                Some(WPARAM(1)),
                Some(LPARAM(palette_cue.as_ptr() as isize)),
            );
        }

        let find_edit = unsafe {
            CreateWindowExW(
                windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0),
                w!("EDIT"),
                w!(""),
                WS_CHILD
                    | WS_VISIBLE
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                        ES_LEFT | ES_AUTOHSCROLL,
                    ),
                8,
                8,
                180,
                24,
                Some(find_hwnd),
                Some(windows::Win32::UI::WindowsAndMessaging::HMENU(
                    FIND_EDIT_CTRL_ID as *mut _,
                )),
                Some(hinst),
                None,
            )
        }
        .map_err(|e| {
            unsafe {
                let _ = DestroyWindow(hover_hwnd);
                let _ = DestroyWindow(popover_hwnd);
                let _ = DestroyWindow(find_hwnd);
                let _ = DestroyWindow(status_hwnd);
            }
            format!("CreateWindowExW find EDIT failed: {e}")
        })?;

        let _ = unsafe {
            SetWindowSubclass(
                find_edit,
                Some(find_edit_subclass_proc),
                FIND_EDIT_SUBCLASS_ID,
                find_hwnd.0 as usize,
            )
        };
        let find_cue = HSTRING::from("Sayfada bul...");
        unsafe {
            let _ = SendMessageW(
                find_edit,
                EM_SETCUEBANNER,
                Some(WPARAM(1)),
                Some(LPARAM(find_cue.as_ptr() as isize)),
            );
        }

        let popover_open_flag = Rc::new(Cell::new(false));
        let hover_visible_flag = Rc::new(Cell::new(false));
        let find_visible_flag = Rc::new(Cell::new(false));
        let last_deactivated = Rc::new(RefCell::new(None));

        let hover_state = Box::new(RefCell::new(HoverState {
            bgra: Vec::new(),
            width: 0,
            height: 0,
            anim: PopupRevealAnim::inactive(),
        }));
        let popover_state = Box::new(RefCell::new(PopoverState {
            owner_hwnd: owner,
            palette_edit_hwnd: palette_edit,
            palette_edit_style: FindEditStyle::new(),
            palette_suppress_en_change: false,
            kind: None,
            data: None,
            anchor_rect: Rect::ZERO,
            theme_id: initial_theme,
            dpi_scale: 1.0,
            width: 0,
            height: 0,
            hovered_idx: None,
            selected_idx: None,
            scroll_offset: 0,
            max_scroll: 0,
            wheel_accum: 0,
            tracking_leave: false,
            opened_at: None,
            reasserted_focus: false,
            bgra: Vec::new(),
            anim: PopupRevealAnim::inactive(),
            action_tx: action_tx.clone(),
            wake_ui: Arc::clone(&wake_ui),
            open_flag: Rc::clone(&popover_open_flag),
            last_deactivated: Rc::clone(&last_deactivated),
        }));
        let find_state = Box::new(RefCell::new(FindBarState {
            edit_hwnd: find_edit,
            edit_style: FindEditStyle::new(),
            theme_id: initial_theme,
            dpi_scale: 1.0,
            width: 0,
            height: 0,
            hovered_btn: None,
            case_sensitive: false,
            match_current: 0,
            match_total: 0,
            last_query_nonempty: false,
            tracking_leave: false,
            suppress_en_change: false,
            debounce_pending: false,
            bgra: Vec::new(),
            anim: PopupRevealAnim::inactive(),
            action_tx,
            wake_ui,
        }));

        let status_state = Box::new(RefCell::new(StatusState {
            bgra: Vec::new(),
            width: 0,
            height: 0,
            last_text: String::new(),
            theme_id: initial_theme,
            dpi_scale: 1.0,
        }));

        unsafe {
            SetWindowLongPtrW(hover_hwnd, GWLP_USERDATA, Box::into_raw(hover_state) as isize);
            SetWindowLongPtrW(
                popover_hwnd,
                GWLP_USERDATA,
                Box::into_raw(popover_state) as isize,
            );
            SetWindowLongPtrW(find_hwnd, GWLP_USERDATA, Box::into_raw(find_state) as isize);
            SetWindowLongPtrW(status_hwnd, GWLP_USERDATA, Box::into_raw(status_state) as isize);
            let _ = SetLayeredWindowAttributes(hover_hwnd, COLORREF(0), 255, LWA_ALPHA);
            let _ = SetLayeredWindowAttributes(popover_hwnd, COLORREF(0), 255, LWA_ALPHA);
            let _ = SetLayeredWindowAttributes(find_hwnd, COLORREF(0), 255, LWA_ALPHA);
            let _ = SetLayeredWindowAttributes(
                status_hwnd,
                COLORREF(0),
                STATUS_PILL_ALPHA,
                LWA_ALPHA,
            );
        }

        let init_tok = theme_by_id(initial_theme);
        apply_popup_dwm(hover_hwnd, init_tok);
        apply_popup_dwm(popover_hwnd, init_tok);
        apply_popup_dwm(find_hwnd, init_tok);
        apply_popup_dwm(status_hwnd, init_tok);

        Ok(Self {
            hover_hwnd,
            popover_hwnd,
            find_hwnd,
            status_hwnd,
            hover_dwm_theme: Cell::new(Some(initial_theme)),
            popover_dwm_theme: Cell::new(Some(initial_theme)),
            find_dwm_theme: Cell::new(Some(initial_theme)),
            status_dwm_theme: Cell::new(Some(initial_theme)),
            popover_open_flag,
            hover_visible_flag,
            find_visible_flag,
            status_visible_flag: Cell::new(false),
            animations_enabled: Cell::new(true),
            last_deactivated,
            popover_kind: RefCell::new(None),
            destroyed: Cell::new(false),
        })
    }

    pub fn set_animations_enabled(&self, enabled: bool) {
        self.animations_enabled.set(enabled);
        if !enabled && !self.destroyed.get() {
            for hwnd in [self.hover_hwnd, self.popover_hwnd, self.find_hwnd] {
                stop_reveal_timer(hwnd);
            }
            if let Some(target) = with_state::<HoverState, _>(self.hover_hwnd, |st| {
                let was = st.anim.active;
                st.anim.cancel();
                was.then_some(st.anim.target_rect)
            })
            .flatten()
            {
                apply_reveal_step(self.hover_hwnd, Some((255, target, true)));
            }
            if let Some(target) = with_state::<PopoverState, _>(self.popover_hwnd, |st| {
                let was = st.anim.active;
                st.anim.cancel();
                was.then_some(st.anim.target_rect)
            })
            .flatten()
            {
                apply_reveal_step(self.popover_hwnd, Some((255, target, true)));
            }
            if let Some(target) = with_state::<FindBarState, _>(self.find_hwnd, |st| {
                let was = st.anim.active;
                st.anim.cancel();
                was.then_some(st.anim.target_rect)
            })
            .flatten()
            {
                apply_reveal_step(self.find_hwnd, Some((255, target, true)));
            }
        }
    }

    pub fn show_hover_preview_at(
        &self,
        screen_rect: Rect,
        data: HoverPreviewData,
        theme: &ThemeTokens,
        dpi_scale: f32,
        below_anchor: bool,
    ) {
        if self.destroyed.get() {
            return;
        }
        let mon = monitor_work_bounds(screen_rect);
        let target = compute_hover_preview_rect_at(screen_rect, mon, dpi_scale, below_anchor);
        let w = target.w.max(1) as u32;
        let h = target.h.max(1) as u32;

        let was_visible = self.hover_visible_flag.get();
        let animate = self.animations_enabled.get();
        let slide_y = scale_px(5, dpi_scale);
        let anim_active = with_state::<HoverState, _>(self.hover_hwnd, |st| {
            render_hover_preview_card_into(&data, theme, dpi_scale, w, h, &mut st.bgra);
            st.width = w;
            st.height = h;
            if !was_visible && animate {
                st.anim.begin(target, slide_y);
            } else if !animate {
                st.anim.cancel();
            } else if st.anim.active {
                st.anim.target_rect = target;
            }
            st.anim.active
        })
        .unwrap_or(false);
        ensure_popup_dwm(self.hover_hwnd, &self.hover_dwm_theme, theme);
        if !was_visible && animate {
            apply_reveal_start(
                self.hover_hwnd,
                None,
                target,
                slide_y,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        } else if !anim_active {
            stop_reveal_timer(self.hover_hwnd);
            unsafe {
                let _ = SetLayeredWindowAttributes(self.hover_hwnd, COLORREF(0), 255, LWA_ALPHA);
                let _ = SetWindowPos(
                    self.hover_hwnd,
                    None,
                    target.x,
                    target.y,
                    target.w,
                    target.h,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
        unsafe {
            let _ = InvalidateRect(Some(self.hover_hwnd), None, false);
        }
        self.hover_visible_flag.set(true);
    }

    pub fn show_hover_preview(
        &self,
        screen_rect: Rect,
        data: HoverPreviewData,
        theme: &ThemeTokens,
        dpi_scale: f32,
    ) {
        self.show_hover_preview_at(screen_rect, data, theme, dpi_scale, false);
    }

    pub fn show_tooltip(
        &self,
        screen_rect: Rect,
        text: &str,
        theme: &ThemeTokens,
        dpi_scale: f32,
    ) {
        if self.destroyed.get() || text.trim().is_empty() {
            return;
        }
        let (tw, th) = tooltip_preferred_size(text, dpi_scale);
        let mon = monitor_work_bounds(screen_rect);
        let target = compute_tooltip_rect_dpi(screen_rect, tw, th, mon, dpi_scale);
        let w = target.w.max(1) as u32;
        let h = target.h.max(1) as u32;
        let was_visible = self.hover_visible_flag.get();
        let animate = self.animations_enabled.get();
        let slide_y = scale_px(5, dpi_scale);
        let anim_active = with_state::<HoverState, _>(self.hover_hwnd, |st| {
            render_tooltip_bgra_into(text, theme, dpi_scale, w, h, &mut st.bgra);
            st.width = w;
            st.height = h;
            if !was_visible && animate {
                st.anim.begin(target, slide_y);
            } else if !animate {
                st.anim.cancel();
            } else if st.anim.active {
                st.anim.target_rect = target;
            }
            st.anim.active
        })
        .unwrap_or(false);
        ensure_popup_dwm(self.hover_hwnd, &self.hover_dwm_theme, theme);
        if !was_visible && animate {
            apply_reveal_start(
                self.hover_hwnd,
                None,
                target,
                slide_y,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        } else if !anim_active {
            stop_reveal_timer(self.hover_hwnd);
            unsafe {
                let _ = SetLayeredWindowAttributes(self.hover_hwnd, COLORREF(0), 255, LWA_ALPHA);
                let _ = SetWindowPos(
                    self.hover_hwnd,
                    None,
                    target.x,
                    target.y,
                    target.w,
                    target.h,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
        unsafe {
            let _ = InvalidateRect(Some(self.hover_hwnd), None, false);
        }
        self.hover_visible_flag.set(true);
    }

    pub fn hide_hover_preview(&self) {
        if self.destroyed.get() {
            return;
        }
        with_state::<HoverState, _>(self.hover_hwnd, |st| {
            st.anim.cancel();
        });
        stop_reveal_timer(self.hover_hwnd);
        if unsafe { IsWindow(Some(self.hover_hwnd)).as_bool() } {
            unsafe {
                let _ = ShowWindow(self.hover_hwnd, SW_HIDE);
            }
        }
        self.hover_visible_flag.set(false);
    }

    pub fn is_hover_visible(&self) -> bool {
        self.hover_visible_flag.get()
    }

    pub fn show_status_pill(
        &self,
        viewport_screen_rect: Rect,
        text: &str,
        theme: &ThemeTokens,
        dpi_scale: f32,
    ) {
        if self.destroyed.get() {
            return;
        }
        let trimmed = text.trim();
        if trimmed.is_empty() || viewport_screen_rect.is_empty() {
            self.hide_status_pill();
            return;
        }
        let (pw, ph) = status_pill_preferred_size(trimmed, viewport_screen_rect.w, dpi_scale);
        let target = compute_status_pill_rect(viewport_screen_rect, pw, ph, dpi_scale);
        if target.is_empty() {
            self.hide_status_pill();
            return;
        }
        let w = target.w.max(1) as u32;
        let h = target.h.max(1) as u32;
        let (needs_paint, needs_dwm) = with_state::<StatusState, _>(self.status_hwnd, |st| {
            let theme_changed = st.theme_id != theme.id;
            let same = !theme_changed
                && (dpi_scale - st.dpi_scale).abs() <= 0.001
                && st.width == w
                && st.height == h
                && st.last_text == trimmed;
            if same {
                return (false, false);
            }
            render_status_pill_bgra_into(trimmed, theme, dpi_scale, w, h, &mut st.bgra);
            st.width = w;
            st.height = h;
            st.last_text.clear();
            st.last_text.push_str(trimmed);
            st.theme_id = theme.id;
            st.dpi_scale = dpi_scale;
            (true, theme_changed)
        })
        .unwrap_or((false, false));

        if needs_dwm {
            ensure_popup_dwm(self.status_hwnd, &self.status_dwm_theme, theme);
        }
        unsafe {
            let _ = SetLayeredWindowAttributes(
                self.status_hwnd,
                COLORREF(0),
                STATUS_PILL_ALPHA,
                LWA_ALPHA,
            );
            let _ = SetWindowPos(
                self.status_hwnd,
                Some(HWND_TOP),
                target.x,
                target.y,
                target.w,
                target.h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            if needs_paint {
                let _ = InvalidateRect(Some(self.status_hwnd), None, false);
            }
        }
        self.status_visible_flag.set(true);
    }

    pub fn hide_status_pill(&self) {
        if self.destroyed.get() || !self.status_visible_flag.get() {
            return;
        }
        if unsafe { IsWindow(Some(self.status_hwnd)).as_bool() } {
            unsafe {
                let _ = ShowWindow(self.status_hwnd, SW_HIDE);
            }
        }
        self.status_visible_flag.set(false);
    }

    pub fn show_popover(
        &self,
        kind: PopupKind,
        screen_rect: Rect,
        data: PopoverData,
        theme: &ThemeTokens,
        dpi_scale: f32,
    ) {
        if self.destroyed.get() {
            return;
        }
        if matches!(kind, PopupKind::Autocomplete) && data.autocomplete_items.is_empty() {
            self.hide_popover();
            return;
        }
        let is_auto = matches!(kind, PopupKind::Autocomplete);
        let is_palette = matches!(kind, PopupKind::CommandPalette | PopupKind::TabSearch { .. });
        let is_bookmark = matches!(kind, PopupKind::BookmarkPopover(_));
        let is_ws_rename = matches!(
            kind,
            PopupKind::WorkspaceContextMenu { renaming: true, .. }
                | PopupKind::TabGroupContextMenu { renaming: true, .. }
        );
        let uses_edit = is_palette || is_bookmark || is_ws_rename;
        let (pref_w, pref_h) = if is_auto {
            let (_, h) = popover_preferred_size(&kind, &data, dpi_scale);
            (screen_rect.w.max(scale_px(280, dpi_scale)), h)
        } else if is_palette {
            let (pw, ph) = popover_preferred_size(&kind, &data, dpi_scale);
            let clamped_w = if screen_rect.w > 0 {
                pw.min(screen_rect.w.max(scale_px(200, dpi_scale)))
            } else {
                pw
            };
            (clamped_w, ph)
        } else {
            popover_preferred_size(&kind, &data, dpi_scale)
        };
        let mon = monitor_work_bounds(screen_rect);
        let target = compute_anchored_popup_rect(screen_rect, pref_w, pref_h, mon);
        let w = target.w.max(1) as u32;
        let h = target.h.max(1) as u32;
        let (regions, max_scroll, _) =
            build_popover_regions_with_scroll(&kind, &data, w as i32, h as i32, dpi_scale, 0);
        let init_sel = if is_palette {
            interactive_region_indices(&kind, &regions).into_iter().next()
        } else if matches!(kind, PopupKind::TabSwitcher { .. }) {
            regions.iter().position(|r| {
                matches!(
                    r.kind,
                    super::RegionKind::TabSwitcherCard {
                        is_selected: true,
                        ..
                    }
                )
            })
        } else if matches!(kind, PopupKind::PasswordsPopover) {
            regions
                .iter()
                .position(|r| matches!(r.action, Some(PopupAction::AutofillPassword(_))))
        } else {
            None
        };

        let was_visible = self.popover_open_flag.get();
        let animate = self.animations_enabled.get();
        let slide_y = scale_px(7, dpi_scale);

        let palette_edit = with_state::<PopoverState, _>(self.popover_hwnd, |st| {
            let kind_changed = st.kind.as_ref().is_none_or(|prev| !prev.same_slot(&kind));
            if let Some(PopupKind::PermissionPopover(prev_perm)) = st.kind.as_ref() {
                let same_perm = matches!(
                    &kind,
                    PopupKind::PermissionPopover(next_perm)
                        if next_perm.request_id == prev_perm.request_id
                );
                if !same_perm {
                    let _ = st
                        .action_tx
                        .send(PopupAction::PermissionDismissed(prev_perm.request_id));
                    (st.wake_ui)();
                }
            }
            let style_dirty = st.theme_id != theme.id
                || (dpi_scale - st.dpi_scale).abs() > 0.001
                || st.palette_edit_style.font.get() == 0;
            render_popover_bgra_scrolled_sel_into(
                &kind,
                &data,
                theme,
                dpi_scale,
                w,
                h,
                None,
                init_sel,
                0,
                &mut st.bgra,
            );
            st.kind = Some(kind.clone());
            st.data = Some(data);
            st.anchor_rect = screen_rect;
            st.theme_id = theme.id;
            st.dpi_scale = dpi_scale;
            st.width = w;
            st.height = h;
            st.hovered_idx = None;
            st.selected_idx = init_sel;
            st.scroll_offset = 0;
            st.max_scroll = max_scroll;
            st.wheel_accum = 0;
            st.opened_at = if is_auto { None } else { Some(Instant::now()) };
            st.reasserted_focus = false;
            if uses_edit {
                if style_dirty {
                    st.palette_edit_style
                        .apply(st.palette_edit_hwnd, theme, dpi_scale);
                }
                let cue_text = match &kind {
                    PopupKind::CommandPalette => "Komut, sekme veya yer imi ara...",
                    PopupKind::TabSearch { .. } => "Açık ve kapatılan sekmelerde ara...",
                    PopupKind::BookmarkPopover(bm) if bm.creating_folder => "Yeni klasör adı...",
                    PopupKind::BookmarkPopover(_) => "Yer imi başlığı...",
                    PopupKind::WorkspaceContextMenu { renaming: true, .. } => {
                        "Çalışma alanı adı..."
                    }
                    PopupKind::TabGroupContextMenu { renaming: true, .. } => "Grup adı...",
                    _ => "",
                };
                let cue = HSTRING::from(cue_text);
                unsafe {
                    let _ = SendMessageW(
                        st.palette_edit_hwnd,
                        EM_SETCUEBANNER,
                        Some(WPARAM(1)),
                        Some(LPARAM(cue.as_ptr() as isize)),
                    );
                }
                if kind_changed || !was_visible || is_ws_rename {
                    let init_text = match &kind {
                        PopupKind::BookmarkPopover(bm) => {
                            if bm.creating_folder {
                                bm.new_folder_name.as_str()
                            } else {
                                bm.title.as_str()
                            }
                        }
                        PopupKind::WorkspaceContextMenu {
                            renaming: true,
                            name_draft,
                            ..
                        }
                        | PopupKind::TabGroupContextMenu {
                            renaming: true,
                            name_draft,
                            ..
                        } => name_draft.as_str(),
                        PopupKind::TabSearch { query } => query.as_str(),
                        _ => "",
                    };
                    st.palette_suppress_en_change = true;
                    unsafe {
                        let _ = SetWindowTextW(st.palette_edit_hwnd, &HSTRING::from(init_text));
                    }
                    st.palette_suppress_en_change = false;
                }
            }
            if !was_visible && animate {
                st.anim.begin(target, slide_y);
            } else {
                st.anim.cancel();
            }
            st.palette_edit_hwnd
        });
        if let Ok(mut slot) = self.popover_kind.try_borrow_mut() {
            *slot = Some(kind);
        }
        if let Ok(mut slot) = self.last_deactivated.try_borrow_mut() {
            *slot = None;
        }
        self.popover_open_flag.set(true);

        ensure_popup_dwm(self.popover_hwnd, &self.popover_dwm_theme, theme);
        let flags = if is_auto {
            SWP_NOACTIVATE | SWP_SHOWWINDOW
        } else {
            SWP_SHOWWINDOW
        };
        if !was_visible && animate {
            apply_reveal_start(self.popover_hwnd, Some(HWND_TOP), target, slide_y, flags);
        } else {
            stop_reveal_timer(self.popover_hwnd);
            unsafe {
                let _ = SetLayeredWindowAttributes(self.popover_hwnd, COLORREF(0), 255, LWA_ALPHA);
                let _ = SetWindowPos(
                    self.popover_hwnd,
                    Some(HWND_TOP),
                    target.x,
                    target.y,
                    target.w,
                    target.h,
                    flags,
                );
            }
        }
        if let Some(pe) = palette_edit {
            unsafe {
                if uses_edit {
                    let er = if is_bookmark {
                        compute_bookmark_edit_rect(w as i32, dpi_scale)
                    } else if is_ws_rename {
                        compute_workspace_rename_edit_rect(w as i32, dpi_scale)
                    } else {
                        compute_palette_edit_rect(w as i32, dpi_scale)
                    };
                    let _ = SetWindowPos(
                        pe,
                        None,
                        er.x,
                        er.y,
                        er.w,
                        er.h,
                        SWP_NOZORDER | SWP_SHOWWINDOW,
                    );
                } else {
                    let _ = ShowWindow(pe, SW_HIDE);
                }
            }
        }
        if !is_auto && unsafe { IsWindow(Some(self.popover_hwnd)).as_bool() } {
            unsafe {
                let _ = SetForegroundWindow(self.popover_hwnd);
                let _ = SetActiveWindow(self.popover_hwnd);
                if uses_edit {
                    if let Some(pe) = palette_edit {
                        let _ = SetFocus(Some(pe));
                        if is_bookmark || is_ws_rename {
                            let _ = SendMessageW(pe, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                        }
                    }
                } else {
                    let _ = SetFocus(Some(self.popover_hwnd));
                }
            }
        }
        unsafe {
            let _ = InvalidateRect(Some(self.popover_hwnd), None, false);
        }
    }

    pub fn refresh_popover_if_open(
        &self,
        only_kind: Option<&PopupKind>,
        data: PopoverData,
        theme: &ThemeTokens,
        dpi_scale: f32,
    ) {
        if self.destroyed.get() || !self.popover_open_flag.get() {
            return;
        }
        let updated = with_state::<PopoverState, _>(self.popover_hwnd, |st| {
            let kind_slot_match = match (&st.kind, only_kind) {
                (Some(cur), Some(expected)) => cur.same_slot(expected),
                (Some(_), None) => true,
                (None, _) => false,
            };
            if !kind_slot_match {
                return None;
            }
            let prev_bm_creating = match st.kind.as_ref() {
                Some(PopupKind::BookmarkPopover(bm)) => Some(bm.creating_folder),
                _ => None,
            };
            let prev_ws_renaming = match st.kind.as_ref() {
                Some(PopupKind::WorkspaceContextMenu {
                    workspace_id,
                    renaming,
                    ..
                }) => Some((*workspace_id, *renaming)),
                _ => None,
            };
            let prev_grp_renaming = match st.kind.as_ref() {
                Some(PopupKind::TabGroupContextMenu {
                    group_id,
                    renaming,
                    ..
                }) => Some((*group_id, *renaming)),
                _ => None,
            };
            if let Some(expected) = only_kind {
                if matches!(
                    expected,
                    PopupKind::DownloadsPopover(_)
                        | PopupKind::MediaHubPopover
                        | PopupKind::BookmarkPopover(_)
                        | PopupKind::BookmarkFolderPopover { .. }
                        | PopupKind::PermissionPopover(_)
                        | PopupKind::WorkspaceContextMenu { .. }
                        | PopupKind::TabGroupContextMenu { .. }
                        | PopupKind::TabSwitcher { .. }
                        | PopupKind::TabSearch { .. }
                ) {
                    st.kind = Some(expected.clone());
                }
            }
            let kind = st.kind.as_ref()?;
            let is_auto = matches!(kind, PopupKind::Autocomplete);
            let is_palette = matches!(kind, PopupKind::CommandPalette | PopupKind::TabSearch { .. });
            let is_bookmark = matches!(kind, PopupKind::BookmarkPopover(_));
            let is_ws_rename = matches!(
                kind,
                PopupKind::WorkspaceContextMenu { renaming: true, .. }
                    | PopupKind::TabGroupContextMenu { renaming: true, .. }
            );
            let uses_edit = is_palette || is_bookmark || is_ws_rename;
            let (pref_w, pref_h) = if is_auto {
                let (_, h) = popover_preferred_size(kind, &data, dpi_scale);
                (st.anchor_rect.w.max(scale_px(280, dpi_scale)), h)
            } else if is_palette {
                let (pw, ph) = popover_preferred_size(kind, &data, dpi_scale);
                let clamped_w = if st.anchor_rect.w > 0 {
                    pw.min(st.anchor_rect.w.max(scale_px(200, dpi_scale)))
                } else {
                    pw
                };
                (clamped_w, ph)
            } else {
                popover_preferred_size(kind, &data, dpi_scale)
            };
            let mon = monitor_work_bounds(st.anchor_rect);
            let target = compute_anchored_popup_rect(st.anchor_rect, pref_w, pref_h, mon);
            let w = target.w.max(1) as u32;
            let h = target.h.max(1) as u32;
            let resized = w != st.width || h != st.height;
            let prev_theme_id = st.theme_id;
            let prev_dpi = st.dpi_scale;
            let style_dirty = theme.id != prev_theme_id
                || (dpi_scale - prev_dpi).abs() > 0.001
                || st.palette_edit_style.font.get() == 0;
            let query_changed = match kind {
                PopupKind::CommandPalette => st
                    .data
                    .as_ref()
                    .is_none_or(|d| d.command_palette_query != data.command_palette_query),
                PopupKind::TabSearch { .. } => st.data.as_ref().is_none_or(|d| {
                    d.tab_search_open != data.tab_search_open
                        || d.tab_search_closed != data.tab_search_closed
                }),
                _ => false,
            };
            let req_scroll = if query_changed { 0 } else { st.scroll_offset };
            let (regions, max_scroll, _) = build_popover_regions_with_scroll(
                kind,
                &data,
                w as i32,
                h as i32,
                dpi_scale,
                req_scroll,
            );
            let scroll_offset = req_scroll.clamp(0, max_scroll);
            if matches!(kind, PopupKind::TabSwitcher { .. }) {
                st.selected_idx = regions.iter().position(|r| {
                    matches!(
                        r.kind,
                        super::RegionKind::TabSwitcherCard {
                            is_selected: true,
                            ..
                        }
                    )
                });
            } else if query_changed {
                st.selected_idx = interactive_region_indices(kind, &regions).into_iter().next();
                st.hovered_idx = None;
                st.wheel_accum = 0;
            } else if st
                .selected_idx
                .is_some_and(|i| regions.get(i).and_then(|r| r.action.as_ref()).is_none())
            {
                st.selected_idx = None;
            }
            let mut refocus_bm_edit = false;
            if uses_edit {
                if style_dirty {
                    st.palette_edit_style
                        .apply(st.palette_edit_hwnd, theme, dpi_scale);
                }
                if is_palette && st.selected_idx.is_none() {
                    st.selected_idx = interactive_region_indices(kind, &regions).into_iter().next();
                }
                if let PopupKind::BookmarkPopover(bm) = kind {
                    if prev_bm_creating != Some(bm.creating_folder) {
                        let cue_text = if bm.creating_folder {
                            "Yeni klasör adı..."
                        } else {
                            "Yer imi başlığı..."
                        };
                        let next_text = if bm.creating_folder {
                            bm.new_folder_name.as_str()
                        } else {
                            bm.title.as_str()
                        };
                        let cue = HSTRING::from(cue_text);
                        st.palette_suppress_en_change = true;
                        unsafe {
                            let _ = SendMessageW(
                                st.palette_edit_hwnd,
                                EM_SETCUEBANNER,
                                Some(WPARAM(1)),
                                Some(LPARAM(cue.as_ptr() as isize)),
                            );
                            let _ = SetWindowTextW(
                                st.palette_edit_hwnd,
                                &HSTRING::from(next_text),
                            );
                        }
                        st.palette_suppress_en_change = false;
                        refocus_bm_edit = true;
                    }
                }
                if let PopupKind::WorkspaceContextMenu {
                    workspace_id,
                    renaming: true,
                    name_draft,
                } = kind
                {
                    if prev_ws_renaming != Some((*workspace_id, true)) {
                        let cue = HSTRING::from("Çalışma alanı adı...");
                        st.palette_suppress_en_change = true;
                        unsafe {
                            let _ = SendMessageW(
                                st.palette_edit_hwnd,
                                EM_SETCUEBANNER,
                                Some(WPARAM(1)),
                                Some(LPARAM(cue.as_ptr() as isize)),
                            );
                            let _ = SetWindowTextW(
                                st.palette_edit_hwnd,
                                &HSTRING::from(name_draft.as_str()),
                            );
                        }
                        st.palette_suppress_en_change = false;
                        refocus_bm_edit = true;
                    }
                }
                if let PopupKind::TabGroupContextMenu {
                    group_id,
                    renaming: true,
                    name_draft,
                } = kind
                {
                    if prev_grp_renaming != Some((*group_id, true)) {
                        let cue = HSTRING::from("Grup adı...");
                        st.palette_suppress_en_change = true;
                        unsafe {
                            let _ = SendMessageW(
                                st.palette_edit_hwnd,
                                EM_SETCUEBANNER,
                                Some(WPARAM(1)),
                                Some(LPARAM(cue.as_ptr() as isize)),
                            );
                            let _ = SetWindowTextW(
                                st.palette_edit_hwnd,
                                &HSTRING::from(name_draft.as_str()),
                            );
                        }
                        st.palette_suppress_en_change = false;
                        refocus_bm_edit = true;
                    }
                }
            }
            render_popover_bgra_scrolled_sel_into(
                kind,
                &data,
                theme,
                dpi_scale,
                w,
                h,
                st.hovered_idx,
                st.selected_idx,
                scroll_offset,
                &mut st.bgra,
            );
            st.data = Some(data);
            st.theme_id = theme.id;
            st.dpi_scale = dpi_scale;
            st.width = w;
            st.height = h;
            st.scroll_offset = scroll_offset;
            st.max_scroll = max_scroll;
            if resized && st.anim.active {
                st.anim.target_rect = target;
            }
            Some((
                resized,
                target,
                st.anim.active,
                uses_edit,
                is_bookmark,
                is_ws_rename,
                refocus_bm_edit,
                st.palette_edit_hwnd,
                st.kind.clone(),
            ))
        })
        .flatten();
        if let Some((
            resized,
            target,
            anim_active,
            uses_edit,
            is_bookmark,
            is_ws_rename,
            refocus_bm_edit,
            pe,
            updated_kind,
        )) = updated
        {
            if let Some(k) = updated_kind {
                if let Ok(mut slot) = self.popover_kind.try_borrow_mut() {
                    *slot = Some(k);
                }
            }
            ensure_popup_dwm(self.popover_hwnd, &self.popover_dwm_theme, theme);
            unsafe {
                if !anim_active {
                    let _ = SetLayeredWindowAttributes(
                        self.popover_hwnd,
                        COLORREF(0),
                        255,
                        LWA_ALPHA,
                    );
                }
                if resized && !anim_active {
                    let _ = SetWindowPos(
                        self.popover_hwnd,
                        None,
                        target.x,
                        target.y,
                        target.w,
                        target.h,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                if uses_edit {
                    let er = if is_bookmark {
                        compute_bookmark_edit_rect(target.w, dpi_scale)
                    } else if is_ws_rename {
                        compute_workspace_rename_edit_rect(target.w, dpi_scale)
                    } else {
                        compute_palette_edit_rect(target.w, dpi_scale)
                    };
                    let _ = SetWindowPos(
                        pe,
                        None,
                        er.x,
                        er.y,
                        er.w,
                        er.h,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                    if refocus_bm_edit {
                        let _ = SetFocus(Some(pe));
                        let _ = SendMessageW(pe, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                    }
                } else {
                    let _ = ShowWindow(pe, SW_HIDE);
                }
                let _ = InvalidateRect(Some(self.popover_hwnd), None, false);
            }
        }
    }

    pub fn hide_popover(&self) {
        if self.destroyed.get() {
            return;
        }
        stop_reveal_timer(self.popover_hwnd);
        with_state::<PopoverState, _>(self.popover_hwnd, |st| {
            if let Some(prev_kind) = st.kind.take() {
                let action = match prev_kind {
                    PopupKind::PermissionPopover(prev_perm) => {
                        PopupAction::PermissionDismissed(prev_perm.request_id)
                    }
                    _ => PopupAction::PopupHidden,
                };
                let _ = st.action_tx.send(action);
                (st.wake_ui)();
            }
            st.data = None;
            st.hovered_idx = None;
            st.selected_idx = None;
            st.wheel_accum = 0;
            st.opened_at = None;
            st.reasserted_focus = false;
            st.anim.cancel();
            st.palette_suppress_en_change = true;
            unsafe {
                let _ = SetWindowTextW(st.palette_edit_hwnd, &HSTRING::from(""));
                let _ = ShowWindow(st.palette_edit_hwnd, SW_HIDE);
            }
            st.palette_suppress_en_change = false;
        });
        if unsafe { IsWindow(Some(self.popover_hwnd)).as_bool() } {
            unsafe {
                let _ = ShowWindow(self.popover_hwnd, SW_HIDE);
            }
        }
        if let Ok(mut slot) = self.popover_kind.try_borrow_mut() {
            *slot = None;
        }
        self.popover_open_flag.set(false);
    }

    pub fn move_autocomplete_selection(&self, delta: isize) {
        if self.destroyed.get() || !self.popover_open_flag.get() {
            return;
        }
        let dirty = with_state::<PopoverState, _>(self.popover_hwnd, |st| {
            if !matches!(st.kind, Some(PopupKind::Autocomplete)) {
                return false;
            }
            move_state_selection(st, delta)
        })
        .unwrap_or(false);
        if dirty {
            unsafe {
                let _ = InvalidateRect(Some(self.popover_hwnd), None, false);
            }
        }
    }

    pub fn take_selected_autocomplete_action(&self) -> Option<PopupAction> {
        if self.destroyed.get() || !self.popover_open_flag.get() {
            return None;
        }
        with_state::<PopoverState, _>(self.popover_hwnd, |st| {
            if !matches!(st.kind, Some(PopupKind::Autocomplete)) {
                return None;
            }
            let sel = st.selected_idx?;
            let (kind, data) = (st.kind.as_ref()?, st.data.as_ref()?);
            let (regions, _, _) = build_popover_regions_with_scroll(
                kind,
                data,
                st.width as i32,
                st.height as i32,
                st.dpi_scale,
                st.scroll_offset,
            );
            regions.get(sel).and_then(|r| r.action.clone())
        })
        .flatten()
    }

    pub fn update_find_match_count(&self, current: usize, total: usize) {
        if self.destroyed.get() || !self.find_visible_flag.get() {
            return;
        }
        let dirty = with_state::<FindBarState, _>(self.find_hwnd, |st| {
            st.match_current = current;
            st.match_total = total;
            let text = st.match_text();
            render_find_bar_bgra_ex_into(
                theme_by_id(st.theme_id),
                st.dpi_scale,
                st.width,
                st.height,
                st.hovered_btn,
                st.case_sensitive,
                &text,
                &mut st.bgra,
            );
            true
        })
        .unwrap_or(false);
        if dirty {
            unsafe {
                let _ = InvalidateRect(Some(self.find_hwnd), None, false);
            }
        }
    }

    pub fn find_case_sensitive(&self) -> bool {
        with_state::<FindBarState, _>(self.find_hwnd, |st| st.case_sensitive).unwrap_or(false)
    }

    pub fn find_query_text(&self) -> String {
        with_state::<FindBarState, _>(self.find_hwnd, |st| read_hwnd_text(st.edit_hwnd))
            .unwrap_or_default()
    }

    pub fn toggle_find_case_sensitive(&self) -> (String, bool) {
        let result = with_state::<FindBarState, _>(self.find_hwnd, |st| {
            st.case_sensitive = !st.case_sensitive;
            let q = read_hwnd_text(st.edit_hwnd);
            st.last_query_nonempty = !q.is_empty();
            let text = st.match_text();
            render_find_bar_bgra_ex_into(
                theme_by_id(st.theme_id),
                st.dpi_scale,
                st.width,
                st.height,
                st.hovered_btn,
                st.case_sensitive,
                &text,
                &mut st.bgra,
            );
            (q, st.case_sensitive)
        })
        .unwrap_or_default();
        unsafe {
            let _ = InvalidateRect(Some(self.find_hwnd), None, false);
        }
        result
    }

    pub fn reposition_if_open(
        &self,
        settings_anchor: Rect,
        palette_anchor: Rect,
        find_viewport: Rect,
        theme: &ThemeTokens,
        dpi_scale: f32,
    ) {
        if self.destroyed.get() {
            return;
        }
        if self.popover_open_flag.get() {
            let repo = with_state::<PopoverState, _>(self.popover_hwnd, |st| {
                let kind = st.kind.as_ref()?;
                let new_anchor = match kind {
                    PopupKind::SettingsDrawer(_) if !settings_anchor.is_empty() => {
                        settings_anchor
                    }
                    PopupKind::CommandPalette | PopupKind::TabSearch { .. }
                        if !palette_anchor.is_empty() =>
                    {
                        palette_anchor
                    }
                    _ => return None,
                };
                let data = st.data.as_ref()?;
                st.anchor_rect = new_anchor;
                let (raw_w, pref_h) = popover_preferred_size(kind, data, dpi_scale);
                let pref_w = if matches!(
                    kind,
                    PopupKind::CommandPalette | PopupKind::TabSearch { .. }
                ) && new_anchor.w > 0
                {
                    raw_w.min(new_anchor.w.max(scale_px(200, dpi_scale)))
                } else {
                    raw_w
                };
                let mon = monitor_work_bounds(new_anchor);
                let target = compute_anchored_popup_rect(new_anchor, pref_w, pref_h, mon);
                st.anim.cancel();
                let w = target.w.max(1) as u32;
                let h = target.h.max(1) as u32;
                let is_palette = matches!(
                    kind,
                    PopupKind::CommandPalette | PopupKind::TabSearch { .. }
                );
                let style_dirty =
                    st.theme_id != theme.id || (dpi_scale - st.dpi_scale).abs() > 0.001;
                let needs_render = w != st.width || h != st.height || style_dirty;
                if needs_render {
                    let (_, max_scroll, _) = build_popover_regions_with_scroll(
                        kind,
                        data,
                        w as i32,
                        h as i32,
                        dpi_scale,
                        st.scroll_offset,
                    );
                    let scroll = st.scroll_offset.clamp(0, max_scroll);
                    render_popover_bgra_scrolled_sel_into(
                        kind,
                        data,
                        theme,
                        dpi_scale,
                        w,
                        h,
                        st.hovered_idx,
                        st.selected_idx,
                        scroll,
                        &mut st.bgra,
                    );
                    st.width = w;
                    st.height = h;
                    st.dpi_scale = dpi_scale;
                    st.theme_id = theme.id;
                    st.scroll_offset = scroll;
                    st.max_scroll = max_scroll;
                    if is_palette && style_dirty {
                        st.palette_edit_style
                            .apply(st.palette_edit_hwnd, theme, dpi_scale);
                    }
                }
                Some((target, is_palette, needs_render, st.palette_edit_hwnd))
            })
            .flatten();
            if let Some((target, is_palette, needs_render, pe)) = repo {
                unsafe {
                    let _ = SetWindowPos(
                        self.popover_hwnd,
                        Some(HWND_TOP),
                        target.x,
                        target.y,
                        target.w,
                        target.h,
                        SWP_NOACTIVATE,
                    );
                    if is_palette && needs_render {
                        let er = compute_palette_edit_rect(target.w, dpi_scale);
                        let _ = SetWindowPos(
                            pe,
                            None,
                            er.x,
                            er.y,
                            er.w,
                            er.h,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                    if needs_render {
                        let _ = InvalidateRect(Some(self.popover_hwnd), None, false);
                    }
                }
            }
        }
        if self.find_visible_flag.get() && !find_viewport.is_empty() {
            let (bw, bh) = find_bar_size(dpi_scale);
            let mon = monitor_work_bounds(find_viewport);
            let pref_x = find_viewport.right() - bw - scale_px(12, dpi_scale);
            let pref_y = find_viewport.y + scale_px(10, dpi_scale);
            let max_x = (mon.right() - bw).max(mon.x);
            let max_y = (mon.bottom() - bh).max(mon.y);
            let x = pref_x.clamp(mon.x, max_x);
            let y = pref_y.clamp(mon.y, max_y);
            let edit_r = compute_find_bar_edit_rect(bw, bh, dpi_scale);
            let info = with_state::<FindBarState, _>(self.find_hwnd, |st| {
                st.anim.cancel();
                let style_dirty =
                    st.theme_id != theme.id || (dpi_scale - st.dpi_scale).abs() > 0.001;
                let needs_render =
                    bw as u32 != st.width || bh as u32 != st.height || style_dirty;
                if needs_render {
                    st.theme_id = theme.id;
                    st.dpi_scale = dpi_scale;
                    st.width = bw as u32;
                    st.height = bh as u32;
                    let text = st.match_text();
                    render_find_bar_bgra_ex_into(
                        theme,
                        dpi_scale,
                        bw as u32,
                        bh as u32,
                        st.hovered_btn,
                        st.case_sensitive,
                        &text,
                        &mut st.bgra,
                    );
                    if style_dirty {
                        st.edit_style.apply(st.edit_hwnd, theme, dpi_scale);
                    }
                }
                (st.edit_hwnd, needs_render)
            });
            unsafe {
                let _ = SetWindowPos(
                    self.find_hwnd,
                    Some(HWND_TOP),
                    x,
                    y,
                    bw,
                    bh,
                    SWP_NOACTIVATE,
                );
                if let Some((eh, needs_render)) = info {
                    if needs_render {
                        let _ = SetWindowPos(
                            eh,
                            None,
                            edit_r.x,
                            edit_r.y,
                            edit_r.w,
                            edit_r.h,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                        let _ = InvalidateRect(Some(self.find_hwnd), None, false);
                    }
                }
            }
        }
    }

    pub fn current_popover_kind(&self) -> Option<PopupKind> {
        if self.popover_open_flag.get() {
            self.popover_kind.try_borrow().ok().and_then(|g| g.clone())
        } else {
            None
        }
    }

    pub fn current_tab_switcher_tab_id(&self) -> Option<crate::session::TabId> {
        if self.destroyed.get() || !self.popover_open_flag.get() {
            return None;
        }
        with_state::<PopoverState, _>(self.popover_hwnd, |st| {
            if let Some(PopupKind::TabSwitcher { items, selected }) = st.kind.as_ref() {
                items.get(*selected).or_else(|| items.first()).map(|e| e.tab_id)
            } else {
                None
            }
        })
        .flatten()
    }

    pub fn current_tab_switcher_selected(&self) -> Option<usize> {
        if self.destroyed.get() || !self.popover_open_flag.get() {
            return None;
        }
        with_state::<PopoverState, _>(self.popover_hwnd, |st| {
            if let Some(PopupKind::TabSwitcher { selected, .. }) = st.kind.as_ref() {
                Some(*selected)
            } else {
                None
            }
        })
        .flatten()
    }

    pub fn recently_deactivated_kind(&self, kind: &PopupKind) -> bool {
        self.last_deactivated
            .try_borrow()
            .ok()
            .is_some_and(|g| {
                g.as_ref()
                    .is_some_and(|(k, ts)| k.same_slot(kind) && ts.elapsed().as_millis() < 220)
            })
    }

    pub fn show_find_bar(&self, screen_rect: Rect, theme: &ThemeTokens, dpi_scale: f32) {
        if self.destroyed.get() {
            return;
        }
        let (bw, bh) = find_bar_size(dpi_scale);
        let mon = monitor_work_bounds(screen_rect);
        let pref_x = screen_rect.right() - bw - scale_px(12, dpi_scale);
        let pref_y = screen_rect.y + scale_px(10, dpi_scale);
        let max_x = (mon.right() - bw).max(mon.x);
        let max_y = (mon.bottom() - bh).max(mon.y);
        let x = pref_x.clamp(mon.x, max_x);
        let y = pref_y.clamp(mon.y, max_y);
        let edit_r = compute_find_bar_edit_rect(bw, bh, dpi_scale);

        let was_visible = self.find_visible_flag.get();
        let animate = self.animations_enabled.get();
        let slide_y = scale_px(7, dpi_scale);
        let target = Rect::new(x, y, bw, bh);

        let edit_hwnd = with_state::<FindBarState, _>(self.find_hwnd, |st| {
            st.theme_id = theme.id;
            st.dpi_scale = dpi_scale;
            st.width = bw as u32;
            st.height = bh as u32;
            st.hovered_btn = None;
            let text = st.match_text();
            render_find_bar_bgra_ex_into(
                theme,
                dpi_scale,
                bw as u32,
                bh as u32,
                None,
                st.case_sensitive,
                &text,
                &mut st.bgra,
            );
            st.edit_style.apply(st.edit_hwnd, theme, dpi_scale);
            if !was_visible && animate {
                st.anim.begin(target, slide_y);
            } else {
                st.anim.cancel();
            }
            st.edit_hwnd
        });

        ensure_popup_dwm(self.find_hwnd, &self.find_dwm_theme, theme);
        if !was_visible && animate {
            apply_reveal_start(
                self.find_hwnd,
                Some(HWND_TOP),
                target,
                slide_y,
                SWP_SHOWWINDOW,
            );
        } else {
            stop_reveal_timer(self.find_hwnd);
            unsafe {
                let _ = SetLayeredWindowAttributes(self.find_hwnd, COLORREF(0), 255, LWA_ALPHA);
                let _ = SetWindowPos(
                    self.find_hwnd,
                    Some(HWND_TOP),
                    x,
                    y,
                    bw,
                    bh,
                    SWP_SHOWWINDOW,
                );
            }
        }
        unsafe {
            let _ = ShowWindow(self.find_hwnd, SW_SHOW);
            if let Some(eh) = edit_hwnd {
                let _ = SetWindowPos(
                    eh,
                    None,
                    edit_r.x,
                    edit_r.y,
                    edit_r.w,
                    edit_r.h,
                    SWP_NOZORDER | SWP_SHOWWINDOW,
                );
                let _ = SetFocus(Some(eh));
                let _ = SendMessageW(eh, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            }
            let _ = InvalidateRect(Some(self.find_hwnd), None, false);
        }
        self.find_visible_flag.set(true);
    }

    pub fn apply_theme_to_find_bar(&self, theme: &ThemeTokens, dpi_scale: f32) {
        if self.destroyed.get() || !self.find_visible_flag.get() {
            return;
        }
        with_state::<FindBarState, _>(self.find_hwnd, |st| {
            if st.width == 0 || st.height == 0 {
                return;
            }
            st.theme_id = theme.id;
            st.dpi_scale = dpi_scale;
            let text = st.match_text();
            render_find_bar_bgra_ex_into(
                theme,
                dpi_scale,
                st.width,
                st.height,
                st.hovered_btn,
                st.case_sensitive,
                &text,
                &mut st.bgra,
            );
            st.edit_style.apply(st.edit_hwnd, theme, dpi_scale);
        });
        ensure_popup_dwm(self.find_hwnd, &self.find_dwm_theme, theme);
        unsafe {
            let _ = InvalidateRect(Some(self.find_hwnd), None, false);
        }
    }

    pub fn hide_find_bar(&self) {
        if self.destroyed.get() {
            return;
        }
        stop_reveal_timer(self.find_hwnd);
        stop_find_debounce_timer(self.find_hwnd);
        with_state::<FindBarState, _>(self.find_hwnd, |st| {
            st.anim.cancel();
            st.debounce_pending = false;
            st.match_current = 0;
            st.match_total = 0;
            st.last_query_nonempty = false;
            st.suppress_en_change = true;
            unsafe {
                let _ = SetWindowTextW(st.edit_hwnd, &HSTRING::from(""));
            }
            st.suppress_en_change = false;
        });
        if unsafe { IsWindow(Some(self.find_hwnd)).as_bool() } {
            unsafe {
                let _ = ShowWindow(self.find_hwnd, SW_HIDE);
            }
        }
        self.find_visible_flag.set(false);
    }

    pub fn has_open_interactive_popup(&self) -> bool {
        self.popover_open_flag.get()
            || self.find_visible_flag.get()
            || (unsafe { IsWindowVisible(self.popover_hwnd).as_bool() })
            || (unsafe { IsWindowVisible(self.find_hwnd).as_bool() })
    }

    pub fn hover_visible_flag(&self) -> Rc<Cell<bool>> {
        Rc::clone(&self.hover_visible_flag)
    }

    pub fn popover_open_flag(&self) -> Rc<Cell<bool>> {
        Rc::clone(&self.popover_open_flag)
    }

    pub fn find_visible_flag(&self) -> Rc<Cell<bool>> {
        Rc::clone(&self.find_visible_flag)
    }

    pub fn popover_hwnd_raw(&self) -> isize {
        self.popover_hwnd.0 as isize
    }

    pub fn find_hwnd_raw(&self) -> isize {
        self.find_hwnd.0 as isize
    }

    pub fn hide_all(&self) {
        self.hide_hover_preview();
        self.hide_popover();
        self.hide_find_bar();
        self.hide_status_pill();
    }

    pub fn destroy(&self) {
        if self.destroyed.replace(true) {
            return;
        }
        self.popover_open_flag.set(false);
        self.hover_visible_flag.set(false);
        self.find_visible_flag.set(false);
        self.status_visible_flag.set(false);
        with_state::<PopoverState, _>(self.popover_hwnd, |st| {
            st.palette_edit_style.destroy(st.palette_edit_hwnd);
        });
        with_state::<FindBarState, _>(self.find_hwnd, |st| {
            st.edit_style.destroy(st.edit_hwnd);
        });
        for hwnd in [
            self.hover_hwnd,
            self.popover_hwnd,
            self.find_hwnd,
            self.status_hwnd,
        ] {
            stop_reveal_timer(hwnd);
            if hwnd == self.find_hwnd {
                stop_find_debounce_timer(hwnd);
            }
            if unsafe { IsWindow(Some(hwnd)).as_bool() } {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
            }
        }
    }
}

impl Drop for PopupHost {
    fn drop(&mut self) {
        self.destroy();
    }
}

pub(super) fn register_popup_class(
    name: PCWSTR,
    hinst: HINSTANCE,
    proc_fn: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
    drop_shadow: bool,
) {
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: if drop_shadow { CS_DROPSHADOW } else { Default::default() },
        lpfnWndProc: Some(proc_fn),
        hInstance: hinst,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
        lpszClassName: name,
        ..Default::default()
    };
    let _ = unsafe { RegisterClassExW(&wc) };
}

pub(super) fn ensure_popup_dwm(
    hwnd: HWND,
    last_theme: &Cell<Option<ThemeId>>,
    theme: &ThemeTokens,
) {
    if last_theme.get() == Some(theme.id) {
        return;
    }
    apply_popup_dwm(hwnd, theme);
    last_theme.set(Some(theme.id));
}

pub(super) fn apply_popup_dwm(hwnd: HWND, theme: &ThemeTokens) {
    let dark: i32 = i32::from(theme.is_dark);
    let round: i32 = DWMWCP_ROUND.0;
    let fallback = if theme.is_dark {
        Color::hex(0x000000)
    } else {
        Color::hex(0xFFFFFF)
    };
    let base_bg = theme.bg.opaque_over(fallback);
    let eff_border = theme.border.opaque_over(base_bg);
    let border_color: u32 = color_to_colorref(eff_border).0;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const _,
            size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &round as *const _ as *const _,
            size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(DWM_BORDER_COLOR_ATTR as i32),
            &border_color as *const _ as *const _,
            size_of::<u32>() as u32,
        );
    }
}

pub(super) fn with_state<T, R>(hwnd: HWND, f: impl FnOnce(&mut T) -> R) -> Option<R> {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const RefCell<T>;
    if ptr.is_null() {
        return None;
    }
    let cell = unsafe { &*ptr };
    let mut guard = cell.try_borrow_mut().ok()?;
    Some(f(&mut *guard))
}

pub(super) fn blit_bgra(hdc: HDC, bgra: &[u8], w: u32, h: u32) {
    let Some(expected) = (w as usize)
        .checked_mul(h as usize)
        .and_then(|px| px.checked_mul(4))
    else {
        return;
    };
    if w == 0 || h == 0 || bgra.len() < expected {
        return;
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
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

pub(super) fn monitor_work_bounds(anchor: Rect) -> Rect {
    let rc = windows::Win32::Foundation::RECT {
        left: anchor.x,
        top: anchor.y,
        right: anchor.right().max(anchor.x + 1),
        bottom: anchor.bottom().max(anchor.y + 1),
    };
    let mon = unsafe { MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
        Rect::new(
            mi.rcWork.left,
            mi.rcWork.top,
            mi.rcWork.right - mi.rcWork.left,
            mi.rcWork.bottom - mi.rcWork.top,
        )
    } else {
        Rect::new(0, 0, 1920, 1080)
    }
}

