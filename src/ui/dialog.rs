use std::cell::RefCell;
use std::mem::size_of;
use std::rc::Rc;
use std::sync::Once;
use std::time::Instant;

use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW,
    MonitorFromRect, MonitorFromWindow, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HGDIOBJ, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetKeyState, ReleaseCapture, SetActiveWindow, SetCapture, SetFocus,
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindow, KillTimer, LoadCursorW, PostQuitMessage,
    RegisterClassExW, SetCursor, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, UpdateLayeredWindow, GWLP_USERDATA, HTCLIENT, HWND_TOP, IDC_ARROW, IDC_HAND,
    MSG, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_SHOW, ULW_ALPHA, WM_CAPTURECHANGED, WM_CLOSE,
    WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCDESTROY, WM_SETCURSOR, WM_TIMER, WNDCLASSEXW, WS_CLIPSIBLINGS, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows_core::{w, PCWSTR};

use crate::theme::{Color, ThemeId, ThemeTokens};
use crate::ui::anim::ease_out_cubic;
use crate::ui::icons::IconId;
use crate::ui::layout::{scale_px, Rect};
use crate::ui::renderer::{
    build_rounded_rect_path, copy_rgba_to_bgra, draw_rounded_rect, fill_rect, to_skia_color,
    ChromeRenderer, TextAlign,
};

const DIALOG_CLASS_NAME: PCWSTR = w!("AnvilBrowserModalDialog");
const DIALOG_ANIM_TIMER_ID: usize = 71;
const DIALOG_ANIM_FRAME_MS: u32 = 16;
const DIALOG_ANIM_DURATION_MS: f32 = 110.0;
const BODY_FONT_LOGICAL: f32 = 13.0;
const BODY_LINE_HEIGHT_MULT: f32 = 1.45;
const TITLE_FONT_LOGICAL: f32 = 14.5;
const CHECKBOX_FONT_LOGICAL: f32 = 12.2;
const BUTTON_FONT_LOGICAL: f32 = 12.5;

static REGISTER_DIALOG_CLASS: Once = Once::new();

thread_local! {
    static DIALOG_RENDERER: RefCell<ChromeRenderer> = RefCell::new(ChromeRenderer::new());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogTone {
    Info,
    Warning,
    Danger,
}

#[derive(Debug, Clone)]
pub struct DialogSpec<'a> {
    pub title: &'a str,
    pub message: &'a str,
    pub tone: DialogTone,
    pub primary_label: &'a str,
    pub secondary_label: Option<&'a str>,
    pub default_secondary: bool,
    pub checkbox_label: Option<&'a str>,
    pub animations_enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DialogResult {
    pub confirmed: bool,
    pub checkbox_checked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DialogHitTarget {
    None,
    HeaderDrag,
    Close,
    Body,
    Checkbox,
    Secondary,
    Primary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DialogFocus {
    Checkbox,
    Secondary,
    Primary,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct DialogRenderState {
    pub hovered: DialogHitTarget,
    pub pressed: DialogHitTarget,
    pub focus: DialogFocus,
    pub checkbox_checked: bool,
    pub scroll_offset: i32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct DialogPalette {
    pub card_bg: Color,
    pub card_border: Color,
    pub card_border_w: f32,
    pub card_radius: f32,
    pub title_fg: Color,
    pub body_fg: Color,
    pub divider: Color,
    pub badge_bg: Color,
    pub badge_border: Color,
    pub badge_fg: Color,
    pub close_hover_bg: Color,
    pub close_fg: Color,
    pub close_hover_fg: Color,
    pub primary_bg: Color,
    pub primary_hover_bg: Color,
    pub primary_fg: Color,
    pub primary_border: Color,
    pub secondary_bg: Color,
    pub secondary_hover_bg: Color,
    pub secondary_fg: Color,
    pub secondary_border: Color,
    pub checkbox_bg: Color,
    pub checkbox_checked_bg: Color,
    pub checkbox_check_fg: Color,
    pub checkbox_border: Color,
    pub focus_ring: Color,
    pub scroll_thumb: Color,
    pub btn_radius: f32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct DialogLayout {
    pub win_w: u32,
    pub win_h: u32,
    pub card_rect: Rect,
    pub header_rect: Rect,
    pub icon_badge_rect: Rect,
    pub title_rect: Rect,
    pub close_rect: Rect,
    pub header_divider_y: i32,
    pub body_rect: Rect,
    pub body_text_rect: Rect,
    pub body_content_h: i32,
    pub max_scroll: i32,
    pub checkbox_rect: Option<Rect>,
    pub checkbox_box_rect: Option<Rect>,
    pub checkbox_label_rect: Option<Rect>,
    pub footer_divider_y: i32,
    pub secondary_rect: Option<Rect>,
    pub primary_rect: Rect,
}

fn safe_dpi(dpi_scale: f32) -> f32 {
    if dpi_scale.is_finite() {
        dpi_scale.clamp(1.0, 4.0)
    } else {
        1.0
    }
}

fn darken(c: Color, factor: f32) -> Color {
    let f = factor.clamp(0.0, 1.0);
    Color::rgba(
        (c.r as f32 * f).round().clamp(0.0, 255.0) as u8,
        (c.g as f32 * f).round().clamp(0.0, 255.0) as u8,
        (c.b as f32 * f).round().clamp(0.0, 255.0) as u8,
        c.a,
    )
}

fn lighten(c: Color, amount: f32) -> Color {
    let t = amount.clamp(0.0, 1.0);
    let mix = |ch: u8| -> u8 {
        (ch as f32 + (255.0 - ch as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color::rgba(mix(c.r), mix(c.g), mix(c.b), c.a)
}

pub(crate) fn resolve_dialog_palette(
    theme: &ThemeTokens,
    tone: DialogTone,
    dpi_scale: f32,
) -> DialogPalette {
    let dpi = safe_dpi(dpi_scale);
    let fallback = if theme.is_dark {
        Color::hex(0x000000)
    } else {
        Color::hex(0xFFFFFF)
    };
    let base_bg = theme.bg.opaque_over(fallback);

    let card_bg = match theme.id {
        ThemeId::SwissInk => Color::hex(0xFAF9F6),
        ThemeId::SwissNocturne => Color::hex(0x171715),
        ThemeId::SwissBlueprint => Color::hex(0xFFFFFF),
        ThemeId::SwissNewsprint => Color::hex(0xF6F2EA),
        ThemeId::SunsetGlass => Color::rgba(30, 15, 24, 0xF5),
        ThemeId::DawnApricotGlass => Color::rgba(255, 248, 242, 0xF6),
        ThemeId::VelvetEspressoGlass => Color::rgba(24, 15, 12, 0xF5),
        ThemeId::DuskSplitGlass => Color::rgba(24, 15, 32, 0xF5),
    };
    let card_opaque = card_bg.opaque_over(base_bg);

    let (card_border, card_border_w, card_radius, btn_radius) = match theme.id {
        ThemeId::SwissNewsprint => (Color::hex(0x1F1A17), 2.5 * dpi, 4.0 * dpi, 4.0 * dpi),
        ThemeId::SwissInk => (Color::hex(0x141413), 1.0 * dpi, 4.0 * dpi, 4.0 * dpi),
        ThemeId::SwissNocturne => (Color::hex(0x2C2B27), 1.0 * dpi, 4.0 * dpi, 4.0 * dpi),
        ThemeId::SwissBlueprint => (Color::hex(0x0047AB), 1.5 * dpi, 4.0 * dpi, 4.0 * dpi),
        _ => (
            theme.pop_border.opaque_over(card_opaque),
            1.0 * dpi,
            theme.canvas_radius.clamp(14.0, 18.0) * dpi,
            theme.ctrl_radius.clamp(8.0, 12.0) * dpi,
        ),
    };

    let danger_bg = Color::hex(0xB91C1C);
    let danger_hover_bg = Color::hex(0x991B1B);
    let danger_fg = Color::hex(0xFFFFFF);

    let (primary_bg, primary_hover_bg, primary_fg) = if tone == DialogTone::Danger {
        (danger_bg, danger_hover_bg, danger_fg)
    } else {
        let p_bg = theme.accent;
        let p_fg = theme.accent_fg();
        // Shift hover in the direction that preserves/increases contrast with p_fg.
        let p_hover = if p_fg.r > 128 {
            darken(p_bg, 0.86)
        } else {
            lighten(p_bg, 0.10)
        };
        (p_bg, p_hover, p_fg)
    };

    let primary_border = match theme.id {
        ThemeId::SwissNewsprint => Color::hex(0x1F1A17),
        ThemeId::SwissInk => Color::hex(0x141413),
        ThemeId::SwissBlueprint => {
            if tone == DialogTone::Danger {
                Color::hex(0x7F1D1D)
            } else {
                Color::hex(0x003380)
            }
        }
        _ => Color::rgba(0, 0, 0, 0),
    };

    let (secondary_bg, secondary_hover_bg, secondary_fg, secondary_border) = match theme.id {
        ThemeId::SwissNewsprint => (
            Color::hex(0xFFFDF7),
            Color::hex(0xEDE7DC),
            Color::hex(0x1F1A17),
            Color::hex(0x1F1A17),
        ),
        ThemeId::SwissInk => (
            Color::hex(0xF4F2ED),
            Color::hex(0xE8E4DA),
            Color::hex(0x141413),
            Color::hex(0x141413),
        ),
        ThemeId::SwissNocturne => (
            Color::hex(0x22221F),
            Color::hex(0x2E2D29),
            Color::hex(0xF2EFE9),
            Color::hex(0x3F3E38),
        ),
        ThemeId::SwissBlueprint => (
            Color::hex(0xF6F8FB),
            Color::hex(0xE6EFFC),
            Color::hex(0x0F172A),
            Color::hex(0x0047AB),
        ),
        ThemeId::DawnApricotGlass => (
            Color::hex(0xFFFFFF),
            Color::hex(0xFDEEE2),
            theme.fg,
            theme.pop_border.opaque_over(card_opaque),
        ),
        _ => {
            let sec_bg = lighten(card_opaque, 0.08);
            let sec_hover = lighten(card_opaque, 0.15);
            (
                sec_bg,
                sec_hover,
                theme.fg,
                theme.pop_border.opaque_over(card_opaque),
            )
        }
    };

    let (badge_bg, badge_border, badge_fg) = match (theme.id, tone) {
        (ThemeId::SwissNewsprint, DialogTone::Danger) => (
            Color::hex(0xFEE2E2),
            Color::hex(0x1F1A17),
            Color::hex(0x991B1B),
        ),
        (ThemeId::SwissNewsprint, DialogTone::Warning) => (
            Color::hex(0xFEF3C7),
            Color::hex(0x1F1A17),
            Color::hex(0x92400E),
        ),
        (ThemeId::SwissNewsprint, DialogTone::Info) => (
            Color::hex(0xDCFCE7),
            Color::hex(0x1F1A17),
            Color::hex(0x1F4631),
        ),
        (_, DialogTone::Danger) => {
            if theme.is_dark {
                (
                    Color::rgba(0xEF, 0x44, 0x44, 0x2C).opaque_over(card_opaque),
                    Color::rgba(0xF8, 0x71, 0x71, 0x80).opaque_over(card_opaque),
                    Color::hex(0xFCA5A5),
                )
            } else {
                (
                    Color::hex(0xFEE2E2),
                    Color::hex(0xFCA5A5),
                    Color::hex(0xB91C1C),
                )
            }
        }
        (_, DialogTone::Warning) => {
            if theme.is_dark {
                (
                    Color::rgba(0xF5, 0x9E, 0x0B, 0x2C).opaque_over(card_opaque),
                    Color::rgba(0xFB, 0xBF, 0x24, 0x80).opaque_over(card_opaque),
                    Color::hex(0xFCD34D),
                )
            } else {
                (
                    Color::hex(0xFEF3C7),
                    Color::hex(0xF59E0B),
                    Color::hex(0xB45309),
                )
            }
        }
        (ThemeId::SwissInk, DialogTone::Info) => (
            theme.accent_soft.opaque_over(card_opaque),
            theme.accent_border.opaque_over(card_opaque),
            Color::hex(0x9A2600),
        ),
        (ThemeId::DawnApricotGlass, DialogTone::Info) => (
            theme.accent_soft.opaque_over(card_opaque),
            theme.accent_border.opaque_over(card_opaque),
            Color::hex(0x9A3412),
        ),
        (_, DialogTone::Info) => (
            theme.accent_soft.opaque_over(card_opaque),
            theme.accent_border.opaque_over(card_opaque),
            theme.accent,
        ),
    };

    let divider = match theme.id {
        ThemeId::SwissNewsprint => Color::rgba(0x1F, 0x1A, 0x17, 0x38).opaque_over(card_opaque),
        ThemeId::SwissBlueprint => Color::rgba(0x00, 0x47, 0xAB, 0x30).opaque_over(card_opaque),
        _ => theme.pop_border.opaque_over(card_opaque),
    };

    let close_hover_bg = theme.hover.opaque_over(card_opaque);
    let focus_ring = if theme.id == ThemeId::SwissNewsprint {
        Color::hex(0x1F1A17)
    } else if tone == DialogTone::Danger {
        if theme.is_dark {
            Color::hex(0xFCA5A5)
        } else {
            Color::hex(0x991B1B)
        }
    } else {
        theme.accent
    };

    let scroll_thumb = if theme.is_dark {
        Color::rgba(0xFF, 0xFF, 0xFF, 0x99)
    } else {
        Color::rgba(0x14, 0x14, 0x13, 0x99)
    };

    let checkbox_border = match theme.id {
        ThemeId::SwissNewsprint => Color::hex(0x1F1A17),
        ThemeId::SwissBlueprint => Color::hex(0x0047AB),
        _ => theme.muted_fg,
    };

    DialogPalette {
        card_bg,
        card_border,
        card_border_w,
        card_radius,
        title_fg: theme.fg,
        body_fg: theme.fg,
        divider,
        badge_bg,
        badge_border,
        badge_fg,
        close_hover_bg,
        close_fg: theme.muted_fg,
        close_hover_fg: theme.fg,
        primary_bg,
        primary_hover_bg,
        primary_fg,
        primary_border,
        secondary_bg,
        secondary_hover_bg,
        secondary_fg,
        secondary_border,
        checkbox_bg: secondary_bg,
        checkbox_checked_bg: theme.accent,
        checkbox_check_fg: theme.accent_fg(),
        checkbox_border,
        focus_ring,
        scroll_thumb,
        btn_radius,
    }
}

fn shadow_margins(theme: &ThemeTokens, dpi: f32) -> (i32, i32, i32, i32) {
    match theme.id {
        ThemeId::SwissNewsprint => (
            scale_px(4, dpi),
            scale_px(4, dpi),
            scale_px(10, dpi),
            scale_px(10, dpi),
        ),
        ThemeId::SwissBlueprint => (
            scale_px(4, dpi),
            scale_px(4, dpi),
            scale_px(8, dpi),
            scale_px(8, dpi),
        ),
        ThemeId::SwissInk | ThemeId::SwissNocturne => (
            scale_px(10, dpi),
            scale_px(8, dpi),
            scale_px(10, dpi),
            scale_px(14, dpi),
        ),
        _ => (
            scale_px(18, dpi),
            scale_px(14, dpi),
            scale_px(18, dpi),
            scale_px(22, dpi),
        ),
    }
}

pub(crate) fn initial_focus(spec: &DialogSpec<'_>) -> DialogFocus {
    if spec.default_secondary && spec.secondary_label.is_some() {
        DialogFocus::Secondary
    } else {
        DialogFocus::Primary
    }
}

pub(crate) fn cycle_focus(
    current: DialogFocus,
    has_checkbox: bool,
    has_secondary: bool,
    reverse: bool,
) -> DialogFocus {
    let mut order = [DialogFocus::Primary; 3];
    let mut len = 0usize;
    if has_checkbox {
        order[len] = DialogFocus::Checkbox;
        len += 1;
    }
    if has_secondary {
        order[len] = DialogFocus::Secondary;
        len += 1;
    }
    order[len] = DialogFocus::Primary;
    len += 1;

    let pos = order[..len]
        .iter()
        .position(|&f| f == current)
        .unwrap_or(len - 1);
    let next = if reverse {
        (pos + len - 1) % len
    } else {
        (pos + 1) % len
    };
    order[next]
}

fn estimate_button_width(label: &str, dpi: f32, max_w: i32) -> i32 {
    let char_count = label.chars().count().max(2) as f32;
    let logical = (char_count * 7.6 + 34.0).clamp(92.0, 220.0);
    scale_px(logical.round() as i32, dpi).min(max_w.max(scale_px(72, dpi)))
}

pub(crate) fn compute_dialog_layout(
    spec: &DialogSpec<'_>,
    theme: &ThemeTokens,
    dpi_scale: f32,
    work_w: i32,
    work_h: i32,
) -> DialogLayout {
    let dpi = safe_dpi(dpi_scale);
    let (pad_l, pad_t, pad_r, pad_b) = shadow_margins(theme, dpi);
    let safe_work_w = work_w.max(scale_px(360, dpi));
    let safe_work_h = work_h.max(scale_px(320, dpi));

    let max_card_w = (safe_work_w - pad_l - pad_r - scale_px(24, dpi)).max(scale_px(300, dpi));
    let card_w = scale_px(440, dpi).min(max_card_w);
    let inner_pad_x = scale_px(20, dpi);
    let content_w = (card_w - 2 * inner_pad_x).max(scale_px(180, dpi));

    let top_accent_extra = if theme.id == ThemeId::SwissInk {
        scale_px(3, dpi)
    } else {
        0
    };
    let header_top_pad = scale_px(16, dpi) + top_accent_extra;
    let header_h = scale_px(36, dpi);
    let header_bottom_pad = scale_px(12, dpi);
    let header_total = header_top_pad + header_h + header_bottom_pad;

    let body_top_gap = scale_px(14, dpi);
    let checkbox_gap = if spec.checkbox_label.is_some() {
        scale_px(12, dpi)
    } else {
        0
    };
    let checkbox_h = if spec.checkbox_label.is_some() {
        scale_px(28, dpi)
    } else {
        0
    };
    let footer_top_gap = scale_px(16, dpi);
    let footer_pad_top = scale_px(12, dpi);
    let btn_h = scale_px(34, dpi);
    let footer_pad_bot = scale_px(16, dpi);
    let footer_total = footer_top_gap + footer_pad_top + btn_h + footer_pad_bot;

    let fixed_chrome_h = header_total + body_top_gap + checkbox_gap + checkbox_h + footer_total;
    let max_card_h = ((safe_work_h as f32 * 0.65).round() as i32)
        .max(fixed_chrome_h + scale_px(72, dpi))
        .min(safe_work_h - pad_t - pad_b - scale_px(16, dpi));
    let max_body_h = (max_card_h - fixed_chrome_h).max(scale_px(64, dpi));
    let min_body_h = scale_px(36, dpi).min(max_body_h);

    let body_font_px = BODY_FONT_LOGICAL * dpi;
    let raw_body_h = DIALOG_RENDERER.with(|cell| {
        cell.borrow_mut().measure_wrapped_text_height(
            spec.message,
            content_w,
            body_font_px,
            false,
            BODY_LINE_HEIGHT_MULT,
        )
    });

    let scroll_gutter = scale_px(12, dpi);
    let (body_text_w, body_content_h) = if raw_body_h > max_body_h {
        let narrower = (content_w - scroll_gutter).max(scale_px(120, dpi));
        let remeasured = DIALOG_RENDERER.with(|cell| {
            cell.borrow_mut().measure_wrapped_text_height(
                spec.message,
                narrower,
                body_font_px,
                false,
                BODY_LINE_HEIGHT_MULT,
            )
        });
        (narrower, remeasured)
    } else {
        (content_w, raw_body_h)
    };

    let visible_body_h = body_content_h.clamp(min_body_h, max_body_h);
    let max_scroll = (body_content_h - visible_body_h).max(0);
    let card_h = fixed_chrome_h + visible_body_h;

    let card_rect = Rect::new(pad_l, pad_t, card_w, card_h);
    let win_w = (card_w + pad_l + pad_r).max(1) as u32;
    let win_h = (card_h + pad_t + pad_b).max(1) as u32;

    let header_row_y = card_rect.y + header_top_pad;
    let header_divider_y = card_rect.y + header_total;
    let header_rect = Rect::new(card_rect.x, card_rect.y, card_rect.w, header_total);

    let badge_sz = scale_px(32, dpi);
    let icon_badge_rect = Rect::new(
        card_rect.x + inner_pad_x,
        header_row_y + (header_h - badge_sz) / 2,
        badge_sz,
        badge_sz,
    );

    let close_sz = scale_px(28, dpi);
    let close_rect = Rect::new(
        card_rect.right() - inner_pad_x - close_sz,
        header_row_y + (header_h - close_sz) / 2,
        close_sz,
        close_sz,
    );

    let title_x = icon_badge_rect.right() + scale_px(12, dpi);
    let title_w = (close_rect.x - scale_px(8, dpi) - title_x).max(scale_px(40, dpi));
    let title_rect = Rect::new(title_x, header_row_y, title_w, header_h);

    let body_y = header_divider_y + body_top_gap;
    let body_rect = Rect::new(card_rect.x + inner_pad_x, body_y, content_w, visible_body_h);
    let body_text_rect = Rect::new(
        card_rect.x + inner_pad_x,
        body_y,
        body_text_w,
        visible_body_h,
    );

    let (checkbox_rect, checkbox_box_rect, checkbox_label_rect) = if spec.checkbox_label.is_some() {
        let cb_y = body_rect.bottom() + checkbox_gap;
        let row = Rect::new(card_rect.x + inner_pad_x, cb_y, content_w, checkbox_h);
        let box_sz = scale_px(16, dpi);
        let cb_box = Rect::new(row.x + scale_px(2, dpi), row.y + (row.h - box_sz) / 2, box_sz, box_sz);
        let lbl_x = cb_box.right() + scale_px(9, dpi);
        let lbl = Rect::new(lbl_x, row.y, (row.right() - lbl_x).max(20), row.h);
        (Some(row), Some(cb_box), Some(lbl))
    } else {
        (None, None, None)
    };

    let footer_divider_y = checkbox_rect.map_or(body_rect.bottom(), |r| r.bottom()) + footer_top_gap;
    let btn_y = footer_divider_y + footer_pad_top;
    let btn_gap = scale_px(10, dpi);

    let (secondary_rect, primary_rect) = if let Some(sec_lbl) = spec.secondary_label {
        let max_each = (content_w - btn_gap) / 2;
        let mut p_w = estimate_button_width(spec.primary_label, dpi, content_w);
        let mut s_w = estimate_button_width(sec_lbl, dpi, content_w);
        if p_w + s_w + btn_gap > content_w {
            p_w = p_w.min(max_each);
            s_w = s_w.min(max_each);
        }
        let p_rect = Rect::new(card_rect.right() - inner_pad_x - p_w, btn_y, p_w, btn_h);
        let s_rect = Rect::new(p_rect.x - btn_gap - s_w, btn_y, s_w, btn_h);
        (Some(s_rect), p_rect)
    } else {
        let p_w = estimate_button_width(spec.primary_label, dpi, content_w);
        let p_rect = Rect::new(card_rect.right() - inner_pad_x - p_w, btn_y, p_w, btn_h);
        (None, p_rect)
    };

    DialogLayout {
        win_w,
        win_h,
        card_rect,
        header_rect,
        icon_badge_rect,
        title_rect,
        close_rect,
        header_divider_y,
        body_rect,
        body_text_rect,
        body_content_h,
        max_scroll,
        checkbox_rect,
        checkbox_box_rect,
        checkbox_label_rect,
        footer_divider_y,
        secondary_rect,
        primary_rect,
    }
}

pub(crate) fn hit_test_dialog(layout: &DialogLayout, x: i32, y: i32) -> DialogHitTarget {
    if !layout.card_rect.contains(x, y) {
        return DialogHitTarget::None;
    }
    if layout.close_rect.contains(x, y) {
        return DialogHitTarget::Close;
    }
    if layout.primary_rect.contains(x, y) {
        return DialogHitTarget::Primary;
    }
    if layout.secondary_rect.is_some_and(|r| r.contains(x, y)) {
        return DialogHitTarget::Secondary;
    }
    if layout.checkbox_rect.is_some_and(|r| r.contains(x, y)) {
        return DialogHitTarget::Checkbox;
    }
    if layout.header_rect.contains(x, y) {
        return DialogHitTarget::HeaderDrag;
    }
    if layout.body_rect.contains(x, y) {
        return DialogHitTarget::Body;
    }
    DialogHitTarget::None
}

fn draw_card_shadow(
    pm: &mut tiny_skia::PixmapMut<'_>,
    card: Rect,
    radius: f32,
    theme: &ThemeTokens,
    dpi: f32,
) {
    match theme.id {
        ThemeId::SwissNewsprint => {
            let off = scale_px(6, dpi);
            let sh = Rect::new(card.x + off, card.y + off, card.w, card.h);
            draw_rounded_rect(pm, sh, radius, Some(Color::hex(0x1F1A17)), None);
        }
        ThemeId::SwissBlueprint => {
            let off = scale_px(4, dpi);
            let sh = Rect::new(card.x + off, card.y + off, card.w, card.h);
            draw_rounded_rect(
                pm,
                sh,
                radius,
                Some(Color::rgba(0x00, 0x47, 0xAB, 0x2E)),
                None,
            );
        }
        ThemeId::SwissInk | ThemeId::SwissNocturne => {
            let base_a = if theme.is_dark { 0x40u8 } else { 0x18u8 };
            for (step, alpha_div) in [(2, 1u8), (5, 2), (8, 4)] {
                let s = scale_px(step, dpi);
                let dy = scale_px(step / 2 + 2, dpi);
                let sh = Rect::new(card.x - s / 2, card.y + dy, card.w + s, card.h + s / 2);
                draw_rounded_rect(
                    pm,
                    sh,
                    radius + s as f32 * 0.4,
                    Some(Color::rgba(0, 0, 0, base_a / alpha_div)),
                    None,
                );
            }
        }
        _ => {
            // Soft multi-pass drop shadow for D5 Sunset Glass themes.
            let passes: [(i32, i32, u8); 4] = if theme.is_dark {
                [(3, 4, 0x28), (7, 6, 0x1A), (12, 9, 0x10), (17, 12, 0x08)]
            } else {
                [(2, 3, 0x1A), (6, 5, 0x11), (10, 8, 0x0B), (15, 11, 0x06)]
            };
            for (spread, dy, alpha) in passes {
                let s = scale_px(spread, dpi);
                let y_off = scale_px(dy, dpi);
                let sh = Rect::new(card.x - s, card.y - s / 2 + y_off, card.w + 2 * s, card.h + s);
                draw_rounded_rect(
                    pm,
                    sh,
                    radius + s as f32 * 0.45,
                    Some(Color::rgba(0, 0, 0, alpha)),
                    None,
                );
            }
        }
    }
}

fn draw_newsprint_halftone_strip(
    pm: &mut tiny_skia::PixmapMut<'_>,
    card: Rect,
    header_divider_y: i32,
    mask: Option<&tiny_skia::Mask>,
    dpi: f32,
) {
    let strip_h = (header_divider_y - card.y).max(0);
    if strip_h <= 4 {
        return;
    }
    let step = (6.5 * dpi).max(5.0);
    let dot_r = (1.15 * dpi).max(0.9);
    let mut pb = tiny_skia::PathBuilder::new();
    let mut row = 0usize;
    let mut y = card.y as f32 + step * 0.6;
    let max_y = (header_divider_y as f32) - dot_r * 1.5;
    while y < max_y {
        let x_off = if row % 2 == 1 { step * 0.5 } else { 0.0 };
        let mut x = card.x as f32 + step * 0.5 + x_off;
        let max_x = card.right() as f32 - dot_r;
        while x < max_x {
            pb.push_circle(x, y, dot_r);
            x += step;
        }
        y += step;
        row += 1;
    }
    if let Some(path) = pb.finish() {
        let mut paint = tiny_skia::Paint {
            anti_alias: true,
            ..Default::default()
        };
        paint.set_color(to_skia_color(Color::rgba(0x1F, 0x1A, 0x17, 0x17)));
        pm.fill_path(
            &path,
            &paint,
            tiny_skia::FillRule::Winding,
            tiny_skia::Transform::identity(),
            mask,
        );
    }
}

fn draw_nocturne_corner_brackets(pm: &mut tiny_skia::PixmapMut<'_>, card: Rect, dpi: f32) {
    let arm = scale_px(12, dpi).max(8);
    let thick = scale_px(2, dpi).max(2);
    let col = Color::hex(0xFF4500);
    // Top-left L-bracket
    fill_rect(pm, Rect::new(card.x, card.y, arm, thick), col);
    fill_rect(pm, Rect::new(card.x, card.y, thick, arm), col);
    // Bottom-right L-bracket
    fill_rect(
        pm,
        Rect::new(card.right() - arm, card.bottom() - thick, arm, thick),
        col,
    );
    fill_rect(
        pm,
        Rect::new(card.right() - thick, card.bottom() - arm, thick, arm),
        col,
    );
}

fn draw_blueprint_drafting_marks(pm: &mut tiny_skia::PixmapMut<'_>, card: Rect, dpi: f32) {
    let inset = scale_px(6, dpi);
    let tick = scale_px(6, dpi).max(4);
    let t = scale_px(1, dpi).max(1);
    let col = Color::rgba(0x00, 0x47, 0xAB, 0x6B);
    // Top-left
    fill_rect(pm, Rect::new(card.x + inset, card.y + inset, tick, t), col);
    fill_rect(pm, Rect::new(card.x + inset, card.y + inset, t, tick), col);
    // Top-right
    fill_rect(
        pm,
        Rect::new(card.right() - inset - tick, card.y + inset, tick, t),
        col,
    );
    fill_rect(
        pm,
        Rect::new(card.right() - inset - t, card.y + inset, t, tick),
        col,
    );
    // Bottom-left
    fill_rect(
        pm,
        Rect::new(card.x + inset, card.bottom() - inset - t, tick, t),
        col,
    );
    fill_rect(
        pm,
        Rect::new(card.x + inset, card.bottom() - inset - tick, t, tick),
        col,
    );
    // Bottom-right
    fill_rect(
        pm,
        Rect::new(card.right() - inset - tick, card.bottom() - inset - t, tick, t),
        col,
    );
    fill_rect(
        pm,
        Rect::new(card.right() - inset - t, card.bottom() - inset - tick, t, tick),
        col,
    );
}

fn draw_glass_ambient_glows(
    pm: &mut tiny_skia::PixmapMut<'_>,
    card: Rect,
    theme: &ThemeTokens,
    mask: Option<&tiny_skia::Mask>,
) {
    let Some(skia_rect) =
        tiny_skia::Rect::from_xywh(card.x as f32, card.y as f32, card.w as f32, card.h as f32)
    else {
        return;
    };
    let glows = [
        (
            card.x as f32 + card.w as f32 * 0.14,
            card.y as f32 + card.h as f32 * 0.12,
            (card.w.max(card.h) as f32) * 0.62,
            theme.ambient_glow(),
        ),
        (
            card.right() as f32 - card.w as f32 * 0.12,
            card.bottom() as f32 - card.h as f32 * 0.10,
            (card.w.max(card.h) as f32) * 0.55,
            theme.secondary_glow(),
        ),
    ];
    for (cx, cy, radius, inner) in glows {
        if inner.a == 0 || radius <= 1.0 {
            continue;
        }
        let outer = Color::rgba(inner.r, inner.g, inner.b, 0);
        if let Some(shader) = tiny_skia::RadialGradient::new(
            tiny_skia::Point::from_xy(cx, cy),
            0.0,
            tiny_skia::Point::from_xy(cx, cy),
            radius,
            vec![
                tiny_skia::GradientStop::new(0.0, to_skia_color(inner)),
                tiny_skia::GradientStop::new(1.0, to_skia_color(outer)),
            ],
            tiny_skia::SpreadMode::Pad,
            tiny_skia::Transform::identity(),
        ) {
            let paint = tiny_skia::Paint {
                shader,
                anti_alias: true,
                ..Default::default()
            };
            pm.fill_rect(skia_rect, &paint, tiny_skia::Transform::identity(), mask);
        }
    }
}

fn draw_checkmark(pm: &mut tiny_skia::PixmapMut<'_>, r: Rect, color: Color, dpi: f32) {
    let mut pb = tiny_skia::PathBuilder::new();
    let x = r.x as f32;
    let y = r.y as f32;
    let w = r.w as f32;
    let h = r.h as f32;
    pb.move_to(x + w * 0.22, y + h * 0.52);
    pb.line_to(x + w * 0.42, y + h * 0.72);
    pb.line_to(x + w * 0.78, y + h * 0.30);
    if let Some(path) = pb.finish() {
        let mut paint = tiny_skia::Paint {
            anti_alias: true,
            ..Default::default()
        };
        paint.set_color(to_skia_color(color));
        let stroke = tiny_skia::Stroke {
            width: (2.0 * dpi).max(1.8),
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            ..Default::default()
        };
        pm.stroke_path(
            &path,
            &paint,
            &stroke,
            tiny_skia::Transform::identity(),
            None,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_dialog_button(
    pm: &mut tiny_skia::PixmapMut<'_>,
    chrome: &mut ChromeRenderer,
    rect: Rect,
    label: &str,
    bg: Color,
    fg: Color,
    border: Color,
    border_w: f32,
    radius: f32,
    is_newsprint: bool,
    pressed: bool,
    focused: bool,
    focus_ring: Color,
    dpi: f32,
) {
    let draw_rect = if is_newsprint {
        let sh_off = if pressed {
            scale_px(1, dpi)
        } else {
            scale_px(3, dpi)
        };
        let shift = if pressed { scale_px(2, dpi) } else { 0 };
        let shifted = Rect::new(rect.x + shift, rect.y + shift, rect.w, rect.h);
        let sh_rect = Rect::new(
            shifted.x + sh_off,
            shifted.y + sh_off,
            shifted.w,
            shifted.h,
        );
        draw_rounded_rect(pm, sh_rect, radius, Some(Color::hex(0x1F1A17)), None);
        shifted
    } else {
        rect
    };

    let stroke = (border.a > 0 && border_w > 0.0).then_some((border, border_w));
    draw_rounded_rect(pm, draw_rect, radius, Some(bg), stroke);

    if focused {
        let pad = scale_px(3, dpi);
        let ring = Rect::new(
            draw_rect.x - pad,
            draw_rect.y - pad,
            draw_rect.w + 2 * pad,
            draw_rect.h + 2 * pad,
        );
        draw_rounded_rect(
            pm,
            ring,
            radius + pad as f32 * 0.7,
            None,
            Some((focus_ring, (2.0 * dpi).max(2.0))),
        );
    }

    let text_rect = Rect::new(
        draw_rect.x + scale_px(8, dpi),
        draw_rect.y,
        (draw_rect.w - scale_px(16, dpi)).max(1),
        draw_rect.h,
    );
    chrome.draw_text_line(
        pm,
        label,
        text_rect,
        BUTTON_FONT_LOGICAL * dpi,
        fg,
        false,
        true,
        TextAlign::Center,
        text_rect,
    );
}

pub(crate) fn render_dialog_bgra(
    spec: &DialogSpec<'_>,
    theme: &ThemeTokens,
    layout: &DialogLayout,
    state: DialogRenderState,
    dpi_scale: f32,
) -> Vec<u8> {
    if layout.win_w == 0 || layout.win_h == 0 {
        return Vec::new();
    }
    let Some(mut pixmap) = tiny_skia::Pixmap::new(layout.win_w, layout.win_h) else {
        return Vec::new();
    };
    let dpi = safe_dpi(dpi_scale);
    let pal = resolve_dialog_palette(theme, spec.tone, dpi);
    let card = layout.card_rect;
    let is_newsprint = theme.id == ThemeId::SwissNewsprint;

    let card_mask = build_rounded_rect_path(
        card.x as f32,
        card.y as f32,
        card.w as f32,
        card.h as f32,
        pal.card_radius,
    )
    .and_then(|path| {
        let mut mask = tiny_skia::Mask::new(layout.win_w, layout.win_h)?;
        mask.fill_path(
            &path,
            tiny_skia::FillRule::Winding,
            true,
            tiny_skia::Transform::identity(),
        );
        Some(mask)
    });

    let mut pm = pixmap.as_mut();

    // 1. Theme-specific shadow behind the card (transparent outer canvas via ULW_ALPHA).
    draw_card_shadow(&mut pm, card, pal.card_radius, theme, dpi);

    // 2. Card base fill.
    draw_rounded_rect(&mut pm, card, pal.card_radius, Some(pal.card_bg), None);

    // 3. Theme-specific interior signature layer (strictly clipped inside card_mask).
    match theme.id {
        ThemeId::SwissNewsprint => {
            draw_newsprint_halftone_strip(
                &mut pm,
                card,
                layout.header_divider_y,
                card_mask.as_ref(),
                dpi,
            );
        }
        ThemeId::SwissInk => {
            let bar_h = scale_px(3, dpi).max(3);
            if let Some(sk_r) = tiny_skia::Rect::from_xywh(
                card.x as f32,
                card.y as f32,
                card.w as f32,
                bar_h as f32,
            ) {
                let mut paint = tiny_skia::Paint::default();
                paint.set_color(to_skia_color(Color::hex(0xD63500)));
                pm.fill_rect(
                    sk_r,
                    &paint,
                    tiny_skia::Transform::identity(),
                    card_mask.as_ref(),
                );
            }
        }
        ThemeId::SwissNocturne => {}
        ThemeId::SwissBlueprint => {
            draw_blueprint_drafting_marks(&mut pm, card, dpi);
        }
        _ => {
            // D5 Sunset Glass family: warm ambient dual glow + 1px specular top rim.
            draw_glass_ambient_glows(&mut pm, card, theme, card_mask.as_ref());
            let spec_col = theme.specular_top();
            if spec_col.a > 0 {
                let inset = (pal.card_radius * 0.55).round() as i32;
                let spec_w = (card.w - 2 * inset).max(0);
                if spec_w > 0 {
                    fill_rect(
                        &mut pm,
                        Rect::new(card.x + inset, card.y + 1, spec_w, 1),
                        spec_col,
                    );
                }
            }
        }
    }

    // 4. Card outer border & Nocturne L-brackets.
    draw_rounded_rect(
        &mut pm,
        card,
        pal.card_radius,
        None,
        Some((pal.card_border, pal.card_border_w)),
    );
    if theme.id == ThemeId::SwissNocturne {
        draw_nocturne_corner_brackets(&mut pm, card, dpi);
    }

    // 5. Header divider & footer divider.
    let div_h = if is_newsprint {
        scale_px(2, dpi).max(1)
    } else {
        1
    };
    let div_inset = if is_newsprint {
        scale_px(2, dpi)
    } else {
        1
    };
    fill_rect(
        &mut pm,
        Rect::new(
            card.x + div_inset,
            layout.header_divider_y,
            (card.w - 2 * div_inset).max(1),
            div_h,
        ),
        pal.divider,
    );
    fill_rect(
        &mut pm,
        Rect::new(
            card.x + div_inset,
            layout.footer_divider_y,
            (card.w - 2 * div_inset).max(1),
            1,
        ),
        pal.divider,
    );

    // 6. Tone icon badge + title + close button + body + checkbox + footer buttons.
    DIALOG_RENDERER.with(|cell| {
        let mut chrome = cell.borrow_mut();

        // Icon badge
        let badge = layout.icon_badge_rect;
        let badge_r = if theme.is_swiss() {
            3.0 * dpi
        } else {
            8.0 * dpi
        };
        if is_newsprint {
            let off = scale_px(2, dpi);
            draw_rounded_rect(
                &mut pm,
                Rect::new(badge.x + off, badge.y + off, badge.w, badge.h),
                badge_r,
                Some(Color::hex(0x1F1A17)),
                None,
            );
            draw_rounded_rect(
                &mut pm,
                badge,
                badge_r,
                Some(pal.badge_bg),
                Some((Color::hex(0x1F1A17), 2.0 * dpi)),
            );
        } else {
            draw_rounded_rect(
                &mut pm,
                badge,
                badge_r,
                Some(pal.badge_bg),
                Some((pal.badge_border, 1.0 * dpi)),
            );
        }
        let icon_id = match spec.tone {
            DialogTone::Info => IconId::Shield,
            DialogTone::Warning | DialogTone::Danger => IconId::LockWarn,
        };
        let icon_sz = scale_px(18, dpi).max(12) as u32;
        chrome.draw_icon(
            &mut pm,
            icon_id,
            icon_sz,
            pal.badge_fg,
            badge.x + (badge.w - icon_sz as i32) / 2,
            badge.y + (badge.h - icon_sz as i32) / 2,
            badge,
            1.0,
        );

        // Title
        chrome.draw_text_line(
            &mut pm,
            spec.title,
            layout.title_rect,
            TITLE_FONT_LOGICAL * dpi,
            pal.title_fg,
            false,
            true,
            TextAlign::Left,
            layout.title_rect,
        );

        // Close button
        let close_r = layout.close_rect;
        let close_hot = state.hovered == DialogHitTarget::Close;
        if close_hot {
            draw_rounded_rect(
                &mut pm,
                close_r,
                pal.btn_radius.min(6.0 * dpi),
                Some(pal.close_hover_bg),
                None,
            );
        }
        let close_icon_sz = scale_px(14, dpi).max(10) as u32;
        chrome.draw_icon(
            &mut pm,
            IconId::Close,
            close_icon_sz,
            if close_hot {
                pal.close_hover_fg
            } else {
                pal.close_fg
            },
            close_r.x + (close_r.w - close_icon_sz as i32) / 2,
            close_r.y + (close_r.h - close_icon_sz as i32) / 2,
            close_r,
            1.0,
        );

        // Wrapped body text (with scroll offset & clip)
        let clamped_scroll = state.scroll_offset.clamp(0, layout.max_scroll);
        chrome.draw_wrapped_text(
            &mut pm,
            spec.message,
            layout.body_text_rect,
            clamped_scroll,
            BODY_FONT_LOGICAL * dpi,
            pal.body_fg,
            false,
            BODY_LINE_HEIGHT_MULT,
            layout.body_rect,
        );

        // Optional thin scrollbar thumb when body overflows
        if layout.max_scroll > 0 {
            let track_w = scale_px(4, dpi).max(3);
            let track_x = layout.body_rect.right() - track_w;
            let track_y = layout.body_rect.y + scale_px(2, dpi);
            let track_h = (layout.body_rect.h - scale_px(4, dpi)).max(16);
            let total_h = layout.body_content_h.max(layout.body_rect.h + 1);
            let max_thumb_h = (track_h as f32).max(1.0);
            let min_thumb_h = (scale_px(22, dpi) as f32).min(max_thumb_h);
            let thumb_h = ((layout.body_rect.h as f32 / total_h as f32) * track_h as f32)
                .round()
                .clamp(min_thumb_h, max_thumb_h) as i32;
            let travel = (track_h - thumb_h).max(0);
            let thumb_y = track_y
                + ((clamped_scroll as f32 / layout.max_scroll as f32) * travel as f32).round()
                    as i32;
            draw_rounded_rect(
                &mut pm,
                Rect::new(track_x, thumb_y, track_w, thumb_h),
                track_w as f32 * 0.5,
                Some(pal.scroll_thumb),
                None,
            );
        }

        // Optional checkbox row
        if let (Some(cb_label), Some(cb_row), Some(cb_box), Some(cb_lbl_rect)) = (
            spec.checkbox_label,
            layout.checkbox_rect,
            layout.checkbox_box_rect,
            layout.checkbox_label_rect,
        ) {
            let cb_hot = state.hovered == DialogHitTarget::Checkbox;
            let cb_focused = state.focus == DialogFocus::Checkbox;
            if cb_hot {
                draw_rounded_rect(
                    &mut pm,
                    cb_row,
                    pal.btn_radius.min(6.0 * dpi),
                    Some(pal.close_hover_bg),
                    None,
                );
            }
            if cb_focused {
                draw_rounded_rect(
                    &mut pm,
                    cb_row,
                    pal.btn_radius.min(6.0 * dpi),
                    None,
                    Some((pal.focus_ring, (2.0 * dpi).max(2.0))),
                );
            }
            let box_fill = if state.checkbox_checked {
                pal.checkbox_checked_bg
            } else {
                pal.checkbox_bg
            };
            let box_border = if state.checkbox_checked {
                if is_newsprint {
                    Color::hex(0x1F1A17)
                } else {
                    pal.checkbox_checked_bg
                }
            } else {
                pal.checkbox_border
            };
            let box_bw = if is_newsprint { 2.0 * dpi } else { 1.5 * dpi };
            draw_rounded_rect(
                &mut pm,
                cb_box,
                3.0 * dpi,
                Some(box_fill),
                Some((box_border, box_bw)),
            );
            if state.checkbox_checked {
                draw_checkmark(&mut pm, cb_box, pal.checkbox_check_fg, dpi);
            }
            chrome.draw_text_line(
                &mut pm,
                cb_label,
                cb_lbl_rect,
                CHECKBOX_FONT_LOGICAL * dpi,
                pal.body_fg,
                false,
                false,
                TextAlign::Left,
                cb_lbl_rect,
            );
        }

        // Secondary button (if present)
        let btn_bw = match theme.id {
            ThemeId::SwissNewsprint => 2.0 * dpi,
            ThemeId::SwissBlueprint => 1.5 * dpi,
            _ => 1.0 * dpi,
        };
        if let (Some(sec_label), Some(sec_rect)) = (spec.secondary_label, layout.secondary_rect) {
            let sec_hot = state.hovered == DialogHitTarget::Secondary;
            let sec_pressed = state.pressed == DialogHitTarget::Secondary && sec_hot;
            let sec_bg = if sec_hot {
                pal.secondary_hover_bg
            } else {
                pal.secondary_bg
            };
            draw_dialog_button(
                &mut pm,
                &mut chrome,
                sec_rect,
                sec_label,
                sec_bg,
                pal.secondary_fg,
                pal.secondary_border,
                btn_bw,
                pal.btn_radius,
                is_newsprint,
                sec_pressed,
                state.focus == DialogFocus::Secondary,
                pal.focus_ring,
                dpi,
            );
        }

        // Primary button
        let pri_hot = state.hovered == DialogHitTarget::Primary;
        let pri_pressed = state.pressed == DialogHitTarget::Primary && pri_hot;
        let pri_bg = if pri_hot {
            pal.primary_hover_bg
        } else {
            pal.primary_bg
        };
        let pri_bw = if is_newsprint {
            2.0 * dpi
        } else if pal.primary_border.a > 0 {
            1.0 * dpi
        } else {
            0.0
        };
        draw_dialog_button(
            &mut pm,
            &mut chrome,
            layout.primary_rect,
            spec.primary_label,
            pri_bg,
            pal.primary_fg,
            pal.primary_border,
            pri_bw,
            pal.btn_radius,
            is_newsprint,
            pri_pressed,
            state.focus == DialogFocus::Primary,
            pal.focus_ring,
            dpi,
        );
    });

    let byte_len = (layout.win_w as usize) * (layout.win_h as usize) * 4;
    let mut bgra = vec![0u8; byte_len];
    copy_rgba_to_bgra(pixmap.data(), &mut bgra);
    bgra
}

struct OwnerEnableGuard {
    owner: HWND,
    disabled: bool,
}

impl OwnerEnableGuard {
    fn new(owner: HWND) -> Self {
        let disabled = if !owner.0.is_null() && unsafe { IsWindow(Some(owner)).as_bool() } {
            // EnableWindow returns nonzero if the window was ALREADY disabled.
            // Only the outermost modal guard should re-enable and re-activate the owner.
            let was_already_disabled = unsafe { EnableWindow(owner, false).as_bool() };
            !was_already_disabled
        } else {
            false
        };
        Self { owner, disabled }
    }

    fn restore(&mut self) {
        if self.disabled {
            self.disabled = false;
            if unsafe { IsWindow(Some(self.owner)).as_bool() } {
                unsafe {
                    let _ = EnableWindow(self.owner, true);
                    let _ = SetActiveWindow(self.owner);
                }
            }
        }
    }
}

impl Drop for OwnerEnableGuard {
    fn drop(&mut self) {
        self.restore();
    }
}

struct ModalDialogState {
    title: String,
    message: String,
    tone: DialogTone,
    primary_label: String,
    secondary_label: Option<String>,
    default_secondary: bool,
    checkbox_label: Option<String>,
    theme: ThemeTokens,
    dpi_scale: f32,
    layout: DialogLayout,
    win_x: i32,
    win_y: i32,
    render_state: DialogRenderState,
    cached_bgra: Option<(i32, i32, Vec<u8>)>,
    tracking_leave: bool,
    dragging: bool,
    drag_start_cursor: POINT,
    drag_start_win: POINT,
    anim_start: Option<Instant>,
    current_alpha: u8,
    done: bool,
    result: DialogResult,
}

impl ModalDialogState {
    fn as_spec(&self) -> DialogSpec<'_> {
        DialogSpec {
            title: &self.title,
            message: &self.message,
            tone: self.tone,
            primary_label: &self.primary_label,
            secondary_label: self.secondary_label.as_deref(),
            default_secondary: self.default_secondary,
            checkbox_label: self.checkbox_label.as_deref(),
            animations_enabled: self.anim_start.is_some(),
        }
    }

    fn has_checkbox(&self) -> bool {
        self.checkbox_label.is_some()
    }

    fn invalidate_cache(&mut self) {
        self.cached_bgra = None;
    }

    fn toggle_checkbox(&mut self) {
        self.render_state.checkbox_checked = !self.render_state.checkbox_checked;
        self.invalidate_cache();
    }

    fn ensure_cached_bgra(&mut self) -> (u32, u32, &[u8]) {
        let target_w = self.layout.win_w as i32;
        let target_h = self.layout.win_h as i32;
        let expected_len = (self.layout.win_w as usize)
            .saturating_mul(self.layout.win_h as usize)
            .saturating_mul(4);
        let needs_render = match self.cached_bgra {
            Some((cw, ch, ref buf)) => {
                cw != target_w || ch != target_h || buf.len() != expected_len
            }
            None => true,
        };
        if needs_render {
            let spec = self.as_spec();
            let bgra = render_dialog_bgra(
                &spec,
                &self.theme,
                &self.layout,
                self.render_state,
                self.dpi_scale,
            );
            self.cached_bgra = Some((target_w, target_h, bgra));
        }
        let Some((cw, ch, ref buf)) = self.cached_bgra else {
            return (0, 0, &[]);
        };
        (cw.max(0) as u32, ch.max(0) as u32, buf.as_slice())
    }

    fn render_and_present(&mut self, hwnd: HWND) {
        let win_x = self.win_x;
        let win_y = self.win_y;
        let alpha = self.current_alpha;
        let (w, h, bgra) = self.ensure_cached_bgra();
        present_layered_bgra(hwnd, win_x, win_y, w, h, bgra, alpha);
    }

    fn apply_dpi_change(&mut self, new_dpi_scale: f32, suggested: Option<RECT>, work: RECT) {
        let dpi = safe_dpi(new_dpi_scale);
        let work_w = (work.right - work.left).max(400);
        let work_h = (work.bottom - work.top).max(320);
        let spec = self.as_spec();
        let new_layout = compute_dialog_layout(&spec, &self.theme, dpi, work_w, work_h);

        let (center_x, center_y) = match suggested {
            Some(s) if s.right > s.left && s.bottom > s.top => (
                s.left + (s.right - s.left) / 2,
                s.top + (s.bottom - s.top) / 2,
            ),
            _ => (
                self.win_x + (self.layout.win_w as i32) / 2,
                self.win_y + (self.layout.win_h as i32) / 2,
            ),
        };
        let raw_win_x = center_x - (new_layout.win_w as i32) / 2;
        let raw_win_y = center_y - (new_layout.win_h as i32) / 2;
        let margin = scale_px(8, dpi);
        let max_card_x = (work.right - margin - new_layout.card_rect.w).max(work.left + margin);
        let max_card_y = (work.bottom - margin - new_layout.card_rect.h).max(work.top + margin);
        let card_x = (raw_win_x + new_layout.card_rect.x).clamp(work.left + margin, max_card_x);
        let card_y = (raw_win_y + new_layout.card_rect.y).clamp(work.top + margin, max_card_y);

        self.dpi_scale = dpi;
        self.layout = new_layout;
        self.render_state.scroll_offset = self
            .render_state
            .scroll_offset
            .clamp(0, self.layout.max_scroll);
        self.win_x = card_x - self.layout.card_rect.x;
        self.win_y = card_y - self.layout.card_rect.y;
        self.invalidate_cache();
    }

    fn finish(&mut self, confirmed: bool) {
        self.result = DialogResult {
            confirmed,
            checkbox_checked: self.render_state.checkbox_checked,
        };
        self.done = true;
    }

    fn activate_focused(&mut self) -> Option<DialogResult> {
        match self.render_state.focus {
            DialogFocus::Primary => {
                self.finish(true);
                Some(self.result)
            }
            DialogFocus::Secondary => {
                self.finish(false);
                Some(self.result)
            }
            DialogFocus::Checkbox => {
                if self.has_checkbox() {
                    self.toggle_checkbox();
                    None
                } else {
                    let confirm_default =
                        !(self.default_secondary && self.secondary_label.is_some());
                    self.finish(confirm_default);
                    Some(self.result)
                }
            }
        }
    }
}

fn is_select_object_error(obj: HGDIOBJ) -> bool {
    obj.is_invalid() || obj.0 as isize == -1
}

fn present_layered_bgra(
    hwnd: HWND,
    win_x: i32,
    win_y: i32,
    width: u32,
    height: u32,
    bgra: &[u8],
    alpha: u8,
) {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4));
    if width == 0 || height == 0 || expected != Some(bgra.len()) {
        return;
    }
    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return;
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(None, screen_dc);
            return;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        if let Ok(hbmp) = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            if !hbmp.is_invalid() && !bits.is_null() {
                std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
                let old_obj = SelectObject(mem_dc, HGDIOBJ(hbmp.0));
                if is_select_object_error(old_obj) {
                    let _ = DeleteObject(HGDIOBJ(hbmp.0));
                    let _ = DeleteDC(mem_dc);
                    let _ = ReleaseDC(None, screen_dc);
                    return;
                }
                let pt_dst = POINT { x: win_x, y: win_y };
                let pt_src = POINT { x: 0, y: 0 };
                let sz = SIZE {
                    cx: width as i32,
                    cy: height as i32,
                };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: alpha,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let _ = UpdateLayeredWindow(
                    hwnd,
                    Some(screen_dc),
                    Some(&pt_dst),
                    Some(&sz),
                    Some(mem_dc),
                    Some(&pt_src),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                let _ = SelectObject(mem_dc, old_obj);
            }
            if !hbmp.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(hbmp.0));
            }
        }
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
    }
}

fn with_dialog_state<R>(
    hwnd: HWND,
    f: impl FnOnce(&mut ModalDialogState) -> R,
) -> Option<R> {
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw == 0 {
        return None;
    }
    let cell = unsafe { &*(raw as *const RefCell<ModalDialogState>) };
    cell.try_borrow_mut().ok().map(|mut st| f(&mut st))
}

fn cursor_xy_from_lparam(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

unsafe extern "system" fn dialog_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam.0 == DIALOG_ANIM_TIMER_ID {
                let finished = with_dialog_state(hwnd, |st| {
                    let Some(start) = st.anim_start else {
                        st.current_alpha = 255;
                        st.render_and_present(hwnd);
                        return true;
                    };
                    let elapsed_ms = start.elapsed().as_secs_f32() * 1000.0;
                    let t = (elapsed_ms / DIALOG_ANIM_DURATION_MS).clamp(0.0, 1.0);
                    let eased = ease_out_cubic(t);
                    st.current_alpha = (eased * 255.0).round().clamp(0.0, 255.0) as u8;
                    if t >= 1.0 {
                        st.current_alpha = 255;
                        st.anim_start = None;
                    }
                    st.render_and_present(hwnd);
                    t >= 1.0
                })
                .unwrap_or(true);
                if finished {
                    let _ = KillTimer(Some(hwnd), DIALOG_ANIM_TIMER_ID);
                }
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as f32;
            let new_scale = safe_dpi(new_dpi / 96.0);
            let suggested = (lparam.0 != 0).then(|| *(lparam.0 as *const RECT));
            let work = suggested
                .map_or_else(|| monitor_work_area_for(hwnd), monitor_work_area_for_rect);
            let _ = with_dialog_state(hwnd, |st| {
                st.apply_dpi_change(new_scale, suggested, work);
                if st.dragging {
                    st.drag_start_win = POINT {
                        x: st.win_x,
                        y: st.win_y,
                    };
                    let mut cur = POINT::default();
                    if GetCursorPos(&mut cur).is_ok() {
                        st.drag_start_cursor = cur;
                    }
                }
                st.render_and_present(hwnd);
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = cursor_xy_from_lparam(lparam);
            let mut need_track = false;
            let _ = with_dialog_state(hwnd, |st| {
                if st.dragging {
                    let mut cur = POINT::default();
                    if GetCursorPos(&mut cur).is_ok() {
                        let new_x = st.drag_start_win.x + (cur.x - st.drag_start_cursor.x);
                        let new_y = st.drag_start_win.y + (cur.y - st.drag_start_cursor.y);
                        if new_x != st.win_x || new_y != st.win_y {
                            st.win_x = new_x;
                            st.win_y = new_y;
                            let _ = SetWindowPos(
                                hwnd,
                                None,
                                new_x,
                                new_y,
                                0,
                                0,
                                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                            );
                        }
                    }
                    return;
                }
                if !st.tracking_leave {
                    st.tracking_leave = true;
                    need_track = true;
                }
                let hit = hit_test_dialog(&st.layout, x, y);
                if hit != st.render_state.hovered {
                    st.render_state.hovered = hit;
                    st.invalidate_cache();
                    st.render_and_present(hwnd);
                }
            });
            if need_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let _ = with_dialog_state(hwnd, |st| {
                st.tracking_leave = false;
                if st.render_state.hovered != DialogHitTarget::None {
                    st.render_state.hovered = DialogHitTarget::None;
                    st.invalidate_cache();
                    st.render_and_present(hwnd);
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let hit_code = (lparam.0 & 0xFFFF) as u16 as u32;
            if hit_code == HTCLIENT {
                let is_hand = with_dialog_state(hwnd, |st| {
                    matches!(
                        st.render_state.hovered,
                        DialogHitTarget::Close
                            | DialogHitTarget::Checkbox
                            | DialogHitTarget::Primary
                            | DialogHitTarget::Secondary
                    )
                })
                .unwrap_or(false);
                let cursor_id = if is_hand { IDC_HAND } else { IDC_ARROW };
                if let Ok(cur) = LoadCursorW(None, cursor_id) {
                    let _ = SetCursor(Some(cur));
                }
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = cursor_xy_from_lparam(lparam);
            let _ = SetFocus(Some(hwnd));
            let _ = with_dialog_state(hwnd, |st| {
                let hit = hit_test_dialog(&st.layout, x, y);
                if hit != st.render_state.hovered {
                    st.render_state.hovered = hit;
                    st.invalidate_cache();
                }
                if hit == DialogHitTarget::HeaderDrag {
                    let mut cur = POINT::default();
                    if GetCursorPos(&mut cur).is_ok() {
                        st.dragging = true;
                        st.drag_start_cursor = cur;
                        st.drag_start_win = POINT {
                            x: st.win_x,
                            y: st.win_y,
                        };
                        let _ = SetCapture(hwnd);
                    }
                    return;
                }
                if matches!(
                    hit,
                    DialogHitTarget::Close
                        | DialogHitTarget::Checkbox
                        | DialogHitTarget::Primary
                        | DialogHitTarget::Secondary
                ) {
                    st.render_state.pressed = hit;
                    match hit {
                        DialogHitTarget::Checkbox => st.render_state.focus = DialogFocus::Checkbox,
                        DialogHitTarget::Secondary => {
                            st.render_state.focus = DialogFocus::Secondary
                        }
                        DialogHitTarget::Primary => st.render_state.focus = DialogFocus::Primary,
                        _ => {}
                    }
                    st.invalidate_cache();
                    let _ = SetCapture(hwnd);
                    st.render_and_present(hwnd);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = cursor_xy_from_lparam(lparam);
            let mut had_capture = false;
            let _ = with_dialog_state(hwnd, |st| {
                if st.dragging {
                    st.dragging = false;
                    had_capture = true;
                    return;
                }
                let pressed = st.render_state.pressed;
                if pressed != DialogHitTarget::None {
                    st.render_state.pressed = DialogHitTarget::None;
                    had_capture = true;
                    let hit = hit_test_dialog(&st.layout, x, y);
                    st.render_state.hovered = hit;
                    if hit == pressed {
                        match pressed {
                            DialogHitTarget::Close | DialogHitTarget::Secondary => {
                                st.finish(false);
                                return;
                            }
                            DialogHitTarget::Primary => {
                                st.finish(true);
                                return;
                            }
                            DialogHitTarget::Checkbox => {
                                st.toggle_checkbox();
                            }
                            _ => {}
                        }
                    }
                    st.invalidate_cache();
                    st.render_and_present(hwnd);
                }
            });
            if had_capture {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            let _ = with_dialog_state(hwnd, |st| {
                st.dragging = false;
                if st.render_state.pressed != DialogHitTarget::None {
                    st.render_state.pressed = DialogHitTarget::None;
                    st.invalidate_cache();
                    st.render_and_present(hwnd);
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as i32;
            let _ = with_dialog_state(hwnd, |st| {
                if st.layout.max_scroll <= 0 {
                    return;
                }
                let step = scale_px(36, st.dpi_scale).max(16);
                let scroll_delta = (-delta * step) / 120;
                let next = (st.render_state.scroll_offset + scroll_delta)
                    .clamp(0, st.layout.max_scroll);
                if next != st.render_state.scroll_offset {
                    st.render_state.scroll_offset = next;
                    st.invalidate_cache();
                    st.render_and_present(hwnd);
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = (wparam.0 & 0xFFFF) as u16;
            let _ = with_dialog_state(hwnd, |st| {
                if vk == VK_ESCAPE.0 {
                    st.finish(false);
                    return;
                }
                if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                    if st.activate_focused().is_none() {
                        st.render_and_present(hwnd);
                    }
                    return;
                }
                let has_cb = st.has_checkbox();
                let has_sec = st.secondary_label.is_some();
                if vk == VK_TAB.0 {
                    let shift_down = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                    let next = cycle_focus(st.render_state.focus, has_cb, has_sec, shift_down);
                    if next != st.render_state.focus {
                        st.render_state.focus = next;
                        st.invalidate_cache();
                        st.render_and_present(hwnd);
                    }
                    return;
                }
                if vk == VK_LEFT.0 {
                    let next = cycle_focus(st.render_state.focus, has_cb, has_sec, true);
                    if next != st.render_state.focus {
                        st.render_state.focus = next;
                        st.invalidate_cache();
                        st.render_and_present(hwnd);
                    }
                    return;
                }
                if vk == VK_RIGHT.0 {
                    let next = cycle_focus(st.render_state.focus, has_cb, has_sec, false);
                    if next != st.render_state.focus {
                        st.render_state.focus = next;
                        st.invalidate_cache();
                        st.render_and_present(hwnd);
                    }
                    return;
                }
                if (vk == VK_UP.0 || vk == VK_DOWN.0) && st.layout.max_scroll > 0 {
                    let step = scale_px(28, st.dpi_scale).max(14);
                    let delta = if vk == VK_UP.0 { -step } else { step };
                    let next = (st.render_state.scroll_offset + delta)
                        .clamp(0, st.layout.max_scroll);
                    if next != st.render_state.scroll_offset {
                        st.render_state.scroll_offset = next;
                        st.invalidate_cache();
                        st.render_and_present(hwnd);
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = with_dialog_state(hwnd, |st| st.finish(false));
            LRESULT(0)
        }
        WM_NCDESTROY => {
            let raw = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if raw != 0 {
                let rc = Rc::from_raw(raw as *const RefCell<ModalDialogState>);
                if let Ok(mut st) = rc.try_borrow_mut() {
                    if !st.done {
                        st.result.confirmed = false;
                        st.done = true;
                    }
                };
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn ensure_dialog_class_registered(hinst: HINSTANCE) {
    REGISTER_DIALOG_CLASS.call_once(|| {
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(dialog_wnd_proc),
            hInstance: hinst,
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            lpszClassName: DIALOG_CLASS_NAME,
            ..Default::default()
        };
        unsafe {
            let _ = RegisterClassExW(&wc);
        }
    });
}

fn monitor_work_area_for(owner: HWND) -> RECT {
    let mon = unsafe { MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(mon, &mut mi).as_bool() } {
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

fn monitor_work_area_for_rect(rect: RECT) -> RECT {
    let mon = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(mon, &mut mi).as_bool() } {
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

pub fn show_modal_dialog(
    owner_hwnd: isize,
    spec: &DialogSpec<'_>,
    theme: &ThemeTokens,
    dpi_scale: f32,
) -> DialogResult {
    let owner = HWND(owner_hwnd as *mut _);
    let dpi = safe_dpi(dpi_scale);
    let work = monitor_work_area_for(owner);
    let work_w = (work.right - work.left).max(400);
    let work_h = (work.bottom - work.top).max(320);

    let layout = compute_dialog_layout(spec, theme, dpi, work_w, work_h);

    let mut owner_rc = work;
    if !owner.0.is_null()
        && unsafe { IsWindow(Some(owner)).as_bool() }
        && !unsafe { IsIconic(owner).as_bool() }
    {
        let mut rc = RECT::default();
        if unsafe { GetWindowRect(owner, &mut rc).is_ok() }
            && rc.right > rc.left
            && rc.bottom > rc.top
        {
            owner_rc = rc;
        }
    }

    let owner_cx = owner_rc.left + (owner_rc.right - owner_rc.left) / 2;
    let owner_cy = owner_rc.top + (owner_rc.bottom - owner_rc.top) / 2;
    let margin = scale_px(8, dpi);
    let max_card_x = (work.right - margin - layout.card_rect.w).max(work.left + margin);
    let max_card_y = (work.bottom - margin - layout.card_rect.h).max(work.top + margin);
    let card_x = (owner_cx - layout.card_rect.w / 2).clamp(work.left + margin, max_card_x);
    let card_y = (owner_cy - layout.card_rect.h / 2).clamp(work.top + margin, max_card_y);
    let win_x = card_x - layout.card_rect.x;
    let win_y = card_y - layout.card_rect.y;

    let Ok(hmod) = (unsafe { GetModuleHandleW(None) }) else {
        return DialogResult {
            confirmed: false,
            checkbox_checked: false,
        };
    };
    let hinst = HINSTANCE(hmod.0);
    ensure_dialog_class_registered(hinst);

    let mut owner_guard = OwnerEnableGuard::new(owner);

    let dialog_hwnd = match unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            DIALOG_CLASS_NAME,
            w!(""),
            WS_POPUP | WS_CLIPSIBLINGS,
            win_x,
            win_y,
            layout.win_w as i32,
            layout.win_h as i32,
            (!owner.0.is_null()).then_some(owner),
            None,
            Some(hinst),
            None,
        )
    } {
        Ok(h) => h,
        Err(_) => {
            owner_guard.restore();
            return DialogResult {
                confirmed: false,
                checkbox_checked: false,
            };
        }
    };

    let init_alpha = if spec.animations_enabled { 0 } else { 255 };
    let state_rc = Rc::new(RefCell::new(ModalDialogState {
        title: spec.title.to_string(),
        message: spec.message.to_string(),
        tone: spec.tone,
        primary_label: spec.primary_label.to_string(),
        secondary_label: spec.secondary_label.map(str::to_string),
        default_secondary: spec.default_secondary,
        checkbox_label: spec.checkbox_label.map(str::to_string),
        theme: *theme,
        dpi_scale: dpi,
        layout,
        win_x,
        win_y,
        render_state: DialogRenderState {
            hovered: DialogHitTarget::None,
            pressed: DialogHitTarget::None,
            focus: initial_focus(spec),
            checkbox_checked: false,
            scroll_offset: 0,
        },
        cached_bgra: None,
        tracking_leave: false,
        dragging: false,
        drag_start_cursor: POINT::default(),
        drag_start_win: POINT { x: win_x, y: win_y },
        anim_start: spec.animations_enabled.then(Instant::now),
        current_alpha: init_alpha,
        done: false,
        result: DialogResult {
            confirmed: false,
            checkbox_checked: false,
        },
    }));

    unsafe {
        let state_ptr = Rc::into_raw(Rc::clone(&state_rc)) as isize;
        SetWindowLongPtrW(dialog_hwnd, GWLP_USERDATA, state_ptr);
    }

    state_rc.borrow_mut().render_and_present(dialog_hwnd);

    unsafe {
        let _ = ShowWindow(dialog_hwnd, SW_SHOW);
        let _ = SetWindowPos(
            dialog_hwnd,
            Some(HWND_TOP),
            win_x,
            win_y,
            layout.win_w as i32,
            layout.win_h as i32,
            SWP_NOSIZE,
        );
        let _ = SetActiveWindow(dialog_hwnd);
        let _ = SetFocus(Some(dialog_hwnd));
        if spec.animations_enabled {
            let tid = SetTimer(
                Some(dialog_hwnd),
                DIALOG_ANIM_TIMER_ID,
                DIALOG_ANIM_FRAME_MS,
                None,
            );
            if tid == 0 {
                let mut st = state_rc.borrow_mut();
                st.current_alpha = 255;
                st.anim_start = None;
                st.render_and_present(dialog_hwnd);
            }
        }
    }

    let mut msg = MSG::default();
    let mut quit_code: Option<i32> = None;
    while !state_rc.borrow().done && unsafe { IsWindow(Some(dialog_hwnd)).as_bool() } {
        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if ret.0 == 0 {
            quit_code = Some(msg.wParam.0 as i32);
            let mut st = state_rc.borrow_mut();
            st.result.confirmed = false;
            st.done = true;
            break;
        }
        if ret.0 < 0 {
            let mut st = state_rc.borrow_mut();
            st.result.confirmed = false;
            st.done = true;
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let result = state_rc.borrow().result;
    unsafe {
        let _ = KillTimer(Some(dialog_hwnd), DIALOG_ANIM_TIMER_ID);
    }
    // Always re-enable and activate owner BEFORE destroying the modal window so Windows
    // never drops focus to a background application.
    owner_guard.restore();
    if unsafe { IsWindow(Some(dialog_hwnd)).as_bool() } {
        unsafe {
            let _ = DestroyWindow(dialog_hwnd);
        }
    }
    if let Some(code) = quit_code {
        unsafe {
            PostQuitMessage(code);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{all_themes, contrast_ratio, theme_by_id};

    fn sample_confirm_spec<'a>() -> DialogSpec<'a> {
        DialogSpec {
            title: "Çoklu Sekme Uyarısı",
            message: "Şu anda 7 açık sekme var.\n\nTüm sekmeleri kapatmak istediğinize emin misiniz?",
            tone: DialogTone::Warning,
            primary_label: "Kapat",
            secondary_label: Some("İptal"),
            default_secondary: true,
            checkbox_label: Some("Çoklu sekme uyarısını bir daha gösterme"),
            animations_enabled: true,
        }
    }

    #[test]
    fn layout_wrapping_and_overflow_scrolling_work() {
        let theme = theme_by_id(ThemeId::SunsetGlass);
        let short_spec = sample_confirm_spec();
        let short_layout = compute_dialog_layout(&short_spec, theme, 1.0, 1280, 800);
        assert!(short_layout.win_w > 0 && short_layout.win_h > 0);
        assert_eq!(short_layout.max_scroll, 0);
        assert!(short_layout.checkbox_rect.is_some());
        assert!(short_layout.secondary_rect.is_some());
        assert!(short_layout.card_rect.h <= (800.0 * 0.65) as i32 + 2);

        let long_msg = (1..=45)
            .map(|i| format!("Satır {i}: Chrome yer imleri ve şifre aktarım özeti — klasör ve öğe ayrıntıları."))
            .collect::<Vec<_>>()
            .join("\n");
        let long_spec = DialogSpec {
            title: "İçe Aktarma Özeti",
            message: &long_msg,
            tone: DialogTone::Info,
            primary_label: "Tamam",
            secondary_label: None,
            default_secondary: false,
            checkbox_label: None,
            animations_enabled: false,
        };
        let long_layout = compute_dialog_layout(&long_spec, theme, 1.0, 1280, 720);
        assert!(
            long_layout.max_scroll > 0,
            "long body must overflow with positive max_scroll"
        );
        assert!(long_layout.body_content_h > long_layout.body_rect.h);
        assert!(long_layout.card_rect.h <= (720.0 * 0.65) as i32 + 2);
        assert!(long_layout.checkbox_rect.is_none());
        assert!(long_layout.secondary_rect.is_none());

        // Render scrolled state at bottom without panicking and verify non-empty alpha pixels.
        let bgra = render_dialog_bgra(
            &long_spec,
            theme,
            &long_layout,
            DialogRenderState {
                hovered: DialogHitTarget::Body,
                pressed: DialogHitTarget::None,
                focus: DialogFocus::Primary,
                checkbox_checked: false,
                scroll_offset: long_layout.max_scroll,
            },
            1.0,
        );
        assert_eq!(
            bgra.len(),
            (long_layout.win_w as usize) * (long_layout.win_h as usize) * 4
        );
        assert!(bgra.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
    }

    #[test]
    fn hit_testing_covers_all_interactive_regions() {
        let theme = theme_by_id(ThemeId::SwissNewsprint);
        let spec = sample_confirm_spec();
        let layout = compute_dialog_layout(&spec, theme, 1.25, 1920, 1080);

        let center = |r: Rect| (r.x + r.w / 2, r.y + r.h / 2);

        let (cx, cy) = center(layout.close_rect);
        assert_eq!(hit_test_dialog(&layout, cx, cy), DialogHitTarget::Close);

        let (tx, ty) = center(layout.title_rect);
        assert_eq!(
            hit_test_dialog(&layout, tx, ty),
            DialogHitTarget::HeaderDrag
        );

        let (bx, by) = center(layout.body_rect);
        assert_eq!(hit_test_dialog(&layout, bx, by), DialogHitTarget::Body);

        let (cbx, cby) = center(layout.checkbox_rect.unwrap());
        assert_eq!(
            hit_test_dialog(&layout, cbx, cby),
            DialogHitTarget::Checkbox
        );

        let (sx, sy) = center(layout.secondary_rect.unwrap());
        assert_eq!(
            hit_test_dialog(&layout, sx, sy),
            DialogHitTarget::Secondary
        );

        let (px, py) = center(layout.primary_rect);
        assert_eq!(hit_test_dialog(&layout, px, py), DialogHitTarget::Primary);

        // Outside the card (in transparent shadow margin) must return None.
        assert_eq!(hit_test_dialog(&layout, 0, 0), DialogHitTarget::None);
    }

    #[test]
    fn keyboard_focus_cycling_works_with_and_without_checkbox() {
        // With checkbox + secondary: Checkbox -> Secondary -> Primary -> Checkbox
        assert_eq!(
            cycle_focus(DialogFocus::Checkbox, true, true, false),
            DialogFocus::Secondary
        );
        assert_eq!(
            cycle_focus(DialogFocus::Secondary, true, true, false),
            DialogFocus::Primary
        );
        assert_eq!(
            cycle_focus(DialogFocus::Primary, true, true, false),
            DialogFocus::Checkbox
        );
        // Reverse
        assert_eq!(
            cycle_focus(DialogFocus::Checkbox, true, true, true),
            DialogFocus::Primary
        );
        assert_eq!(
            cycle_focus(DialogFocus::Primary, true, true, true),
            DialogFocus::Secondary
        );

        // Without checkbox, with secondary: Secondary <-> Primary
        assert_eq!(
            cycle_focus(DialogFocus::Secondary, false, true, false),
            DialogFocus::Primary
        );
        assert_eq!(
            cycle_focus(DialogFocus::Primary, false, true, false),
            DialogFocus::Secondary
        );
        assert_eq!(
            cycle_focus(DialogFocus::Secondary, false, true, true),
            DialogFocus::Primary
        );

        // Single button OK alert (no checkbox, no secondary)
        assert_eq!(
            cycle_focus(DialogFocus::Primary, false, false, false),
            DialogFocus::Primary
        );
        assert_eq!(
            cycle_focus(DialogFocus::Primary, false, false, true),
            DialogFocus::Primary
        );

        // Initial focus honors default_secondary
        let spec_sec = sample_confirm_spec();
        assert_eq!(initial_focus(&spec_sec), DialogFocus::Secondary);
        let mut spec_pri = sample_confirm_spec();
        spec_pri.default_secondary = false;
        assert_eq!(initial_focus(&spec_pri), DialogFocus::Primary);
        spec_pri.default_secondary = true;
        spec_pri.secondary_label = None;
        assert_eq!(initial_focus(&spec_pri), DialogFocus::Primary);
    }

    #[test]
    fn renders_non_empty_premultiplied_bgra_across_all_8_themes() {
        let themes = all_themes();
        assert_eq!(themes.len(), 8);
        let tones = [DialogTone::Info, DialogTone::Warning, DialogTone::Danger];
        for theme in themes {
            for tone in tones {
                let spec = DialogSpec {
                    title: "Tema Testi — Başlık",
                    message: "Bu bir 8 temalı yerel diyalog penceresi gövde metnidir.\nİkinci satır kontrolü.",
                    tone,
                    primary_label: if tone == DialogTone::Danger {
                        "Yine de Aç"
                    } else {
                        "Kapat"
                    },
                    secondary_label: Some("İptal"),
                    default_secondary: true,
                    checkbox_label: Some("Bir daha gösterme"),
                    animations_enabled: false,
                };
                let layout = compute_dialog_layout(&spec, theme, 1.0, 1280, 800);
                let bgra = render_dialog_bgra(
                    &spec,
                    theme,
                    &layout,
                    DialogRenderState {
                        hovered: DialogHitTarget::Primary,
                        pressed: DialogHitTarget::None,
                        focus: DialogFocus::Secondary,
                        checkbox_checked: true,
                        scroll_offset: 0,
                    },
                    1.0,
                );
                let expected = (layout.win_w as usize) * (layout.win_h as usize) * 4;
                assert_eq!(bgra.len(), expected, "{} ({tone:?}) wrong byte len", theme.code);

                let mut opaque_count = 0usize;
                let mut shadow_translucent_count = 0usize;
                for px in bgra.as_chunks::<4>().0 {
                    let a = px[3];
                    // Premultiplied BGRA invariant required by UpdateLayeredWindow(ULW_ALPHA)
                    assert!(px[0] <= a && px[1] <= a && px[2] <= a);
                    if a >= 240 {
                        opaque_count += 1;
                    } else if a > 0 {
                        shadow_translucent_count += 1;
                    }
                }
                assert!(
                    opaque_count > 10_000,
                    "{} ({tone:?}) rendered too few card pixels: {opaque_count}",
                    theme.code
                );
                assert!(
                    shadow_translucent_count > 0 || theme.id == ThemeId::SwissNewsprint,
                    "{} ({tone:?}) expected anti-aliased/shadow pixels",
                    theme.code
                );
            }
        }
    }

    #[test]
    fn all_8_themes_meet_wcag_aa_contrast_for_dialog_elements() {
        let backdrops = [Color::hex(0x000000), Color::hex(0xFFFFFF)];
        let tones = [DialogTone::Info, DialogTone::Warning, DialogTone::Danger];
        for theme in all_themes() {
            for tone in tones {
                let pal = resolve_dialog_palette(theme, tone, 1.0);
                for backdrop in backdrops {
                    let card_eff = pal.card_bg.opaque_over(backdrop);
                    let title_ratio = contrast_ratio(pal.title_fg, card_eff);
                    let body_ratio = contrast_ratio(pal.body_fg, card_eff);
                    assert!(
                        title_ratio >= 7.0,
                        "{} ({tone:?}) title contrast {:.2} < 7.0 over {}",
                        theme.code,
                        title_ratio,
                        backdrop.to_hex_rgb()
                    );
                    assert!(
                        body_ratio >= 7.0,
                        "{} ({tone:?}) body contrast {:.2} < 7.0 over {}",
                        theme.code,
                        body_ratio,
                        backdrop.to_hex_rgb()
                    );

                    let badge_eff = pal.badge_bg.opaque_over(card_eff);
                    let badge_ratio = contrast_ratio(pal.badge_fg, badge_eff);
                    assert!(
                        badge_ratio >= 4.5,
                        "{} ({tone:?}) badge contrast {:.2} < 4.5",
                        theme.code,
                        badge_ratio
                    );

                    let close_ratio = contrast_ratio(pal.close_fg, card_eff);
                    let close_hover_eff = pal.close_hover_bg.opaque_over(card_eff);
                    let close_hover_ratio = contrast_ratio(pal.close_hover_fg, close_hover_eff);
                    assert!(
                        close_ratio >= 4.5,
                        "{} ({tone:?}) close fg contrast {:.2} < 4.5",
                        theme.code,
                        close_ratio
                    );
                    assert!(
                        close_hover_ratio >= 4.5,
                        "{} ({tone:?}) close hover contrast {:.2} < 4.5",
                        theme.code,
                        close_hover_ratio
                    );

                    let sec_eff = pal.secondary_bg.opaque_over(card_eff);
                    let sec_hover_eff = pal.secondary_hover_bg.opaque_over(card_eff);
                    let sec_ratio = contrast_ratio(pal.secondary_fg, sec_eff);
                    let sec_hover_ratio = contrast_ratio(pal.secondary_fg, sec_hover_eff);
                    assert!(
                        sec_ratio >= 4.5,
                        "{} ({tone:?}) secondary button contrast {:.2} < 4.5",
                        theme.code,
                        sec_ratio
                    );
                    assert!(
                        sec_hover_ratio >= 4.5,
                        "{} ({tone:?}) secondary hover button contrast {:.2} < 4.5",
                        theme.code,
                        sec_hover_ratio
                    );
                }

                let pri_ratio = contrast_ratio(pal.primary_fg, pal.primary_bg);
                let pri_hover_ratio = contrast_ratio(pal.primary_fg, pal.primary_hover_bg);
                assert!(
                    pri_ratio >= 4.5,
                    "{} ({tone:?}) primary button contrast {:.2} < 4.5",
                    theme.code,
                    pri_ratio
                );
                assert!(
                    pri_hover_ratio >= 4.5,
                    "{} ({tone:?}) primary hover button contrast {:.2} < 4.5",
                    theme.code,
                    pri_hover_ratio
                );

                let cb_ratio = contrast_ratio(pal.checkbox_check_fg, pal.checkbox_checked_bg);
                assert!(
                    cb_ratio >= 4.5,
                    "{} ({tone:?}) checkbox check contrast {:.2} < 4.5",
                    theme.code,
                    cb_ratio
                );
            }
        }
    }

    fn make_test_modal_state(spec: &DialogSpec<'_>, theme: &ThemeTokens, dpi: f32) -> ModalDialogState {
        let layout = compute_dialog_layout(spec, theme, dpi, 1280, 800);
        ModalDialogState {
            title: spec.title.to_string(),
            message: spec.message.to_string(),
            tone: spec.tone,
            primary_label: spec.primary_label.to_string(),
            secondary_label: spec.secondary_label.map(str::to_string),
            default_secondary: spec.default_secondary,
            checkbox_label: spec.checkbox_label.map(str::to_string),
            theme: *theme,
            dpi_scale: dpi,
            layout,
            win_x: 100,
            win_y: 120,
            render_state: DialogRenderState {
                hovered: DialogHitTarget::None,
                pressed: DialogHitTarget::None,
                focus: initial_focus(spec),
                checkbox_checked: false,
                scroll_offset: 0,
            },
            cached_bgra: None,
            tracking_leave: false,
            dragging: false,
            drag_start_cursor: POINT::default(),
            drag_start_win: POINT { x: 100, y: 120 },
            anim_start: spec.animations_enabled.then(Instant::now),
            current_alpha: if spec.animations_enabled { 0 } else { 255 },
            done: false,
            result: DialogResult {
                confirmed: false,
                checkbox_checked: false,
            },
        }
    }

    #[test]
    fn select_object_error_guard_detects_null_and_hgdi_error() {
        assert!(is_select_object_error(HGDIOBJ(std::ptr::null_mut())));
        assert!(is_select_object_error(HGDIOBJ((-1isize) as *mut _)));
        assert!(!is_select_object_error(HGDIOBJ(0x5678usize as *mut _)));
    }

    #[test]
    fn scroll_thumb_meets_wcag_3_to_1_contrast_across_all_8_themes() {
        let themes = all_themes();
        assert_eq!(themes.len(), 8);
        for theme in themes {
            let fallback = if theme.is_dark {
                Color::hex(0x000000)
            } else {
                Color::hex(0xFFFFFF)
            };
            let base_bg = theme.bg.opaque_over(fallback);
            for tone in [DialogTone::Info, DialogTone::Warning, DialogTone::Danger] {
                let pal = resolve_dialog_palette(theme, tone, 1.0);
                let card_opaque = pal.card_bg.opaque_over(base_bg);
                let thumb_eff = pal.scroll_thumb.opaque_over(card_opaque);
                let ratio = contrast_ratio(thumb_eff, card_opaque);
                assert!(
                    ratio >= 3.0,
                    "{} ({tone:?}) scroll_thumb contrast {:.2} < 3.0 against card_opaque {}",
                    theme.code,
                    ratio,
                    card_opaque.to_hex_rgb()
                );
            }
        }
    }

    #[test]
    fn activate_focused_on_checkbox_toggles_without_closing() {
        let theme = theme_by_id(ThemeId::SunsetGlass);
        let spec = sample_confirm_spec();
        assert!(spec.default_secondary);
        let mut st = make_test_modal_state(&spec, theme, 1.0);
        st.render_state.focus = DialogFocus::Checkbox;
        let _ = st.ensure_cached_bgra();
        assert!(st.cached_bgra.is_some());

        // First Enter toggles checkbox to true, invalidates cache, and does NOT close.
        let res1 = st.activate_focused();
        assert_eq!(res1, None);
        assert!(st.render_state.checkbox_checked);
        assert!(!st.done);
        assert!(st.cached_bgra.is_none());

        // Second Enter toggles checkbox back to false without closing.
        let res2 = st.activate_focused();
        assert_eq!(res2, None);
        assert!(!st.render_state.checkbox_checked);
        assert!(!st.done);

        // Toggle back on, then move focus to Primary and activate -> confirms with checkbox=true.
        assert_eq!(st.activate_focused(), None);
        assert!(st.render_state.checkbox_checked);
        st.render_state.focus = DialogFocus::Primary;
        let res3 = st.activate_focused();
        assert_eq!(
            res3,
            Some(DialogResult {
                confirmed: true,
                checkbox_checked: true,
            })
        );
        assert!(st.done);
    }

    #[test]
    fn cached_bgra_reused_across_fade_ticks_and_invalidated_on_state_change() {
        let theme = theme_by_id(ThemeId::SwissInk);
        let spec = sample_confirm_spec();
        let mut st = make_test_modal_state(&spec, theme, 1.0);
        assert!(st.cached_bgra.is_none());

        let (w1, h1, ptr1) = {
            let (w, h, buf) = st.ensure_cached_bgra();
            (w, h, buf.as_ptr())
        };
        assert_eq!(w1, st.layout.win_w);
        assert_eq!(h1, st.layout.win_h);

        // Simulate multiple 16ms fade-in alpha updates without visual state mutation:
        // buffer pointer must remain identical (zero re-render / zero reallocation).
        for alpha in [42u8, 128, 210, 255] {
            st.current_alpha = alpha;
            let (w2, h2, ptr2) = {
                let (w, h, buf) = st.ensure_cached_bgra();
                (w, h, buf.as_ptr())
            };
            assert_eq!((w2, h2), (w1, h1));
            assert_eq!(ptr2, ptr1, "fade-in tick must reuse cached BGRA buffer");
        }

        // Visual state change invalidates the cache and produces a fresh render.
        st.render_state.hovered = DialogHitTarget::Primary;
        st.invalidate_cache();
        assert!(st.cached_bgra.is_none());
        let (w3, h3, len3) = {
            let (w, h, buf) = st.ensure_cached_bgra();
            (w, h, buf.len())
        };
        assert_eq!((w3, h3), (w1, h1));
        assert_eq!(len3, (w3 as usize) * (h3 as usize) * 4);
    }

    #[test]
    fn apply_dpi_change_rescales_layout_syncs_position_and_invalidates_cache() {
        let theme = theme_by_id(ThemeId::SwissBlueprint);
        let long_msg = (1..=35)
            .map(|i| format!("Satır {i}: DPI değişikliği sırasında kaydırma ve yerleşim testi."))
            .collect::<Vec<_>>()
            .join("\n");
        let spec = DialogSpec {
            title: "DPI Testi",
            message: &long_msg,
            tone: DialogTone::Info,
            primary_label: "Tamam",
            secondary_label: Some("İptal"),
            default_secondary: false,
            checkbox_label: Some("Hatırla"),
            animations_enabled: false,
        };
        let mut st = make_test_modal_state(&spec, theme, 1.0);
        let old_w = st.layout.win_w;
        let old_h = st.layout.win_h;
        st.render_state.scroll_offset = st.layout.max_scroll;
        let _ = st.ensure_cached_bgra();
        assert!(st.cached_bgra.is_some());

        // Move to a 200% HiDPI monitor (3840x2160) with a suggested RECT.
        let hidpi_work = RECT {
            left: 1920,
            top: 0,
            right: 5760,
            bottom: 2100,
        };
        let suggested = RECT {
            left: 2500,
            top: 400,
            right: 3400,
            bottom: 1200,
        };
        st.apply_dpi_change(2.0, Some(suggested), hidpi_work);

        assert!((st.dpi_scale - 2.0).abs() < f32::EPSILON);
        assert!(st.cached_bgra.is_none(), "DPI change must invalidate BGRA cache");
        assert!(
            st.layout.win_w > old_w && st.layout.win_h > old_h,
            "200% DPI layout ({}x{}) must scale above 100% ({}x{})",
            st.layout.win_w,
            st.layout.win_h,
            old_w,
            old_h
        );
        assert!(st.render_state.scroll_offset <= st.layout.max_scroll);

        // Card must remain cleanly inside the target monitor work area.
        let card_left = st.win_x + st.layout.card_rect.x;
        let card_top = st.win_y + st.layout.card_rect.y;
        assert!(card_left >= hidpi_work.left);
        assert!(card_top >= hidpi_work.top);
        assert!(card_left + st.layout.card_rect.w <= hidpi_work.right);
        assert!(card_top + st.layout.card_rect.h <= hidpi_work.bottom);

        // Suggested rect protruding off-screen gets clamped back inside work area.
        let offscreen = RECT {
            left: 5700,
            top: 2050,
            right: 6500,
            bottom: 2800,
        };
        st.apply_dpi_change(1.5, Some(offscreen), hidpi_work);
        let card_right = st.win_x + st.layout.card_rect.x + st.layout.card_rect.w;
        let card_bottom = st.win_y + st.layout.card_rect.y + st.layout.card_rect.h;
        assert!(card_right <= hidpi_work.right);
        assert!(card_bottom <= hidpi_work.bottom);
    }
}
